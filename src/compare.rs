//! `+compare` / `+vs`: head-to-head hiscores for two players.
//!
//! `+compare A, B` compares A against B; `+compare B` compares the caller
//! against B. Account-type flags (`-i`, `-u`, …) belong to the player on
//! their side of the comma; `-v`, `@term` and `^mode` apply to the whole
//! command wherever they are typed.

use crate::bosses;
use crate::colors::{GREEN, RED, YELLOW};
use crate::common::{
    Entry, HiscoreName, Listing, Listings, SubEntry, collect_hiscores, get_cmb, resolve_rsn,
    short_xp, skill, skills,
};
use crate::stats::{AccountType, StatsFlags, stats_parameters, strip_stats_parameters};
use crate::track::{MAX_LINE_LEN, pack_lines};
use anyhow::Result;
use common::commas;
use common::source::Source;
use std::cmp::Ordering;

/// Which hiscore rows are compared.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Mode {
    Stats,
    Bosses,
    Activities,
}

/// One side of the comma: an RSN (`None` = the caller) and that player's flags.
pub(crate) struct Side {
    pub rsn: Option<String>,
    pub flags: StatsFlags,
}

pub(crate) struct Request {
    pub left: Side,
    pub right: Side,
    pub verbose: bool,
    pub search: String,
    pub mode: Mode,
}

fn parse_side(text: &str) -> Side {
    let rsn = strip_stats_parameters(text)
        .split_whitespace()
        .collect::<Vec<&str>>()
        .join(" ");

    Side {
        rsn: if rsn.is_empty() { None } else { Some(rsn) },
        flags: stats_parameters(text),
    }
}

/// Split the query into two players and the command-wide options. `None`
/// means there is no second player to compare against, so the caller gets a
/// usage line.
pub(crate) fn parse_request(query: &str) -> Option<Request> {
    let (left, right) = match query.split_once(',') {
        Some((left, right)) => (parse_side(left), parse_side(right)),
        None => (parse_side(""), parse_side(query)),
    };

    right.rsn.as_ref()?;

    let search = if right.flags.search.is_empty() {
        left.flags.search.clone()
    } else {
        right.flags.search.clone()
    };
    let names = [left.flags.names.clone(), right.flags.names.clone()].concat();

    Some(Request {
        verbose: left.flags.verbose || right.flags.verbose,
        search,
        mode: mode_from_names(&names),
        left,
        right,
    })
}

/// `^kc`/`^boss`/`^bosses` pick boss mode; any other `^word` picks activities
/// (so `^clues` shows every activity — narrowing is `@`'s job).
pub(crate) fn mode_from_names(names: &[String]) -> Mode {
    if names
        .iter()
        .any(|n| matches!(n.to_lowercase().as_str(), "kc" | "boss" | "bosses"))
    {
        Mode::Bosses
    } else if names.is_empty() {
        Mode::Stats
    } else {
        Mode::Activities
    }
}

/// Player 1's standing on one row.
#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Lead {
    Ahead,
    Behind,
    Tied,
}

/// One hiscore row for both players.
pub(crate) struct Pair {
    pub name: HiscoreName,
    pub left: Listing,
    pub right: Listing,
}

fn is_skill(name: HiscoreName) -> bool {
    skills().contains(&name.to_string())
}

/// The rows a mode compares, in hiscore order.
pub(crate) fn mode_rows(mode: Mode) -> Vec<HiscoreName> {
    match mode {
        Mode::Stats => HiscoreName::all()
            .into_iter()
            .filter(|n| is_skill(*n) && *n != HiscoreName::Overall)
            .collect(),
        Mode::Bosses => bosses::categories(),
        Mode::Activities => {
            let bosses = bosses::categories();
            HiscoreName::all()
                .into_iter()
                .filter(|n| !is_skill(*n) && !bosses.contains(n) && *n != HiscoreName::None)
                .collect()
        }
    }
}

/// The mode's rows narrowed by `@term`. Stats mode tries the skill aliases
/// first so `@str`, `@rc` and `@hp` resolve; everything else (and any alias
/// miss) is a substring match on display names and aliases.
pub(crate) fn search_rows(mode: Mode, search: &str) -> Vec<HiscoreName> {
    let rows = mode_rows(mode);
    if search.is_empty() {
        return rows;
    }

    if mode == Mode::Stats {
        let alias = skill(search);
        if !alias.is_empty() {
            return rows
                .into_iter()
                .filter(|n| n.to_string() == alias)
                .collect();
        }
    }

    rows.into_iter().filter(|n| n.matches(search)).collect()
}

/// Rank 0 is how the parser records an unranked row (`-1` fails to parse).
pub(crate) fn is_unranked(listing: &Listing) -> bool {
    listing.rank() == 0
}

fn unranked(mode: Mode, name: HiscoreName) -> Listing {
    match mode {
        Mode::Stats => Listing::Entry(Entry {
            name,
            rank: 0,
            level: 0,
            xp: 0,
        }),
        _ => Listing::SubEntry(SubEntry {
            name,
            rank: 0,
            xp: 0,
        }),
    }
}

/// Pair each row across both players. A row missing from a response counts
/// as unranked; outside stats mode, rows neither player is ranked in are
/// dropped rather than counted as ties.
pub(crate) fn pair_rows(
    mode: Mode,
    names: &[HiscoreName],
    left: &Listings,
    right: &Listings,
) -> Vec<Pair> {
    names
        .iter()
        .map(|name| {
            let find = |listings: &Listings| {
                listings
                    .skill(&name.to_string())
                    .unwrap_or_else(|| unranked(mode, *name))
            };
            Pair {
                name: *name,
                left: find(left),
                right: find(right),
            }
        })
        .filter(|p| mode == Mode::Stats || !(is_unranked(&p.left) && is_unranked(&p.right)))
        .collect()
}

/// (level, xp) for skills, (0, score) otherwise; unranked is all zeroes.
fn standing(listing: &Listing) -> (u32, u32) {
    if is_unranked(listing) {
        return (0, 0);
    }
    match listing {
        Listing::Entry(e) => (e.level, e.xp),
        Listing::SubEntry(s) => (0, s.xp),
    }
}

