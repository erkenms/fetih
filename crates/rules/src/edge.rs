//! What the blows of some weapons do more (`data::Edge`), each time and never by luck.

use data::Edge;

/// Sunder and Unward: the defense each blow breaks, in percent, how many add up, and for how long.
pub const BREAK: u32 = 4;
pub const MOST_BREAKS: u32 = 5;
pub const BREAK_MS: f64 = 5000.0;
/// Bleed: percent of the blow dealt again over time.
pub const BLEED: u32 = 30;
/// Sweep: which blow strikes all round, and how far.
pub const SWEEP_EVERY: u32 = 4;
pub const SWEEP_CELLS: i32 = 2;
/// Pierce: how far past its target it goes, and its percent of the blow.
pub const PIERCE_CELLS: f32 = 3.0;
pub const PIERCE: u32 = 50;
/// Backstab: percent more from behind.
pub const BACKSTAB: u32 = 40;
/// Slow: for how long.
pub const SLOW_MS: f64 = 1500.0;
/// Wound: percent less healed, and for how long.
pub const WOUND: u32 = 30;
pub const WOUND_MS: f64 = 5000.0;

/// How many bites each arrow of a poisonous kind gives: 2% of the life left, 2 seconds apart.
pub const VENOM: u32 = 2;
pub const VENOM_SECS: u32 = 2;
pub fn venom(arrow: u32) -> Option<u32> {
    (1_050_040..=1_050_043)
        .contains(&arrow)
        .then(|| arrow - 1_050_040 + 3)
}

/// Defense broken so many times until then.
pub type Broken = (u32, f64);

/// Once more broken at `now`.
pub fn broken_again((times, until): Broken, now: f64) -> Broken {
    let times = if now < until { times } else { 0 };
    ((times + 1).min(MOST_BREAKS), now + BREAK_MS)
}

/// What is left of `defense`.
pub fn left(defense: u32, (times, until): Broken, now: f64) -> u32 {
    match now < until {
        true => defense * (100 - BREAK * times) / 100,
        false => defense,
    }
}

/// What a weapon's tip says of it.
pub fn says(edge: Edge) -> String {
    let (key, numbers) = match edge {
        Edge::Sunder => ("edge_sunder", [BREAK, BREAK * MOST_BREAKS]),
        Edge::Unward => ("edge_unward", [BREAK, BREAK * MOST_BREAKS]),
        Edge::Bleed => ("edge_bleed", [BLEED, 0]),
        Edge::Sweep => ("edge_sweep", [0, 0]),
        Edge::Pierce => ("edge_pierce", [PIERCE, 0]),
        Edge::Backstab => ("edge_backstab", [BACKSTAB, 0]),
        Edge::Slow => ("edge_slow", [0, 0]),
        Edge::Wound => ("edge_wound", [WOUND, 0]),
    };
    numbers.iter().fold(data::text(key).to_owned(), |line, n| {
        line.replacen("%s", &data::percent(n), 1)
    })
}
