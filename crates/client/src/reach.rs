//! Where a spell reaches, drawn on the ground: over its key how far it goes, and held
//! (`Preferences::hold_aim`) what it does where it is aimed. Shapes are in cells, as `fight.rs`
//! measures them, so whoever's feet are inside one is hit.

use std::f32::consts::TAU;

use glam::{IVec2, Vec2};
use rules::geo::{BODY, edge, line_shoulder};
use tq::cursor::{CursorArt, Frame as CursorFrame};

use crate::gfx::{Frame, Gfx, Soft, Vertex};
use crate::skill::{self, *};
use crate::world::World;

/// Who a spell lands on, in cells from the hero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// The one aimed at, at most this many cells away.
    Target(i32),
    /// The one aimed at, swung behind the hero.
    Hook(i32),
    /// All within this many cells of the hero.
    Around(i32),
    /// All within `radius` cells of a spot up to `reach` cells away.
    Ground { reach: i32, radius: i32 },
    /// The same, round where the hero lands.
    Leap { reach: i32, radius: i32 },
    /// All within `width` cells of a line `length` cells long toward the aim.
    Line { length: f32, width: f32 },
    /// All on the hero's way to the aim, at most this many cells away, and past where it lands.
    Dash(i32),
    /// All within `radius` cells of each of `count` spots in a row toward the aim.
    Waves { count: u32, radius: i32 },
    /// All within `reach` cells and `half` degrees of the way to the aim.
    Fan { reach: i32, half: f32 },
}

impl Shape {
    /// How far from the hero it goes, whichever way it is aimed.
    fn far(self) -> f32 {
        match self {
            Shape::Target(r) | Shape::Hook(r) | Shape::Around(r) | Shape::Dash(r) => edge(r),
            Shape::Ground { reach, .. } | Shape::Leap { reach, .. } | Shape::Fan { reach, .. } => {
                edge(reach)
            }
            Shape::Line { length, .. } => length + BODY,
            Shape::Waves { count, radius } => (radius * 2 * count as i32) as f32 + BODY,
        }
    }

    /// Whether it is for one role, picked under the mouse.
    pub fn picks(self) -> bool {
        matches!(self, Shape::Target(_) | Shape::Hook(_))
    }
}

pub fn shape(id: u32, s: &data::Skill, rank: &data::Rank) -> Option<Shape> {
    use Shape::*;
    if skill::passive(s) {
        return None;
    }
    let (reach, radius) = (rank.distance, rank.range);
    let shape = match s.sort {
        HEAL if matches!(id, HEALING_RAIN | NECTAR) => Around(reach),
        HEAL | STATUS if s.target & 2 != 0 => return None,
        HEAL | STATUS | TRANQUILITY | DISPEL | DISPEL_FLY | ATTACK | SHADE | DASH_HIT
        | STAR_ARROW | CRIPPLING_PALM | BLACKBEARDS_RAGE | SPOOK_SORT => Target(reach),
        MORTAL_DRAG => Hook(reach),
        DRAGON_WHIRL => Leap { reach, radius },
        _ if skill::placed(s) => Ground { reach, radius },
        AREA | VORTEX | WHIRLWIND_KICK | FLURRY | COMPASSION | WARCRY_SORT => Around(radius),
        FAN if s.represent == FAN_ARROWS => Fan { reach, half: 120.0 },
        FAN => Fan {
            reach: radius,
            half: CONE,
        },
        // A wave reaches two cells past its distance.
        WAVE => Fan {
            reach: reach + 2,
            half: WAVE_HALF,
        },
        LINE => Line {
            length: radius.max(4) as f32,
            width: LINE_WIDTH,
        },
        CROSS => Line {
            length: cross_reach(rank) as f32,
            width: radius as f32,
        },
        RADIANT_PALM => Line {
            length: reach.max(4) as f32,
            width: LINE_WIDTH,
        },
        BLADE_TEMPEST => Dash(reach),
        DANCE => Waves {
            count: rank.times.max(1),
            radius,
        },
        _ => return None,
    };
    (shape.far() > BODY).then_some(shape)
}

