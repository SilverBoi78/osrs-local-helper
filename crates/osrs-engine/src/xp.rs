//! The experience table.

/// Highest level reachable in normal play.
pub const MAX_LEVEL: u32 = 99;
/// Most XP a skill can hold.
pub const MAX_XP: u64 = 200_000_000;

/// Total XP needed to reach `level` (1 needs 0). Levels above 99 are the
/// "virtual" levels some players track; the formula is the same.
pub fn xp_for_level(level: u32) -> u64 {
    let mut points = 0.0_f64;
    for l in 1..level {
        let l = f64::from(l);
        points += (l + 300.0 * 2f64.powf(l / 7.0)).floor();
    }
    (points / 4.0).floor() as u64
}

/// The level a given amount of XP gives, capped at 99.
pub fn level_for_xp(xp: u64) -> u32 {
    let mut level = 1;
    while level < MAX_LEVEL && xp >= xp_for_level(level + 1) {
        level += 1;
    }
    level
}

/// Progress towards the next level.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelProgress {
    pub level: u32,
    /// `None` at level 99.
    pub next_level_xp: Option<u64>,
    pub xp_remaining: Option<u64>,
    /// 0.0 to 1.0 through the current level (1.0 at 99).
    pub fraction: f64,
}

pub fn progress(xp: u64) -> LevelProgress {
    let level = level_for_xp(xp);
    if level >= MAX_LEVEL {
        return LevelProgress {
            level,
            next_level_xp: None,
            xp_remaining: None,
            fraction: 1.0,
        };
    }
    let start = xp_for_level(level);
    let next = xp_for_level(level + 1);
    LevelProgress {
        level,
        next_level_xp: Some(next),
        xp_remaining: Some(next - xp),
        fraction: (xp - start) as f64 / (next - start) as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn known_values() {
        assert_eq!(xp_for_level(1), 0);
        assert_eq!(xp_for_level(2), 83);
        assert_eq!(xp_for_level(50), 101_333);
        assert_eq!(xp_for_level(92), 6_517_253);
        assert_eq!(xp_for_level(99), 13_034_431);
        assert_eq!(level_for_xp(0), 1);
        assert_eq!(level_for_xp(82), 1);
        assert_eq!(level_for_xp(83), 2);
        assert_eq!(level_for_xp(MAX_XP), 99);
    }

    #[test]
    fn progress_at_99_is_full() {
        let p = progress(13_034_431);
        assert_eq!((p.level, p.xp_remaining, p.fraction), (99, None, 1.0));
    }

    proptest! {
        #[test]
        fn table_is_strictly_increasing(level in 1u32..126) {
            prop_assert!(xp_for_level(level + 1) > xp_for_level(level));
        }

        #[test]
        fn level_round_trips(level in 1u32..=99) {
            prop_assert_eq!(level_for_xp(xp_for_level(level)), level);
        }

        #[test]
        fn progress_is_consistent(xp in 0u64..=MAX_XP) {
            let p = progress(xp);
            prop_assert!((0.0..=1.0).contains(&p.fraction));
            prop_assert!(xp >= xp_for_level(p.level));
            if let Some(rem) = p.xp_remaining {
                prop_assert_eq!(xp + rem, xp_for_level(p.level + 1));
            }
        }
    }
}
