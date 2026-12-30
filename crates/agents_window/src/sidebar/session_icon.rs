use ui::IconName;

use crate::thread_store::ThreadId;

const SESSION_ICONS: &[IconName] = &[
    IconName::PhosphorAcorn,
    IconName::PhosphorAlien,
    IconName::PhosphorAnchor,
    IconName::PhosphorBell,
    IconName::PhosphorBird,
    IconName::PhosphorBone,
    IconName::PhosphorBug,
    IconName::PhosphorButterfly,
    IconName::PhosphorCactus,
    IconName::PhosphorCake,
    IconName::PhosphorCarrot,
    IconName::PhosphorCat,
    IconName::PhosphorCoffee,
    IconName::PhosphorCookie,
    IconName::PhosphorCow,
    IconName::PhosphorCrown,
    IconName::PhosphorDog,
    IconName::PhosphorDrop,
    IconName::PhosphorEgg,
    IconName::PhosphorFeather,
    IconName::PhosphorFish,
    IconName::PhosphorFlame,
    IconName::PhosphorFlower,
    IconName::PhosphorFlowerLotus,
    IconName::PhosphorHeart,
    IconName::PhosphorHorse,
    IconName::PhosphorIceCream,
    IconName::PhosphorIsland,
    IconName::PhosphorKey,
    IconName::PhosphorLeaf,
    IconName::PhosphorLightning,
    IconName::PhosphorMagnet,
    IconName::PhosphorMoon,
    IconName::PhosphorPawPrint,
    IconName::PhosphorPizza,
    IconName::PhosphorPlanet,
    IconName::PhosphorPlant,
    IconName::PhosphorPopcorn,
    IconName::PhosphorRabbit,
    IconName::PhosphorRainbow,
    IconName::PhosphorRocket,
    IconName::PhosphorShield,
    IconName::PhosphorShrimp,
    IconName::PhosphorSnowflake,
    IconName::PhosphorSparkle,
    IconName::PhosphorStar,
    IconName::PhosphorSun,
    IconName::PhosphorSword,
    IconName::PhosphorTree,
    IconName::PhosphorTreeEvergreen,
    IconName::PhosphorUmbrella,
    IconName::PhosphorWaves,
];

pub(super) fn icon_for_session(id: ThreadId) -> IconName {
    let seed = id.stable_seed();
    SESSION_ICONS
        .iter()
        .max_by_key(|icon| {
            let stem: &'static str = (*icon).into();
            icon_score(seed, stem)
        })
        .copied()
        .unwrap_or(IconName::PhosphorCat)
}

fn icon_score(seed: u64, stem: &str) -> u64 {
    let mut score = seed ^ 0xcbf2_9ce4_8422_2325;
    for byte in stem.bytes() {
        score ^= u64::from(byte);
        score = score.wrapping_mul(0x100_0000_01b3);
    }
    score ^= score >> 33;
    score = score.wrapping_mul(0xff51_afd7_ed55_8ccd);
    score ^= score >> 33;
    score
}
