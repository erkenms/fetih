//! A map's air (`data::Air`): over its back layers, haze, light streaming from the art's bright
//! gaps and the ground's shadow, so the ground stands off them; pollen drifting in glades, far
//! behind the ground and around who stands on it. And a sandstorm's gusts and flying grains; its
//! dust is in the world's finish (`gfx::FINISH`).

use data::{Air, Sandstorm};
use glam::{DVec2, IVec2, Quat, Vec2, Vec3};
use tq::tex::Rgba;

use crate::chasm::{self, Slabs};
use crate::gfx::{Camera, Frame, Gfx, Soft, Vertex};

const HAZE: &str = "air haze";
const MOTE: &str = "air mote";
const DUSK: &str = "air dusk";
/// Our own: four leaves across, each ever more out of focus down.
const LEAVES: &str = "art/leaves.png";
/// Our own, as the leaves: two white feathers, a black-tipped one and a kingfisher's.
const FEATHERS: &str = "art/feathers.png";

/// What light streaming from the art takes on: its own colour, a little warmer.
const LIGHT: [f32; 3] = [1.0, 0.96, 0.86];

/// A ground tile or back tile as drawn: texture, top-left, size, uv.
pub type Tile<'a> = (&'a str, Vec2, Vec2, [f32; 4]);

/// A depth: how far it follows the view, and how large it draws the glade.
#[derive(Clone, Copy)]
struct Depth {
    follow: f32,
    scale: f32,
}

const FAR: Depth = Depth {
    follow: 0.55,
    scale: 1.4,
};
const GROUND: Depth = Depth {
    follow: 1.0,
    scale: 1.0,
};

/// What a frame needs to place the air: the view and the time.
pub struct Sky<'a> {
    pub air: &'a Air,
    pub glades: Vec<Vec2>,
    pub min: Vec2,
    pub max: Vec2,
    /// Seconds.
    pub t: f32,
}

impl Sky<'_> {
    fn mid(&self) -> Vec2 {
        (self.min + self.max) / 2.0
    }

    /// Where a glade at `at` sits at `depth`.
    fn place(&self, at: Vec2, depth: Depth) -> Vec2 {
        self.mid() + (at - self.mid()) * depth.follow
    }

    /// Passing clouds: how much sun gets through now.
    fn sunshine(&self) -> f32 {
        let t = self.t;
        0.75 + 0.25 * (0.6 * (t * 0.21).sin() + 0.4 * (t * 0.077 + 1.3).sin()).clamp(-1.0, 1.0)
    }

    fn down(&self) -> Vec2 {
        Vec2::from_array(self.air.sun).normalize_or(Vec2::Y)
    }
}

/// Over the back layers, under the ground: haze, then light streaming from the back tiles'
/// bright parts away from `sun`, a point far up the light, then far pollen.
pub fn behind(gfx: &mut Gfx, f: &mut Frame, sky: &Sky, backs: &[Tile], sun: Vec2) {
    make(gfx);
    f.soft(
        HAZE,
        Soft::Over,
        &quad(rect(sky.min, sky.max - sky.min), sky.air.haze),
    );
    // The point sways a little, so the light shifts as leaves move in the wind.
    let sun = sun + sky.down().perp() * 260.0 * (sky.t * 0.05).sin() * (sky.t * 0.031 + 1.0).sin();
    // Each copy a little longer than the last, about 22 px apart at the view's middle, so
    // they blend into one streak.
    const COPIES: u32 = 16;
    let step = 22.0 / sun.distance(sky.mid()).max(1.0);
    let mut verts = Vec::with_capacity((COPIES as usize + 4) * 4);
    for &(path, at, size, uv) in backs {
        verts.clear();
        // A few copies up the light too, so streaks start softly at what lights them.
        for k in -3..=COPIES as i32 {
            let stretch = 1.0 + step * k as f32;
            let fade =
                1.0 - k.unsigned_abs() as f32 / (COPIES + 1) as f32 - 0.15 * (k < 0) as u8 as f32;
            let color = tint(LIGHT, 5.0 * fade * fade * sky.sunshine() / COPIES as f32);
            let corners = rect(sun + (at - sun) * stretch, size * stretch);
            verts.extend(tile_quad(corners, uv, color));
        }
        f.soft(path, Soft::Rays, &verts);
    }
    for &glade in &sky.glades {
        motes(f, sky, glade, FAR, 90, (4.0, 8.0), 0.8);
    }
}

/// The ground's soft shadow on the back layers, a sunflower spiral of blurred copies of each
/// ground tile around where the sun casts it. Drawn before the tiles, so only its edges show.
/// Each tile's mips end at its edge, so a copy steps where tiles meet; spread over the copies,
/// those steps fade out.
pub fn shade(f: &mut Frame, air: &Air, tiles: &[Tile]) {
    if air.shade <= 0.0 {
        return;
    }
    let cast = Vec2::from_array(air.sun).normalize_or(Vec2::Y) * 40.0;
    const TAPS: usize = 12;
    let a = 1.0 - (1.0 - air.shade).powf(1.0 / TAPS as f32);
    let mut verts = Vec::with_capacity(TAPS * 4);
    for &(path, at, size, uv) in tiles {
        verts.clear();
        for i in 0..TAPS {
            let tap =
                Vec2::from_angle(i as f32 * 2.4) * 150.0 * ((i as f32 + 0.5) / TAPS as f32).sqrt();
            verts.extend(tile_quad(
                rect(at + cast + tap, size),
                uv,
                [3.0, 0.0, 0.0, a],
            ));
        }
        f.soft(path, Soft::Shadow, &verts);
    }
}

