//! The tower's floors, and their monsters: kinds of the world made as strong as the floor. A rule
//! makes all but the sealed kings' floors: a room, a company and a twist, the same every time.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;

use crate::{Blow, Cell, Hall, MapId, Monster, Words, parse};

/// Floor F is level `BASE` + F / 10.
const BASE: u32 = 40;

const FLOORS: usize = 1000;
/// Every so many floors a sealed king waits, and then the rooms come round again.
const KINGS: usize = 100;
/// Every so many one strong enemy.
const STRONG: usize = 10;
/// So many of those pass before one comes back.
const STRONG_REST: usize = 15;

/// What its monsters' and maps' keys begin with.
pub(crate) const KEY: &str = "tower_";

/// One rule for a floor.
struct Twist {
    name: &'static str,
    /// The first floor with it, where it comes alone, and again two floors later.
    from: usize,
    /// How often it comes in each of `LOOKS`.
    looks: [usize; 3],
    /// A fire of the whole hall: only one burns, and one must be able to jump away.
    fire: &'static [&'static str],
}

const LOOKS: [&str; 3] = ["rock", "ice", "lava"];

const TWISTS: [Twist; 8] = [
    twist("embers", 11, [1, 1, 6], &[]),
    twist("twins", 16, [2, 2, 2], &[]),
    twist("no_jump", 21, [1, 7, 0], &[]),
    twist("ward", 31, [3, 2, 2], &[]),
    twist("rim", 41, [2, 1, 3], &["rim_outer", "rim_mid", "rim_tight"]),
    twist("light", 46, [3, 1, 1], &["light"]),
    twist("chain", 51, [2, 3, 2], &[]),
    twist("hand", 56, [1, 2, 3], &["hand"]),
];

const fn twist(
    name: &'static str,
    from: usize,
    looks: [usize; 3],
    fire: &'static [&'static str],
) -> Twist {
    Twist {
        name,
        from,
        looks,
        fire,
    }
}

/// From here on two twists meet, more and more often.
const MIXED: usize = 61;

pub struct Floor {
    pub map: MapId,
    /// Where the hero comes in, and where the gate up stands.
    pub start: Cell,
    pub end: Cell,
    pub foes: Vec<Foe>,
    pub no_jump: bool,
}

