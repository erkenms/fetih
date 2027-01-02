//! Where a spell reaches, drawn on the ground: over its key how far it goes, and held
//! (`Preferences::hold_aim`) what it does where it is aimed. Shapes are in cells, as `fight.rs`
//! measures them, so whoever's feet are inside one is hit.

use std::f32::consts::TAU;
use std::sync::LazyLock;

use glam::{IVec2, Vec2};
use rules::geo::{self, BODY, edge, line_shoulder};
use tq::cursor::{CursorArt, Frame as CursorFrame};

use crate::gfx::{Frame, Gfx, Levels, Soft, Vertex};
use crate::skill::{self, *};
use crate::world::World;

/// Who a spell lands on, in cells from the hero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// The one aimed at, at most this many cells away.
    Target(i32),
    /// The first on a line this many cells long toward the aim, swung behind the hero.
    Hook(i32),
    /// All within this many cells of the hero.
    Around(i32),
    /// Who steps on a spot up to `reach` cells away.
    Trap(i32),
    /// All within `radius` cells of a spot up to `reach` cells away.
    Ground { reach: i32, radius: i32 },
    /// The same, round where the hero lands.
    Leap { reach: i32, radius: i32 },
    /// All within `width` cells of a line `length` cells long toward the aim.
    Line { length: f32, width: f32 },
    /// All on the hero's way to the aim, at most this many cells away, and past where it lands.
    Dash(i32),
    /// The same way, but it burns all within `radius` cells of where the hero was.
    Burn { reach: i32, radius: i32 },
    /// The wall it raises across the way to the aim.
    Wall,
    /// All that so many of Twilight Dance's cuts touch, in a row toward the aim.
    Waves(u32),
    /// All within `reach` cells and `half` degrees of the way to the aim.
    Fan { reach: i32, half: f32 },
    /// All the knives thrown toward the aim touch, each on its own way this many cells long.
    Knives(i32),
    /// A wall across the aim, up to `reach` away and `half` to either side.
    Across { reach: i32, half: i32 },
}

impl Shape {
    /// How far from the hero it goes, whichever way it is aimed.
    fn far(self) -> f32 {
        match self {
            Shape::Target(r)
            | Shape::Hook(r)
            | Shape::Around(r)
            | Shape::Dash(r)
            | Shape::Knives(r)
            | Shape::Trap(r) => edge(r),
            Shape::Ground { reach, .. }
            | Shape::Leap { reach, .. }
            | Shape::Burn { reach, .. }
            | Shape::Across { reach, .. }
            | Shape::Fan { reach, .. } => edge(reach),
            Shape::Wall => WALL_AHEAD + BODY,
            Shape::Line { length, .. } => length + BODY,
            Shape::Waves(count) => dance_far(count),
        }
    }

    /// Whether it is for one role, picked under the mouse.
    pub fn picks(self) -> bool {
        matches!(self, Shape::Target(_))
    }
}

pub fn shape(s: &data::Skill, rank: &data::Rank) -> Option<Shape> {
    use Shape::*;
    if skill::passive(s) {
        return None;
    }
    let (reach, radius) = (rank.distance, rank.range);
    let shape = match s.sort {
        HEAL | STATUS if s.target & 2 != 0 => Around(radius),
        STATUS if s.kind == CHALLENGE => Around(reach),
        HEAL | STATUS | ATTACK | DASH_HIT | STAR_ARROW | CRIPPLING_PALM | BLACKBEARDS_RAGE
        | SHADE | SPOOK_SORT | LEAP_KICK | SKIP => Target(reach),
        MORTAL_DRAG => Hook(reach),
        REAP => Around(reach),
        DRAGON_WHIRL => Leap { reach, radius },
        SET if s.kind == FIRE_WALL => Across {
            reach,
            half: radius,
        },
        SET if s.kind == SNARE => Trap(reach),
        _ if skill::placed(s) => Ground { reach, radius },
        AREA | VORTEX | WHIRLWIND_KICK | FLURRY | WARCRY_SORT => Around(radius),
        FAN if s.represent == FAN_ARROWS => Fan { reach, half: 120.0 },
        FAN => Fan {
            reach: radius,
            half: CONE,
        },
        WAVE => Knives(reach),
        LINE => Line {
            length: radius.max(4) as f32,
            width: LINE_WIDTH,
        },
        CROSS => Line {
            length: cross_reach(reach) as f32,
            width: radius as f32,
        },
        RADIANT_PALM => Line {
            length: reach as f32,
            width: LINE_WIDTH,
        },
        STEP if s.kind == FLAME_STEP => Burn { reach, radius },
        BLADE_TEMPEST | STEP => Dash(reach),
        WALL => Wall,
        OWN if reach > 0 => Around(reach),
        DANCE => Waves(rank.times.max(1)),
        SKILL_SHOT => Line {
            length: reach as f32,
            width: SHOT_WIDTH,
        },
        _ => return None,
    };
    (shape.far() > BODY).then_some(shape)
}

