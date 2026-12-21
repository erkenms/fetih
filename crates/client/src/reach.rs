//! Where a spell reaches, drawn on the ground in brass: over its key how far it goes, and held
//! (`Preferences::hold_aim`) where it lands. Shapes are in cells, as `fight.rs` measures them,
//! so a reach of paces is a square of cells: a diamond on screen.

use glam::Vec2;

use crate::gfx::{Frame, Gfx, Soft, Vertex};
use crate::skill::{self, *};
use crate::world::World;

/// Who a spell lands on, in cells from the hero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// The one aimed at, at most this many paces away.
    Target(i32),
    /// All within this many paces of the hero.
    Around(i32),
    /// All within `radius` paces of a cell up to `reach` paces away.
    Ground { reach: i32, radius: i32 },
    /// All within `width` cells of a line `length` cells long toward the aim.
    Line { length: f32, width: f32 },
    /// All within `reach` paces and `half` degrees of the way to the aim.
    Fan { reach: i32, half: f32 },
}

impl Shape {
    /// What it covers without an aim.
    fn paces(self) -> f32 {
        match self {
            Shape::Target(r) | Shape::Around(r) | Shape::Ground { reach: r, .. } => r as f32,
            Shape::Fan { reach, .. } => reach as f32,
            Shape::Line { length, .. } => length,
        }
    }
}

pub fn shape(id: u32, s: &data::Skill, rank: &data::Rank) -> Option<Shape> {
    use Shape::*;
    if skill::passive(s) {
        return None;
    }
    let ground = Ground {
        reach: rank.distance,
        radius: rank.range,
    };
    let shape = match s.sort {
        HEAL if matches!(id, HEALING_RAIN | NECTAR) => Around(rank.distance),
        HEAL | STATUS if s.target & 2 != 0 => return None,
        HEAL | STATUS | TRANQUILITY | DISPEL | DISPEL_FLY | ATTACK | SHADE | DASH_HIT
        | MORTAL_DRAG | STAR_ARROW | CRIPPLING_PALM | BLACKBEARDS_RAGE | SPOOK_SORT => {
            Target(rank.distance)
        }
        AREA if s.target & AT_CELL != 0 => ground,
        AREA | VORTEX | WHIRLWIND_KICK | FLURRY | COMPASSION | WARCRY_SORT => Around(rank.range),
        FOG | STORM | CHARGING_VORTEX | SCURVY_BOMB | GALE_BOMB | CANNON_BARRAGE
        | KRAKENS_REVENGE | DRAGON_WHIRL => ground,
        FAN if s.represent == FAN_ARROWS => Fan {
            reach: rank.distance,
            half: 120.0,
        },
        FAN => Fan {
            reach: rank.range,
            half: CONE,
        },
        // A wave reaches two paces past its distance, each within 60° of its way.
        WAVE => Fan {
            reach: rank.distance + 2,
            half: 60.0,
        },
        LINE => Line {
            length: rank.range.max(4) as f32,
            width: LINE_WIDTH,
        },
        CROSS => Line {
            length: cross_reach(rank) as f32,
            width: rank.range as f32,
        },
        RADIANT_PALM => Line {
            length: rank.distance.max(4) as f32,
            width: LINE_WIDTH,
        },
        BLADE_TEMPEST => Line {
            length: rank.distance as f32 + TEMPEST_REACH,
            width: TEMPEST_WIDTH,
        },
        // Each wave `range` around a cell `range * (2 wave + 1)` along.
        DANCE => Line {
            length: (2 * rank.range) as f32 * rank.times.max(1) as f32,
            width: rank.range as f32,
        },
        _ => return None,
    };
    (shape.paces() > 0.0).then_some(shape)
}

/// A spell's shape on the ground: from the hero's cell, `lift` px up, toward `aim` when held.
pub struct View {
    pub shape: Shape,
    pub hero: Vec2,
    pub aim: Option<Vec2>,
    pub lift: f32,
}

