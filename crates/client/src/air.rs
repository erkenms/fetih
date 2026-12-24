//! A map's air (`data::Air`): mist between its back layers and the ground, pollen drifting far
//! behind the ground, around who stands on it and close to the eye, and where the sun stands,
//! whose light the world's finish draws (`gfx::Daylight`). And a sandstorm's gusts and flying
//! grains; its dust is in the world's finish (`gfx::FINISH`).

use std::f32::consts::TAU;

use data::{Air, Glade, Sandstorm};
use glam::{DVec2, IVec2, Quat, Vec2, Vec3};
use tq::tex::Rgba;

use crate::chasm::{self, Slabs};
use crate::gfx::{Camera, Daylight, Frame, Gfx, Soft, Vertex};
use crate::world::World;

const MIST: &str = "air mist";
const MOTE: &str = "air mote";
const BOKEH: &str = "air bokeh";
/// Our own: four leaves across, each ever more out of focus down.
const LEAVES: &str = "art/leaves.png";
/// Our own, as the leaves: two white feathers, a black-tipped one and a kingfisher's.
const FEATHERS: &str = "art/feathers.png";
/// Our own: a stretch of a dragon's side that repeats along it, its head to the right.
const DRAGON: &str = "art/dragon.png";

/// How far past its edges, in cells, a map's air thins out.
const RIM: f32 = 9.0;

/// How far from a glade's middle its light and thick pollen reach, in world pixels.
const GLADE: (f32, f32) = (700.0, 2100.0);

/// What a frame needs to place the air: the view and the time.
pub struct Sky<'a> {
    pub air: &'a Air,
    pub world: &'a World,
    pub min: Vec2,
    pub max: Vec2,
    /// Seconds.
    pub t: f32,
}

impl Sky<'_> {
    fn mid(&self) -> Vec2 {
        (self.min + self.max) / 2.0
    }

    /// Passing clouds: how much sun gets through now.
    fn sunshine(&self) -> f32 {
        let t = self.t;
        0.86 + 0.14 * (0.6 * (t * 0.21).sin() + 0.4 * (t * 0.077 + 1.3).sin()).clamp(-1.0, 1.0)
    }

    /// How much of the air there is at `p`, 0 to 1.
    fn inside(&self, p: Vec2) -> f32 {
        let c = self.world.cell_at(p);
        let off = self.air.within.iter().map(|corners| {
            let [min, max] = corners.map(|c| IVec2::from_array(c).as_vec2());
            (c - c.clamp(min, max)).length()
        });
        1.0 - smooth(0.0, RIM, off.fold(f32::MAX, f32::min))
    }

    /// The glade nearest to the view, and where it is.
    fn glade(&self) -> Option<(&Glade, Vec2)> {
        let at = |g: &Glade| self.world.cell_to_world(IVec2::from_array(g.at));
        self.air.glades.iter().map(|g| (g, at(g))).min_by(|a, b| {
            let far = |p: Vec2| p.distance_squared(self.mid());
            far(a.1).total_cmp(&far(b.1))
        })
    }

    /// The light the back layers give, `on_back` placing a point of their puzzle in the view.
    pub fn daylight(&self, on_back: impl Fn(Vec2) -> Vec2) -> Option<Daylight> {
        let (glade, _) = self.glade()?;
        let amount = self.inside(self.mid());
        (amount > 0.0).then(|| Daylight {
            sun: on_back(Vec2::from_array(glade.sun)),
            strength: self.sunshine(),
            amount,
        })
    }
}

/// Over the back layers, under the ground: mist banks hanging in the glade, the far ones
/// following the view less, and far pollen.
pub fn behind(gfx: &mut Gfx, f: &mut Frame, sky: &Sky) {
    make(gfx);
    let Some((_, glade)) = sky.glade() else {
        return;
    };
    if glade.distance(sky.mid()) > GLADE.1 {
        return;
    }
    const BANKS: u32 = 16;
    let room = Vec2::new(3000.0, 620.0);
    let mut verts = Vec::new();
    for i in 0..BANKS {
        let h = |k| hash(i + 500, k);
        let near = i as f32 / BANKS as f32;
        let follow = 0.45 + 0.45 * near;
        let drift = sky.t * (7.0 + 13.0 * near) + room.x * h(1);
        let local = Vec2::new(drift.rem_euclid(room.x), room.y * h(2)) - room / 2.0;
        let at =
            sky.mid() + (glade - sky.mid()) * follow + local + Vec2::Y * (150.0 + 170.0 * near);
        let size = Vec2::new(900.0 + 700.0 * h(3), 300.0 + 220.0 * h(4));
        let ends = 1.0 - smooth(0.6, 1.0, local.x.abs() / (room.x / 2.0));
        let breath = 0.8 + 0.2 * (sky.t * (0.10 + 0.08 * h(5)) + TAU * h(6)).sin();
        // Sunlit up in the glade, cool and green deep down in it.
        let low = smooth(-0.5, 0.5, local.y / room.y);
        let [r, g, b] = Vec3::new(0.80, 0.90, 0.62)
            .lerp(Vec3::new(0.36, 0.56, 0.42), low)
            .to_array();
        let mut corners = rect(at - size / 2.0, size);
        if h(7) < 0.5 {
            corners = [corners[1], corners[0], corners[3], corners[2]];
        }
        verts.extend(quad(
            corners,
            [r, g, b, (0.16 + 0.16 * low) * ends * breath],
        ));
    }
    f.soft(MIST, Soft::Over, &verts);
    pollen(f, sky, &FAR);
}

