//! `+compare` / `+vs`: head-to-head hiscores for two players.
//!
//! `+compare A, B` compares A against B; `+compare B` compares the caller
//! against B. Account-type flags (`-i`, `-u`, …) belong to the player on
//! their side of the comma; `-v`, `@term` and `^mode` apply to the whole
//! command wherever they are typed.

use crate::bosses;
use crate::common::{Entry, HiscoreName, Listing, Listings, SubEntry, skill, skills};
use crate::stats::{StatsFlags, stats_parameters, strip_stats_parameters};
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
}