const EDGE_TEX: &str = "reach edge";
/// The Monk's metal aura (`halo_jin_cyc`): a golden seal where an area lands.
const SEAL: &str = "c3/effect/other/halo_jin_cyc/3.dds";
/// The click rings' brass (`CLICK_BRASS`), linear.
const BRASS: [f32; 3] = [0.672, 0.381, 0.040];
/// World px across an edge, its glow included.
const EDGE_PX: f32 = 18.0;
/// The fill's alpha at its middle and at its edge.
const FILL: (f32, f32) = (0.05, 0.26);
/// How far the hero may aim, fainter than where it lands.
const REACH: f32 = 0.6;
/// Added on the ground, so it is kept dim.
const SEAL_LIGHT: f32 = 0.45;
/// Seconds a seal takes to turn once.
const SEAL_TURN: f64 = 24.0;
/// Fan edge steps a degree.
const FAN_STEPS: f32 = 1.0 / 6.0;

fn ensure_edge(gfx: &mut Gfx) {
    if gfx.has(EDGE_TEX) {
        return;
    }
    // Across the edge: a bright core in a dark bronze rim, as the click rings.
    let n = 64u32;
    let mut pixels = Vec::with_capacity((n * 4 * 4) as usize);
    for y in 0..n {
        let d = ((y as f32 + 0.5) / n as f32 - 0.5).abs();
        let core = crate::smoothstep(0.2, 0.11, d);
        let rim = crate::smoothstep(0.5, 0.15, d) * 0.6;
        let alpha = core + rim * (1.0 - core);
        let lum = if alpha > 0.0 {
            (0.10 + 0.90 * core / alpha).powf(1.0 / 2.2)
        } else {
            0.0
        };
        let byte = (lum * 255.0).round() as u8;
        for _ in 0..4 {
            pixels.extend([byte, byte, byte, (alpha * 255.0).round() as u8]);
        }
    }
    gfx.upload(
        EDGE_TEX,
        &tq::tex::Rgba {
            width: 4,
            height: n,
            pixels,
        },
    );
}

fn vertex(at: Vec2, uv: [f32; 2], color: [f32; 4]) -> Vertex {
    Vertex {
        pos: [at.x, at.y, 0.0],
        uv,
        color,
    }
}

fn brass(alpha: f32) -> [f32; 4] {
    [BRASS[0], BRASS[1], BRASS[2], alpha]
}

/// The cells within `paces` of `c`, corner to corner.
fn square(c: Vec2, paces: f32) -> Vec<Vec2> {
    let s = paces + 0.5;
    [(-s, -s), (s, -s), (s, s), (-s, s)]
        .map(|(x, y)| c + Vec2::new(x, y))
        .to_vec()
}

fn line(from: Vec2, dir: Vec2, length: f32, width: f32) -> Vec<Vec2> {
    let side = dir.perp() * width;
    let tip = length + 0.5;
    let shoulder = (tip - width).max(0.0);
    vec![
        from - side,
        from + dir * shoulder - side,
        from + dir * tip,
        from + dir * shoulder + side,
        from + side,
    ]
}

/// From `from`, out to its square's edge, `half` degrees each way of `dir`.
fn fan(from: Vec2, dir: Vec2, reach: f32, half: f32) -> Vec<Vec2> {
    let steps = (2.0 * half * FAN_STEPS).ceil().max(2.0) as usize;
    let mut out = vec![from];
    for k in 0..=steps {
        let angle = (-half + 2.0 * half * k as f32 / steps as f32).to_radians();
        let way = Vec2::from_angle(angle).rotate(dir);
        out.push(from + way * (reach + 0.5) / way.abs().max_element());
    }
    out
}

