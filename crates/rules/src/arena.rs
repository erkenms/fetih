//! The Arena Qualifier: who meets whom, and what a fight is worth.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Mode {
    /// One against one.
    #[default]
    Solo,
    /// Team against team.
    Team,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Solo, Mode::Team];

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n)).copied()
    }

    /// How long a fight goes on before the damage dealt decides it.
    pub fn fight_ms(self) -> f64 {
        match self {
            Mode::Solo => 180_000.0,
            Mode::Team => 300_000.0,
        }
    }
}

/// The level a hero may sign up from.
pub const LEVEL: u32 = 40;
/// A hero's arena points before its first fight.
pub const START_POINTS: u32 = 1500;
/// How long those called have to accept.
pub const CALL_MS: f64 = 30_000.0;
/// How long the two sides stand before they may hurt each other.
pub const READY_MS: f64 = 5_000.0;
/// How long they stay once it's decided.
pub const OVER_MS: f64 = 3_000.0;

/// The wins of a day that earn honor.
pub const HONOR_WINS: u32 = 5;
/// What each of them earns a hero with `START_POINTS`.
const HONOR_AT_START: u32 = 1000;
/// How many wins of a day over the same account count, for points and honor.
pub const WINS_OVER_ONE: u32 = 2;

/// The most a fight moves arena points: Elo's K.
const STAKE: f64 = 32.0;
/// How far apart two that just signed up may be to meet, and how much farther each second.
const GAP: f64 = 100.0;
const GAP_A_SECOND: f64 = 10.0;
/// A fighter more on one side counts as this many points.
const FIGHTER_GAP: u32 = 300;
/// So do two whose fight can no longer count today for one of them.
const STALE_GAP: u32 = 300;

/// A side waiting for an opponent; a team's points are its fighters' average.
#[derive(Clone, Copy, Debug)]
pub struct Entrant {
    pub points: u32,
    pub fighters: usize,
    pub waited_ms: f64,
}

/// The two closest of those waiting, if they're close enough for the one that waited longer.
/// Two that are `stale` to each other meet only when they waited in vain for others.
pub fn pair(waiting: &[Entrant], stale: impl Fn(usize, usize) -> bool) -> Option<(usize, usize)> {
    let mut best = None;
    for (i, a) in waiting.iter().enumerate() {
        for (j, b) in waiting.iter().enumerate().skip(i + 1) {
            let gap = a.points.abs_diff(b.points)
                + a.fighters.abs_diff(b.fighters) as u32 * FIGHTER_GAP
                + u32::from(stale(i, j)) * STALE_GAP;
            let patience = GAP + a.waited_ms.max(b.waited_ms) / 1000.0 * GAP_A_SECOND;
            if f64::from(gap) <= patience && best.is_none_or(|(least, _)| gap < least) {
                best = Some((gap, (i, j)));
            }
        }
    }
    best.map(|(_, pair)| pair)
}

/// The arena points a side of `mine` wins or loses against one of `theirs`.
pub fn stake(mine: u32, theirs: u32, won: bool) -> i32 {
    let odds = 1.0 / (1.0 + 10f64.powf((f64::from(theirs) - f64::from(mine)) / 400.0));
    if won {
        (STAKE * (1.0 - odds)).round().max(1.0) as i32
    } else {
        -(STAKE * odds).round().max(1.0) as i32
    }
}

/// The honor a win earns at so many arena `points`: by points and not by rank, or the last of ten
/// would be paid as the tenth of thousands. Half as much again for teams, as the original has it.
pub fn honor(mode: Mode, points: u32) -> u32 {
    let solo = (2 * points)
        .saturating_sub(2 * START_POINTS - HONOR_AT_START)
        .clamp(500, 3000);
    match mode {
        Mode::Solo => solo,
        Mode::Team => solo * 3 / 2,
    }
}

#[test]
fn the_closest_meet_and_waiting_widens_the_search() {
    let side = |points, fighters, secs: u32| Entrant {
        points,
        fighters,
        waited_ms: f64::from(secs) * 1000.0,
    };
    let pair = |waiting: &[Entrant]| crate::arena::pair(waiting, |_, _| false);
    assert_eq!(pair(&[]), None);
    assert_eq!(pair(&[side(1500, 1, 0)]), None);
    assert_eq!(
        pair(&[side(1500, 1, 0), side(1590, 1, 0), side(1580, 1, 0)]),
        Some((1, 2))
    );
    assert_eq!(pair(&[side(1500, 1, 0), side(1900, 1, 0)]), None);
    assert_eq!(pair(&[side(1500, 1, 30), side(1900, 1, 0)]), Some((0, 1)));
    // Even teams meet before uneven ones.
    assert_eq!(
        pair(&[side(1500, 2, 60), side(1500, 3, 60), side(1550, 2, 60)]),
        Some((0, 2))
    );
    // Who can still win something from each other meet first.
    let waiting = [side(1500, 1, 40), side(1500, 1, 40), side(1600, 1, 0)];
    let stale = |a, b| (a, b) == (0, 1);
    assert_eq!(crate::arena::pair(&waiting, stale), Some((0, 2)));
    assert_eq!(crate::arena::pair(&waiting[..2], stale), Some((0, 1)));
}

#[test]
fn an_upset_is_worth_more_than_a_sure_win() {
    assert_eq!(
        (stake(1500, 1500, true), stake(1500, 1500, false)),
        (16, -16)
    );
    assert!(stake(1400, 1800, true) > stake(1500, 1500, true));
    assert!(stake(1800, 1400, true) < stake(1500, 1500, true));
    for (a, b) in [(1500, 1500), (1700, 1450), (0, 3000), (3000, 0)] {
        assert!(stake(a, b, true) >= 1 && stake(a, b, false) <= -1);
    }
}

#[test]
fn honor_grows_with_points() {
    let solo = |points| honor(Mode::Solo, points);
    assert_eq!(
        [0, 1300, 1500, 1700, 9000].map(solo),
        [500, 600, 1000, 1400, 3000]
    );
    assert_eq!(honor(Mode::Team, 1500), 1500);
}