/// A spell's shape on the ground, `aim`ed when its key is held. Points are in cells.
pub struct View {
    pub shape: Shape,
    pub hero: Vec2,
    pub cell: IVec2,
    pub aim: Option<Vec2>,
    /// The role it would take, for one that picks its target.
    pub target: Option<Vec2>,
}

const RIM_TEX: &str = "reach rim";
const BAND_TEX: &str = "reach band";
const CHEVRON_TEX: &str = "reach chevron";
const CREST_TEX: &str = "reach crest";
/// The Monk's metal aura (`halo_jin_cyc`): a golden seal where an area lands.
const SEAL: &str = "c3/effect/other/halo_jin_cyc/3.dds";
/// The click rings' brass (`CLICK_BRASS`), linear: how far a spell may go.
const BRASS: [f32; 3] = [0.672, 0.381, 0.040];
/// Ember: what it hurts.
const EMBER: [f32; 3] = [0.95, 0.30, 0.03];
/// Pale gold: where it moves someone.
const PALE: [f32; 3] = [0.86, 0.72, 0.38];
/// How much of an edge's texture lies outside and inside its line, in cells.
const EDGE: (f32, f32) = (0.04, 0.63);
/// An edge's ornament repeats this often, in cells.
const TILE: f32 = 0.5;
/// The widest a line's crest gets either side, in cells.
const CREST: f32 = 1.4;
/// Added on the ground, so it is kept dim.
const SEAL_LIGHT: f32 = 0.4;
/// Seconds a seal takes to turn once.
const SEAL_TURN: f64 = 24.0;
/// Between chevrons on a way, in cells, and how fast they go, in cells a second.
const CHEVRONS: (f32, f64) = (1.2, 2.5);

/// Uploads a white texture `w` by `h`: `ink` gives how bright and how solid it is at a point.
fn paint(gfx: &mut Gfx, key: &str, (w, h): (u32, u32), ink: impl Fn(Vec2) -> (f32, f32)) {
    if gfx.has(key) {
        return;
    }
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let at = (Vec2::new(x as f32, y as f32) + 0.5) / Vec2::new(w as f32, h as f32);
            let (light, solid) = ink(at);
            let byte = (light.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8;
            let alpha = (solid.clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels.extend([byte, byte, byte, alpha]);
        }
    }
    gfx.upload(
        key,
        &tq::tex::Rgba {
            width: w,
            height: h,
            pixels,
        },
    );
}

/// `metal` over a dark `shade`: how bright and how solid they are together.
fn over(metal: f32, shade: f32) -> (f32, f32) {
    let solid = metal + shade * (1.0 - metal);
    let light = if solid > 0.0 {
        0.06 + 0.94 * metal / solid
    } else {
        0.0
    };
    (light, solid)
}

/// 1 on a stroke `half` wide either side, fading off over `soft`.
fn stroke(off: f32, half: f32, soft: f32) -> f32 {
    crate::smoothstep(half + soft, half, off.abs())
}