/// A spell's shape on the ground, `aim`ed when its key is held. Points are in cells.
pub struct View {
    pub shape: Shape,
    pub sort: u32,
    pub foes: Vec<Vec2>,
    /// Those of them nothing moves.
    pub rooted: Vec<Vec2>,
    pub hero: Vec2,
    pub aim: Option<Vec2>,
    /// The role it would take, for one that picks its target.
    pub target: Option<Vec2>,
    /// Whether it could be cast now; else it is drawn faint.
    pub ready: bool,
    /// Whether the hero stays mounted on this cast (skips StarArrow's hop).
    pub mounted: bool,
    /// Caps targets highlighted in a fan to the available arrow stack.
    pub max_hits: Option<usize>,
    /// When it came up.
    pub since: f64,
}

/// A trap, a keg or a wall that stands on the ground, in cells.
pub struct Standing {
    pub at: Vec2,
    /// How far from it whoever comes near is hit, in cells; a wall has none.
    pub radius: Option<f32>,
    /// Where a wall faces, or how far from `at` the water of a wave goes on.
    pub toward: Vec2,
    /// The hero's own or a teammate's.
    pub ours: bool,
    /// The circle of a monster within which nothing hurts the others.
    pub ward: bool,
    pub keg: Option<u32>,
    /// How much of its time is left, where the hero knows.
    pub left: f32,
    /// From 0, hidden, to 1.
    pub seen: f32,
}

const LINE_TEX: &str = "reach line";
const GLOW_TEX: &str = "reach glow";
const FLOW_TEX: &str = "reach flow";
const KNIFE_TEX: &str = "reach knife";
const KNIFE_SHADE_TEX: &str = "reach knife shade";
/// How long a knife's head is, and how far its textures go past its tip and to either side of its
/// middle, in cells.
const HEAD: f32 = 3.0;
const PAST: f32 = 0.4;
const ASIDE: f32 = 0.8;

/// The colours of a figure's light, linear: its line, the glow the line sheds, and its fill.
#[derive(Clone, Copy)]
struct Tone {
    line: [f32; 3],
    glow: [f32; 3],
}

/// What the hero's spell covers.
const ICE: Tone = Tone {
    line: [0.20, 0.90, 0.84],
    glow: [0.0, 0.42, 0.46],
};
/// Where it moves someone.
const GOLD: Tone = Tone {
    line: [1.0, 0.86, 0.48],
    glow: [0.85, 0.42, 0.05],
};
/// Whom it takes.
const RED: Tone = Tone {
    line: [1.0, 0.52, 0.36],
    glow: [0.90, 0.07, 0.02],
};
/// Under what is bright, so it shows on pale ground too.
const SHADOW: [f32; 3] = [0.0, 0.015, 0.025];
/// How much of a line's texture lies outside and inside a figure's edge, in cells.
const STROKE: (f32, f32) = (0.16, 0.24);
/// A figure's corners and curves are cut this fine, in cells.
const TILE: f32 = 0.5;
/// Between the waves of light down a line, in cells, and how fast they go, in cells a second.
const FLOW: (f32, f64) = (2.4, 4.0);
/// Seconds the light on a circle takes to go round.
const TURN: f64 = 6.0;
/// The farthest a line's glow goes in from it, in cells.
const BAND: f32 = 1.6;
/// Milliseconds a figure takes to open.
const OPEN: f64 = 140.0;

/// A white texture `w` by `h`, as solid as `ink` says at each point.
fn paint(key: &'static str, (w, h): (u32, u32), ink: impl Fn(Vec2) -> f32) -> Painted {
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let at = (Vec2::new(x as f32, y as f32) + 0.5) / Vec2::new(w as f32, h as f32);
            let alpha = (ink(at).clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels.extend([255, 255, 255, alpha]);
        }
    }
    let picture = tq::tex::Rgba {
        width: w,
        height: h,
        pixels,
    };
    (key, Levels::rgba(&picture))
}

