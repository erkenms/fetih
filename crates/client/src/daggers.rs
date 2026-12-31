//! The trojan's daggers: on the ground, in an enemy, and his ways to them.

use std::collections::HashMap;

use glam::{IVec2, Vec2, Vec3};
use rules::geo::within;

use crate::gfx::{self, Frame, Gfx};
use crate::hero::Hero;
use crate::monster::Monster;
use crate::role::ItemMesh;
use crate::skill;
use crate::world::World;
use crate::{Aim, Game, Placed, Target, online};

/// How much of it the ground hides.
const SUNK: f32 = 0.15;
/// How high one stands on the ground.
const TALL: f32 = 50.0;
/// How high he tosses one, and how often it turns over on its way.
const TOSS_HIGH: f32 = 170.0;
const TOSS_TURNS: f32 = 3.0;
/// How long a thrown one takes to turn over.
const SPIN_MS: f64 = 180.0;

/// The model of the magic dagger he leaves in an enemy, and its light.
const MAGIC: u32 = 490389;
const MAGIC_LIGHT: [f32; 3] = [2.6, 0.35, 0.5];

/// The original's blood, a few drops of it at a time.
const BLOOD: &str = "c3/effect/blood/1.dds";
const DROPS: u32 = 5;
const DROP_MS: f64 = 900.0;
const DROP_FALL: f32 = 55.0;
const DROP_HALF: f32 = 10.0;

/// The models of the daggers out of their heroes' hands, by item.
pub(crate) type Models = HashMap<u32, Option<Dagger>>;

pub(crate) struct Dagger {
    mesh: ItemMesh,
    /// What its blade's light looks like.
    light: [f32; 3],
}

/// The light of a blade of plain steel.
const STEEL: [f32; 3] = [0.45, 0.7, 1.0];

/// The light of the dagger in each hand that holds one.
pub(crate) fn lights(models: &Models, hands: [Option<u32>; 2]) -> [Option<[f32; 3]>; 2] {
    let light = |gear| models.get(&gear)?.as_ref().map(|dagger| dagger.light);
    hands.map(|gear| gear.map(|gear| light(gear).unwrap_or(STEEL)))
}

/// The colour that stands out in `pictures`, as bright as it goes, or steel's if they are grey.
fn light_of(pictures: impl Iterator<Item = tq::tex::Rgba>) -> [f32; 3] {
    let (mut sum, mut colour, mut all) = (Vec3::ZERO, 0.0, 0.0);
    for picture in pictures {
        for &[r, g, b, a] in picture.pixels.as_chunks().0 {
            let c = Vec3::new(r.into(), g.into(), b.into()) / 255.0;
            let vivid = (c.max_element() - c.min_element()) * f32::from(a) / 255.0;
            sum += (c - c.min_element()) * vivid;
            (colour, all) = (colour + vivid, all + f32::from(a) / 255.0);
        }
    }
    if colour < 0.1 * all || sum == Vec3::ZERO {
        return STEEL;
    }
    (sum / sum.max_element()).lerp(Vec3::ONE, 0.05).to_array()
}

/// Hero `by`'s magic dagger in an enemy.
pub(crate) struct Buried {
    by: u32,
    pub(crate) on: net::Target,
}

/// Where Pounce at `aim` lands from `from`, and its leap.
pub(crate) fn pounce_way(
    world: &World,
    hero: &Hero,
    monsters: &[Monster],
    peers: &[online::Peer],
    from: IVec2,
    aim: Aim,
) -> Option<(IVec2, Option<(IVec2, IVec2)>)> {
    let (at, front) = match aim {
        Aim::Ground(at) => {
            let to = at.round().as_ivec2();
            return Some((to, (to != from).then_some((from, to))));
        }
        Aim::Hero => (hero.cell, hero.facing()),
        Aim::Role(Target::Monster(i)) => monsters.get(i).map(|m| (m.cell, m.facing()))?,
        Aim::Role(Target::Peer(id)) => {
            (peers.iter().find(|p| p.id == id)).map(|p| (p.hero.cell, p.hero.facing()))?
        }
    };
    let to = rules::skill::back_of(at, front, |c| world.walkable(c))?;
    Some((to, (to != from).then_some((from, to))))
}