fn ensure_textures(gfx: &mut Gfx) {
    // Down an edge's texture, how far inside its line, in cells.
    let inside = |v: f32| v * (EDGE.0 + EDGE.1) - EDGE.0;
    // Nothing shows past the line: whoever stands on the edge is hit.
    let cut = |d: f32| crate::smoothstep(-0.012, 0.012, d);
    let glow = |d: f32| 0.34 * crate::smoothstep(EDGE.1, 0.0, d).powi(2) * f32::from(d > 0.0);
    paint(gfx, RIM_TEX, (4, 128), |at| {
        let d = inside(at.y);
        let line = stroke(d - 0.035, 0.024, 0.02);
        let (light, solid) = over(line, 0.5 * stroke(d - 0.035, 0.03, 0.07));
        // The light it sheds inward is as bright as the line.
        let glow = 0.5 * glow(d) * (1.0 - solid);
        (
            (light * solid + glow) / (solid + glow).max(1e-3),
            (solid + glow) * cut(d),
        )
    });
    paint(gfx, BAND_TEX, (64, 128), |at| {
        let d = inside(at.y);
        let line = stroke(d - 0.045, 0.034, 0.02);
        let thin = 0.75 * stroke(d - 0.27, 0.010, 0.016);
        // A lozenge between two clouds' tips, twice a cell.
        let x = (at.x - 0.5) * TILE;
        let lozenge = (x.abs() / 0.075 + (d - 0.155).abs() / 0.055 - 1.0) * 0.055;
        let lozenge = 0.9 * crate::smoothstep(0.012, -0.004, lozenge);
        let tip = (x.abs() - TILE / 2.0).abs();
        let bead = 0.7 * crate::smoothstep(0.034, 0.018, Vec2::new(tip, d - 0.155).length());
        let metal = line.max(thin).max(lozenge).max(bead);
        let shade = 0.55 * stroke(d - 0.13, 0.15, 0.08);
        let (light, solid) = over(metal, shade);
        let glow = glow(d) * (1.0 - solid);
        (
            (light * solid + glow) / (solid + glow).max(1e-3),
            (solid + glow) * cut(d),
        )
    });
    paint(gfx, CHEVRON_TEX, (64, 64), |at| {
        let (x, y) = (at.x - 0.5, (at.y - 0.5).abs());
        // Its arms sweep back and thin out to their tips.
        let off = x - (0.26 - 1.05 * y + 0.5 * y * y);
        let half = 0.10 * (1.0 - y / 0.42).max(0.0);
        let arm = f32::from(y < 0.42);
        let metal = stroke(off + half, half, 0.03) * arm;
        over(metal, 0.45 * stroke(off + half, half, 0.10) * arm)
    });
    // A spearhead between two swept blades, its point at the right; `x` runs back from there.
    paint(gfx, CREST_TEX, (256, 256), |at| {
        let (x, y) = ((1.0 - at.x) * 2.0, (at.y * 2.0 - 1.0).abs());
        // The spearhead widens fast and tapers long.
        let half = if x < 0.86 {
            0.23 * ((x - 0.5) / 0.36).max(0.0)
        } else {
            0.23 * (1.0 - (x - 0.86) / 0.60).max(0.0).powf(1.3)
        };
        let on = f32::from(half > 0.0);
        let ridge = 0.55 * stroke(y, 0.006, 0.014) * f32::from(x > 0.62);
        let head = stroke(y, half, 0.02) * on * (1.0 - ridge);
        // The blades run out to the sides, bending back.
        let t = ((y - 0.13) / 0.67).clamp(0.0, 1.0);
        let thick = 0.085 * (4.0 * t * (1.0 - t)).sqrt() * (1.2 - 0.4 * t);
        let (off, out) = (x - (0.72 + 0.35 * y + 0.45 * y * y), f32::from(thick > 0.0));
        let wing = stroke(off, thick, 0.025) * out;
        let dark = stroke(off, thick, 0.10) * out;
        let shade = (stroke(y, half, 0.10) * on).max(dark);
        over(head.max(wing), 0.5 * shade)
    });
}

fn tint(color: [f32; 3], alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], alpha]
}

/// What a figure is drawn with: its colour, how strong its edge is, and its fill at its middle
/// and at its edge.
#[derive(Clone, Copy)]
struct Ink {
    color: [f32; 3],
    edge: f32,
    fill: (f32, f32),
    ornate: bool,
}

/// How far the hero may aim.
const REACH: Ink = Ink {
    color: BRASS,
    edge: 0.85,
    fill: (0.0, 0.05),
    ornate: false,
};
/// Where it hurts.
const HURT: Ink = Ink {
    color: EMBER,
    edge: 1.0,
    fill: (0.05, 0.20),
    ornate: true,
};
/// Where someone comes to stand.
const STAND: Ink = Ink {
    color: PALE,
    edge: 1.0,
    fill: (0.05, 0.22),
    ornate: false,
};

fn circle(middle: Vec2, radius: f32) -> Vec<Vec2> {
    let n = (TAU * radius / TILE).round().max(32.0) as usize;
    (0..n)
        .map(|k| middle + Vec2::from_angle(TAU * k as f32 / n as f32) * radius)
        .collect()
}

/// The points from `a` to `b` a tile apart, `b` left out.
fn straight(a: Vec2, b: Vec2) -> impl Iterator<Item = Vec2> {
    let n = (a.distance(b) / TILE).round().max(1.0);
    (0..n as usize).map(move |k| a.lerp(b, k as f32 / n))
}

