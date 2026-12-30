//! Fighting as the server decides it: blows and spells, whom they reach and what they do, and
//! what they leave on heroes and monsters. A client asks to swing or cast; what comes of it is
//! worked out here and told to everyone who sees it.

mod flames;
mod marked;
mod placed;

use std::time::Duration;

use glam::{IVec2, Vec2};
use net::{Aim, Displacement, Down, SkillImpact, Target};
use rules::gear::{Gear, Inventory};
use rules::geo::{self, paces};
use rules::hero::{self, Look, Profession, Stats, mitigate};
use rules::lesson::Lesson;
use rules::skill::*;
use rules::status::{Poison, Status, Ult};
use rules::tree::Gifts;

use super::{Player, World};
pub(super) use flames::Fire;
pub(super) use placed::Placed;

/// What a client's clock may run ahead of the server's.
pub(super) const SLACK_MS: f64 = 80.0;
/// How long after a Shadow Step through an enemy a Q still opens a wound in it.
const PIERCED_MS: f64 = 2500.0;
/// First half second of ShieldBlock stops any blow whole; a timed parry empowers Dash for this long.
const PARRY_MS: f64 = 500.0;
const PARRY_HOLD_MS: f64 = 4000.0;
const PARRY_STUN_SECS: u32 = 2;
/// Bow damage scales from two-thirds beside the foe to full at 8 cells; a jump shoots as near for 1 s.
const BOW_NEAR: u64 = 67;
const BOW_FAR: i32 = 8;
const JUMP_BOW_MS: f64 = 1000.0;
/// The most a wound takes from a king, or in the tower, in normal blows; from others at least one.
const MOST_WOUND: u32 = 3;
/// How early a spell may be heard, the one before it having come late, and still be cast.
const EARLY_MS: f64 = 300.0;
/// What a role may have moved since the client aimed.
const SLACK_CELLS: i32 = 2;
/// An arrow's flight, a world pixel.
const ARROW_MS_PER_PIXEL: f64 = 0.7;

/// What the tree's chances leave: a bleed's bites a second apart, and a slow.
const BLEED_BITES: u32 = 3;
const BLEED_EVERY_MS: f64 = 1000.0;
const SLOW_MS: f64 = 3000.0;
/// How long a hit, given or taken, keeps a hero in the fight.
const FIGHT_MS: f64 = 10_000.0;
/// Percent of its caster's mana that a monster gives back which Thunder strikes down.
const THUNDER_GIVES: u32 = 10;
/// Percent that heroes take off each other's blows, so a duel leaves time to answer.
const AMONG_HEROES: u32 = 25;
/// The same for spells, which no luck dodges and no armor softens much.
const SPELLS_AMONG_HEROES: u32 = 50;
/// Percent that a skill heals or shields less while its target fights another hero: a friend, and
/// its caster, who else could not be felled alone.
const HEALS_LESS: u32 = 50;
const HEALS_SELF_LESS: u32 = 67;
/// What one hero does to another beyond this percent of its full life at once counts only
/// `SHOCK_LEFT` percent, and `SHOCK_MS` give it all back: nobody falls before it can answer.
const SHOCK: u32 = 25;
const SHOCK_MS: f64 = 2000.0;
const SHOCK_LEFT: u32 = 33;
/// Percent of its life that a boss grows by with each of a team who strikes it, but the first.
const BOSS_GROWS: u64 = 60;
/// Once held by a skill, none may hold it again until this long after.
const STEADY_MS: f64 = 3000.0;
/// Chance in 100 that Lucky Time doubles a blow, or takes away one on its hero.
const LUCK: u32 = 5;
/// How near one who prays shares Lucky Time.
const LUCK_CELLS: i32 = 3;
/// A foe below this share of its life takes an execute's more.
const EXECUTE_BELOW: u32 = 33;
/// A blow's venom: % of life a bite, a second apart.
const VENOM_SHARE: u32 = 2;
const VENOM_BITES: u32 = 6;
/// Lightning leaps this far for this share of the hit that sent it.
const LEAP_CELLS: i32 = 6;
const LEAP_SHARE: u32 = 60;
/// How far a slain foe's burst reaches.
const BURST_CELLS: i32 = 4;
/// A body thrown into another, or into a wall: it takes this share of the blow that threw it, and
/// so do those it strikes and who stand as near them as `CRASH_REACH`.
const CRASH_SHARE: u32 = 60;
const CRASH_REACH: i32 = 1;
/// How near its way one must stand to be struck by a body pulled past, and the cosine of how
/// far beside its way one kicked still finds another.
const CRASH_WIDTH: f32 = 1.5;
const CRASH_COS: f32 = 0.5;
/// How long they stay down that a body struck, in seconds.
const FALL_SECS: u32 = 1;
/// How long after a monk threw it his next blow finds it helpless, and does this much more to a
/// monster, and to a hero.
const ALOFT_MS: f64 = 1200.0;
const ALOFT_MORE: [i32; 2] = [33, 80];
/// What the tree's chances set off lands this long after, a double strike's second blow too.
const ECHO_MS: f64 = 180.0;
/// A last breath comes once in this long.
const LAST_BREATH_MS: f64 = 180_000.0;
/// The silver carried that wealth gives all of its damage for.
const WEALTH: u32 = 1_500_000;
/// How long a shield of healing past full life lasts.
const OVERFLOW_MS: f64 = 10_000.0;
/// Life and mana regeneration come this often.
const REGEN_MS: f64 = 5000.0;
/// What a ninja's blows do while its epic weapons are out, in percent.
const EPIC_STRENGTH: u32 = 120;
/// Most of a cooldown the tree may take off.
const MOST_COOLDOWN_CUT: i32 = 60;

#[derive(Clone, Copy)]
pub(super) struct Roll {
    damage: u32,
    critical: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Blow {
    Melee(f64),
    Shot(Roll),
}

fn scaled(damage: u32, scale: f64) -> u32 {
    (f64::from(damage) * scale).round() as u32
}

/// Something on its way that lands later.
pub(super) enum Pending {
    /// A hero's normal blow: it lands if `target` is still within `reach` of `from`; a shot
    /// was settled when loosed.
    Blow {
        by: u32,
        target: Target,
        damage: Blow,
        from: IVec2,
        reach: i32,
        knife: bool,
    },
    /// A rope thrown from `from` along `way` has flown so many cells.
    Rope {
        by: u32,
        from: Vec2,
        way: Vec2,
        flown: f32,
    },
    /// A round reaches the keg it was shot at.
    Keg {
        by: u32,
        at: IVec2,
    },
    /// A monster's swing, a guard's maybe at another monster.
    MonsterBlow {
        monster: u32,
        target: Target,
    },
    Marked(marked::Marked),
    /// `king` comes where its last aide fell.
    King {
        king: &'static str,
        map: net::MapId,
        cell: IVec2,
    },
    /// A spell hurting or helping where it lands.
    Spell(Box<Spell>),
    /// Blades in flight.
    Throw(Box<Throw>),
    /// A thrown body meets another, or a wall.
    Crash {
        by: u32,
        spell: (u32, usize),
        thrown: Target,
        into: Vec<Target>,
        damage: Roll,
    },
    /// Mortal Drag pulls its target behind the caster.
    Drag {
        by: u32,
        target: Target,
        to: IVec2,
    },
    /// A spell heard before its caster was free of its last.
    Cast {
        by: u32,
        skill: u32,
        aim: Aim,
        from: net::Point,
    },
}

pub(super) struct Spell {
    by: u32,
    id: u32,
    level: usize,
    aim: Aim,
    /// Where its caster stood, between cells.
    from: Vec2,
    dest: Option<IVec2>,
    /// Decided when cast (shots, chains); none to choose where it lands.
    targets: Option<Vec<Option<Target>>>,
    /// The blow it was settled at, for chains and sparks.
    settled: Option<Roll>,
    swing_scale: f64,
    pulses: u32,
    gap: f64,
    /// Those a skill shot or blades hit on their way so far.
    met: Vec<Target>,
    /// The vortex's blades in hand, not those it throws.
    held: bool,
}

/// What `spell` threw from where it left, `toward` so many radians.
pub(super) struct Throw {
    spell: Spell,
    toward: f32,
    /// The cell its caster was on.
    cell: IVec2,
    /// The frame of its art it is on.
    frame: u32,
    /// Whether it hit any.
    hit: bool,
    /// Where its hero leapt from, off that cell.
    leap: Vec2,
    /// How far its hero had gone from there by the last frame, in cells.
    moved: Vec2,
}

impl Spell {
    fn new(by: u32, id: u32, level: usize, aim: Aim, from: IVec2) -> Self {
        Self {
            by,
            id,
            level,
            aim,
            from: from.as_vec2(),
            dest: None,
            targets: None,
            settled: None,
            swing_scale: 1.0,
            pulses: 1,
            gap: 0.0,
            met: Vec::new(),
            held: false,
        }
    }

    /// The cell its caster stood on.
    fn stood(&self) -> IVec2 {
        self.from.round().as_ivec2()
    }
}

/// What a hero's fighting state is besides its saved numbers.
pub(super) struct Fighter {
    pub status: Status,
    pub next_swing: f64,
    pub next_cast: f64,
    /// Whom the chain of kegs going off has struck.
    blasted: Vec<Target>,
    visible: net::Effects,
    /// Whom Fatal Strike flashed to of late, and when.
    pub struck: Vec<(Target, f64)>,
    /// Through whom Shadow Step went, and until when a Q opens a wound in it.
    pub pierced: Vec<(Target, f64)>,
    /// When its steed last charged or regained vigor, and when it was last winded.
    pub vigor_at: f64,
    pub winded_at: f64,
    /// Who poisons it, for whose blow the poison's bites are.
    pub poisoner: Option<u32>,
    pub bleed: Option<Bleed>,
    /// Which way it last went or struck.
    pub front: f32,
    /// `Status::wounded_until` has not come.
    wounded: bool,
    /// Its blows since its last Sweep, and since its last Windstorm.
    swept: u32,
    stormed: u32,
    /// Remaining total life and mana each potion still gives, the parts left and when the next is.
    pub potions: [Option<(u32, u32, u32, f64)>; 2],
    pub steady_at: f64,
    /// No ailment takes hold of it until then (Serenity).
    pub clear_until: f64,
    /// ShieldBlock's opening parry window: stops any blow whole until then.
    pub parry_until: f64,
    /// When the hero's last jump landed: bow shots count as point-blank for a second after.
    pub jumped_at: f64,
    /// As `Marks::aloft`.
    pub aloft: Option<(u32, f64)>,
    /// Who hurt it of late, how much of the most that counts in full, and when.
    shocks: Vec<(u32, f64, f64)>,
    /// It is in a fight until then: hit, or hitting, of late.
    pub fights_until: f64,
    /// And in one with another hero or a guard until then, where there is a law.
    pub duels_until: f64,
    /// Until when it counts as one who strikes others itself, monsters or heroes, or heals one who does.
    pub strikes_until: f64,
    /// The same, for heroes out in the world alone.
    pub attacks_until: f64,
    /// It prays for Lucky Time as long as it holds its pose.
    pub praying: bool,
    /// Its player held Ctrl for its last blow or spell: guards are fair game to it.
    pub guards: bool,
    pub regen_at: f64,
    /// What its client was last told.
    pub sent: Option<(Status, [u64; 4])>,
}

impl Fighter {
    /// A swing at `now`, letting go `free` ms on: counted from when it was due, so what came late
    /// doesn't hold up the next.
    fn swung(&mut self, now: f64, gap: f64, free: f64) {
        let due = if (now - self.next_swing).abs() <= SLACK_MS {
            self.next_swing
        } else {
            now
        };
        self.next_swing = due + gap;
        self.next_cast = self.next_cast.max(now + free);
        self.status.cylinder.hold(now, now + gap);
        self.status.invisible_until = 0.0;
    }

    /// Its steed charges, spending `vigor`.
    pub(super) fn spend_vigor(&mut self, vigor: u32, now: f64) {
        let st = &mut self.status;
        st.vigor = st.vigor.saturating_sub(vigor);
        if !st.winded && st.vigor < rules::gear::CHARGE_VIGOR {
            (st.winded, self.winded_at) = (true, now);
        }
        self.vigor_at = now;
    }

    /// Nothing ails it any more.
    pub(super) fn cleanse(&mut self) {
        self.status.cleanse();
        (self.poisoner, self.bleed) = (None, None);
    }

    #[cfg(test)]
    pub fn rest(&mut self) {
        (self.next_swing, self.next_cast) = (0.0, 0.0);
        self.shocks.clear();
    }

    /// Whether neither its last cast nor skill `id`'s own cooldown keeps it from casting it.
    fn ready(&self, id: u32, now: f64) -> bool {
        now + SLACK_MS >= self.status.cooldown(wait(id)).max(self.next_cast)
    }

    /// A spell cast at `now`, holding its caster for `root` ms.
    fn chanted(&mut self, now: f64, sort: u32, root: f64) {
        self.next_cast = now + next_cast_ms(sort, root);
        self.next_swing = self.next_swing.max(now + root);
        self.status.cylinder.hold(now, now + root);
        self.status.invisible_until = 0.0;
    }

    pub fn new(now: f64) -> Self {
        Self {
            visible: net::Effects::default(),
            status: Status::default(),
            next_swing: 0.0,
            next_cast: 0.0,
            blasted: Vec::new(),
            struck: Vec::new(),
            vigor_at: now,
            winded_at: f64::NEG_INFINITY,
            poisoner: None,
            bleed: None,
            front: 0.0,
            wounded: false,
            swept: 0,
            stormed: 0,
            potions: [None; 2],
            steady_at: 0.0,
            pierced: Vec::new(),
            clear_until: 0.0,
            parry_until: 0.0,
            jumped_at: f64::NEG_INFINITY,
            aloft: None,
            shocks: Vec::new(),
            fights_until: 0.0,
            duels_until: 0.0,
            strikes_until: 0.0,
            attacks_until: 0.0,
            praying: false,
            guards: false,
            regen_at: now,
            sent: None,
        }
    }

    /// Its hero, gone since `left`, comes back: what it cast and what holds it went on
    /// meanwhile, but its luck, its steed and what gnaws at it stood still.
    pub(super) fn back(&mut self, left: f64, now: f64) {
        let st = &mut self.status;
        st.luck = rules::status::Luck::new(st.luck.left(left), now);
        st.mounted = false;
        for next in [
            st.poison.as_mut().map(|p| &mut p.next),
            self.bleed.as_mut().map(|b| &mut b.next),
        ]
        .into_iter()
        .flatten()
        {
            *next += now - left;
        }
        (self.vigor_at, self.regen_at, self.praying) = (now, now, false);
        (self.sent, self.visible) = (None, net::Effects::default());
    }

    /// What is left of hero `by`'s blow of `damage` on this one of `max` life: see `SHOCK`.
    fn shock(&mut self, by: u32, damage: u32, max: u32, now: f64) -> u32 {
        let most = f64::from(max) * f64::from(SHOCK) / 100.0;
        self.shocks.retain(|s| now - s.2 < SHOCK_MS);
        let old = self.shocks.iter().position(|s| s.0 == by);
        let had = old.map_or(0.0, |i| {
            let (_, had, at) = self.shocks.swap_remove(i);
            (had - most * (now - at) / SHOCK_MS).max(0.0)
        });
        let full = f64::from(damage).min((most - had).max(0.0));
        self.shocks.push((by, had + full, now));
        let over = f64::from(damage) - full;
        ((full + over * f64::from(SHOCK_LEFT) / 100.0).round() as u32).max(1)
    }

    /// Settles potion ticks due by `now`, distributing remainders so the scaled total is exact.
    pub fn tick_potions(&mut self, now: f64) -> [u32; 2] {
        let mut drunk = [0, 0];
        for slot in &mut self.potions {
            while let Some((hp, mp, left, next)) = slot
                && *next <= now
            {
                let give_hp = (*hp).div_ceil(*left);
                let give_mp = (*mp).div_ceil(*left);
                *hp -= give_hp;
                *mp -= give_mp;
                drunk = [drunk[0] + give_hp, drunk[1] + give_mp];
                *next += rules::gear::POTION_EVERY_MS;
                *left -= 1;
                if *left == 0 {
                    *slot = None;
                }
            }
        }
        drunk
    }
}

/// What spells and poisons leave on a monster.
#[derive(Default)]
pub(super) struct Marks {
    pub poison: Option<(Poison, u32)>,
    pub black_spot_until: f64,
    pub bleed: Option<Bleed>,
    pub slow_until: f64,
    pub sundered: rules::edge::Broken,
    /// As `Status::dared`.
    pub dared: Option<(u32, u32, f64)>,
    pub steady_at: f64,
    /// The monk who threw it, for whose next blow it is helpless until then.
    pub aloft: Option<(u32, f64)>,
}

impl Marks {
    pub fn ailing(&self) -> bool {
        self.poison.is_some() || self.bleed.is_some()
    }
}

/// Bleeding: `bite` life each `BLEED_EVERY_MS`, `left` more times, for hero `by`'s blow.
#[derive(Clone, Copy)]
pub(super) struct Bleed {
    pub bite: u32,
    pub left: u32,
    pub next: f64,
    pub by: u32,
}

impl Bleed {
    /// `harm` more of it by hero `by`, with what the last one had left.
    fn deeper(old: Option<Self>, harm: u32, by: u32, now: f64) -> Self {
        let left = old.map_or(0, |b| b.bite * b.left);
        Self {
            bite: (left + harm).div_ceil(BLEED_BITES),
            left: BLEED_BITES,
            next: old.map_or(now + BLEED_EVERY_MS, |b| b.next),
            by,
        }
    }

    /// Its bite and whose it is, if one is due by `now`.
    fn tick(bleed: &mut Option<Self>, now: f64) -> Option<(u32, u32)> {
        let b = bleed.as_mut().filter(|b| now >= b.next)?;
        b.next += BLEED_EVERY_MS;
        b.left -= 1;
        let bite = (b.bite, b.by);
        if b.left == 0 {
            *bleed = None;
        }
        Some(bite)
    }
}

/// A skill's level and its numbers there.
type Known = (usize, &'static data::Skill, &'static data::Rank);

fn skill(id: u32) -> Option<&'static data::Skill> {
    data::get().skill_of(id)
}

/// What its class, level, gear, subclasses and passive tree make of a hero: kept with it, as
/// every blow asks for it many times.
#[derive(Debug, PartialEq)]
pub(super) struct Fit {
    /// What it wears, without its bag.
    worn: Inventory,
    stats: Stats,
    gifts: Gifts,
    /// What the weapons in its hands do besides.
    edges: Vec<data::Edge>,
}

impl Fit {
    pub(super) fn of(hero: &net::Hero) -> Self {
        let worn = Inventory::from_stacks(&[], &hero.worn, &hero.alt, hero.alt_on);
        let (stats, gifts) = hero::stats_and_gifts(
            Profession(hero.profession),
            hero.level,
            worn.worn_items(),
            &hero.subclasses,
            &hero.tree,
            &hero.tower,
        );
        let mut edges: Vec<_> = worn.worn_items().filter_map(|i| i.edge).collect();
        edges.dedup();
        Self {
            stats,
            gifts,
            edges,
            worn,
        }
    }
}

impl Player {
    /// To call after each change of what `Fit` is made of.
    pub(super) fn refit(&mut self) {
        self.fit = Fit::of(&self.hero);
        let st = &mut self.fight.status;
        if st.fly_until != 0.0 && self.fit.worn.bow().is_none() {
            st.fly_until = 0.0;
            st.turn_off(FLY);
        }
    }

    fn fitted(&self) -> &Fit {
        debug_assert!(self.fit == Fit::of(&self.hero), "changed without a refit");
        &self.fit
    }

    pub(super) fn effects(&self, now: f64) -> net::Effects {
        let mut effects = net::Effects::at(&self.fight.status, now);
        if effects.mounted {
            effects.mount_speed = self.worn().mount_speed(&self.hero.subclasses);
        }
        let max_hp = u64::from(self.stats().max_hp.max(1));
        let percent = |of: u32| (u64::from(of) * 100).div_ceil(max_hp).min(100) as u8;
        effects.life = percent(self.hero.hp);
        effects.shield = percent(self.fight.status.barrier(now).unwrap_or(0));
        effects
    }

    pub(super) fn inv(&self) -> Inventory {
        Inventory {
            perseveres: self.known(PERSEVERANCE_ID).is_some(),
            epic: self.fight.status.epic,
            ..Inventory::from_stacks(
                &self.hero.bag,
                &self.hero.worn,
                &self.hero.alt,
                self.hero.alt_on,
            )
        }
    }

    /// Equipped slots only (no bag scan, no copy), for read-only combat/tick checks.
    pub(super) fn worn(&self) -> &Inventory {
        &self.fitted().worn
    }

    pub(super) fn hands(&self) -> impl Iterator<Item = u32> + Clone + use<> {
        self.fitted().worn.hands_with(self.fight.status.epic)
    }

    pub(super) fn set_inv(&mut self, inv: &Inventory) {
        (self.hero.bag, self.hero.worn, self.hero.alt) = inv.stacks();
        self.hero.alt_on = inv.alt_on;
        self.refit();
        self.dirty = true;
    }

    pub(super) fn profession(&self) -> Profession {
        Profession(self.hero.profession)
    }

    pub(super) fn stats(&self) -> Stats {
        self.fitted().stats
    }

    fn has(&self, edge: data::Edge) -> bool {
        self.fitted().edges.contains(&edge)
    }

    pub(super) fn gifts(&self) -> &Gifts {
        &self.fitted().gifts
    }

    /// What its subclasses and passive tree give of `gift`, for what it wears.
    pub(super) fn gift(&self, gift: data::Gift) -> i32 {
        self.gifts()[gift]
    }

    /// `gift` as a share of 100: none below 0, all above 100.
    pub(super) fn share(&self, gift: data::Gift) -> u32 {
        self.gift(gift).clamp(0, 100) as u32
    }

    /// Whether it is in a fight with another hero, in the arena too.
    fn among_heroes(&self, now: f64) -> bool {
        now < self.fight.duels_until || self.bout.is_some()
    }

    /// What a skill's healing or shield of `amount` is to it now, `own` if it is its own.
    fn helped(&self, amount: u32, own: bool, now: f64) -> u32 {
        match own {
            _ if !self.among_heroes(now) => amount,
            true => reduce(amount, HEALS_SELF_LESS),
            false => reduce(amount, HEALS_LESS),
        }
    }