/// Ahead = higher level, or same level and more XP (skills); higher score
/// otherwise. Tied only when both are identical.
pub(crate) fn lead(pair: &Pair) -> Lead {
    match standing(&pair.left).cmp(&standing(&pair.right)) {
        Ordering::Greater => Lead::Ahead,
        Ordering::Less => Lead::Behind,
        Ordering::Equal => Lead::Tied,
    }
}

/// Player 1 minus player 2: XP for skills, score otherwise.
pub(crate) fn gap(pair: &Pair) -> i64 {
    standing(&pair.left).1 as i64 - standing(&pair.right).1 as i64
}

/// A looked-up player: their RSN as resolved, which hiscores they were read
/// from, and the rows that came back.
pub(crate) struct Player<'a> {
    pub rsn: String,
    pub account: &'a AccountType,
    pub listings: Listings,
}

fn mode_tag(account: &AccountType) -> Option<&'static str> {
    match account {
        AccountType::Default => None,
        AccountType::Iron => Some("iron"),
        AccountType::Ultimate => Some("uim"),
        AccountType::Hardcore => Some("hcim"),
        AccountType::Deadman => Some("dmm"),
        AccountType::Leagues => Some("leagues"),
        AccountType::Tournament => Some("tourn"),
        AccountType::OneDefence => Some("1def"),
        AccountType::Skiller => Some("skiller"),
        AccountType::FreshStart => Some("fresh"),
    }
}

/// `Sir Zac`, or `Sir Zac (iron)` for anything but the main hiscores.
pub(crate) fn display_name(p: &Player) -> String {
    let name = p.rsn.replace('_', " ");
    match mode_tag(p.account) {
        Some(tag) => format!("{} ({})", name, tag),
        None => name,
    }
}

/// A figure in the colour that says where its player stands.
pub(crate) fn tint(lead: Lead, text: &str) -> String {
    let colour = match lead {
        Lead::Ahead => GREEN,
        Lead::Behind => RED,
        Lead::Tied => YELLOW,
    };
    format!("{}{}", colour, text)
}

fn lead_of<T: PartialOrd>(a: T, b: T) -> Lead {
    match a.partial_cmp(&b) {
        Some(Ordering::Greater) => Lead::Ahead,
        Some(Ordering::Less) => Lead::Behind,
        _ => Lead::Tied,
    }
}

fn num(n: impl Into<f64>) -> String {
    commas(n.into(), "d")
}

fn signed(gap: i64, skills: bool) -> String {
    let sign = if gap < 0 { "-" } else { "+" };
    let size = gap.unsigned_abs() as f64;
    if skills {
        format!("{}{}", sign, short_xp(size))
    } else {
        format!("{}{}", sign, num(size))
    }
}

/// Player 2's standing on a row player 1 stands `lead` on.
fn flip(lead: Lead) -> Lead {
    match lead {
        Lead::Ahead => Lead::Behind,
        Lead::Behind => Lead::Ahead,
        Lead::Tied => Lead::Tied,
    }
}

/// `{label} {a} vs {b}`, each figure tinted by its own player's standing.
fn versus(s: &Source, label: &str, lead: Lead, a: &str, b: &str) -> String {
    format!(
        "{} {} {} {}",
        s.c1(label),
        tint(lead, a),
        s.c1("vs"),
        tint(flip(lead), b)
    )
}

fn overall(p: &Player) -> Listing {
    p.listings.skill("Overall").unwrap_or(Listing::Entry(Entry {
        name: HiscoreName::Overall,
        rank: 0,
        level: 0,
        xp: 0,
    }))
}

fn combat_level(p: &Player) -> f64 {
    let level = |name: &str| p.listings.skill(name).map(|l| l.level()).unwrap_or(0);
    get_cmb(
        level("Attack"),
        level("Strength"),
        level("Defence"),
        level("Hitpoints"),
        level("Ranged"),
        level("Prayer"),
        level("Magic"),
    )
    .level
}

fn won_word(mode: Mode) -> &'static str {
    match mode {
        Mode::Stats => "Skills",
        Mode::Bosses => "Bosses",
        Mode::Activities => "Activities",
    }
}

/// `{name} +gap, {name} +gap ({player})` for the player's two biggest leads.
fn leads_for(pairs: &[Pair], want: Lead, sign: i64, skills: bool, who: &str) -> Option<String> {
    let mut leads: Vec<(&Pair, i64)> = pairs
        .iter()
        .filter(|p| lead(p) == want)
        .map(|p| (p, gap(p) * sign))
        .collect();
    leads.sort_by(|a, b| b.1.cmp(&a.1));
    if leads.is_empty() {
        return None;
    }
    let rows = leads
        .iter()
        .take(2)
        .map(|(p, g)| format!("{} {}", p.name, signed(*g, skills)))
        .collect::<Vec<String>>()
        .join(", ");
    Some(format!("{} ({})", rows, who))
}