/// The points round `middle` from `start` on, `turn` radians on in all, both ends in.
fn arc(middle: Vec2, start: Vec2, turn: f32) -> impl Iterator<Item = Vec2> {
    let n = (start.length() * turn.abs() / TILE).round().max(8.0);
    (0..=n as usize).map(move |k| middle + Vec2::from_angle(turn * k as f32 / n).rotate(start))
}

/// `rules::geo::in_line`'s line: it ends in a point.
fn line(from: Vec2, dir: Vec2, length: f32, width: f32) -> Vec<Vec2> {
    let side = dir.perp() * width;
    let back = from - dir * BODY;
    let shoulder = from + dir * line_shoulder(length, width);
    let tip = from + dir * (length + BODY);
    straight(back - side, shoulder - side)
        .chain(straight(shoulder - side, tip))
        .chain(straight(tip, shoulder + side))
        .chain(straight(shoulder + side, back + side))
        .chain(straight(back + side, back - side))
        .collect()
}

/// `rules::geo::in_fan`'s fan.
fn fan(from: Vec2, dir: Vec2, reach: f32, half: f32) -> Vec<Vec2> {
    let half = half.to_radians();
    let start = Vec2::from_angle(-half).rotate(dir) * reach;
    let end = Vec2::from_angle(half).rotate(dir) * reach;
    straight(from, from + start)
        .chain(arc(from, start, 2.0 * half))
        .chain(straight(from + end, from).skip(1))
        .collect()
}

struct Pen<'a> {
    world: &'a World,
    fills: Vec<Vertex>,
    rims: Vec<Vertex>,
    bands: Vec<Vertex>,
    chevrons: Vec<Vertex>,
    seals: Vec<Vertex>,
    crests: Vec<Vertex>,
}

