//! Fighting as the server decides it: blows and spells, whom they reach and what they do, and
//! what they leave on heroes and monsters. A client asks to swing or cast; what comes of it is
//! worked out here and told to everyone who sees it.

use glam::{IVec2, Vec2};
use net::{Aim, Displacement, Down, SkillImpact, Target};
use rules::gear::{Gear, Inventory};
use rules::geo::{self, paces};
use rules::hero::{self, Look, Profession, Stats, mitigate};
use rules::skill::*;
use rules::status::{ActiveXp, Poison, Status};

use super::{Player, World};

/// What a client's clock may run ahead of the server's.
const SLACK_MS: f64 = 80.0;
/// What a role may have moved since the client aimed.
const SLACK_CELLS: i32 = 2;
/// An arrow's flight, a world pixel.
const ARROW_MS_PER_PIXEL: f64 = 0.7;

const COUNTER_KILL_MS: f64 = 15_000.0;

/// What the tree's chances leave: a bleed's bites a second apart, a broken armor's time and
/// what it takes off a hero's defense or adds to a monster's hurt, a stun and a slow.
const BLEED_BITES: u32 = 3;
const BLEED_EVERY_MS: f64 = 1000.0;
const BREAK_MS: f64 = 5000.0;
const BREAK_SHARE: u32 = 30;
const STUN_MS: f64 = 1500.0;
const SLOW_MS: f64 = 3000.0;
/// Once held by a skill, none may hold it again until this long after.
const STEADY_MS: f64 = 3000.0;
/// Chance in 100 that Lucky Time doubles a blow, or takes away one on its hero.
const LUCK: u32 = 5;
/// How near one who prays shares Lucky Time.
const LUCK_CELLS: i32 = 3;
/// A foe below this share of its life takes an execute's more.
const EXECUTE_BELOW: u32 = 33;
/// Life and mana regeneration come this often.
const REGEN_MS: f64 = 5000.0;
/// Most of a cooldown the tree may take off.
const MOST_COOLDOWN_CUT: i32 = 60;

/// Something on its way that lands later.
pub(super) enum Pending {
    /// A hero's normal blow: it lands if `target` is still within `reach` of `from`; a shot
    /// was settled when loosed.
    Blow {
        by: u32,
        target: Target,
        damage: Option<u32>,
        from: IVec2,
        reach: i32,
        knife: bool,
    },
    /// A monster's swing, a guard's maybe at another monster.
    MonsterBlow { monster: u32, target: Target },
    /// `king` comes where its last aide fell.
    King {
        king: &'static str,
        map: net::MapId,
        cell: IVec2,
    },
    /// A spell hurting or helping where it lands.
    Spell(Box<Spell>),
    /// Mortal Drag pulls its target behind the caster.
    Drag { by: u32, target: Target, to: IVec2 },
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
    settled: Option<u32>,
    pulses: u32,
    gap: f64,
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
            pulses: 1,
            gap: 0.0,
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
    visible: net::Effects,
    pub xp_at: f64,
    /// Its last step, blow or spell; its last vigor regained; when galloping spent the last.
    pub busy_at: f64,
    pub vigor_at: f64,
    pub vigor_out: f64,
    /// Who poisons it, for whose blow the poison's bites are.
    pub poisoner: Option<u32>,
    pub bleed: Option<Bleed>,
    pub broken_until: f64,
    pub steady_at: f64,
    /// It prays for Lucky Time as long as it holds its pose.
    pub praying: bool,
    /// Its player held Ctrl for its last blow or spell: guards are fair game to it.
    pub guards: bool,
    pub regen_at: f64,
    /// What its client was last told.
    pub sent: Option<(Status, [u64; 4])>,
}

impl Fighter {
    /// A swing at `now`, its hit `hit` ms on: counted from when it was due, so what came late
    /// doesn't hold up the next.
    fn swung(&mut self, now: f64, gap: f64, hit: f64) {
        let due = if (now - self.next_swing).abs() <= SLACK_MS {
            self.next_swing
        } else {
            now
        };
        self.next_swing = due + gap;
        self.next_cast = self.next_cast.max(now + hit);
    }

    /// Nothing ails it any more.
    pub(super) fn cleanse(&mut self) {
        self.status.cleanse();
        (self.poisoner, self.bleed, self.broken_until) = (None, None, 0.0);
    }

    #[cfg(test)]
    pub fn rest(&mut self) {
        (self.next_swing, self.next_cast) = (0.0, 0.0);
    }

    /// A spell cast at `now`, holding its caster for `root` ms.
    fn chanted(&mut self, now: f64, root: f64) {
        self.next_cast = now + root.max(SWING_MS);
        self.next_swing = self.next_swing.max(now + root);
    }

    pub fn new(now: f64) -> Self {
        Self {
            visible: net::Effects::default(),
            status: Status::default(),
            next_swing: 0.0,
            next_cast: 0.0,
            xp_at: now,
            busy_at: now,
            vigor_at: now,
            vigor_out: f64::NEG_INFINITY,
            poisoner: None,
            bleed: None,
            broken_until: 0.0,
            steady_at: 0.0,
            praying: false,
            guards: false,
            regen_at: now,
            sent: None,
        }
    }
}

/// What spells and poisons leave on a monster.
#[derive(Default)]
pub(super) struct Marks {
    pub poison: Option<(Poison, u32)>,
    pub black_spot_until: f64,
    pub bleed: Option<Bleed>,
    pub broken_until: f64,
    pub slow_until: f64,
    pub steady_at: f64,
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

fn skill(id: u32) -> Option<&'static data::Skill> {
    data::get().skill_of(id)
}

impl Player {
    pub(super) fn effects(&self, now: f64) -> net::Effects {
        let mut effects = net::Effects::at(&self.fight.status, now);
        if effects.mounted {
            effects.mount_speed = self.worn_inv().mount_speed(&self.hero.subclasses);
        }
        effects
    }

    pub(super) fn inv(&self) -> Inventory {
        Inventory {
            perseveres: self.known(PERSEVERANCE_ID).is_some(),
            ..Inventory::from_stacks(
                &self.hero.bag,
                &self.hero.worn,
                &self.hero.alt,
                self.hero.alt_on,
            )
        }
    }

    /// Equipped slots only (no bag scan), for read-only combat/tick checks.
    pub(super) fn worn_inv(&self) -> Inventory {
        Inventory::from_stacks(&[], &self.hero.worn, &self.hero.alt, self.hero.alt_on)
    }

    pub(super) fn set_inv(&mut self, inv: &Inventory) {
        (self.hero.bag, self.hero.worn, self.hero.alt) = inv.stacks();
        self.hero.alt_on = inv.alt_on;
        self.dirty = true;
    }

    pub(super) fn profession(&self) -> Profession {
        Profession(self.hero.profession)
    }

    pub(super) fn stats(&self) -> Stats {
        let inv = self.worn_inv();
        hero::stats(
            self.profession(),
            self.hero.level,
            inv.worn_items(),
            &self.hero.subclasses,
            &self.hero.tree,
        )
    }

    /// What its subclasses and passive tree give of `gift`, for what it wears.
    pub(super) fn gift(&self, gift: data::Gift) -> i32 {
        let inv = self.worn_inv();
        self.hero.subclasses.gift(gift) as i32 + self.hero.tree.gift(gift, inv.worn_items())
    }

    /// `gift` as a share of 100: none below 0, all above 100.
    pub(super) fn share(&self, gift: data::Gift) -> u32 {
        self.gift(gift).clamp(0, 100) as u32
    }

    /// `ms` less what its cooldown reduction takes off.
    pub(super) fn cooldown(&self, ms: f64) -> f64 {
        let cut = self
            .gift(data::Gift::CooldownReduction)
            .clamp(0, MOST_COOLDOWN_CUT);
        ms * f64::from(100 - cut) / 100.0
    }

    /// A skill it knows: its level and its numbers there.
    pub(super) fn known(
        &self,
        id: u32,
    ) -> Option<(usize, &'static data::Skill, &'static data::Rank)> {
        let &(_, level) = self.hero.skills.iter().find(|&&(kind, _)| kind == id)?;
        let s = skill(id)?;
        Some((level, s, s.ranks.get(level)?))
    }

    /// How it looks: a ghost, Path of Shadow's suit, or its clothes.
    pub(super) fn derived_look(&self, now: f64) -> Look {
        let inv = self.worn_inv();
        let ghost = self.dead() && now >= self.hero.died_at as f64 + hero::GHOST_MS;
        hero::effective_look(
            &inv,
            self.hero.body,
            self.hero.hair,
            ghost,
            self.fight.status.shadow,
            self.fight.status.mounted,
        )
    }

    /// Whether it may cast a skill it knows: passives fire by themselves, and the hands and
    /// form must be right.
    fn can_cast(&self, level: usize, s: &data::Skill) -> bool {
        if passive(s) || (self.hero.map.key() == "market" && !s.market) {
            return false;
        }
        let arrows = if s.weapon == 500 {
            arrows_per_cast(s.represent, level)
        } else {
            0
        };
        let inv = if arrows > 0 {
            self.inv()
        } else {
            self.worn_inv()
        };
        let shadow = self.fight.status.shadow;
        let form = match s.needs_status {
            SHADOW => shadow,
            _ => !(shadow && s.weapon == 500),
        };
        form && held(s.weapon, inv.hands())
            && (arrows == 0
                || inv
                    .available_arrows(self.profession(), self.hero.level)
                    .is_some_and(|stack| stack.amount >= arrows))
    }

    fn xp_castable(&self, id: u32, s: &data::Skill, now: f64) -> bool {
        let st = &self.fight.status;
        s.tab != data::Tab::Xp || st.xp_ready(now) || st.continued_xp(now) == Some(id)
    }