/// The default view: totals, rows won by each player, and biggest leads.
pub(crate) fn scoreboard(
    mode: Mode,
    a: &Player,
    b: &Player,
    pairs: &[Pair],
    s: &Source,
) -> Vec<String> {
    let (an, bn) = (display_name(a), display_name(b));
    let mut parts = vec![format!("{} {} {}", s.c2(&an), s.c1("vs"), s.c2(&bn))];

    if pairs.is_empty() && mode != Mode::Stats {
        parts.push(s.c1(match mode {
            Mode::Bosses => "no boss kills for either player",
            _ => "no activity scores for either player",
        }));
        return pack_lines(&s.l("Compare"), &parts, &s.c1(" | "), MAX_LINE_LEN);
    }

    match mode {
        Mode::Stats => {
            let (oa, ob) = (overall(a), overall(b));
            let (la, lb) = (oa.level(), ob.level());
            let mut total_part = versus(
                s,
                "Total",
                lead_of((la, oa.xp()), (lb, ob.xp())),
                &num(la),
                &num(lb),
            );
            if la != lb {
                total_part.push_str(&format!(" {}", s.p(format!("{:+}", la as i64 - lb as i64))));
            }
            parts.push(total_part);
            parts.push(versus(
                s,
                "XP",
                lead_of(oa.xp(), ob.xp()),
                &short_xp(oa.xp() as f64),
                &short_xp(ob.xp() as f64),
            ));
            let (ca, cb) = (combat_level(a), combat_level(b));
            parts.push(versus(
                s,
                "Cmb",
                lead_of(ca.floor(), cb.floor()),
                &(ca.floor() as u32).to_string(),
                &(cb.floor() as u32).to_string(),
            ));
        }
        Mode::Bosses => {
            let sum = |f: fn(&Pair) -> &Listing| -> u64 {
                pairs.iter().map(|p| standing(f(p)).1 as u64).sum()
            };
            let (ka, kb) = (sum(|p| &p.left), sum(|p| &p.right));
            parts.push(versus(
                s,
                "Total KC",
                lead_of(ka, kb),
                &num(ka as f64),
                &num(kb as f64),
            ));
        }
        Mode::Activities => {}
    }

    let count = |want: Lead| pairs.iter().filter(|p| lead(p) == want).count();
    let (won, lost, tied) = (count(Lead::Ahead), count(Lead::Behind), count(Lead::Tied));
    let mut won_part = format!(
        "{} {} {}, {} {}",
        s.c1(format!("{} won:", won_word(mode))),
        s.c2(&an),
        s.c2(won),
        s.c2(&bn),
        s.c2(lost),
    );
    if tied > 0 {
        won_part.push_str(&format!("{} {}", s.c1(", tied"), s.c2(tied)));
    }
    parts.push(won_part);

    let skills = mode == Mode::Stats;
    let leads: Vec<String> = [
        leads_for(pairs, Lead::Ahead, 1, skills, &an),
        leads_for(pairs, Lead::Behind, -1, skills, &bn),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !leads.is_empty() {
        parts.push(format!(
            "{} {}",
            s.c1("Biggest leads:"),
            s.c2(leads.join(", "))
        ));
    }

    pack_lines(&s.l("Compare"), &parts, &s.c1(" | "), MAX_LINE_LEN)
}

/// Compact skill names for the verbose line.
pub(crate) fn short_name(name: HiscoreName) -> &'static str {
    match name {
        HiscoreName::Attack => "Att",
        HiscoreName::Defence => "Def",
        HiscoreName::Strength => "Str",
        HiscoreName::Hitpoints => "HP",
        HiscoreName::Ranged => "Range",
        HiscoreName::Prayer => "Pray",
        HiscoreName::Magic => "Mage",
        HiscoreName::Cooking => "Cook",
        HiscoreName::Woodcutting => "WC",
        HiscoreName::Fletching => "Fletch",
        HiscoreName::Fishing => "Fish",
        HiscoreName::Firemaking => "FM",
        HiscoreName::Crafting => "Craft",
        HiscoreName::Smithing => "Smith",
        HiscoreName::Mining => "Mine",
        HiscoreName::Herblore => "Herb",
        HiscoreName::Agility => "Agil",
        HiscoreName::Thieving => "Thief",
        HiscoreName::Slayer => "Slay",
        HiscoreName::Farming => "Farm",
        HiscoreName::Runecraft => "RC",
        HiscoreName::Hunter => "Hunt",
        HiscoreName::Construction => "Con",
        HiscoreName::Sailing => "Sail",
        _ => "",
    }
}

fn header(a: &Player, b: &Player, s: &Source) -> String {
    format!(
        "{} {} {}",
        s.c2(display_name(a)),
        s.c1("vs"),
        s.c2(display_name(b))
    )
}

/// `{label} {a}–{b}`, each figure tinted by its own player's standing.
fn dashed(s: &Source, label: &str, lead: Lead, a: &str, b: &str) -> String {
    format!(
        "{} {}{}{}",
        s.c1(label),
        tint(lead, a),
        s.c1("–"),
        tint(flip(lead), b)
    )
}

/// The figure verbose shows for one side: the level for skills, the score
/// (0 when unranked) otherwise.
fn shown(listing: &Listing) -> String {
    match listing {
        Listing::Entry(e) => num(e.level),
        Listing::SubEntry(_) => num(standing(listing).1),
    }
}

/// Every row in the mode, `a–b`, wrapping onto further lines rather than
/// dropping rows.
pub(crate) fn verbose(
    mode: Mode,
    a: &Player,
    b: &Player,
    pairs: &[Pair],
    s: &Source,
) -> Vec<String> {
    let bar = s.c1("|");
    let mut parts = vec![format!("{} {}", header(a, b, s), bar)];

    if mode == Mode::Stats {
        let (oa, ob) = (overall(a), overall(b));
        parts.push(format!(
            "{} {}",
            dashed(
                s,
                "Total",
                lead_of((oa.level(), oa.xp()), (ob.level(), ob.xp())),
                &num(oa.level()),
                &num(ob.level())
            ),
            bar
        ));
        let (ca, cb) = (combat_level(a), combat_level(b));
        parts.push(format!(
            "{} {}",
            dashed(
                s,
                "Cmb",
                lead_of(ca.floor(), cb.floor()),
                &(ca.floor() as u32).to_string(),
                &(cb.floor() as u32).to_string()
            ),
            bar
        ));
    }

    for p in pairs {
        let label = match mode {
            Mode::Stats => short_name(p.name).to_string(),
            _ => p.name.to_string(),
        };
        parts.push(dashed(
            s,
            &label,
            lead(p),
            &shown(&p.left),
            &shown(&p.right),
        ));
    }

    pack_lines(&s.l("Compare"), &parts, " ", MAX_LINE_LEN)
}

/// A value, or `–` when that side is unranked.
fn or_dash(listing: &Listing, value: impl Into<f64>) -> String {
    if is_unranked(listing) {
        "–".to_string()
    } else {
        num(value)
    }
}

/// Full figures for each `@term` match: level/XP/rank for skills, KC/rank
/// otherwise, with the gap when there is one. Rank is never coloured.
pub(crate) fn detail(a: &Player, b: &Player, pairs: &[Pair], s: &Source) -> Vec<String> {
    let mut parts = vec![header(a, b, s)];

    for p in pairs {
        let l = lead(p);
        let g = gap(p);
        let gap_text = |skills: bool| {
            if g == 0 {
                String::new()
            } else {
                format!(" {}", s.p(signed(g, skills)))
            }
        };
        let rank = format!(
            "{} {} {} {}",
            s.c1("Rank"),
            s.c2(or_dash(&p.left, p.left.rank())),
            s.c1("vs"),
            s.c2(or_dash(&p.right, p.right.rank()))
        );

        match (&p.left, &p.right) {
            (Listing::Entry(_), Listing::Entry(_)) => {
                parts.push(versus(
                    s,
                    &format!("{}: Lvl", p.name),
                    l,
                    &or_dash(&p.left, p.left.level()),
                    &or_dash(&p.right, p.right.level()),
                ));
                parts.push(format!(
                    "{}{}",
                    versus(
                        s,
                        "XP",
                        l,
                        &or_dash(&p.left, p.left.xp()),
                        &or_dash(&p.right, p.right.xp())
                    ),
                    gap_text(true)
                ));
            }
            _ => {
                parts.push(format!(
                    "{}{}",
                    versus(
                        s,
                        &format!("{}: KC", p.name),
                        l,
                        &or_dash(&p.left, p.left.xp()),
                        &or_dash(&p.right, p.right.xp())
                    ),
                    gap_text(false)
                ));
            }
        }
        parts.push(rank);
    }

    pack_lines(&s.l("Compare"), &parts, &s.c1(" | "), MAX_LINE_LEN)
}