/// Over everything in the world: pollen around those who stand in it, and a little of it close
/// to the eye.
pub fn before(f: &mut Frame, sky: &Sky) {
    pollen(f, sky, &AROUND);
    pollen(f, sky, &CLOSE);
}

/// Pollen at one depth.
struct Pollen {
    texture: &'static str,
    /// How far it follows the view.
    follow: f32,
    /// How many to a `ROOM` by a glade, and what part of them drifts elsewhere.
    count: u32,
    elsewhere: f32,
    /// World pixels.
    size: (f32, f32),
    alpha: f32,
}

/// Behind the ground.
const FAR: Pollen = Pollen {
    texture: MOTE,
    follow: 0.6,
    count: 110,
    elsewhere: 0.0,
    size: (6.0, 14.0),
    alpha: 1.0,
};
const AROUND: Pollen = Pollen {
    texture: MOTE,
    follow: 1.0,
    count: 260,
    elsewhere: 0.45,
    size: (7.0, 19.0),
    alpha: 1.0,
};
/// Out of focus.
const CLOSE: Pollen = Pollen {
    texture: BOKEH,
    follow: 1.35,
    count: 18,
    elsewhere: 0.3,
    size: (18.0, 60.0),
    alpha: 0.10,
};
/// What pollen repeats over, in world pixels.
const ROOM: Vec2 = Vec2::new(1700.0, 1100.0);

/// Each mote wanders on a light wind, rising and sinking, and glints as it turns in the light.
fn pollen(f: &mut Frame, sky: &Sky, kind: &Pollen) {
    let t = sky.t;
    let glade = sky.glade().map(|(_, at)| at);
    let from = sky.min - kind.size.1;
    let mut verts = Vec::new();
    for i in 0..kind.count {
        let h = |k| hash(i + (kind.follow * 1e5) as u32, k);
        let wind = Vec2::new(9.0 + 12.0 * h(1), 5.0 * h(2) - 4.0) * kind.follow;
        let wave = |pace: f32, k| (t * pace + TAU * h(k)).sin();
        let wander = Vec2::new(
            wave(0.25 + 0.4 * h(3), 4) * 42.0 + wave(0.9 + 0.7 * h(5), 6) * 9.0,
            wave(0.2 + 0.35 * h(7), 8) * 34.0 + wave(0.8 + 0.6 * h(9), 10) * 8.0,
        );
        let home = Vec2::new(h(11), h(12)) * ROOM + wind * t + wander;
        // Few are large, and those are nearer and slower to glint.
        let large = h(13) * h(13);
        let side = kind.size.0 + (kind.size.1 - kind.size.0) * large;
        let glint = (0.5 + 0.5 * wave(0.7 + 1.9 * h(14) * (1.0 - 0.6 * large), 15)).powi(3);
        let shine = kind.alpha * sky.sunshine() * (0.22 + 0.78 * glint);
        let color = [1.0, 0.68 + 0.16 * h(16), 0.22 + 0.26 * h(17)];
        let mut p = from + (home - from * kind.follow).rem_euclid(ROOM);
        let left = p.x;
        while p.y < sky.max.y + side {
            while p.x < sky.max.x + side {
                let near = glade.map_or(0.0, |g| 1.0 - smooth(GLADE.0, GLADE.1, g.distance(p)));
                let part = kind.elsewhere + (1.0 - kind.elsewhere) * near;
                // The last of those there are come and go softly as the view moves.
                let there = smooth(0.0, 0.12, part - h(18));
                let a = shine * there * sky.inside(p);
                if a > 0.004 {
                    let corners = rect(p - side / 2.0, Vec2::splat(side));
                    verts.extend(quad(corners, tint(color, a)));
                }
                p.x += ROOM.x;
            }
            p = Vec2::new(left, p.y + ROOM.y);
        }
    }
    f.soft(kind.texture, Soft::Light, &verts);
}

/// Which way sandstorms blow, in screen axes.
const WIND: DVec2 = DVec2::new(1.0, 0.2);

/// How hard a sandstorm blows at `t` seconds, 0 to 1: one comes up every few minutes, for about
/// a minute, and dies away again.
pub fn gust(t: f64) -> f32 {
    let t = t as f32;
    smooth(
        0.2,
        0.8,
        0.6 * (t / 25.0).sin() + 0.4 * (t / 16.0 + 1.0).sin(),
    )
}

/// How much of a sandstorm reaches `cell`: little inside a shelter, all of it some way off.
pub fn exposure(storm: &Sandstorm, cell: IVec2) -> f32 {
    let off = storm.shelters.iter().map(|corners| {
        let [min, max] = corners.map(IVec2::from_array);
        (cell - cell.clamp(min, max)).as_vec2().length()
    });
    0.18 + 0.82 * smooth(0.0, 40.0, off.fold(f32::MAX, f32::min))
}

/// What a hero arrives in on a map that has it.
#[derive(Clone, Copy, PartialEq)]
pub enum Gust {
    /// A sandstorm's dust.
    Sand,
    /// Sunlight and leaves.
    Leaves,
    /// High cloud and feathers.
    Feathers,
    /// A dragon's side, from very near.
    Dragon,
    /// The void the ground breaks up over.
    Chasm,
}

/// The gust a hero arrives in: it sweeps over the view left behind, and as it passes on
/// downwind, the new one comes out of it. In a chasm, `chasm.rs` draws both.
pub struct Front {
    pub gust: Gust,
    landed: f64,
    opens: f64,
    /// Where the hero landed, in the world.
    at: Vec2,
    /// How the view left behind is cut up.
    cut: Option<chasm::Cut>,
    rims: chasm::Rims,
    /// Whether the renderer has kept the view left behind.
    pub kept: bool,
}

