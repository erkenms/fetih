//! How a normal melee swing strikes: how far ahead its blade has got at each moment, and so when
//! it touches a foe. Server and client both time blows by it.

use crate::skill::{BLOW_MS, hit_ms};

/// A swing's stroke as its clip draws it. Distances are in cells from the hero's middle to the
/// middle of a role just touched, and moments are frames of the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    /// Where the blade starts forward, and how far it touches there.
    pub start: f32,
    near: f32,
    /// Where it is as far out as it goes, and how far that is.
    pub strike: f32,
    far: f32,
    /// How far the clip itself carries the body ahead by then.
    step: f32,
}

/// Where a swing at a foe is drawn, and when it touches it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// When the blade starts forward, touches, and is all the way out, in ms.
    pub windup: f64,
    pub ms: f64,
    pub full: f64,
    /// How long the blade bites as it touches, and when it is through and lets its hero go.
    pub stop: f64,
    pub free: f64,
    /// How many cells the body is carried ahead for the blade to touch, or held back so that it
    /// doesn't run its foe through.
    pub lunge: f32,
}

/// The most a hero lunges.
const LUNGE: f32 = 1.75;
/// How near a clip's step may bring two bodies.
const APART: f32 = 1.0;
/// A stroke's pace, in ms a frame.
const STROKE_FRAME_MS: f64 = 20.0;
/// The most a wind-up of no frames takes, and more for each it has.
const WINDUP_MS: f64 = 140.0;
const WINDUP_FRAME_MS: f64 = 33.0;
/// How long a blade bites, its clip still.
const STOP_MS: f64 = 50.0;
/// How far into a body a blade is seen to touch it.
const BITE: f32 = 0.35;
/// A blade touches no sooner than this share of its way out: until then it has no weight.
const WEIGHT: f32 = 0.35;

/// `Stroke`s, clip by clip: start, near, strike, far and step.
type Clips = &'static [[f32; 5]];

const BEADS: Clips = &[
    [1.0, 1.0, 6.0, 2.3, 0.0],
    [0.5, 1.1, 3.0, 1.8, 0.0],
    [1.0, 0.9, 4.0, 1.9, 0.0],
    [4.0, 1.1, 6.0, 1.6, 0.0],
    [0.5, 1.6, 3.5, 2.5, 0.0],
    [0.0, 1.5, 3.5, 2.5, 0.0],
    [4.0, 1.4, 6.0, 1.5, 0.0],
    [0.0, 1.0, 4.0, 1.8, 0.0],
    [3.5, 0.4, 7.0, 1.9, 0.0],
];