type Painted = (&'static str, Levels);

/// The pictures of all that is drawn on the ground, painted once.
pub static PAINTED: LazyLock<Vec<Painted>> = LazyLock::new(|| {
    // Down its texture a line is sharp, its middle just inside the edge.
    let line = paint(LINE_TEX, (4, 128), |at| {
        let d = at.y * (STROKE.0 + STROKE.1) - STROKE.0 - 0.03;
        let halo = 0.30 * (-(d / 0.07).powi(2)).exp();
        crate::smoothstep(0.045, 0.018, d.abs()).max(halo)
    });
    let glow = paint(GLOW_TEX, (4, 128), |at| (1.0 - at.y).powf(2.4));
    // A wave: a soft arrowhead, sharp in front, its light trailing off behind and to its sides.
    let flow = paint(FLOW_TEX, (128, 128), |at| {
        let y = (at.y * 2.0 - 1.0).abs();
        let behind = 0.97 - 0.46 * y - at.x;
        let front = crate::smoothstep(-0.02, 0.02, behind);
        let trail = (1.0 - behind.max(0.0) / 0.5).max(0.0);
        front * (0.45 * trail * trail + 0.55 * trail.powi(12)) * (1.0 - y.powi(3))
    });
    let Some((_, far, width)) = knife_lanes().next() else {
        return vec![line, glow, flow];
    };
    // A sliver widening from the hero to its head: how far along it a point is, and how far
    // inside its edge.
    let sliver = |at: Vec2| {
        let along = at.x * (far + PAST);
        let neck = far - HEAD;
        let half = if along < neck {
            0.05 + (width * 0.85 - 0.05) * along / neck
        } else {
            width * 0.85 * (far - along) / HEAD
        };
        (along, half - (at.y * 2.0 - 1.0).abs() * ASIDE)
    };
    let dawn = |along: f32| crate::smoothstep(0.8, 5.0, along) * (0.5 + 0.5 * along / far);
    let knife = paint(KNIFE_TEX, (2048, 128), |at| {
        let (along, d) = sliver(at);
        let edge = crate::smoothstep(0.042, 0.014, (d - 0.03).abs());
        let halo = 0.28 * (-(d / 0.13).powi(2)).exp();
        let head = crate::smoothstep(far - HEAD * 1.3, far - HEAD * 0.3, along);
        let inside = crate::smoothstep(0.0, 0.05, d) * (0.08 + 0.8 * head);
        edge.max(halo).max(inside) * dawn(along)
    });
    let shade = paint(KNIFE_SHADE_TEX, (1024, 64), |at| {
        let (along, d) = sliver(at);
        0.6 * (-(d.min(0.0) / 0.2).powi(2)).exp() * dawn(along)
    });
    vec![line, glow, flow, knife, shade]
});

fn ensure_textures(gfx: &mut Gfx) {
    if !gfx.has(LINE_TEX) {
        for (key, levels) in &*PAINTED {
            gfx.upload_levels(key, levels);
        }
    }
}

fn tint(color: [f32; 3], alpha: f32) -> [f32; 4] {
    [color[0], color[1], color[2], alpha]
}

/// What a figure is drawn with: how strong its line is, its glow and how much of the way to its
/// middle that goes, and its fill at its middle and its edge.
#[derive(Clone, Copy)]
struct Ink {
    tone: Tone,
    line: f32,
    glow: (f32, f32),
    fill: (f32, f32),
}

/// How far the hero may aim.
const REACH: Ink = Ink {
    tone: ICE,
    line: 0.5,
    glow: (0.16, 0.1),
    fill: (0.0, 0.0),
};
/// What it covers.
const COVER: Ink = Ink {
    tone: ICE,
    line: 1.0,
    glow: (0.45, 0.4),
    fill: (0.04, 0.12),
};
/// A role's feet.
const FEET: Ink = Ink {
    tone: RED,
    line: 1.0,
    glow: (0.8, 0.7),
    fill: (0.16, 0.24),
};

/// Where someone comes to stand.
const LAND: Ink = Ink { tone: GOLD, ..FEET };
/// The feet of the one the hero attacks.
const MARK: Ink = Ink {
    tone: RED,
    line: 1.0,
    glow: (0.6, 0.45),
    fill: (0.0, 0.0),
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
    now: f64,
    /// How far the figures have opened, 0 to 1.
    open: f32,
    strength: f32,
    fills: Vec<Vertex>,
    glows: Vec<Vertex>,
    flows: Vec<Vertex>,
    shades: Vec<Vertex>,
    lines: Vec<Vertex>,
    knives: Vec<Vertex>,
}

impl<'a> Pen<'a> {
    /// One for figures that began to open at `since`.
    fn new(gfx: &mut Gfx, world: &'a World, since: f64, now: f64) -> Self {
        ensure_textures(gfx);
        let t = ((now - since) / OPEN).clamp(0.0, 1.0) as f32;
        Self {
            world,
            now,
            open: 1.0 - (1.0 - t).powi(3),
            strength: 1.0,
            fills: Vec::new(),
            glows: Vec::new(),
            flows: Vec::new(),
            shades: Vec::new(),
            lines: Vec::new(),
            knives: Vec::new(),
        }
    }

    fn put(self, f: &mut Frame) {
        if !self.fills.is_empty() {
            f.soft("white", Soft::Over, &self.fills);
        }
        if !self.glows.is_empty() {
            f.soft(GLOW_TEX, Soft::Over, &self.glows);
        }
        if !self.flows.is_empty() {
            f.soft(FLOW_TEX, Soft::Light, &self.flows);
        }
        if !self.shades.is_empty() {
            f.soft(LINE_TEX, Soft::Over, &self.shades);
        }
        if !self.lines.is_empty() {
            f.soft(LINE_TEX, Soft::Over, &self.lines);
        }
        if !self.knives.is_empty() {
            let dark: Vec<Vertex> = self
                .knives
                .iter()
                .map(|v| Vertex {
                    color: tint(SHADOW, v.color[3]),
                    ..*v
                })
                .collect();
            f.soft(KNIFE_SHADE_TEX, Soft::Over, &dark);
            f.soft(KNIFE_TEX, Soft::Over, &self.knives);
        }
    }

    /// How high the ground of `c` is drawn.
    fn lift(&self, c: Vec2) -> f32 {
        self.world.stacked(c.round().as_ivec2()) as f32
    }

    fn vertex(&self, c: Vec2, lift: f32, uv: [f32; 2], color: [f32; 3], alpha: f32) -> Vertex {
        let at = self.world.point_at(c) - Vec2::Y * lift;
        Vertex {
            pos: [at.x, at.y, 0.0],
            uv,
            color: tint(color, alpha * self.open * self.strength),
        }
    }

    /// A closed figure all of which can be seen from its `middle`, on the ground of `foot`,
    /// `shade` making it stronger or weaker by place.
    fn figure(
        &mut self,
        (middle, foot): (Vec2, Vec2),
        ring: &[Vec2],
        ink: Ink,
        shade: impl Fn(Vec2) -> f32,
    ) {
        let lift = self.lift(foot);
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
        let Tone { line, glow } = ink.tone;
        for i in 0..n {
            let j = (i + 1) % n;
            let strip = |pen: &Self, (out, inn): (f32, f32), color, alpha: f32| {
                let at = |k: usize, off: f32, u, v| {
                    let c = ring[k] + miters[k] * off;
                    pen.vertex(c, lift, [u, v], color, alpha * shades[k])
                };
                [
                    at(i, -out, 0.0, 0.0),
                    at(j, -out, 1.0, 0.0),
                    at(j, inn, 1.0, 1.0),
                    at(i, inn, 0.0, 1.0),
                ]
            };
            if ink.fill.1 > 0.0 {
                let heart = self.vertex(middle, lift, core, glow, ink.fill.0 * shade(middle));
                let rim = |k: usize| self.vertex(ring[k], lift, core, glow, ink.fill.1 * shades[k]);
                let fill = [heart, rim(i), rim(j), heart];
                self.fills.extend(fill);
            }
            // Toward the middle, not square to the edge: strips would cross in the corners.
            let light = [(i, 0.0), (j, 0.0), (j, 1.0), (i, 1.0)].map(|(k, v)| {
                let deep = (BAND / ring[k].distance(middle).max(0.01)).min(ink.glow.1);
                let c = ring[k].lerp(middle, v * deep);
                self.vertex(c, lift, [0.5, v], glow, ink.glow.0 * shades[k])
            });
            self.glows.extend(light);
            // A dark line under the bright one, so it shows on pale ground too.
            let wide = (STROKE.0 * 1.7, STROKE.1 * 1.7);
            let shadow = strip(self, wide, SHADOW, 0.55 * ink.line);
            self.shades.extend(shadow);
            let bright = strip(self, STROKE, line, ink.line);
            self.lines.extend(bright);
        }
    }

    /// The ground between two circles about `middle`.
    fn band(&mut self, middle: Vec2, inner: f32, outer: f32, ink: Ink) {
        let bare = Ink {
            glow: (0.0, 0.0),
            fill: (0.0, 0.0),
            ..ink
        };
        let rim = circle(middle, outer);
        self.figure((middle, middle), &rim, bare, |_| 1.0);
        self.figure((middle, middle), &circle(middle, inner), bare, |_| 1.0);
        let lift = self.lift(middle);
        for (i, &a) in rim.iter().enumerate() {
            let b = rim[(i + 1) % rim.len()];
            let to = |c: Vec2| middle + (c - middle) * inner / outer;
            let (near, far) = ink.fill;
            let quad = [(to(a), near), (a, far), (b, far), (to(b), near)]
                .map(|(c, fill)| self.vertex(c, lift, [0.5, 0.5], ink.tone.glow, fill));
            self.fills.extend(quad);
        }
    }

    /// The light on a circle at `c`: `lobes` brighter stretches going round.
    fn sweep(now: f64, middle: Vec2, lobes: f32, low: f32) -> impl Fn(Vec2) -> f32 {
        let turn = (now / 1000.0 / TURN).fract() as f32 * TAU;
        move |c| {
            let off = c - middle;
            if off == Vec2::ZERO {
                return 1.0;
            }
            let wave = 0.5 + 0.5 * (lobes * (off.to_angle() - turn)).cos();
            low + (1.0 - low) * wave * wave
        }
    }

    /// The ring how far the hero may aim.
    fn reach(&mut self, hero: Vec2, far: f32) {
        self.figure((hero, hero), &circle(hero, far), REACH, |_| 1.0);
    }

    /// An area it covers, opening from its middle.
    fn blast(&mut self, middle: Vec2, radius: f32) {
        let ring = circle(middle, radius * (0.82 + 0.18 * self.open));
        self.figure(
            (middle, middle),
            &ring,
            COVER,
            Self::sweep(self.now, middle, 2.0, 0.62),
        );
    }

    /// An oval it covers, `half` as long and wide.
    fn cut(&mut self, middle: Vec2, dir: Vec2, half: Vec2) {
        let mut ring = circle(Vec2::ZERO, half.x);
        for at in &mut ring {
            let open = 0.82 + 0.18 * self.open;
            *at = middle + dir.rotate(*at * Vec2::new(1.0, half.y / half.x)) * open;
        }
        self.figure(
            (middle, middle),
            &ring,
            COVER,
            Self::sweep(self.now, middle, 2.0, 0.62),
        );
    }

    /// A ring about someone's feet.
    fn feet(&mut self, at: Vec2, ink: Ink) {
        self.ring(at, 1.0, ink);
    }

    fn ring(&mut self, at: Vec2, size: f32, ink: Ink) {
        let ring = circle(at, 0.9 * size * (1.4 - 0.4 * self.open));
        self.figure((at, at), &ring, ink, Self::sweep(self.now, at, 3.0, 0.5));
    }

    /// A line it covers, out of nothing at the hero to its bright point.
    fn lane(&mut self, hero: Vec2, dir: Vec2, length: f32, width: f32) {
        let ink = Ink {
            glow: (0.45, 0.8),
            fill: (0.0, 0.22),
            ..COVER
        };
        let middle = hero + dir * (length + BODY - width).max(0.0);
        self.figure((middle, hero), &line(hero, dir, length, width), ink, |c| {
            crate::smoothstep(-0.2, 0.85 * length, (c - hero).dot(dir))
        });
        // Waves of light run down it.
        let (gap, speed) = FLOW;
        let first = (self.now / 1000.0 * speed).rem_euclid(f64::from(gap)) as f32;
        let far = length + BODY;
        let (long, side) = (gap.min(length), dir.perp() * width * 0.94);
        let lift = self.lift(hero);
        for k in 0..(far / gap).ceil() as usize {
            let front = first + k as f32 * gap;
            let ends = crate::smoothstep(0.6, 0.6 * length, front)
                * crate::smoothstep(far, far - 0.6, front);
            let (a, b) = (hero + dir * (front - long).max(0.0), hero + dir * front);
            let u = ((long - front) / long).max(0.0);
            let quad = [
                (a - side, [u, 0.0]),
                (b - side, [1.0, 0.0]),
                (b + side, [1.0, 1.0]),
                (a + side, [u, 1.0]),
            ]
            .map(|(c, uv)| self.vertex(c, lift, uv, ICE.line, 0.5 * ends));
            self.flows.extend(quad);
        }
    }

    /// A wall about `middle` that stops what comes at it from where it faces, `toward`: a bar as
    /// wide as it is, bright as far as its time is `left`, and an arrowhead on that side.
    fn wall(&mut self, middle: Vec2, toward: Vec2, tone: Tone, left: f32) {
        let (side, thick) = (toward.perp() * WALL_HALF, toward * 0.35);
        let ink = Ink { tone, ..COVER };
        let ring: Vec<Vec2> = straight(middle - side - thick, middle + side - thick)
            .chain(straight(middle + side - thick, middle + side + thick))
            .chain(straight(middle + side + thick, middle - side + thick))
            .chain(straight(middle - side + thick, middle - side - thick))
            .collect();
        self.figure((middle, middle), &ring, ink, |c| {
            let along = 0.5 + 0.5 * (c - middle).dot(side) / (WALL_HALF * WALL_HALF);
            if along <= left { 1.0 } else { 0.25 }
        });
        let foot = middle + toward * 0.7;
        let half = toward.perp() * 0.6;
        let head = [foot - half, foot + half, foot + toward * 0.8];
        self.figure((foot + toward * 0.25, middle), &head, ink, |_| 1.0);
    }

    /// The way a knife thrown along `dir` flies.
    fn knife(&mut self, hero: Vec2, dir: Vec2, length: f32) {
        let lift = self.lift(hero);
        let end = hero + dir * (length + PAST) * (0.7 + 0.3 * self.open);
        let side = dir.perp() * ASIDE;
        let quad = [
            (hero - side, [0.0, 0.0]),
            (end - side, [1.0, 0.0]),
            (end + side, [1.0, 1.0]),
            (hero + side, [0.0, 1.0]),
        ]
        .map(|(c, uv)| self.vertex(c, lift, uv, ICE.line, 1.0));
        self.knives.extend(quad);
    }

    /// The way someone goes from `a` to `b`: a thread of light, brighter toward its end.
    fn way(&mut self, a: Vec2, b: Vec2, tone: Tone) {
        let Some(dir) = (b - a).try_normalize() else {
            return;
        };
        // It ends where the feet's ring begins.
        let b = b - dir * 0.9;
        if (b - a).dot(dir) <= 0.0 {
            return;
        }
        let side = dir.perp() * (STROKE.0 + STROKE.1) / 2.0;
        let lift = self.lift(a);
        let strip = |pen: &Self, wide: f32, color, alpha: f32| {
            [
                pen.vertex(a - side * wide, lift, [0.0, 0.0], color, 0.0),
                pen.vertex(b - side * wide, lift, [1.0, 0.0], color, alpha),
                pen.vertex(b + side * wide, lift, [1.0, 1.0], color, alpha),
                pen.vertex(a + side * wide, lift, [0.0, 1.0], color, 0.0),
            ]
        };
        let shadow = strip(self, 1.7, SHADOW, 0.5);
        self.shades.extend(shadow);
        let bright = strip(self, 1.0, tone.line, 0.95);
        self.lines.extend(bright);
    }
}

/// Marks the feet, at `at` in cells, of one `size` times as big as a hero, attacked since `since`.
pub fn mark(
    gfx: &mut Gfx,
    f: &mut Frame,
    world: &World,
    (at, size): (Vec2, f32),
    since: f64,
    now: f64,
) {
    let mut pen = Pen::new(gfx, world, since, now);
    pen.ring(at, size, MARK);
    pen.put(f);
}

/// Whose each thing on the ground is, where it hits or faces, and how much of its time is left.
pub fn standing(gfx: &mut Gfx, f: &mut Frame, world: &World, all: &[Standing], now: f64) {
    if all.is_empty() {
        return;
    }
    let mut pen = Pen::new(gfx, world, f64::MIN, now);
    pen.strength = 0.6;
    for (index, it) in all.iter().enumerate() {
        if let (Some(owner), Some(radius)) = (it.keg, it.radius) {
            for other in &all[..index] {
                if other.keg != Some(owner) || it.at.distance(other.at) > 2. * radius - BODY {
                    continue;
                }
                let (a, b) = (it.at, other.at);
                let side = (b - a).normalize_or_zero().perp();
                let lift = (pen.lift(a), pen.lift(b));
                let mut prev = a;
                for j in 1..=12 {
                    let t = j as f32 / 12.;
                    let next = a.lerp(b, t)
                        + side * (j as f32 * 3.7).sin() * (TAU * 0.5 * t).sin() * 0.085;
                    for (width, alpha) in [(0.46, 0.6), (0.19, 1.)] {
                        let strip =
                            [(prev, -1.), (next, -1.), (next, 1.), (prev, 1.)].map(|(c, dir)| {
                                let height = lift.0
                                    + (lift.1 - lift.0)
                                        * ((c - a).length() / (b - a).length().max(1.));
                                pen.vertex(
                                    c + side * width * dir,
                                    height,
                                    [0.5, 0.5 + dir * 0.5],
                                    SHADOW,
                                    alpha,
                                )
                            });
                        pen.shades.extend(strip);
                    }
                    prev = next;
                }
            }
            let blast = Ink {
                tone: Tone {
                    line: [1., 0.16, 0.09],
                    glow: [0.72, 0.02, 0.0],
                },
                line: 1.,
                glow: (0.23, 0.25),
                fill: (0.0, 0.08),
            };
            pen.figure((it.at, it.at), &circle(it.at, radius), blast, |_| 1.);
            let timer = Ink {
                tone: Tone {
                    line: [0.22, 0.72, 1.],
                    glow: [0.0, 0.26, 1.],
                },
                line: 1.,
                glow: (0.68, 0.33),
                fill: (0., 0.),
            };
            pen.strength = 1.;
            pen.figure((it.at, it.at), &circle(it.at, 0.78), timer, |c| {
                let t = ((c - it.at).to_angle() + TAU * 0.875).rem_euclid(TAU) / TAU;
                if t < it.left { 1. } else { 0.08 }
            });
            pen.strength = 0.6;
            continue;
        }
        let tone = match it.ours {
            _ if it.ward => GOLD,
            true => ICE,
            false => RED,
        };
        let Some(radius) = it.radius else {
            pen.wall(it.at, it.toward, tone, it.left);
            continue;
        };
        let ends = [it.at, it.at + it.toward];
        let mut ring = circle(Vec2::ZERO, radius);
        for c in &mut ring {
            *c += ends[usize::from(c.dot(it.toward) >= 0.0)];
        }
        let middle = it.at + it.toward / 2.0;
        let ink = Ink {
            tone,
            fill: if it.ward { (0.0, 0.16) } else { (0.0, 0.0) },
            ..COVER
        };
        pen.figure((middle, it.at), &ring, ink, |c| {
            let turn = (c - middle).to_angle().rem_euclid(TAU) / TAU;
            it.seen * if turn <= it.left { 1.0 } else { 0.25 }
        });
    }
    pen.put(f);
}

/// A monster's blow about to strike the ground, in cells.
pub struct Mark {
    pub monster: u32,
    pub blow: data::Blow,
    pub at: Vec2,
    pub toward: Vec2,
    pub since: f64,
    /// How often it has struck.
    pub struck: u32,
}

/// Milliseconds the ground flares after a blow struck it.
const FLARE: f64 = 260.0;
/// The ground a monster's blow will strike: darkened, its rim like embers.
const DOOM: Ink = Ink {
    tone: Tone {
        line: [1.0, 0.30, 0.10],
        glow: [0.05, 0.0, 0.0],
    },
    line: 0.9,
    glow: (0.0, 0.0),
    fill: (0.34, 0.34),
};
/// How far the blow has come in it.
const COMING: Ink = Ink {
    tone: Tone {
        line: [1.0, 0.62, 0.25],
        glow: [0.95, 0.10, 0.01],
    },
    line: 0.7,
    glow: (0.45, 0.5),
    fill: (0.34, 0.34),
};

impl Mark {
    /// When it strikes next, or struck last.
    pub fn strikes(&self) -> f64 {
        let last = self.blow.times.max(1) - 1;
        self.since + f64::from(self.blow.warn) + f64::from(self.struck.min(last)) * 1000.0
    }

    /// The cells of its ground.
    pub fn cells(&self) -> Vec<IVec2> {
        let far = match self.blow.area {
            data::Area::Circle { radius: r }
            | data::Area::Ring { outer: r, .. }
            | data::Area::Fan { reach: r, .. } => r,
            data::Area::Line { length, .. } => length as i32 + 1,
        };
        let middle = self.at.round().as_ivec2();
        (-far..=far)
            .flat_map(|x| (-far..=far).map(move |y| IVec2::new(x, y)))
            .map(|c| middle + c)
            .filter(|c| geo::in_area(self.blow.area, self.at, self.toward, c.as_vec2()))
            .collect()
    }

    pub fn over(&self) -> bool {
        self.struck >= self.blow.times.max(1)
    }

    pub fn gone(&self, now: f64) -> bool {
        self.over() && now >= self.strikes() + FLARE
    }

    /// Draws the part of its ground that is nearer than `part` of the way from its source,
    /// `trail` as strong there as at its front.
    fn trace(&self, pen: &mut Pen, part: f32, ink: Ink, trail: f32) {
        let (at, toward) = (self.at, self.toward);
        let shade = |far: f32| {
            move |c: Vec2| trail + (1.0 - trail) * (c.distance(at) / far).min(1.0).powi(2)
        };
        match self.blow.area {
            data::Area::Circle { radius } => {
                let radius = edge(radius) * part;
                pen.figure((at, at), &circle(at, radius), ink, shade(radius));
            }
            data::Area::Ring { inner, outer } => {
                let (inner, outer) = (edge(inner), edge(outer));
                let ink = Ink {
                    fill: (ink.fill.0 * trail, ink.fill.1),
                    ..ink
                };
                let (from, to) = if self.blow.hall == Some(data::Hall::Rim) {
                    (outer - (outer - inner) * part, outer)
                } else {
                    (inner, inner + (outer - inner) * part)
                };
                pen.band(at, from, to, ink);
            }
            data::Area::Line { length, width } => {
                let middle = at + toward * length * part / 2.0;
                let ring = line(at, toward, length * part, width);
                pen.figure((middle, at), &ring, ink, shade(length * part));
            }
            data::Area::Fan { reach, half } => {
                let reach = edge(reach) * part;
                let middle = at + toward * reach / 2.0;
                pen.figure(
                    (middle, at),
                    &fan(at, toward, reach, half),
                    ink,
                    shade(reach),
                );
            }
        }
    }
}

/// Where monsters' blows will strike. What runs out from each one's source is at its rim when it
/// strikes. Over what stands on them only their `rims` are drawn, weakly.
pub fn marks(gfx: &mut Gfx, f: &mut Frame, world: &World, all: &[Mark], rims: bool, now: f64) {
    for mark in all {
        let mut pen = Pen::new(gfx, world, mark.since, now);
        let (over, strikes) = (mark.over(), mark.strikes());
        let step = if mark.struck == 0 {
            f64::from(mark.blow.warn)
        } else {
            1000.0
        };
        let struck = if over { strikes } else { strikes - step };
        let flare = if mark.struck > 0 {
            (1.0 - (now - struck) / FLARE).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };
        pen.strength = if over { flare } else { 1.0 };
        if rims {
            pen.strength *= 0.45;
            let ink = Ink {
                fill: (0.0, 0.0),
                ..DOOM
            };
            mark.trace(&mut pen, 1.0, ink, 1.0);
            pen.put(f);
            continue;
        }
        mark.trace(&mut pen, 1.0, DOOM, 1.0);
        if !over {
            let part = 1.0 - (strikes - now) / step;
            mark.trace(&mut pen, part.clamp(0.08, 1.0) as f32, COMING, 0.0);
        }
        if flare > 0.0 {
            let hot = 0.42 * flare;
            let ink = Ink {
                fill: (hot, hot),
                ..COMING
            };
            mark.trace(&mut pen, 1.0, ink, 0.4);
        }
        pen.put(f);
    }
}

impl View {
    /// `strength` is 1 on the ground and less over what stands on it.
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, world: &World, strength: f32, now: f64) {
        let mut pen = Pen::new(gfx, world, self.since, now);
        pen.strength = strength * if self.ready { 1.0 } else { 0.35 };
        self.sketch(&mut pen);
        pen.put(f);
    }

    fn sketch(&self, pen: &mut Pen) {
        let (hero, far) = (self.hero, self.shape.far());
        let Some(aim) = self.aim else {
            pen.reach(hero, far);
            return;
        };
        let dir = (aim - hero).normalize_or_zero();
        if dir == Vec2::ZERO && directional(self.sort) {
            pen.reach(hero, far);
            return;
        }
        let foes = || self.foes.iter().map(|&at| (at, at, at));
        let around = |centre, radius| {
            let limit = if self.sort == GALE_BOMB { 3 } else { geo::MOST };
            geo::around(foes(), centre, radius, limit, None)
        };
        let line = |length, width| {
            geo::in_line(foes(), hero, dir, length, width)
                .into_iter()
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
        };
        // Those thrown blades touch.
        let blown = |distance, range| {
            let blades = blades(self.sort, distance, range)?;
            let toward = geo::ground(dir).to_angle();
            let touched =
                |at: &Vec2| blades.touch(toward, geo::ground(*at - hero), 0.0, blades.ms());
            let mut foes: Vec<_> = self.foes.iter().copied().filter(touched).collect();
            foes.sort_by(|a, b| a.distance(hero).total_cmp(&b.distance(hero)));
            foes.truncate(blades.most());
            Some(foes)
        };
        let landing = |reach| pen.world.dash(hero, aim, reach).0;
        let mut hits = Vec::new();
        match self.shape {
            Shape::Target(reach) => {
                pen.reach(hero, far);
                if let Some(target) = self.target {
                    // One out of reach the hero walks to first.
                    let near = geo::within(target, hero, reach);
                    pen.feet(target, if near { FEET } else { LAND });
                    if self.sort == STAR_ARROW
                        && near
                        && let Some((end, _)) =
                            skill::way((STAR_ARROW, reach), (hero, target), self.mounted, |c| {
                                pen.world.what(c)
                            })
                    {
                        pen.way(hero, end, GOLD);
                        pen.feet(end, LAND);
                    }
                }
            }
            Shape::Hook(reach) => {
                pen.lane(hero, dir, reach as f32, LINE_WIDTH);
                hits = blown(reach, 0).unwrap_or_default();
                if !hits.iter().any(|at| self.rooted.contains(at)) {
                    let world = pen.world;
                    let end =
                        geo::walkable_line(hero, -dir, DRAG_PACES as f32, |c| world.walkable(c));
                    pen.way(hero, end, GOLD);
                    pen.feet(end, LAND);
                }
            }
            Shape::Around(radius) => {
                pen.blast(hero, edge(radius));
                hits = around(hero, radius);
            }
            Shape::Ground { reach, radius } => {
                pen.reach(hero, far);
                let mut centre = place(hero, aim, reach);
                if self.sort == SET {
                    centre = set_at(hero, centre, |c| pen.world.walkable(c));
                }
                pen.blast(centre, edge(radius));
                hits = around(centre, radius);
            }
            Shape::Trap(reach) => {
                pen.reach(hero, far);
                let centre = place(hero, aim, reach);
                let centre = set_at(hero, centre, |c| pen.world.walkable(c));
                pen.blast(centre, skill::SNARE_REACH);
                hits = geo::on_spot(foes(), centre, skill::SNARE_REACH);
            }
            Shape::Across { reach, half } => {
                pen.reach(hero, far);
                let centre = place(hero, aim, reach);
                let centre = set_at(hero, centre, |c| pen.world.walkable(c));
                let (at, way) = fire_wall(hero, centre, half);
                let (long, dir) = (way.length(), way.normalize_or_zero());
                pen.figure(
                    (centre, centre),
                    &self::line(at, dir, long, FIRE_WIDTH),
                    COVER,
                    |_| 1.0,
                );
                let burnt = geo::in_line(foes(), at, dir, long, FIRE_WIDTH);
                hits = burnt.into_iter().map(|(at, _)| at).collect();
            }
            Shape::Leap { reach, radius } => {
                let end = landing(reach);
                hits = around(end, radius);
                pen.reach(hero, far);
                pen.blast(end, edge(radius));
                pen.way(hero, end, GOLD);
                pen.feet(end, LAND);
            }
            Shape::Line { length, width } => {
                pen.lane(hero, dir, length, width);
                hits =
                    blown(length as i32 * 2, width as i32).unwrap_or_else(|| line(length, width));
            }
            Shape::Wall => pen.wall(hero + dir * WALL_AHEAD, dir, ICE, 1.0),
            Shape::Burn { reach, radius } => {
                let end = landing(reach);
                hits = around(hero, radius);
                pen.reach(hero, far);
                pen.blast(hero, edge(radius));
                pen.way(hero, end, GOLD);
                pen.feet(end, LAND);
            }
            Shape::Dash(reach) => {
                let end = landing(reach);
                let (past, width) = match self.sort {
                    STEP => (STEP_REACH, STEP_WIDTH),
                    _ => (TEMPEST_REACH, TEMPEST_WIDTH),
                };
                hits = line(end.distance(hero) + past, width);
                pen.reach(hero, far);
                pen.lane(hero, dir, end.distance(hero) + past, width);
                pen.way(hero, end, GOLD);
                pen.feet(end, LAND);
            }
            Shape::Waves(count) => {
                for wave in 0..count {
                    let middle = dance_wave(hero, aim, wave);
                    pen.cut(middle, dir, DANCE_CUT);
                    for at in geo::in_oval(foes(), middle, dir, DANCE_CUT) {
                        if !hits.contains(&at) {
                            hits.push(at);
                        }
                    }
                }
            }
            Shape::Fan { reach, half } => {
                hits = blown(0, 0).unwrap_or_else(|| geo::in_fan(foes(), hero, aim, reach, half));
                if let Some(limit) = self.max_hits {
                    hits.truncate(limit);
                }
                pen.figure(
                    (hero, hero),
                    &fan(hero, dir, edge(reach), half),
                    COVER,
                    |c| crate::smoothstep(0.02, 0.8, c.distance(hero) / far),
                );
            }
            Shape::Knives(_) => {
                hits = blown(0, 0).unwrap_or_default();
                for (way, length, _) in knife_lanes() {
                    pen.knife(hero, Vec2::from_angle(way).rotate(dir), length);
                }
            }
        }
        for at in hits {
            pen.feet(at, FEET);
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
        shape(s, &s.ranks[0])
    }

    #[test]
    fn shapes_follow_how_the_server_finds_who_is_hit() {
        use Shape::*;
        assert_eq!(of("fire_meteor"), Some(Target(10)));
        assert_eq!(of("mortal_drag"), Some(Hook(7)));
        assert_eq!(of("bloody_scythe"), Some(Around(5)));
        assert_eq!(of("hercules"), Some(Around(3)));
        assert_eq!(
            of("pervade"),
            Some(Ground {
                reach: 7,
                radius: 5
            })
        );
        assert_eq!(
            of("dragon_whirl"),
            Some(Leap {
                reach: 12,
                radius: 3
            })
        );
        assert_eq!(of("blade_tempest"), Some(Dash(14)));
        assert_eq!(of("twilight_dance"), Some(Waves(3)));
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
        for none in ["superman", "serenity", "wide_strike"] {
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
