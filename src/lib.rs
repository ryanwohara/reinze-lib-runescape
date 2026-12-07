extern crate core;

mod alch;
mod bh;
mod bolts;
mod boost;
mod bosses;
mod chef;
mod clues;
mod cmb_percent;
mod collectionlog;
mod colors;
mod colosseum;
mod combat_est;
mod common;
mod compare;
mod degrime;
mod fairy;
mod fish;
mod ge;
mod grats;
mod gridmaster;
mod herbi;
mod items;
mod leagues;
mod level;
mod lms;
mod money;
mod noburn;
mod npc;
mod params;
mod patch;
mod pickpocket;
mod plant;
mod players;
mod prices;
mod pvparena;
mod rifts;
mod rsn;
mod salvage;
mod soulwars;
mod spell;
mod stats;
mod task;
mod tax;
mod tog;
mod track;
mod wiki;
mod xp;

use ::common::author::Author;
use ::common::source::Source;
use ::common::{PluginContext, to_str_or_default};
use log::error;
use regex::Regex;
use std::ffi::CString;
use std::os::raw::c_char;

/// One regex per command the bot should route to this plugin. A command
/// matching two of these is dispatched twice, so patterns that prefix
/// another command (herb/herbi, con/colo) are anchored with `$`.
const TRIGGERS: &str = r"alch(emy)?$
bolts?
^(b(ounty)?h(unter)?|bounty)\d*$
boost
boss\d*
^chef\d*$
fairy
kc\d*
clues?\d*
^compare\d*$
co?mb(at)?%
co?mb(at)?\d*$
co?mb(at)?-?est
colo(sseum)?\d*$
coll(ection(log)?)?\d*
^degrim(e|y)$
((con)?grat[sz]?(ulations?)?|gz)
^ge
^grid
^herbi(boar)?\d*$
l(ast)?m(an)?s(tanding)?\d*
level
leagues?\d*
lvl
^(mp|money|moneyprinter|profit|printer|profitprinter)\d*$
(no)?burn
npc
params?
patch
^pickpocket\d*$
^pp\d*$
payment|plants?
players
price
(pvparena|pvp|arena)\d*
rifts?\d*
gotr\d*
rsn\d*
s(oul)?w(ar)?s?\d*
zeal\d*
e?xp(erience)?
salvages?
spells?
stats
task\d*
overall
total
att(ack)?
def(ence)?
^str(ength)?\d*$
h(it)?p(oints)?
ranged?
pray(er)?
mag(e|ic)
cook(ing)?
w(ood)?c(utting)?
fletch(ing)?
fish(ing)?
f(ire)?m(aking)?
^craft(ing)?\d*$
smith(ing)?
min(e|ing)
^herb(lore)?\d*$
agil(ity)?
thie(f|ving)
slay(er)?
farm(ing)?
r(une)?c(raft)?
^hunt(er)?\d*$
con(struction)?\d*$
sail(ing)?\d*
togw
track\d*
^vs\d*$
wiki";

