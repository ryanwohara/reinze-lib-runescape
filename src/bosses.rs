use super::common::process_stats_subsection;
use crate::common::HiscoreName::*;
use anyhow::Result;
use common::source::Source;

pub fn lookup(source: Source) -> Result<Vec<String>> {
    process_stats_subsection(source, "Boss", categories())
}

/// Every boss and raid hiscore row, in display order. Shared with `+compare`
/// so its boss mode and `-kc` can never disagree about what counts as a boss.
pub fn categories() -> Vec<crate::common::HiscoreName> {
    vec![
        AbyssalSire,
        AlchemicalHydra,
        Amoxliatl,
        Araxxor,
        Artio,
        BarrowsChests,
        Brutus,
        Bryophyta,
        Callisto,
        Calvarion,
        Cerberus,
        CoX,
        CoXChallenge,
        ChaosElemental,
        ChaosFanatic,
        CommanderZilyana,
        CorporealBeast,
        CrazyArchaeologist,
        DagannothPrime,
        DagannothRex,
        DagannothSupreme,
        DerangedArchaeologist,
        DoomofMokhaiotl,
        DukeSucellus,
        GeneralGraardor,
        GiantMole,
        GrotesqueGuardians,
        Hespori,
        KalphiteQueen,
        KingBlackDragon,
        Kraken,
        KreeArra,
        KrilTsutsaroth,
        LunarChests,
        MadAngel,
        MaggotKing,
        Mimic,
        Nex,
        Nightmare,
        PhosanisNightmare,
        Obor,
        PhantomMuspah,
        Sarachnis,
        Scorpia,
        Scurrius,
        ShellbaneGryphon,
        Skotizo,
        SolHeredit,
        Spindel,
        Tempoross,
        Gauntlet,
        CorruptedGauntlet,
        Hueycoatl,
        Leviathan,
        RoyalTitans,
        Whisperer,
        ToB,
        ToBHard,
        FracturedArchive,
        ThermonuclearSmokeDevil,
        ToA,
        ToAExpert,
        TzKalZuk,
        TzTokJad,
        Vardorvis,
        Venenatis,
        Vetion,
        Vorkath,
        Wintertodt,
        Yama,
        Zalcano,
        Zulrah,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::HiscoreName;

    #[test]
    fn categories_holds_bosses_and_raids_but_no_activities() {
        let c = categories();
        assert!(c.contains(&HiscoreName::Zulrah));
        assert!(c.contains(&HiscoreName::Wintertodt));
        assert!(c.contains(&HiscoreName::CoX));
        assert!(!c.contains(&HiscoreName::ClueScrollAll));
        assert!(!c.contains(&HiscoreName::LMS));
        assert!(!c.contains(&HiscoreName::Attack));
    }
}