impl Front {
    pub fn new(gust: Gust, at: Vec2, now: f64) -> Self {
        let mut front = Self {
            gust,
            at,
            cut: None,
            rims: chasm::Rims::default(),
            landed: now,
            opens: now,
            kept: false,
        };
        front.opens += front.gather_ms() + 40.0;
        front
    }

    fn gather_ms(&self) -> f64 {
        match self.gust {
            Gust::Sand => 420.0,
            Gust::Leaves | Gust::Feathers => 480.0,
            Gust::Dragon => 400.0,
            Gust::Chasm => 980.0,
        }
    }

    fn whole_ms(&self) -> f64 {
        match self.gust {
            Gust::Sand => 1500.0,
            Gust::Leaves => 2100.0,
            Gust::Feathers => 2200.0,
            Gust::Dragon => 1350.0,
            Gust::Chasm => 2750.0,
        }
    }

    /// The last leaves and feathers are still falling a while after the view has cleared.
    fn gone_ms(&self) -> f64 {
        match self.gust {
            Gust::Sand | Gust::Chasm | Gust::Dragon => self.whole_ms(),
            Gust::Leaves => 3400.0,
            Gust::Feathers => 4200.0,
        }
    }

    /// Stays shut a little for the map's art to come in; false once it's gone.
    pub fn update(&mut self, now: f64, loading: usize) -> bool {
        if loading > 0 && now < self.landed + 700.0 {
            self.opens = self.opens.max(now);
        }
        now < self.landed + self.gone_ms()
    }

    /// How far it has come over the view, and how far it has passed on, 0 to 1 each.
    pub fn sweep(&self, now: f64) -> [f32; 2] {
        let part = |from: f64, to: f64| ((now - from) / (to - from)).clamp(0.0, 1.0) as f32;
        [
            part(self.landed, self.landed + self.gather_ms()),
            part(self.opens, self.landed + self.whole_ms()),
        ]
    }

    /// The ground in slabs over the void, on a screen `size` px big, for a hero at `hero` in
    /// the world; `hold` as in `chasm::slabs`.
    pub fn slabs(
        &mut self,
        camera: &Camera,
        size: Vec2,
        hero: Vec2,
        hold: bool,
        now: f64,
    ) -> Option<Slabs> {
        if self.gust != Gust::Chasm {
            return None;
        }
        let on_screen = |p: Vec2| (p - camera.origin) * camera.scale;
        let cut = chasm::Cut {
            land: on_screen(self.at),
            // Room for a hero, and few across a view zoomed out.
            unit: (size.y * 0.2).max(150.0 * camera.scale),
        };
        let old = *self.cut.get_or_insert(cut);
        let times = chasm::Times {
            now: now - self.landed,
            opens: self.opens - self.landed,
            whole: self.whole_ms(),
        };
        let hero = on_screen(hero);
        Some(chasm::slabs(
            size,
            old,
            cut,
            hero,
            times,
            hold,
            &mut self.rims,
        ))
    }

    /// Over the finished world, `view` big in the interface's units: what flies by on the wind.
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, view: Vec2, now: f64) {
        let t = ((now - self.landed) / 1000.0) as f32;
        let end = (self.gone_ms() / 1000.0) as f32;
        match self.gust {
            Gust::Sand | Gust::Chasm => {}
            Gust::Leaves => leaves(gfx, f, view, t, end),
            Gust::Feathers => feathers(gfx, f, view, t, end),
            Gust::Dragon => dragon(gfx, f, view, self, now),
        }
    }
}