impl Pen<'_> {
    /// How high the ground of `c` is drawn.
    fn lift(&self, c: Vec2) -> f32 {
        self.world.stacked(c.round().as_ivec2()) as f32
    }

    fn vertex(&self, c: Vec2, lift: f32, uv: [f32; 2], color: [f32; 4]) -> Vertex {
        let at = self.world.point_at(c) - Vec2::Y * lift;
        Vertex {
            pos: [at.x, at.y, 0.0],
            uv,
            color,
        }
    }

    /// A closed figure round `middle`, `shade` making it stronger or weaker by place.
    fn figure(&mut self, middle: Vec2, ring: &[Vec2], ink: Ink, shade: impl Fn(Vec2) -> f32) {
        let lift = self.lift(middle);
        let n = ring.len();
        let area: f32 = (0..n).map(|i| ring[i].perp_dot(ring[(i + 1) % n])).sum();
        let normal = |i: usize| {
            let along = ring[(i + 1) % n] - ring[i];
            along.perp().normalize_or_zero() * area.signum()
        };
        let miter = |i: usize| {
            let (a, b) = (normal((i + n - 1) % n), normal(i));
            let m = (a + b).normalize_or(b);
            m / m.dot(b).max(0.5)
        };
        let shades: Vec<f32> = ring.iter().map(|&c| shade(c)).collect();
        let miters: Vec<Vec2> = (0..n).map(miter).collect();
        let core = [0.5, 0.5];
        let heart = tint(ink.color, ink.fill.0 * shade(middle));
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b) = (ring[i], ring[j]);
            let (sa, sb) = (shades[i], shades[j]);
            let m = self.vertex(middle, lift, core, heart);
            let rim = |s: f32| tint(ink.color, ink.fill.1 * s);
            let fill = [
                m,
                self.vertex(a, lift, core, rim(sa)),
                self.vertex(b, lift, core, rim(sb)),
                m,
            ];
            self.fills.extend(fill);
            let (out, inn) = EDGE;
            let line = |s: f32| tint(ink.color, ink.edge * s);
            let strip = [
                self.vertex(a - miters[i] * out, lift, [0.0, 0.0], line(sa)),
                self.vertex(b - miters[j] * out, lift, [1.0, 0.0], line(sb)),
                self.vertex(b + miters[j] * inn, lift, [1.0, 1.0], line(sb)),
                self.vertex(a + miters[i] * inn, lift, [0.0, 1.0], line(sa)),
            ];
            if ink.ornate {
                self.bands.extend(strip);
            } else {
                self.rims.extend(strip);
            }
        }
    }

    fn disc(&mut self, middle: Vec2, radius: f32, ink: Ink) {
        self.figure(middle, &circle(middle, radius), ink, |_| 1.0);
    }

    /// The ring how far the hero may aim.
    fn reach(&mut self, hero: Vec2, far: f32) {
        self.disc(hero, far, REACH);
    }

    /// An area that hurts, a seal turning in it.
    fn blast(&mut self, middle: Vec2, radius: f32, now: f64) {
        self.disc(middle, radius, HURT);
        let turn = (now / 1000.0 / SEAL_TURN).fract() as f32 * TAU;
        let lift = self.lift(middle);
        let light = [1.0, 1.0, 1.0, SEAL_LIGHT];
        // The seal's own rim stays inside the edge's ornament.
        let s = (radius - 0.3).max(0.5);
        for (x, y, uv) in [
            (-s, -s, [0.0, 0.0]),
            (s, -s, [1.0, 0.0]),
            (s, s, [1.0, 1.0]),
            (-s, s, [0.0, 1.0]),
        ] {
            let at = middle + Vec2::from_angle(turn).rotate(Vec2::new(x, y));
            self.seals.push(self.vertex(at, lift, uv, light));
        }
    }

    /// A line that hurts, stronger toward the crest in its point.
    fn lane(&mut self, hero: Vec2, dir: Vec2, length: f32, width: f32) {
        self.figure(hero, &line(hero, dir, length, width), HURT, |c| {
            0.45 + 0.55 * crate::smoothstep(0.0, 0.6 * length, (c - hero).dot(dir))
        });
        // Clear of the edge's ornament.
        let tip = hero + dir * (length + BODY - 0.35);
        let size = width.min(CREST);
        let (back, side) = (dir * 2.0 * size, dir.perp() * size);
        let (lift, color) = (self.lift(hero), tint(EMBER, 1.0));
        let quad = [
            self.vertex(tip - back - side, lift, [0.0, 0.0], color),
            self.vertex(tip - side, lift, [1.0, 0.0], color),
            self.vertex(tip + side, lift, [1.0, 1.0], color),
            self.vertex(tip - back + side, lift, [0.0, 1.0], color),
        ];
        self.crests.extend(quad);
    }

    /// Chevrons on their way from `a` to `b`.
    fn way(&mut self, a: Vec2, b: Vec2, color: [f32; 3], now: f64) {
        let far = a.distance(b);
        let Some(dir) = (b - a).try_normalize() else {
            return;
        };
        let (gap, speed) = CHEVRONS;
        let first = (now / 1000.0 * speed).rem_euclid(f64::from(gap)) as f32;
        let (along, across) = (dir * 0.42, dir.perp() * 0.42);
        for k in 0..(far / gap).ceil() as usize {
            let d = first + k as f32 * gap;
            let ends = crate::smoothstep(0.2, 1.0, d) * crate::smoothstep(0.3, 1.1, far - d);
            if ends <= 0.0 {
                continue;
            }
            let at = a + dir * d;
            let (lift, color) = (self.lift(at), tint(color, 0.9 * ends));
            let quad = [
                self.vertex(at - along - across, lift, [0.0, 0.0], color),
                self.vertex(at + along - across, lift, [1.0, 0.0], color),
                self.vertex(at + along + across, lift, [1.0, 1.0], color),
                self.vertex(at - along + across, lift, [0.0, 1.0], color),
            ];
            self.chevrons.extend(quad);
        }
    }
}