/// Read off each clip's own mesh, from 401 on, a woman's and a man's.
fn clips(stance: u32) -> [Clips; 2] {
    match stance {
        0 => [
            &[
                [15.5, 1.5, 17.0, 2.4, 0.0],
                [3.0, 1.4, 6.0, 2.6, 0.0],
                [3.0, 1.5, 5.0, 2.5, 0.0],
            ],
            &[
                [8.0, 1.3, 11.0, 2.5, 0.0],
                [3.0, 1.3, 7.0, 2.9, 0.0],
                [5.5, 1.1, 8.0, 2.2, 0.0],
            ],
        ],
        420 | 421 | 742 => [
            &[
                [9.0, 0.0, 11.0, 1.3, 0.0],
                [10.0, 1.6, 16.0, 4.9, 2.25],
                [13.0, 0.0, 14.5, 2.0, 0.7],
            ],
            &[
                [8.0, 0.9, 11.0, 1.8, 0.0],
                [9.0, 0.0, 10.5, 2.8, 0.0],
                [14.5, 0.0, 17.0, 2.9, 0.0],
            ],
        ],
        450 | 460 => [
            &[
                [13.0, 0.0, 14.5, 3.1, 1.2],
                [17.5, 0.0, 19.0, 2.6, 0.0],
                [4.5, 0.0, 6.0, 2.1, 0.0],
            ],
            ONE_HANDED,
        ],
        490 => [
            &[
                [4.0, 0.0, 5.5, 1.7, 0.0],
                [5.5, 0.9, 9.0, 1.8, 0.0],
                [6.0, 0.0, 8.0, 1.3, 0.0],
            ],
            &[
                [13.0, 0.7, 15.5, 1.9, 0.0],
                [10.0, 0.0, 11.0, 1.8, 0.0],
                [13.0, 0.0, 14.0, 2.1, 0.0],
            ],
        ],
        400..490 => [ONE_HANDED_WOMAN, ONE_HANDED],
        SCYTHE => [CHAIN, CHAIN],
        510 | 540 => [
            &[
                [15.5, 1.0, 17.0, 2.3, 0.0],
                [16.0, 1.6, 19.0, 4.0, 0.0],
                [16.0, 1.6, 19.0, 4.1, 0.6],
            ],
            &[
                [21.0, 0.0, 24.5, 2.9, 0.0],
                [15.5, 1.1, 17.0, 2.3, 0.0],
                [15.5, 1.6, 19.0, 4.1, 0.0],
            ],
        ],
        530..=580 => [
            &[
                [2.0, 3.2, 5.0, 4.3, 0.6],
                [8.0, 3.0, 13.5, 4.1, 0.0],
                [8.0, 2.1, 12.0, 4.8, 1.0],
            ],
            &[
                [2.0, 1.7, 6.0, 4.1, 0.7],
                [7.0, 3.0, 12.5, 4.5, 0.7],
                [21.0, 0.0, 24.5, 2.5, 0.0],
            ],
        ],
        601 => [
            &[
                [8.0, 0.0, 10.0, 1.4, 0.0],
                [13.0, 0.0, 14.5, 2.4, 0.0],
                [8.0, 0.0, 11.0, 3.1, 0.0],
            ],
            &[
                [7.5, 0.0, 10.0, 3.3, 0.6],
                [13.0, 0.0, 14.5, 2.3, 0.5],
                [9.0, 0.0, 12.0, 3.6, 0.6],
            ],
        ],
        610 | 673 => [BEADS, BEADS],
        620..630 => [
            &[
                [8.0, 1.1, 12.5, 2.9, 0.7],
                [7.0, 0.0, 10.5, 2.3, 0.0],
                [14.0, 1.5, 16.0, 3.3, 0.0],
            ],
            &[
                [8.0, 0.7, 12.0, 2.6, 0.0],
                [15.5, 0.0, 19.5, 1.8, 0.0],
                [14.0, 2.4, 16.0, 4.4, 1.2],
            ],
        ],
        672 => [
            &[
                [6.0, 0.9, 8.0, 3.1, 0.0],
                [10.0, 0.0, 12.0, 2.7, 0.0],
                [12.0, 0.0, 13.5, 2.8, 0.0],
            ],
            &[
                [13.0, 0.0, 15.5, 3.1, 0.7],
                [2.0, 2.0, 4.5, 4.0, 0.6],
                [14.0, 0.0, 15.0, 1.8, 0.0],
            ],
        ],
        674 => [PIRATE, PIRATE],
        675 => [RAPIER, RAPIER],
        678 => [KATARS, KATARS],
        679 => [EPIC, EPIC],
        699 => [
            &[
                [7.5, 0.0, 10.0, 2.8, 0.9],
                [7.0, 0.4, 9.0, 1.9, 0.0],
                [9.5, 0.0, 11.0, 1.8, 0.0],
            ],
            &[
                [6.5, 0.8, 9.0, 1.7, 0.0],
                [9.0, 0.0, 9.5, 1.8, 0.0],
                [11.5, 0.0, 13.0, 2.2, 0.0],
            ],
        ],
        749 => [
            ONE_HANDED_WOMAN,
            &[
                [10.0, 1.6, 12.0, 2.0, 0.0],
                [10.0, 0.0, 12.0, 3.1, 0.8],
                [11.5, 0.8, 14.0, 2.7, 0.6],
            ],
        ],
        756 => [
            &[
                [7.0, 1.6, 8.0, 2.8, 1.6],
                [9.0, 2.0, 12.5, 5.5, 2.0],
                [10.0, 1.3, 11.0, 3.1, 1.4],
            ],
            &[
                [7.0, 1.4, 8.5, 4.8, 1.9],
                [8.0, 2.6, 12.0, 7.0, 2.3],
                [10.5, 1.3, 11.5, 3.7, 1.7],
            ],
        ],
        745 | 746 => [
            &[
                [12.5, 0.0, 14.0, 2.7, 0.0],
                [17.0, 1.5, 20.0, 2.6, 0.0],
                [4.5, 0.9, 6.0, 2.2, 0.0],
            ],
            SHIELDED,
        ],
        740..760 => [ONE_HANDED_WOMAN, SHIELDED],
        _ => [
            &[
                [6.5, 1.0, 8.5, 2.7, 0.5],
                [6.0, 0.0, 8.5, 2.3, 0.0],
                [2.0, 0.7, 5.5, 2.0, 0.0],
            ],
            &[
                [10.0, 0.0, 11.5, 2.4, 0.0],
                [8.5, 0.0, 10.0, 2.0, 0.0],
                [9.0, 0.0, 10.5, 2.2, 0.0],
            ],
        ],
    }
}