/// Maple leaves tumble by, the far and the near ones out of focus, each smeared along its way.
fn leaves(gfx: &mut Gfx, f: &mut Frame, view: Vec2, t: f32, end: f32) {
    if gfx.texture_size(LEAVES).is_none() {
        return;
    }
    const COUNT: u32 = 72;
    /// The last few, which come once the wind has dropped.
    const LATE: u32 = 6;
    // How far the wind has blown by `t`, in views' heights: it drops as the view clears.
    let blown = |t: f32| {
        let calm = (t - 1.15).max(0.0);
        2.1 * t.min(1.15) + 2.1 * 0.28 * (1.0 - (-calm / 0.28).exp()) + 0.10 * calm
    };
    let mut verts = Vec::new();
    for i in 0..COUNT {
        let h = |k| hash(i + 9000, k);
        // Drawn from far to near: most a little way off, a few right by the lens.
        let deep = (i as f32 + h(0)) / COUNT as f32;
        let late = i % (COUNT / LATE) == 3 && deep < 0.8;
        let size = view.y * (0.022 + 0.07 * deep + 0.26 * smooth(0.80, 1.0, deep).powi(2));
        let blur = match deep {
            d if d < 0.25 => 1,
            d if d < 0.82 => 0,
            d if d < 0.92 => 1,
            d if d < 0.97 => 2,
            _ => 3,
        };
        // Each is at home, somewhere in the view, at its own time.
        let home = Vec2::new(1.1 * h(1) - 0.05, 1.1 * h(2) - 0.05) * view;
        let at_home = if late {
            1.35 + 0.6 * h(3)
        } else {
            0.10 + 0.85 * h(3)
        };
        let way = LEAF_WIND
            .normalize()
            .rotate(Vec2::from_angle(0.5 * h(4) - 0.25));
        let speed = view.y * (0.55 + 1.1 * deep + 0.35 * h(5));
        let swing = |t: f32| (t * (1.6 + 1.4 * h(6)) + TAU * h(7)).sin();
        let place = |t: f32| {
            home + way * speed * (blown(t) - blown(at_home))
                + Vec2::new(swing(t), 0.35 * swing(t * 1.7)) * size * 0.9
                + Vec2::Y * view.y * 0.11 * (t - at_home).max(0.0)
        };
        let at = place(t);
        if at.cmplt(Vec2::splat(-size * 1.5)).any() || at.cmpgt(view + size * 1.5).any() {
            continue;
        }
        let shown = 1.0 - smooth(end - 0.9 + 0.4 * h(8), end - 0.4 + 0.4 * h(8), t);
        // It turns over as fast as the wind takes it.
        let turned = blown(t) * (1.6 + 1.8 * h(9)) + 0.9 * t;
        let axis = Vec3::new(h(10) - 0.5, h(11) - 0.5, 0.5 * h(12) - 0.25).normalize_or(Vec3::X);
        let turn =
            Quat::from_axis_angle(axis, turned + TAU * h(13)) * Quat::from_rotation_z(TAU * h(14));
        let curl = Vec2::new(0.55 * h(15) - 0.15, 0.6 * h(16) - 0.3);
        let kind = [0, 1, 1, 2, 2, 3][(h(17) * 6.0) as usize] as f32;
        let corner = |u: f32, v: f32| {
            let (x, y) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
            let p = turn * Vec3::new(x, y, curl.x * x * x + curl.y * y * y);
            let n = turn * Vec3::new(-2.0 * curl.x * x, -2.0 * curl.y * y, 1.0).normalize();
            // The side seen is lit by the sun, or it shines through the blade.
            let sun = TO_SUN.normalize().dot(n * n.z.signum());
            let (front, through) = (sun.max(0.0), (-sun).max(0.0));
            let light = 0.34 * Vec3::new(0.80, 0.95, 0.85)
                + 1.05 * front * Vec3::new(1.0, 0.95, 0.82)
                + 1.0 * through * Vec3::new(1.25, 1.05, 0.55)
                + 0.35 * front.powi(12) * Vec3::ONE;
            bent(p, size, [(kind + u) / 4.0, (blur as f32 + v) / 4.0], light)
        };
        // What's far out of focus needs no smear.
        let shutter = if blur < 2 { 0.005 } else { 0.0 };
        let smear = place(t + shutter) - place(t - shutter);
        sheet(&mut verts, 4, at, smear, size * 0.12, 0.985 * shown, corner);
    }
    f.soft(LEAVES, Soft::Over, &verts);
}

/// Feathers whirl up on the wind, then sink, rocking from side to side.
fn feathers(gfx: &mut Gfx, f: &mut Frame, view: Vec2, t: f32, end: f32) {
    if gfx.texture_size(FEATHERS).is_none() {
        return;
    }
    const COUNT: u32 = 96;
    let blown = |t: f32| {
        let calm = (t - 1.05).max(0.0);
        1.9 * t.min(1.05) + 1.9 * 0.34 * (1.0 - (-calm / 0.34).exp())
    };
    let mut verts = Vec::new();
    for i in 0..COUNT {
        let h = |k| hash(i + 11000, k);
        let deep = (i as f32 + h(0)) / COUNT as f32;
        // Every fourth comes late, and is still sinking over the lake at the end.
        let late = i % 4 == 1 && deep < 0.9;
        let size = view.y * (0.032 + 0.07 * deep + 0.30 * smooth(0.82, 1.0, deep).powi(2));
        let blur = match deep {
            d if d < 0.2 => 1,
            d if d < 0.84 => 0,
            d if d < 0.92 => 1,
            d if d < 0.97 => 2,
            _ => 3,
        };
        let home = Vec2::new(1.1 * h(1) - 0.05, 1.05 * h(2) - 0.12) * view;
        let at_home = if late {
            1.3 + 0.7 * h(3)
        } else {
            0.10 + 0.95 * h(3)
        };
        let way = FLIGHT
            .normalize()
            .rotate(Vec2::from_angle(0.7 * h(4) - 0.35));
        let speed = view.y * (0.45 + 0.9 * deep + 0.35 * h(5));
        let pace = 2.3 + 1.3 * h(6);
        let phase = TAU * h(7);
        // Its fall: it slides to a side, slows as it tips up there, and slides back.
        let calm = smooth(0.7, 1.7, t);
        let rock = |t: f32| (t * pace + phase).sin();
        let place = |t: f32| {
            let sway = 0.35 + 0.9 * smooth(0.7, 1.7, t);
            home + way * speed * (blown(t) - blown(at_home))
                + Vec2::new(rock(t), -0.30 * (2.0 * (t * pace + phase)).cos()) * size * sway
                + Vec2::Y * view.y * (0.10 + 0.05 * h(8)) * (t - at_home).max(0.0)
        };
        let at = place(t);
        if at.cmplt(Vec2::splat(-size * 1.5)).any() || at.cmpgt(view + size * 1.5).any() {
            continue;
        }
        let shown = smooth(0.0, 0.3, t - 0.25 * h(19))
            - smooth(end - 1.2 + 0.7 * h(9), end - 0.6 + 0.6 * h(9), t);
        // Whirled over and over by the wind, hardly turning as it sinks.
        let whirl = blown(t) * (0.8 + 1.6 * h(10)) * if h(11) < 0.5 { -1.0 } else { 1.0 };
        let axis = Vec3::new(h(12) - 0.5, h(13) - 0.5, 0.3).normalize();
        let turn = Quat::from_rotation_z(0.55 * calm * rock(t))
            * Quat::from_axis_angle(axis, whirl)
            * Quat::from_rotation_z(TAU * h(14) + 0.25 * t)
            * Quat::from_rotation_x(0.5 * h(15) - 0.25)
            * Quat::from_rotation_y(0.7 * rock(t + 0.4 / pace));
        let curl = Vec2::new(0.9 * h(16) + 0.3, 0.32 * h(17) + 0.10);
        let kind = match h(18) {
            x if x < 0.40 => 0.0,
            x if x < 0.68 => 1.0,
            x if x < 0.84 => 2.0,
            _ => 3.0,
        };
        let corner = |u: f32, v: f32| {
            let (x, y) = (u * 2.0 - 1.0, v * 2.0 - 1.0);
            let p = turn * Vec3::new(x, y, curl.x * x * x + curl.y * y * y);
            let n = turn * Vec3::new(-2.0 * curl.x * x, -2.0 * curl.y * y, 1.0).normalize();
            let sun = LAKE_SUN.normalize().dot(n * n.z.signum());
            let light = Vec3::new(0.50, 0.66, 0.76)
                + 0.62 * sun.max(0.0) * Vec3::new(1.0, 0.93, 0.80)
                + 0.45 * (-sun).max(0.0) * Vec3::new(1.0, 0.88, 0.66);
            bent(p, size, [(kind + u) / 4.0, (blur as f32 + v) / 4.0], light)
        };
        let shutter = if blur < 2 { 0.003 } else { 0.0 };
        let smear = place(t + shutter) - place(t - shutter);
        sheet(&mut verts, 10, at, smear, size * 0.05, 0.97 * shown, corner);
    }
    f.soft(FEATHERS, Soft::Over, &verts);
}