/// `[Compare] Stats not found for dra (iron)` — names only the players whose
/// lookup failed.
pub(crate) fn not_found(failed: &[String], s: &Source) -> String {
    format!(
        "{} {} {}",
        s.l("Compare"),
        s.c1("Stats not found for"),
        s.c2(failed.join(" and "))
    )
}

/// `+compare A, B` / `+vs A, B` / `+compare B` (caller vs B).
pub fn lookup(source: Source) -> Result<Vec<String>> {
    let prefix = source.l("Compare");
    let Some(request) = parse_request(&source.query) else {
        return Ok(vec![format!(
            "{} {}",
            prefix,
            source.c1("Usage: +compare RSN, RSN [-v] [@term] [^kc | ^clues]")
        )]);
    };

    let resolve = |side: &Side| resolve_rsn(side.rsn.as_deref().unwrap_or(""), &source);
    let (left_rsn, right_rsn) = (resolve(&request.left), resolve(&request.right));

    // Checked before either lookup, so a self-compare costs no hiscores calls.
    if same_player(&left_rsn, &right_rsn) {
        return Ok(vec![format!(
            "{} {}",
            prefix,
            source.c1("Pick two different players to compare")
        )]);
    }

    let left = collect_hiscores(&left_rsn, &source, &request.left.flags);
    let right = collect_hiscores(&right_rsn, &source, &request.right.flags);

    let failed: Vec<String> = [
        (&left_rsn, &left, &request.left),
        (&right_rsn, &right, &request.right),
    ]
    .iter()
    .filter(|(_, listings, _)| listings.is_err())
    .map(|(rsn, _, side)| {
        display_name(&Player {
            rsn: rsn.to_string(),
            account: &side.flags.account_type,
            listings: Listings::new(vec![]),
        })
    })
    .collect();
    if !failed.is_empty() {
        return Ok(vec![not_found(&failed, &source)]);
    }

    let a = Player {
        rsn: left_rsn,
        account: &request.left.flags.account_type,
        listings: left?,
    };
    let b = Player {
        rsn: right_rsn,
        account: &request.right.flags.account_type,
        listings: right?,
    };

    let rows = search_rows(request.mode, &request.search);
    if rows.is_empty() {
        return Ok(vec![format!(
            "{} {}",
            prefix,
            source.c1(format!("no match for '{}'", request.search))
        )]);
    }
    let pairs = pair_rows(request.mode, &rows, &a.listings, &b.listings);

    Ok(respond(
        request.mode,
        &request.search,
        request.verbose,
        &a,
        &b,
        &pairs,
        &source,
    ))
}

/// Pick the view: detail for `@term`, verbose for `-v`, scoreboard otherwise.
pub(crate) fn respond(
    mode: Mode,
    search: &str,
    verbose_view: bool,
    a: &Player,
    b: &Player,
    pairs: &[Pair],
    s: &Source,
) -> Vec<String> {
    // A match neither player is ranked in falls through to the scoreboard,
    // which says so, rather than a detail line with nothing after the names.
    if !search.is_empty() && !pairs.is_empty() {
        detail(a, b, pairs, s)
    } else if verbose_view && !(pairs.is_empty() && mode != Mode::Stats) {
        verbose(mode, a, b, pairs, s)
    } else {
        scoreboard(mode, a, b, pairs, s)
    }
}