impl View {
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, world: &World, now: f64) {
        ensure_textures(gfx);
        let mut pen = Pen {
            world,
            fills: Vec::new(),
            rims: Vec::new(),
            bands: Vec::new(),
            chevrons: Vec::new(),
            seals: Vec::new(),
            crests: Vec::new(),
        };
        self.sketch(&mut pen, now);
        f.soft("white", Soft::Over, &pen.fills);
        if gfx.texture_size(SEAL).is_some() {
            f.soft(SEAL, Soft::Light, &pen.seals);
        }
        f.soft(RIM_TEX, Soft::Over, &pen.rims);
        f.soft(BAND_TEX, Soft::Over, &pen.bands);
        f.soft(CHEVRON_TEX, Soft::Over, &pen.chevrons);
        f.soft(CREST_TEX, Soft::Over, &pen.crests);
    }

    fn sketch(&self, pen: &mut Pen, now: f64) {
        let (hero, far) = (self.hero, self.shape.far());
        let Some((aim, dir)) = self
            .aim
            .and_then(|aim| Some((aim, (aim - hero).try_normalize()?)))
        else {
            pen.reach(hero, far);
            return;
        };
        let landing = |reach| {
            let (cell, _) = pen.world.dash(self.cell, hero, aim, reach);
            cell.as_vec2()
        };
        match self.shape {
            Shape::Target(_) => {
                pen.reach(hero, far);
                if let Some(target) = self.target {
                    pen.disc(target, 0.9, HURT);
                }
            }
            Shape::Hook(reach) => {
                pen.reach(hero, far);
                if let Some(target) = self.target {
                    pen.disc(target, 0.9, HURT);
                }
                let from = self.target.unwrap_or(place(hero, aim, reach));
                let back = (self.cell.as_vec2() - from.round()).as_ivec2().as_vec2();
                let world = pen.world;
                let end =
                    rules::geo::walkable_line(self.cell, back, DRAG_PACES, |c| world.walkable(c));
                pen.way(from, end.as_vec2(), PALE, now);
                pen.disc(end.as_vec2(), 0.9, STAND);
            }
            Shape::Around(radius) => pen.blast(hero, edge(radius), now),
            Shape::Ground { reach, radius } => {
                pen.reach(hero, far);
                pen.blast(place(hero, aim, reach), edge(radius), now);
            }
            Shape::Leap { reach, radius } => {
                let end = landing(reach);
                pen.reach(hero, far);
                pen.blast(end, edge(radius), now);
                pen.way(hero, end, PALE, now);
                pen.disc(end, 0.9, STAND);
            }
            Shape::Line { length, width } => {
                pen.lane(hero, dir, length, width);
                pen.way(hero, hero + dir * (length + BODY - 1.6 * width), EMBER, now);
            }
            Shape::Dash(reach) => {
                let end = landing(reach);
                let length = end.distance(hero) + TEMPEST_REACH;
                pen.reach(hero, far);
                pen.lane(hero, dir, length, TEMPEST_WIDTH);
                pen.way(hero, end, PALE, now);
                pen.disc(end, 0.9, STAND);
            }
            Shape::Waves { count, radius } => {
                for wave in 0..count {
                    let middle = dance_wave(hero, aim, wave, radius);
                    pen.blast(middle, edge(radius), now);
                }
            }
            Shape::Fan { reach, half } => {
                pen.figure(hero, &fan(hero, dir, edge(reach), half), HURT, |c| {
                    0.25 + 0.75 * crate::smoothstep(0.0, 0.45, c.distance(hero) / far)
                });
            }
        }
    }
}