    fn holds(&self, family: u32) -> bool {
        self.worn_inv().hands().any(|id| id / 1000 == family)
    }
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
                                self.kinds[&self.spawns[m.spawn].kind].guard,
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
                    && self.pk_allows(by, q, now)
            }
        }
    }

    /// Whether hero `by`'s PK mode lets it attack hero `q`.
    pub(super) fn pk_allows(&self, by: u32, q: u32, now: f64) -> bool {
        let (Some(p), Some(q)) = (self.players.get(&by), self.players.get(&q)) else {
            return false;
        };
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
                .is_some_and(|q| q.infamy(now).innocent() && !q.jailed() && q.room().is_none())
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
        let was = p.infamy(now);
        p.crime_until = now + rules::pk::CRIME_MS;
        if !was.crime {
            let infamy = p.infamy(now);
            self.tell_near(by, Down::Infamy { id: by, infamy });
        }
    }

    /// Hero `by` killed hero `id`, `innocent` as it was: that earns PK points, and a black name
    /// is jailed there and then. Nobody cares what happens in jail.
    fn pk_kill(&mut self, by: u32, id: u32, innocent: bool, now: f64) {
        let Some(q) = self.players.get(&id) else {
            return;
        };
        if by == id || q.jailed() || q.room().is_some() {
            return;
        }
        let black = q.infamy(now).black();
        if innocent {
            self.earn_pk(by, rules::pk::KILL_POINTS, now);
        }
        if black {
            self.send_to_jail(id, now);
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
        let p = self.players.get_mut(&id).unwrap();
        let mut changed = false;
        if p.crime_until > 0.0 && now >= p.crime_until {
            p.crime_until = 0.0;
            changed = true;
        }
        if now >= p.pk_decay_at {
            p.pk_decay_at = now + rules::pk::DECAY_MS;
            if p.hero.pk_points > 0 {
                let mut infamy = p.infamy(now);
                infamy.decay(p.jailed());
                p.hero.pk_points = infamy.points;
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
    fn hostiles(&self, by: u32, now: f64) -> Vec<(Target, Vec2, Vec2)> {
        let p = &self.players[&by];
        p.monsters
            .iter()
            .map(|&m| Target::Monster(m))
            .chain(p.heroes.iter().map(|&q| Target::Hero(q)))
            .filter(|&t| self.hostile(by, t, now))
            .filter_map(|t| {
                let cell = self.target_cell(t)?;
                let left = match t {
                    Target::Monster(id) => self
                        .monsters
                        .get(&id)
                        .filter(|m| now - m.stepped < super::STEP_MS)
                        .map_or(cell, |m| m.left),
                    Target::Hero(_) => cell,
                };
                Some((t, left.as_vec2(), cell.as_vec2()))
            })
            .collect()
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
        let (hero, monster) = match target {
            Target::Hero(q) => (Some(q), None),
            Target::Monster(m) => (None, Some(m)),
        };
        let held = self.holders(map, from, paces(from, to) + 1, hero, monster);
        let Some(m) = self.map(map) else {
            return from;
        };
        geo::line(from, to)
            .into_iter()
            .rev()
            .find(|&c| m.walkable(c) && !held.contains(&c))
            .unwrap_or(from)
    }

    pub(super) fn schedule(&mut self, at: f64, what: Pending) {
        self.pending.push((at, what));
    }

    fn aura_power(&self, id: u32, aura: u32, now: f64) -> u32 {
        let p = &self.players[&id];
        std::iter::once(p)
            .chain(
                p.heroes
                    .iter()
                    .filter_map(|q| self.players.get(q))
                    .filter(|q| p.team.is_some() && p.team == q.team && q.hero.map == p.hero.map),
            )
            .filter(|q| {
                !q.dead()
                    && if aura == MAGIC_DEFENDER {
                        now < q.fight.status.defender_until && q.holds(rules::gear::SHIELD)
                    } else {
                        q.fight.status.aura == Some(aura)
                    }
            })
            .filter_map(|q| {
                let (_, _, rank) = q.known(aura)?;
                let power = if aura == MAGIC_DEFENDER {
                    1
                } else {
                    rank.power
                };
                geo::near(q.cell(), p.cell(), rank.range).then_some(power)
            })
            .max()
            .unwrap_or(0)
    }

    fn blow(&mut self, by: u32, mut share: u32, target: Target, now: f64) -> u32 {
        let s = self.players[&by].stats();
        let st = &mut self.players.get_mut(&by).unwrap().fight.status;
        if let Some((charge, until)) = st.charged.take()
            && now < until
        {
            share += charge.saturating_sub(100);
        }
        let (xp, active) = (st.xp_buff(now), st.active_xp.map(|x| x.id));
        let mut damage = u64::from(self.range(s.min_attack, s.max_attack)) * u64::from(share) / 100;
        if let Some(xp) = xp {
            let xp = match (target, active) {
                (Target::Hero(_), Some(SUPERMAN)) => 190,
                _ => xp,
            };
            damage = damage * u64::from(xp) / 100;
        }
        let resist = match target {
            Target::Hero(q) => self.aura_power(q, FEND_AURA, now) as i32 + self.immunity(target),
            Target::Monster(_) => 0,
        };
        let crit = self.aura_power(by, TYRANT_AURA, now) as i32
            + self.players[&by].gift(data::Gift::CriticalStrike)
            - resist;
        if crit > 0 && (self.below(100) as i32) < crit {
            let more = self.players[&by].gift(data::Gift::CriticalDamage).max(-50);
            damage = damage * (150 + more) as u64 / 100;
        }
        let execute = self.players[&by].gift(data::Gift::Execute);
        if execute > 0 && self.low(target) {
            damage = damage * (100 + execute) as u64 / 100;
        }
        if self.lucky(by, now) {
            damage *= 2;
        }
        damage.clamp(1, u64::from(u32::MAX)) as u32
    }

    /// Whether Lucky Time helps hero `id` this once.
    fn lucky(&mut self, id: u32, now: f64) -> bool {
        self.players[&id].fight.status.luck.on(now) && self.below(100) < LUCK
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

    /// Hero `id` sends its Reflect's share of a blow of `damage` back to `by`.
    fn send_back(&mut self, id: u32, by: Target, damage: u32, now: f64) {
        let Some(share) = self
            .players
            .get(&id)
            .and_then(|p| p.fight.status.reflect(now))
        else {
            return;
        };
        let back = (u64::from(damage) * u64::from(share) / 100) as u32;
        if back == 0 || !self.alive(by) {
            return;
        }
        match by {
            Target::Monster(m) => self.hurt_monster(id, m, back, None, false, false),
            Target::Hero(q) => self.take_blow(q, Target::Hero(id), back, now),
        }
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
        let impact = SkillImpact::Hold { secs, disarm };
        match target {
            Target::Monster(m) => {
                let stands = self.monsters.get(&m).is_none_or(|m| {
                    now < m.marks.steady_at || self.kinds[&self.spawns[m.spawn].kind].immovable()
                });
                if !stands {
                    self.mark_monster(by, m, Some(spell), impact, now);
                }
            }
            Target::Hero(q) => {
                self.impact_hero(by, q, Some(spell), impact, now);
            }
        }
    }

    /// Whether `target` is below `EXECUTE_BELOW` of its life.
    fn low(&self, target: Target) -> bool {
        let (hp, max) = match target {
            Target::Monster(m) => self.monsters.get(&m).map_or((0, 0), |m| (m.hp, m.life)),
            Target::Hero(q) => self
                .players
                .get(&q)
                .map_or((0, 0), |q| (q.hero.hp, q.stats().max_hp)),
        };
        hp > 0 && u64::from(hp) * 100 < u64::from(max) * u64::from(EXECUTE_BELOW)
    }

    /// What hero `by`'s blow of `damage` may leave on `target`: a bleed, broken armor, a stun
    /// or a slow, by its chances.
    fn after_blow(&mut self, by: u32, target: Target, damage: u32, now: f64) {
        let Some(p) = self.players.get(&by) else {
            return;
        };
        let [broken, bleed, stun, slow] = [
            data::Gift::ArmorBreak,
            data::Gift::Bleed,
            data::Gift::Stun,
            data::Gift::Slow,
        ]
        .map(|g| p.share(g));
        let bite = (u64::from(damage) * u64::from(bleed) / 100 / u64::from(BLEED_BITES)) as u32;
        let bleed = (bite > 0).then_some(Bleed {
            bite,
            left: BLEED_BITES,
            next: now + BLEED_EVERY_MS,
            by,
        });
        let [broken, stun, slow] = [broken, stun, slow].map(|c| c > 0 && self.below(100) < c);
        match target {
            Target::Monster(id) => {
                let Some(m) = self.monsters.get_mut(&id).filter(|m| m.hp > 0) else {
                    return;
                };
                if broken {
                    m.marks.broken_until = now + BREAK_MS;
                }
                if bleed.is_some() {
                    m.marks.bleed = bleed;
                }
                if stun {
                    m.next_swing = m.next_swing.max(now + STUN_MS);
                    m.next_step = m.next_step.max(now + STUN_MS);
                }
                if slow {
                    m.marks.slow_until = now + SLOW_MS;
                }
            }
            Target::Hero(id) => {
                let Some(q) = self.players.get_mut(&id).filter(|q| !q.dead()) else {
                    return;
                };
                if broken {
                    q.fight.broken_until = now + BREAK_MS;
                }
                if bleed.is_some() {
                    q.fight.bleed = bleed;
                }
                if slow {
                    q.fight.status.slowed_until = now + SLOW_MS;
                }
                if stun {
                    q.fight.status.stunned_until = now + STUN_MS;
                    self.cancel_pending(id);
                }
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
            0
        };
        let total = thorns.saturating_add(back);
        if total == 0 {
            return;
        }
        match by {
            Target::Monster(m) => self.hurt_monster(id, m, total, None, false, false),
            Target::Hero(q) => {
                if self.players.get(&q).is_some_and(|q| !q.dead()) {
                    self.hurt_hero(id, q, total, true, now);
                }
            }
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
            Target::Hero(q) => self
                .players
                .get(&q)
                .map_or(0, |q| q.gift(data::Gift::Immunity)),
            Target::Monster(_) => 0,
        }
    }

    /// A spell's damage; skill critical strike (a Warlock's, the tree's) doubles it.
    fn magic_blow(&mut self, by: u32, power: u32, target: Target) -> u32 {
        let p = &self.players[&by];
        let damage = p.stats().magic_attack.saturating_add(power).max(1);
        let crit = p.gift(data::Gift::SkillCriticalStrike) - self.immunity(target);
        let damage = if crit > 0 && (self.below(100) as i32) < crit {
            damage.saturating_mul(2)
        } else {
            damage
        };
        let now = self.now();
        if self.lucky(by, now) {
            damage.saturating_mul(2)
        } else {
            damage
        }
    }

    // ---- What happens to monsters ----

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
        let kind = &self.kinds[&self.spawns[m.spawn].kind];
        // Neither gives anything, nor goes for what hits it as monsters do.
        let guard = kind.guard;
        let passive = kind.passive || guard;
        let m = self.monsters.get_mut(&id).unwrap();
        if damage == 0 || m.hp == 0 {
            return;
        }
        let damage = mitigate(damage, kind.defense);
        let dealt = damage.min(if poison { m.hp - 1 } else { m.hp });
        if dealt == 0 {
            return;
        }
        m.hp -= dealt;
        if m.hp == 0 {
            (m.died, m.target, m.noticed, m.returning) = (now, None, None, false);
            m.marks = Marks::default();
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
        if !poison {
            self.leech(by, dealt);
        }
        if hp == 0 && self.players.contains_key(&by) {
            if guard {
                self.earn_pk(by, rules::pk::GUARD_POINTS, now);
            } else if !passive {
                self.extend_xp_skill(by, now);
                self.monster_loot(id, by, now);
                self.mourn(id, now);
            }
        }
    }

    fn extend_xp_skill(&mut self, by: u32, now: f64) {
        let st = &mut self.players.get_mut(&by).unwrap().fight.status;
        if let Some(xp) = &mut st.active_xp
            && now < xp.until
            && !matches!(xp.id, SHURIKEN_VORTEX | FATAL_STRIKE)
        {
            xp.extend();
            let (xp_id, until) = (xp.id, xp.until);
            if let Some((_, u)) = &mut st.xp_buff {
                *u = (*u).max(until);
            }
            match xp_id {
                CYCLONE | SUPER_CYCLONE => st.haste_until = st.haste_until.max(until),
                BLADE_FLURRY => st.flurry_until = st.flurry_until.max(until),
                FLY => st.fly_until = st.fly_until.max(until),
                ACCURACY => st.accuracy_until = st.accuracy_until.max(until),
                SHIELD | IRON_SHIRT => {
                    if let Some((_, ends)) = &mut st.xp_defense {
                        *ends = until;
                    }
                }
                OBLIVION_ID => {
                    st.haste_until = st.haste_until.max(until);
                    st.oblivion_until = st.oblivion_until.max(until);
                    st.oblivion_beads = (st.oblivion_beads + 1).min(OBLIVION_BEADS);
                    if st.oblivion_beads >= OBLIVION_BEADS {
                        (st.oblivion_until, st.haste_until, st.xp_buff, st.active_xp) =
                            (0.0, 0.0, None, None);
                    }
                }
                _ => {}
            }
        }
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
        // Its numbers still follow the killing kick's blows.
        if m.hp == 0 {
            if matches!(motion, Displacement::Knockup) {
                self.tell_monster_watchers(id, told);
            }
            return;
        }
        let (map, from) = (m.map, m.cell);
        (m.cell, m.left) = (to, to);
        m.next_step = m.next_step.max(now + f64::from(motion.duration()));
        self.monster_blocks.move_role(id, (map, from), (map, to));
        self.tell_monster_watchers(id, told);
    }

    fn mark_monster(
        &mut self,
        by: u32,
        id: u32,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
        now: f64,
    ) {
        if self.monsters.get(&id).is_none_or(|m| m.hp == 0) {
            return;
        }
        match impact {
            SkillImpact::Mark(secs) => {
                self.monsters.get_mut(&id).unwrap().marks.black_spot_until =
                    now + f64::from(secs) * 1000.0
            }
            SkillImpact::Poison {
                share, step, times, ..
            } => {
                let every = f64::from(step.max(1)) * 1000.0;
                let share = self.poison_share(by, share);
                let Some(m) = self.monsters.get_mut(&id) else {
                    return;
                };
                m.marks.poison = Some((
                    Poison {
                        share,
                        every,
                        next: now + every,
                        left: times,
                    },
                    by,
                ));
            }
            SkillImpact::Hold { secs, disarm } => {
                let until = now + f64::from(secs) * 1000.0;
                let m = self.monsters.get_mut(&id).unwrap();
                m.next_swing = m.next_swing.max(until);
                if !disarm {
                    m.next_step = m.next_step.max(until);
                }
                m.marks.steady_at = until + STEADY_MS;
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
    }

    // ---- What happens to heroes ----

    /// A blow of `damage` lands on hero `id`: Shuriken Vortex takes all but a point, and a
    /// pirate may get its Eagle Eye back.
    pub(super) fn take_blow(&mut self, id: u32, by: Target, damage: u32, now: f64) {
        let Some(p) = self.players.get_mut(&id) else {
            return;
        };
        if p.dead() || p.hero.hp == 0 {
            return;
        }
        let damage = if p.fight.status.vortex(now) {
            damage.min(1)
        } else {
            damage
        };
        let damage = p.fight.status.absorb(damage, now);
        let innocent = p.infamy(now).innocent();
        let dealt = damage.min(p.hero.hp);
        p.hero.hp = p.hero.hp.saturating_sub(damage);
        p.dirty = true;
        let hp = p.hero.hp;
        if hp > 0
            && damage > 0
            && now < p.fight.status.cooldown(EAGLE_EYE)
            && let Some(chance) = p.known(ADRENALINE_ID).map(|(_, _, r)| r.percent)
            && self.below(100) < chance
        {
            self.players
                .get_mut(&id)
                .unwrap()
                .fight
                .status
                .cool(EAGLE_EYE, 0.0);
        }
        self.tell_near(id, Down::Struck { id, by, damage, hp });
        if let Target::Hero(by) = by {
            self.leech(by, dealt);
            self.arena_hit(by, id, dealt);
            self.pk_attack(by, id, now);
        }
        if hp == 0 {
            self.kill_hero(id, now);
            match by {
                Target::Hero(by) => self.pk_kill(by, id, innocent, now),
                Target::Monster(m) => self.struck_down(m, id, now),
            }
        }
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
        let Some(p) = self.players.get(&by) else {
            return;
        };
        let share = |g| (u64::from(dealt) * u64::from(p.share(g)) / 100) as u32;
        let (heal, mana) = (share(data::Gift::LifeLeech), share(data::Gift::ManaLeech));
        if (heal == 0 && mana == 0) || p.dead() {
            return;
        }
        let max = p.stats();
        let p = self.players.get_mut(&by).unwrap();
        p.hero.hp = p.hero.hp.saturating_add(heal).min(max.max_hp);
        p.hero.mp = p.hero.mp.saturating_add(mana).min(max.max_mp);
        p.dirty = true;
        self.send_me(by);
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
        now: f64,
    ) -> u32 {
        let Some(p) = self.players.get(&id) else {
            return 0;
        };
        if p.dead() || damage == 0 {
            return 0;
        }
        if !physical && self.aura_power(id, MAGIC_DEFENDER, now) > 0 {
            return 0;
        }
        let from = self.players[&by].cell();
        if self.luck_spares(id, Some(from), now) {
            return 0;
        }
        let p = &self.players[&id];
        let stats = p.stats();
        let damage = if physical {
            // Armor piercing goes through that much of its defense.
            let piercing = self.players[&by].share(data::Gift::ArmorPiercing);
            let defense = p.fight.status.defense(stats.defense, now) * (100 - piercing) / 100;
            let defense = if now < p.fight.broken_until {
                defense * (100 - BREAK_SHARE) / 100
            } else {
                defense
            };
            self.block(id, mitigate(damage, defense), now)
        } else {
            // Penetration (a Sage's, the tree's) goes through that much of it.
            let penetration = self.players[&by].share(data::Gift::Penetration);
            let cut = p.share(data::Gift::MagicDamageReduction);
            reduce(
                mitigate(damage, stats.magic_defense * (100 - penetration) / 100),
                cut,
            )
        };
        let damage = reduce(damage, self.players[&id].worn_inv().blessing());
        self.take_blow(id, Target::Hero(by), damage, now);
        self.send_back(id, Target::Hero(by), damage, now);
        damage
    }

    /// Drops every in-flight blow, spell, or drag cast by hero `id`.
    pub(super) fn cancel_pending(&mut self, id: u32) {
        self.pending.retain(|(_, what)| match what {
            Pending::Blow { by, .. } | Pending::Drag { by, .. } => *by != id,
            Pending::Spell(s) => s.by != id,
            Pending::MonsterBlow { .. } | Pending::King { .. } => true,
        });
    }

    /// Hero `id`'s life ran out: all it was doing stops.
    pub(super) fn kill_hero(&mut self, id: u32, now: f64) {
        let p = self.players.get_mut(&id).unwrap();
        if p.dead() {
            return;
        }
        (
            p.hero.died_at,
            p.hero.shackled_until,
            p.hero.protected_until,
            p.hero.hp,
        ) = (now as u64, 0, 0, 0);
        p.asked = None;
        p.gesture = 0;
        p.fight.status.reset();
        p.fight.xp_at = now;
        p.fight.poisoner = None;
        super::World::close_npc(&self.npcs, p);
        eprintln!("{} died", p.hero.name);
        super::World::save_player(&mut self.db, p);
        self.cancel_trade(id);
        self.clear_team_requests(id);
        self.tell_near(id, Down::Died(id));
        self.pending.retain(|(_, what)| match what {
            Pending::Blow { by, .. } | Pending::Drag { by, .. } => *by != id,
            Pending::Spell(s) => s.by != id,
            Pending::MonsterBlow { target, .. } => *target != Target::Hero(id),
            Pending::King { .. } => true,
        });
    }

    /// What hero `by`'s spell does to hero `id`; returns whether it took effect.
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
        let friendly = matches!(impact, Heal(_) | Buff { .. } | Roar | Cleanse { .. });
        if friendly && q.dead() && !matches!(impact, Cleanse { .. }) {
            return false;
        }
        // The blow that kills a hero still throws its body.
        let open = if matches!(impact, Displace { .. }) {
            now >= q.hero.protected_until as f64
        } else {
            q.hurtable(now)
        };
        if !friendly && (!open || map.get().peaceful) {
            return false;
        }

        if !friendly && id != by {
            if !self.pk_allows(by, id, now) {
                return false;
            }
            if !matches!(impact, Displace { .. }) {
                self.pk_attack(by, id, now);
            }
        }
        let q = &self.players[&id];
        let until = |secs: u32| now + f64::from(secs) * 1000.0;
        let mut shown = impact;
        match impact {
            Damage(damage) => {
                let source = spell.and_then(|(kind, level)| Some((skill(kind)?, level)));
                let physical = source.is_none_or(|(s, level)| {
                    s.sort == DANCE
                        || s.ranks
                            .get(level)
                            .is_some_and(|r| r.weapon_share().is_some())
                });
                if !physical && self.aura_power(id, MAGIC_DEFENDER, now) > 0 {
                    return false;
                }
                let resistance =
                    source
                        .and_then(|(s, _)| s.resisted_by.as_ref())
                        .map_or(0, |key| {
                            self.aura_power(id, data::get().skills[key].kind, now)
                                .min(100)
                        });
                let damage = (u64::from(damage) * u64::from(100 - resistance) / 100).max(1) as u32;
                self.tell_near(
                    id,
                    Down::SkillImpact {
                        id,
                        by,
                        spell,
                        impact: Damage(damage),
                    },
                );
                self.hurt_hero(by, id, damage, physical, now);
                return true;
            }
            LifeShare(share) => {
                let hp = self.players[&id].hero.hp;
                let damage = (u64::from(hp) * u64::from(share.min(100)) / 100).max(1) as u32;
                self.tell_near(
                    id,
                    Down::SkillImpact {
                        id,
                        by,
                        spell,
                        impact,
                    },
                );
                self.take_blow(id, Target::Hero(by), damage, now);
                return true;
            }
            DispelFly { share, chance } => {
                let took = q.fight.status.flying(now) && self.below(100) < chance.min(100);
                let q = self.players.get_mut(&id).unwrap();
                shown = DispelFly {
                    share,
                    chance: if took { 100 } else { 0 },
                };
                if took {
                    q.fight.status.fly_until = 0.0;
                    if q.fight.status.active_xp.is_some_and(|x| x.id == FLY) {
                        q.fight.status.active_xp = None;
                    }
                    let hp = q.hero.hp;
                    let damage = (u64::from(hp) * u64::from(share.min(100)) / 100).max(1) as u32;
                    self.tell_near(
                        id,
                        Down::SkillImpact {
                            id,
                            by,
                            spell,
                            impact: shown,
                        },
                    );
                    self.take_blow(id, Target::Hero(by), damage, now);
                    return true;
                }
            }
            Heal(amount) => {
                let power = self.players[&by].gift(data::Gift::HealingPower);
                let amount = (u64::from(amount) * (100 + power).max(0) as u64 / 100) as u32;
                let q = self.players.get_mut(&id).unwrap();
                let max = q.stats().max_hp;
                let before = q.hero.hp;
                q.hero.hp = before.saturating_add(amount).min(max);
                shown = Heal(q.hero.hp.saturating_sub(before));
                q.dirty = true;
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
                let q = self.players.get_mut(&id).unwrap();
                q.fight.status.poison = Some(rules::status::Poison {
                    share: share.min(100),
                    every,
                    next: now + every,
                    left: times.min(60),
                });
                q.fight.poisoner = Some(by);
                shown = Poison {
                    share,
                    step,
                    times,
                    chance: 100,
                };
            }
            PoisonStar { secs, chance } => {
                let secs = if self.below(100) < chance.min(100) {
                    secs.min(60)
                } else {
                    0
                };
                if secs > 0 {
                    self.players
                        .get_mut(&id)
                        .unwrap()
                        .fight
                        .status
                        .no_potion_until = until(secs);
                }
                shown = PoisonStar { secs, chance: 0 };
            }
            Mark(secs) => {
                self.players
                    .get_mut(&id)
                    .unwrap()
                    .fight
                    .status
                    .black_spot_until = until(secs.min(60))
            }
            Buff { share, secs } => {
                let scale = self.players[&by]
                    .hero
                    .tree
                    .buff_scale(self.players[&by].worn_inv().worn_items());
                let until = |secs: u32| now + f64::from(secs) * 1000.0 * scale;
                let st = &mut self.players.get_mut(&id).unwrap().fight.status;
                let value = Some((share, until(secs.min(300))));
                match spell.map(|(id, _)| id) {
                    Some(AZURE_SHIELD) => st.barrier = value,
                    _ => return false,
                }
            }
            Roar => self
                .players
                .get_mut(&id)
                .unwrap()
                .fight
                .status
                .add_xp(100, now),
            Cleanse { shackle } => {
                let q = self.players.get_mut(&id).unwrap();
                q.fight.cleanse();
                if shackle {
                    q.fight.status.shackled_until = 0.0;
                    q.hero.shackled_until = 0;
                    super::World::save_player(&mut self.db, q);
                }
            }
            Hold { secs, disarm } => {
                let q = self.players.get_mut(&id).unwrap();
                if now < q.fight.steady_at {
                    return false;
                }
                q.fight.steady_at = until(secs) + STEADY_MS;
                if disarm {
                    q.fight.status.disarmed_until = until(secs);
                } else {
                    q.fight.status.stunned_until = until(secs);
                }
                self.cancel_pending(id);
            }
            Displace { cell, motion } => {
                self.dismount(id);
                let to = IVec2::from_array(cell);
                let q = self.place_player(id, map, cell);
                q.displaced_until = now + f64::from(motion.duration());
                self.cancel_trade_if_far(id, to);
            }
        }
        if matches!(
            shown,
            PoisonStar { secs: 0, .. } | DispelFly { chance: 0, .. }
        ) && let Some((skill, level)) = spell
        {
            self.missed(by, skill, level, Aim::Role(Target::Hero(id)));
            return false;
        }
        self.tell_near(
            id,
            Down::SkillImpact {
                id,
                by,
                spell,
                impact: shown,
            },
        );
        if matches!(impact, Displace { .. }) {
            self.refresh(id);
        }
        true
    }

    fn dismount(&mut self, id: u32) -> bool {
        let now = self.now();
        let Some(p) = self.players.get_mut(&id) else {
            return false;
        };
        if !p.fight.status.mounted {
            return false;
        }
        p.fight.status.mounted = false;
        p.fight.status.cool(
            rules::skill::RIDING_ID,
            now + rules::gear::RIDING_COOLDOWN_MS,
        );
        self.refresh_look(id);
        self.send_me(id);
        true
    }

    fn schedule_hit(
        &mut self,
        at: f64,
        by: u32,
        skill: u32,
        level: usize,
        aim: Aim,
        from: IVec2,
        target: Target,
        settled: Option<u32>,
    ) {
        let mut spell = Spell::new(by, skill, level, aim, from);
        (spell.targets, spell.settled) = (Some(vec![Some(target)]), settled);
        self.schedule(at, Pending::Spell(Box::new(spell)));
    }

    fn schedule_chain(
        &mut self,
        by: u32,
        skill: u32,
        level: usize,
        represent: u32,
        trace: Option<(f32, f32)>,
        delay: f64,
        mut source: IVec2,
        targets: impl IntoIterator<Item = Target>,
        now: f64,
        mut damage: impl FnMut(&mut Self, Target) -> u32,
    ) {
        let mut at = now;
        for target in targets {
            let Some(to) = self.target_cell(target) else {
                continue;
            };
            self.tell_watchers(
                by,
                Down::Flight {
                    by,
                    skill,
                    level,
                    from: source.to_array(),
                    target,
                    delay: at - now,
                    gear: None,
                },
            );
            at += flight_ms(represent, trace, delay, geo::pixels(source, to));
            let dmg = damage(self, target);
            self.schedule_hit(
                at,
                by,
                skill,
                level,
                Aim::Role(target),
                source,
                target,
                Some(dmg),
            );
            source = to;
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
                self.impact_hero(
                    by,
                    q,
                    spell,
                    SkillImpact::Displace {
                        cell: to.to_array(),
                        motion,
                    },
                    now,
                );
            }
        }
    }

    // ---- Passives ----

    /// Pirate passive Black Spot (11120): a chance to mark a struck target for 8 s with a pistol.
    fn try_black_spot(&mut self, by: u32, target: Target, guaranteed: bool, now: f64) {
        if !self.alive(target) {
            return;
        }
        let p = &self.players[&by];
        let Some((_, s, rank)) = p.known(BLACK_SPOT_ID) else {
            return;
        };
        if !guaranteed && !held(s.weapon, p.worn_inv().hands()) {
            return;
        }
        let (chance, secs) = (rank.percent, rank.step_secs);
        if guaranteed || self.below(100) < chance {
            match target {
                Target::Monster(m) => self.mark_monster(by, m, None, SkillImpact::Mark(secs), now),
                Target::Hero(q) => {
                    self.impact_hero(by, q, None, SkillImpact::Mark(secs), now);
                }
            }
        }
    }

    fn try_gaping_wounds(&mut self, by: u32, target: Target, double: bool, now: f64) {
        if !self.alive(target) {
            return;
        }
        let p = &self.players[&by];
        let Some((level, s, rank)) = p.known(GAPING_WOUNDS) else {
            return;
        };
        if !held(s.weapon, p.inv().hands()) {
            return;
        }
        let chance = if double {
            (rank.percent * 2).min(100)
        } else {
            rank.percent
        };
        if self.below(100) < chance {
            let spell = Spell::new(
                by,
                GAPING_WOUNDS,
                level,
                Aim::Role(target),
                self.players[&by].cell(),
            );
            self.schedule(now + rank.wound_delay, Pending::Spell(Box::new(spell)));
        }
    }

    /// A hero struck by a normal blow may strike back at once (Counter Kill); then the blow
    /// it took never landed.
    fn try_counter_kill(&mut self, id: u32, by: u32, now: f64) -> bool {
        let p = &self.players[&id];
        let st = &p.fight.status;
        if !st.counter_kill
            || p.dead()
            || st.flying(now)
            || now < st.counter_at
            || !self.hostile(id, Target::Hero(by), now)
        {
            return false;
        }
        let Some((level, _, rank)) = p.known(COUNTER_KILL_ID) else {
            return false;
        };
        let (chance, share) = (rank.percent, rank.weapon_share().unwrap_or(20));
        if self.below(100) >= chance {
            return false;
        }
        self.players.get_mut(&id).unwrap().fight.status.counter_at = now + COUNTER_KILL_MS;
        let damage = self.blow(id, share, Target::Hero(by), now);
        self.tell_near(id, Down::Countered { by: id, target: by });
        let target = Target::Hero(by);
        self.schedule_hit(
            now + COUNTER_HIT_MS,
            id,
            COUNTER_KILL_ID,
            level,
            Aim::Role(target),
            self.players[&id].cell(),
            target,
            Some(damage),
        );
        true
    }

    /// Kinetic Spark: a knife that struck may spark on to the monsters near, each 80% of the last.
    fn spark(&mut self, by: u32, hit: Target, damage: u32, now: f64) {
        let p = &self.players[&by];
        let Some(id) = p.fight.status.spark else {
            return;
        };
        let Some((level, s, rank)) = p.known(id) else {
            return;
        };
        let (chance, reach, count, represent, trace, delay) = (
            rank.percent,
            rank.range,
            rank.times as usize,
            s.represent,
            rank.trace,
            rank.trace_delay,
        );
        let Some(centre) = self.target_cell(hit) else {
            return;
        };
        let near = self.around(by, centre.as_vec2(), reach, count, Some(hit), now);
        if self.below(100) >= chance {
            return;
        }
        let mut dmg = u64::from(damage);
        self.schedule_chain(
            by,
            id,
            level,
            represent,
            trace,
            delay,
            centre,
            near,
            now,
            |_, _| {
                dmg = (dmg * 80 / 100).max(1);
                dmg as u32
            },
        );
    }

    // ---- Normal blows ----

    /// Fatal Strike on: its reach and share, if the hero holds what it needs and shoots nothing.
    fn fatal_strike(&self, id: u32, now: f64) -> Option<(i32, u32)> {
        let p = &self.players[&id];
        let inv = p.inv();
        if now >= p.fight.status.fatal_strike_until
            || p.fight.status.flying(now)
            || inv.bow().or(inv.knife()).is_some()
        {
            return None;
        }
        let (_, s, rank) = p.known(FATAL_STRIKE)?;
        held(s.weapon, inv.hands()).then_some((rank.distance, rank.weapon_share()?))
    }

    /// Hero `id` swings at `target`: a blow, a shot or a thrown knife, if it may.
    pub(super) fn swing(&mut self, id: u32, target: Target, action: u32) {
        let now = self.now();
        // Its client foresaw the blow; whatever comes of it, it's told again how it stands.
        self.players.get_mut(&id).unwrap().fight.sent = None;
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
        if let Target::Monster(m) = target
            && let Some((reach, share)) = self.fatal_strike(id, now)
        {
            let kind = &self.kinds[&self.spawns[self.monsters[&m].spawn].kind];
            let stays = kind.immovable();
            let map = p.hero.map;
            let Some(grid) = self.map(map) else { return };
            let landing = if stays {
                Some(cell)
            } else {
                geo::strike_landing(cell, at, |c| grid.walkable(c))
            };
            let Some(landing) = landing.filter(|_| near(reach)) else {
                return;
            };
            if self.players[&id].inv().crop().is_none() {
                self.dismount(id);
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
                    cell: self.players[&id].cell().to_array(),
                    facing: geo::facing(cell, at),
                },
            );
            let p = self.players.get_mut(&id).unwrap();
            p.gesture = 0;
            p.fight.next_swing = now + FATAL_STRIKE_GAP_MS;
            let damage = self.blow(id, share, target, now);
            self.hurt_monster(id, m, damage, Some(cell), false, true);
            self.defy_guard(id, m, now);
            return;
        }
        let (profession, level) = (p.profession(), p.hero.level);
        let mut inv = p.inv();
        let bow = inv.bow();
        let knife = bow.is_none().then(|| inv.knife()).flatten();
        let more = p
            .hero
            .tree
            .reach(inv.worn_items(), bow.is_some() || knife.is_some());
        let range = if let Some(bow) = bow {
            let Some(ammo) = inv.ready_arrows(profession, level) else {
                return;
            };
            rules::gear::attack_range(Some(bow), Some(ammo.id)) + more
        } else if let Some(knife) = knife {
            rules::gear::attack_range(Some(knife), Some(knife)) + more
        } else {
            rules::gear::attack_range(inv.worn(Gear::Right), None) + more
        };
        if !near(range) {
            return;
        }
        let no_crop = inv.crop().is_none();
        let hasted = p.fight.status.hasted(now);
        let gap = SWING_MS
            * if hasted { HASTE_SWING_SCALE } else { 1.0 }
            * p.hero.tree.swing_scale(inv.worn_items());
        let hit = if bow.is_some() {
            DRAW_MS
        } else if knife.is_some() {
            THROW_MS
        } else {
            BLOW_MS
        };
        let hit = hit_ms(hit, gap);
        if bow.is_some() {
            inv.spend_arrow();
            self.players.get_mut(&id).unwrap().apply_inv(&inv);
        }
        let p = self.players.get_mut(&id).unwrap();
        p.gesture = 0;
        p.fight.swung(now, gap, hit);
        if no_crop {
            self.dismount(id);
        }
        self.tell_watchers(
            id,
            Down::Acted {
                id,
                action,
                facing: geo::facing(cell, at),
                gap: gap as f32,
            },
        );
        if bow.is_some() || knife.is_some() {
            let damage = self.blow(id, 100, target, now);
            let lands = now + hit + ARROW_MS_PER_PIXEL * f64::from(geo::pixels(cell, at));
            self.schedule(
                lands,
                Pending::Blow {
                    by: id,
                    target,
                    damage: Some(damage),
                    from: cell,
                    reach: i32::MAX,
                    knife: knife.is_some(),
                },
            );
            return;
        }
        let blow = |at| {
            (
                at,
                Pending::Blow {
                    by: id,
                    target,
                    damage: None,
                    from: cell,
                    reach: range + SLACK_CELLS,
                    knife: false,
                },
            )
        };
        let p = &self.players[&id];
        if let Some((level, s, _)) = p.known(SHADOW_CLONE) {
            for i in 0..p.fight.status.clones {
                self.schedule_hit(
                    now + hit + f64::from(i + 1) * 150.0,
                    id,
                    s.kind,
                    level,
                    Aim::Role(target),
                    cell,
                    target,
                    None,
                );
            }
        }
        // Monk Triple Attack (10490) and Pirate Windstorm (11140): two more blows, now and then.
        let p = &self.players[&id];
        let hands = p.inv();
        let combo = p.hero.skills.iter().find_map(|&(kind, level)| {
            let s = skill(kind)?;
            (s.sort == TRIPLE_HIT && held(s.weapon, hands.hands()))
                .then(|| s.ranks.get(level).map(|r| (kind, level, r.percent)))
                .flatten()
        });
        let passives: Vec<_> = p
            .hero
            .skills
            .iter()
            .filter_map(|&(kind, level)| {
                let s = skill(kind)?;
                (replaces_blow(s)
                    && !matches!(kind, FREEZING_ARROW | POISONOUS_ARROWS)
                    && held(s.weapon, hands.hands()))
                .then_some((kind, level, s.sort, s.ranks.get(level)?))
            })
            .collect();
        let mut replaced_blow = false;
        if let Some((kind, level, sort, rank)) = passives
            .into_iter()
            .find(|(_, _, _, rank)| self.below(100) < rank.percent)
        {
            let reach = rank.range;
            let (from, to) = (cell.as_vec2(), at.as_vec2());
            let shaped = match sort {
                STRIKE => Some(Vec::new()),
                FAN => Some(geo::in_fan(self.hostiles(id, now), from, to, reach, CONE)),
                LINE => Some(
                    self.in_line(id, from, to, reach as f32, LINE_WIDTH, now)
                        .into_iter()
                        .map(|(t, _)| t)
                        .collect(),
                ),
                _ => None,
            };
            let radius = if sort == SPIN {
                rank.distance
            } else {
                rank.range
            };
            let mut targets = Vec::new();
            if shaped.is_some() || geo::near(at, cell, radius) {
                targets.push(Some(target));
            }
            let near =
                shaped.unwrap_or_else(|| self.around(id, from, radius, geo::MOST, None, now));
            targets.extend(near.into_iter().filter(|&t| t != target).map(Some));
            targets.truncate(geo::MOST);
            if !targets.is_empty() {
                replaced_blow = true;
                let mut spell = Spell::new(id, kind, level, Aim::Me, cell);
                spell.targets = Some(targets);
                let cast_aim = if matches!(sort, SPIN | AREA) {
                    Aim::Me
                } else {
                    Aim::Role(target)
                };
                self.tell_near(
                    id,
                    Down::Cast {
                        by: id,
                        skill: kind,
                        level,
                        aim: cast_aim,
                    },
                );
                self.schedule(now + hit, Pending::Spell(Box::new(spell)));
            }
        }
        if !replaced_blow {
            self.pending.push(blow(now + hit));
        }
        if let Some((kind, level, chance)) = combo
            && self.below(100) < combo_chance(chance, matches!(target, Target::Hero(_)))
        {
            self.tell_near(
                id,
                Down::Cast {
                    by: id,
                    skill: kind,
                    level,
                    aim: Aim::Role(target),
                },
            );
            self.pending.push(blow(now + hit + 150.0));
            self.pending.push(blow(now + hit + 300.0));
        }
    }

    fn land_blow(
        &mut self,
        by: u32,
        target: Target,
        damage: Option<u32>,
        from: IVec2,
        reach: i32,
        knife: bool,
        now: f64,
    ) {
        if self.players.get(&by).is_none_or(Player::dead)
            || !self.hostile(by, target, now)
            || self
                .target_cell(target)
                .is_none_or(|at| !geo::near(at, from, reach))
        {
            return;
        }
        if let Target::Hero(q) = target {
            let st = &self.players[&by].fight.status;
            let accuracy = if now < st.accuracy_until { 300 } else { 100 };
            let accuracy = (accuracy + self.players[&by].gift(data::Gift::Accuracy)).max(1) as u32;
            let dodge = self.players[&q].stats().dodge.min(100) * 100 / accuracy.max(100);
            if dodge > 0 && self.below(100) < dodge {
                self.tell_near(
                    q,
                    Down::Dodged {
                        id: q,
                        facing: geo::facing(self.players[&q].cell(), from),
                    },
                );
                return;
            }
        }
        let melee = damage.is_none();
        let damage = damage.unwrap_or_else(|| self.blow(by, 100, target, now));
        match target {
            Target::Monster(m) => {
                let damage = match self.monsters.get(&m) {
                    Some(m) if now < m.marks.broken_until => damage * (100 + BREAK_SHARE) / 100,
                    _ => damage,
                };
                self.hurt_monster(by, m, damage, Some(from), false, false);
                self.defy_guard(by, m, now);
            }
            Target::Hero(q) => {
                let flying = self.players[&q].fight.status.flying(now);
                if !flying && !self.try_counter_kill(q, by, now) {
                    let took = self.hurt_hero(by, q, damage, true, now);
                    if melee && took > 0 {
                        self.strike_back(q, Target::Hero(by), took, now);
                    }
                }
            }
        }
        self.after_blow(by, target, damage, now);
        if melee {
            self.try_gaping_wounds(by, target, false, now);
            self.try_black_spot(by, target, false, now);
        }
        if knife {
            self.spark(by, target, damage, now);
        } else if !melee {
            self.try_arrows(by, target, now);
        }
    }

    /// An arrow that struck may stun or poison: Freezing Arrow, Poisonous Arrows.
    fn try_arrows(&mut self, by: u32, target: Target, now: f64) {
        for id in [FREEZING_ARROW, POISONOUS_ARROWS] {
            let Some((level, _, rank)) = self.players.get(&by).and_then(|p| p.known(id)) else {
                continue;
            };
            if !self.alive(target) || self.below(100) >= rank.percent {
                continue;
            }
            if id == FREEZING_ARROW {
                self.hold(by, target, (id, level), rank.step_secs, false, now);
                continue;
            }
            let poison = SkillImpact::Poison {
                share: rank.weapon_share().unwrap_or(0),
                step: rank.step_secs,
                times: rank.times,
                chance: 100,
            };
            match target {
                Target::Monster(m) => self.mark_monster(by, m, Some((id, level)), poison, now),
                Target::Hero(q) => {
                    self.impact_hero(by, q, Some((id, level)), poison, now);
                }
            }
        }
    }

    /// A monster's blow lands on what it swung at, unless it flew or got away.
    fn land_monster_blow(&mut self, monster: u32, target: Target, now: f64) {
        let Some(m) = self.monsters.get(&monster).filter(|m| m.hp > 0) else {
            return;
        };
        let kind = &self.kinds[&self.spawns[m.spawn].kind];
        let reach = kind.reach + if kind.guard { super::guard::LUNGE } else { 1 };
        let (map, cell, (lo, hi)) = (m.map, m.cell, kind.attack);
        match target {
            Target::Hero(id) => {
                let Some(p) = self.players.get(&id) else {
                    return;
                };
                if !p.hurtable(now)
                    || p.hero.map != map
                    || paces(cell, p.cell()) > reach
                    || p.fight.status.flying(now)
                    || now < p.fight.status.invisible_until
                {
                    return;
                }
                let defense = p.fight.status.defense(p.stats().defense, now);
                if self.luck_spares(id, Some(cell), now) {
                    return;
                }
                let damage = mitigate(self.range(lo, hi), defense);
                let damage = self.block(id, damage, now);
                let damage = reduce(damage, self.players[&id].worn_inv().blessing());
                self.take_blow(id, Target::Monster(monster), damage, now);
                self.send_back(id, Target::Monster(monster), damage, now);
                self.strike_back(id, Target::Monster(monster), damage, now);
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

    /// Monster `monster` swings at `target`, its blow landing after `ms`.
    pub(super) fn monster_swings(&mut self, monster: u32, target: Target, ms: f64, now: f64) {
        self.tell_monster_watchers(
            monster,
            Down::MonsterAttack {
                id: monster,
                target,
            },
        );
        self.schedule(now + ms, Pending::MonsterBlow { monster, target });
    }

    // ---- Spells ----

    /// Hero `id` casts skill `skill` at `aim`, if it knows it, may, can pay, and reaches.
    pub(super) fn cast(&mut self, id: u32, skill_id: u32, aim: Aim, from: net::Point) {
        let now = self.now();
        self.players.get_mut(&id).unwrap().fight.sent = None;
        let p = &self.players[&id];
        let st = &p.fight.status;
        if p.dead()
            || st.vortex(now)
            || st.held(now)
            || (matches!(skill_id, FATAL_STRIKE | SHURIKEN_VORTEX) && st.flying(now))
        {
            return;
        }
        if RAISING.contains(&skill_id) || skill_id == SOUL_SHACKLE {
            if let Aim::Role(Target::Hero(q)) = aim {
                self.on_the_dead(id, skill_id, q, now);
            }
            return;
        }
        let Some((level, s, rank)) = p.known(skill_id) else {
            return;
        };
        if s.sort == RIDING_SORT {
            if st.mounted {
                self.dismount(id);
                self.tell_watchers(
                    id,
                    Down::Cast {
                        by: id,
                        skill: skill_id,
                        level,
                        aim: Aim::Me,
                    },
                );
                return;
            }
            if p.booth.is_some() {
                return;
            }
            if p.inv().steed().is_none() {
                p.notice("need_steed");
                return;
            }
            if st.flying(now) {
                return;
            }
            if let Some(steed) = self
                .steeds
                .get(&id)
                .filter(|s| s.map == p.hero.map)
                .cloned()
            {
                if paces(steed.cell, p.cell()) <= rules::gear::STEED_VAULT_CELLS {
                    let move_owner = steed.cell != p.cell() && self.walkable(steed.map, steed.cell);
                    self.remove_steed(id, true);
                    if move_owner {
                        let cell = steed.cell.to_array();
                        self.place_player(id, steed.map, cell);
                        self.tell_watchers(
                            id,
                            Down::Moved {
                                id,
                                cell,
                                step: net::Step::Jump,
                            },
                        );
                        self.refresh(id);
                    }
                    let p = self.players.get_mut(&id).unwrap();
                    p.gesture = 0;
                    p.fight.status.mounted = true;
                    self.tell_watchers(
                        id,
                        Down::Cast {
                            by: id,
                            skill: skill_id,
                            level,
                            aim: Aim::Me,
                        },
                    );
                    self.refresh_look(id);
                    self.send_me(id);
                } else {
                    if let Some(st) = self.steeds.get_mut(&id) {
                        st.charging = true;
                        st.sitting = false;
                        st.next_step_at = now;
                    }
                    self.tell_steed_watchers(
                        id,
                        Down::SteedSit {
                            owner: id,
                            sitting: false,
                        },
                    );
                }
                return;
            }
            if now + SLACK_MS < st.cooldown(skill_id) {
                return;
            }
            let p = self.players.get_mut(&id).unwrap();
            p.gesture = 0;
            p.fight.status.mounted = true;
            self.tell_watchers(
                id,
                Down::Cast {
                    by: id,
                    skill: skill_id,
                    level,
                    aim: Aim::Me,
                },
            );
            self.refresh_look(id);
            self.send_me(id);
            return;
        }
        if skill_id == BLESS {
            let p = self.players.get_mut(&id).unwrap();
            p.fight.praying = true;
            if p.gesture == 0 {
                p.gesture = hero::SIT;
                self.tell_watchers(
                    id,
                    Down::Gestured {
                        id,
                        action: hero::SIT,
                    },
                );
            }
            return;
        }
        if matches!(s.sort, SPOOK_SORT | WARCRY_SORT) {
            if !st.mounted {
                p.notice("need_mounted");
                return;
            }
            if now + SLACK_MS < st.cooldown(skill_id) || now + SLACK_MS < p.fight.next_cast {
                return;
            }
            let Some(aim) = self.valid_aim(id, s, aim, now) else {
                return;
            };
            let cell = p.cell();
            let Some(at) = self.aim_cell(id, aim) else {
                return;
            };
            if !geo::near(at, cell, rank.distance + SLACK_CELLS) {
                return;
            }
            let caster_lineage = p.inv().steed().map_or(0, rules::gear::steed_lineage);
            let caster_name = p.hero.name.clone();
            let candidates: Vec<u32> = match (s.sort, aim) {
                (SPOOK_SORT, Aim::Role(Target::Hero(q))) => vec![q],
                (WARCRY_SORT, _) => p
                    .heroes
                    .iter()
                    .copied()
                    .filter(|&q| {
                        self.players.get(&q).is_some_and(|t| {
                            !t.dead()
                                && t.fight.status.mounted
                                && geo::near(t.cell(), cell, rank.range)
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let p = self.players.get_mut(&id).unwrap();
            let cooldown = p.cooldown(rank.cooldown);
            p.fight.status.cool(skill_id, now + cooldown);
            p.fight
                .chanted(now, root_ms(skill_id, s.sort, s.represent, rank));
            self.tell_watchers(
                id,
                Down::Cast {
                    by: id,
                    skill: skill_id,
                    level,
                    aim,
                },
            );
            for q in candidates {
                let Some(target) = self.players.get(&q) else {
                    continue;
                };
                let target_mounted = target.fight.status.mounted;
                let target_lineage = target.inv().steed().map_or(0, rules::gear::steed_lineage)
                    + target
                        .inv()
                        .crop()
                        .map_or(0, rules::gear::crop_lineage_bonus);
                let target_name = target.hero.name.clone();
                if target_mounted && caster_lineage > target_lineage {
                    self.dismount(q);
                    self.tell_near(
                        q,
                        Down::SpellEffect {
                            id: q,
                            skill: skill_id,
                            level,
                        },
                    );
                    self.players[&q].tell(Down::Notice(
                        net::Line::new("dismounted_by").with(net::Arg::Name(caster_name.clone())),
                    ));
                } else if s.sort == SPOOK_SORT {
                    self.missed(id, skill_id, level, aim);
                    self.players[&id].tell(Down::Notice(
                        net::Line::new("spook_resisted").with(net::Arg::Name(target_name)),
                    ));
                }
            }
            self.send_me(id);
            return;
        }
        if !p.can_cast(level, s)
            || !p.xp_castable(skill_id, s, now)
            || p.hero.mp < rank.mana
            || now + SLACK_MS < st.cooldown(skill_id)
            || now + SLACK_MS < p.fight.next_cast
        {
            return;
        }
        let Some(aim) = self.valid_aim(id, s, aim, now) else {
            return;
        };
        let cell = p.cell();
        // Its hero stands between cells, never more than a step off the one it's known to be on.
        let from = Vec2::from_array(from);
        let from = if (from - cell.as_vec2()).abs().cmple(Vec2::ONE).all() {
            from
        } else {
            cell.as_vec2()
        };
        let (Some(spot), Some(at)) = (self.aim_point(id, aim), self.aim_cell(id, aim)) else {
            return;
        };
        if !directional(s.sort) && !geo::within(spot, from, rank.distance + SLACK_CELLS) {
            return;
        }
        let map = p.hero.map;
        let profession = p.profession();
        let hero_level = p.hero.level;
        let continued = st.continued_xp(now) == Some(skill_id);
        let is_xp = s.tab == data::Tab::Xp;
        let duration = if is_xp {
            (f64::from(rank.step_secs) * 1000.0).max(20_000.0)
        } else {
            f64::from(rank.step_secs) * 1000.0 * p.hero.tree.buff_scale(p.worn_inv().worn_items())
        };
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
            if inv.ready_arrows(profession, hero_level).is_none() {
                return;
            }
            inv.spend_arrow();
            self.players.get_mut(&id).unwrap().apply_inv(&inv);
        }
        if ranged && s.weapon != rules::gear::KNIFE {
            let Some(quiver) = inv.ready_arrows(profession, hero_level) else {
                return;
            };
            if s.represent == FAN_ARROWS {
                shots.truncate(quiver.amount as usize);
            }
        }
        let mut cooldown = self.players[&id].cooldown(rank.cooldown);
        if skill_id == WHIRLWIND_KICK_ID {
            cooldown = cooldown.max(1500.0);
        }

        // Paid for; what it turns on, on.
        let has_crop = inv.crop().is_some();
        let p = self.players.get_mut(&id).unwrap();
        p.hero.mp -= rank.mana;
        p.gesture = 0;
        p.dirty = true;
        p.fight
            .chanted(now, root_ms(skill_id, s.sort, s.represent, rank));
        let st = &mut p.fight.status;
        if (dismounts_on_cast(skill_id, s.sort) || !has_crop) && st.mounted {
            st.mounted = false;
            st.cool(RIDING_ID, now + rules::gear::RIDING_COOLDOWN_MS);
        }
        if is_xp && !continued {
            st.consume_xp();
        }
        let mut pulse = 1000.0;
        let xp_total = match (skill_id, s.sort) {
            (_, CANNON_BARRAGE | BLACKBEARDS_RAGE) if !continued => Some(duration),
            (_, FLURRY) => {
                st.flurry_until = now + duration;
                Some(duration)
            }
            (_, OBLIVION) => {
                (st.haste_until, st.haste_scale) = (now + duration, 1.5);
                st.xp_buff = Some((200, now + duration));
                (st.oblivion_until, st.oblivion_beads) = (now + duration, 0);
                Some(duration)
            }
            (CYCLONE | SUPER_CYCLONE, _) => {
                (st.haste_until, st.haste_scale) = (now + duration, 2.0);
                Some(duration)
            }
            // Superman: 10x physical damage on monsters while XP status lasts.
            (SUPERMAN, _) => {
                st.xp_buff = Some((1000, now + duration));
                Some(duration)
            }
            (FATAL_STRIKE, _) => {
                st.fatal_strike_until = now + duration;
                Some(duration)
            }
            (ELEMENTARY_FLY | FLY, _) => {
                let fly = duration.max(40_000.0);
                st.fly_until = now + fly;
                is_xp.then_some(fly)
            }
            (ACCURACY, _) => {
                st.accuracy_until = now + duration;
                Some(duration)
            }
            (SHIELD | IRON_SHIRT, _) => {
                st.xp_defense = Some((share, now + duration));
                Some(duration)
            }
            (_, VORTEX) => {
                pulse = f64::from(rank.step_secs.max(1)) * 1000.0;
                let vortex = f64::from(rank.times.max(1)) * pulse;
                st.vortex_until = now + vortex;
                Some(vortex)
            }
            _ => None,
        };
        if let Some(total) = xp_total {
            st.active_xp = Some(ActiveXp::new(skill_id, now, total));
        }
        st.cool(skill_id, now + cooldown);
        if skill_id == DEFENSIVE_STANCE
            && st
                .defensive_stance
                .take()
                .is_some_and(|(_, until)| now < until)
        {
            self.tell_watchers(
                id,
                Down::Cast {
                    by: id,
                    skill: skill_id,
                    level,
                    aim,
                },
            );
            return;
        }
        self.tell_watchers(
            id,
            Down::Cast {
                by: id,
                skill: skill_id,
                level,
                aim,
            },
        );
        self.refresh_look(id);

        // Where the caster goes: Blade Tempest and Dragon Whirl dash toward the aimed cell.
        let mut dest = None;
        if matches!(s.sort, BLADE_TEMPEST | DRAGON_WHIRL) {
            self.map(map);
            let end = match self.maps.get(&map).and_then(Option::as_ref) {
                Some(m) => {
                    let steps = dash_paces(from, spot, rank.distance);
                    geo::dash(cell, spot - from, steps, |c| m.ground(c)).0
                }
                None => cell,
            };
            dest = Some(end);
            if end != cell {
                self.place_player(id, map, end.to_array());
                self.cancel_trade_if_far(id, end);
                self.tell_watchers(
                    id,
                    Down::Moved {
                        id,
                        cell: end.to_array(),
                        step: net::Step::Jump,
                    },
                );
                self.refresh(id);
            }
        }
        if s.sort == MORTAL_DRAG
            && let Aim::Role(target) = aim
        {
            let behind = self.walkable_line(map, cell, (cell - at).as_vec2(), DRAG_PACES);
            self.schedule(
                now + DRAG_HOOK_MS,
                Pending::Drag {
                    by: id,
                    target,
                    to: behind,
                },
            );
        }

        let flight = flight_ms(
            s.represent,
            rank.trace,
            rank.trace_delay,
            geo::pixels(cell, at),
        );
        let (land, wound) = impact(skill_id, s.sort, rank, flight);

        // Arrows and knives fly one by one; a volley shares one blow.
        if ranged {
            let volley = s.represent == VOLLEY;
            if shots.is_empty() {
                self.missed(id, skill_id, level, aim);
            }
            let whole = match shots.first() {
                Some(&t) if volley => self.blow(id, share, t, now),
                _ => 0,
            };
            let count = shots.len() as u32;
            let draw = if skill_id == MORTAL_WOUND {
                THROW_MS
            } else {
                DRAW_MS
            };
            for (k, &target) in shots.iter().enumerate() {
                let damage = match volley {
                    true => whole / count + if k == 0 { whole % count } else { 0 },
                    false => self.blow(id, share, target, now),
                };
                let Some(to) = self.target_cell(target) else {
                    continue;
                };
                let release = now
                    + draw
                    + if volley {
                        k as f64 * VOLLEY_GAP_MS
                    } else {
                        0.0
                    };
                let gear = inv
                    .knife()
                    .map(|knife| [knife, knife])
                    .or_else(|| Some([inv.bow()?, inv.worn(Gear::Left)?]));
                self.tell_watchers(
                    id,
                    Down::Flight {
                        by: id,
                        skill: skill_id,
                        level,
                        from: cell.to_array(),
                        target,
                        delay: release - now,
                        gear,
                    },
                );
                let lands = release + ARROW_MS_PER_PIXEL * f64::from(geo::pixels(cell, to));
                self.schedule_hit(
                    lands,
                    id,
                    skill_id,
                    level,
                    Aim::Role(target),
                    cell,
                    target,
                    Some(damage.max(1)),
                );
            }
            if s.weapon != rules::gear::KNIFE {
                let spent = if s.represent == FAN_ARROWS {
                    shots.len() as u32
                } else {
                    arrows_per_cast(s.represent, level)
                };
                for _ in 0..spent {
                    inv.spend_arrow();
                }
                self.players.get_mut(&id).unwrap().apply_inv(&inv);
            }
            return;
        }

        // Blackbeard's Rage chains pistol shots across up to 3..5 targets (`MagicEffect.ini`).
        if s.sort == BLACKBEARDS_RAGE
            && let Aim::Role(first) = aim
        {
            let rank_at = level.min(4);
            let count = [3, 3, 4, 4, 5][rank_at];
            let monster_share = [40, 44, 48, 54, 60][rank_at];
            let hero_share = [20, 22, 24, 27, 30][rank_at];
            let mut chain = vec![first];
            chain.extend(self.around(id, spot, rank.range, count - 1, Some(first), now));
            self.schedule_chain(
                id,
                skill_id,
                level,
                LIGHT_CHAIN,
                rank.trace,
                rank.trace_delay,
                cell,
                chain,
                now,
                |w, target| {
                    let share = if matches!(target, Target::Hero(_)) {
                        hero_share
                    } else {
                        monster_share
                    };
                    w.blow(id, share, target, now)
                },
            );
            return;
        }

        // Blistering Wave and Blade Flurry hit each in reach as their front gets there.
        if matches!(s.sort, WAVE | FLURRY) {
            let wave = s.sort == WAVE;
            let reach = if wave { rank.distance + 2 } else { rank.range };
            let hits = if wave {
                geo::in_fan(self.hostiles(id, now), from, spot, reach, WAVE_HALF)
            } else {
                self.around(id, from, reach, geo::MOST, None, now)
            };
            if wave && hits.is_empty() {
                self.missed(id, skill_id, level, aim);
            }
            for target in hits {
                let Some(to) = self.target_cell(target) else {
                    continue;
                };
                let distance = geo::front(to.as_vec2() - from);
                let mut age = 0.0;
                while age < 3000.0
                    && (if wave {
                        wave_front(age)
                    } else {
                        flurry_front(age)
                    }) < distance
                {
                    age += 33.0;
                }
                self.schedule_hit(
                    now + rank.target_delay + age,
                    id,
                    skill_id,
                    level,
                    aim,
                    cell,
                    target,
                    None,
                );
            }
            return;
        }

        // Fast Blade and Scent Sword strike each in their line as their art gets there.
        if matches!(s.sort, LINE | CROSS) {
            let cross = s.sort == CROSS;
            let reach = if cross {
                cross_reach(rank)
            } else {
                rank.range.max(4)
            } as f32;
            let impact = if cross {
                rank.trace_delay
            } else {
                LINE_IMPACT_MS
            };
            let targets = self.in_line(
                id,
                from,
                spot,
                reach,
                if cross { rank.range as f32 } else { LINE_WIDTH },
                now,
            );
            if targets.is_empty() {
                self.missed(id, skill_id, level, aim);
            }
            for (target, along) in targets {
                let front = if cross {
                    f64::from(geo::screen((spot - from).normalize_or_zero() * along).length())
                        / CROSS_PIXELS_PER_MS
                } else {
                    line_front_ms(along, reach)
                };
                self.schedule_hit(
                    now + impact + front,
                    id,
                    skill_id,
                    level,
                    aim,
                    cell,
                    target,
                    None,
                );
            }
            return;
        }

        let (pulses, gap) = match (skill_id, s.sort) {
            (TWOFOLD, _) => (2, TWOFOLD_BEAT_MS),
            (_, DANCE) => (rank.times.max(1), rank.trace_delay),
            (_, STORM) => (STORM_PULSES, STORM_PULSE_MS),
            (_, VORTEX) => (rank.times.max(1), pulse),
            _ => (1, 0.0),
        };
        let mut spell = Spell::new(id, skill_id, level, aim, cell);
        (spell.from, spell.dest, spell.pulses, spell.gap) = (from, dest, pulses, gap);
        self.schedule(now + land + wound, Pending::Spell(Box::new(spell)));
    }

    /// What a skill of sort `s` may be aimed at, given what its client says.
    fn valid_aim(&self, id: u32, s: &data::Skill, aim: Aim, now: f64) -> Option<Aim> {
        let p = &self.players[&id];
        let friend = |aim: Aim, dead_too: bool| match aim {
            Aim::Role(Target::Hero(q))
                if q != id
                    && p.heroes.contains(&q)
                    && self.players.get(&q).is_some_and(|q| dead_too || !q.dead()) =>
            {
                aim
            }
            _ => Aim::Me,
        };
        let hostile = |aim: Aim| match aim {
            Aim::Role(t) if self.hostile(id, t, now) => Some(aim),
            _ => None,
        };
        let ground = |aim: Aim| match aim {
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
        let kind = s.kind;
        Some(match s.sort {
            HEAL if s.target & 2 != 0 => Aim::Me,
            HEAL => friend(aim, false),
            TRANQUILITY => friend(aim, true),
            SPARK | ROAR_SORT | COUNTER_KILL | FLURRY | MEDITATE | VORTEX | SERENITY
            | COMPASSION | AURA | SHIELD_BLOCK | OBLIVION | WHIRLWIND_KICK | DEFENDER | CLONE
            | WARCRY_SORT => Aim::Me,
            SPOOK_SORT => match aim {
                Aim::Role(Target::Hero(q))
                    if q != id
                        && p.heroes.contains(&q)
                        && self.players.get(&q).is_some_and(|q| !q.dead()) =>
                {
                    aim
                }
                _ => return None,
            },
            STATUS if for_friends(kind) => friend(aim, false),
            DISPEL => friend(aim, false),
            DISPEL_FLY | STATUS if kind == POISON_STAR || kind == ARCHER_BANE => match aim {
                Aim::Role(Target::Hero(_)) => hostile(aim)?,
                _ => return None,
            },
            STATUS if s.target == 0 => hostile(aim)?,
            STATUS => Aim::Me,
            WAVE | LINE | CROSS | RADIANT_PALM | BLADE_TEMPEST | KRAKENS_REVENGE => {
                hostile(aim).or_else(|| ground(aim))?
            }
            FAN | FOG | STORM | DANCE | CHARGING_VORTEX | SCURVY_BOMB | GALE_BOMB
            | CANNON_BARRAGE | DRAGON_WHIRL => ground(aim)?,
            AREA if s.target & AT_CELL != 0 => ground(aim)?,
            AREA => Aim::Me,
            ATTACK | SHADE | DISPEL_FLY | DASH_HIT | MORTAL_DRAG | BLACKBEARDS_RAGE
            | STAR_ARROW | CRIPPLING_PALM => hostile(aim)?,
            _ => return None,
        })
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

    /// Revive, Pray or Soul Shackle on dead hero `q` within the spell's reach; the shackle
    /// only where heroes may fight.
    fn on_the_dead(&mut self, id: u32, skill_id: u32, q: u32, now: f64) {
        let (p, Some(target)) = (&self.players[&id], self.players.get(&q)) else {
            return;
        };
        let Some((level, s, rank)) = p.known(skill_id) else {
            return;
        };
        let shackle = skill_id == SOUL_SHACKLE;
        let map = p.hero.map;
        if !target.dead()
            // The fallen are out until the match is over.
            || target.room().is_some()
            || target.hero.map != map
            || !p.heroes.contains(&q)
            || (shackle && (map.get().peaceful || !self.pk_allows(id, q, now)))
            || !p.can_cast(level, s)
            || (s.tab == data::Tab::Xp && !p.fight.status.xp_ready(now))
            || p.hero.mp < rank.mana
            || now + SLACK_MS < p.fight.next_cast
            || !geo::near(target.cell(), p.cell(), rank.distance + SLACK_CELLS)
        {
            return;
        }
        if now + SLACK_MS < p.fight.status.cooldown(skill_id) || (!shackle && target.shackled(now))
        {
            return;
        }
        let secs = rank.step_secs;
        let no_crop = p.worn_inv().crop().is_none();
        let p = self.players.get_mut(&id).unwrap();
        p.hero.mp -= rank.mana;
        p.gesture = 0;
        p.dirty = true;
        p.fight
            .chanted(now, root_ms(skill_id, s.sort, s.represent, rank));
        let cooldown = p.cooldown(rank.cooldown);
        p.fight.status.cool(skill_id, now + cooldown);
        if s.tab == data::Tab::Xp {
            p.fight.status.consume_xp();
        }
        if no_crop {
            self.dismount(id);
        }
        self.tell_watchers(
            id,
            Down::Cast {
                by: id,
                skill: skill_id,
                level,
                aim: Aim::Role(Target::Hero(q)),
            },
        );
        if !shackle {
            self.rise(q, now);
            self.tell_near(
                q,
                Down::SpellEffect {
                    id: q,
                    skill: skill_id,
                    level,
                },
            );
            return;
        }
        let took = !self.players[&q].shackled(now);
        let secs = if took {
            secs.min(super::SHACKLE_SECS)
        } else {
            0
        };
        if secs > 0 {
            let target = self.players.get_mut(&q).unwrap();
            target.hero.shackled_until = now as u64 + u64::from(secs) * 1000;
            target.fight.status.shackled_until = target.hero.shackled_until as f64;
            super::World::save_player(&mut self.db, target);
        }
        let msg = Down::Shackled {
            id: q,
            by: id,
            secs,
        };
        let (p, target) = (&self.players[&id], &self.players[&q]);
        p.tell(msg.clone());
        target.tell(msg.clone());
        for &other in p
            .heroes
            .union(&target.heroes)
            .filter(|&&other| other != id && other != q)
        {
            self.players[&other].tell(msg.clone());
        }
    }

    /// Who a spell lands on where it lands, if it wasn't decided when cast.
    fn spell_targets(
        &mut self,
        sp: &Spell,
        s: &data::Skill,
        rank: &data::Rank,
        now: f64,
    ) -> Vec<Option<Target>> {
        let (id, by, level, aim, from) = (sp.id, sp.by, sp.level, sp.aim, sp.from);
        let reach = rank.range;
        let centre = self.aim_point(by, aim);
        let around = |w: &World, centre, limit| {
            w.around(by, centre, reach, limit, None, now)
                .into_iter()
                .map(Some)
                .collect()
        };
        match (s.sort, centre) {
            (HEAL, _) if matches!(id, HEALING_RAIN | NECTAR) => {
                self.team_spell_targets(by, aim, rank.distance)
            }
            (COMPASSION, _) => self.team_spell_targets(by, Aim::Me, reach),
            (ROAR_SORT, _) => self
                .team_spell_targets(by, Aim::Me, i32::MAX)
                .into_iter()
                .flatten()
                .map(Some)
                .collect(),
            (HEAL | SERENITY | TRANQUILITY | STATUS | DISPEL, _) => match aim {
                Aim::Role(t) => vec![Some(t)],
                _ => vec![None],
            },
            (
                SPARK | MEDITATE | AURA | DEFENDER | CLONE | SHIELD_BLOCK | OBLIVION | COUNTER_KILL,
                _,
            ) => vec![None],
            (VORTEX, _) => self
                .around(by, from, reach, geo::MOST, None, now)
                .into_iter()
                .filter(
                    |t| !matches!(t, Target::Hero(q) if self.players[q].fight.status.flying(now)),
                )
                .map(Some)
                .collect(),
            (DANCE, Some(centre)) => {
                let wave = rank.times.max(1).saturating_sub(sp.pulses);
                around(self, dance_wave(from, centre, wave, reach), geo::MOST)
            }
            (DANCE, None) => around(self, from, geo::MOST),
            (AREA | WHIRLWIND_KICK, _) if aim == Aim::Me => {
                let at = if id == BLOODY_SCYTHE {
                    self.players[&by].cell().as_vec2()
                } else {
                    from
                };
                around(self, at, geo::MOST)
            }
            (AREA | STORM | CHARGING_VORTEX | CANNON_BARRAGE | SCURVY_BOMB, Some(centre)) => {
                around(self, centre, geo::MOST)
            }
            (DRAGON_WHIRL, _) => around(self, sp.dest.map_or(from, |c| c.as_vec2()), geo::MOST),
            (GALE_BOMB, Some(centre)) => around(self, centre, 3),
            (KRAKENS_REVENGE, Some(centre)) => around(self, centre, [3, 3, 4, 4, 5][level.min(4)]),
            (RADIANT_PALM, Some(at)) => self
                .in_line(by, from, at, rank.distance.max(4) as f32, LINE_WIDTH, now)
                .into_iter()
                .map(|(t, _)| Some(t))
                .collect(),
            (BLADE_TEMPEST, Some(at)) => {
                let dashed = sp.dest.map_or(0.0, |end| end.as_vec2().distance(from));
                self.in_line(by, from, at, dashed + TEMPEST_REACH, TEMPEST_WIDTH, now)
                    .into_iter()
                    .map(|(t, _)| Some(t))
                    .collect()
            }
            (FOG, Some(centre)) => {
                let near = self.around(by, centre, reach, geo::MOST, None, now);
                let mut out = Vec::new();
                for t in near {
                    if matches!(t, Target::Hero(_)) || self.below(100) < rank.percent {
                        out.push(Some(t));
                    }
                }
                out
            }
            (_, Some(_)) => match aim {
                Aim::Role(t) if self.hostile(by, t, now) => vec![Some(t)],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The caster, the hero it aimed at, and its team within `reach`.
    fn team_spell_targets(&self, by: u32, aim: Aim, reach: i32) -> Vec<Option<Target>> {
        let p = &self.players[&by];
        let primary = match aim {
            Aim::Role(t) => Some(t),
            _ => None,
        };
        let mut targets = vec![None];
        targets.extend(primary.map(Some));
        if let Some(leader) = p.team {
            for q in self.team_members(leader) {
                let other = &self.players[&q];
                let t = Target::Hero(q);
                if q != by
                    && Some(t) != primary
                    && !other.dead()
                    && p.heroes.contains(&q)
                    && geo::near(other.cell(), p.cell(), reach)
                {
                    targets.push(Some(t));
                }
            }
        }
        targets
    }

    /// Hero `by`'s skill hit nothing: Breath Focus gives some of its mana back.
    pub(super) fn missed(&mut self, by: u32, skill_id: u32, level: usize, aim: Aim) {
        self.tell_near(
            by,
            Down::Miss {
                by,
                skill: skill_id,
                level,
                aim,
            },
        );
        let p = &self.players[&by];
        let Some((focus, _, rank)) = p.known(BREATH_FOCUS_ID) else {
            return;
        };
        let spent = skill(skill_id)
            .and_then(|s| s.ranks.get(level))
            .map_or(0, |r| r.mana);
        let back = spent * rank.percent / 100;
        if back == 0 || REBORN.contains(&skill_id) {
            return;
        }
        let most = p.stats().max_mp;
        let p = self.players.get_mut(&by).unwrap();
        p.hero.mp = (p.hero.mp + back).min(most);
        p.dirty = true;
        self.tell_near(
            by,
            Down::SpellEffect {
                id: by,
                skill: BREATH_FOCUS_ID,
                level: focus,
            },
        );
        self.send_me(by);
    }

    /// A spell lands: what it does to each it reaches, and its next pulse.
    fn land_spell(&mut self, mut sp: Spell, now: f64) {
        let Some(s) = skill(sp.id) else { return };
        let Some(rank) = s.ranks.get(sp.level) else {
            return;
        };
        if self.players.get(&sp.by).is_none_or(Player::dead) {
            return;
        }
        if let Some(targets) = &mut sp.targets {
            targets.retain(|t| t.is_none_or(|t| self.hostile(sp.by, t, now)));
            if targets.is_empty() {
                return;
            }
        }
        if s.sort == CLONE && sp.targets.is_some() {
            let p = &self.players[&sp.by];
            let Aim::Role(target) = sp.aim else { return };
            if p.fight.status.clones == 0
                || self
                    .target_cell(target)
                    .is_none_or(|at| !geo::near(at, p.cell(), rank.distance))
            {
                return;
            }
        }
        if s.sort == VORTEX && sp.targets.is_none() {
            let vortex_until = self.players[&sp.by].fight.status.vortex_until;
            if now >= vortex_until {
                return;
            }
            let stood = self.players[&sp.by].cell();
            sp.from = stood.as_vec2();
            for target in self.spell_targets(&sp, s, rank, now).into_iter().flatten() {
                let Some(to) = self.target_cell(target) else {
                    continue;
                };
                let distance = geo::front(to.as_vec2() - sp.from);
                let mut age = 0.0;
                while age < VORTEX_MS && vortex_front(age) < distance {
                    age += 33.0;
                }
                self.schedule_hit(
                    now + age,
                    sp.by,
                    sp.id,
                    sp.level,
                    sp.aim,
                    stood,
                    target,
                    None,
                );
            }
            if sp.pulses > 1 && now + sp.gap < vortex_until {
                sp.pulses -= 1;
                let gap = sp.gap;
                self.schedule(now + gap, Pending::Spell(Box::new(sp)));
            }
            return;
        }
        let by = sp.by;
        let targets = match sp.targets.clone() {
            Some(targets) => targets,
            None => self.spell_targets(&sp, s, rank, now),
        };
        if targets.is_empty()
            && sp.pulses == 1
            && matches!(
                s.sort,
                AREA | RADIANT_PALM | BLADE_TEMPEST | DRAGON_WHIRL | FOG | SCURVY_BOMB | GALE_BOMB
            )
        {
            self.missed(by, sp.id, sp.level, sp.aim);
        }
        if sp.id == HEAVEN_BLADE_ID && !targets.is_empty() && self.below(100) >= rank.percent {
            self.missed(by, sp.id, sp.level, sp.aim);
            return;
        }
        let mut share = rank.weapon_share();
        if s.sort == DANCE {
            share = Some(dance_share(sp.level, sp.pulses));
        }
        if sp.id == SUPER_TWOFOLD
            && self
                .aim_point(by, sp.aim)
                .is_some_and(|at| geo::within(at, sp.from, 3))
        {
            share = Some(rank.close_share);
        }
        if sp.id == SHADOW_SKILL && self.players[&by].worn_inv().knife().is_some() {
            let st = &mut self.players.get_mut(&by).unwrap().fight.status;
            if st.shadow {
                st.leave_shadow();
            } else {
                st.shadow = true;
            }
            self.refresh_look(by);
        }
        for target in targets {
            if target.is_none_or(|t| t == Target::Hero(by)) {
                if s.sort == HEAL {
                    self.impact_hero(
                        by,
                        by,
                        Some((sp.id, sp.level)),
                        SkillImpact::Heal(rank.power),
                        now,
                    );
                } else {
                    self.on_caster(&sp, s, rank, now);
                    if !matches!(s.sort, AURA | DEFENDER | COUNTER_KILL) {
                        self.tell_watchers(
                            by,
                            Down::SpellEffect {
                                id: by,
                                skill: sp.id,
                                level: sp.level,
                            },
                        );
                    }
                }
                continue;
            }
            match target.unwrap() {
                Target::Hero(q) => self.land_on_hero(q, &sp, s, rank, share, now),
                Target::Monster(m) => {
                    if self.monsters.get(&m).is_none_or(|m| m.hp == 0) {
                        continue;
                    }
                    let poison = Some((sp.id, sp.level));
                    match s.sort {
                        STATUS => {}
                        STRIKE if matches!(sp.id, BOOM | EARTHQUAKE) => {
                            self.strike_and_hold(target.unwrap(), &sp, rank, now)
                        }
                        FOG => self.mark_monster(
                            by,
                            m,
                            poison,
                            SkillImpact::Poison {
                                share: share.unwrap_or(0),
                                step: rank.step_secs,
                                times: rank.times,
                                chance: 100,
                            },
                            now,
                        ),
                        KRAKENS_REVENGE => self.mark_monster(
                            by,
                            m,
                            poison,
                            SkillImpact::Mark((rank.step_secs).max(8)),
                            now,
                        ),
                        _ => {
                            let marked = now < self.monsters[&m].marks.black_spot_until;
                            let damage = match (sp.settled, s.sort, share) {
                                (Some(damage), _, _) => damage,
                                (_, CANNON_BARRAGE, Some(share)) => {
                                    let boss =
                                        self.kinds[&self.spawns[self.monsters[&m].spawn].kind].boss;
                                    self.blow(
                                        by,
                                        if boss { 100 } else { share },
                                        Target::Monster(m),
                                        now,
                                    )
                                }
                                (_, DISPEL_FLY | SHADE | GAPING, Some(share)) => {
                                    (u64::from(self.monsters[&m].hp) * u64::from(share) / 100)
                                        .max(1) as u32
                                }
                                (_, _, Some(share)) => {
                                    let share = rank.on_monsters.unwrap_or(share);
                                    self.blow(by, share, Target::Monster(m), now)
                                }
                                _ => self.magic_blow(by, rank.power, Target::Monster(m)),
                            };
                            self.tell_monster_watchers(
                                m,
                                Down::MonsterImpact {
                                    id: m,
                                    by,
                                    spell: Some((sp.id, sp.level)),
                                    impact: SkillImpact::Damage(damage),
                                },
                            );
                            let turn = share.is_some() || rank.trace.is_some();
                            self.hurt_monster(
                                by,
                                m,
                                damage,
                                turn.then_some(sp.stood()),
                                false,
                                false,
                            );
                            self.defy_guard(by, m, now);
                            self.post_hit(Target::Monster(m), &sp, s, marked, true, now);
                        }
                    }
                }
            }
        }
        if sp.pulses > 1 {
            sp.pulses -= 1;
            let gap = sp.gap;
            self.schedule(now + gap, Pending::Spell(Box::new(sp)));
        }
    }

    /// What a spell aimed at none or the caster does to the caster.
    fn on_caster(&mut self, sp: &Spell, s: &data::Skill, rank: &data::Rank, now: f64) {
        let (by, id) = (sp.by, sp.id);
        let share = rank.weapon_share();
        let step = f64::from(rank.step_secs) * 1000.0;
        let shield = self.players[&by].holds(rules::gear::SHIELD);
        let p = self.players.get_mut(&by).unwrap();
        let stats = p.stats();
        let st = &mut p.fight.status;
        match s.sort {
            STATUS if s.status == CHARGE => {
                if let Some(share) = share {
                    st.charged = Some((share, now + step));
                }
            }
            STATUS if id == REFLECT_ID => st.reflect = share.map(|share| (share, now + step)),
            STATUS if id == AZURE_SHIELD => st.barrier = Some((rank.power, now + step)),
            STATUS if id == INVISIBILITY => st.invisible_until = now + step.max(20_000.0),
            STATUS if id == DEFENSIVE_STANCE => {
                if shield {
                    st.defensive_stance = share.map(|power| (power, now + step));
                }
            }
            SHIELD_BLOCK => st.shield_block = Some((rank.power, now + step)),
            DEFENDER if shield => st.defender_until = now + step,
            CLONE => {
                st.clones = if st.clones > 0 {
                    0
                } else {
                    1 + u8::from(rank.weapon_share().unwrap_or(0) >= 75)
                }
            }
            AURA => st.aura = if st.aura == Some(id) { None } else { Some(id) },
            SERENITY | TRANQUILITY | COMPASSION | DISPEL => p.fight.cleanse(),
            COUNTER_KILL => st.counter_kill = !st.counter_kill,
            SPARK => st.spark = if st.spark.is_some() { None } else { Some(id) },
            MEDITATE => p.hero.mp = (p.hero.mp + rank.power).min(stats.max_mp),
            _ => {}
        }
        p.dirty = true;
    }

    fn land_on_hero(
        &mut self,
        q: u32,
        sp: &Spell,
        s: &data::Skill,
        rank: &data::Rank,
        share: Option<u32>,
        now: f64,
    ) {
        let by = sp.by;
        let Some(target) = self.players.get(&q) else {
            return;
        };
        let marked = now < target.fight.status.black_spot_until;
        if target.dead() && s.sort != TRANQUILITY {
            return;
        }
        let (secs, chance, times, power) = (rank.step_secs, rank.percent, rank.times, rank.power);
        let id = sp.id;
        if s.sort == STRIKE && matches!(id, BOOM | EARTHQUAKE) {
            self.strike_and_hold(Target::Hero(q), sp, rank, now);
            return;
        }
        let impact = match s.sort {
            HEAL => SkillImpact::Heal(power),
            TRANQUILITY | COMPASSION | DISPEL => SkillImpact::Cleanse {
                shackle: s.sort == TRANQUILITY,
            },
            STATUS if id == AZURE_SHIELD => SkillImpact::Buff { share: power, secs },
            STATUS if for_friends(id) => SkillImpact::Buff {
                share: share.unwrap_or(100).min(300),
                secs,
            },
            ROAR_SORT => SkillImpact::Roar,
            STATUS if id == POISON_STAR => SkillImpact::PoisonStar { secs, chance },
            STATUS => return,
            FOG => SkillImpact::Poison {
                share: share.unwrap_or(0),
                step: secs,
                times,
                chance,
            },
            KRAKENS_REVENGE => SkillImpact::Mark(secs.max(8)),
            GAPING | SHADE => SkillImpact::LifeShare(share.unwrap_or(0)),
            DISPEL_FLY => SkillImpact::DispelFly {
                share: share.unwrap_or(0),
                chance,
            },
            CANNON_BARRAGE => SkillImpact::Damage(self.blow(by, 20, Target::Hero(q), now)),
            _ => SkillImpact::Damage(sp.settled.unwrap_or_else(|| match share {
                Some(share) => self.blow(by, share, Target::Hero(q), now),
                None => self.magic_blow(by, power, Target::Hero(q)),
            })),
        };
        let dealt = matches!(impact, SkillImpact::Damage(_));
        if self.impact_hero(by, q, Some((id, sp.level)), impact, now) {
            self.post_hit(Target::Hero(q), sp, s, marked, dealt, now);
        }
    }

    /// Boom's or Earthquake's blow: a normal one that stuns, or keeps from attacking.
    fn strike_and_hold(&mut self, target: Target, sp: &Spell, rank: &data::Rank, now: f64) {
        self.land_blow(sp.by, target, None, sp.stood(), i32::MAX, false, now);
        if self.alive(target) && self.players.get(&sp.by).is_some_and(|p| !p.dead()) {
            let disarm = sp.id == EARTHQUAKE;
            let spell = (sp.id, sp.level);
            self.hold(sp.by, target, spell, rank.step_secs, disarm, now);
        }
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
        let (by, id, level, from) = (sp.by, sp.id, sp.level, sp.stood());
        let spell = Some((id, level));
        if s.sort == ATTACK && dealt && s.represent != VOLLEY {
            let close = id == SUPER_TWOFOLD
                && self
                    .target_cell(target)
                    .is_some_and(|at| geo::near(from, at, 3));
            self.try_gaping_wounds(by, target, close, now);
        }
        let (Some(cell), Some(p)) = (self.target_cell(target), self.players.get(&by)) else {
            return;
        };
        let (here, map) = (p.cell(), p.hero.map);
        match s.sort {
            WHIRLWIND_KICK | DANCE => {
                self.displace(by, target, cell, Displacement::Knockup, spell, now)
            }
            GALE_BOMB | DASH_HIT => {
                let origin = if s.sort == GALE_BOMB {
                    self.aim_cell(by, sp.aim).unwrap_or(from)
                } else {
                    here
                };
                let away = if cell == origin {
                    cell - here
                } else {
                    cell - origin
                };
                let (steps, motion) = if s.sort == GALE_BOMB {
                    (6, Displacement::Blast)
                } else {
                    (2, Displacement::Knockback)
                };
                let to = self.walkable_line(map, cell, away.as_vec2(), steps);
                let to = self.landing(map, target, cell, to);
                self.displace(by, target, to, motion, spell, now);
            }
            STAR_ARROW => {
                let to = self.walkable_line(map, cell, (cell - from).as_vec2(), STAR_ARROW_PUSH);
                let to = self.landing(map, target, cell, to);
                self.displace(by, target, to, Displacement::Knockback, spell, now);
            }
            CRIPPLING_PALM => {
                self.map(map);
                let (hero, monster) = match target {
                    Target::Hero(q) => (Some(q), None),
                    Target::Monster(m) => (None, Some(m)),
                };
                let held = self.holders(map, here, 2, hero, monster);
                let to = self
                    .maps
                    .get(&map)
                    .and_then(Option::as_ref)
                    .and_then(|m| {
                        geo::strike_landing(cell, here, |c| m.walkable(c) && !held.contains(&c))
                    })
                    .unwrap_or(cell);
                self.displace(by, target, to, Displacement::Drag, spell, now);
                let rank = &s.ranks[level];
                if self.alive(target) && self.below(100) < rank.percent {
                    self.hold(by, target, (id, level), rank.step_secs, false, now);
                }
            }
            BLADE_TEMPEST => {
                self.try_black_spot(by, target, true, now);
                self.players
                    .get_mut(&by)
                    .unwrap()
                    .fight
                    .status
                    .cool(EAGLE_EYE, 0.0);
            }
            _ if id == EAGLE_EYE && marked => self
                .players
                .get_mut(&by)
                .unwrap()
                .fight
                .status
                .cool(EAGLE_EYE, 0.0),
            _ if dealt => self.try_black_spot(by, target, false, now),
            _ => {}
        }
    }

    /// Mortal Drag's hook takes hold.
    fn land_drag(&mut self, by: u32, target: Target, to: IVec2, now: f64) {
        if self.players.get(&by).is_some_and(|p| !p.dead()) && self.hostile(by, target, now) {
            let map = self.players[&by].hero.map;
            let to = match self.target_cell(target) {
                Some(from) => self.landing(map, target, from, to),
                None => to,
            };
            let level = self.players[&by]
                .hero
                .skills
                .iter()
                .find(|s| skill(s.0).is_some_and(|s| s.sort == MORTAL_DRAG))
                .map(|s| (s.0, s.1));
            self.displace(by, target, to, Displacement::Drag, level, now);
        }
    }

    // ---- Time ----

    /// Lands what is due, and moves every hero's and monster's status on.
    pub(super) fn fight_tick(&mut self, now: f64) {
        if !self.pending.is_empty() {
            let mut due = Vec::new();
            let mut i = 0;
            while i < self.pending.len() {
                if self.pending[i].0 <= now {
                    due.push(self.pending.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            if !due.is_empty() {
                due.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, what) in due {
                    match what {
                        Pending::Blow {
                            by,
                            target,
                            damage,
                            from,
                            reach,
                            knife,
                        } => self.land_blow(by, target, damage, from, reach, knife, now),
                        Pending::MonsterBlow { monster, target } => {
                            self.land_monster_blow(monster, target, now)
                        }
                        Pending::King { king, map, cell } => self.king_comes(king, map, cell, now),
                        Pending::Spell(spell) => self.land_spell(*spell, now),
                        Pending::Drag { by, target, to } => self.land_drag(by, target, to, now),
                    }
                }
            }
        }
        let ids: Vec<u32> = self.players.keys().copied().collect();
        for id in ids {
            self.hero_tick(id, now);
        }
        let poisoned: Vec<u32> = self
            .monsters
            .iter()
            .filter_map(|(&id, m)| m.marks.poison.is_some().then_some(id))
            .collect();
        for id in poisoned {
            let m = self.monsters.get_mut(&id).unwrap();
            let Some((poison, by)) = m.marks.poison else {
                continue;
            };
            let mut slot = Some(poison);
            let bite = Poison::tick(&mut slot, m.hp, now);
            m.marks.poison = slot.map(|p| (p, by));
            if let Some(bite) = bite {
                self.hurt_monster(by, id, bite, None, true, false);
            }
        }
        let bleeding: Vec<u32> = self
            .monsters
            .iter()
            .filter_map(|(&id, m)| m.marks.bleed.is_some().then_some(id))
            .collect();
        for id in bleeding {
            let m = self.monsters.get_mut(&id).unwrap();
            if let Some((bite, by)) = Bleed::tick(&mut m.marks.bleed, now) {
                self.hurt_monster(by, id, bite, None, false, false);
            }
        }
    }

    fn hero_tick(&mut self, id: u32, now: f64) {
        self.pk_tick(id, now);
        let p = self.players.get_mut(&id).unwrap();
        p.fight.praying &= p.gesture != 0;
        let p = &self.players[&id];
        let prays = p.fight.praying;
        let near = !prays
            && p.heroes.iter().any(|q| {
                self.players.get(q).is_some_and(|q| {
                    q.fight.praying && q.gesture != 0 && paces(q.cell(), p.cell()) <= LUCK_CELLS
                })
            });
        let p = self.players.get_mut(&id).unwrap();
        let near = near && !p.dead();
        p.fight.status.luck.turn(prays, near, now);
        if p.dead() {
            p.fight.xp_at = now;
            self.refresh_look(id);
            self.send_me(id);
            return;
        }
        let inv = p.worn_inv();
        let shield = inv.shield().is_some();
        let knife = inv.knife().is_some();
        let steed = inv.steed();
        let max_vigor = inv.max_vigor();
        let gesture = p.gesture;
        let max = p.stats();
        let detox = p.share(data::Gift::Detoxication);
        let f = &mut p.fight;
        // A second of rest at a time, counted from when it began, as the client's bar fills;
        // an unridden steed rests whatever its hero does.
        let mounted = f.status.mounted;
        let rest = if mounted {
            f.vigor_at.max(f.busy_at + rules::gear::REST_MS)
        } else {
            f.vigor_at
        };
        let ticks = ((now - rest) / 1000.0).max(0.0) as u32;
        if steed.is_none() {
            f.vigor_at = now;
        } else if ticks > 0 {
            let gain = rules::gear::vigor_regen(!mounted || gesture == hero::SIT);
            f.status.vigor = (f.status.vigor + ticks.saturating_mul(gain)).min(max_vigor);
            f.vigor_at = rest + f64::from(ticks) * 1000.0;
        } else if now < rest {
            f.vigor_at = now;
        }
        let in_market = p.hero.map.key() == "market";
        let st = &mut f.status;
        if st.xp_ready_until > 0.0 && now >= st.xp_ready_until {
            st.consume_xp();
            f.xp_at = now;
        } else if in_market {
            f.xp_at = now;
        } else if !st.xp_ready(now) {
            let ticks = ((now - f.xp_at) / XP_TICK_MS) as u32;
            if ticks > 0 {
                f.xp_at += f64::from(ticks) * XP_TICK_MS;
                st.add_xp(ticks, now);
            }
        }
        let mut look = false;
        if st.mounted && steed.is_none() {
            st.mounted = false;
            look = true;
        }
        if st.active_xp.is_some_and(|xp| now >= xp.until) {
            let xp = st.active_xp.take().unwrap();
            match xp.id {
                OBLIVION_ID => st.oblivion_until = 0.0,
                SHURIKEN_VORTEX => st.vortex_until = 0.0,
                FATAL_STRIKE => st.fatal_strike_until = 0.0,
                _ => {}
            }
        }
        if !shield {
            st.defender_until = 0.0;
        }
        if st
            .defensive_stance
            .is_some_and(|(_, until)| now >= until || !shield)
        {
            st.defensive_stance = None;
        }
        if st.shadow && !knife {
            st.leave_shadow();
            look = true;
        }
        st.forget_cool(now);
        p.hero.hp = p.hero.hp.min(max.max_hp);
        p.hero.mp = p.hero.mp.min(max.max_mp);
        let bite = Poison::tick(&mut st.poison, p.hero.hp, now)
            .map(|bite| (u64::from(bite) * u64::from(100 - detox.min(100)) / 100).max(1) as u32);
        if now - p.fight.regen_at >= REGEN_MS {
            p.fight.regen_at = now;
            let [life, mana] =
                [data::Gift::LifeRegen, data::Gift::ManaRegen].map(|g| p.gift(g).max(0) as u32);
            p.hero.hp = p.hero.hp.saturating_add(life).min(max.max_hp);
            p.hero.mp = p.hero.mp.saturating_add(mana).min(max.max_mp);
            p.dirty |= life > 0 || mana > 0;
        }
        let bled = Bleed::tick(&mut p.fight.bleed, now);
        let poisoner = p.fight.poisoner;
        if let Some(bite) = bite {
            let by = poisoner
                .filter(|by| self.players.contains_key(by))
                .map_or(Target::Hero(id), Target::Hero);
            self.take_blow(id, by, bite, now);
        }
        if let Some((bite, by)) = bled {
            let by = Some(by)
                .filter(|by| self.players.contains_key(by))
                .map_or(Target::Hero(id), Target::Hero);
            self.take_blow(id, by, bite, now);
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
        let vitals = [
            u64::from(p.hero.hp),
            u64::from(p.hero.mp),
            u64::from(p.hero.level),
            p.hero.exp,
        ];
        let (vitals_changed, status_changed) = match &p.fight.sent {
            Some((sent_status, sent_vitals)) => {
                (*sent_vitals != vitals, *sent_status != p.fight.status)
            }
            None => (true, true),
        };
        if vitals_changed {
            p.tell(Down::Vitals {
                hp: p.hero.hp,
                mp: p.hero.mp,
                level: p.hero.level,
                exp: p.hero.exp,
            });
        }
        if status_changed {
            p.tell(Down::Status(Box::new(p.fight.status.shifted(-now))));
        }
        let effects = p.effects(now);
        if status_changed {
            p.fight.sent = Some((p.fight.status.clone(), vitals));
        } else if let Some((_, sent_vitals)) = &mut p.fight.sent {
            *sent_vitals = vitals;
        }
        if effects != p.fight.visible {
            p.fight.visible = effects;
            self.tell_watchers(id, Down::Effects { id, effects });
        }
    }

    /// Shows hero `id` as it now looks to all who see it.
    pub(super) fn refresh_look(&mut self, id: u32) {
        let now = self.now();
        let p = self.players.get_mut(&id).unwrap();
        let look = p.derived_look(now);
        if look != p.look {
            p.look = look;
            self.tell_near(id, Down::Looked { id, look });
        }
    }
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
        assert_eq!((f.next_swing, f.next_cast), (1800.0, 1280.0));
        f.chanted(1280.0, CAST_MS);
        assert_eq!((f.next_swing, f.next_cast), (1800.0, 2080.0));
        f.chanted(2080.0, 2000.0);
        assert_eq!((f.next_swing, f.next_cast), (4080.0, 4080.0));
    }

    #[test]
    fn a_swing_heard_late_or_early_keeps_the_beat() {
        let mut f = Fighter::new(0.0);
        f.swung(1000.0, SWING_MS, BLOW_MS);
        for (at, due) in [(1860.0, 2600.0), (2540.0, 3400.0)] {
            f.swung(at, SWING_MS, BLOW_MS);
            assert_eq!(f.next_swing, due);
        }
        f.swung(5000.0, SWING_MS, BLOW_MS);
        assert_eq!(f.next_swing, 5800.0);
    }
}