impl Game {
    /// Where Pounce at the mouse lands by the hero's own dagger: where it points in its ring, or
    /// where it stands if it points at the dagger itself above that.
    pub(crate) fn by_dagger(&self, p: Vec2, now: f64) -> Option<Vec2> {
        let ats = [p, p + Vec2::Y * TALL].map(|p| self.world.cell_at(p));
        ats.into_iter().find_map(|at| {
            let dagger = self.placed.iter().find(|placed| {
                skill::leaves_dagger(placed.skill)
                    && placed.by == self.online.id
                    && within(placed.cell.as_vec2(), at, skill::DAGGER_REACH)
                    && now >= placed.since + skill::awaits_ms(placed.skill)
            })?;
            let to = skill::by_dagger(dagger.cell, at, |c| self.world.walkable(c));
            Some(to.as_vec2())
        })
    }

    /// What Pounce at the mouse is for: the foe whose figure it is on, else a dagger's ring, else a foe near it.
    pub(crate) fn pounce_at(&self, p: Vec2, meant: bool, now: f64) -> Option<Aim> {
        let on = |foe: &Target| match *foe {
            Target::Monster(i) => self.monsters[i].reach(p) == Some(true),
            Target::Peer(id) => (self.peer(id)).is_some_and(|x| x.hull.reach(p) == Some(true)),
        };
        let foe = self.hostile_at(p, meant).filter(on).map(Aim::Role);
        foe.or_else(|| self.by_dagger(p, now).map(Aim::Ground))
            .or_else(|| self.hostile_near(p, meant).map(Aim::Role))
    }

    fn return_dagger(&self) -> Option<&Placed> {
        (self.placed.iter()).find(|p| p.skill == skill::SWALLOW_RETURN && p.by == self.online.id)
    }

    /// The skills that end what they began when cast again: from when, and until when.
    pub(crate) fn again(&self) -> Vec<(u32, f64, f64)> {
        let shadow = (self.status.buffs.iter())
            .find(|buff| buff.0 == skill::SHADOW_STEP && self.status.shadow.is_some())
            .map(|buff| (buff.0, self.ready_at(buff.0), buff.2));
        let lasts = |id, secs: fn(&skill::Rank) -> u32, since: f64| {
            let (_, _, rank) = self.spell_rank(id)?;
            let until = since + f64::from(secs(rank)) * 1000.0;
            Some((id, since + skill::STEP_BACK_MS, until))
        };
        let back = (self.return_dagger())
            .and_then(|p| lasts(skill::SWALLOW_RETURN, |rank| rank.times, p.since));
        [shadow, back].into_iter().flatten().collect()
    }

    /// Swallow's Return again: the hero flies back to its dagger. Whether one lies there.
    pub(crate) fn fly_back(&mut self, now: f64) -> bool {
        let Some((cell, since)) = self.return_dagger().map(|p| (p.cell, p.since)) else {
            return false;
        };
        if now < since + skill::STEP_BACK_MS || self.status.held(now) || self.hero.dead() {
            return true;
        }
        if now < self.next_cast {
            self.steps_back = Some(skill::SWALLOW_RETURN);
            return true;
        }
        self.spell = None;
        let aim = net::Aim::Ground(cell.as_vec2().to_array());
        self.send_cast(skill::SWALLOW_RETURN, aim);
        self.flies_to(None, cell, now);
        self.chanted(now, skill::STEP, skill::CAST_MS);
        true
    }

    /// The hero or a `peer` flies back to its dagger at `cell`.
    pub(crate) fn flies_to(&mut self, peer: Option<u32>, cell: IVec2, now: f64) {
        let (hero, model) = match peer {
            Some(id) => match self.online.peer_mut(id) {
                Some(p) => (&mut p.hero, &mut p.model),
                None => return,
            },
            None => (&mut self.hero, &mut self.model),
        };
        let way = (cell, (hero.cell != cell).then_some((hero.cell, cell)));
        let ahead = self.world.cell_to_world(cell);
        hero.dash(now, ahead, way, 403, &self.db, model);
        self.sound
            .spell(&self.vfs, "sound/jump.wav", now, peer.is_some());
    }