/// The scythe's stance: its chain draws out to its foe.
pub const SCYTHE: u32 = 511;

const ONE_HANDED_WOMAN: Clips = &[
    [6.5, 0.0, 8.0, 2.7, 0.4],
    [0.0, 0.3, 3.5, 2.5, 0.4],
    [1.0, 0.2, 5.5, 2.0, 0.0],
];
const ONE_HANDED: Clips = &[
    [8.0, 0.0, 9.5, 1.8, 0.0],
    [11.5, 0.0, 13.0, 4.3, 1.8],
    [0.0, 0.1, 3.5, 2.7, 0.4],
];
const SHIELDED: Clips = &[
    [11.5, 0.0, 13.5, 2.4, 0.0],
    [11.5, 0.0, 13.0, 1.6, 0.0],
    [6.5, 1.3, 8.5, 2.8, 0.0],
];
const CHAIN: Clips = &[
    [6.5, 0.6, 8.0, 2.2, 0.0],
    [5.5, 0.6, 6.5, 1.6, 0.0],
    [7.0, 1.3, 9.5, 2.3, 0.0],
];
const PIRATE: Clips = &[
    [3.0, 0.8, 6.0, 3.1, 0.6],
    [2.0, 0.3, 5.0, 1.9, 0.5],
    [6.0, 1.8, 8.0, 2.1, 0.0],
];
const RAPIER: Clips = &[
    [4.0, 1.7, 11.5, 4.3, 1.2],
    [6.5, 2.2, 7.5, 3.0, 0.0],
    [4.0, 0.0, 7.0, 3.2, 0.8],
];
const KATARS: Clips = &[
    [6.5, 2.0, 8.0, 3.5, 1.1],
    [2.5, 1.4, 4.0, 4.2, 1.0],
    [2.5, 0.4, 7.0, 5.1, 1.8],
];
const EPIC: Clips = &[
    [5.5, 1.0, 8.0, 7.0, 0.6],
    [5.0, 1.6, 8.0, 6.9, 0.8],
    [5.0, 1.2, 7.0, 6.6, 1.1],
];

/// The stroke of clip `action` of a hero of `body` in `stance`.
pub fn of(stance: u32, body: u32, action: u32) -> Stroke {
    let clips = clips(stance)[usize::from(body % 10 >= 3)];
    let clip = (action.max(401) as usize - 401) % clips.len();
    let [start, near, strike, far, step] = clips[clip];
    Stroke {
        start,
        near,
        strike,
        far,
        step,
    }
}

impl Stroke {
    /// How it meets a foe `far` cells away, if the next swing may follow after `gap` ms.
    pub fn meet(&self, far: f32, gap: f64) -> Contact {
        let quick = hit_ms(1.0, gap);
        let full = BLOW_MS * quick;
        let out = f64::from(self.strike - self.start);
        let windup = (BLOW_MS - out * STROKE_FRAME_MS)
            .min(WINDUP_MS + f64::from(self.start) * WINDUP_FRAME_MS)
            * quick;
        let lunge = if far > self.far {
            (far - self.far).min(LUNGE)
        } else {
            -(self.step - (far - APART).max(0.0))
                .clamp(0.0, self.step)
                .min(self.far - far)
        };
        let way = ((far + BITE - lunge - self.near) / (self.far - self.near)).clamp(WEIGHT, 1.0);
        Contact {
            windup,
            ms: windup + (full - windup) * f64::from(way),
            full,
            stop: STOP_MS * quick,
            free: full + STOP_MS * quick,
            lunge,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skill::SWING_MS;

    #[test]
    fn every_stroke_touches_a_foe_in_reach_sooner_the_nearer_it_is() {
        for stance in (0..=760).chain([SCYTHE]) {
            for (body, action) in [1, 3]
                .into_iter()
                .flat_map(|b| (401..=409).map(move |a| (b, a)))
            {
                let s = of(stance, body, action);
                assert!(
                    s.start < s.strike && s.near < s.far,
                    "{stance} {body} {action}"
                );
                let mut last = 0.0;
                for k in 0..=14 {
                    let far = 1.0 + k as f32 * 0.25;
                    let c = s.meet(far, SWING_MS);
                    assert!(c.windup > 0.0 && c.windup < c.ms && c.ms <= c.full);
                    assert!(c.ms >= last, "{stance} {body} {action} at {far}");
                    last = c.ms;
                    let half = s.meet(far, SWING_MS / 2.0);
                    assert!((half.ms * 2.0 - c.ms).abs() < 0.01);
                }
            }
        }
    }
}