/// A dragon rushes by so near that there's only its side to see: its crest comes up over the view
/// left behind, its hide covers that, and the new one is there under its belly.
fn dragon(gfx: &mut Gfx, f: &mut Frame, view: Vec2, front: &Front, now: f64) {
    if gfx.texture_size(DRAGON).is_none() {
        return;
    }
    make(gfx);
    /// How much of the picture is over its back.
    const CREST: f32 = 0.13;
    /// Across it, from the crest's tips to the belly; its body is -1 to 1.
    const TOP: f32 = 1.0 - 2.0 / (1.0 - CREST);
    const ROWS: usize = 14;
    const COLUMNS: i32 = 12;
    // It flies up to the right.
    let ahead = Vec2::new(0.94, -0.34).normalize();
    let down = ahead.perp();
    let reach = |way: Vec2| view.dot(way.abs()) / 2.0;
    let body = reach(down) * 1.24;
    let tile = body * (1.0 - TOP);
    let middle = (front.landed + front.whole_ms() / 2.0) / 1000.0;

    /// A shutter's worth of moments, laid over each other evenly.
    const MOMENTS: u32 = 14;
    // Its shade on the ground, and it.
    let (mut shade, mut verts) = (Vec::new(), Vec::new());
    for n in 0..MOMENTS {
        let now = now + 4.5 * ((n as f64 + 0.5) / MOMENTS as f64 - 0.5);
        let [come, gone] = front.sweep(now);
        let t = (now / 1000.0 - middle) as f32;
        // Slower while it's all there is to see.
        let flown = view.y * (2.3 * t + 6.0 * t * t * t);
        let far = reach(down) * 1.12 + body * -TOP;
        let across = far * (1.0 - come).powf(1.7) - far * gone.powf(1.7);
        let wide = body * (1.0 - 0.22 * gone * gone);
        let place = |s: f32, y: f32| {
            let wave =
                0.055 * (1.5 * s / view.y - 5.0 * t).sin() + 0.05 * (s / reach(ahead)).powi(2);
            view / 2.0 + ahead * s + down * (across + body * wave + wide * y)
        };
        let strip = |texture: Option<f32>, s: [f32; 2], y: [f32; 2], a: [f32; 2]| {
            let v = y.map(|y| (y - TOP) / (1.0 - TOP));
            let color = |y: f32, a: f32| {
                // Round: brightest where it faces the sun, in its own shade under the belly.
                let lit = 0.50 + 0.72 * smooth(-1.05, -0.45, y)
                    - 0.30 * smooth(-0.2, 0.55, y)
                    - 0.66 * smooth(0.52, 1.0, y).powi(2);
                if texture.is_some() {
                    [lit, lit, lit, a]
                } else {
                    [0.05, 0.06, 0.08, a]
                }
            };
            let u = texture.map_or([0.5; 2], |u| [u, u + 1.0 / COLUMNS as f32]);
            [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(i, j)| {
                let at = place(s[i], y[j]);
                Vertex {
                    pos: [at.x, at.y, 0.0],
                    uv: [u[i], if texture.is_some() { v[j] } else { 0.5 }],
                    color: color(y[j], a[j]),
                }
            })
        };
        let long = tile / COLUMNS as f32;
        let from = ((-reach(ahead) * 1.1 - flown) / long).floor() as i32;
        let to = ((reach(ahead) * 1.1 - flown) / long).ceil() as i32;
        let share = 1.0 / (n + 1) as f32;
        for column in from..to {
            let s = [column, column + 1].map(|c| c as f32 * long + flown);
            let u = column.rem_euclid(COLUMNS) as f32 / COLUMNS as f32;
            for row in 0..ROWS {
                let y = [row, row + 1].map(|r| TOP + (1.0 - TOP) * r as f32 / ROWS as f32);
                verts.extend(strip(Some(u), s, y, [share; 2]));
            }
            if n == MOMENTS / 2 {
                shade.extend(strip(None, s, [0.9, 1.9], [0.8, 0.0]));
                shade.extend(strip(None, s, [-1.7, -0.9], [0.0, 0.35]));
            }
        }
    }
    f.soft(BOKEH, Soft::Over, &shade);
    f.soft(DRAGON, Soft::Over, &verts);
}