/// Whether two RSNs name the same account. Jagex treats names
/// case-insensitively and spaces, underscores and hyphens as one character.
pub(crate) fn same_player(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .map(|c| {
                if c == '_' || c == '-' {
                    ' '
                } else {
                    c.to_ascii_lowercase()
                }
            })
            .collect::<String>()
    };
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(q: &str) -> Request {
        parse_request(q).expect("a valid request")
    }

    #[test]
    fn two_sides_split_on_first_comma() {
        let r = parse("Sir Zac, dra");
        assert_eq!(r.left.rsn.as_deref(), Some("Sir Zac"));
        assert_eq!(r.right.rsn.as_deref(), Some("dra"));
    }

    #[test]
    fn one_name_means_caller_vs_them() {
        let r = parse("dra");
        assert_eq!(r.left.rsn, None);
        assert_eq!(r.right.rsn.as_deref(), Some("dra"));
    }

    #[test]
    fn account_flags_bind_to_their_side() {
        let r = parse("Sir Zac -i, dra");
        assert_eq!(r.left.flags.account_type.mode(), "iron");
        assert_eq!(r.right.flags.account_type.mode(), "main");

        let r = parse("Sir Zac, dra -u");
        assert_eq!(r.left.flags.account_type.mode(), "main");
        assert_eq!(r.right.flags.account_type.mode(), "ultimate");
    }

    #[test]
    fn flags_only_left_side_is_the_caller() {
        let r = parse("-i, dra");
        assert_eq!(r.left.rsn, None);
        assert_eq!(r.left.flags.account_type.mode(), "iron");
        assert_eq!(r.right.rsn.as_deref(), Some("dra"));
    }

    #[test]
    fn command_wide_flags_merge_from_either_side() {
        let r = parse("Sir Zac -v, dra @slay ^kc");
        assert!(r.verbose);
        assert_eq!(r.search, "slay");
        assert_eq!(r.mode, Mode::Bosses);
        assert_eq!(r.left.rsn.as_deref(), Some("Sir Zac"));
        assert_eq!(r.right.rsn.as_deref(), Some("dra"));
    }

    #[test]
    fn search_last_one_wins() {
        assert_eq!(parse("a @x, b @y").search, "y");
        assert_eq!(parse("a @x, b").search, "x");
    }

    #[test]
    fn messy_spacing_is_collapsed() {
        let r = parse("  Sir  Zac ,  dra  ");
        assert_eq!(r.left.rsn.as_deref(), Some("Sir Zac"));
        assert_eq!(r.right.rsn.as_deref(), Some("dra"));
    }

    #[test]
    fn missing_second_player_is_usage() {
        assert!(parse_request("").is_none());
        assert!(parse_request(",").is_none());
        assert!(parse_request("Sir Zac,").is_none());
        assert!(parse_request("-v").is_none());
    }

    fn names(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn mode_words() {
        assert_eq!(mode_from_names(&[]), Mode::Stats);
        for w in ["kc", "boss", "bosses", "KC", "Boss"] {
            assert_eq!(mode_from_names(&names(&[w])), Mode::Bosses, "{w}");
        }
        assert_eq!(mode_from_names(&names(&["clues"])), Mode::Activities);
        assert_eq!(mode_from_names(&names(&["zulrah"])), Mode::Activities);
        assert_eq!(mode_from_names(&names(&["clues", "kc"])), Mode::Bosses);
    }

    use crate::common::{Entry, HiscoreName, Listing, Listings, SubEntry};

    fn entry(name: HiscoreName, level: u32, xp: u32, rank: u32) -> Listing {
        Listing::Entry(Entry {
            name,
            rank,
            level,
            xp,
        })
    }

    fn sub(name: HiscoreName, score: u32, rank: u32) -> Listing {
        Listing::SubEntry(SubEntry {
            name,
            rank,
            xp: score,
        })
    }

    fn pair(left: Listing, right: Listing) -> Pair {
        Pair {
            name: left.name(),
            left,
            right,
        }
    }

    #[test]
    fn higher_level_is_ahead() {
        let p = pair(
            entry(HiscoreName::Slayer, 99, 13_034_431, 1_234),
            entry(HiscoreName::Slayer, 82, 2_421_087, 98_765),
        );
        assert_eq!(lead(&p), Lead::Ahead);
    }

    #[test]
    fn same_level_more_xp_is_ahead() {
        let more = entry(HiscoreName::Attack, 99, 50_000_000, 10);
        let less = entry(HiscoreName::Attack, 99, 13_034_431, 20);
        assert_eq!(lead(&pair(more.clone(), less.clone())), Lead::Ahead);
        assert_eq!(lead(&pair(less, more)), Lead::Behind);
    }

    #[test]
    fn identical_level_and_xp_is_tied() {
        let a = entry(HiscoreName::Attack, 99, 13_034_431, 10);
        let b = entry(HiscoreName::Attack, 99, 13_034_431, 11);
        assert_eq!(lead(&pair(a, b)), Lead::Tied);
    }

    #[test]
    fn unranked_counts_as_zero() {
        let p = pair(
            sub(HiscoreName::Zulrah, 0, 0),
            sub(HiscoreName::Zulrah, 1, 500),
        );
        assert_eq!(lead(&p), Lead::Behind);
        assert_eq!(gap(&p), -1);
        // An unranked skill reads as 0 even if the CSV carried a level of 1.
        let p = pair(
            entry(HiscoreName::Attack, 1, 0, 0),
            entry(HiscoreName::Attack, 1, 0, 0),
        );
        assert_eq!(lead(&p), Lead::Tied);
    }

    #[test]
    fn gap_is_xp_for_skills_and_score_otherwise() {
        let p = pair(
            entry(HiscoreName::Slayer, 99, 13_034_431, 1),
            entry(HiscoreName::Slayer, 82, 2_421_087, 2),
        );
        assert_eq!(gap(&p), 10_613_344);
        let p = pair(
            sub(HiscoreName::Zulrah, 1_203, 1),
            sub(HiscoreName::Zulrah, 591, 2),
        );
        assert_eq!(gap(&p), 612);
    }

    #[test]
    fn both_unranked_rows_dropped_outside_stats_mode() {
        let left = Listings::new(vec![
            sub(HiscoreName::Zulrah, 0, 0),
            sub(HiscoreName::Vorkath, 5, 9),
        ]);
        let right = Listings::new(vec![
            sub(HiscoreName::Zulrah, 0, 0),
            sub(HiscoreName::Vorkath, 0, 0),
        ]);
        let pairs = pair_rows(
            Mode::Bosses,
            &[HiscoreName::Zulrah, HiscoreName::Vorkath],
            &left,
            &right,
        );
        assert_eq!(
            pairs.iter().map(|p| p.name).collect::<Vec<_>>(),
            vec![HiscoreName::Vorkath]
        );

        let left = Listings::new(vec![entry(HiscoreName::Attack, 1, 0, 0)]);
        let right = Listings::new(vec![entry(HiscoreName::Attack, 1, 0, 0)]);
        let pairs = pair_rows(Mode::Stats, &[HiscoreName::Attack], &left, &right);
        assert_eq!(pairs.len(), 1);
    }

    #[test]
    fn rows_missing_from_a_response_count_as_unranked() {
        let left = Listings::new(vec![sub(HiscoreName::Zulrah, 7, 1)]);
        let right = Listings::new(vec![]);
        let pairs = pair_rows(Mode::Bosses, &[HiscoreName::Zulrah], &left, &right);
        assert_eq!(pairs.len(), 1);
        assert_eq!(gap(&pairs[0]), 7);
    }

    #[test]
    fn activities_exclude_skills_and_bosses() {
        let rows = mode_rows(Mode::Activities);
        for want in [
            HiscoreName::ClueScrollAll,
            HiscoreName::ClueScrollHard,
            HiscoreName::LMS,
            HiscoreName::BountyHunterLegacyHunter,
        ] {
            assert!(rows.contains(&want), "{want:?}");
        }
        for unwanted in [
            HiscoreName::Zulrah,
            HiscoreName::Attack,
            HiscoreName::Overall,
            HiscoreName::None,
        ] {
            assert!(!rows.contains(&unwanted), "{unwanted:?}");
        }
    }

    #[test]
    fn stats_rows_are_the_skills_without_overall() {
        let rows = mode_rows(Mode::Stats);
        assert!(rows.contains(&HiscoreName::Attack));
        assert!(rows.contains(&HiscoreName::Sailing));
        assert!(!rows.contains(&HiscoreName::Overall));
        assert_eq!(rows.len(), 24);
    }

    #[test]
    fn stats_search_uses_skill_aliases() {
        assert_eq!(search_rows(Mode::Stats, "str"), vec![HiscoreName::Strength]);
        assert_eq!(search_rows(Mode::Stats, "rc"), vec![HiscoreName::Runecraft]);
        assert_eq!(search_rows(Mode::Stats, "hp"), vec![HiscoreName::Hitpoints]);
        assert_eq!(
            search_rows(Mode::Stats, "wc"),
            vec![HiscoreName::Woodcutting]
        );
        assert_eq!(
            search_rows(Mode::Stats, "slayer"),
            vec![HiscoreName::Slayer]
        );
    }

    #[test]
    fn boss_search_can_match_several() {
        assert_eq!(search_rows(Mode::Bosses, "dagannoth").len(), 3);
    }

    #[test]
    fn search_with_no_match_is_empty() {
        assert!(search_rows(Mode::Stats, "asdf").is_empty());
        assert!(search_rows(Mode::Stats, "total").is_empty());
    }

    #[test]
    fn empty_search_is_the_whole_mode() {
        assert_eq!(search_rows(Mode::Bosses, ""), mode_rows(Mode::Bosses));
    }

    use crate::colors::{GREEN, RED, YELLOW};
    use crate::stats::AccountType;
    use ::common::ColorResult;
    use ::common::author::Author;
    use ::common::source::Source;
    use regex::Regex;
    use std::os::raw::c_char;

    extern "C" fn stub_color(_host: *const c_char, _colors: *const c_char) -> ColorResult {
        ColorResult::default()
    }

    fn stub_source() -> Source {
        Source::create(
            "0",
            Author::create("nick!ident@host", stub_color),
            "compare",
            "",
        )
    }

    /// Strip IRC colour codes so assertions read as plain text.
    fn plain(s: &str) -> String {
        Regex::new(r"\x03\d{0,2}")
            .unwrap()
            .replace_all(s, "")
            .to_string()
    }

    fn player(rsn: &str, account: &'static AccountType, listings: Vec<Listing>) -> Player<'static> {
        Player {
            rsn: rsn.to_string(),
            account,
            listings: Listings::new(listings),
        }
    }

    const MAIN: AccountType = AccountType::Default;
    const IRON: AccountType = AccountType::Iron;

    fn sir_zac() -> Player<'static> {
        player(
            "Sir_Zac",
            &MAIN,
            vec![
                entry(HiscoreName::Overall, 2_277, 450_000_000, 1),
                entry(HiscoreName::Attack, 99, 13_034_431, 1),
                entry(HiscoreName::Defence, 90, 5_346_332, 1),
                entry(HiscoreName::Strength, 99, 14_034_431, 1),
                entry(HiscoreName::Slayer, 99, 13_034_431, 1),
            ],
        )
    }

    fn dra() -> Player<'static> {
        player(
            "dra",
            &MAIN,
            vec![
                entry(HiscoreName::Overall, 2_190, 320_000_000, 2),
                entry(HiscoreName::Attack, 99, 13_034_431, 2),
                entry(HiscoreName::Defence, 99, 13_034_431, 2),
                entry(HiscoreName::Strength, 99, 13_034_431, 2),
                entry(HiscoreName::Slayer, 82, 2_421_087, 2),
            ],
        )
    }

    const FOUR_SKILLS: [HiscoreName; 4] = [
        HiscoreName::Attack,
        HiscoreName::Defence,
        HiscoreName::Strength,
        HiscoreName::Slayer,
    ];

    fn board(mode: Mode, a: &Player, b: &Player, rows: &[HiscoreName]) -> String {
        let pairs = pair_rows(mode, rows, &a.listings, &b.listings);
        scoreboard(mode, a, b, &pairs, &stub_source()).join("\n")
    }

    #[test]
    fn display_name_tags_non_main_modes() {
        assert_eq!(
            display_name(&player("Sir_Zac", &IRON, vec![])),
            "Sir Zac (iron)"
        );
        assert_eq!(display_name(&player("dra", &MAIN, vec![])), "dra");
    }

    #[test]
    fn stats_scoreboard_reads_like_a_result() {
        let line = plain(&board(Mode::Stats, &sir_zac(), &dra(), &FOUR_SKILLS));
        assert!(line.contains("Sir Zac vs dra"), "{line}");
        assert!(line.contains("Total 2,277 vs 2,190 (+87)"), "{line}");
        assert!(line.contains("XP 450.0m vs 320.0m"), "{line}");
        assert!(
            line.contains("Skills won: Sir Zac 2, dra 1, tied 1"),
            "{line}"
        );
        assert!(
            line.contains(
                "Biggest leads: Slayer +10.6m, Strength +1.0m (Sir Zac), Defence +7.7m (dra)"
            ),
            "{line}"
        );
    }

    #[test]
    fn tied_segment_omitted_when_zero() {
        let rows = [HiscoreName::Defence, HiscoreName::Slayer];
        let line = plain(&board(Mode::Stats, &sir_zac(), &dra(), &rows));
        assert!(line.contains("Skills won: Sir Zac 1, dra 1"), "{line}");
        assert!(!line.contains("tied"), "{line}");
    }

    fn bosses_a() -> Player<'static> {
        player(
            "Sir_Zac",
            &MAIN,
            vec![
                sub(HiscoreName::Zulrah, 1_203, 1),
                sub(HiscoreName::Vorkath, 401, 1),
                sub(HiscoreName::CoX, 10, 1),
            ],
        )
    }

    fn bosses_b() -> Player<'static> {
        player(
            "dra",
            &MAIN,
            vec![
                sub(HiscoreName::Zulrah, 591, 2),
                sub(HiscoreName::CoX, 5, 2),
            ],
        )
    }

    const THREE_BOSSES: [HiscoreName; 3] =
        [HiscoreName::Zulrah, HiscoreName::Vorkath, HiscoreName::CoX];

    #[test]
    fn leads_cap_at_two_per_player_largest_first() {
        let line = plain(&board(
            Mode::Bosses,
            &bosses_a(),
            &bosses_b(),
            &THREE_BOSSES,
        ));
        assert!(
            line.contains("Biggest leads: Zulrah +612, Vorkath +401 (Sir Zac)"),
            "{line}"
        );
        assert!(!line.contains("+5"), "{line}");
        assert!(!line.contains("(dra)"), "{line}");
    }

    #[test]
    fn player_one_total_is_green_when_ahead() {
        let raw = board(Mode::Stats, &sir_zac(), &dra(), &FOUR_SKILLS);
        assert!(raw.contains(&format!("{}2,277", GREEN)), "{raw:?}");
    }

    #[test]
    fn same_player_both_sides_is_all_yellow_and_has_no_leads() {
        let raw = board(Mode::Stats, &sir_zac(), &sir_zac(), &FOUR_SKILLS);
        assert!(raw.contains(&format!("{}2,277", YELLOW)), "{raw:?}");
        let line = plain(&raw);
        assert!(
            line.contains("Skills won: Sir Zac 0, Sir Zac 0, tied 4"),
            "{line}"
        );
        assert!(!line.contains("Biggest leads"), "{line}");
        assert!(!line.contains("(+0)"), "{line}");
    }

    #[test]
    fn bosses_scoreboard_sums_kc() {
        let line = plain(&board(
            Mode::Bosses,
            &bosses_a(),
            &bosses_b(),
            &THREE_BOSSES,
        ));
        assert!(line.contains("Total KC 1,614 vs 596"), "{line}");
        assert!(line.contains("Bosses won: Sir Zac 3, dra 0"), "{line}");
    }

    #[test]
    fn activities_have_no_total() {
        let a = player(
            "Sir_Zac",
            &MAIN,
            vec![
                sub(HiscoreName::ClueScrollAll, 120, 1),
                sub(HiscoreName::LMS, 5, 9),
            ],
        );
        let b = player("dra", &MAIN, vec![sub(HiscoreName::LMS, 50, 3)]);
        let rows = [HiscoreName::ClueScrollAll, HiscoreName::LMS];
        let line = plain(&board(Mode::Activities, &a, &b, &rows));
        assert!(!line.contains("Total"), "{line}");
        assert!(line.contains("Activities won: Sir Zac 1, dra 1"), "{line}");
    }

    #[test]
    fn no_rows_for_either_player_says_so() {
        let a = player("Sir_Zac", &MAIN, vec![]);
        let b = player("dra", &MAIN, vec![]);
        let line = plain(&board(Mode::Bosses, &a, &b, &THREE_BOSSES));
        assert!(line.contains("no boss kills for either player"), "{line}");
        assert!(!line.contains("won"), "{line}");
        let line = plain(&board(Mode::Activities, &a, &b, &[HiscoreName::LMS]));
        assert!(
            line.contains("no activity scores for either player"),
            "{line}"
        );
    }

    #[test]
    fn short_names_cover_every_skill() {
        for row in mode_rows(Mode::Stats) {
            assert!(!short_name(row).is_empty(), "{row:?}");
        }
        assert_eq!(short_name(HiscoreName::Attack), "Att");
        assert_eq!(short_name(HiscoreName::Sailing), "Sail");
    }

    fn verbose_text(mode: Mode, a: &Player, b: &Player, rows: &[HiscoreName]) -> Vec<String> {
        let pairs = pair_rows(mode, rows, &a.listings, &b.listings);
        verbose(mode, a, b, &pairs, &stub_source())
    }

    #[test]
    fn verbose_lists_every_skill() {
        let line = plain(&verbose_text(Mode::Stats, &sir_zac(), &dra(), &FOUR_SKILLS).join("\n"));
        assert!(line.contains("Sir Zac vs dra |"), "{line}");
        assert!(line.contains("Total 2,277–2,190 |"), "{line}");
        assert!(line.contains("Cmb 86–89 |"), "{line}");
        assert!(
            line.contains("Att 99–99 Def 90–99 Str 99–99 Slay 99–82"),
            "{line}"
        );

        let all = plain(
            &verbose_text(Mode::Stats, &sir_zac(), &dra(), &mode_rows(Mode::Stats)).join("\n"),
        );
        for row in mode_rows(Mode::Stats) {
            assert!(
                all.contains(&format!(" {} ", short_name(row))),
                "{row:?}: {all}"
            );
        }
    }

    #[test]
    fn verbose_colours_both_sides_by_who_leads() {
        let raw = verbose_text(Mode::Stats, &sir_zac(), &dra(), &[HiscoreName::Slayer]).join("\n");
        assert!(raw.contains(&format!("{}99", GREEN)), "{raw:?}");
        assert!(raw.contains(&format!("{}82", RED)), "{raw:?}");
    }

    #[test]
    fn player_two_is_green_when_they_lead() {
        // Same level, dra has more Defence XP: red for Sir Zac, green for dra.
        let raw = verbose_text(Mode::Stats, &sir_zac(), &dra(), &[HiscoreName::Defence]).join("\n");
        assert!(raw.contains(&format!("{}90", RED)), "{raw:?}");
        assert!(raw.contains(&format!("{}99", GREEN)), "{raw:?}");
        let raw = board(Mode::Stats, &dra(), &sir_zac(), &FOUR_SKILLS);
        assert!(raw.contains(&format!("{}2,277", GREEN)), "{raw:?}");
        let a = player("Sir_Zac", &MAIN, vec![sub(HiscoreName::Zulrah, 5, 9)]);
        let b = player("dra", &MAIN, vec![sub(HiscoreName::Zulrah, 50, 3)]);
        let pairs = pair_rows(
            Mode::Bosses,
            &[HiscoreName::Zulrah],
            &a.listings,
            &b.listings,
        );
        let raw = detail(&a, &b, &pairs, &stub_source()).join("\n");
        assert!(raw.contains(&format!("{}50", GREEN)), "{raw:?}");
    }

    #[test]
    fn ties_are_yellow_on_both_sides() {
        let raw = verbose_text(Mode::Stats, &sir_zac(), &dra(), &[HiscoreName::Attack]).join("\n");
        assert_eq!(raw.matches(&format!("{}99", YELLOW)).count(), 2, "{raw:?}");
    }

    #[test]
    fn verbose_wraps_instead_of_dropping() {
        let rows = bosses::categories();
        let kc = |base: u32| {
            rows.iter()
                .enumerate()
                .map(|(i, n)| sub(*n, base + i as u32, 1))
                .collect()
        };
        let a = player("Sir_Zac", &MAIN, kc(10_000));
        let b = player("dra", &MAIN, kc(20_000));
        let lines = verbose_text(Mode::Bosses, &a, &b, &rows);
        assert!(lines.len() > 1);
        for line in &lines {
            assert!(line.len() <= MAX_LINE_LEN, "{}", line.len());
        }
        let all = plain(&lines.join("\n"));
        for row in &rows {
            assert!(all.contains(&format!("{} ", row)), "{row:?}");
        }
    }

    fn detail_text(mode: Mode, a: &Player, b: &Player, rows: &[HiscoreName]) -> String {
        let pairs = pair_rows(mode, rows, &a.listings, &b.listings);
        plain(&detail(a, b, &pairs, &stub_source()).join("\n"))
    }

    #[test]
    fn detail_skill_line() {
        let a = player(
            "Sir_Zac",
            &MAIN,
            vec![entry(HiscoreName::Slayer, 99, 13_034_431, 1_234)],
        );
        let b = player(
            "dra",
            &MAIN,
            vec![entry(HiscoreName::Slayer, 82, 2_421_087, 98_765)],
        );
        let line = detail_text(Mode::Stats, &a, &b, &[HiscoreName::Slayer]);
        assert!(line.contains("Sir Zac vs dra"), "{line}");
        assert!(line.contains("Slayer: Lvl 99 vs 82"), "{line}");
        assert!(
            line.contains("XP 13,034,431 vs 2,421,087 (+10.6m)"),
            "{line}"
        );
        assert!(line.contains("Rank 1,234 vs 98,765"), "{line}");
    }

    #[test]
    fn detail_boss_line() {
        let a = player(
            "Sir_Zac",
            &MAIN,
            vec![sub(HiscoreName::Zulrah, 1_203, 5_432)],
        );
        let b = player("dra", &MAIN, vec![sub(HiscoreName::Zulrah, 591, 44_210)]);
        let line = detail_text(Mode::Bosses, &a, &b, &[HiscoreName::Zulrah]);
        assert!(line.contains("Zulrah: KC 1,203 vs 591 (+612)"), "{line}");
        assert!(line.contains("Rank 5,432 vs 44,210"), "{line}");
    }

    #[test]
    fn detail_unranked_is_a_dash() {
        let a = player("Sir_Zac", &MAIN, vec![sub(HiscoreName::Vorkath, 401, 1)]);
        let b = player("dra", &MAIN, vec![]);
        let line = detail_text(Mode::Bosses, &a, &b, &[HiscoreName::Vorkath]);
        assert!(line.contains("Vorkath: KC 401 vs – (+401)"), "{line}");
        assert!(line.contains("Rank 1 vs –"), "{line}");
    }

    #[test]
    fn detail_tied_row_has_no_gap() {
        let a = player("Sir_Zac", &MAIN, vec![sub(HiscoreName::Zulrah, 5, 1)]);
        let line = detail_text(Mode::Bosses, &a, &a, &[HiscoreName::Zulrah]);
        assert!(line.contains("Zulrah: KC 5 vs 5 |"), "{line}");
    }

    #[test]
    fn not_found_names_only_failing_players() {
        let line = plain(&not_found(&["dra (iron)".to_string()], &stub_source()));
        assert!(line.contains("Stats not found for dra (iron)"), "{line}");
        assert!(!line.contains("Sir Zac"), "{line}");
    }

    #[test]
    fn not_found_joins_two_with_and() {
        let line = plain(&not_found(
            &["Sir Zac".to_string(), "dra".to_string()],
            &stub_source(),
        ));
        assert!(
            line.contains("Stats not found for Sir Zac and dra"),
            "{line}"
        );
    }

    #[test]
    fn verbose_with_no_ranked_rows_says_so() {
        let a = player("Sir_Zac", &MAIN, vec![]);
        let b = player("dra", &MAIN, vec![]);
        let pairs = pair_rows(Mode::Bosses, &THREE_BOSSES, &a.listings, &b.listings);
        let line =
            plain(&respond(Mode::Bosses, "", true, &a, &b, &pairs, &stub_source()).join("\n"));
        assert!(line.contains("no boss kills for either player"), "{line}");
    }

    #[test]
    fn total_colour_follows_the_figures_shown_even_when_overall_is_unranked() {
        // Jagex can omit the Overall rank while still sending the total.
        let a = player(
            "Sir_Zac",
            &MAIN,
            vec![entry(HiscoreName::Overall, 1_200, 9_000_000, 0)],
        );
        let b = player(
            "dra",
            &IRON,
            vec![entry(HiscoreName::Overall, 1_000, 5_000_000, 7)],
        );
        let raw = board(Mode::Stats, &a, &b, &FOUR_SKILLS);
        assert!(raw.contains(&format!("{}1,200", GREEN)), "{raw:?}");
        let raw = verbose_text(Mode::Stats, &a, &b, &FOUR_SKILLS).join("\n");
        assert!(raw.contains(&format!("{}1,200", GREEN)), "{raw:?}");
    }

    #[test]
    fn combat_colour_follows_the_floored_level_shown() {
        // One Attack level apart: different fractional combat, same floored level.
        let skills = |att: u32| {
            vec![
                entry(HiscoreName::Attack, att, 1, 1),
                entry(HiscoreName::Strength, 99, 1, 1),
                entry(HiscoreName::Defence, 99, 1, 1),
                entry(HiscoreName::Hitpoints, 99, 1, 1),
            ]
        };
        let a = player("Sir_Zac", &MAIN, skills(99));
        let b = player("dra", &MAIN, skills(98));
        let (ca, cb) = (combat_level(&a), combat_level(&b));
        assert_eq!(
            ca.floor(),
            cb.floor(),
            "fixture must floor to the same level: {ca} {cb}"
        );
        assert_ne!(ca, cb);
        let raw = board(Mode::Stats, &a, &b, &FOUR_SKILLS);
        let shown = format!("{}", ca.floor() as u32);
        assert!(raw.contains(&format!("{}{}", YELLOW, shown)), "{raw:?}");
    }

    #[test]
    fn same_player_ignores_case_and_separators() {
        assert!(same_player("Sir_Zac", "sir zac"));
        assert!(same_player("Sir-Zac", "SIR_ZAC"));
        assert!(same_player("dra", "dra"));
        assert!(!same_player("Sir_Zac", "dra"));
        assert!(!same_player("Sir_Zac", "SirZac"));
    }
}