#[unsafe(no_mangle)]
pub extern "C" fn exported(context: *const PluginContext) -> *mut c_char {
    unsafe {
        let nil = CString::new("").unwrap().into_raw();

        if context.is_null() {
            return nil;
        }

        let mut command = to_str_or_default((*context).cmd);
        let query = to_str_or_default((*context).param);
        let author = to_str_or_default((*context).author);
        let channel = to_str_or_default((*context).channel);
        let color = (*context).color;

        // `%` is part of the name for `+cmb%`, so it has to survive the split
        // that peels a trailing RSN index off a command (`+cmb%5` -> `cmb%`, 5).
        let re = Regex::new(r"^([a-zA-Z%]+)(\d+)$").unwrap();
        let cmd = command.to_string();
        let re_match = match re.captures(&cmd) {
            Some(captures) => vec![captures],
            None => vec![],
        };

        let mut rsn_n = "0";

        if re_match.len() > 0 {
            command = re_match[0].get(1).unwrap().as_str().to_string();
            rsn_n = re_match[0].get(2).unwrap().as_str();
        }

        let source = Source::create(
            rsn_n,
            Author::create(author, color),
            &command.to_string(),
            &query,
        )
        .with_channel(channel);

        match match command.as_str() {
            "alch" | "alchemy" => alch::lookup(&source),
            "bolt" | "bolts" => bolts::lookup(&source),
            "bh" | "bounty" | "bhunter" | "bountyhunter" => bh::lookup(source),
            "boost" | "boosts" => boost::lookup(&source),
            "boss" | "bosses" | "kc" => bosses::lookup(source),
            "chef" => chef::lookup(source),
            "clue" | "clues" => clues::lookup(source),
            "combat" | "cmb" => stats::combat(source),
            "compare" | "vs" => compare::lookup(source),
            "combatest" | "cmbest" | "cmb-est" | "combat-est" => combat_est::estimate(source),
            "cmb%" | "combat%" => cmb_percent::percent(source),
            "degrime" | "degrimy" => degrime::lookup(&source),
            "colo" | "colosseum" => colosseum::lookup(source),
            "coll" | "collection" | "collectionlog" => collectionlog::lookup(source),
            "congratulations" | "congratulation" | "congrats" | "congratz" | "grats" | "gratz"
            | "gz" => grats::get(&source),
            "experience" | "xperience" | "exp" | "xp" => xp::lookup(&source),
            "fairy" => fairy::lookup(source),
            "ge" => ge::lookup(&source),
            "grid" => gridmaster::lookup(source),
            "herbi" | "herbiboar" => herbi::lookup(source),
            "level" | "lvl" => level::lookup(&source),
            "league" | "leagues" => leagues::lookup(source),
            "lms" | "lmstanding" | "lmanstanding" | "lastmstanding" | "lastmanstanding" => {
                lms::lookup(source)
            }
            "mp" | "money" | "moneyprinter" | "profit" | "printer" | "profitprinter" => {
                money::printer(&source)
            }
            "noburn" | "burn" => noburn::noburn(&source),
            "npc" => npc::lookup(&source),
            "param" | "params" => params::lookup(&source),
            "patch" => patch::patch(&source),
            "pickpocket" | "pp" => pickpocket::lookup(source),
            "players" => players::lookup(&source),
            "price" => prices::lookup(&source),
            "overall" | "stats" | "total" | "attack" | "att" | "defence" | "def" | "strength"
            | "str" | "hitpoints" | "hp" | "ranged" | "range" | "prayer" | "pray" | "magic"
            | "mage" | "cooking" | "cook" | "woodcutting" | "wc" | "fletching" | "fletch"
            | "fishing" | "fish" | "firemaking" | "fm" | "crafting" | "craft" | "smithing"
            | "smith" | "mining" | "mine" | "herblore" | "herb" | "agility" | "agil"
            | "thieving" | "thief" | "slayer" | "slay" | "farming" | "farm" | "runecraft"
            | "rc" | "hunter" | "hunt" | "construction" | "con" | "sail" | "sailing" => {
                stats::lookup(source)
            }
            "payment" | "plant" | "plants" => plant::lookup(&source),
            "pvparena" | "pvp" | "arena" => pvparena::lookup(source),
            "rift" | "rifts" | "gotr" => rifts::lookup(source),
            "rsn" => rsn::process(source),
            "salvage" | "salvages" => salvage::lookup(&source),
            "sw" | "swar" | "soulw" | "soulwar" | "soulwars" | "zeal" => soulwars::lookup(source),
            "spell" | "spells" => spell::lookup(&source),
            "task" => task::lookup(source),
            "togw" => tog::world(&source),
            "track" => track::lookup(source),
            "tracksnapshot" => track::snapshot_all(),
            "timers" => Ok(vec!["tracksnapshot:6h".to_string()]),
            "wiki" => wiki::query(&source),
            "help" => Ok(r"alchemy
bolts
bh[N]
boost
chef
clues[N]
colosseum[N]
collectionlog[N]
combat[N]
combat-est
combat%[N]
compare[N]
congrats
degrime
fairy
ge
grid[N]
herbi[N]
kc[N]
level
leagues[N]
lms[N]
money
noburn
npc
params
patch
pickpocket[N]
plant
players
price
pvparena[N]
rifts[N]
rsn[N]
salvage
spell
stats[N]
sw[N]
task[N]
togw
track[N]
wiki
xp"
            .split("\n")
            .map(|s| s.to_string())
            .collect::<Vec<String>>()),
            "" => Ok(TRIGGERS
                .lines()
                .map(|s| s.to_string())
                .collect::<Vec<String>>()),
            _ => Ok(vec![]),
        } {
            Ok(output) => match CString::new(output.join("\n")) {
                Ok(output) => output.into_raw(),
                Err(_) => nil,
            },
            Err(e) => {
                error!("Command '{}' failed: {:?}", command, e);
                nil
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn triggers_matching(command: &str) -> Vec<&'static str> {
        TRIGGERS
            .lines()
            .filter(|pattern| Regex::new(pattern).unwrap().is_match(command))
            .collect()
    }

    /// Every trigger a command matches costs it another dispatch, so a command
    /// that matches two triggers answers twice. Commands whose names contain a
    /// shorter command ("herbi" holds "herb", "construction" holds "str") are
    /// the ones that collide, so they all belong in this list.
    #[test]
    fn commands_are_not_dispatched_twice() {
        for command in [
            "alch",
            "alchemy",
            "bolt",
            "bolts",
            "bh",
            "bh2",
            "bounty",
            "bounty2",
            "bhunter",
            "bountyhunter",
            "boost",
            "boosts",
            "chef",
            "chef2",
            "boss",
            "bosses",
            "kc",
            "clue",
            "clues",
            "combat",
            "cmb",
            "combatest",
            "cmbest",
            "cmb-est",
            "cmb%",
            "combat%",
            "compare",
            "compare2",
            "vs",
            "vs2",
            "cmb%5",
            "combat-est",
            "degrime",
            "degrimy",
            "colo",
            "colosseum",
            "coll",
            "collection",
            "collectionlog",
            "congrats",
            "gz",
            "experience",
            "exp",
            "xp",
            "fairy",
            "ge",
            "grid",
            "herbi",
            "herbiboar",
            "herbi2",
            "level",
            "lvl",
            "league",
            "leagues",
            "lms",
            "lastmanstanding",
            "money",
            "profit",
            "noburn",
            "burn",
            "npc",
            "param",
            "params",
            "patch",
            "pickpocket",
            "pickpocket2",
            "pp",
            "players",
            "price",
            "overall",
            "stats",
            "total",
            "attack",
            "att",
            "defence",
            "def",
            "strength",
            "str",
            "hitpoints",
            "hp",
            "ranged",
            "range",
            "prayer",
            "pray",
            "magic",
            "mage",
            "cooking",
            "cook",
            "woodcutting",
            "wc",
            "fletching",
            "fletch",
            "fishing",
            "fish",
            "firemaking",
            "fm",
            "crafting",
            "craft",
            "smithing",
            "smith",
            "mining",
            "mine",
            "herblore",
            "herb",
            "herb2",
            "agility",
            "agil",
            "thieving",
            "thief",
            "slayer",
            "slay",
            "farming",
            "farm",
            "runecraft",
            "rc",
            "hunter",
            "hunt",
            "construction",
            "con",
            "sail",
            "sailing",
            "plant",
            "plants",
            "pvparena",
            "pvp",
            "arena",
            "rift",
            "rifts",
            "gotr",
            "rsn",
            "salvage",
            "salvages",
            "sw",
            "soulwars",
            "zeal",
            "spell",
            "spells",
            "task",
            "togw",
            "track",
            "wiki",
        ] {
            let matched = triggers_matching(command);
            assert_eq!(
                matched.len(),
                1,
                "'{command}' should fire one trigger, fired {matched:?}"
            );
        }
    }
}