/// Over everything in the world: pollen around who stands in a glade, and the edges of the view
/// darkened near one.
pub fn before(f: &mut Frame, sky: &Sky) {
    let mut near = 0.0f32;
    for &glade in &sky.glades {
        motes(f, sky, glade, GROUND, 120, (5.0, 11.0), 1.0);
        near = near.max(1.0 - smooth(900.0, 2400.0, glade.distance(sky.mid())));
    }
    if near > 0.0 {
        let corners = rect(sky.min, sky.max - sky.min);
        f.soft(
            DUSK,
            Soft::Over,
            &quad(corners, [0.0, 0.0, 0.0, 0.35 * near]),
        );
    }
}

/// Pollen at `depth`: each mote wanders on the wind through a box around the glade, wrapping,
/// faint at the box's edges and twinkling as it turns in the light.
fn motes(
    f: &mut Frame,
    sky: &Sky,
    glade: Vec2,
    depth: Depth,
    count: u32,
    size: (f32, f32),
    alpha: f32,
) {
    let t = sky.t;
    let room = Vec2::new(2200.0, 1500.0);
    let at = sky.place(glade, depth);
    let seed = (depth.follow * 100.0) as u32;
    let mut verts = Vec::new();
    for i in 0..count {
        let h = |k| hash(i + seed * 1000, k);
        let wind = Vec2::new(14.0 + 10.0 * h(1), -8.0 - 10.0 * h(2));
        let wander = Vec2::new(
            (t * (0.3 + 0.5 * h(3)) + 6.28 * h(4)).sin() * 46.0,
            (t * (0.22 + 0.4 * h(5)) + 6.28 * h(6)).sin() * 30.0,
        );
        let base = Vec2::new(h(7), h(8)) * room;
        let local = (base + wind * t + wander).rem_euclid(room) - room / 2.0;
        let edge = 1.0 - smooth(0.5, 1.0, (local / (room / 2.0)).length());
        let twinkle = (t * (1.1 + 2.2 * h(9)) + 6.28 * h(10)).sin() * 0.5 + 0.5;
        let a = alpha * edge * (0.25 + 0.75 * twinkle * twinkle) * sky.sunshine();
        if a < 0.004 {
            continue;
        }
        let side = size.0 + (size.1 - size.0) * h(11);
        let p = at + local * depth.scale - Vec2::splat(side / 2.0);
        let color = tint([1.0, 0.85 + 0.1 * h(12), 0.55 + 0.25 * h(13)], a);
        verts.extend(quad(rect(p, Vec2::splat(side)), color));
    }
    f.soft(MOTE, Soft::Light, &verts);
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
            Gust::Chasm => 980.0,
        }
    }

    fn whole_ms(&self) -> f64 {
        match self.gust {
            Gust::Sand => 1500.0,
            Gust::Leaves => 2100.0,
            Gust::Feathers => 2200.0,
            Gust::Chasm => 2750.0,
        }
    }

    /// The last leaves and feathers are still falling a while after the view has cleared.
    fn gone_ms(&self) -> f64 {
        match self.gust {
            Gust::Sand | Gust::Chasm => self.whole_ms(),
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
        let swing = |t: f32| (t * (1.6 + 1.4 * h(6)) + 6.28 * h(7)).sin();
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
        let turn = Quat::from_axis_angle(axis, turned + 6.28 * h(13))
            * Quat::from_rotation_z(6.28 * h(14));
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
        let phase = 6.28 * h(7);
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
            * Quat::from_rotation_z(6.28 * h(14) + 0.25 * t)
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
        let bob =
            (t * (1.5 + 2.5 * h(3)) as f64 + 6.28 * h(4) as f64).sin() * (6.0 + 16.0 * h(5)) as f64;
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
    if gfx.has(HAZE) {
        return;
    }
    // Thicker low down, where the view looks deepest into the wood.
    gfx.upload(
        HAZE,
        &paint(4, 256, |_, v| {
            [1.0, 1.0, 1.0, (0.45 + 0.9 * v.powf(1.6)).min(1.0)]
        }),
    );
    gfx.upload(
        MOTE,
        &paint(32, 32, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            [
                1.0,
                1.0,
                1.0,
                (-(r * 2.6).powi(2)).exp() + 0.25 * (-(r * 1.2).powi(2)).exp(),
            ]
        }),
    );
    gfx.upload(
        DUSK,
        &paint(128, 128, |u, v| {
            let r = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
            [0.0, 0.0, 0.0, smooth(0.55, 1.45, r)]
        }),
    );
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