impl View {
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, world: &World, now: f64) {
        ensure_edge(gfx);
        let ground = |c: Vec2| world.point_at(c) - Vec2::Y * self.lift;
        let dir = self
            .aim
            .map(|aim| (aim - self.hero).normalize_or_zero())
            .filter(|d| *d != Vec2::ZERO);
        let mut seal = None;
        let mut areas = Vec::new();
        match (self.shape, self.aim, dir) {
            (Shape::Line { length, width }, _, Some(dir)) => {
                areas.push((self.hero, line(self.hero, dir, length, width), 1.0));
            }
            (Shape::Fan { reach, half }, _, Some(dir)) => {
                areas.push((self.hero, fan(self.hero, dir, reach as f32, half), 1.0));
            }
            (Shape::Ground { reach, radius }, Some(aim), _) => {
                areas.push((self.hero, square(self.hero, reach as f32), REACH));
                areas.push((aim, square(aim, radius as f32), 1.0));
                seal = Some((aim, radius as f32));
            }
            (Shape::Around(radius), Some(_), _) => {
                areas.push((self.hero, square(self.hero, radius as f32), 1.0));
                seal = Some((self.hero, radius as f32));
            }
            (shape, aim, _) => {
                let shade = if aim.is_some() { REACH } else { 1.0 };
                areas.push((self.hero, square(self.hero, shape.paces()), shade));
            }
        }
        let mut fill = Vec::new();
        let mut edges = Vec::new();
        for &(middle, ref ring, shade) in &areas {
            let ring: Vec<Vec2> = ring.iter().map(|&c| ground(c)).collect();
            let middle = ground(middle);
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let (inner, outer) = (brass(FILL.0 * shade), brass(FILL.1 * shade));
                fill.extend([
                    vertex(middle, [0.5, 0.5], inner),
                    vertex(a, [0.5, 0.5], outer),
                    vertex(b, [0.5, 0.5], outer),
                    vertex(middle, [0.5, 0.5], inner),
                ]);
            }
            outline(&mut edges, &ring, brass(shade));
        }
        f.soft("white", Soft::Over, &fill);
        f.soft(EDGE_TEX, Soft::Over, &edges);
        if let Some((at, paces)) = seal
            && gfx.texture_size(SEAL).is_some()
        {
            let turn = (now / 1000.0 / SEAL_TURN).fract() as f32 * std::f32::consts::TAU;
            let s = paces + 0.5;
            let corners = [(-s, -s), (s, -s), (s, s), (-s, s)]
                .map(|(x, y)| ground(at + Vec2::from_angle(turn).rotate(Vec2::new(x, y))));
            let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
            let light = [1.0, 1.0, 1.0, SEAL_LIGHT];
            let seal: Vec<Vertex> = (0..4).map(|i| vertex(corners[i], uvs[i], light)).collect();
            f.soft(SEAL, Soft::Light, &seal);
        }
    }
}

/// A closed ring's edge, its corners mitred.
fn outline(out: &mut Vec<Vertex>, ring: &[Vec2], color: [f32; 4]) {
    let n = ring.len();
    let normal = |i: usize| (ring[(i + 1) % n] - ring[i]).perp().normalize_or_zero();
    let miter = |i: usize| {
        let (a, b) = (normal((i + n - 1) % n), normal(i));
        let m = (a + b).normalize_or(b);
        m / m.dot(b).max(0.35)
    };
    let half = EDGE_PX / 2.0;
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b) = (ring[i], ring[j]);
        let (ma, mb) = (miter(i) * half, miter(j) * half);
        out.extend([
            vertex(a - ma, [0.5, 0.0], color),
            vertex(b - mb, [0.5, 0.0], color),
            vertex(b + mb, [0.5, 1.0], color),
            vertex(a + ma, [0.5, 1.0], color),
        ]);
    }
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
        assert_eq!(of("fire"), Some(Shape::Target(12)));
        assert_eq!(of("hercules"), Some(Shape::Around(3)));
        assert_eq!(
            of("fire_circle"),
            Some(Shape::Ground {
                reach: 7,
                radius: 8
            })
        );
        assert_eq!(
            of("fast_blade"),
            Some(Shape::Line {
                length: 6.0,
                width: LINE_WIDTH
            })
        );
        assert_eq!(
            of("scatter"),
            Some(Shape::Fan {
                reach: 15,
                half: 120.0
            })
        );
        for none in ["shield", "spirit_healing", "wide_strike", "tyrant_aura"] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    #[test]
    fn a_fan_ends_on_its_square() {
        let ring = fan(Vec2::ZERO, Vec2::X, 3.0, 45.0);
        assert_eq!(ring[0], Vec2::ZERO);
        for p in &ring[1..] {
            assert!((p.abs().max_element() - 3.5).abs() < 1e-4, "{p}");
        }
    }
}
