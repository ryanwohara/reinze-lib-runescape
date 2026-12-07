//! `+compare` / `+vs`: head-to-head hiscores for two players.
//!
//! `+compare A, B` compares A against B; `+compare B` compares the caller
//! against B. Account-type flags (`-i`, `-u`, …) belong to the player on
//! their side of the comma; `-v`, `@term` and `^mode` apply to the whole
//! command wherever they are typed.

use crate::stats::{StatsFlags, stats_parameters, strip_stats_parameters};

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
}
