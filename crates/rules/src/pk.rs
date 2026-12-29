//! Player killing: whom a hero's attacks may hit, and the name it earns by them.

use serde::{Deserialize, Serialize};

/// What a hero's attacks may hit besides monsters, in the order of the client's numbers
/// (`CHero::SetPkMode`).
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    /// Everyone.
    Pk,
    /// Monsters only.
    Peace,
    /// All but teammates.
    Team,
    /// Blue, red and black names only.
    #[default]
    Capture,
}

impl Mode {
    /// As `CDlgPk::ResetData` lists them.
    pub const ALL: [Mode; 4] = [Mode::Pk, Mode::Peace, Mode::Team, Mode::Capture];

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n)).copied()
    }
}

/// PK points a kill of an innocent hero earns.
pub const KILL_POINTS: u32 = 10;
/// And a kill of a city guard.
pub const GUARD_POINTS: u32 = 5;
/// From this many PK points a name is red, and from `BLACK` black.
pub const RED: u32 = 30;
pub const BLACK: u32 = 100;
/// An attack on an innocent hero makes the attacker a criminal (blue name) this long.
pub const CRIME_MS: f64 = 30_000.0;
/// Online, a hero loses `DECAY` PK points this often, or `JAIL_DECAY` in jail.
pub const DECAY_MS: f64 = 6.0 * 60_000.0;
pub const DECAY: u32 = 1;
pub const JAIL_DECAY: u32 = 3;

/// The level from which a hero that another kills loses something.
pub const LOSES_FROM_LEVEL: u32 = 40;

/// How long a hero that lost something loses nothing more.
pub const SPARED_MS: f64 = 10.0 * 60_000.0;

/// Percent of the silver a hero carries that it drops when another kills it, by its name then.
pub fn silver_lost(infamy: Infamy) -> u32 {
    match infamy {
        _ if infamy.innocent() => 10,
        _ if infamy.black() => 30,
        _ => 20,
    }
}

/// Minutes online until a hero with so many PK points has fewer than `limit`, in jail or out.
pub fn minutes_below(points: u32, limit: u32, jailed: bool) -> u32 {
    let each = if jailed { JAIL_DECAY } else { DECAY };
    let over = (points + 1).saturating_sub(limit);
    over.div_ceil(each) * (DECAY_MS / 60_000.0) as u32
}

/// What others know of a hero's crimes: its PK points, and whether its name is blue.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Infamy {
    pub points: u32,
    pub crime: bool,
}

impl Infamy {
    pub fn red(self) -> bool {
        (RED..BLACK).contains(&self.points)
    }

    pub fn black(self) -> bool {
        self.points >= BLACK
    }

    /// Blue, red or black: whom Capture mode may attack.
    pub fn wanted(self) -> bool {
        self.crime || self.points >= RED
    }

    /// Blue or black: whom guards go for.
    pub fn hunted(self) -> bool {
        self.crime || self.black()
    }

    /// A white name: attacking it is a crime, and killing it earns PK points.
    pub fn innocent(self) -> bool {
        !self.wanted()
    }

    /// Loses a period's PK points.
    pub fn decay(&mut self, jailed: bool) {
        self.points = self
            .points
            .saturating_sub(if jailed { JAIL_DECAY } else { DECAY });
    }
}

/// Whether a hero in `mode` may attack another, an `ally` if they share a team or a guild.
pub fn may_attack(mode: Mode, ally: bool, target: Infamy) -> bool {
    match mode {
        Mode::Pk => true,
        Mode::Peace => false,
        Mode::Team => !ally,
        Mode::Capture => target.wanted(),
    }
}

/// Whether a hero in `mode` may attack a monster: guards only in free PK mode, and only when
/// the player `meant` them (held Ctrl, or the guard is already after the hero), so none is
/// drawn into a fight by a slip.
pub fn may_attack_monster(mode: Mode, guard: bool, meant: bool) -> bool {
    !guard || mode == Mode::Pk && meant
}

#[test]
fn names_follow_points_and_modes_pick_targets() {
    let white = Infamy::default();
    let red = Infamy {
        points: RED,
        crime: false,
    };
    let black = Infamy {
        points: BLACK,
        crime: false,
    };
    let blue = Infamy {
        points: 0,
        crime: true,
    };
    assert!(!white.red() && red.red() && !black.red() && black.black());
    assert!(white.innocent() && [red, black, blue].iter().all(|x| !x.innocent()));
    for target in [white, red, black, blue] {
        assert!(may_attack(Mode::Pk, true, target));
        assert!(!may_attack(Mode::Peace, false, target));
        assert!(!may_attack(Mode::Team, true, target) && may_attack(Mode::Team, false, target));
        assert_eq!(may_attack(Mode::Capture, false, target), target != white);
    }
    assert!(may_attack_monster(Mode::Peace, false, false));
    assert!(!may_attack_monster(Mode::Pk, true, false) && may_attack_monster(Mode::Pk, true, true));
    assert!(!may_attack_monster(Mode::Capture, true, true));
    let mut decaying = Infamy {
        points: 4,
        crime: false,
    };
    decaying.decay(true);
    assert_eq!(decaying.points, 1);
    decaying.decay(true);
    assert_eq!(decaying.points, 0);
    assert!(
        Mode::ALL
            .iter()
            .all(|&m| Mode::from_number(m.number()) == Some(m))
    );
}