    /// Loads the model of dagger `gear`, to be drawn out of a hand.
    pub(crate) fn know_dagger(&mut self, gear: u32) {
        if gear / 1000 == skill::DAGGER {
            let load = || {
                let mesh = ItemMesh::load(&self.vfs, &self.db, gear)?;
                let pictures = mesh.textures().filter_map(|path| self.vfs.picture(path));
                let light = light_of(pictures);
                Some(Dagger { mesh, light })
            };
            self.daggers.entry(gear).or_insert_with(load);
        }
    }

    /// Hero `by`'s magic dagger is in `on`, or out of it.
    pub(crate) fn dagger_in(&mut self, by: u32, on: net::Target, stuck: bool) {
        self.buried.retain(|b| b.by != by);
        if stuck {
            self.know_dagger(MAGIC);
            self.buried.push(Buried { by, on });
        }
    }

    /// Hero `by` leaps to the back of `foe` by skill `id`, to strike as it lands.
    pub(crate) fn leaps_to_back(&mut self, by: u32, foe: Target, id: u32, now: f64) {
        self.stabs.push((by, foe, id, now));
        self.shadow_puff(by, id, now);
    }

    /// BuriedBlade goes in smoke, and comes out of it.
    fn shadow_puff(&mut self, by: u32, id: u32, now: f64) {
        let at = (self.online).actor_pos(by, self.hero.pos);
        if let Some(at) = at.filter(|_| id == skill::BURIED_BLADE) {
            self.puffs.push((crate::SMOKE, at, now));
        }
    }

    /// Those whose leap is over strike, and only then go where they were told to.
    pub(crate) fn stab_backs(&mut self, now: f64) {
        let due = |&mut (.., since): &mut (_, _, _, f64)| now >= since + skill::STAB_BEGINS_MS;
        let due: Vec<_> = self.stabs.extract_if(.., due).collect();
        for (by, foe, id, _) in due {
            let at = match foe {
                Target::Peer(foe) if foe == self.online.id => Some(self.hero.pos),
                foe => self.target_point(foe).map(|(at, _)| at),
            };
            let actor = (self.online).actor_mut(by, &mut self.hero, &mut self.model);
            let (Some(at), Some((hero, model))) = (at, actor) else {
                continue;
            };
            if hero.dead() {
                continue;
            }
            hero.end_dash(&self.world);
            let onward = hero.onward();
            hero.attack(
                now,
                at,
                skill::STAB_GAP_MS,
                &self.db,
                model,
                &mut self.rng,
                false,
                None,
            );
            if let Some((to, travel)) = onward {
                hero.travel_to(to, travel);
            }
            self.shadow_puff(by, id, now);
        }
    }

    /// The server says where the hero's Pounce lands.
    pub(crate) fn pounce_lands(&mut self, cell: IVec2, now: f64) {
        if let Some(i) = self.pounced.iter().position(|&to| to == cell) {
            self.pounced.drain(..=i);
            return;
        }
        if !self.pounced.is_empty() {
            self.pounced.remove(0);
        }
        if !self.pounced.is_empty() {
            // It is on its next leap already.
            return;
        }
        if !self.hero.lands_on(cell) && self.hero.cell != cell {
            self.hero.blink(&self.world, cell, now);
        }
        self.online.stands(cell);
    }
}

/// Dagger `gear` from its point at `at` up along `up`, but for the `sunk` part of it.
fn draw(
    (models, gear): (&Models, u32),
    gfx: &mut Gfx,
    f: &mut Frame,
    at: Vec2,
    up: Vec2,
    sunk: f32,
    depth: f32,
) {
    let Some(Some(model)) = models.get(&gear) else {
        return;
    };
    model.mesh.stick(at, up, sunk, gfx.look(), &mut f.role);
    for b in &f.role.batches {
        gfx.texture_size(&b.texture);
    }
    f.take_role(depth);
}