pub struct Foe {
    /// A kind in `Data::monsters`.
    pub monster: String,
    pub amount: u32,
    pub at: Cell,
    pub spread: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    blows: HashMap<String, Blow>,
    strong: BTreeMap<String, Vec<String>>,
    kinds: Vec<Kind>,
    kings: Vec<King>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Kind {
    plain: String,
    messenger: String,
    elite: String,
    plain_blows: Vec<String>,
    messenger_blows: Vec<String>,
    elite_blows: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct King {
    art: String,
    music: String,
    start: Cell,
    end: Cell,
    #[serde(default)]
    no_jump: bool,
    foes: Vec<RawFoe>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawFoe {
    monster: String,
    name: Option<String>,
    #[serde(default = "one")]
    amount: u32,
    at: Cell,
    spread: Option<i32>,
    life: Option<u32>,
    strength: Option<u32>,
    #[serde(default)]
    blows: Vec<String>,
    #[serde(default)]
    phases: Vec<Phase>,
    raised_by: Option<usize>,
    ward: Option<i32>,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Phase {
    from: u32,
    blows: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rooms {
    rooms: Vec<Room>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Room {
    look: String,
    start: Cell,
    halls: Vec<Cell>,
    sides: Vec<Cell>,
    end: Cell,
}

/// The level of floor `floor`, the first being 1.
pub fn level(floor: u32) -> u32 {
    BASE + floor / 10
}

/// The experience a plain monster of `level` gives. `monsters.toml` follows it.
pub fn exp(level: u32) -> u32 {
    90 + 10 * level
}

/// Whether `map` is one of its rooms.
pub fn is_room(map: MapId) -> bool {
    map.key().starts_with(KEY)
}

/// A plain monster's life and least attack in the world at `level`. `monsters.toml` follows the
/// same curve: what a hero of that level fells in five and a half seconds, quicker at first.
pub(crate) fn plain(level: u32) -> (f32, f32) {
    let level = level as f32;
    let early = (level / 40.0).min(1.0);
    let harm = 62.0 + 0.62 * level + 0.0057 * level * level;
    let body = 734.0 * (0.0155 * level).exp();
    ((3.5 + 2.1 * early) * harm, (0.017 - 0.005 * early) * body)
}

/// The tower's own maps: their keys, art and music.
pub(crate) fn maps() -> Result<Vec<(String, String, String)>, String> {
    let rooms: Rooms = parse("tower_rooms.toml")?;
    let raw: Raw = parse("tower.toml")?;
    let rooms = rooms.rooms.iter().enumerate().map(|(i, room)| {
        let music = match &room.look[..] {
            "ice" => "Snow",
            _ => "DeadorHealth",
        };
        (room_key(i), format!("tower{:03}", i + 1), music.to_string())
    });
    let kings = raw.kings.into_iter().enumerate();
    let kings = kings.map(|(i, king)| (king_key(i), king.art, king.music));
    Ok(rooms.chain(kings).collect())
}

fn room_key(i: usize) -> String {
    format!("{KEY}{:03}", i + 1)
}

fn king_key(i: usize) -> String {
    format!("{KEY}king_{}", i + 1)
}

/// SplitMix64: the same floor from the same number, always.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    /// One of `from`, each as often as `weight` says.
    fn pick(&mut self, from: &[usize], weight: impl Fn(usize) -> usize) -> Option<usize> {
        let all: usize = from.iter().map(|&i| weight(i)).sum();
        let mut at = self.below(all.max(1));
        from.iter().copied().find(|&i| match at < weight(i) {
            true => true,
            false => {
                at -= weight(i);
                false
            }
        })
    }

    fn of<'a>(&mut self, from: &'a [String]) -> &'a String {
        &from[self.below(from.len())]
    }
}

/// What a floor is of, by their numbers, for the next one and the one a hundred up to differ.
#[derive(Default, Clone)]
struct Made {
    twists: Vec<usize>,
    kinds: Vec<usize>,
}

fn paces(a: Cell, b: Cell) -> i32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

/// The twists of floor `floor` in a room of `look`.
fn twists(dice: &mut Dice, floor: usize, look: usize, last: &Made, before: &Made) -> Vec<usize> {
    let all: Vec<usize> = (0..TWISTS.len()).collect();
    if let Some(new) =
        (all.iter()).find(|&&t| floor == TWISTS[t].from || floor == TWISTS[t].from + 2)
    {
        return vec![*new];
    }
    let strong = floor.is_multiple_of(STRONG);
    let chance = dice.below(100);
    let most = match floor {
        _ if strong => usize::from(floor > KINGS && chance < 50),
        ..MIXED => usize::from(chance < 70),
        MIXED..=200 => 1 + usize::from(chance < 25) - usize::from(chance > 85),
        201..=500 => 1 + usize::from(chance < 45) - usize::from(chance > 90),
        501..=700 => 1 + usize::from(chance < 70) - usize::from(chance > 95),
        _ => 1 + usize::from(chance < 80) + usize::from(chance < 25),
    };
    let mut chosen: Vec<usize> = Vec::new();
    for _ in 0..most {
        let slick = |t: &usize| TWISTS[*t].name == "no_jump";
        let fire = |t: &usize| !TWISTS[*t].fire.is_empty();
        let left: Vec<usize> = (all.iter().copied())
            .filter(|t| TWISTS[*t].from + 2 < floor)
            .filter(|t| !last.twists.contains(t) && !chosen.contains(t))
            .filter(|t| before.twists.first() != Some(t))
            .filter(|t| !strong || slick(t) || fire(t))
            .filter(|t| !(slick(t) || fire(t)) || !chosen.iter().any(|c| slick(c) || fire(c)))
            .collect();
        chosen.extend(dice.pick(&left, |t| TWISTS[t].looks[look]));
    }
    chosen
}

/// The company of floor `floor`.
fn company(raw: &Raw, dice: &mut Dice, floor: usize, room: &Room, made: &Made) -> Vec<RawFoe> {
    let has = |name: &str| made.twists.iter().any(|&t| TWISTS[t].name == name);
    let (kind, second) = (
        &raw.kinds[made.kinds[0]],
        &raw.kinds[*made.kinds.last().unwrap()],
    );
    // How many of its enemies' own tricks a floor has besides: none where a twist is new.
    let new = (made.twists.iter()).any(|&t| (0..3).contains(&(floor - TWISTS[t].from)));
    let tricks = match floor {
        _ if new => 0,
        1 => 0,
        2..=9 => 1,
        10..=30 => 2,
        _ => 3,
    };
    let first = dice.below(3);
    let trick = |n: usize| (n + 3 - first) % 3 < tricks;
    let mut own = if trick(0) && dice.below(3) < 2 {
        vec![dice.of(&kind.plain_blows).clone()]
    } else {
        Vec::new()
    };
    if has("embers") {
        own.push("ember".into());
    }
    let halls = &room.halls;
    let share = (8 + (floor / KINGS).min(4)).div_ceil(halls.len()).max(3) as u32;
    let archers = dice.below(halls.len());
    let mut foes = Vec::new();
    for (h, &at) in halls.iter().enumerate() {
        let last = h + 1 == halls.len();
        let group = |monster: &str, amount: u32, blows: Vec<String>| RawFoe {
            monster: monster.into(),
            amount,
            at,
            blows,
            ..Default::default()
        };
        let mut left = share;
        if last {
            let mut blows: Vec<String> = Vec::new();
            if trick(1) {
                blows.push(dice.of(&kind.elite_blows).clone());
                let more = dice.of(&kind.elite_blows);
                if floor > 2 * KINGS && !blows.contains(more) {
                    blows.push(more.clone());
                }
            }
            if has("twins") || has("chain") {
                if has("chain") {
                    blows.insert(0, "chain".into());
                }
                foes.push(RawFoe {
                    life: Some(210),
                    raised_by: has("twins").then_some(foes.len() + 1),
                    ..group(&kind.elite, 2, blows)
                });
                left = left.saturating_sub(4).max(2);
            } else if trick(1) && !has("ward") {
                foes.push(group(&kind.elite, 1, blows));
                left = left.saturating_sub(2).max(2);
            }
        }
        if has("ward") && (last || floor > MIXED) {
            foes.push(RawFoe {
                ward: Some(6),
                spread: Some(0),
                ..group(&kind.elite, 1, Vec::new())
            });
            left = left.max(4) - 1;
        }
        if trick(2) && h == archers {
            let blow = dice.of(&second.messenger_blows).clone();
            foes.push(group(&second.messenger, 2, vec![blow]));
            left = left.saturating_sub(2).max(2);
        }
        let plain = if h == 0 && !last { second } else { kind };
        foes.push(group(&plain.plain, left, own.clone()));
    }
    let far = |s: &&Cell| paces(**s, room.start) > 20 && halls.iter().all(|&h| paces(**s, h) > 17);
    if floor > 20
        && !new
        && dice.below(3) == 0
        && let Some(&at) = room.sides.iter().find(far)
    {
        foes.push(RawFoe {
            monster: second.plain.clone(),
            amount: 3,
            at,
            blows: own,
            ..Default::default()
        });
    }
    foes
}

/// One of `raw.strong`, alone in the last hall, and a few on the way to it.
fn strong(
    raw: &Raw,
    (who, blows): (&str, &[String]),
    n: usize,
    room: &Room,
    made: &Made,
) -> Vec<RawFoe> {
    let (last, before) = room.halls.split_last().unwrap();
    let mut foes: Vec<RawFoe> = (before.iter())
        .map(|&at| RawFoe {
            monster: raw.kinds[made.kinds[0]].plain.clone(),
            amount: 3,
            at,
            ..Default::default()
        })
        .collect();
    foes.push(RawFoe {
        monster: who.into(),
        amount: 1,
        at: *last,
        life: Some((560 + 70 * n as u32).min(1100)),
        strength: Some((108 + 2 * n as u32).min(125)),
        blows: blows.to_vec(),
        ..Default::default()
    });
    foes
}

/// Makes the floors and puts their monsters among `monsters`.
pub(crate) fn load(
    monsters: &mut HashMap<String, Monster>,
    words: &Words,
    map: impl Fn(&str, &str) -> Result<MapId, String>,
) -> Result<Vec<Floor>, String> {
    let raw: Raw = parse("tower.toml")?;
    let Rooms { rooms } = parse("tower_rooms.toml")?;
    if rooms.len() != KINGS || raw.kings.len() != FLOORS / KINGS {
        return Err("tower.toml: too few rooms or kings".into());
    }
    if let Some(i) = rooms.iter().position(|r| r.halls.is_empty()) {
        return Err(format!("tower_rooms.toml: room {} has no hall", i + 1));
    }
    let all_strong: Vec<(&String, &Vec<String>)> = raw.strong.iter().collect();
    let mut came: Vec<usize> = Vec::new();
    let mut made: Vec<Made> = Vec::new();
    let mut floors = Vec::new();
    for floor in 1..=FLOORS {
        let level = level(floor as u32);
        if floor.is_multiple_of(KINGS) {
            let i = floor / KINGS - 1;
            let king = &raw.kings[i];
            floors.push(Floor {
                map: map("tower.toml", &king_key(i))?,
                start: king.start,
                end: king.end,
                foes: people(&raw, monsters, words, floor, level, &king.foes, &[])?,
                no_jump: king.no_jump,
            });
            made.push(Made::default());
            continue;
        }
        let i = (floor - 1) % KINGS;
        let room = &rooms[i];
        let look = (LOOKS.iter().position(|l| *l == room.look))
            .ok_or_else(|| format!("tower_rooms.toml: no look {}", room.look))?;
        let mut dice = Dice(floor as u64);
        let last = made.last().cloned().unwrap_or_default();
        let before = floor
            .checked_sub(KINGS + 1)
            .map_or(Made::default(), |b| made[b].clone());
        let mut this = Made {
            twists: twists(&mut dice, floor, look, &last, &before),
            kinds: Vec::new(),
        };
        for _ in 0..if floor > 20 { 1 + dice.below(2) } else { 1 } {
            let left: Vec<usize> = (0..raw.kinds.len())
                .filter(|k| ![&last, &before, &this].iter().any(|m| m.kinds.contains(k)))
                .collect();
            this.kinds.extend(dice.pick(&left, |_| 1));
        }
        let foes = if floor.is_multiple_of(STRONG) {
            let rested: Vec<usize> = (0..all_strong.len())
                .filter(|s| !came.iter().rev().take(STRONG_REST).any(|c| c == s))
                .collect();
            let who = rested[dice.below(rested.len())];
            came.push(who);
            let (name, blows) = all_strong[who];
            strong(&raw, (name, blows), floor / STRONG, room, &this)
        } else {
            company(&raw, &mut dice, floor, room, &this)
        };
        let fire: Vec<String> = (this.twists.iter())
            .flat_map(|&t| TWISTS[t].fire)
            .map(|b| b.to_string())
            .collect();
        // Those who stand off in a side way have no fire of their own.
        let burns = if fire.is_empty() {
            &[][..]
        } else {
            &room.halls
        };
        floors.push(Floor {
            map: map("tower.toml", &room_key(i))?,
            start: room.start,
            end: room.end,
            foes: people(
                &raw,
                monsters,
                words,
                floor,
                level,
                &foes,
                &[(burns, &fire)],
            )?,
            no_jump: this.twists.iter().any(|&t| TWISTS[t].name == "no_jump"),
        });
        made.push(this);
    }
    Ok(floors)
}

/// Makes `foes` as strong as `level` among `monsters`, those of the halls in `fires` with the
/// hall's blows.
fn people(
    raw: &Raw,
    monsters: &mut HashMap<String, Monster>,
    words: &Words,
    floor: usize,
    level: u32,
    foes: &[RawFoe],
    fires: &[(&[Cell], &[String])],
) -> Result<Vec<Foe>, String> {
    let file = format!("tower.toml: floor {floor}");
    let key = |k: usize| format!("{KEY}{floor}_{k}");
    let mut there = Vec::new();
    for (k, foe) in foes.iter().enumerate() {
        let base = (monsters.get(&foe.monster))
            .ok_or_else(|| format!("{file}: no monster {}", foe.monster))?;
        let blow = |name: &String| {
            (raw.blows.get(name).copied()).ok_or_else(|| format!("{file}: no blow {name}"))
        };
        let mut blows = foe.blows.iter().map(blow).collect::<Result<Vec<_>, _>>()?;
        for (i, phase) in foe.phases.iter().enumerate() {
            let until = foe.phases.get(i + 1).map_or(0, |next| next.from);
            for name in &phase.blows {
                blows.push(Blow {
                    life: (until, phase.from),
                    ..blow(name)?
                });
            }
        }
        for (_, fire) in fires.iter().filter(|(halls, _)| halls.contains(&foe.at)) {
            for name in *fire {
                blows.push(blow(name)?);
            }
        }
        if base.messenger && !blows.iter().any(|b| !b.falls && b.hall.is_none()) {
            return Err(format!("{file}: a messenger without a blow"));
        }
        if blows
            .iter()
            .any(|b| matches!(b.hall, Some(Hall::Wander(by)) if by < 1.0))
        {
            return Err(format!("{file}: a light that stands still"));
        }
        if foe.raised_by.is_some_and(|by| by == 0 || by > foes.len()) {
            return Err(format!("{file}: raised by nobody"));
        }
        let ((life, attack), (was_life, was_attack)) = (plain(level), plain(base.level));
        let share = |given: Option<u32>, own: f32| given.map_or(own, |p| p as f32 / 100.0);
        let life = life * share(foe.life, base.life as f32 / was_life);
        let least = attack * share(foe.strength, base.attack.0 as f32 / was_attack);
        let made = Monster {
            key: key(k),
            name: match &foe.name {
                Some(name) => words.get(name)?,
                None => base.name.clone(),
            },
            level,
            life: life as u32,
            attack: (least as u32, (least * 1.1) as u32),
            // Keep packs from spotting an idle hero at the entrance of compact rooms.
            sight: base.sight.min(16),
            blows,
            raised_by: foe.raised_by.map(|by| key(by - 1)),
            ward: foe.ward,
            king: None,
            drops: Vec::new(),
            ..base.clone()
        };
        monsters.insert(made.key.clone(), made);
        let alone = foe.amount == 1 && foe.spread.is_none();
        there.push(Foe {
            monster: key(k),
            amount: foe.amount,
            at: foe.at,
            spread: if alone { 0 } else { foe.spread.unwrap_or(4) },
        });
    }
    Ok(there)
}