/// The mouse while a spell picks its target: a sight, closed and red over one it takes.
pub fn sight(on: bool) -> CursorArt {
    const SIZE: u32 = 40;
    const FINE: u32 = 4;
    let (ring, tick, light) = if on {
        (11.0, 6.0..15.0, [255.0, 96.0, 48.0])
    } else {
        (13.0, 9.0..18.0, [240.0, 196.0, 92.0])
    };
    let middle = SIZE as f32 / 2.0;
    // How far a point is from the sight's strokes, in pixels.
    let off = |at: Vec2| {
        let (r, near) = (at.length(), at.abs().min_element());
        let along = at.abs().max_element();
        let tick = near.max(tick.start - along).max(along - tick.end);
        let gap = if near < 3.0 { f32::MAX } else { 0.0 };
        ((r - ring).abs() + gap).min(tick).min(r - 0.6)
    };
    let image = image::RgbaImage::from_fn(SIZE, SIZE, |x, y| {
        let (mut core, mut solid) = (0.0, 0.0);
        for k in 0..FINE * FINE {
            let sub = Vec2::new((k % FINE) as f32, (k / FINE) as f32) + 0.5;
            let at = Vec2::new(x as f32, y as f32) + sub / FINE as f32 - middle;
            let d = off(at);
            core += f32::from(d <= 0.9);
            solid += f32::from(d <= 2.0);
        }
        let share = if solid > 0.0 { core / solid } else { 0.0 };
        let ink = |c: f32| (18.0 + (c - 18.0) * share).round() as u8;
        let alpha = (solid / (FINE * FINE) as f32 * 255.0).round() as u8;
        image::Rgba([ink(light[0]), ink(light[1]), ink(light[2]), alpha])
    });
    CursorArt::still(CursorFrame {
        image,
        hotspot: [SIZE as u16 / 2; 2],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(key: &str) -> Option<Shape> {
        let s = data::get().skills.get(key).unwrap();
        shape(s.kind, s, &s.ranks[0])
    }

    #[test]
    fn shapes_follow_how_the_server_finds_who_is_hit() {
        use Shape::*;
        assert_eq!(of("fire"), Some(Target(12)));
        assert_eq!(of("mortal_drag"), Some(Hook(6)));
        assert_eq!(of("hercules"), Some(Around(3)));
        assert_eq!(
            of("fire_circle"),
            Some(Ground {
                reach: 7,
                radius: 8
            })
        );
        assert_eq!(
            of("dragon_whirl"),
            Some(Leap {
                reach: 15,
                radius: 3
            })
        );
        assert_eq!(of("blade_tempest"), Some(Dash(14)));
        assert_eq!(
            of("twilight_dance"),
            Some(Waves {
                count: 3,
                radius: 3
            })
        );
        let fast_blade = Line {
            length: 6.0,
            width: LINE_WIDTH,
        };
        assert_eq!(of("fast_blade"), Some(fast_blade));
        let scatter = Fan {
            reach: 15,
            half: 120.0,
        };
        assert_eq!(of("scatter"), Some(scatter));
        for none in ["shield", "spirit_healing", "wide_strike", "tyrant_aura"] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    /// Whether `p` is inside a figure.
    fn inside(ring: &[Vec2], p: Vec2) -> bool {
        (0..ring.len()).fold(false, |odd, i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let crosses =
                (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y);
            odd != crosses
        })
    }

    #[test]
    fn whoever_stands_in_a_figure_is_hit_and_no_one_else() {
        use rules::geo::{MOST, around, in_fan, in_line};
        let hero = Vec2::new(0.2, -0.3);
        for turn in 0..7 {
            let dir = Vec2::from_angle(turn as f32 * 0.9);
            let rings = [
                line(hero, dir, 6.0, LINE_WIDTH),
                line(hero, dir, 7.0, TEMPEST_WIDTH),
                fan(hero, dir, edge(6), 60.0),
                fan(hero, dir, edge(6), 120.0),
                circle(hero, edge(6)),
            ];
            let mut far = 0;
            for k in 0..4000 {
                let p = Vec2::new((k % 80) as f32, (k / 80) as f32 * 1.6) / 4.0 - 10.0;
                let at = || [((), p, p)];
                let hits = [
                    !in_line(at(), hero, dir, 6.0, LINE_WIDTH).is_empty(),
                    !in_line(at(), hero, dir, 7.0, TEMPEST_WIDTH).is_empty(),
                    !in_fan(at(), hero, hero + dir, 6, 60.0).is_empty(),
                    !in_fan(at(), hero, hero + dir, 6, 120.0).is_empty(),
                    !around(at(), hero, 6, MOST, None).is_empty(),
                ];
                for (ring, hit) in rings.iter().zip(hits) {
                    // Within a hair of the edge its chords cut the curve.
                    let n = ring.len();
                    let near = (0..n).any(|i| {
                        let (a, b) = (ring[i], ring[(i + 1) % n]);
                        let t = (p - a).dot(b - a) / (b - a).length_squared().max(1e-6);
                        p.distance(a.lerp(b, t.clamp(0.0, 1.0))) < 0.03
                    });
                    if !near && p.distance(hero) > BODY {
                        assert_eq!(inside(ring, p), hit, "{p} toward {dir}");
                        far += 1;
                    }
                }
            }
            assert!(far > 10_000);
        }
    }
}
