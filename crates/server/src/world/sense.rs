//! How a monster notices heroes: farther ahead than to its sides or behind, one fighting or
//! jumping all round, and how soon it goes for one by its temper.

use data::Temper;
use glam::{IVec2, Vec2};
use rules::geo;

/// Ahead is within 90° of where it faces, its sides to 120°, behind the rest; it sees this share
/// of its sight to its sides and behind.
const AHEAD_DEG: f32 = 90.0;
const SIDE_DEG: f32 = 120.0;
const SIDE: f32 = 0.8;
const BEHIND: f32 = 0.55;
/// A hero that fought or jumped this recently is heard all round.
pub(super) const NOISE_MS: f64 = 1500.0;
/// The most a temper hears past its sight.
pub(super) const NOISE_CELLS: i32 = 4;
/// Noticing one behind it, it starts and turns before it looks.
pub(super) const STARTLE_MS: (u32, u32) = (200, 450);
/// It goes for one it fought this recently at once, from as far as it sees ahead.
pub(super) const FOUGHT_MS: f64 = 10_000.0;
/// Its body turns to who it watches once it is this far off.
pub(super) const TRACK_DEG: f32 = 25.0;

/// How a temper takes to a hero.
pub(super) struct Bent {
    /// How long it looks before it decides.
    pub look_ms: (u32, u32),
    /// Then it goes for who is within this share of what it sees; farther, it keeps watching.
    pub commit: f32,
    /// Cells past its sight it hears a fight or a jump from.
    pub noise: f32,
}

pub(super) fn bent(temper: Temper) -> Bent {
    match temper {
        Temper::Fierce => Bent {
            look_ms: (300, 600),
            commit: 1.0,
            noise: NOISE_CELLS as f32,
        },
        Temper::Steady => Bent {
            look_ms: (500, 900),
            commit: 0.85,
            noise: 2.0,
        },
        Temper::Wary | Temper::Meek => Bent {
            look_ms: (800, 1400),
            commit: 0.5,
            noise: 0.0,
        },
    }
}

/// How far one at `from` facing `facing`, seeing `sight` ahead, sees one at `to`: less to its
/// sides and behind, and `noise` past its sight all round when `noisy`.
pub(super) fn range(sight: i32, facing: f32, from: IVec2, to: IVec2, noisy: Option<f32>) -> f32 {
    let sight = sight as f32;
    if let Some(noise) = noisy {
        return sight + noise;
    }
    let off = off(facing, geo::facing(from, to)).abs();
    sight
        * if from == to || off <= AHEAD_DEG {
            1.0
        } else if off <= SIDE_DEG {
            SIDE
        } else {
            BEHIND
        }
}

/// Whether one at `to` is behind one at `from` facing `facing`.
pub(super) fn behind(facing: f32, from: Vec2, to: Vec2) -> bool {
    from != to && off(facing, geo::heading(to - from)).abs() > AHEAD_DEG
}

/// Degrees from `from` round to `to`, either way.
pub(super) fn off(from: f32, to: f32) -> f32 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_monster_sees_farthest_ahead_and_hears_a_fight_all_round() {
        let at = IVec2::new(50, 50);
        let ahead = geo::facing(at, at + IVec2::X);
        let seen = |to: IVec2, noisy| range(12, ahead, at, at + to, noisy);
        let front = seen(IVec2::X * 5, None);
        let side = seen(IVec2::new(-1, 5), None);
        let back = seen(IVec2::NEG_X * 5, None);
        assert_eq!(front, 12.0);
        assert!(front > side && side > back, "{front} {side} {back}");
        assert!(back <= 7.0);
        assert_eq!(seen(IVec2::NEG_X * 5, Some(2.0)), 14.0);
        assert!(behind(ahead, Vec2::ZERO, Vec2::NEG_X));
        assert!(!behind(ahead, Vec2::ZERO, Vec2::ONE));
    }

    #[test]
    fn fierce_monsters_decide_sooner_and_go_farther_than_wary_ones() {
        let (fierce, steady, wary) = (
            bent(Temper::Fierce),
            bent(Temper::Steady),
            bent(Temper::Wary),
        );
        assert!(fierce.look_ms.1 <= steady.look_ms.1 && steady.look_ms.1 <= wary.look_ms.1);
        assert!(fierce.commit > steady.commit && steady.commit > wary.commit);
        assert!(fierce.noise > wary.noise);
    }
}