    /// Gives it back so much life and mana, to its most.
    pub(super) fn restore(&mut self, hp: u32, mp: u32) {
        let hp = match self.fight.wounded {
            true => reduce(hp, rules::edge::WOUND),
            false => hp,
        };
        let hero = &mut self.hero;
        (hero.hp, hero.mp) = (hero.hp.saturating_add(hp), hero.mp.saturating_add(mp));
        self.fit_life();
        self.dirty = true;
    }

    /// Pays for casting `s`, which holds it for a while and then waits.
    fn pay_for(&mut self, id: u32, s: &data::Skill, rank: &data::Rank, now: f64) {
        self.hero.mp -= rank.mana;
        self.gesture = 0;
        self.dirty = true;
        self.start_cooldown(id, s, rank, now);
    }

    fn start_cooldown(&mut self, id: u32, s: &data::Skill, rank: &data::Rank, now: f64) {
        let least = if id == WHIRLWIND_KICK_ID { 1500.0 } else { 0.0 };
        let ready = now + self.cooldown(rank.cooldown).max(least);
        self.fight
            .chanted(now, s.sort, root_ms(id, s.sort, s.represent, rank));
        self.fight.status.cool(wait(id), ready);
    }

    /// Shadow Step waits from when its shadow is gone.
    fn fade_shadow(&mut self, now: f64) {
        let st = &mut self.fight.status;
        if st.shadow.is_some() && st.shadow(now).is_none() {
            st.drop_shadow();
            if let Some((_, _, rank)) = self.known(SHADOW_STEP) {
                let until = now + self.cooldown(rank.cooldown);
                self.fight.status.cool(SHADOW_STEP, until);
            }
        }
    }

    /// `ms` less what its cooldown reduction takes off.
    pub(super) fn cooldown(&self, ms: f64) -> f64 {
        let cut = self
            .gift(data::Gift::CooldownReduction)
            .clamp(0, MOST_COOLDOWN_CUT);
        ms * f64::from(100 - cut) / 100.0
    }

    /// A skill it knows: its level and its numbers there.
    pub(super) fn known(&self, id: u32) -> Option<Known> {
        let &(_, level) = (self.hero.skills.iter()).find(|&&(kind, _)| kind == base(id))?;
        let s = skill(id)?;
        Some((level, s, s.ranks.get(level)?))
    }

    /// How it looks: a ghost, the assassin's suit, or its clothes.
    pub(super) fn derived_look(&self, now: f64) -> Look {
        let inv = Inventory {
            epic: self.fight.status.epic,
            ..*self.worn()
        };
        let ghost = self.dead() && now >= self.hero.died_at as f64 + hero::GHOST_MS;
        hero::effective_look(
            &inv,
            self.hero.body,
            self.hero.hair,
            ghost,
            self.fight.status.mounted,
        )
    }

    /// Whether it may cast a skill it knows: passives fire by themselves, and the hands and
    /// form must be right.
    fn can_cast(&self, level: usize, s: &data::Skill) -> bool {
        if passive(s) || (self.hero.map.key() == "market" && !s.market) {
            return false;
        }
        if !held(s.weapon, self.hands()) {
            return false;
        }
        let arrows = if s.weapon == 500 {
            arrows_per_cast(s.represent, level)
        } else {
            0
        };
        arrows == 0
            || self
                .inv()
                .available_arrows(self.profession(), self.hero.level, arrows, |i| {
                    self.is_offered(i)
                })
                .is_some_and(|stack| stack.amount >= arrows)
    }

    fn holds(&self, family: u32) -> bool {
        self.hands().any(|id| id / 1000 == family)
    }
}

/// The whole life of a boss of `kind` that `mates` of one team fight.
fn grown(kind: &data::Monster, mates: usize) -> u64 {
    let more = mates.saturating_sub(1) as u64 * BOSS_GROWS;
    u64::from(kind.life) * (100 + more) / 100
}