/// A corner of something bent in space, `size` big, seen from a little above it.
fn bent(p: Vec3, size: f32, uv: [f32; 2], light: Vec3) -> Vertex {
    let near = size / (1.0 - 0.30 * p.z);
    Vertex {
        pos: [p.x * near, p.y * near, 0.0],
        uv,
        color: tint(light.to_array(), 1.0),
    }
}

/// Adds a sheet of `parts` by `parts` quads, its corners from `corner`, at `at`: in copies up
/// to `step` apart along `smear`, the way it goes while a shutter is open.
fn sheet(
    verts: &mut Vec<Vertex>,
    parts: u32,
    at: Vec2,
    smear: Vec2,
    step: f32,
    alpha: f32,
    corner: impl Fn(f32, f32) -> Vertex,
) {
    let copies = (smear.length() / step.min(1.6)).ceil().clamp(1.0, 24.0);
    let alpha = 1.0 - (1.0 - alpha).powf(1.0 / copies);
    let part = |n: u32| n as f32 / parts as f32;
    let corners: Vec<Vertex> = (0..=parts)
        .flat_map(|y| (0..=parts).map(move |x| (x, y)))
        .map(|(x, y)| corner(part(x), part(y)))
        .collect();
    for n in 0..copies as u32 {
        let at = at + smear * ((n as f32 + 0.5) / copies - 0.5);
        for (y, x) in (0..parts).flat_map(|y| (0..parts).map(move |x| (y, x))) {
            verts.extend(
                [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)].map(|(x, y)| {
                    let mut v = corners[(y * (parts + 1) + x) as usize];
                    v.pos[0] += at.x;
                    v.pos[1] += at.y;
                    v.color[3] = alpha;
                    v
                }),
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Foliage {
    Tree,
    Bare,
    Willow,
    Palm,
    Grass,
    Flower,
}

#[derive(Clone, Copy)]
pub struct Plant {
    pub root: Vec2,
    foliage: Foliage,
}

impl Plant {
    pub fn new(path: &str, (x, y): (i32, i32)) -> Option<Self> {
        use Foliage::*;
        let path = path
            .strip_prefix("data/map/mapobj/")
            .or_else(|| path.strip_prefix("data/map/MapObj/"))?
            .strip_suffix(".dds")?;
        let (kind, n) = path.split_at(path.trim_end_matches(|c: char| c.is_ascii_digit()).len());
        let id = (kind, n.parse::<u32>().ok()?);
        let foliage = match id {
            ("1-canyon/c-city", 17 | 47 | 50) => Tree,
            ("1-canyon/c-city", 14..=16 | 19 | 22) => Bare,
            ("1-canyon/c-city", 23..=25 | 29) => Grass,
            ("1-desert/sand", 1 | 2) => Grass,
            ("1-desert/sand", 4..=6) => Bare,
            ("1-desert/sand", 21..=23) => Palm,
            ("1-island/island", 11 | 12) => Flower,
            ("1-island/island", 1..=16) => Grass,
            ("1-newbie-v/grass/n-grass", _) => Grass,
            ("1-newplain/ne-cover/ne-cov", 13) | ("1-newplain/plain/np", 26..=28) => Willow,
            ("1-newplain/plain/np", 7..=13) => Tree,
            ("1-newplain/plain/np", 16..=19) => Palm,
            ("1-newplain/plain/np", 14 | 20..=25 | 35) => Flower,
            ("1-newplain/plain/np", 2..=6 | 15 | 32..=34) => Grass,
            ("1-plain/plain/tree", 7 | 8) => Bare,
            ("1-plain/plain/tree", _) => Tree,
            ("1-plain/plain/flower", 26 | 27 | 57 | 58 | 61..=64) => return None,
            ("1-plain/plain/flower", _) => Flower,
            ("1-woods/forest", 6..=15) => Tree,
            ("1-woods/forest", 3..=5 | 16) => Flower,
            ("newbie-v/tree/tree/n-tree", 2 | 3) => Bare,
            ("newbie-v/tree/tree/n-tree", _) => Tree,
            ("newbie-v/flower/n-flower" | "newbie-v/frutex/n-frutex", _) => Flower,
            ("plain/plain/cockpit", 15 | 16) | ("plain/plain/flower", 22 | 23 | 73 | 75) => Grass,
            _ => return None,
        };
        // These covers are placed by the top of the flower bed. Their stems end lower down.
        let y = match id {
            ("1-plain/plain/flower", 24) => 69,
            ("1-plain/plain/flower", 25) => 42,
            ("1-plain/plain/flower", 47 | 49) | ("1-newplain/plain/np", 35) => 44,
            ("1-newplain/plain/np", 20) => 70,
            _ => y,
        };
        Some(Self {
            root: Vec2::new(x as f32, y as f32),
            foliage,
        })
    }

    pub fn sway(
        self,
        f: &mut Frame,
        texture: &str,
        pos: Vec2,
        size: Vec2,
        t: f64,
        storm: f32,
    ) -> u32 {
        use Foliage::*;
        let (cols, rows, free, give, rate) = match self.foliage {
            Tree => (7, 6, 0.72, 0.013, 2.2),
            Bare => (3, 5, 0.72, 0.004, 1.9),
            Willow => (8, 6, 0.94, 0.026, 2.5),
            Palm => (6, 6, 0.66, 0.021, 2.8),
            Grass => (4, 4, 0.86, 0.095, 5.8),
            Flower => (3, 3, 0.86, 0.045, 4.2),
        };
        let foot = pos + self.root;
        let seed = hash(foot.x as u32, foot.y as u32) as f64;
        let phase = seed * std::f64::consts::TAU;
        let pressure = breeze(foot, t) + 0.45 * storm;
        let spring = t * rate * (0.88 + 0.24 * seed) + phase;
        let push = 0.68 * pressure + (0.08 + 0.24 * pressure) * spring.sin() as f32;
        let rustle = 0.12 + 0.88 * pressure;
        let (pos, size) = f.snap_rect(pos, size);
        let height = self.root.y.clamp(1.0, size.y);
        let reach = height * give;
        // The last strip holds the painted ground and shadow still, whatever the padding.
        let hinge = height * free;
        f.grid(texture, cols, rows, |x, y| {
            let down = y as f32 / (rows - 1) as f32;
            let at = Vec2::new(
                size.x * x as f32 / cols as f32,
                if y == rows { size.y } else { hinge * down },
            );
            let mut v = Vertex {
                pos: (pos + at).extend(0.0).to_array(),
                uv: (at / size).to_array(),
                color: [1.0; 4],
            };
            if y >= rows - 1 {
                return v;
            }
            let up = 1.0 - down;
            let side = ((at.x - self.root.x) / height).clamp(-0.6, 0.6);
            // A ripple crosses neighbouring branches. The ends catch more wind than the fork.
            let ripple = (spring * 1.83 - (side * 6.0 + up * 2.1) as f64).sin() as f32;
            let flutter = (t * 7.7 + phase - (side * 12.0 - up * 5.0) as f64).sin() as f32;
            let wave = rustle * (0.28 * ripple + 0.12 * flutter);
            let edge = smooth(0.06, 0.44, side.abs());
            let (bend, tip, tilt) = match self.foliage {
                Tree | Bare => (
                    up * up,
                    smooth(0.0, 0.55, up) * (0.35 * up + 0.65 * edge),
                    side,
                ),
                Palm => (up * up, smooth(0.0, 0.5, up) * (0.4 * up + edge), side),
                // Hanging branches bend from the crown down, clear of the trunk.
                Willow => {
                    let strand = edge * down * down;
                    (0.4 * up * up + strand, strand + 0.2 * up, 0.15 * side)
                }
                Grass | Flower => (up * up, up * up * 0.6, 0.25 * side),
            };
            let flick = tip * wave;
            let dx = bend * push + flick;
            let dy = tilt * dx + 0.34 * flick + 0.5 * give * dx * dx;
            v.pos[0] += reach * dx;
            v.pos[1] += reach * dy;
            if !matches!(self.foliage, Bare) {
                v.color[..3].fill(1.0 + 0.16 * flick);
            }
            v
        })
    }
}

/// Two scales of gusts travel together downwind, with smaller eddies crossing the front.
fn breeze(p: Vec2, t: f64) -> f32 {
    let wind = LEAF_WIND.normalize();
    let time = t - p.dot(wind) as f64 / 420.0;
    let noise = |x: f64, salt| {
        let i = x.floor();
        let sample = |j: f64| hash(j as i64 as u32, salt);
        let a = sample(i);
        a + (sample(i + 1.0) - a) * smooth(0.0, 1.0, (x - i) as f32)
    };
    let broad = noise(time / 2.6, 90);
    let fine = noise(time / 0.87 + p.dot(wind.perp()) as f64 / 780.0, 91);
    smooth(0.12, 0.88, 0.62 * broad + 0.38 * fine)
}

/// Which way the wind blows leaves, in screen axes; `canopy` in `gfx::FINISH` too.
const LEAF_WIND: Vec2 = Vec2::new(1.0, 0.34);
/// Which way the wind blows feathers, in screen axes; `heights` in `gfx::FINISH` too.
const FLIGHT: Vec2 = Vec2::new(1.0, -0.42);
/// Where Bird Island's sun stands, as in `heights`: behind the left shoulder, high.
const LAKE_SUN: Vec3 = Vec3::new(-0.45, -0.6, 0.65);
/// Where Phoenix City's painted light comes from: over the left shoulder. Screen axes, and out
/// of the screen.
const TO_SUN: Vec3 = Vec3::new(-0.5, -0.8, 0.12);

/// Over everything in the world: grains streaking by on the wind (`CSand::Show` draws each as a
/// few short lines), the nearer ones larger, faster and moving more as the view does.
/// Mid-screen is kept clear, and none come off water (`dry` tells it from land), as in
/// `gfx::FINISH`.
pub fn sand(
    gfx: &mut Gfx,
    f: &mut Frame,
    (min, max): (Vec2, Vec2),
    t: f64,
    strength: f32,
    dry: impl Fn(Vec2) -> bool,
) {
    if strength <= 0.0 {
        return;
    }
    make(gfx);
    const ROOM: DVec2 = DVec2::new(1500.0, 950.0);
    const GRAINS: u32 = 260;
    let along = WIND.normalize().as_vec2();
    let mut verts = Vec::new();
    for i in 0..(GRAINS as f32 * strength) as u32 {
        let h = |k| hash(i + 7000, k);
        // Few are near.
        let near = h(1).powi(3);
        let speed = 400.0 + 200.0 * h(2) + 500.0 * near;
        let bob = (t * (1.5 + 2.5 * h(3)) as f64 + std::f64::consts::TAU * h(4) as f64).sin()
            * (6.0 + 16.0 * h(5)) as f64;
        let at = DVec2::new(h(6) as f64, h(7) as f64) * ROOM
            + WIND * (speed as f64 * t)
            + DVec2::Y * bob
            - min.as_dvec2() * (1.0 + 0.6 * near) as f64;
        let first = min + at.rem_euclid(ROOM).as_vec2() - ROOM.as_vec2() * 0.1;
        let half = along * (3.5 + 7.0 * h(8) + 34.0 * near);
        let side = along.perp() * (1.5 + 0.8 * h(9) + 3.0 * near);
        let alpha = (0.2 + 0.8 * h(10) * h(10)) * (1.0 - 0.45 * near) * strength * 0.7;
        let color = tint([1.0, 0.76 + 0.16 * h(11), 0.42 + 0.24 * h(12)], alpha);
        let mut y = first.y;
        while y < max.y + 60.0 {
            let mut x = first.x;
            while x < max.x + 60.0 {
                let p = Vec2::new(x, y);
                x += ROOM.x as f32;
                let edge = smooth(0.35, 1.15, ((p - min) / (max - min) * 2.0 - 1.0).length());
                if edge <= 0.0 {
                    continue;
                }
                if !dry(p) {
                    continue;
                }
                let land = (0..10)
                    .filter(|&i| dry(p - along * 150.0 * i as f32))
                    .count();
                let carried = smooth(0.2, 1.0, land as f32 / 10.0);
                let color = tint([color[0], color[1], color[2]], color[3] * edge * carried);
                let corners = [
                    p - half - side,
                    p + half - side,
                    p + half + side,
                    p - half + side,
                ];
                verts.extend(quad(corners, color));
            }
            y += ROOM.y as f32;
        }
    }
    f.soft(MOTE, Soft::Over, &verts);
}

/// A tile's quad at `corners`, showing `uv` (u0, v0, u1, v1).
pub fn tile_quad(corners: [Vec2; 4], uv: [f32; 4], color: [f32; 4]) -> [Vertex; 4] {
    let uvs = [
        [uv[0], uv[1]],
        [uv[2], uv[1]],
        [uv[2], uv[3]],
        [uv[0], uv[3]],
    ];
    std::array::from_fn(|i| Vertex {
        pos: [corners[i].x, corners[i].y, 0.0],
        uv: uvs[i],
        color,
    })
}

/// A quad's corners showing the whole texture.
pub fn quad(corners: [Vec2; 4], color: [f32; 4]) -> [Vertex; 4] {
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    std::array::from_fn(|i| Vertex {
        pos: [corners[i].x, corners[i].y, 0.0],
        uv: uvs[i],
        color,
    })
}

pub fn rect(at: Vec2, size: Vec2) -> [Vec2; 4] {
    [at, at + Vec2::X * size.x, at + size, at + Vec2::Y * size.y]
}

fn tint(c: [f32; 3], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A steady random number in `0..1` for `(i, k)`.
pub fn hash(i: u32, k: u32) -> f32 {
    let mut x = i.wrapping_mul(0x9E37_79B9) ^ k.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    x as f32 / u32::MAX as f32
}

fn make(gfx: &mut Gfx) {
    if gfx.has(MOTE) {
        return;
    }
    gfx.upload(
        MOTE,
        &paint(32, 32, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            let glow = 0.34 * (1.0 - smooth(0.0, 1.0, r)).powi(2);
            [1.0, 1.0, 1.0, (-(r * 3.6).powi(2)).exp() + glow]
        }),
    );
    // A small light out of focus.
    gfx.upload(
        BOKEH,
        &paint(64, 64, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            [1.0, 1.0, 1.0, 1.0 - smooth(0.25, 1.0, r)]
        }),
    );
    gfx.upload(
        MIST,
        &paint(256, 128, |u, v| {
            let p = Vec2::new(u, v);
            let q = p * Vec2::new(4.0, 2.6);
            let warp = Vec2::new(puffs(q + 7.3), puffs(q + 31.7)) - 0.5;
            let r = ((p - 0.5) * 2.0).length();
            let wisps = smooth(0.28, 0.78, puffs(q + warp * 1.6));
            [1.0, 1.0, 1.0, wisps * (1.0 - smooth(0.25, 1.0, r))]
        }),
    );
}

/// Smooth noise in five octaves, around 0.5.
fn puffs(p: Vec2) -> f32 {
    let value = |p: Vec2| {
        let (cell, part) = (p.floor(), p - p.floor());
        let at = |x: f32, y: f32| {
            let c = (cell + Vec2::new(x, y)).as_ivec2();
            hash((c.x + 1000) as u32, (c.y + 1000) as u32)
        };
        let ease = part * part * (3.0 - 2.0 * part);
        let row = |y| at(0.0, y) + (at(1.0, y) - at(0.0, y)) * ease.x;
        row(0.0) + (row(1.0) - row(0.0)) * ease.y
    };
    (0..5)
        .map(|n| value(p * (1 << n) as f32 + 17.0 * n as f32) * 0.5f32.powi(n + 1))
        .sum::<f32>()
        / 0.96875
}

fn paint(w: u32, h: u32, at: impl Fn(f32, f32) -> [f32; 4]) -> Rgba {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = at((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            pixels.extend(c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
    Rgba {
        width: w,
        height: h,
        pixels,
    }
}