/// The magic dagger from its point at `at` up along `up`: red, whatever its steel.
fn draw_magic(models: &Models, gfx: &mut Gfx, f: &mut Frame, at: Vec2, up: Vec2, depth: f32) {
    let Some(Some(model)) = models.get(&MAGIC) else {
        return;
    };
    (model.mesh).stick(at, up, 0.3, gfx.look(), &mut f.role);
    let [r, g, b] = MAGIC_LIGHT;
    for v in &mut f.role.vertices {
        let [x, y, z, a] = v.color;
        v.color = [x * r, y * g, z * b, a];
    }
    for b in &f.role.batches {
        gfx.texture_size(&b.texture);
    }
    f.take_role(depth);
}

/// A thrown dagger at `at`, `age` into its flight.
pub(crate) fn draw_thrown(
    dagger: (&Models, u32),
    gfx: &mut Gfx,
    f: &mut Frame,
    at: Vec2,
    depth: f32,
    age: f64,
) {
    let up = Vec2::from_angle((age / SPIN_MS) as f32 * std::f32::consts::TAU);
    draw(dagger, gfx, f, at - up * 20.0, up, 0.0, depth);
}

/// A dagger that stands in the ground, or falls there from his hand or from where it struck last.
pub(crate) fn draw_fallen(
    models: &Models,
    gfx: &mut Gfx,
    f: &mut Frame,
    world: &World,
    placed: &Placed,
    now: f64,
) {
    let lies = world.cell_to_world(placed.cell);
    let left = 1.0 - ((now - placed.since) / skill::falls_ms(placed.skill)).clamp(0.0, 1.0) as f32;
    let ground = world.point_at(placed.cell.as_vec2() + placed.toward * left);
    let ground = if left > 0.0 { ground } else { lies };
    let (high, turns) = if placed.skill == skill::SWALLOW_RETURN {
        (
            60.0 * left + 4.0 * TOSS_HIGH * left * (1.0 - left),
            TOSS_TURNS,
        )
    } else if placed.toward != Vec2::ZERO {
        (60.0 * left + 50.0 * left * (1.0 - left), 1.0)
    } else {
        (0.0, 0.0)
    };
    let at = ground - Vec2::Y * (high + world.stacked(placed.cell) as f32);
    let up = Vec2::from_angle(left * turns * std::f32::consts::TAU).rotate(Vec2::NEG_Y);
    let sunk = if high > 0.0 { 0.0 } else { SUNK };
    let depth = gfx::ground_depth(ground, 0.0);
    draw((models, placed.gear), gfx, f, at, up, sunk, depth);
}

/// A dagger in the back of one whose chest is at `chest` and who faces `front`, and the blood that
/// drips from it.
pub(crate) fn draw_buried(
    models: &Models,
    gfx: &mut Gfx,
    f: &mut Frame,
    (chest, front): (Vec2, f32),
    layer: f32,
    now: f64,
) {
    let back = -crate::role::way(front);
    let up = (back - Vec2::Y * 0.6).normalize();
    let depth = layer - 60.0 * back.y.signum();
    draw_magic(models, gfx, f, chest + back * 10.0, up, depth);
    gfx.texture_size(BLOOD);
    for i in 0..DROPS {
        let turn = now / DROP_MS + f64::from(i) / f64::from(DROPS);
        // Each falls from another place than the last.
        let aside = ((turn.floor() * 7.0 + f64::from(i) * 3.0) % 5.0 - 2.0) as f32 * 4.0;
        let t = turn.fract() as f32;
        let at = chest + back * 8.0 + Vec2::new(aside, DROP_FALL * t * t);
        let shown = crate::smoothstep(0.0, 0.1, t) * crate::smoothstep(1.0, 0.7, t);
        let half = Vec2::splat(DROP_HALF * (1.0 - 0.4 * t));
        let verts = crate::quad(at, half, [1.0, 1.0, 1.0, shown]);
        let tris = [0, 1, 2, 0, 2, 3];
        f.effect(
            BLOOD,
            gfx::Blend::Over,
            true,
            Some(layer - 60.0),
            &verts,
            &tris,
        );
    }
}