impl World {
    fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below(hi.saturating_sub(lo) + 1)
    }

    pub(super) fn target_cell(&self, t: Target) -> Option<IVec2> {
        match t {
            Target::Hero(id) => self.players.get(&id).map(Player::cell),
            Target::Monster(id) => self.monsters.get(&id).map(|m| m.cell),
        }
    }

    /// Where `t` is drawn, between cells: a monster on its way from the cell it left.
    fn target_at(&self, t: Target, now: f64) -> Option<Vec2> {
        let cell = self.target_cell(t)?.as_vec2();
        Some(match t {
            Target::Monster(id) => {
                let m = &self.monsters[&id];
                let gone = ((now - m.stepped) / super::STEP_MS).clamp(0.0, 1.0);
                m.left.as_vec2().lerp(cell, gone as f32)
            }
            Target::Hero(_) => cell,
        })
    }

    /// Where hero `id`, who says it is at `from`, stands: between cells, never more than a step
    /// off the one it's known to be on.
    fn stands(&self, id: u32, from: net::Point) -> Vec2 {
        let (cell, from) = (self.players[&id].cell().as_vec2(), Vec2::from_array(from));
        if (from - cell).abs().cmple(Vec2::ONE).all() {
            from
        } else {
            cell
        }
    }

    fn alive(&self, t: Target) -> bool {
        match t {
            Target::Hero(id) => self.players.get(&id).is_some_and(|p| !p.dead()),
            Target::Monster(id) => self.monsters.get(&id).is_some_and(|m| m.hp > 0),
        }
    }

    /// Whether hero `by` may hurt `t`: it sees it, it lives, and heroes only where they fight
    /// and its PK mode lets it.
    fn hostile(&self, by: u32, t: Target, now: f64) -> bool {
        let Some(p) = self.players.get(&by) else {
            return false;
        };
        match t {
            Target::Monster(m) => {
                p.monsters.contains(&m)
                    && self.monsters.get(&m).is_some_and(|m| {
                        m.hp > 0
                            && m.map == p.hero.map
                            && rules::pk::may_attack_monster(
                                p.hero.pk_mode,
                                m.kind.guard,
                                p.fight.guards || m.duty.after(by),
                            )
                    })
            }
            Target::Hero(q) => {
                q != by
                    && p.heroes.contains(&q)
                    && !p.hero.map.get().peaceful
                    && self
                        .players
                        .get(&q)
                        .is_some_and(|q| q.hurtable(now) && q.hero.map == p.hero.map)
                    && !self.players[&q].unseen.contains(&by)
                    && self.pk_allows(by, q, now)
            }
        }
    }

    /// Whether hero `by`'s PK mode lets it attack hero `q`.
    pub(super) fn pk_allows(&self, by: u32, q: u32, now: f64) -> bool {
        let (Some(p), Some(q)) = (self.players.get(&by), self.players.get(&q)) else {
            return false;
        };
        self.pk_allows_players(p, q, now)
    }

    fn pk_allows_players(&self, p: &Player, q: &Player, now: f64) -> bool {
        if let Some(allowed) = self.arena_allows(p, q, now) {
            return allowed;
        }
        rules::pk::may_attack(
            p.hero.pk_mode,
            p.team.is_some() && p.team == q.team,
            q.infamy(now),
        )
    }

    /// Hero `by` attacked hero `id`: an innocent's attacker's name turns blue, or stays so longer.
    fn pk_attack(&mut self, by: u32, id: u32, now: f64) {
        if by == id
            || !self
                .players
                .get(&id)
                .is_some_and(|q| q.infamy(now).innocent() && !q.lawless() && q.room().is_none())
        {
            return;
        }
        self.turn_criminal(by, now);
    }

    /// Hero `by`'s name starts flashing, or flashes longer.
    pub(super) fn turn_criminal(&mut self, by: u32, now: f64) {
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        if p.dead() {
            return;
        }
        let was = p.infamy(now);
        p.crime_until = now + rules::pk::CRIME_MS;
        if !was.crime {
            let infamy = p.infamy(now);
            self.tell_near(by, Down::Infamy { id: by, infamy });
        }
    }

    /// Hero `by` killed hero `id`, `innocent` as it was: that earns PK points, and a black name
    /// is jailed there and then. Nobody cares what happens in jail or in the arena.
    fn pk_kill(&mut self, by: u32, id: u32, innocent: bool, now: f64) {
        let Some(q) = self.players.get(&id) else {
            return;
        };
        if by == id || q.lawless() || q.room().is_some() {
            return;
        }
        let infamy = q.infamy(now);
        let black = infamy.black();
        let killed = q.hero.name.clone();
        if let Some(p) = self.players.get(&by) {
            let line = net::Line::new("killed_by").with(net::Arg::Name(p.hero.name.clone()));
            q.tell(Down::Notice(line));
        }
        if innocent {
            // Half as many for a pirate.
            let class = |p: &Player| rules::tree::class_of(p.hero.profession);
            let pirate = self.players.get(&by).is_some_and(|p| class(p) == "pirate");
            let points = rules::pk::KILL_POINTS / if pirate { 2 } else { 1 };
            self.earn_pk(by, points, now);
            if let Some(p) = self.players.get(&by) {
                let line = net::Line::new("pk_earned")
                    .with(net::Arg::Name(killed))
                    .with(net::Arg::Number(points))
                    .with(net::Arg::Number(p.hero.pk_points));
                p.tell(Down::Notice(line));
            }
        }
        self.despoil(by, id, infamy, now);
        if black {
            self.send_to_jail(id, now);
        }
    }

    /// Hero `id`, whom `by` killed, drops some of the silver it carries, and with a red or black
    /// name one unbound thing that nobody wears.
    fn despoil(&mut self, by: u32, id: u32, infamy: rules::pk::Infamy, now: f64) {
        let q = &self.players[&id];
        if q.hero.level < rules::pk::LOSES_FROM_LEVEL || now < q.spared_until {
            return;
        }
        let (map, at) = (q.hero.map, q.cell());
        let lost = u64::from(q.hero.silver) * u64::from(rules::pk::silver_lost(infamy)) / 100;
        let mut dropped = Vec::new();
        if let Some(coins) = super::coins(lost as u32) {
            dropped.push((None, coins));
        }
        if infamy.red() || infamy.black() {
            let bag = q.hero.bag.iter().enumerate();
            let loose: Vec<_> = bag
                .filter_map(|(slot, stack)| Some((slot, (*stack)?)))
                .filter(|&(_, stack)| !rules::gear::is_bound(stack))
                .filter(|&(_, [id, ..])| rules::gear::Gear::of(id).is_none())
                .collect();
            if !loose.is_empty() {
                let (slot, [id, _, blessing]) = loose[self.below(loose.len() as u32) as usize];
                dropped.push((Some(slot), [id, 1, blessing]));
            }
        }
        let owner = self.players.get(&by).map(|p| p.hero.name.clone());
        for (slot, stack) in dropped {
            let Some(cell) = self.ground_cell(map, at) else {
                return;
            };
            let gone = self.edit_items(id, |hero| {
                match slot {
                    Some(slot) => {
                        hero.bag[slot] = hero.bag[slot]
                            .filter(|&[_, n, _]| n > 1)
                            .map(|[id, n, blessing]| [id, n - 1, blessing]);
                    }
                    None => hero.silver -= stack[1],
                }
                true
            });
            if !gone {
                return;
            }
            self.put_ground(map, cell, stack, owner.clone(), now);
            let q = self.player(id);
            q.spared_until = now + rules::pk::SPARED_MS;
            q.tell(Down::Notice(match slot {
                Some(_) => net::Line::new("lost_thing").with(net::Arg::Item(stack[0])),
                None => net::Line::new("lost_silver").with(net::Arg::Number(stack[1])),
            }));
        }
    }

    fn earn_pk(&mut self, by: u32, points: u32, now: f64) {
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        p.hero.pk_points = p.hero.pk_points.saturating_add(points);
        p.dirty = true;
        let infamy = p.infamy(now);
        self.tell_near(by, Down::Infamy { id: by, infamy });
    }

    /// A blue name fades, and PK points wear off for as long as the hero is online.
    fn pk_tick(&mut self, id: u32, now: f64) {
        let p = self.player(id);
        let mut changed = false;
        if p.crime_until > 0.0 && now >= p.crime_until {
            p.crime_until = 0.0;
            changed = true;
        }
        if now >= p.pk_decay_at {
            p.pk_decay_at = now + rules::pk::DECAY_MS;
            if p.hero.pk_points > 0 {
                let mut infamy = p.infamy(now);
                let was_black = infamy.black();
                infamy.decay(p.jailed());
                p.hero.pk_points = infamy.points;
                if p.jailed() && was_black && !infamy.black() {
                    p.notice("jail_over");
                }
                p.dirty = true;
                changed = true;
            }
        }
        if changed {
            let infamy = p.infamy(now);
            self.tell_near(id, Down::Infamy { id, infamy });
        }
    }

    /// The roles hero `by` may hurt, each as the way it is drawn walking: a monster from the
    /// cell it left to where it is until its step is done.
    fn hostiles(&self, by: u32, now: f64) -> impl Iterator<Item = (Target, Vec2, Vec2)> + '_ {
        let p = &self.players[&by];
        let map = p.hero.map;
        let mode = p.hero.pk_mode;
        let guards = p.fight.guards;
        let pvp = !map.get().peaceful;
        let monsters = p.monsters.iter().filter_map(move |&id| {
            let m = self.monsters.get(&id)?;
            if m.hp == 0
                || m.map != map
                || !rules::pk::may_attack_monster(mode, m.kind.guard, guards || m.duty.after(by))
            {
                return None;
            }
            let cell = m.cell;
            let left = if now - m.stepped < super::STEP_MS {
                m.left
            } else {
                cell
            };
            Some((Target::Monster(id), left.as_vec2(), cell.as_vec2()))
        });
        let heroes = p.heroes.iter().filter_map(move |&id| {
            if !pvp || id == by {
                return None;
            }
            let q = self.players.get(&id)?;
            if !q.hurtable(now)
                || q.unseen.contains(&by)
                || q.hero.map != map
                || !self.pk_allows_players(p, q, now)
            {
                return None;
            }
            let cell = q.cell().as_vec2();
            Some((Target::Hero(id), cell, cell))
        });
        monsters.chain(heroes)
    }

    /// Those `by` may hit along the line from `from` toward `at`, nearest first, with how far along.
    fn in_line(
        &self,
        by: u32,
        from: Vec2,
        at: Vec2,
        reach: f32,
        width: f32,
        now: f64,
    ) -> Vec<(Target, f32)> {
        let dir = (at - from).normalize_or_zero();
        geo::in_line(self.hostiles(by, now), from, dir, reach, width)
    }

    fn around(
        &self,
        by: u32,
        centre: Vec2,
        reach: i32,
        limit: usize,
        except: Option<Target>,
        now: f64,
    ) -> Vec<Target> {
        geo::around(self.hostiles(by, now), centre, reach, limit, except)
    }

    fn walkable_line(&mut self, map: data::MapId, from: IVec2, dir: Vec2, steps: i32) -> IVec2 {
        self.map(map);
        let Some(m) = self.maps.get(&map).and_then(Option::as_ref) else {
            return from;
        };
        geo::walkable_line(from, dir, steps, |cell| m.walkable(cell))
    }

    /// Where `target`, thrown from `from` toward `to`, comes to rest: the cell nearest `to` on
    /// the way that's walkable and no other role holds, else where it stands.
    pub(super) fn landing(
        &mut self,
        map: data::MapId,
        target: Target,
        from: IVec2,
        to: IVec2,
    ) -> IVec2 {
        let held = self.holders(map, from, paces(from, to) + 1, Some(target));
        let Some(m) = self.map(map) else {
            return from;
        };
        geo::line(from, to)
            .rev()
            .find(|&c| m.walkable(c) && !held.contains(c))
            .unwrap_or(from)
    }

    pub(super) fn schedule(&mut self, at: f64, what: Pending) {
        // Earliest last, with older blows first to land on a tie.
        let i = self.pending.partition_point(|p| p.0 > at);
        self.pending.insert(i, (at, what));
    }

    fn blow(&mut self, by: u32, share: u32, target: Target, now: f64) -> Roll {
        let resist = match target {
            Target::Hero(_) => self.immunity(target),
            Target::Monster(_) => 0,
        };
        let crit = self.players[&by].gift(data::Gift::CriticalStrike) - resist;
        let critical = crit > 0 && (self.below(100) as i32) < crit;
        self.blow_of(by, share, critical, target, now)
    }

    /// A blow that is `critical` or not whatever its luck, as a pistol's is.
    fn blow_of(&mut self, by: u32, share: u32, critical: bool, target: Target, now: f64) -> Roll {
        let s = self.players[&by].stats();
        let st = &mut self.player(by).fight.status;
        let strength = st.strength(now).unwrap_or(100);
        let might = u64::from(strength) * u64::from(st.might(now)) / 100;
        let mut damage = u64::from(self.range(s.min_attack, s.max_attack)) * u64::from(share) / 100
            * might
            / 100;
        if critical {
            let more = self.players[&by].gift(data::Gift::CriticalDamage).max(-50);
            damage = damage * (150 + more) as u64 / 100;
        }
        damage = damage * self.bow_scale(by, target, now) / 100;
        damage = damage * u64::from(self.fury(by, target)) / 100;
        if self.players[&by].has(data::Edge::Backstab) && self.behind(by, target) {
            damage = damage * u64::from(100 + rules::edge::BACKSTAB) / 100;
        }
        if self.lucky(by, now) {
            damage *= 2;
        }
        Roll {
            damage: damage.clamp(1, u64::from(u32::MAX)) as u32,
            critical,
        }
    }

    /// Whether hero `by` stands behind `target`.
    fn behind(&self, by: u32, target: Target) -> bool {
        let (front, at) = match target {
            Target::Hero(q) => (self.players[&q].fight.front, self.players[&q].cell()),
            Target::Monster(m) => (self.monsters[&m].duty.facing, self.monsters[&m].cell),
        };
        super::sense::behind(front, at, self.players[&by].cell())
    }

    /// How much of its life `target` has left, in percent.
    fn life_left(&self, target: Target) -> u32 {
        let (hp, life) = match target {
            Target::Hero(q) => (self.players[&q].hero.hp, self.players[&q].stats().max_hp),
            Target::Monster(m) => (self.monsters[&m].hp, self.monsters[&m].life),
        };
        (u64::from(hp) * 100 / u64::from(life.max(1))).min(100) as u32
    }

    /// Distance scaling for bows, in percent: two-thirds up close (or within 1 s of a jump),
    /// full from 8 cells on.
    fn bow_scale(&self, by: u32, target: Target, now: f64) -> u64 {
        let p = &self.players[&by];
        if p.worn().bow().is_none() {
            return 100;
        }
        if now < p.fight.jumped_at + JUMP_BOW_MS {
            return BOW_NEAR;
        }
        let dist = self
            .target_cell(target)
            .map_or(BOW_FAR, |at| geo::paces(p.cell(), at))
            .clamp(1, BOW_FAR);
        BOW_NEAR + (100 - BOW_NEAR) * (dist - 1) as u64 / (BOW_FAR - 1) as u64
    }

    /// What the moment makes of hero `by`'s hit on `target`, in percent.
    fn fury(&mut self, by: u32, target: Target) -> u32 {
        use data::Gift::*;
        let p = &self.players[&by];
        let lost = 100 - (u64::from(p.hero.hp) * 100 / u64::from(p.stats().max_hp)).min(100) as i32;
        let coin = i64::from(p.hero.silver.min(WEALTH)) * 100 / i64::from(WEALTH);
        let mut more = p.gift(Berserk) * lost / 100 + p.gift(Wealth) * coin as i32 / 100;
        if p.team.is_none() {
            more += p.gift(LoneWolf);
        }
        if self.low(target) {
            more += p.gift(Execute);
        }
        let (hp, max) = self.life(target);
        if hp == max {
            more += p.gift(Ambush);
        }
        let gamble = p.share(Gamble).min(90);
        let now = self.now();
        let aloft = self.aloft(target);
        if aloft.is_some_and(|a| a.take_if(|a| a.0 == by && now < a.1).is_some()) {
            more += ALOFT_MORE[usize::from(matches!(target, Target::Hero(_)))];
        }
        if gamble > 0 {
            more += self.below(gamble * 5 / 2 + 1) as i32 - gamble as i32;
        }
        (100 + more).max(5) as u32
    }

    /// Whether Lucky Time helps hero `id` this once.
    fn lucky(&mut self, id: u32, now: f64) -> bool {
        self.players[&id].fight.status.luck.on(now) && self.below(100) < LUCK
    }

    /// Whether hero `id`, whose chance is `dodge` in 1,000, dodges a blow from `from`.
    fn dodges(&mut self, id: u32, from: IVec2, dodge: u32) -> bool {
        let dodges = dodge > 0 && self.below(1000) < dodge;
        if dodges {
            let facing = geo::facing(self.players[&id].cell(), from);
            self.tell_near(id, Down::Dodged { id, facing });
        }
        dodges
    }

    /// Whether Lucky Time takes away a blow from `from` on hero `id`.
    fn luck_spares(&mut self, id: u32, from: Option<IVec2>, now: f64) -> bool {
        let spares = self.lucky(id, now);
        if spares {
            let cell = self.players[&id].cell();
            let facing = geo::facing(cell, from.unwrap_or(cell));
            self.tell_near(id, Down::Dodged { id, facing });
        }
        spares
    }

    /// Hero `by`'s skill stuns `target`, or keeps it from attacking; bosses and guards, and one
    /// just held, stand it.
    pub(super) fn hold(
        &mut self,
        by: u32,
        target: Target,
        spell: (u32, usize),
        secs: u32,
        disarm: bool,
        now: f64,
    ) {
        if let Target::Monster(m) = target
            && let Some(m) = self.monsters.get(&m)
            && (now < m.marks.steady_at || m.kind.immovable())
        {
            return;
        }
        let impact = SkillImpact::Hold { secs, disarm };
        self.impact(by, target, Some(spell), impact, now);
    }

    /// What hero `by`'s spell or passive leaves on `target`; returns whether it took effect.
    fn impact(
        &mut self,
        by: u32,
        target: Target,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
        now: f64,
    ) -> bool {
        match target {
            Target::Monster(m) => self.mark_monster(by, m, spell, impact, now),
            Target::Hero(q) => self.impact_hero(by, q, spell, impact, now),
        }
    }

    /// The life `target` has, and at most.
    fn life(&self, target: Target) -> (u32, u32) {
        match target {
            Target::Monster(m) => self.monsters.get(&m).map_or((0, 0), |m| (m.hp, m.life)),
            Target::Hero(q) => self
                .players
                .get(&q)
                .map_or((0, 0), |q| (q.hero.hp, q.stats().max_hp)),
        }
    }

    /// Whether `target` is below `EXECUTE_BELOW` of its life.
    fn low(&self, target: Target) -> bool {
        let (hp, max) = self.life(target);
        hp > 0 && u64::from(hp) * 100 < u64::from(max) * u64::from(EXECUTE_BELOW)
    }

    /// Hits `target` for `damage` a moment on, as `skill`: what the tree's chances set off.
    fn echo(&mut self, by: u32, target: Target, skill: u32, damage: u32, now: f64) {
        let Some(cell) = self.target_cell(target) else {
            return;
        };
        let sp = Spell::new(by, skill, 0, Aim::Role(target), cell);
        self.schedule_hit(
            now + ECHO_MS,
            &sp,
            target,
            Some(Roll {
                damage: damage.max(1),
                critical: false,
            }),
        );
    }

    /// Hero `by` struck `target` by its own choice, not by thorns, a counter or an old poison.
    fn attacks(&mut self, by: u32, target: Target, now: f64) {
        let duels = match target {
            Target::Hero(q) => self
                .players
                .get(&q)
                .is_some_and(|p| q != by && !p.lawless()),
            Target::Monster(m) if self.monsters.get(&m).is_some_and(|m| m.kind.passive) => return,
            Target::Monster(_) => false,
        };
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        p.fight.strikes_until = now + FIGHT_MS;
        if duels {
            p.fight.attacks_until = now + FIGHT_MS;
        }
    }

    /// Hero `by`'s hit of `damage` on `target` may send lightning on to the nearest other foe:
    /// `on_hero` instead of it, if that is a hero.
    fn arc(&mut self, by: u32, target: Target, damage: u32, on_hero: u32, now: f64) {
        let chance = (self.players.get(&by)).map_or(0, |p| p.share(data::Gift::ChainLightning));
        if chance == 0 || self.below(100) >= chance {
            return;
        }
        let Some(at) = self.target_cell(target) else {
            return;
        };
        let near = self.around(by, at.as_vec2(), LEAP_CELLS, 1, Some(target), now);
        for next in near {
            let hero = matches!(next, Target::Hero(_));
            let damage = if hero { on_hero } else { damage };
            let damage = scaled(damage, f64::from(LEAP_SHARE) / 100.0);
            self.echo(by, next, LIGHTNING, damage, now);
        }
    }

    /// What hero `by` gets of slaying one that had `life` at `cell`.
    fn reap(&mut self, by: u32, life: u32, cell: IVec2, now: f64) {
        let Some(p) = self.players.get_mut(&by).filter(|p| !p.dead()) else {
            return;
        };
        let max = p.stats();
        let share = |of: u32, g| (u64::from(of) * u64::from(p.share(g)) / 100) as u32;
        let hp = share(max.max_hp, data::Gift::LifeOnKill);
        let mp = share(max.max_mp, data::Gift::ManaOnKill);
        let burst = share(life, data::Gift::SoulBurst);
        if hp > 0 || mp > 0 {
            p.restore(hp, mp);
            self.send_me(by);
        }
        if burst > 0 {
            for target in self.around(by, cell.as_vec2(), BURST_CELLS, geo::MOST, None, now) {
                self.echo(by, target, SOUL_BURST, burst, now);
            }
        }
    }

    /// What hero `by`'s blow of `damage` may leave on `target`: a bleed, a stun or a slow, by
    /// its chances.
    fn after_blow(&mut self, by: u32, target: Target, damage: u32, now: f64) {
        let Some(p) = self.players.get(&by) else {
            return;
        };
        let [bleed, slow] = [data::Gift::Bleed, data::Gift::Slow].map(|g| p.share(g));
        let harm = (u64::from(damage) * u64::from(bleed) / 100) as u32;
        let slow = slow > 0 && self.below(100) < slow;
        self.bleed(by, target, harm, now);
        if slow {
            self.slow(target, now + SLOW_MS);
        }
        self.cut(by, target, damage, now);
    }

    /// `target` bleeds for `harm` more, by hero `by`.
    fn bleed(&mut self, by: u32, target: Target, harm: u32, now: f64) {
        if harm == 0 {
            return;
        }
        match target {
            Target::Monster(id) => {
                let Some(m) = self.monsters.get_mut(&id).filter(|m| m.hp > 0) else {
                    return;
                };
                m.marks.bleed = Some(Bleed::deeper(m.marks.bleed, harm, by, now));
            }
            Target::Hero(id) => {
                let open = |q: &&mut Player| !q.dead() && now >= q.fight.clear_until;
                let Some(q) = self.players.get_mut(&id).filter(open) else {
                    return;
                };
                let harm = mitigate(harm, q.stats().defense);
                q.fight.bleed = Some(Bleed::deeper(q.fight.bleed, harm, by, now));
                q.fight.status.bleeding_until = now + f64::from(BLEED_BITES) * BLEED_EVERY_MS;
            }
        }
    }

    /// `target` walks slower until then.
    fn slow(&mut self, target: Target, until: f64) {
        let now = self.now();
        match target {
            Target::Monster(id) => {
                if let Some(m) = self.monsters.get_mut(&id).filter(|m| !m.kind.immovable()) {
                    m.marks.slow_until = m.marks.slow_until.max(until);
                }
            }
            Target::Hero(id) => {
                if let Some(q) = self.players.get_mut(&id)
                    && !q.dead()
                    && now >= q.fight.clear_until
                {
                    let st = &mut q.fight.status;
                    st.slowed_until = st.slowed_until.max(until);
                }
            }
        }
    }

    /// What the weapons of hero `by` do to `target` besides, with a blow or a skill of `damage`.
    fn cut(&mut self, by: u32, target: Target, damage: u32, now: f64) {
        use data::Edge;
        use rules::edge;
        if !self.alive(target) || !self.players.contains_key(&by) {
            return;
        }
        for edge in self.players[&by].fitted().edges.clone() {
            match edge {
                Edge::Bleed => {
                    let harm = scaled(damage, f64::from(edge::BLEED) / 100.0);
                    self.bleed(by, target, harm, now);
                }
                Edge::Slow => self.slow(target, now + edge::SLOW_MS),
                Edge::Sunder | Edge::Unward | Edge::Wound => match target {
                    // A monster has one defense, for blows and spells alike, and heals nothing.
                    Target::Monster(id) if edge != Edge::Wound => {
                        let m = self.monster(id);
                        m.marks.sundered = edge::broken_again(m.marks.sundered, now);
                    }
                    Target::Hero(id) if now >= self.players[&id].fight.clear_until => {
                        let f = &mut self.player(id).fight;
                        f.wounded |= edge == Edge::Wound;
                        let st = &mut f.status;
                        match edge {
                            Edge::Sunder => st.sundered = edge::broken_again(st.sundered, now),
                            Edge::Unward => st.unwarded = edge::broken_again(st.unwarded, now),
                            _ => st.wounded_until = now + edge::WOUND_MS,
                        }
                    }
                    _ => {}
                },
                Edge::Sweep | Edge::Pierce | Edge::Backstab => {}
            }
        }
    }

    /// Whom hero `by`'s plain blow of `damage` on `target` reaches besides: behind it, or all
    /// round.
    fn reach_on(&mut self, by: u32, target: Target, damage: u32, now: f64) {
        use rules::edge;
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        let cell = p.cell();
        if p.has(data::Edge::Pierce)
            && let Some(at) = self.target_cell(target)
        {
            let far = paces(cell, at) as f32 + edge::PIERCE_CELLS;
            let row = self.in_line(by, cell.as_vec2(), at.as_vec2(), far, LINE_WIDTH, now);
            let past = |t: &Target| {
                *t != target
                    && self
                        .target_cell(*t)
                        .is_some_and(|c| paces(cell, c) >= paces(cell, at))
            };
            let next = row.into_iter().map(|(t, _)| t).find(past);
            if let Some(next) = next.filter(|&t| !self.flies(t, now)) {
                self.echo(by, next, ECHO, damage * edge::PIERCE / 100, now);
            }
        }
        let p = self.player(by);
        if !p.has(data::Edge::Sweep) {
            return;
        }
        p.fight.swept += 1;
        if p.fight.swept < edge::SWEEP_EVERY {
            return;
        }
        p.fight.swept = 0;
        self.tell_near(by, cast_told(by, SWEEP, 0, Aim::Me));
        for next in self.around(
            by,
            cell.as_vec2(),
            edge::SWEEP_CELLS,
            geo::MOST,
            Some(target),
            now,
        ) {
            if !self.flies(next, now) {
                self.echo(by, next, ECHO, damage, now);
            }
        }
    }

    /// Hero `id` took a melee blow of `damage` from `by`: its thorns send a share back, and
    /// its counter may strike back.
    fn strike_back(&mut self, id: u32, by: Target, damage: u32, now: f64) {
        let Some(p) = self.players.get(&id).filter(|p| !p.dead()) else {
            return;
        };
        let thorns = (u64::from(damage) * u64::from(p.share(data::Gift::Thorns)) / 100) as u32;
        let counter = p.share(data::Gift::Counter);
        let back = if counter > 0 && self.below(100) < counter {
            self.blow(id, 100, by, now)
        } else {
            Roll {
                damage: 0,
                critical: false,
            }
        };
        let total = thorns.saturating_add(back.damage);
        if total == 0 {
            return;
        }
        let landed = match by {
            Target::Monster(m) => {
                self.hurt_monster(id, m, total, None, false, false);
                true
            }
            Target::Hero(q) => {
                if self.players.get(&q).is_some_and(|q| q.hurtable(now)) {
                    self.hurt_hero(id, q, total, true, false, now) > 0
                } else {
                    false
                }
            }
        };
        if landed && back.critical {
            self.players[&id].tell(Down::Contact { critical: true });
        }
    }

    /// A poison's `share` with hero `by`'s poison power.
    fn poison_share(&self, by: u32, share: u32) -> u32 {
        let power = self
            .players
            .get(&by)
            .map_or(0, |p| p.gift(data::Gift::PoisonPower));
        (u64::from(share) * (100 + power).max(0) as u64 / 100).min(100) as u32
    }

    /// Immunity (a Chi Master's, the tree's), off the chance of a critical strike on it.
    fn immunity(&self, target: Target) -> i32 {
        match target {
            Target::Hero(q) => (self.players.get(&q)).map_or(0, |q| q.gift(data::Gift::Immunity)),
            Target::Monster(_) => 0,
        }
    }

    /// A spell's damage; skill critical strike (a Warlock's, the tree's) doubles it.
    fn magic_blow(&mut self, by: u32, power: u32, target: Target) -> Roll {
        let now = self.now();
        let p = &self.players[&by];
        let damage = p.stats().magic(power);
        let damage = scaled(damage, f64::from(p.fight.status.might(now)) / 100.0);
        let damage = scaled(damage, f64::from(self.fury(by, target)) / 100.0);
        let p = &self.players[&by];
        let crit = p.gift(data::Gift::SkillCriticalStrike) - self.immunity(target);
        let critical = crit > 0 && (self.below(100) as i32) < crit;
        let damage = if critical {
            damage.saturating_mul(2)
        } else {
            damage
        };
        let damage = if self.lucky(by, now) {
            damage.saturating_mul(2)
        } else {
            damage
        };
        Roll { damage, critical }
    }

    // ---- What happens to monsters ----

    /// Hero `by` strikes monster `id`: a boss in the open grows with each who does of the team
    /// that began.
    fn meets_team(&mut self, id: u32, by: u32) {
        let m = self.monsters.get_mut(&id).unwrap();
        if !m.kind.boss || m.map.copy_of().is_some() || !self.players.contains_key(&by) {
            return;
        }
        m.left(&self.players);
        if !m.foes.contains(&by) {
            m.foes.push(by);
        }
        let team = |f: &u32| self.players.get(f).and_then(|p| p.team);
        let first = team(&m.foes[0]);
        let mates = m
            .foes
            .iter()
            .filter(|f| first.is_some() && team(f) == first);
        let life = grown(m.kind, mates.count());
        if life > u64::from(m.life) {
            // As much of it is left as before, so that nobody comes too late to help.
            let hp = (u64::from(m.hp) * life / u64::from(m.life)) as u32;
            (m.hp, m.life) = (hp, life as u32);
            self.tell_grew(id);
        }
    }

    /// Monster `id` is as big as before once all who fought it have left.
    pub(super) fn shrinks(&mut self, id: u32) {
        let m = self.monsters.get_mut(&id).unwrap();
        m.left(&self.players);
        if m.foes.is_empty() && m.life > m.kind.life {
            let hp = u64::from(m.hp) * u64::from(m.kind.life) / u64::from(m.life);
            (m.hp, m.life) = ((hp as u32).max(1), m.kind.life);
            self.tell_grew(id);
        }
    }

    fn tell_grew(&self, id: u32) {
        let m = &self.monsters[&id];
        let (hp, life) = (m.hp, m.life);
        self.tell_monster_watchers(id, Down::MonsterGrew { id, hp, life });
    }

    pub(super) fn hurt_monster(
        &mut self,
        by: u32,
        id: u32,
        damage: u32,
        from: Option<IVec2>,
        poison: bool,
        fatal: bool,
    ) {
        let now = self.now();
        let Some(m) = self.monsters.get(&id) else {
            return;
        };
        let kind = m.kind;
        if kind.thief {
            return self.hit_thief(by, id);
        }
        // Neither gives anything, nor goes for what hits it as monsters do.
        let guard = kind.guard;
        let passive = kind.passive || guard;
        if damage == 0 || self.monsters[&id].hp == 0 || self.warded(id) {
            return;
        }
        self.meets_team(id, by);
        let m = &self.monsters[&id];
        let defense = rules::edge::left(kind.defense, m.marks.sundered, now);
        let damage = mitigate(damage, defense);
        let dealt = damage.min(if poison { m.hp - 1 } else { m.hp });
        if dealt == 0 {
            return;
        }
        let m = self.monsters.get_mut(&id).unwrap();
        m.hp -= dealt;
        if m.hp == 0 {
            (m.died, m.target, m.noticed, m.returning) = (now, None, None, false);
            m.marks = Marks::default();
            self.busy.insert(id);
        } else if !passive && m.target.is_none() && self.players.contains_key(&by) {
            // It turns on what hit it.
            (m.target, m.returning) = (Some(by), false);
            m.fought = Some((by, now + super::sense::FOUGHT_MS));
        }
        let hp = m.hp;
        let width = self
            .maps
            .get(&m.map)
            .and_then(Option::as_ref)
            .map_or(0, |map| map.width);
        let from = from.map(|c| geo::cell_to_world(width, c).to_array());
        if hp == 0 {
            self.unmark(id);
        }
        self.tell_monster_watchers(
            id,
            Down::MonsterHurt {
                id,
                by,
                damage,
                dealt,
                hp,
                from,
                poison,
                fatal,
            },
        );
        if !passive && let Some(p) = self.players.get_mut(&by) {
            p.fight.fights_until = now + FIGHT_MS;
            if let Some(camp) = self.camp_of(id) {
                self.camps.get_mut(&camp).unwrap().foes.insert(by);
            }
        }
        if !passive && self.players.contains_key(&by) && self.monsters[&id].map.copy_of().is_none()
        {
            self.pay_blow(id, by, dealt);
        }
        if !poison {
            self.leech(by, dealt);
        }
        if hp == 0 {
            self.marks_fall(id, by, now);
            if !passive {
                self.feed_superman(by, now);
            }
        }
        if hp == 0 && self.players.contains_key(&by) {
            if !passive {
                let m = &self.monsters[&id];
                let (life, cell) = (m.life, m.cell);
                self.reap(by, life, cell, now);
            }
            if guard {
                self.earn_pk(by, rules::pk::GUARD_POINTS, now);
            } else if !passive {
                if self.monsters[&id].map.copy_of().is_some() {
                    self.floor_thins(by);
                } else {
                    self.teach(id, by, now);
                    self.reward(id, by, now);
                    self.mourn(id, now);
                }
            }
        }
        self.defy_guard(by, id, now);
    }

    fn displace_monster(
        &mut self,
        by: u32,
        id: u32,
        to: IVec2,
        motion: Displacement,
        spell: Option<(u32, usize)>,
        now: f64,
    ) {
        let Some(m) = self.monsters.get_mut(&id) else {
            return;
        };
        let told = Down::MonsterImpact {
            id,
            by,
            spell,
            impact: SkillImpact::Displace {
                cell: to.to_array(),
                motion,
            },
        };
        // Its numbers still follow the kick's blows.
        if m.hp == 0 || m.kind.immovable() {
            if m.hp > 0 || matches!(motion, Displacement::Knockup | Displacement::Hurl) {
                self.tell_monster_watchers(id, told);
            }
            return;
        }
        let (map, from) = (m.map, m.cell);
        (m.cell, m.left) = (to, to);
        m.next_step = m.next_step.max(now + f64::from(motion.duration()));
        self.unmark(id);
        self.monster_blocks.move_role(id, (map, from), (map, to));
        if from != to {
            for (hero, at) in self.player_blocks.near(map, from, super::VIEW) {
                let p = self.players.get_mut(&hero).unwrap();
                if paces(at, to) > super::VIEW && p.monsters.remove(&id) {
                    p.tell(Down::MonsterGone(id));
                }
            }
            let m = &self.monsters[&id];
            for (hero, _) in self.player_blocks.near(map, to, super::VIEW) {
                let p = self.players.get_mut(&hero).unwrap();
                if p.monsters.insert(id) {
                    p.tell(super::monster_appear(m, id, now));
                } else {
                    p.tell(told.clone());
                }
            }
        } else {
            self.tell_monster_watchers(id, told);
        }
        self.defy_guard(by, id, now);
    }

    fn mark_monster(
        &mut self,
        by: u32,
        id: u32,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
        now: f64,
    ) -> bool {
        let poison = match impact {
            SkillImpact::Poison { share, .. } => self.poison_share(by, share),
            _ => 0,
        };
        let Some(m) = (self.monsters.get_mut(&id)).filter(|m| m.hp > 0 && !m.kind.thief) else {
            return false;
        };
        match impact {
            SkillImpact::Mark(secs) => m.marks.black_spot_until = now + f64::from(secs) * 1000.0,
            SkillImpact::Poison { step, times, .. } => {
                let every = f64::from(step.max(1)) * 1000.0;
                let poison = Poison {
                    share: poison,
                    every,
                    next: now + every,
                    left: times,
                };
                if m.marks.poison.is_some_and(|(on, _)| on.beats(&poison)) {
                    return false;
                }
                m.marks.poison = Some((poison, by));
            }
            SkillImpact::Dare { share, secs } => {
                m.marks.dared = Some((by, share, now + f64::from(secs) * 1000.0));
                if !m.kind.passive && !m.kind.guard {
                    (m.target, m.returning) = (Some(by), false);
                    m.fought = Some((by, now + super::sense::FOUGHT_MS));
                }
            }
            SkillImpact::Hold { secs, disarm } => {
                let until = now + f64::from(secs) * 1000.0;
                m.next_swing = m.next_swing.max(until);
                if !disarm {
                    m.next_step = m.next_step.max(until);
                }
                m.marks.steady_at = until + STEADY_MS;
                self.unmark(id);
            }
            _ => {}
        }
        self.tell_monster_watchers(
            id,
            Down::MonsterImpact {
                id,
                by,
                spell,
                impact,
            },
        );
        self.defy_guard(by, id, now);
        true
    }

    // ---- What happens to heroes ----

    /// A blow of `damage` lands on hero `id`: Shuriken Vortex takes all but a point.
    pub(super) fn take_blow(&mut self, id: u32, by: Target, damage: u32, now: f64) {
        let duels = match by {
            Target::Hero(by) => by != id,
            Target::Monster(m) => self.monsters.get(&m).is_some_and(|m| m.kind.guard),
        };
        let Some(p) = self.players.get_mut(&id) else {
            return;
        };
        let duels = duels && !p.lawless();
        if p.dead() || p.hero.hp == 0 {
            return;
        }
        let damage = if p.fight.status.vortex(now) {
            damage.min(1)
        } else {
            damage
        };
        let max = p.stats().max_hp;
        let damage = if u64::from(p.hero.hp) * 100 < u64::from(max) * u64::from(EXECUTE_BELOW) {
            reduce(damage, p.share(data::Gift::Cornered).min(75))
        } else {
            damage
        };
        let blow = damage;
        let mut damage = p.fight.status.absorb(blow, now);
        let absorbed = blow - damage;
        let shield = u64::from(damage) * u64::from(p.share(data::Gift::ManaShield).min(90)) / 100;
        let shield = (shield as u32).min(p.hero.mp);
        damage -= shield;
        p.hero.mp -= shield;
        let breath = p.share(data::Gift::LastBreath);
        let saved =
            breath > 0 && damage >= p.hero.hp && now >= p.fight.status.cooldown(LAST_BREATH);
        if saved {
            p.fight.status.cool(LAST_BREATH, now + LAST_BREATH_MS);
            p.hero.hp = (u64::from(max) * u64::from(breath) / 100).max(1) as u32;
            damage = 0;
        }
        let prayed = damage >= p.hero.hp && p.fight.status.buff(PRAY, now).is_some();
        if prayed {
            p.fight.status.buffs.retain(|b| b.0 != PRAY);
            p.hero.hp = (u64::from(max) * u64::from(PRAY_LEAVES) / 100).max(1) as u32;
            damage = 0;
        }
        let innocent = p.infamy(now).innocent();
        p.fight.fights_until = now + FIGHT_MS;
        if duels {
            p.fight.duels_until = now + FIGHT_MS;
        }
        let dealt = damage.min(p.hero.hp);
        p.hero.hp = p.hero.hp.saturating_sub(damage);
        p.dirty = true;
        let hp = p.hero.hp;
        let mut buffs = p.fight.status.buffs.iter_mut();
        if let Some(debt) = buffs.find(|b| b.0 == BLOOD_DEBT) {
            debt.1 += dealt;
        }
        if let Target::Hero(by) = by
            && let Some(by) = self.players.get_mut(&by)
        {
            by.fight.fights_until = now + FIGHT_MS;
            if duels {
                by.fight.duels_until = now + FIGHT_MS;
            }
        }
        let struck = Down::Struck {
            id,
            by,
            damage,
            absorbed,
            hp,
        };
        self.tell_near(id, struck);
        if saved {
            self.tell_near(id, spell_effect(id, LAST_BREATH, 0));
        }
        if prayed {
            self.tell_near(id, spell_effect(id, PRAY, 0));
        }
        if saved || prayed || shield > 0 {
            self.send_me(id);
        }
        if let Target::Hero(by) = by {
            self.leech(by, dealt);
            self.arena_hit(by, id, dealt);
            self.pk_attack(by, id, now);
        }
        if hp == 0 {
            self.kill_hero(id, now);
            match by {
                Target::Hero(by) => {
                    self.shackle(by, id, now);
                    self.feed_superman(by, now);
                    let cell = self.players[&id].cell();
                    self.pk_kill(by, id, innocent, now);
                    self.reap(by, max, cell, now);
                }
                Target::Monster(m) => self.struck_down(m, id, now),
            }
        }
    }

    /// Stops a blow whole in ShieldBlock's opening half second; a marked blow or a hero's skill
    /// readies Dash and makes it stun.
    fn parried(&mut self, id: u32, special: bool, now: f64) -> bool {
        let p = &self.players[&id];
        if !p.holds(rules::gear::SHIELD)
            || p.fight.status.shield_block(now).is_none()
            || now >= p.fight.parry_until
        {
            return false;
        }
        self.tell_near(id, Down::Blocked { id });
        if special && self.players[&id].known(DASH_ID).is_some() {
            let p = self.player(id);
            p.fight.status.cool(DASH_ID, 0.0);
            p.fight.status.give_buff(DASH_ID, 0, now + PARRY_HOLD_MS);
            p.dirty = true;
            self.send_me(id);
        }
        true
    }

    /// Halves a blow on a hero whose Shield Block or block takes it, then takes its damage
    /// reduction off.
    fn block(&mut self, id: u32, damage: u32, now: f64) -> u32 {
        let p = &self.players[&id];
        let shield = p
            .fight
            .status
            .shield_block(now)
            .filter(|_| p.holds(rules::gear::SHIELD));
        let block = p.share(data::Gift::Block);
        let cut = p.share(data::Gift::DamageReduction);
        let damage = if shield.is_some_and(|chance| self.below(100) < chance)
            || (block > 0 && self.below(100) < block)
        {
            self.tell_near(id, Down::Blocked { id });
            (damage / 2).max(1)
        } else {
            damage
        };
        reduce(damage, cut)
    }

    /// Hero `by` wins back its life and mana leech's shares of `dealt`.
    fn leech(&mut self, by: u32, dealt: u32) {
        let Some(p) = self.players.get_mut(&by).filter(|p| !p.dead()) else {
            return;
        };
        let share = |g| (u64::from(dealt) * u64::from(p.share(g)) / 100) as u32;
        let (heal, mana) = (share(data::Gift::LifeLeech), share(data::Gift::ManaLeech));
        if heal > 0 || mana > 0 {
            p.restore(heal, mana);
            self.send_me(by);
        }
    }

    /// Hero `by` hurts hero `id` for `damage`: its defense buffs count, and a weapon's blow
    /// may be blocked.
    /// Returns the damage it took.
    pub(super) fn hurt_hero(
        &mut self,
        by: u32,
        id: u32,
        damage: u32,
        physical: bool,
        skill: bool,
        now: f64,
    ) -> u32 {
        let Some(p) = self.players.get(&id) else {
            return 0;
        };
        if p.dead() || damage == 0 {
            return 0;
        }
        let from = self.players[&by].cell();
        if self.walled(Target::Hero(by), from, id)
            || self.luck_spares(id, Some(from), now)
            || self.parried(id, skill, now)
        {
            return 0;
        }
        let p = &self.players[&id];
        let stats = p.stats();
        let damage = if physical {
            // Breakthrough goes through that much of its defense.
            let through = self.players[&by].share(data::Gift::Breakthrough);
            let defense = rules::edge::left(stats.defense, p.fight.status.sundered, now);
            let defense = defense * (100 - through) / 100;
            self.block(id, mitigate(damage, defense), now)
        } else {
            // Penetration (a Sage's, the tree's) goes through that much of it.
            let penetration = self.players[&by].share(data::Gift::Penetration);
            let cut = p.share(data::Gift::MagicDamageReduction);
            let ward = rules::edge::left(stats.magic_defense, p.fight.status.unwarded, now);
            let damage = mitigate(damage, ward * (100 - penetration) / 100);
            reduce(damage, cut)
        };
        let damage = reduce(damage, self.players[&by].fight.status.tamed(id, now));
        let damage = reduce(damage, self.players[&id].worn().blessing());
        let among = if physical {
            AMONG_HEROES
        } else {
            SPELLS_AMONG_HEROES
        };
        let damage = reduce(damage, among);
        let damage = self.player(id).fight.shock(by, damage, stats.max_hp, now);
        self.take_blow(id, Target::Hero(by), damage, now);
        damage
    }

    /// Drops every in-flight blow, spell, or drag cast by hero `id`.
    pub(super) fn cancel_pending(&mut self, id: u32) {
        self.pending.retain(|(_, what)| match what {
            Pending::Blow { by, .. }
            | Pending::Keg { by, .. }
            | Pending::Rope { by, .. }
            | Pending::Crash { by, .. }
            | Pending::Drag { by, .. }
            | Pending::Cast { by, .. } => *by != id,
            Pending::Spell(s) => s.by != id,
            Pending::Throw(t) => t.spell.by != id,
            Pending::MonsterBlow { .. } | Pending::Marked(_) | Pending::King { .. } => true,
        });
    }

    /// Hero `id`'s life ran out: all it was doing stops.
    pub(super) fn kill_hero(&mut self, id: u32, now: f64) {
        let p = self.players.get_mut(&id).unwrap();
        if p.dead() {
            return;
        }
        (p.hero.died_at, p.hero.protected_until, p.hero.hp) = (now as u64, 0, 0);
        p.gesture = 0;
        p.fight.status.reset();
        (p.fight.poisoner, p.fight.bleed) = (None, None);
        p.fight.potions = [None; 2];
        super::World::close_npc(&self.npcs, p);
        eprintln!("{} died", p.hero.name);
        super::World::save_player(&mut self.db, p);
        self.cancel_trade(id);
        self.clear_requests(id, super::Ask::Team);
        self.clear_requests(id, super::Ask::Trade);
        self.clear_requests(id, super::Ask::Marry);
        self.tell_near(id, Down::Died(id));
        self.cancel_pending(id);
        self.pending.retain(|(_, what)| match what {
            Pending::MonsterBlow { target, .. } => *target != Target::Hero(id),
            _ => true,
        });
    }

    fn impact_hero(
        &mut self,
        by: u32,
        id: u32,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
        now: f64,
    ) -> bool {
        use SkillImpact::*;
        let (Some(p), Some(q)) = (self.players.get(&by), self.players.get(&id)) else {
            return false;
        };
        let map = p.hero.map;
        if (id != by && !p.heroes.contains(&id)) || q.hero.map != map {
            return false;
        }
        let displaces = matches!(impact, Displace { .. });
        if matches!(impact, Heal(_) | Buff { .. } | Cleanse) {
            if q.dead() || self.opposed(by, id) {
                return false;
            }
        } else {
            // The blow that kills a hero still throws its body.
            let open = if displaces {
                now >= q.hero.protected_until as f64
            } else {
                q.hurtable(now)
            };
            if !open || map.get().peaceful || (id != by && !self.pk_allows(by, id, now)) {
                return false;
            }
            if id != by && self.walled(Target::Hero(by), self.players[&by].cell(), id) {
                return false;
            }
            if !displaces {
                self.pk_attack(by, id, now);
            }
        }
        let ails = matches!(impact, Poison { .. } | Mark(_) | Hold { .. } | Dare { .. });
        if ails && now < self.players[&id].fight.clear_until {
            return false;
        }
        let until = |secs: u32| now + f64::from(secs) * 1000.0;
        let mut shown = impact;
        match impact {
            Damage(damage) => {
                let source = spell.and_then(|(kind, level)| Some((skill(kind)?, level)));
                let physical = source.is_none_or(|(s, level)| {
                    matches!(s.sort, DANCE | SPARK)
                        || s.ranks
                            .get(level)
                            .is_some_and(|r| r.weapon_share().is_some())
                });
                self.tell_impact(id, by, spell, impact);
                return self.hurt_hero(by, id, damage, physical, spell.is_some(), now) > 0;
            }
            LifeShare(share) => {
                if self.parried(id, spell.is_some(), now) {
                    return false;
                }
                let hp = self.players[&id].hero.hp;
                let damage = (u64::from(hp) * u64::from(share.min(100)) / 100).max(1) as u32;
                let damage = reduce(damage, AMONG_HEROES);
                self.tell_impact(id, by, spell, impact);
                self.take_blow(id, Target::Hero(by), damage, now);
                return true;
            }
            Heal(amount) => {
                let power = self.players[&by].gift(data::Gift::HealingPower);
                let amount = (u64::from(amount) * (100 + power).max(0) as u64 / 100) as u32;
                let overflow = self.players[&by].share(data::Gift::Overflow);
                let q = self.player(id);
                // A debt gives back only what its hero lost.
                let amount = match spell {
                    Some((BLOOD_DEBT, _)) => amount,
                    _ => q.helped(amount, by == id, now),
                };
                let before = q.hero.hp;
                q.restore(amount, 0);
                let over = amount.saturating_sub(q.hero.hp.saturating_sub(before));
                let shield = (u64::from(over) * u64::from(overflow) / 100) as u32;
                if shield > 0 {
                    q.fight.status.shield(shield, now + OVERFLOW_MS, false, now);
                }
                let healed = q.hero.hp.saturating_sub(before);
                let helps = id != by && healed > 0 && now < q.fight.strikes_until;
                shown = Heal(healed);
                if helps {
                    self.player(by).fight.strikes_until = now + FIGHT_MS;
                }
            }
            Poison {
                share,
                step,
                times,
                chance,
            } => {
                if self.below(100) >= chance.min(100) {
                    return false;
                }
                let every = f64::from(step.clamp(1, 60)) * 1000.0;
                let share = self.poison_share(by, share);
                let poison = rules::status::Poison {
                    share: share.min(100),
                    every,
                    next: now + every,
                    left: times.min(60),
                };
                let f = &mut self.player(id).fight;
                if f.status.poison.is_some_and(|on| on.beats(&poison)) {
                    return false;
                }
                (f.status.poison, f.poisoner) = (Some(poison), Some(by));
                if spell.is_some_and(|(skill, _)| skill == TOXIC_FOG) {
                    f.status.no_potion_until = poison.until();
                }
                shown = Poison {
                    share,
                    step,
                    times,
                    chance: 100,
                };
            }
            Mark(secs) => self.player(id).fight.status.black_spot_until = until(secs.min(60)),
            Buff { share, secs } => {
                let Some((skill, _)) = spell else {
                    return false;
                };
                let lasts = f64::from(secs.min(300)) * 1000.0;
                let scale = self.players[&by].gifts().buff_scale();
                // FlyingKick's shield washes nothing off.
                if skill == AZURE_SHIELD && self.players[&by].known(AZURE_SHIELD).is_some() {
                    self.player(id).fight.cleanse();
                    self.put_out(id);
                }
                let p = self.player(id);
                if skill == AZURE_SHIELD {
                    let shield = p.helped(share, by == id, now);
                    let st = &mut p.fight.status;
                    st.shield(shield, now + lasts * scale, by == id, now);
                } else {
                    let st = &mut p.fight.status;
                    st.give_buff(skill, share, now + lasts * scale);
                }
            }
            Cleanse => {
                let calm = spell.and_then(|(id, level)| Some((skill(id)?, level)));
                let calm = calm.filter(|(s, _)| s.sort == SERENITY);
                let f = &mut self.player(id).fight;
                f.cleanse();
                if let Some(rank) = calm.and_then(|(s, level)| s.ranks.get(level)) {
                    f.clear_until = until(rank.step_secs);
                }
                self.put_out(id);
            }
            Dare { share, secs } => {
                self.player(id).fight.status.dared = Some((by, share, until(secs)))
            }
            Hold { secs, disarm } => {
                let f = &mut self.player(id).fight;
                if now < f.steady_at {
                    return false;
                }
                f.steady_at = until(secs) + STEADY_MS;
                if disarm {
                    f.status.disarmed_until = until(secs);
                } else {
                    f.status.stunned_until = until(secs);
                }
                self.cancel_pending(id);
            }
            Displace { cell, motion } => self.throw_hero(id, cell, motion, now),
        }
        self.tell_impact(id, by, spell, shown);
        if displaces {
            self.refresh(id);
        }
        true
    }

    fn throw_hero(&mut self, id: u32, cell: net::Cell, motion: Displacement, now: f64) {
        self.dismount(id, rules::gear::KNOCKED_OFF_MS);
        let map = self.players[&id].hero.map;
        let q = self.place_player(id, map, cell);
        q.displaced_until = now + f64::from(motion.duration());
        self.cancel_trade_if_far(id, IVec2::from_array(cell));
    }

    fn tell_impact(&self, id: u32, by: u32, spell: Option<(u32, usize)>, impact: SkillImpact) {
        let told = Down::SkillImpact {
            id,
            by,
            spell,
            impact,
        };
        self.tell_near(id, told);
    }

    /// Takes hero `id` off its steed, not to ride again for `lock` ms.
    pub(super) fn dismount(&mut self, id: u32, lock: f64) -> bool {
        let now = self.now();
        let Some(p) = self.players.get_mut(&id) else {
            return false;
        };
        if !p.fight.status.mounted {
            return false;
        }
        p.fight.status.mounted = false;
        if lock > 0.0 {
            p.fight.status.cool(RIDING_ID, now + lock);
        }
        self.refresh_look(id);
        self.send_me(id);
        true
    }

    /// A part of `sp` hits `target` at `at`: what flew at it alone is `settled`.
    fn schedule_hit(&mut self, at: f64, sp: &Spell, target: Target, settled: Option<Roll>) {
        let aim = settled.map_or(sp.aim, |_| Aim::Role(target));
        let mut hit = Spell::new(sp.by, sp.id, sp.level, aim, sp.stood());
        (hit.targets, hit.settled) = (Some(vec![Some(target)]), settled);
        hit.swing_scale = sp.swing_scale;
        self.schedule(at, Pending::Spell(Box::new(hit)));
    }

    /// `spell` throws or swings its blades at `at`.
    fn throw(&mut self, at: f64, spell: Spell, toward: f32) {
        self.throw_leaping(at, spell, toward, Vec2::ZERO);
    }

    /// The same as its hero leaps from `leap` off where it stands now.
    fn throw_leaping(&mut self, at: f64, spell: Spell, toward: f32, leap: Vec2) {
        let throw = Throw {
            cell: self.players[&spell.by].cell(),
            spell,
            toward,
            frame: 0,
            hit: false,
            leap,
            moved: leap,
        };
        self.schedule(at + BLADE_FRAME_MS, Pending::Throw(Box::new(throw)));
    }

    /// Blades end a frame at `due`: they hit each they touched in it, once.
    fn fly(&mut self, mut throw: Box<Throw>, due: f64, now: f64) {
        let sp = &mut throw.spell;
        let Some(s) = skill(sp.id) else { return };
        let (sort, reaches) = (s.sort, reaches_up(s));
        let rank = &s.ranks[sp.level];
        let Some(blades) = blades(sort, rank.distance, rank.range) else {
            return;
        };
        let Some(hero) = self.players.get(&sp.by) else {
            return;
        };
        let blades = blades.back_to(geo::ground(hero.cell().as_vec2() - sp.from));
        let after = f64::from(throw.frame) * BLADE_FRAME_MS;
        let until = after + BLADE_FRAME_MS;
        // Where its hero came from in this frame, and where it is.
        let (mut came, mut from) = (sp.from, sp.from);
        if blades.held() {
            if !self.alive(Target::Hero(sp.by)) {
                return;
            }
            let left = (1.0 - until / LEAP_MS).max(0.0) as f32;
            let moved = (hero.cell() - throw.cell).as_vec2() + throw.leap * left;
            came += throw.moved;
            from += moved;
            throw.moved = moved;
        }
        if blades.part(after) > after - BLADE_FRAME_MS {
            sp.met.clear();
        }
        // A charge crosses a cell in a frame: a held blade goes along with its hero through it.
        if sp.met.len() < blades.most() {
            let parts = if came == from { 1 } else { 4 };
            let mut near: Vec<_> = self
                .hostiles(sp.by, now)
                .filter(|&(target, ..)| !sp.met.contains(&target))
                .collect();
            near.sort_by(|a, b| {
                a.2.distance_squared(from)
                    .total_cmp(&b.2.distance_squared(from))
            });
            for (target, a, b) in near {
                let over = !reaches && self.flies(target, now);
                let touched = |at: Vec2| {
                    (0..parts).any(|k| {
                        let [a, b] = [k, k + 1].map(|k| f64::from(k) / f64::from(parts));
                        let off = geo::ground(at - came.lerp(from, b as f32));
                        let [a, b] = [a, b].map(|t| after + t * BLADE_FRAME_MS);
                        blades.touch(throw.toward, off, a, b)
                    })
                };
                if !over && geo::way(a, b).any(touched) {
                    sp.met.push(target);
                    throw.hit = true;
                    self.schedule_hit(now, sp, target, None);
                    if let Some(to) = sp.dest {
                        let pull = (due - until + DRAG_PULL_MS).max(now);
                        self.schedule(
                            pull,
                            Pending::Drag {
                                by: sp.by,
                                target,
                                to,
                            },
                        );
                    }
                    if sp.met.len() >= blades.most() {
                        break;
                    }
                }
            }
        }
        if until < blades.ms() {
            throw.frame += 1;
            self.schedule(due + BLADE_FRAME_MS, Pending::Throw(throw));
        } else if sort != VORTEX && !throw.hit {
            self.missed(sp.by, sp.id, sp.level, sp.aim);
        }
    }

    /// The next pulse of `sp`, if it has one left.
    fn schedule_pulse(&mut self, mut sp: Spell, due: f64) {
        if sp.pulses > 1 {
            sp.pulses -= 1;
            self.schedule(due + sp.gap, Pending::Spell(Box::new(sp)));
        }
    }

    /// `sp` flies from its caster to the first of `targets`, and on from each to the next.
    fn schedule_chain(
        &mut self,
        sp: &Spell,
        represent: u32,
        rank: &data::Rank,
        targets: impl IntoIterator<Item = Target>,
        now: f64,
        mut damage: impl FnMut(&mut Self, Target) -> Roll,
    ) {
        let (mut at, mut source) = (now, sp.stood());
        for target in targets {
            let Some(to) = self.target_cell(target) else {
                continue;
            };
            self.tell_flight(sp, source, target, at - now, None);
            let pixels = geo::pixels(source, to);
            at += flight_ms(represent, rank.trace, rank.trace_delay, pixels);
            let damage = damage(self, target);
            let leg = Spell::new(sp.by, sp.id, sp.level, sp.aim, source);
            self.schedule_hit(at, &leg, target, Some(damage));
            source = to;
        }
    }

    fn tell_flight(
        &self,
        sp: &Spell,
        from: IVec2,
        target: Target,
        delay: f64,
        gear: Option<[u32; 2]>,
    ) {
        let flight = Down::Flight {
            by: sp.by,
            skill: sp.id,
            level: sp.level,
            from: from.to_array(),
            target,
            delay,
            gear,
        };
        // Tumble's archer didn't choose its targets, nor where its knives lay.
        if matches!(sp.id, TUMBLE | RECALL) {
            self.tell_near(sp.by, flight);
        } else {
            self.tell_watchers(sp.by, flight);
        }
    }

    fn displace(
        &mut self,
        by: u32,
        target: Target,
        to: IVec2,
        motion: Displacement,
        spell: Option<(u32, usize)>,
        now: f64,
    ) {
        match target {
            Target::Monster(m) => self.displace_monster(by, m, to, motion, spell, now),
            Target::Hero(q) => {
                let cell = to.to_array();
                self.impact_hero(by, q, spell, SkillImpact::Displace { cell, motion }, now);
            }
        }
    }

    // ---- Passives ----

    /// Pirate passive Black Spot (11120): a chance to mark a struck target for 8 s with a pistol.
    fn try_black_spot(&mut self, by: u32, target: Target, guaranteed: bool, now: f64) {
        let p = &self.players[&by];
        let Some((_, s, rank)) = p.known(BLACK_SPOT_ID).filter(|_| self.alive(target)) else {
            return;
        };
        if guaranteed || (held(s.weapon, p.hands()) && self.below(100) < rank.percent) {
            self.impact(by, target, None, SkillImpact::Mark(rank.step_secs), now);
        }
    }

    /// Ninja `by` opens a wound in `target` if it came through it just now.
    fn try_gaping_wounds(&mut self, by: u32, target: Target, now: f64) {
        let p = &self.players[&by];
        let Some((level, s, rank)) = p.known(GAPING_WOUNDS).filter(|_| self.alive(target)) else {
            return;
        };
        let cell = p.cell();
        let pierced = p.fight.pierced.iter();
        let place = pierced
            .clone()
            .position(|&(at, until)| at == target && now < until);
        if let Some(place) = place.filter(|_| held(s.weapon, p.hands())) {
            let f = &mut self.player(by).fight;
            f.pierced.remove(place);
            if f.pierced.is_empty() {
                f.status.drop_buff(GAPING_WOUNDS);
            }
            let spell = Spell::new(by, GAPING_WOUNDS, level, Aim::Role(target), cell);
            self.schedule(now + rank.wound_delay, Pending::Spell(Box::new(spell)));
        }
    }

    /// Kinetic Spark: a knife that struck may spark on to the monsters near, each 80% of the last.
    fn spark(&mut self, by: u32, hit: Target, damage: u32, now: f64) {
        let p = &self.players[&by];
        let Some((id, level, s, rank)) = p.hero.skills.iter().find_map(|&(id, level)| {
            let s = skill(id).filter(|s| s.sort == SPARK)?;
            Some((id, level, s, s.ranks.get(level)?))
        }) else {
            return;
        };
        let Some(centre) = self.target_cell(hit) else {
            return;
        };
        if self.below(100) >= rank.percent {
            return;
        }
        let count = rank.times as usize;
        let near = self.around(by, centre.as_vec2(), rank.range, count, Some(hit), now);
        let mut damage = u64::from(damage);
        let sp = Spell::new(by, id, level, Aim::Role(hit), centre);
        self.schedule_chain(&sp, s.represent, rank, near, now, |_, _| {
            damage = (damage * 80 / 100).max(1);
            Roll {
                damage: damage as u32,
                critical: false,
            }
        });
    }

    // ---- Normal blows ----

    /// Fatal Strike on: its reach and share, if the hero holds what it needs, shoots nothing and
    /// didn't flash to `target` of late.
    fn fatal_strike(&self, id: u32, target: Target, now: f64) -> Option<(i32, u32)> {
        let p = &self.players[&id];
        if now >= p.fight.status.fatal_strike_until {
            return None;
        }
        let inv = p.worn();
        if p.fight.status.flying(now)
            || self.flies(target, now)
            || inv.bow().or(inv.knife()).is_some()
            || p.fight
                .struck
                .iter()
                .any(|&(t, at)| t == target && now + SLACK_MS < at + FATAL_STRIKE_AGAIN_MS)
        {
            return None;
        }
        let (_, s, rank) = p.known(FATAL_STRIKE)?;
        held(s.weapon, p.hands()).then_some((rank.distance, rank.weapon_share()?))
    }

    /// Hero `id` swings at `target`: a blow, a shot or a thrown knife, if it may.
    pub(super) fn swing(&mut self, id: u32, target: Target, action: u32, from: net::Point) {
        let now = self.now();
        // Its client foresaw the blow; whatever comes of it, it's told again how it stands.
        self.player(id).fight.sent = None;
        let p = &self.players[&id];
        if p.dead()
            || p.fight.status.vortex(now)
            || p.fight.status.held(now)
            || !self.hostile(id, target, now)
            || now + SLACK_MS < p.fight.next_swing
        {
            return;
        }
        let (Some(at), cell) = (self.target_cell(target), p.cell()) else {
            return;
        };
        let near = |reach: i32| geo::near(at, cell, reach + SLACK_CELLS);
        if let Some((reach, share)) = self.fatal_strike(id, target, now)
            && near(reach)
        {
            self.expose(id, now);
            return self.flash(id, target, at, share, now);
        }
        let mut inv = p.inv();
        let bow = inv.bow();
        let knife = inv.knife().filter(|_| bow.is_none());
        let pistol = rules::gear::shoots_pistol(p.look.stance, action);
        if pistol && p.fight.status.cylinder.rounds(now + SLACK_MS) == 0 {
            return;
        }
        let shoots = pistol || bow.or(knife).is_some();
        if !shoots && self.flies(target, now) {
            return;
        }
        let ammo = if bow.is_some() {
            let Some(arrows) =
                inv.ready_arrows(p.profession(), p.hero.level, 1, |i| p.is_offered(i))
            else {
                return;
            };
            Some(arrows.id)
        } else {
            knife
        };
        let weapon = bow.or(knife).or(inv.worn(Gear::Right));
        let range = if pistol {
            rules::gear::PISTOL_RANGE
        } else {
            rules::gear::attack_range(weapon, ammo)
        };
        let range = range + p.gifts().reach();
        if !near(range) {
            return;
        }
        let no_crop = inv.crop().is_none();
        let hasted = p.fight.status.hasted(now);
        let (gap, scale) = swing_timing(p.gifts().swing_scale(), hasted);
        let far = self
            .target_at(target, now)
            .map_or(0.0, |at| at.distance(self.stands(id, from)));
        let shot = |ms| (hit_ms(ms, gap), hit_ms(ms, gap));
        let (hit, free) = match (bow, knife) {
            (Some(_), _) => shot(DRAW_MS),
            (_, Some(_)) => shot(THROW_MS),
            _ if pistol => shot(rules::gear::PISTOL_MS),
            _ => {
                let met = rules::stroke::of(p.look.stance, p.look.body, action).meet(far, gap);
                (met.ms, met.free)
            }
        };
        if bow.is_some() {
            inv.spend_arrow();
            self.player(id).apply_inv(&inv);
        }
        let p = self.player(id);
        p.gesture = 0;
        p.fight.swung(now, gap, free);
        p.fight.front = geo::facing(cell, at);
        let last = pistol && p.fight.status.cylinder.fire(now, gap);
        let shot_with = match pistol {
            true => inv.worn(Gear::Left).map(|pistol| [pistol, u32::from(last)]),
            false => bow.or(knife).zip(ammo).map(<[u32; 2]>::from),
        };
        self.expose(id, now);
        self.sight(id, now);
        if no_crop {
            self.dismount(id, rules::gear::FOUGHT_OFF_MS);
        }
        self.tell_watchers(
            id,
            Down::Acted {
                id,
                action,
                facing: geo::facing(cell, at),
                far,
                gap: gap as f32,
                shot: shot_with.map(|gear| (target, gear)),
            },
        );
        let damage = if shoots {
            let mut roll = match pistol {
                true => self.blow_of(id, 100, last, target, now),
                false => self.blow(id, 100, target, now),
            };
            roll.damage = scaled(roll.damage, scale);
            Blow::Shot(roll)
        } else {
            Blow::Melee(scale)
        };
        let blow = || Pending::Blow {
            by: id,
            target,
            damage,
            from: cell,
            reach: if shoots {
                i32::MAX
            } else {
                range + SLACK_CELLS
            },
            knife: knife.is_some(),
        };
        if shoots {
            let flight = ARROW_MS_PER_PIXEL * f64::from(geo::pixels(cell, at));
            return self.schedule(now + hit + flight, blow());
        }
        let p = &self.players[&id];
        let hands = p.hands();
        let mut combo = None;
        let mut procs = [(0u32, 0usize, 0u32); 4];
        let mut proc_len = 0;
        let mut extra_procs = Vec::new();
        for &(kind, level) in &p.hero.skills {
            let Some(s) = skill(kind) else { continue };
            let Some(rank) = s.ranks.get(level) else {
                continue;
            };
            if !held(s.weapon, hands.clone()) {
                continue;
            }
            if s.sort == TRIPLE_HIT {
                combo = Some((kind, level));
            }
            if replaces_blow(s) {
                let entry = (kind, level, rank.percent);
                if proc_len < procs.len() {
                    procs[proc_len] = entry;
                    proc_len += 1;
                } else {
                    extra_procs.push(entry);
                }
            }
        }
        let instead = procs[..proc_len]
            .iter()
            .chain(&extra_procs)
            .find(|&&(_, _, percent)| self.below(100) < percent)
            .and_then(|&(kind, level, _)| {
                let s = skill(kind)?;
                Some((kind, level, s, s.ranks.get(level)?))
            });
        let spell = instead.and_then(|(kind, level, s, rank)| {
            self.blow_spell(id, target, at, (kind, level), (s, rank), scale, now)
        });
        self.schedule(now + hit, spell.unwrap_or_else(blow));
        let Some((kind, level)) = combo else { return };
        let stormed = &mut self.player(id).fight.stormed;
        *stormed = (*stormed + 1) % STORM_EVERY;
        if *stormed == 0 {
            self.tell_near(id, cast_told(id, kind, level, Aim::Role(target)));
            self.schedule(now + hit + 150.0, blow());
            self.schedule(now + hit + 300.0, blow());
        }
    }

    /// Fatal Strike: hero `id` flashes beside `target` and strikes it at once.
    fn flash(&mut self, id: u32, target: Target, at: IVec2, share: u32, now: f64) {
        let p = &self.players[&id];
        let (cell, map, no_crop) = (p.cell(), p.hero.map, p.worn().crop().is_none());
        let stays = match target {
            Target::Monster(m) => self.monsters[&m].kind.immovable(),
            Target::Hero(_) => false,
        };
        let Some(grid) = self.map(map) else { return };
        let landing = if stays {
            Some(cell)
        } else {
            geo::strike_landing(cell, at, |c| grid.walkable(c))
        };
        let Some(landing) = landing else {
            return;
        };
        if no_crop {
            self.dismount(id, rules::gear::FOUGHT_OFF_MS);
        }
        if landing != cell {
            self.place_player(id, map, landing.to_array());
            self.cancel_trade_if_far(id, landing);
            self.refresh(id);
        }
        self.tell_near(
            id,
            Down::FatalStrike {
                id,
                cell: landing.to_array(),
                facing: geo::facing(cell, at),
            },
        );
        let p = self.player(id);
        p.gesture = 0;
        p.fight.next_swing = now + FATAL_STRIKE_GAP_MS;
        p.fight.status.invisible_until = 0.0;
        p.fight
            .struck
            .retain(|&(t, at)| t != target && now < at + FATAL_STRIKE_AGAIN_MS);
        p.fight.struck.push((target, now));
        let Roll { damage, critical } = self.blow(id, share, target, now);
        match target {
            Target::Monster(m) => {
                self.attacks(id, target, now);
                self.hurt_monster(id, m, damage, Some(cell), false, true);
            }
            Target::Hero(q) => {
                self.pk_attack(id, q, now);
                if self.hurt_hero(id, q, damage, true, true, now) == 0 {
                    return;
                }
            }
        }
        self.attacks(id, target, now);
        self.players[&id].tell(Down::Contact { critical });
    }

    /// The passive `kind` hero `id` strikes with in place of its blow at `target`, on `at`, and
    /// all it lands on; none if it reaches none.
    fn blow_spell(
        &mut self,
        id: u32,
        target: Target,
        at: IVec2,
        (kind, level): (u32, usize),
        (s, rank): (&data::Skill, &data::Rank),
        scale: f64,
        now: f64,
    ) -> Option<Pending> {
        let cell = self.players[&id].cell();
        let (from, to, reach) = (cell.as_vec2(), at.as_vec2(), rank.range);
        let radius = if s.sort == SPIN { rank.distance } else { reach };
        let near = match s.sort {
            STRIKE => Vec::new(),
            FAN => geo::in_fan(self.hostiles(id, now), from, to, reach, CONE),
            LINE => self.line_targets(id, from, to, reach as f32, LINE_WIDTH, now),
            _ => self.around(id, from, radius, geo::MOST, None, now),
        };
        let shaped = matches!(s.sort, STRIKE | FAN | LINE);
        let first = (shaped || geo::near(at, cell, radius)).then_some(target);
        let others = near.into_iter().filter(|&t| t != target);
        let targets: Vec<_> = first
            .into_iter()
            .chain(others)
            .take(geo::MOST)
            .map(Some)
            .collect();
        if targets.is_empty() {
            return None;
        }
        let mut spell = Spell::new(id, kind, level, Aim::Me, cell);
        spell.targets = Some(targets);
        spell.swing_scale = scale;
        let aim = if matches!(s.sort, SPIN | AREA) {
            Aim::Me
        } else {
            Aim::Role(target)
        };
        self.tell_near(id, cast_told(id, kind, level, aim));
        Some(Pending::Spell(Box::new(spell)))
    }

    fn line_targets(
        &self,
        by: u32,
        from: Vec2,
        at: Vec2,
        reach: f32,
        width: f32,
        now: f64,
    ) -> Vec<Target> {
        let hit = self.in_line(by, from, at, reach, width, now);
        hit.into_iter().map(|(t, _)| t).collect()
    }

    /// Returns whether it struck.
    fn land_blow(
        &mut self,
        by: u32,
        target: Target,
        damage: Blow,
        from: IVec2,
        reach: i32,
        knife: bool,
        skill: bool,
        now: f64,
    ) -> bool {
        if self.players.get(&by).is_none_or(Player::dead)
            || !self.hostile(by, target, now)
            || self
                .target_cell(target)
                .is_none_or(|at| !geo::near(at, from, reach))
            || matches!(damage, Blow::Melee(_)) && self.flies(target, now)
        {
            return false;
        }
        if let Target::Hero(q) = target {
            let accuracy = (100 + self.players[&by].gift(data::Gift::Accuracy)).max(1) as u32;
            let dodge = self.players[&q].stats().dodge * 100 / accuracy.max(100);
            if self.dodges(q, from, dodge) {
                return false;
            }
        }
        let (Roll { damage, critical }, melee) = match damage {
            Blow::Melee(scale) => {
                let mut roll = self.blow(by, 100, target, now);
                roll.damage = scaled(roll.damage, scale);
                (roll, true)
            }
            Blow::Shot(damage) => (damage, false),
        };
        let struck = match target {
            Target::Monster(m) => {
                let through = self.players[&by].share(data::Gift::Breakthrough);
                let damage = damage * (100 + through) / 100;
                // Before it falls, or its killer would not count as one who fights.
                self.attacks(by, target, now);
                self.hurt_monster(by, m, damage, Some(from), false, false);
                true
            }
            Target::Hero(q) => {
                let took = self.hurt_hero(by, q, damage, true, skill, now);
                if melee && took > 0 {
                    self.strike_back(q, Target::Hero(by), took, now);
                }
                took > 0
            }
        };
        if knife && let Some(cell) = self.target_cell(target) {
            self.drop_knife(by, cell, now);
        }
        if !struck {
            return false;
        }
        self.attacks(by, target, now);
        self.players[&by].tell(Down::Contact { critical });
        self.after_blow(by, target, damage, now);
        self.count_blow(by, now);
        self.arc(by, target, damage, damage, now);
        self.follow_up(by, target, damage, melee, now);
        self.try_black_spot(by, target, false, now);
        if knife {
            self.spark(by, target, damage, now);
        } else if melee {
            self.reach_on(by, target, damage, now);
        } else {
            self.try_arrows(by, target, now);
        }
        true
    }

    /// Hero `by`'s blow of `damage` may poison `target`, land again, and hits those beside it.
    fn follow_up(&mut self, by: u32, target: Target, damage: u32, melee: bool, now: f64) {
        let Some(p) = self.players.get(&by) else {
            return;
        };
        let [venom, twice, cleave] = [
            data::Gift::Venom,
            data::Gift::DoubleStrike,
            data::Gift::Cleave,
        ]
        .map(|g| p.share(g));
        let clone = p.fight.status.buff(SHADOW_CLONE, now);
        if venom > 0 && self.alive(target) && self.below(100) < venom {
            let poison = SkillImpact::Poison {
                share: VENOM_SHARE,
                step: 1,
                times: VENOM_BITES,
                chance: 100,
            };
            self.impact(by, target, None, poison, now);
        }
        if twice > 0 && self.alive(target) && self.below(100) < twice {
            self.echo(by, target, ECHO, damage, now);
        }
        if let Some(share) = clone.filter(|_| self.alive(target)) {
            let damage = scaled(damage, f64::from(share) / 100.0);
            self.echo(by, target, ECHO, damage, now);
        }
        if cleave > 0
            && melee
            && let Some(at) = self.target_cell(target)
        {
            for beside in self.around(by, at.as_vec2(), 2, geo::MOST, Some(target), now) {
                if self.flies(beside, now) {
                    continue;
                }
                let damage = scaled(damage, f64::from(cleave) / 100.0);
                self.echo(by, beside, ECHO, damage, now);
            }
        }
    }

    /// A poisonous arrow struck.
    fn try_arrows(&mut self, by: u32, target: Target, now: f64) {
        let worn = self.players.get(&by).and_then(|p| p.worn().arrows());
        let Some(times) = worn.and_then(|s| rules::edge::venom(s.id)) else {
            return;
        };
        if self.alive(target) {
            let poison = SkillImpact::Poison {
                share: rules::edge::VENOM,
                step: rules::edge::VENOM_SECS,
                times,
                chance: 100,
            };
            self.impact(by, target, None, poison, now);
        }
    }

    /// A monster's blow lands on what it swung at, unless it flew or got away.
    fn land_monster_blow(&mut self, monster: u32, target: Target, now: f64) {
        let Some(m) = self.monsters.get(&monster).filter(|m| m.hp > 0) else {
            return;
        };
        let kind = m.kind;
        let reach = kind.reach + if kind.guard { super::guard::LUNGE } else { 1 };
        let (map, cell, (lo, hi)) = (m.map, m.cell, kind.attack);
        let dared = m.marks.dared;
        match target {
            Target::Hero(id) => {
                let Some(p) = self.players.get(&id) else {
                    return;
                };
                if p.hero.map == map
                    && paces(cell, p.cell()) <= reach
                    && now >= p.fight.status.invisible_until
                {
                    self.monster_strikes((monster, kind, cell, dared), id, 100, false, now);
                }
            }
            Target::Monster(q) => {
                if self
                    .monsters
                    .get(&q)
                    .is_some_and(|q| q.map == map && paces(cell, q.cell) <= reach)
                {
                    let damage = self.range(lo, hi);
                    self.hurt_monster(0, q, damage, Some(cell), false, false);
                }
            }
        }
    }

    /// A blow of `share` percent of a monster's attack, from its cell, reaches hero `id`;
    /// `dared` is by whom it was challenged. Returns whether it struck.
    fn monster_strikes(
        &mut self,
        (monster, kind, cell, dared): (u32, &data::Monster, IVec2, Option<(u32, u32, f64)>),
        id: u32,
        share: u32,
        marked: bool,
        now: f64,
    ) -> bool {
        let p = &self.players[&id];
        if !p.hurtable(now) || !marked && p.fight.status.flying(now) && !kind.shoots() {
            return false;
        }
        let defense = rules::edge::left(p.stats().defense, p.fight.status.sundered, now);
        let dodge = p.stats().dodge;
        let by = Target::Monster(monster);
        // A mark is stepped out of, not dodged by luck; nobody slips past a guard.
        if !marked && !kind.guard && self.dodges(id, cell, dodge) {
            return false;
        }
        if self.walled(by, cell, id)
            || self.luck_spares(id, Some(cell), now)
            || self.parried(id, marked, now)
        {
            return false;
        }
        let damage = self.range(kind.attack.0, kind.attack.1) * share / 100;
        let damage = reduce(
            mitigate(damage, defense),
            rules::status::tamed(dared, id, now),
        );
        let damage = self.block(id, damage, now);
        let damage = reduce(damage, self.players[&id].worn().blessing());
        self.take_blow(id, by, damage, now);
        self.strike_back(id, by, damage, now);
        if marked {
            self.spoil(id, Lesson::Unmarked);
        }
        true
    }

    /// Monster `monster` swings at `target`, its blow landing after `ms`.
    pub(super) fn monster_swings(&mut self, monster: u32, target: Target, ms: f64, now: f64) {
        self.tell_monster_watchers(
            monster,
            Down::MonsterAttack {
                id: monster,
                target,
                ms: ms as f32,
            },
        );
        self.schedule(now + ms, Pending::MonsterBlow { monster, target });
    }

    // ---- Spells ----

    /// Hero `id` casts skill `skill` at `aim`, if it knows it, may, can pay, and reaches.
    pub(super) fn cast(&mut self, id: u32, skill_id: u32, aim: Aim, from: net::Point) {
        let now = self.now();
        self.player(id).fight.sent = None;
        let p = &self.players[&id];
        let st = &p.fight.status;
        let skill_id = form(skill_id, st.epic);
        if p.dead()
            || st.vortex(now)
            || st.stunned(now) && data::get().skill_of(skill_id).is_none_or(|s| !frees(s))
            || st.held(now) && data::get().skill_of(skill_id).is_none_or(|s| !harmless(s))
            || (matches!(skill_id, BLESS | FATAL_STRIKE | SHURIKEN_VORTEX) && st.flying(now))
        {
            return;
        }
        if skill_id == PRAY {
            if let Aim::Role(Target::Hero(q)) = aim
                && !self.alive(Target::Hero(q))
            {
                return self.on_the_dead(id, skill_id, q, now);
            }
            if p.room().is_some() {
                return;
            }
        }
        let Some((level, s, rank)) = p.known(skill_id) else {
            return;
        };
        if s.sort == RIDING_SORT {
            return self.ride(id, skill_id, level, rank.mana, now);
        }
        if skill_id == BLESS {
            let p = self.player(id);
            p.fight.praying = true;
            if p.gesture == 0 {
                let action = hero::SIT;
                p.gesture = action;
                self.tell_watchers(id, Down::Gestured { id, action });
            }
            return;
        }
        if matches!(s.sort, SPOOK_SORT | WARCRY_SORT) {
            return self.scare(id, skill_id, aim, now);
        }
        let free = p.fight.next_cast;
        if now + SLACK_MS < free && now + EARLY_MS >= free {
            let early = Pending::Cast {
                by: id,
                skill: skill_id,
                aim,
                from,
            };
            return self.schedule(free, early);
        }
        if skill_id == SHADOW_STEP {
            self.player(id).fade_shadow(now);
            if let Some(shadow) = self.players[&id].fight.status.shadow(now) {
                return self.step_back(id, level, s, rank, shadow, now);
            }
        }
        let st = &self.players[&id].fight.status;
        if let Some(ult) = st
            .ult
            .filter(|ult| ult.id == skill_id && skill_id == OBLIVION_ID)
        {
            if now + SLACK_MS >= ult.start + LET_GO_MS && !st.held(now) {
                self.let_go(id, now);
            }
            return;
        }
        let p = &self.players[&id];
        if !p.can_cast(level, s)
            || p.hero.mp < rank.mana
            || !p.fight.ready(skill_id, now)
            || skill_id == RECALL && !self.has_knives(id)
        {
            return;
        }
        let Some(aim) = self.valid_aim(id, s, aim, now) else {
            return;
        };
        let cell = p.cell();
        let from = self.stands(id, from);
        let (Some(spot), Some(at)) = (self.aim_point(id, aim), self.aim_cell(id, aim)) else {
            return;
        };
        let reach = if skill_id == EAGLE_EYE {
            eagle_reach(p.hands(), rank.distance)
        } else {
            rank.distance
        };
        if !directional(s.sort) && !geo::within(spot, from, reach + SLACK_CELLS) {
            return;
        }
        let flying = matches!(aim, Aim::Role(t) if self.flies(t, now));
        let thrust = skill_id == EAGLE_EYE
            && eagle_thrust(p.hands(), cell, at, matches!(aim, Aim::Ground(_)), flying);
        let map = p.hero.map;
        let profession = p.profession();
        let hero_level = p.hero.level;
        let duration = f64::from(rank.step_secs) * 1000.0 * p.gifts().buff_scale();
        let share = rank.weapon_share().unwrap_or(100);
        let ranged = matches!(s.represent, VOLLEY | FAN_ARROWS);
        let mut shots = match (s.represent, aim) {
            (VOLLEY, Aim::Role(target)) => vec![target; volley_shots(level)],
            (FAN_ARROWS, _) if s.sort == FAN => {
                geo::in_fan(self.hostiles(id, now), from, spot, rank.distance, 120.0)
            }
            _ => Vec::new(),
        };
        let mut inv = p.inv();
        if s.represent == STAR_SHOT {
            if inv
                .ready_arrows(profession, hero_level, 1, |i| {
                    self.players[&id].is_offered(i)
                })
                .is_none()
            {
                return;
            }
            inv.spend_arrow();
            self.player(id).apply_inv(&inv);
        }
        if ranged && s.weapon != rules::gear::KNIFE {
            let kept = |i| self.players[&id].is_offered(i);
            let quiver = if s.represent == FAN_ARROWS {
                let want = shots.len().max(1) as u32;
                inv.ready_arrows_up_to(profession, hero_level, want, kept)
            } else {
                let need = arrows_per_cast(s.represent, level);
                inv.ready_arrows(profession, hero_level, need, kept)
            };
            let Some(quiver) = quiver else {
                return;
            };
            if s.represent == FAN_ARROWS {
                shots.truncate(quiver.amount as usize);
            }
        }

        // Where the caster goes.
        let mounted = self.players[&id].fight.status.mounted && inv.crop().is_some();
        let way = self.map(map).and_then(|m| {
            let ground = |c| m.ground(c);
            way((s.sort, rank.distance), cell, (from, spot), mounted, ground)
        });
        if s.sort == LEAP_KICK && way.is_none() {
            return;
        }

        // Paid for; what it turns on, on.
        let p = self.player(id);
        p.pay_for(skill_id, s, rank, now);
        if !harmless(s) {
            self.expose(id, now);
        }
        let p = self.player(id);
        if skill_id == SHADOW_STEP {
            let st = &mut p.fight.status;
            st.cool(skill_id, 0.0);
            st.give_buff(skill_id, 0, now + duration);
            st.shadow = Some(cell.to_array());
        }
        let st = &mut p.fight.status;
        if (dismounts_on_cast(skill_id, s.sort) || inv.crop().is_none()) && st.mounted {
            st.mounted = false;
            st.cool(RIDING_ID, now + rules::gear::FOUGHT_OFF_MS);
        }
        let pulse = f64::from(rank.step_secs.max(1)) * 1000.0;
        let until = now + duration;
        let mut lasts = Some(until);
        match (skill_id, s.sort) {
            (_, FLURRY) => st.flurry_until = until,
            (_, OBLIVION) => {
                (st.haste_until, st.haste_scale) = (until, 1.5);
                st.strength = Some((share, until));
                st.oblivion_until = until;
                st.give_buff(OBLIVION_ID, 0, until);
            }
            (SUPER_CYCLONE, _) => {
                (st.haste_until, st.haste_scale) = (until, 1.5);
                st.strength = Some((share, until));
            }
            (SUPERMAN, _) => st.strength = Some((share, until)),
            (FATAL_STRIKE, _) => {
                st.fatal_strike_until = until;
                st.strength = Some((EPIC_STRENGTH, until));
                p.fight.struck.clear();
            }
            (FLY, _) => st.fly_until = until,
            (_, VORTEX) => {
                st.vortex_until = now + f64::from(rank.times.max(1)) * pulse;
                lasts = Some(st.vortex_until);
            }
            _ => lasts = None,
        }
        if let Some(until) = lasts {
            st.turn_on(Ult {
                id: skill_id,
                start: now,
                until,
            });
            st.epic = rules::gear::epic_family(skill_id);
        }
        self.sight(id, now);
        self.tell_watchers(id, cast_told(id, skill_id, level, aim));
        self.refresh_look(id);
        let mut spell = Spell::new(id, skill_id, level, aim, cell);

        if let Some((end, _)) = way {
            spell.dest = Some(end);
            self.carry(id, end);
        }
        if s.sort == MORTAL_DRAG {
            spell.dest = Some(self.walkable_line(map, cell, from - spot, DRAG_PACES));
        }

        if skill_id == EAGLE_EYE
            && !thrust
            && let Aim::Role(target) = aim
        {
            spell.settled = Some(self.blow_of(id, share, false, target, now));
        }

        // Arrows and knives fly one by one; a volley shares one blow.
        if ranged {
            let volley = s.represent == VOLLEY;
            if shots.is_empty() {
                self.missed(id, skill_id, level, aim);
            }
            let share_on = |target: Target| {
                rank.on_monsters
                    .filter(|_| !matches!(target, Target::Hero(_)))
                    .unwrap_or(share)
            };
            let whole = match shots.first() {
                Some(&t) if volley => Some(self.blow(id, share_on(t), t, now)),
                _ => None,
            };
            let count = shots.len() as u32;
            let (draw, gap) = (
                if skill_id == MORTAL_WOUND {
                    THROW_MS
                } else {
                    DRAW_MS
                },
                if volley { VOLLEY_GAP_MS } else { 0.0 },
            );
            let gear = inv
                .knife()
                .map(|knife| [knife, knife])
                .or_else(|| Some([inv.bow()?, inv.worn(Gear::Left)?]));
            for (k, &target) in shots.iter().enumerate() {
                let roll = match whole {
                    Some(mut roll) => {
                        roll.damage = (roll.damage / count
                            + if k == 0 { roll.damage % count } else { 0 })
                        .max(1);
                        roll
                    }
                    None => self.blow(id, share_on(target), target, now),
                };
                let Some(to) = self.target_cell(target) else {
                    continue;
                };
                let release = draw + k as f64 * gap;
                self.tell_flight(&spell, cell, target, release, gear);
                let flight = ARROW_MS_PER_PIXEL * f64::from(geo::pixels(cell, to));
                self.schedule_hit(now + release + flight, &spell, target, Some(roll));
            }
            if s.weapon != rules::gear::KNIFE {
                let spent = if s.represent == FAN_ARROWS {
                    count
                } else {
                    arrows_per_cast(s.represent, level)
                };
                for _ in 0..spent {
                    inv.spend_arrow();
                }
                self.player(id).apply_inv(&inv);
            }
            return;
        }

        // Blackbeard's Rage chains pistol shots across up to 3..5 targets (`MagicEffect.ini`).
        if s.sort == BLACKBEARDS_RAGE
            && let Aim::Role(first) = aim
        {
            let count = [3, 3, 4, 4, 5][level.min(4)];
            let others = self.around(id, spot, rank.range, count - 1, Some(first), now);
            let chain = std::iter::once(first).chain(others);
            self.schedule_chain(&spell, LIGHT_CHAIN, rank, chain, now, |w, target| {
                w.blow_of(id, share, false, target, now)
            });
            return;
        }

        if matches!(s.sort, WAVE | RADIANT_PALM | REAP | MORTAL_DRAG) {
            spell.from = from;
            let way = geo::ground(spot - from);
            return self.throw(now, spell, way.to_angle());
        }
        if s.sort == CROSS {
            spell.from = from;
            let way = geo::ground(spot - from);
            return self.throw(now + rank.trace_delay, spell, way.to_angle());
        }
        if s.sort == DRAGON_WHIRL {
            let end = spell.dest.take().unwrap_or(cell).as_vec2();
            spell.from = end;
            return self.throw_leaping(now, spell, 0.0, from - end);
        }

        if skill_id == EARTH_SPLITTER {
            let aim = Aim::Ground(spot.to_array());
            let mut opens = Spell::new(id, skill_id, level, aim, cell);
            (opens.from, opens.held) = (from, true);
            let at = now + LINE_IMPACT_MS + ERUPTS_MS;
            self.schedule(at, Pending::Spell(Box::new(opens)));
        }

        // These hit each in reach as their front or their art gets there.
        let hits: Option<Vec<(Target, f64)>> = match s.sort {
            FLURRY => {
                let near = self.around(id, from, rank.range, geo::MOST, None, now);
                let reached = near.into_iter().filter_map(|target| {
                    let off = self.target_cell(target)?.as_vec2() - from;
                    Some((target, rank.target_delay + flurry_age(off)))
                });
                Some(reached.collect())
            }
            LINE => {
                let reach = rank.range.max(4) as f32;
                let line = self.in_line(id, from, spot, reach, LINE_WIDTH, now);
                let at = |along| LINE_IMPACT_MS + line_front_ms(along, reach);
                Some(line.into_iter().map(|(t, along)| (t, at(along))).collect())
            }
            _ => None,
        };
        if let Some(hits) = hits {
            if hits.is_empty() && s.sort != FLURRY {
                self.missed(id, skill_id, level, aim);
            }
            for (target, wait) in hits {
                self.schedule_hit(now + wait, &spell, target, None);
            }
            return;
        }

        let pixels = geo::pixels(cell, at);
        let flight = if thrust {
            0.0
        } else {
            flight_ms(s.represent, rank.trace, rank.trace_delay, pixels)
        };
        let (land, wound) = impact(skill_id, s.sort, rank, flight);
        (spell.pulses, spell.gap) = match (skill_id, s.sort) {
            (TWOFOLD, _) => (2, TWOFOLD_BEAT_MS),
            (_, DANCE) => (rank.times.max(1), rank.trace_delay),
            (_, STORM) => (STORM_PULSES, STORM_PULSE_MS),
            (_, VORTEX) => (rank.times.max(1), pulse),
            (_, SKILL_SHOT) => (rank.distance.max(1) as u32, SHOT_CELL_MS),
            (FLAME_STEP, _) => (rank.times.max(1), pulse),
            _ => (1, 0.0),
        };
        spell.from = from;
        if s.sort == VORTEX {
            let mut held = Spell::new(id, skill_id, level, aim, cell);
            held.held = true;
            self.schedule(now + VORTEX_SPIN_MS, Pending::Spell(Box::new(held)));
        }
        if s.sort == STORM {
            for _ in 0..2 {
                self.drop_knife(id, at, now);
            }
        }
        self.schedule(now + land + wound, Pending::Spell(Box::new(spell)));
    }

    /// A skill of hero `id`'s takes it to `cell`.
    fn carry(&mut self, id: u32, cell: IVec2) {
        let p = &self.players[&id];
        if p.cell() == cell {
            return;
        }
        let map = p.hero.map;
        self.place_player(id, map, cell.to_array());
        self.cancel_trade_if_far(id, cell);
        self.tell_watchers(
            id,
            Down::Moved {
                id,
                cell: cell.to_array(),
                step: net::Step::Jump,
            },
        );
        self.refresh(id);
    }

    /// Shadow Step again: ninja `id` is back at its shadow.
    fn step_back(
        &mut self,
        id: u32,
        level: usize,
        s: &data::Skill,
        rank: &data::Rank,
        shadow: IVec2,
        now: f64,
    ) {
        if paces(self.players[&id].cell(), shadow) > SHADOW_REACH {
            return;
        }
        let p = self.player(id);
        p.fight.status.drop_shadow();
        p.gesture = 0;
        p.start_cooldown(SHADOW_STEP, s, rank, now);
        let aim = Aim::Ground(shadow.as_vec2().to_array());
        self.tell_watchers(id, cast_told(id, SHADOW_STEP, level, aim));
        self.carry(id, shadow);
        self.send_me(id);
    }

    /// Tumble's knives leave as its assassin is on its feet again.
    fn tumble_throws(&mut self, sp: &Spell, rank: &data::Rank, now: f64) {
        let by = sp.by;
        let (cell, knife) = {
            let p = &self.players[&by];
            (p.cell(), p.worn().knife())
        };
        let count = rank.times as usize;
        let near = self.around(by, cell.as_vec2(), rank.range, count, None, now);
        let Some(knife) = knife.filter(|_| !near.is_empty()) else {
            return self.missed(by, sp.id, sp.level, sp.aim);
        };
        for target in near {
            let Some(to) = self.target_cell(target) else {
                continue;
            };
            let base = rank.weapon_share().unwrap_or(100);
            let share = rank
                .on_monsters
                .filter(|_| !matches!(target, Target::Hero(_)))
                .unwrap_or(base);
            let damage = self.blow(by, share, target, now);
            self.tell_flight(sp, cell, target, 0.0, Some([knife, knife]));
            let flight = ARROW_MS_PER_PIXEL * f64::from(geo::pixels(cell, to));
            self.schedule_hit(now + flight, sp, target, Some(damage));
        }
    }

    /// Hero `id` gets on its steed.
    fn ride(&mut self, id: u32, skill_id: u32, level: usize, mana: u32, now: f64) {
        let p = &self.players[&id];
        let st = &p.fight.status;
        if st.mounted || p.booth.is_some() {
            return;
        }
        if p.worn().steed().is_none() {
            p.notice("need_steed");
            return;
        }
        if p.hero.mp < mana || st.flying(now) || now + SLACK_MS < st.cooldown(skill_id) {
            return;
        }
        let p = self.player(id);
        p.hero.mp -= mana;
        p.dirty = true;
        p.gesture = 0;
        p.fight.status.mounted = true;
        self.tell_watchers(id, cast_told(id, skill_id, level, Aim::Me));
        self.refresh_look(id);
        self.send_me(id);
    }

    /// One who attacks can be hurt again at once.
    fn expose(&mut self, id: u32, now: f64) {
        let p = self.player(id);
        if now < p.hero.protected_until as f64 {
            p.hero.protected_until = 0;
            p.fight.status.protected_until = 0.0;
            self.refresh_look(id);
            self.send_me(id);
        }
    }

    /// Spook and War Cry: riders whose steeds are of a lesser line than hero `id`'s fall off.
    fn scare(&mut self, id: u32, skill_id: u32, aim: Aim, now: f64) {
        let p = &self.players[&id];
        let Some((level, s, rank)) = p.known(skill_id) else {
            return;
        };
        if !p.fight.status.mounted {
            p.notice("need_mounted");
            return;
        }
        if !p.fight.ready(skill_id, now) {
            return;
        }
        let Some(aim) = self.valid_aim(id, s, aim, now) else {
            return;
        };
        let cell = p.cell();
        let near = |at| geo::near(at, cell, rank.distance + SLACK_CELLS);
        if !self.aim_cell(id, aim).is_some_and(near) {
            return;
        }
        let line = |p: &Player| {
            let steed = p.worn().steed();
            steed.map_or(0, rules::gear::steed_lineage)
        };
        let own_line = line(p);
        let name = net::Arg::Name(p.hero.name.clone());
        let mut scared: Vec<u32> = match aim {
            Aim::Role(Target::Hero(q)) => vec![q],
            _ => p
                .heroes
                .iter()
                .copied()
                .filter(|q| {
                    geo::near(self.players[q].cell(), cell, rank.range)
                        && self.hostile(id, Target::Hero(*q), now)
                })
                .collect(),
        };
        scared.retain(|q| self.players[q].fight.status.mounted);
        if scared.is_empty() {
            p.notice("no_rider");
            return;
        }
        let p = self.player(id);
        p.start_cooldown(skill_id, s, rank, now);
        self.expose(id, now);
        self.sight(id, now);
        self.tell_watchers(id, cast_told(id, skill_id, level, aim));
        for q in scared {
            let target = &self.players[&q];
            let crop = target.worn().crop();
            let its_line = line(target) + crop.map_or(0, rules::gear::crop_lineage_bonus);
            if own_line > its_line {
                self.dismount(q, rules::gear::KNOCKED_OFF_MS);
                self.tell_near(q, spell_effect(q, skill_id, level));
                let line = net::Line::new("dismounted_by").with(name.clone());
                self.players[&q].tell(Down::Notice(line));
            } else if s.sort == SPOOK_SORT {
                let name = net::Arg::Name(target.hero.name.clone());
                self.missed(id, skill_id, level, aim);
                let line = net::Line::new("spook_resisted").with(name);
                self.players[&id].tell(Down::Notice(line));
            }
        }
        self.send_me(id);
    }

    fn flies(&self, target: Target, now: f64) -> bool {
        matches!(target, Target::Hero(q) if self.players[&q].fight.status.flying(now))
    }

    /// What a skill of sort `s` may be aimed at, given what its client says.
    fn valid_aim(&self, id: u32, s: &data::Skill, aim: Aim, now: f64) -> Option<Aim> {
        let p = &self.players[&id];
        let another = matches!(aim, Aim::Role(Target::Hero(q))
            if q != id && p.heroes.contains(&q) && self.alive(Target::Hero(q)));
        let friend = another && !matches!(aim, Aim::Role(Target::Hero(q)) if self.opposed(id, q));
        let friend = friend.then_some(aim);
        let hostile = || match aim {
            Aim::Role(t) => {
                let reached = reaches_up_with(s, p.hands()) || !self.flies(t, now);
                (reached && self.hostile(id, t, now)).then_some(aim)
            }
            _ => None,
        };
        let ground = || match aim {
            Aim::Ground(at) => (Vec2::from_array(at) - p.cell().as_vec2())
                .abs()
                .cmple(Vec2::splat(super::VIEW as f32 * 2.0))
                .all()
                .then_some(aim),
            Aim::Role(t) => self
                .target_cell(t)
                .map(|c| Aim::Ground(c.as_vec2().to_array())),
            Aim::Me => None,
        };
        match s.sort {
            HEAL if s.target & 2 != 0 => Some(Aim::Me),
            FLURRY | VORTEX | SERENITY | SHIELD_BLOCK | OBLIVION | WHIRLWIND_KICK | WARCRY_SORT
            | OWN => Some(Aim::Me),
            ATTACK if s.kind == EAGLE_EYE && self.aims_at_keg(id, aim) => Some(aim),
            HEAL => friend.or(Some(Aim::Me)),
            _ if s.kind == PRAY => friend.or(Some(Aim::Me)),
            SPOOK_SORT => hostile().filter(|aim| matches!(aim, Aim::Role(Target::Hero(_)))),
            STATUS if for_friends(s.kind) => friend.or(Some(Aim::Me)),
            STATUS if s.kind == CHALLENGE => hostile()
                .filter(|aim| matches!(aim, Aim::Role(Target::Hero(_))))
                .or(Some(Aim::Me)),
            STATUS if s.target == 0 => hostile(),
            STATUS => Some(Aim::Me),
            LEAP_KICK if s.kind == DEATH_BLOW => hostile(),
            LEAP_KICK => hostile().or(friend),
            WAVE | LINE | CROSS | RADIANT_PALM | BLADE_TEMPEST | STEP | SKILL_SHOT | REAP
            | MORTAL_DRAG | WALL => hostile().or_else(ground),
            FAN | FOG | STORM | DANCE | CHARGING_VORTEX | GALE_BOMB | CANNON_BARRAGE
            | DRAGON_WHIRL | KRAKENS_REVENGE | SET => ground(),
            AREA if s.target & AT_CELL != 0 => ground(),
            AREA => Some(Aim::Me),
            ATTACK | DASH_HIT | BLACKBEARDS_RAGE | STAR_ARROW | CRIPPLING_PALM => hostile(),
            _ => None,
        }
    }

    fn aim_point(&self, id: u32, aim: Aim) -> Option<Vec2> {
        match aim {
            Aim::Role(t) => self.target_cell(t).map(|c| c.as_vec2()),
            Aim::Ground(at) => Some(Vec2::from_array(at)),
            Aim::Me => self.players.get(&id).map(|p| p.cell().as_vec2()),
        }
    }

    fn aim_cell(&self, id: u32, aim: Aim) -> Option<IVec2> {
        self.aim_point(id, aim).map(|at| at.round().as_ivec2())
    }

    /// Pray on dead hero `q` within the spell's reach.
    fn on_the_dead(&mut self, id: u32, skill_id: u32, q: u32, now: f64) {
        let (p, Some(target)) = (&self.players[&id], self.players.get(&q)) else {
            return;
        };
        let Some((level, s, rank)) = p.known(skill_id) else {
            return;
        };
        if !target.dead()
            || target.fight.status.shackled(now)
            // The fallen are out until the match is over.
            || target.room().is_some()
            || target.hero.map != p.hero.map
            || !p.heroes.contains(&q)
            || !p.can_cast(level, s)
            || p.hero.mp < rank.mana
            || !p.fight.ready(skill_id, now)
            || !geo::near(target.cell(), p.cell(), rank.distance + SLACK_CELLS)
        {
            return;
        }
        let no_crop = p.worn().crop().is_none();
        self.player(id).pay_for(skill_id, s, rank, now);
        if !harmless(s) {
            self.expose(id, now);
        }
        self.sight(id, now);
        if no_crop {
            self.dismount(id, rules::gear::FOUGHT_OFF_MS);
        }
        self.tell_watchers(
            id,
            cast_told(id, skill_id, level, Aim::Role(Target::Hero(q))),
        );
        self.rise(q, now);
        self.tell_near(q, spell_effect(q, skill_id, level));
    }

    /// The soul of hero `q`, whom `by` felled, is held a while by a monk who knows how.
    fn shackle(&mut self, by: u32, q: u32, now: f64) {
        let Some(p) = self.players.get(&by) else {
            return;
        };
        let Some((level, _, rank)) = p.known(SOUL_SHACKLE) else {
            return;
        };
        let until = now + f64::from(rank.step_secs) * 1000.0;
        // The fallen are out until the match is over.
        if by == q || self.players[&q].room().is_some() {
            return;
        }
        let p = self.player(q);
        p.fight.status.shackled_until = until;
        p.hero.shackled_until = until as u64;
        super::World::save_player(&mut self.db, self.players.get_mut(&q).unwrap());
        self.send_me(q);
        self.tell_near(q, spell_effect(q, SOUL_SHACKLE, level));
    }

    /// Who a spell lands on where it lands, if it wasn't decided when cast.
    fn spell_targets(
        &mut self,
        sp: &Spell,
        s: &data::Skill,
        rank: &data::Rank,
        now: f64,
    ) -> Vec<Option<Target>> {
        let (by, aim, from) = (sp.by, sp.aim, sp.from);
        let reach = rank.range;
        let around = |centre, limit| self.around(by, centre, reach, limit, None, now);
        let line = |at, reach, width| self.line_targets(by, from, at, reach, width, now);
        let mut hit = match (s.sort, self.aim_point(by, aim)) {
            (HEAL | STATUS | SERENITY, Some(centre)) if reach > 0 => {
                let p = &self.players[&by];
                let mates = p.heroes.iter().filter(|q| {
                    self.players.get(q).is_some_and(|q| {
                        p.team.is_some()
                            && q.team == p.team
                            && !q.dead()
                            && geo::within(q.cell().as_vec2(), centre, reach)
                    })
                });
                let mates = mates.map(|&q| Some(Target::Hero(q)));
                return std::iter::once(None).chain(mates).collect();
            }
            _ if sp.id == CHALLENGE => {
                return match aim {
                    Aim::Role(Target::Hero(q)) => vec![Some(Target::Hero(q))],
                    _ => self
                        .around(by, from, rank.distance, geo::MOST, None, now)
                        .into_iter()
                        .filter(|t| matches!(t, Target::Monster(_)))
                        .map(Some)
                        .collect(),
                };
            }
            _ if matches!(s.sort, HEAL | SERENITY | STATUS) || sp.id == PRAY => {
                return vec![match aim {
                    Aim::Role(t) => Some(t),
                    _ => None,
                }];
            }
            (SHIELD_BLOCK | OBLIVION, _) => return vec![None],
            (LEAP_KICK, _) => {
                return match aim {
                    Aim::Role(t) => vec![Some(t)],
                    _ => Vec::new(),
                };
            }
            (STEP, _) if sp.id == FLAME_STEP => around(from, geo::MOST),
            (STEP, Some(at)) => {
                let dashed = sp.dest.map_or(0.0, |end| end.as_vec2().distance(from));
                let mut met = line(at, dashed + STEP_REACH, STEP_WIDTH);
                if sp.id == TIDE {
                    let p = &self.players[&by];
                    let mates = p.heroes.iter().filter_map(|&q| {
                        let mate = self.players.get(&q)?;
                        let at = mate.cell().as_vec2();
                        let ours = p.team.is_some() && mate.team == p.team && !mate.dead();
                        ours.then_some((Target::Hero(q), at, at))
                    });
                    let dir = (at - from).normalize_or_zero();
                    let mates = geo::in_line(mates, from, dir, dashed + STEP_REACH, STEP_WIDTH);
                    met.extend(mates.into_iter().map(|(t, _)| t));
                    let met = met.into_iter().map(Some);
                    return std::iter::once(None).chain(met).collect();
                }
                met
            }
            (DANCE, Some(centre)) => {
                let wave = rank.times.max(1).saturating_sub(sp.pulses);
                let dir = (centre - from).normalize_or_zero();
                let middle = dance_wave(from, centre, wave);
                let mut cut = geo::in_oval(self.hostiles(by, now), middle, dir, DANCE_CUT);
                cut.retain(|target| !sp.met.contains(target));
                cut
            }
            (AREA | WHIRLWIND_KICK, _) if aim == Aim::Me => around(from, geo::MOST),
            (
                AREA | STORM | CHARGING_VORTEX | CANNON_BARRAGE | FOG | KRAKENS_REVENGE,
                Some(centre),
            ) => around(centre, geo::MOST),
            (LINE, Some(at)) => line(at, reach.max(4) as f32, LINE_WIDTH),
            (GALE_BOMB, Some(centre)) => around(centre, 3),
            (BLADE_TEMPEST, Some(at)) => {
                let dashed = sp.dest.map_or(0.0, |end| end.as_vec2().distance(from));
                line(at, dashed + TEMPEST_REACH, TEMPEST_WIDTH)
            }
            (_, Some(_)) => match aim {
                Aim::Role(t) if self.hostile(by, t, now) => vec![t],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        if s.sort == FOG {
            hit.retain(|t| matches!(t, Target::Hero(_)) || self.below(100) < rank.percent);
        }
        hit.into_iter().map(Some).collect()
    }

    /// Hero `by`'s skill hit nothing: Breath Focus gives some of its mana back.
    pub(super) fn missed(&mut self, by: u32, skill_id: u32, level: usize, aim: Aim) {
        let miss = Down::Miss {
            by,
            skill: skill_id,
            level,
            aim,
        };
        self.tell_near(by, miss);
        let Some((focus, _, rank)) = self.players[&by].known(BREATH_FOCUS_ID) else {
            return;
        };
        let spent = skill(skill_id)
            .and_then(|s| s.ranks.get(level))
            .map_or(0, |r| r.mana);
        let back = spent * rank.percent / 100;
        if back == 0 || REBORN.contains(&base(skill_id)) {
            return;
        }
        self.player(by).restore(0, back);
        self.tell_near(by, spell_effect(by, BREATH_FOCUS_ID, focus));
        self.send_me(by);
    }

    /// A spell due at `due` lands: what it does to each it reaches, and its next pulse.
    fn land_spell(&mut self, mut sp: Spell, due: f64, now: f64) {
        let by = sp.by;
        let Some(s) = skill(sp.id) else { return };
        let Some(rank) = s.ranks.get(sp.level) else {
            return;
        };
        if !self.alive(Target::Hero(by)) {
            return;
        }
        if let Some(targets) = &mut sp.targets {
            targets.retain(|t| t.is_none_or(|t| self.hostile(by, t, now)));
            if targets.is_empty() {
                return;
            }
        }
        if sp.targets.is_none() {
            match sp.id {
                _ if matches!(s.sort, SET | WALL) => return self.set_down(&sp, s, rank, now),
                RECALL => return self.call_knives(&sp, now),
                BLOOD_DEBT => {
                    let until = now + f64::from(rank.step_secs) * 1000.0;
                    let st = &mut self.player(by).fight.status;
                    return st.give_buff(BLOOD_DEBT, 0, until);
                }
                _ => {}
            }
        }
        if s.sort == SKILL_SHOT && sp.targets.is_none() {
            // It is one cell on, and hits those it meets there once each.
            let along = (rank.distance.max(1) as u32 - sp.pulses) as f32;
            let Some(aim) = self.aim_point(by, sp.aim) else {
                return;
            };
            for (target, at) in self.in_line(by, sp.from, aim, along + 1.0, SHOT_WIDTH, now) {
                if at >= along - 1.0 && !sp.met.contains(&target) {
                    sp.met.push(target);
                    self.schedule_hit(now, &sp, target, None);
                }
            }
            if sp.pulses == 1 && sp.met.is_empty() {
                self.missed(by, sp.id, sp.level, sp.aim);
            }
            return self.schedule_pulse(sp, due);
        }
        if s.sort == VORTEX && sp.targets.is_none() {
            let caster = &self.players[&by];
            let vortex_until = caster.fight.status.vortex_until;
            if now >= vortex_until {
                return;
            }
            if sp.held {
                let from = caster.cell().as_vec2();
                let hit: Vec<Target> = self
                    .hostiles(by, now)
                    .filter(|&(target, _, at)| {
                        let over = match target {
                            Target::Hero(q) => self.players[&q].fight.status.flying(now),
                            Target::Monster(_) => false,
                        };
                        !over && geo::ground(at - from).length_squared() <= VORTEX_ARM * VORTEX_ARM
                    })
                    .map(|(target, ..)| target)
                    .collect();
                for target in hit {
                    let mut cut = Spell::new(by, sp.id, sp.level, sp.aim, from.as_ivec2());
                    (cut.targets, cut.held) = (Some(vec![Some(target)]), true);
                    self.schedule(now, Pending::Spell(Box::new(cut)));
                }
                return self.schedule(due + VORTEX_SPIN_MS, Pending::Spell(Box::new(sp)));
            }
            let thrown = Spell::new(by, sp.id, sp.level, sp.aim, caster.cell());
            let throw = rank.times.max(1) - sp.pulses;
            self.throw(due, thrown, vortex_turn(by, throw));
            if due + sp.gap < vortex_until {
                self.schedule_pulse(sp, due);
            }
            return;
        }
        if sp.id == TUMBLE && sp.targets.is_none() {
            return self.tumble_throws(&sp, rank, now);
        }
        if sp.id == TIDE && sp.targets.is_none() {
            self.leave_water(&sp, rank, now);
        }
        let targets = match sp.targets.take() {
            Some(targets) => targets,
            None => self.spell_targets(&sp, s, rank, now),
        };
        if targets.is_empty()
            && sp.pulses == 1
            && matches!(
                s.sort,
                AREA | RADIANT_PALM | BLADE_TEMPEST | FOG | GALE_BOMB
            )
        {
            self.missed(by, sp.id, sp.level, sp.aim);
        }
        if sp.id == HEAVEN_BLADE_ID && !targets.is_empty() && self.below(100) >= rank.percent {
            self.missed(by, sp.id, sp.level, sp.aim);
            return;
        }
        let reach = match s.sort {
            _ if sp.id == EAGLE_EYE => Some(KEG_REACH),
            CANNON_BARRAGE => Some(rank.range),
            _ => None,
        };
        if let (Some(reach), Some(at)) = (reach, self.aim_point(by, sp.aim))
            && self.light_kegs(by, at, reach, now)
        {
            self.player(by).fight.status.cool(EAGLE_EYE, 0.0);
        }
        let mut share = rank.weapon_share();
        if s.sort == DANCE {
            sp.met.extend(targets.iter().flatten());
            share = Some(dance_share(sp.level, sp.pulses));
        }
        if sp.held {
            share = Some(rank.close_share);
        }
        if sp.id == SUPER_TWOFOLD
            && self
                .aim_point(by, sp.aim)
                .is_some_and(|at| geo::within(at, sp.from, 3))
        {
            share = Some(rank.close_share);
        }
        for target in targets {
            match target.filter(|&t| t != Target::Hero(by)) {
                None if s.sort == HEAL => {
                    let spell = Some((sp.id, sp.level));
                    let heal = SkillImpact::Heal(self.players[&by].stats().magic(rank.power));
                    self.impact_hero(by, by, spell, heal, now);
                }
                None if sp.id == TIDE => {
                    let heal = SkillImpact::Heal(self.players[&by].stats().magic(rank.close_share));
                    self.impact_hero(by, by, Some((sp.id, sp.level)), heal, now);
                }
                None => {
                    self.on_caster(&sp, s, rank, now);
                    self.tell_watchers(by, spell_effect(by, sp.id, sp.level));
                }
                Some(target) if self.alive(target) => {
                    self.land_on(target, &sp, s, rank, share, now);
                }
                Some(_) => {}
            }
        }
        self.schedule_pulse(sp, due);
    }

    /// Hero `id`'s Blood Debt is due: it strikes all near for it and heals per enemy struck.
    fn pay_debt(&mut self, id: u32, now: f64) {
        let p = &self.players[&id];
        if p.dead() {
            return;
        }
        let mut buffs = p.fight.status.buffs.iter();
        let debt = buffs.find(|b| b.0 == BLOOD_DEBT && now >= b.2);
        let (Some(&(_, lost, _)), Some((level, _, rank))) = (debt, p.known(BLOOD_DEBT)) else {
            return;
        };
        let cell = p.cell();
        let sp = Spell::new(id, BLOOD_DEBT, level, Aim::Me, cell);
        let share = rank.weapon_share().unwrap_or(0);
        let more = (u64::from(lost) * u64::from(share) / 100) as u32;
        self.tell_near(id, spell_effect(id, BLOOD_DEBT, level));
        let targets = self.around(id, cell.as_vec2(), rank.distance, geo::MOST, None, now);
        for &target in &targets {
            let mut roll = self.blow(id, 100, target, now);
            roll.damage = roll.damage.saturating_add(more);
            self.schedule_hit(now, &sp, target, Some(roll));
        }
        let back = (targets.len() as u64 * u64::from(rank.close_share)).min(u64::from(share));
        let heal = (u64::from(lost) * back / 100) as u32;
        if heal > 0 {
            let spell = Some((BLOOD_DEBT, level));
            self.impact_hero(id, id, spell, SkillImpact::Heal(heal), now);
        }
    }

    /// Monk `id`'s Oblivion ends: all near pay for the blows he struck in it.
    fn let_go(&mut self, id: u32, now: f64) {
        let p = &self.players[&id];
        let mut buffs = p.fight.status.buffs.iter();
        let struck = buffs.find(|b| b.0 == OBLIVION_ID).map(|b| b.1);
        let (Some(struck), Some((level, _, rank))) = (struck, p.known(OBLIVION_ID)) else {
            return;
        };
        let (cell, dead) = (p.cell(), p.dead());
        let st = &mut self.player(id).fight.status;
        st.drop_buff(OBLIVION_ID);
        st.turn_off(OBLIVION_ID);
        (st.strength, st.oblivion_until, st.haste_until) = (None, 0.0, 0.0);
        if struck > 0 && !dead {
            self.tell_near(id, spell_effect(id, OBLIVION_ID, level));
            let sp = Spell::new(id, OBLIVION_ID, level, Aim::Me, cell);
            let share = 100 + struck * rank.close_share;
            for target in self.around(id, cell.as_vec2(), rank.range, geo::MOST, None, now) {
                let roll = self.blow(id, share, target, now);
                self.schedule_hit(now, &sp, target, Some(roll));
            }
        }
        self.send_me(id);
    }

    /// Monk `by` struck one more while in Oblivion.
    fn count_blow(&mut self, by: u32, now: f64) {
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        let most = p.known(OBLIVION_ID).map_or(0, |(.., rank)| rank.times);
        let mut buffs = p.fight.status.buffs.iter_mut();
        let on = buffs.find(|b| b.0 == OBLIVION_ID && now < b.2 && b.1 < most);
        if let Some(on) = on {
            on.1 += 1;
            self.send_me(by);
        }
    }

    /// Hero `by` felled one: if it is Superman, it stays so longer.
    fn feed_superman(&mut self, by: u32, now: f64) {
        let Some(p) = self.players.get_mut(&by) else {
            return;
        };
        let Some((.., rank)) = p.known(SUPERMAN) else {
            return;
        };
        let whole = f64::from(rank.step_secs) * 1000.0 * p.gifts().buff_scale();
        let st = &mut p.fight.status;
        let on = |ult: &Ult| ult.id == SUPERMAN && now < ult.until;
        let Some(ult) = st.ult.filter(on) else {
            return;
        };
        let last = ult.start + whole * SUPERMAN_MOST;
        let until = (ult.until + SUPERMAN_KILL_MS).min(last).max(ult.until);
        st.turn_on(Ult { until, ..ult });
        if let Some(strength) = &mut st.strength {
            strength.1 = until;
        }
        self.send_me(by);
    }

    /// What a spell aimed at none or the caster does to the caster.
    fn on_caster(&mut self, sp: &Spell, s: &data::Skill, rank: &data::Rank, now: f64) {
        let (by, id) = (sp.by, sp.id);
        let step = f64::from(rank.step_secs) * 1000.0;
        let p = self.player(by);
        let scale = p.gifts().buff_scale();
        let st = &mut p.fight.status;
        match s.sort {
            STATUS if buffs(id) => st.give_buff(id, buff_share(rank), now + step * scale),
            STATUS if id == AZURE_SHIELD => {
                p.fight.cleanse();
                let shield = p.helped(p.stats().magic(rank.power), true, now);
                p.fight.status.shield(shield, now + step, true, now);
            }
            _ if id == PRAY => st.give_buff(PRAY, 0, now + step * scale),
            STATUS if id == INVISIBILITY => st.invisible_until = now + step,
            SHIELD_BLOCK => {
                st.shield_block = Some((rank.power, now + step));
                p.fight.parry_until = now + PARRY_MS;
            }
            SERENITY => {
                p.fight.cleanse();
                p.fight.clear_until = now + step;
            }
            _ => {}
        }
        p.dirty = true;
        if frees(s) {
            self.put_out(by);
        }
        if s.sort == SERENITY {
            let at = self.players[&by].cell().as_vec2();
            for target in self.around(by, at, rank.distance, geo::MOST, None, now) {
                if !self.flies(target, now) {
                    let share = rank.weapon_share().unwrap_or(100);
                    let roll = self.blow(by, share, target, now);
                    self.schedule_hit(now, sp, target, Some(roll));
                }
            }
        }
    }

    fn land_on(
        &mut self,
        target: Target,
        sp: &Spell,
        s: &data::Skill,
        rank: &data::Rank,
        share: Option<u32>,
        now: f64,
    ) {
        let (by, id) = (sp.by, sp.id);
        let reaches = self
            .players
            .get(&by)
            .map_or_else(|| reaches_up(s), |p| reaches_up_with(s, p.hands()));
        if !reaches && self.flies(target, now) {
            return;
        }
        let (secs, chance, power) = (rank.step_secs, rank.percent, rank.power);
        if matches!(id, TIDE | FLYING_KICK)
            && let Target::Hero(q) = target
            && !self.hostile(by, target, now)
        {
            let p = &self.players[&by];
            let (spell, help) = match id {
                TIDE => (
                    (id, sp.level),
                    SkillImpact::Heal(p.stats().magic(rank.close_share)),
                ),
                _ => {
                    let s = p.stats();
                    let share = (s.min_attack + s.max_attack) / 2 * rank.close_share / 100;
                    ((AZURE_SHIELD, 0), SkillImpact::Buff { share, secs })
                }
            };
            self.impact_hero(by, q, Some(spell), help, now);
            return;
        }
        let share = share.map(|share| match id {
            DEATH_BLOW => share * (200 - self.life_left(target)) / 100,
            _ => share,
        });
        let hero = matches!(target, Target::Hero(_));
        let eaten = if eats_flames(id) {
            self.eaten(by, target)
        } else {
            0
        };
        let marked = match target {
            Target::Hero(q) => self.players[&q].fight.status.black_spot_until,
            Target::Monster(m) => self.monsters[&m].marks.black_spot_until,
        } > now;
        let mut critical = false;
        let mut impact = match s.sort {
            STATUS if id == CHALLENGE => SkillImpact::Dare {
                share: share.unwrap_or(0),
                secs,
            },
            STATUS if !hero => return,
            HEAL if hero => SkillImpact::Heal(self.players[&by].stats().magic(power)),
            SERENITY if hero && !self.hostile(by, target, now) => SkillImpact::Cleanse,
            STATUS if id == AZURE_SHIELD => SkillImpact::Buff {
                share: self.players[&by].stats().magic(power),
                secs,
            },
            _ if id == PRAY => SkillImpact::Buff { share: 0, secs },
            STATUS if buffs(id) => SkillImpact::Buff {
                share: buff_share(rank),
                secs,
            },
            STATUS => return,
            FOG => SkillImpact::Poison {
                share: share.unwrap_or(0),
                step: secs,
                times: rank.times,
                chance: if hero { chance } else { 100 },
            },
            GAPING if hero => SkillImpact::LifeShare(share.unwrap_or(0)),
            KRAKENS_REVENGE => SkillImpact::Mark(secs),
            _ => {
                let roll = match (sp.settled, s.sort, share, target) {
                    (Some(damage), ..) => damage,
                    (_, GAPING, Some(share), Target::Monster(m)) => {
                        let roll = self.blow(by, 100, target, now);
                        let least = roll.damage;
                        let m = &self.monsters[&m];
                        let most = match m.kind.immovable() || data::tower::is_room(m.map) {
                            true => least.saturating_mul(MOST_WOUND),
                            false => u32::MAX,
                        };
                        let share = u64::from(rank.on_monsters.unwrap_or(share));
                        let share = u64::from(m.hp) * share / 100;
                        Roll {
                            damage: (share as u32).clamp(least, most),
                            ..roll
                        }
                    }
                    (_, _, Some(share), _) => {
                        let share = rank.on_monsters.filter(|_| !hero).unwrap_or(share);
                        self.blow(by, share, target, now)
                    }
                    _ => {
                        let more = rank.on_monsters.filter(|_| !hero).unwrap_or(100);
                        let mut roll = self.magic_blow(by, power, target);
                        roll.damage = scaled(roll.damage, f64::from(more) / 100.0);
                        roll
                    }
                };
                critical = roll.critical;
                SkillImpact::Damage(scaled(roll.damage, sp.swing_scale))
            }
        };
        let mut worth = 0;
        if let SkillImpact::Damage(damage) = &mut impact {
            *damage = damage.saturating_add(eaten);
            if lights_flames(id) {
                worth = std::mem::replace(damage, flames::lit(*damage).max(1));
            }
        }
        if !self.impact(by, target, Some((id, sp.level)), impact, now) {
            return;
        }
        if critical {
            self.players[&by].tell(Down::Contact { critical });
        }
        use SkillImpact::{Buff, Cleanse, Displace, Heal};
        if !matches!(impact, Heal(_) | Buff { .. } | Cleanse | Displace { .. }) {
            self.attacks(by, target, now);
        }
        if eaten > 0 {
            self.eat_flames(by, target);
        }
        if worth > 0 {
            self.light(by, target, id, worth, now);
        }
        if id == SNARE {
            self.hold(by, target, (id, sp.level), secs, false, now);
        }
        if s.sort == KRAKENS_REVENGE {
            self.hold(by, target, (id, sp.level), KRAKEN_HOLDS, false, now);
        }
        let mut dealt = false;
        if let SkillImpact::Damage(damage) = impact {
            dealt = true;
            if id != OBLIVION_ID {
                self.count_blow(by, now);
            }
            if let Target::Monster(m) = target {
                let turns = share.is_some() || rank.trace.is_some();
                let from = turns.then_some(sp.stood());
                self.hurt_monster(by, m, damage, from, false, false);
            }
            if s.weapon == rules::gear::KNIFE
                && id != RECALL
                && s.sort != STORM
                && let Some(cell) = self.target_cell(target)
            {
                self.drop_knife(by, cell, now);
            }
            // What it does more to a monster doesn't go on to a hero beside it.
            let on_hero = match rank.on_monsters.filter(|_| !hero) {
                Some(more) => {
                    let among = f64::from(share.unwrap_or(100));
                    scaled(damage, among / f64::from(more.max(1)))
                }
                None => damage,
            };
            if id == THUNDER {
                if matches!(target, Target::Monster(_))
                    && !self.alive(target)
                    && let Some(p) = self.players.get_mut(&by).filter(|p| !p.dead())
                {
                    p.restore(0, p.stats().max_mp * THUNDER_GIVES / 100);
                }
                self.conduct(by, target, damage, on_hero, now);
            }
            if !matches!(id, LIGHTNING | SOUL_BURST | ECHO) {
                self.cut(by, target, damage, now);
                self.arc(by, target, damage, on_hero, now);
            }
        } else if !hero {
            return;
        }
        self.post_hit(target, sp, s, marked, dealt, now);
    }

    /// What follows a spell's blow: knock-ups and knock-backs, marks.
    fn post_hit(
        &mut self,
        target: Target,
        sp: &Spell,
        s: &data::Skill,
        marked: bool,
        dealt: bool,
        now: f64,
    ) {
        let (by, id, from) = (sp.by, sp.id, sp.stood());
        let spell = Some((id, sp.level));
        let Some(cell) = self.target_cell(target) else {
            return;
        };
        if dealt && opens_wounds(id) {
            self.try_gaping_wounds(by, target, now);
        }
        if dealt && id == SHADOW_STEP && self.players[&by].known(GAPING_WOUNDS).is_some() {
            let until = now + PIERCED_MS;
            let f = &mut self.player(by).fight;
            f.pierced.retain(|&(at, until)| at != target && now < until);
            f.pierced.push((target, until));
            f.status.give_buff(GAPING_WOUNDS, 0, until);
        }
        let Some(p) = self.players.get(&by) else {
            return;
        };
        let (here, map) = (p.cell(), p.hero.map);
        match s.sort {
            DANCE => self.displace(by, target, cell, Displacement::Knockup, spell, now),
            _ if id == EARTH_SPLITTER => {
                if sp.held {
                    self.displace(by, target, cell, Displacement::Knockup, spell, now);
                }
            }
            _ if id == TIDE => {
                let way = self.aim_point(by, sp.aim).unwrap_or(sp.from) - sp.from;
                let to = self.walkable_line(map, cell, way, TIDE_PUSH);
                let to = self.landing(map, target, cell, to);
                self.displace(by, target, to, Displacement::Blast, spell, now);
            }
            _ if id == POWDER_KEG => {
                let to = self.walkable_line(map, cell, cell.as_vec2() - sp.from, KEG_PUSH);
                let to = self.landing(map, target, cell, to);
                self.displace(by, target, to, Displacement::Blast, spell, now);
            }
            GALE_BOMB if let Some(keg) = self.keg_near(by, cell) => {
                let way = (keg - cell).as_vec2();
                let to = self.walkable_line(map, cell, way, paces(cell, keg));
                let to = self.landing(map, target, cell, to);
                self.displace(by, target, to, Displacement::Blast, spell, now);
            }
            GALE_BOMB | DASH_HIT | STAR_ARROW => {
                let (origin, steps, motion) = match s.sort {
                    GALE_BOMB => {
                        let centre = self.aim_cell(by, sp.aim).unwrap_or(from);
                        (centre, 6, Displacement::Blast)
                    }
                    STAR_ARROW => (from, STAR_ARROW_PUSH, Displacement::Knockback),
                    _ => (here, 2, Displacement::Knockback),
                };
                let origin = if s.sort == GALE_BOMB && cell == origin {
                    here
                } else {
                    origin
                };
                let to = self.walkable_line(map, cell, (cell - origin).as_vec2(), steps);
                let to = self.landing(map, target, cell, to);
                self.displace(by, target, to, motion, spell, now);
                if dealt
                    && s.sort == DASH_HIT
                    && self.players[&by].fight.status.buff(DASH_ID, now).is_some()
                {
                    self.player(by).fight.status.drop_buff(DASH_ID);
                    self.send_me(by);
                    self.hold(by, target, (id, sp.level), PARRY_STUN_SECS, false, now);
                }
            }
            _ if id == DEATH_BLOW => {
                if !self.alive(target) {
                    self.player(by).fight.status.cool(DEATH_BLOW, 0.0);
                    self.send_me(by);
                }
            }
            SERENITY if !dealt => {}
            WHIRLWIND_KICK | LEAP_KICK | CRIPPLING_PALM | SERENITY => {
                self.hurl(by, target, cell, (id, sp.level), s, now)
            }
            BLADE_TEMPEST => {
                self.try_black_spot(by, target, true, now);
                self.player(by).fight.status.cool(EAGLE_EYE, 0.0);
            }
            // One spot is one free shot.
            _ if id == EAGLE_EYE && marked => {
                self.player(by).fight.status.cool(EAGLE_EYE, 0.0);
                self.impact(by, target, None, SkillImpact::Mark(0), now);
            }
            _ if dealt => self.try_black_spot(by, target, false, now),
            _ => {}
        }
    }

    /// A monk throws `target`, which stands at `cell`: up, away or to his side. Whoever stands in
    /// its way is struck by it. A hero is thrown as seldom as it is held.
    fn hurl(
        &mut self,
        by: u32,
        target: Target,
        cell: IVec2,
        spell: (u32, usize),
        s: &data::Skill,
        now: f64,
    ) {
        if let Target::Hero(q) = target
            && now < self.players[&q].fight.steady_at
        {
            return;
        }
        // An aide is as heavy as a king: a wall to throw others against.
        let light = match target {
            Target::Monster(m) => (self.monsters.get(&m))
                .is_some_and(|m| !m.kind.immovable() && m.kind.king.is_none()),
            Target::Hero(_) => true,
        };
        let rank = &s.ranks[spell.1];
        let stuns = s.sort == CRIPPLING_PALM && self.below(100) < rank.percent;
        if !light && s.sort != WHIRLWIND_KICK {
            if stuns {
                self.hold(by, target, spell, rank.step_secs, false, now);
            }
            return;
        }
        let p = &self.players[&by];
        let (here, map) = (p.cell(), p.hero.map);
        let at = cell.as_vec2();
        let (to, motion, struck, wall) = match s.sort {
            CRIPPLING_PALM => {
                let held = self.holders(map, here, 2, Some(target));
                let beside = self.map(map).and_then(|m| {
                    geo::strike_landing(cell, here, |c| m.walkable(c) && !held.contains(c))
                });
                let to = beside.unwrap_or(cell);
                let reach = to.as_vec2().distance(at);
                let met = self.in_line(by, at, to.as_vec2(), reach, CRASH_WIDTH, now);
                let met =
                    (met.into_iter()).find(|m| m.0 != target && m.1 > 0.0 && !self.flies(m.0, now));
                (to, Displacement::Drag, met.map(|m| m.0), false)
            }
            LEAP_KICK | SERENITY => {
                let away = (cell - here).as_vec2();
                let end = self.walkable_line(map, cell, away, KICK_PUSH);
                // It flies into the nearest that stands about where it is kicked.
                let near: Vec<_> = (self.hostiles(by, now))
                    .map(|(t, _, other)| (t, other - at))
                    .filter(|&(t, off)| {
                        let far = off.length();
                        t != target
                            && !self.flies(t, now)
                            && far <= KICK_PUSH as f32 + 1.0
                            && off.dot(away.normalize_or_zero()) > far * CRASH_COS
                    })
                    .collect();
                let behind = (near.into_iter())
                    .filter_map(|(t, off)| {
                        let steps = off.length().round() as i32 - 1;
                        let end = self.walkable_line(map, cell, off, steps);
                        let open = end == geo::walkable_line(cell, off, steps, |_| true);
                        open.then_some((t, end, off.length_squared()))
                    })
                    .min_by(|a, b| a.2.total_cmp(&b.2));
                let to = behind.map_or(end, |m| m.1);
                let to = self.landing(map, target, cell, to);
                let wall = end != geo::walkable_line(cell, away, KICK_PUSH, |_| true);
                (to, Displacement::Hurl, behind.map(|m| m.0), wall)
            }
            _ => (cell, Displacement::Knockup, None, false),
        };
        let mut into = struck
            .and_then(|t| self.target_cell(t))
            .map_or(vec![], |at| {
                self.around(by, at.as_vec2(), CRASH_REACH, geo::MOST, Some(target), now)
            });
        into.retain(|&t| !self.flies(t, now));
        if !into.is_empty() || wall {
            let share = rank.weapon_share().unwrap_or(100) * CRASH_SHARE / 100;
            let crash = Pending::Crash {
                by,
                spell,
                thrown: target,
                into,
                damage: self.blow(by, share, target, now),
            };
            self.schedule(now + f64::from(motion.duration()) * 0.6, crash);
        }
        self.displace(by, target, to, motion, Some(spell), now);
        if stuns && self.alive(target) {
            self.hold(by, target, spell, rank.step_secs, false, now);
        }
        if let Target::Hero(q) = target {
            let f = &mut self.player(q).fight;
            f.steady_at = f.steady_at.max(now + STEADY_MS);
        }
        if light && let Some(aloft) = self.aloft(target) {
            *aloft = Some((by, now + ALOFT_MS));
        }
    }

    fn aloft(&mut self, target: Target) -> Option<&mut Option<(u32, f64)>> {
        match target {
            Target::Monster(m) => self.monsters.get_mut(&m).map(|m| &mut m.marks.aloft),
            Target::Hero(q) => self.players.get_mut(&q).map(|q| &mut q.fight.aloft),
        }
    }

    /// The body `thrown` strikes those in its way, who fall, or a wall.
    fn crash(
        &mut self,
        by: u32,
        spell: (u32, usize),
        thrown: Target,
        into: Vec<Target>,
        Roll {
            damage,
            mut critical,
        }: Roll,
        now: f64,
    ) {
        for target in std::iter::once(thrown).chain(into.iter().copied()) {
            // What the first throws back may fell him.
            let strikes = self.alive(Target::Hero(by)) && self.alive(target);
            if !strikes || !self.hostile(by, target, now) {
                continue;
            }
            match target {
                Target::Monster(m) => self.hurt_monster(by, m, damage, None, false, false),
                Target::Hero(q) => {
                    if !self.impact_hero(by, q, Some(spell), SkillImpact::Damage(damage), now) {
                        continue;
                    }
                }
            }
            if critical {
                self.players[&by].tell(Down::Contact { critical });
                critical = false;
            }
        }
        for target in into {
            let Some(cell) = self.target_cell(target).filter(|_| self.alive(target)) else {
                continue;
            };
            if let Target::Hero(q) = target
                && now < self.players[&q].fight.steady_at
            {
                continue;
            }
            self.displace(by, target, cell, Displacement::Fall, Some(spell), now);
            self.hold(by, target, spell, FALL_SECS, false, now);
        }
    }

    /// Mortal Drag's hook takes hold.
    fn land_drag(&mut self, by: u32, target: Target, to: IVec2, now: f64) {
        if self.alive(Target::Hero(by))
            && self.hostile(by, target, now)
            && let Some(from) = self.target_cell(target)
        {
            let to = self.landing(self.players[&by].hero.map, target, from, to);
            let mut skills = self.players[&by].hero.skills.iter().copied();
            let spell = skills.find(|&(id, _)| skill(id).is_some_and(|s| s.sort == MORTAL_DRAG));
            self.displace(by, target, to, Displacement::Drag, spell, now);
        }
    }

    // ---- Time ----

    /// How long until something is due to land.
    pub(super) fn next_blow(&self) -> Duration {
        let due = self.pending.last().map_or(f64::MAX, |p| p.0);
        let wait = (due - self.now()).clamp(0.0, 1000.0);
        Duration::from_secs_f64(wait / 1000.0)
    }

    /// Lands what is due.
    pub(super) fn land_due(&mut self, now: f64) {
        // A blow can cancel another already due in the same tick.
        while let Some((at, what)) = self.pending.pop_if(|p| p.0 <= now) {
            match what {
                Pending::Blow {
                    by,
                    target,
                    damage,
                    from,
                    reach,
                    knife,
                } => {
                    self.land_blow(by, target, damage, from, reach, knife, false, now);
                }
                Pending::Rope {
                    by,
                    from,
                    way,
                    flown,
                } => self.rope_flies(by, from, way, flown, at),
                Pending::Keg { by, at } => {
                    if self.players.contains_key(&by) {
                        self.light_kegs(by, at.as_vec2(), KEG_REACH, now);
                    }
                }
                Pending::MonsterBlow { monster, target } => {
                    self.land_monster_blow(monster, target, now)
                }
                Pending::Marked(m) => self.land_marked(m, at, now),
                Pending::King { king, map, cell } => self.king_comes(king, map, cell, now),
                Pending::Spell(spell) => self.land_spell(*spell, at, now),
                Pending::Throw(throw) => self.fly(throw, at, now),
                Pending::Crash {
                    by,
                    spell,
                    thrown,
                    into,
                    damage,
                } => self.crash(by, spell, thrown, into, damage, now),
                Pending::Drag { by, target, to } => self.land_drag(by, target, to, now),
                Pending::Cast {
                    by,
                    skill,
                    aim,
                    from,
                } => self.cast(by, skill, aim, from),
            }
        }
    }

    /// Lands what is due, and moves every hero's and monster's status on.
    pub(super) fn fight_tick(&mut self, now: f64) {
        self.land_due(now);
        self.placed_tick(now);
        self.burn(now);
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for id in ids {
            self.hero_tick(id, now);
        }
        let busy = self.busy.iter().copied();
        let ailing: Vec<u32> = busy
            .filter(|id| self.monsters.get(id).is_some_and(|m| m.marks.ailing()))
            .collect();
        for id in ailing {
            let m = self.monster(id);
            if let Some((poison, by)) = m.marks.poison {
                let mut slot = Some(poison);
                let bite = Poison::tick(&mut slot, m.hp, now);
                m.marks.poison = slot.map(|p| (p, by));
                if let Some(bite) = bite {
                    self.hurt_monster(by, id, bite, None, true, false);
                }
            }
            let m = self.monster(id);
            let thief = m.kind.thief;
            if let Some((bite, by)) = Bleed::tick(&mut m.marks.bleed, now)
                && !thief
            {
                self.hurt_monster(by, id, bite, None, false, false);
            }
        }
    }

    /// Hero `id`, no longer flying over blocked ground, jumps down beside it.
    fn come_down(&mut self, id: u32, now: f64) {
        let p = &self.players[&id];
        let (map, cell) = (p.hero.map, p.cell());
        if p.fight.status.flying(now) || p.editing || self.walkable(map, cell) {
            return;
        }
        let Some(to) = self.map(map).and_then(|m| m.landing(cell)) else {
            return;
        };
        let motion = Displacement::Landing;
        let q = self.place_player(id, map, to.to_array());
        q.displaced_until = now + f64::from(motion.duration());
        let cell = to.to_array();
        self.tell_impact(id, id, None, SkillImpact::Displace { cell, motion });
        self.refresh(id);
    }

    fn hero_tick(&mut self, id: u32, now: f64) {
        self.pk_tick(id, now);
        self.come_down(id, now);
        self.pay_debt(id, now);
        let ult = self.players[&id].fight.status.ult;
        if ult.is_some_and(|ult| ult.id == OBLIVION_ID && now >= ult.until) {
            self.let_go(id, now);
        }
        let p = self.player(id);
        p.fight.wounded = now < p.fight.status.wounded_until;
        p.fade_shadow(now);
        p.fight.praying &= p.gesture != 0;
        let p = &self.players[&id];
        let prays = p.fight.praying;
        let near = !prays
            && p.heroes.iter().any(|q| {
                self.players.get(q).is_some_and(|q| {
                    q.fight.praying && q.gesture != 0 && paces(q.cell(), p.cell()) <= LUCK_CELLS
                })
            });
        let p = self.player(id);
        let near = near && !p.dead();
        p.fight.status.luck.turn(prays, near, now);
        if p.dead() {
            self.refresh_look(id);
            self.send_me(id);
            return;
        }
        let (knife, steed) = {
            let inv = p.worn();
            (inv.knife().is_some(), inv.steed())
        };
        let gesture = p.gesture;
        let max = p.stats();
        let detox = p.share(data::Gift::Detoxication);
        // A second at a time, counted from its last charge, as the client's bar fills.
        let ticks = ((now - p.fight.vigor_at) / 1000.0).max(0.0) as u32;
        if steed.is_none() {
            p.fight.vigor_at = now;
        } else if ticks > 0 {
            let max_vigor = p.worn().max_vigor();
            let f = &mut p.fight;
            let st = &mut f.status;
            if st.vigor < max_vigor || st.winded {
                let gain = rules::gear::vigor_regen(max_vigor, !st.mounted || gesture == hero::SIT);
                st.vigor = (st.vigor + ticks.saturating_mul(gain)).min(max_vigor);
                st.winded = rules::gear::winded(st.winded, st.vigor, max_vigor);
            }
            f.vigor_at += f64::from(ticks) * 1000.0;
        }
        let f = &mut p.fight;
        let st = &mut f.status;
        let mut look = false;
        if st.mounted && steed.is_none() {
            st.mounted = false;
            look = true;
        }
        if st.ult.is_some_and(|ult| now >= ult.until) {
            look |= st.epic.take().is_some();
            match st.ult.take().unwrap().id {
                SHURIKEN_VORTEX => st.vortex_until = 0.0,
                FATAL_STRIKE => st.fatal_strike_until = 0.0,
                _ => {}
            }
        }
        if !knife {
            st.flurry_until = 0.0;
            st.turn_off(BLADE_FLURRY);
        }
        st.forget_past(now);
        p.fit_life();
        let bite = Poison::tick(&mut p.fight.status.poison, p.hero.hp, now)
            .map(|bite| (u64::from(bite) * u64::from(100 - detox.min(100)) / 100).max(1) as u32);
        if now - p.fight.regen_at >= REGEN_MS {
            p.fight.regen_at = now;
            let [life, mana] = [
                (data::Gift::LifeRegen, max.max_hp / 100),
                (data::Gift::ManaRegen, max.max_mp * 3 / 100),
            ]
            .map(|(g, own)| own + p.gift(g).max(0) as u32);
            let rest = if gesture == hero::SIT {
                p.share(data::Gift::Rest)
            } else {
                0
            };
            let (life, mana) = (
                life + max.max_hp * rest / 100,
                mana + max.max_mp * rest / 100,
            );
            if life > 0 || mana > 0 {
                p.restore(life, mana);
            }
        }
        let mut drunk = p.fight.tick_potions(now);
        if p.among_heroes(now) {
            use rules::gear::{POTION_IN_DUEL, POTION_PARTS};
            let most = max.max_hp * POTION_IN_DUEL / 100 / POTION_PARTS;
            drunk[0] = drunk[0].min(most.max(1));
        }
        if drunk != [0, 0] {
            p.restore(drunk[0], drunk[1]);
        }
        let bled = Bleed::tick(&mut p.fight.bleed, now);
        let bled = bled.map(|(bite, by)| {
            let bite = reduce(bite, AMONG_HEROES);
            (p.fight.shock(by, bite, max.max_hp, now), by)
        });
        let poisoned = bite.map(|bite| match p.fight.poisoner {
            Some(by) if by != id => (reduce(bite, AMONG_HEROES), by),
            _ => (bite, id),
        });
        for (bite, by) in poisoned.into_iter().chain(bled) {
            // One who is gone can't be blamed.
            let by = if self.players.contains_key(&by) {
                by
            } else {
                id
            };
            self.take_blow(id, Target::Hero(by), bite, now);
        }
        if look {
            self.refresh_look(id);
        }
        self.send_me(id);
    }

    /// Tells hero `id`'s client what changed of its numbers and status.
    pub(super) fn send_me(&mut self, id: u32) {
        let now = self.now();
        let Some(p) = self.players.get_mut(&id) else {
            return;
        };
        let (hp, mp, level, exp) = (p.hero.hp, p.hero.mp, p.hero.level, p.hero.exp);
        let vitals = [hp.into(), mp.into(), level.into(), exp];
        let sent = p.fight.sent.take();
        if sent.as_ref().is_none_or(|(_, sent)| *sent != vitals) {
            p.tell(Down::Vitals { hp, mp, level, exp });
        }
        // Copied only when it changed.
        let status = match sent {
            Some((status, _)) if status == p.fight.status => status,
            _ => {
                p.tell(Down::Status(Box::new(p.fight.status.shifted(-now))));
                p.fight.status.clone()
            }
        };
        p.fight.sent = Some((status, vitals));
        let effects = p.effects(now);
        if effects != p.fight.visible {
            p.fight.visible = effects;
            self.tell_watchers(id, Down::Effects { id, effects });
        }
    }

    /// Shows hero `id` as it now looks to all who see it.
    pub(super) fn refresh_look(&mut self, id: u32) {
        let now = self.now();
        let p = self.player(id);
        let look = p.derived_look(now);
        if look != p.look {
            p.look = look;
            self.tell_near(id, Down::Looked { id, look });
        }
    }
}

fn cast_told(by: u32, skill: u32, level: usize, aim: Aim) -> Down {
    Down::Cast {
        by,
        skill,
        level,
        aim,
    }
}

fn spell_effect(id: u32, skill: u32, level: usize) -> Down {
    Down::SpellEffect { id, skill, level }
}

/// How long until Blade Flurry's front has gone `off`.
fn flurry_age(off: Vec2) -> f64 {
    let distance = geo::front(off);
    let mut age = 0.0;
    while age < 3000.0 && flurry_front(age) < distance {
        age += 33.0;
    }
    age
}

/// `damage` less `cut` percent of it, at least 1.
fn reduce(damage: u32, cut: u32) -> u32 {
    (u64::from(damage) * u64::from(100 - cut.min(100)) / 100).max(1) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blows_and_spells_wait_only_for_each_others_hit() {
        let mut f = Fighter::new(0.0);
        f.swung(1000.0, SWING_MS, BLOW_MS);
        assert_eq!((f.next_swing, f.next_cast), (2000.0, 1360.0));
        f.chanted(1360.0, ATTACK, CAST_MS);
        assert_eq!((f.next_swing, f.next_cast), (2000.0, 2160.0));
        f.chanted(2160.0, ATTACK, 2000.0);
        assert_eq!((f.next_swing, f.next_cast), (4160.0, 4160.0));
    }

    #[test]
    fn a_swing_heard_late_or_early_keeps_the_beat() {
        let mut f = Fighter::new(0.0);
        f.swung(1000.0, SWING_MS, BLOW_MS);
        for (at, due) in [(2060.0, 3000.0), (2940.0, 4000.0)] {
            f.swung(at, SWING_MS, BLOW_MS);
            assert_eq!(f.next_swing, due);
        }
        f.swung(5000.0, SWING_MS, BLOW_MS);
        assert_eq!(f.next_swing, 6000.0);
    }
}
