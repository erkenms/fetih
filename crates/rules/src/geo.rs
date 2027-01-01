//! Who stands where a skill reaches. Points are in cells, and areas are round on the ground,
//! not cell by cell. `hostiles` are the roles that may be hit, each as the way it walks between
//! two points, so one drawn mid-step into an area is in it.

use data::Area;
use glam::{DVec2, IVec2, Vec2};

/// The most roles one blow reaches.
pub const MOST: usize = 28;

/// Paces between two cells: the longer of the two ways.
pub fn paces(a: IVec2, b: IVec2) -> i32 {
    (a - b).abs().max_element()
}

/// How far past a cell's middle a role's body reaches, in cells.
pub const BODY: f32 = 0.5;

/// How far a reach of `cells` goes on the ground: to the far side of its last cell.
pub fn edge(cells: i32) -> f32 {
    cells as f32 + BODY
}

/// Whether `at` is in the circle `reach` cells around `centre`.
pub fn within(at: Vec2, centre: Vec2, reach: i32) -> bool {
    let r = edge(reach);
    at.distance_squared(centre) <= r * r
}

/// `within` for two cells' middles.
pub fn near(a: IVec2, b: IVec2, reach: i32) -> bool {
    within(a.as_vec2(), b.as_vec2(), reach)
}

/// The points on a role's way from `a` to `b` it may be hit at.
pub fn way(a: Vec2, b: Vec2) -> impl Iterator<Item = Vec2> {
    let n = if a == b { 0 } else { 4 };
    (0..=n).map(move |k| if k == 0 { a } else { a.lerp(b, k as f32 / 4.0) })
}

/// Up to `limit` of `hostiles` within `reach` of `centre`, nearest first, but `except`.
pub fn around<T: Copy + PartialEq>(
    hostiles: impl IntoIterator<Item = (T, Vec2, Vec2)>,
    centre: Vec2,
    reach: i32,
    limit: usize,
    except: Option<T>,
) -> Vec<T> {
    let r_sq = edge(reach).powi(2);
    let near = hostiles
        .into_iter()
        .filter(|&(target, ..)| Some(target) != except)
        .filter_map(|(target, a, b)| {
            way(a, b)
                .map(|at| at.distance_squared(centre))
                .filter(|&d2| d2 <= r_sq)
                .min_by(f32::total_cmp)
                .map(|far| (target, far))
        });
    nearest(near, limit)
}

/// Those of `hostiles` whose feet are within `radius` of `centre`, nearest first.
pub fn on_spot<T: Copy>(
    hostiles: impl IntoIterator<Item = (T, Vec2, Vec2)>,
    centre: Vec2,
    radius: f32,
) -> Vec<T> {
    in_oval(hostiles, centre, Vec2::X, Vec2::splat(radius - BODY))
}

/// Those of `hostiles` whose bodies touch the oval about `centre` that goes `half.x` along unit
/// `dir` and `half.y` to either side, nearest first.
pub fn in_oval<T: Copy>(
    hostiles: impl IntoIterator<Item = (T, Vec2, Vec2)>,
    centre: Vec2,
    dir: Vec2,
    half: Vec2,
) -> Vec<T> {
    if dir == Vec2::ZERO {
        return Vec::new();
    }
    let inv = 1.0 / (half + BODY);
    let hits = hostiles.into_iter().filter_map(|(target, a, b)| {
        way(a, b)
            .map(|at| at - centre)
            .filter(|off| {
                (Vec2::new(off.dot(dir), off.perp_dot(dir)) * inv).length_squared() <= 1.0
            })
            .map(Vec2::length_squared)
            .min_by(f32::total_cmp)
            .map(|far| (target, far))
    });
    nearest(hits, MOST)
}

fn nearest<T>(hits: impl Iterator<Item = (T, f32)>, limit: usize) -> Vec<T> {
    let mut hits: Vec<_> = hits.collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits.truncate(limit);
    hits.into_iter().map(|(target, _)| target).collect()
}

/// Whether one at `who` stands in `area`, put at `at` facing unit `toward`.
pub fn in_area(area: Area, at: Vec2, toward: Vec2, who: Vec2) -> bool {
    let one = [((), who, who)];
    match area {
        Area::Circle { radius } => within(who, at, radius),
        Area::Ring { inner, outer } => within(who, at, outer) && !within(who, at, inner),
        Area::Line { length, width } => !in_line(one, at, toward, length, width).is_empty(),
        Area::Fan { reach, half } => !in_fan(one, at, at + toward, reach, half).is_empty(),
    }
}

/// How long a line's point is for each cell the line is wide either side.
const POINT: f32 = 0.6;

/// Where a line `reach` cells long and `width` wide either side starts to narrow, in cells
/// along it: it ends in a point, like a blade.
pub fn line_shoulder(reach: f32, width: f32) -> f32 {
    (reach + BODY - POINT * width).max(0.0)
}

/// Those of `hostiles` within `width` cells of the line `reach` cells long from `from` along
/// unit `dir`, nearest first, each with how far along it stands.
pub fn in_line<T: Copy>(
    hostiles: impl IntoIterator<Item = (T, Vec2, Vec2)>,
    from: Vec2,
    dir: Vec2,
    reach: f32,
    width: f32,
) -> Vec<(T, f32)> {
    if dir == Vec2::ZERO {
        return Vec::new();
    }
    let shoulder = line_shoulder(reach, width);
    let mut hits: Vec<_> = hostiles
        .into_iter()
        .filter_map(|(target, a, b)| {
            way(a, b)
                .map(|at| Vec2::new((at - from).dot(dir), (at - from).perp_dot(dir)))
                .filter(|at| {
                    at.x >= -BODY && at.y.abs() <= width - (at.x - shoulder).max(0.0) / POINT
                })
                .map(|at| at.x)
                .min_by(f32::total_cmp)
                .map(|along| (target, along.max(0.0)))
        })
        .collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits.truncate(MOST);
    hits
}

/// Those of `hostiles` within `reach` of `origin` and `half` degrees of the way to `aim`.
pub fn in_fan<T: Copy>(
    hostiles: impl IntoIterator<Item = (T, Vec2, Vec2)>,
    origin: Vec2,
    aim: Vec2,
    reach: i32,
    half: f32,
) -> Vec<T> {
    if half < 0.0 {
        return Vec::new();
    }
    let Some(toward) = (aim - origin).try_normalize() else {
        return Vec::new();
    };
    let r_sq = edge(reach).powi(2);
    let body_sq = BODY * BODY;
    let half = half.to_radians();
    let full = half >= std::f32::consts::PI;
    let cos_half = half.cos();
    let cos_sq = cos_half * cos_half;
    let hits = hostiles.into_iter().filter_map(|(target, a, b)| {
        way(a, b)
            .map(|at| at - origin)
            .filter_map(|off| {
                let len_sq = off.length_squared();
                if len_sq > r_sq {
                    return None;
                }
                // One on the hero's own cell is hit whichever way it leans.
                let inside = full || len_sq <= body_sq || {
                    let dot = off.dot(toward);
                    if cos_half >= 0.0 {
                        dot >= 0.0 && dot * dot >= cos_sq * len_sq
                    } else {
                        dot >= 0.0 || dot * dot <= cos_sq * len_sq
                    }
                };
                inside.then_some(len_sq)
            })
            .min_by(f32::total_cmp)
            .map(|far| (target, far))
    });
    nearest(hits, MOST)
}

/// The cell a point is on.
pub fn cell(at: Vec2) -> IVec2 {
    at.round().as_ivec2()
}

/// How finely ground is felt along a way, in cells.
const FEEL: f32 = 0.25;

/// The points along `dir` from `from`, each so far on, up to `reach` cells.
fn along(from: Vec2, dir: Vec2, reach: f32) -> impl Iterator<Item = (f32, Vec2)> {
    let unit = dir.normalize_or_zero();
    let n = if unit == Vec2::ZERO {
        0
    } else {
        (reach / FEEL).ceil().max(0.0) as i32
    };
    (1..=n).map(move |k| {
        let far = (k as f32 * FEEL).min(reach);
        (far, from + unit * far)
    })
}

/// The last point up to `reach` cells from `from` along `dir` before blocked ground.
pub fn walkable_line(from: Vec2, dir: Vec2, reach: f32, walkable: impl Fn(IVec2) -> bool) -> Vec2 {
    let open =
        along(from, dir, reach).take_while(|&(_, at)| cell(at) == cell(from) || walkable(cell(at)));
    open.last().map_or(from, |(_, at)| at)
}

/// The most height a walker climbs or drops in one step (`CMapSeeker::FindPath`).
pub const STEP: i32 = 25;
/// The most height a jump climbs over the highest ground it crosses (`CHero::CHero` / `CanJump`).
const JUMP_CLIMB: i32 = 200;
/// The farthest a jump reaches, in cells (`CHero::Jump`).
pub const JUMP_RANGE: f32 = 16.0;
/// The most cells of obstacle a dash leaps: rails, fences, rims and trees, not houses or walls.
const LEAP: i32 = 5;
/// The most a dash climbs from where it stands to where it lands.
const DASH_CLIMB: i32 = 60;

/// The client's DDA line of cells from `from` (left out) to `to` (`CGameMap::DDALine`).
pub fn line(from: IVec2, to: IVec2) -> impl DoubleEndedIterator<Item = IVec2> {
    let d = to - from;
    let steep = d.x.abs() <= d.y.abs();
    let (major, minor) = if steep { (d.y, d.x) } else { (d.x, d.y) };
    let n = major.abs();
    let (major_sign, minor_sign) = (major.signum(), minor.signum());
    (1..=n).map(move |k| {
        let m = (minor_sign * n + 2 * minor * k) / (2 * n);
        let a = major_sign * k;
        from + if steep {
            IVec2::new(m, a)
        } else {
            IVec2::new(a, m)
        }
    })
}

/// The cell with the highest ground on the line from `from` to `to` (`CGameMap::Sampling`).
pub fn highest(from: IVec2, to: IVec2, altitude: impl Fn(IVec2) -> i32) -> IVec2 {
    line(from, to)
        .rev()
        .max_by_key(|&c| altitude(c))
        .unwrap_or(from)
}

/// Whether a walker may step from `from` to adjacent `to`.
pub fn can_step(
    from: IVec2,
    to: IVec2,
    walkable: impl Fn(IVec2) -> bool,
    altitude: impl Fn(IVec2) -> i32,
) -> bool {
    walkable(to) && (altitude(to) - altitude(from)).abs() <= STEP
}

/// Whether a jump from `from` to `to` is within range, lands on walkable ground, and crosses no
/// ground more than `JUMP_CLIMB` above `from`.
pub fn can_jump(
    from: Vec2,
    to: Vec2,
    walkable: impl Fn(IVec2) -> bool,
    altitude: impl Fn(IVec2) -> i32,
) -> bool {
    can_leap(from, to, JUMP_RANGE, walkable, altitude)
}

/// How long a jump over `pixels` shows each of its `JUMP_FRAMES` frames, the shortest `base` ms.
pub fn jump_frame_ms(base: f32, pixels: f32) -> f32 {
    (base * pixels / 300.0 + 1.0).floor().max(base)
}

pub const JUMP_FRAMES: f32 = 20.0;

/// Whether one that leaps `range` cells, and half of one, can so jump from `from` to `to`.
pub fn can_leap(
    from: Vec2,
    to: Vec2,
    range: f32,
    walkable: impl Fn(IVec2) -> bool,
    altitude: impl Fn(IVec2) -> i32,
) -> bool {
    if to == from || from.distance(to).round() > range || !walkable(cell(to)) {
        return false;
    }
    let (from, to) = (cell(from), cell(to));
    let base = altitude(from);
    line(from, to).all(|c| altitude(c) - base <= JUMP_CLIMB)
}

/// How high over the ground a hero flies: it clears nothing higher.
pub const FLIGHT: i32 = 100;
/// The fewest cells across a house or a city wall is; fences, trees, rocks and flower beds are
/// narrower. The maps give most obstacles no height, so their width has to tell.
const BULK: u8 = 7;
/// The farthest over blocked ground one flies from where it could land.
const ASTRAY: u8 = 8;

/// Per cell, the index of the cell one flying over it lands on: itself where it is open, the
/// nearest open one over water and low obstacles, `None` where it can't fly.
pub fn landings(
    width: i32,
    height: i32,
    ground: impl Fn(IVec2) -> Ground,
    altitude: impl Fn(IVec2) -> i32,
) -> Vec<Option<u32>> {
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let index = |x: i32, y: i32| (y * width + x) as usize;
    let size = (width * height) as usize;
    // The largest square of obstacle each cell is the last corner of, then how far on before
    // it each square of `BULK` reaches. `square[i] != 0` iff cell `i` is `Ground::Obstacle`.
    let (mut square, mut bulk) = (vec![0u8; size], vec![0u8; size]);
    let mut land = vec![None; size];
    let mut edge = Vec::new();
    for y in 0..height {
        let row = (y * width) as usize;
        for x in 0..width {
            let i = row + x as usize;
            let c = IVec2::new(x, y);
            match ground(c) {
                Ground::Obstacle => {
                    let before = if x > 0 && y > 0 {
                        square[i - 1]
                            .min(square[i - width as usize])
                            .min(square[i - width as usize - 1])
                    } else {
                        0
                    };
                    square[i] = (before + 1).min(BULK);
                }
                Ground::Open { .. } => {
                    land[i] = Some(i as u32);
                    edge.push(c);
                }
                Ground::Water => {}
            }
        }
    }
    for y in (0..height).rev() {
        let row = (y * width) as usize;
        for x in (0..width).rev() {
            let i = row + x as usize;
            if square[i] == BULK {
                bulk[i] = BULK;
            } else {
                let mut after = 0u8;
                if x + 1 < width {
                    after = after.max(bulk[i + 1].saturating_sub(1));
                }
                if y + 1 < height {
                    let below = i + width as usize;
                    after = after.max(bulk[below].saturating_sub(1));
                    if x + 1 < width {
                        after = after.max(bulk[below + 1].saturating_sub(1));
                    }
                }
                bulk[i] = after;
            }
        }
    }
    const OFFSETS: [IVec2; 8] = [
        IVec2::new(-1, -1),
        IVec2::new(0, -1),
        IVec2::new(1, -1),
        IVec2::new(-1, 0),
        IVec2::new(1, 0),
        IVec2::new(-1, 1),
        IVec2::new(0, 1),
        IVec2::new(1, 1),
    ];
    let around = |c: IVec2| {
        OFFSETS
            .into_iter()
            .map(move |d| c + d)
            .filter(move |n| (0..width).contains(&n.x) && (0..height).contains(&n.y))
    };
    let landing_height = |on: u32| altitude(IVec2::new(on as i32 % width, on as i32 / width));
    let mut next_edge = Vec::new();
    for _ in 0..ASTRAY {
        next_edge.clear();
        for &c in &edge {
            let Some(on) = land[index(c.x, c.y)] else {
                continue;
            };
            let on_h = landing_height(on);
            for n in around(c) {
                let i = index(n.x, n.y);
                if land[i].is_none() && bulk[i] == 0 && altitude(n) - on_h <= FLIGHT {
                    land[i] = Some(on);
                    next_edge.push(n);
                }
            }
        }
        std::mem::swap(&mut edge, &mut next_edge);
        if edge.is_empty() {
            break;
        }
    }
    // The face of a wall narrower than `BULK`, up to a roof or a terrace.
    let mut faces = edge;
    faces.clear();
    for y in 0..height {
        let row = (y * width) as usize;
        for x in 0..width {
            let i = row + x as usize;
            if square[i] == 0 {
                continue;
            }
            let Some(on) = land[i] else {
                continue;
            };
            let on_h = landing_height(on);
            let c = IVec2::new(x, y);
            if around(c)
                .filter_map(|n| land[index(n.x, n.y)])
                .any(|n| landing_height(n) - on_h > FLIGHT)
            {
                faces.push(c);
            }
        }
    }
    for _ in 0..=BULK / 2 {
        next_edge.clear();
        for &c in &faces {
            let Some(on) = land[index(c.x, c.y)].take() else {
                continue;
            };
            let on_h = landing_height(on);
            next_edge.extend(around(c).filter(|&n| {
                let i = index(n.x, n.y);
                square[i] != 0 && land[i].is_some_and(|n| landing_height(n) <= on_h)
            }));
        }
        std::mem::swap(&mut faces, &mut next_edge);
        if faces.is_empty() {
            break;
        }
    }
    land
}

/// Whether one flying may go from `from` to adjacent `to`; `height` is that of the ground it
/// would land on, `None` where it can't fly.
pub fn can_fly(from: IVec2, to: IVec2, height: impl Fn(IVec2) -> Option<i32>) -> bool {
    height(to).is_some_and(|to| height(from).is_none_or(|from| (to - from).abs() <= FLIGHT))
}

/// What a cell is to a dash or a flight.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    /// Standing room at `height`.
    Open {
        height: i32,
    },
    Obstacle,
    Water,
}

/// Each cell's region: cells a walker can reach from each other share one; blocked cells get 0.
pub fn regions(width: i32, height: i32, open: impl Fn(IVec2) -> Option<i32>) -> Vec<u32> {
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let mut region = vec![0u32; (width * height) as usize];
    let mut next = 0;
    let mut stack = Vec::new();
    for y in 0..height {
        let row = (y * width) as usize;
        for x in 0..width {
            let start = row + x as usize;
            if region[start] != 0 {
                continue;
            }
            let cell = IVec2::new(x, y);
            let Some(h) = open(cell) else {
                continue;
            };
            next += 1;
            region[start] = next;
            stack.push((cell, h));
            while let Some((cell, h)) = stack.pop() {
                for d in [
                    IVec2::X,
                    IVec2::NEG_X,
                    IVec2::Y,
                    IVec2::NEG_Y,
                    IVec2::ONE,
                    IVec2::NEG_ONE,
                    IVec2::new(1, -1),
                    IVec2::new(-1, 1),
                ] {
                    let n = cell + d;
                    if !(0..width).contains(&n.x) || !(0..height).contains(&n.y) {
                        continue;
                    }
                    let i = (n.y * width + n.x) as usize;
                    if region[i] == 0
                        && let Some(nh) = open(n)
                        && (nh - h).abs() <= STEP
                    {
                        region[i] = next;
                        stack.push((n, nh));
                    }
                }
            }
        }
    }
    region
}

/// Where a dash of `reach` cells along `dir` lands, and where it leaps from and onto.
/// It lands on walkable ground at most `DASH_CLIMB` above its current standing height, and leaps
/// up to `LEAP` cells of anything else but water.
pub fn dash(
    from: Vec2,
    dir: Vec2,
    reach: f32,
    ground: impl Fn(IVec2) -> Ground,
) -> (Vec2, Option<(Vec2, Vec2)>) {
    let Ground::Open { height: mut stand } = ground(cell(from)) else {
        return (from, None);
    };
    let (mut last, mut stood) = (from, 0.0);
    let mut leap = None;
    for (far, at) in along(from, dir, reach) {
        match ground(cell(at)) {
            Ground::Open { height } if height - stand <= DASH_CLIMB => {
                // Less is a corner it brushes.
                if far - stood > 3.0 * FEEL {
                    let start = leap.map_or(last, |(start, _)| start);
                    leap = Some((start, at));
                }
                (last, stand, stood) = (at, height, far);
            }
            Ground::Water => break,
            _ if far - stood > LEAP as f32 + 1.0 => break,
            _ => {}
        }
    }
    (last, leap)
}

/// World pixels between two points: a cell is 64 across and 32 down.
pub fn pixels(a: Vec2, b: Vec2) -> f32 {
    screen(b - a).length()
}

/// The way a role at `from` faces to look at `to`, in the client's degrees.
pub fn facing(from: IVec2, to: IVec2) -> f32 {
    heading((to - from).as_vec2())
}

/// The way one faces to look along `way`, in cells.
pub fn heading(way: Vec2) -> f32 {
    let delta = screen(way);
    -(2.0 * delta.y).atan2(delta.x).to_degrees() - 270.0
}

/// The unit way, in cells, of one who faces `facing`: `heading` the other way.
pub fn ahead(facing: f32) -> Vec2 {
    let (y, x) = (-facing - 270.0).to_radians().sin_cos();
    Vec2::new(x + y, y - x).normalize()
}

/// Where one who comes from `from` at `target` stops: a cell before it, or else on the walkable cell
/// beside it nearest `from`.
pub fn strike_landing(from: Vec2, target: Vec2, walkable: impl Fn(IVec2) -> bool) -> Option<Vec2> {
    if target.distance(from) <= edge(1) {
        return Some(from);
    }
    let before = target + (from - target).normalize();
    if walkable(cell(before)) {
        return Some(before);
    }
    beside(target, &walkable).min_by(|a, b| {
        a.distance_squared(from)
            .total_cmp(&b.distance_squared(from))
    })
}

/// The middles of the walkable cells beside `target`'s.
pub fn beside(target: Vec2, walkable: impl Fn(IVec2) -> bool) -> impl Iterator<Item = Vec2> {
    let on = cell(target);
    (-1..=1)
        .flat_map(move |y| (-1..=1).map(move |x| on + IVec2::new(x, y)))
        .filter(move |&c| c != on && walkable(c))
        .map(|c| c.as_vec2())
}

/// A way in cells as world pixels.
pub fn screen(cells: Vec2) -> Vec2 {
    Vec2::new(32.0 * (cells.x - cells.y), 16.0 * (cells.x + cells.y))
}

/// Cell `c`'s middle in world pixels on a map `width` cells wide.
pub fn cell_to_world(width: i32, c: IVec2) -> Vec2 {
    Vec2::new(
        (32 * (c.x - c.y) + 32 * width) as f32,
        (16 * (c.x + c.y) + 16) as f32,
    )
}

/// A way in cells as pixels on the ground: as on the screen, but as long down it as across.
pub fn ground(cells: Vec2) -> Vec2 {
    screen(cells) * Vec2::new(1.0, 2.0)
}

/// How far out a skill's front has gone when it gets `off` cells away, in pixels across the
/// screen.
pub fn front(off: Vec2) -> f32 {
    ground(off).length()
}

/// A walk charged by the stretch: each step pays only for how far it takes the stretch on,
/// so a walk off the axes, whose X and Y crossings come in separate steps, pays for the ground
/// it covers rather than a cell for each crossing. A stretch ends where the walk turns back
/// on either axis, changes speed or jumps, and once it is `STRETCH` cells long.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walk {
    /// The stretch so far, in cells, and its time a cell.
    stretch: DVec2,
    cell_ms: f64,
    /// The cell the last one-cell step left and what it cost: stepping straight back onto it,
    /// as a walk turning on a cell's edge does, gets that cost back, once.
    back: Option<(IVec2, f64)>,
}

/// The longest stretch (cells) charged as one straight walk.
const STRETCH: f64 = 4.0;

impl Walk {
    /// What a step from `from` to `to` at `cell_ms` a cell costs (ms), less than nothing for
    /// one straight back, and the walk after it.
    pub fn step(self, from: IVec2, to: IVec2, cell_ms: f64) -> (f64, Walk) {
        if let Some((cell, paid)) = self.back
            && to == cell
        {
            return (-paid, Walk::default());
        }
        let by = (to - from).as_dvec2();
        let turned = by.x * self.stretch.x < 0.0 || by.y * self.stretch.y < 0.0;
        let reset =
            turned || cell_ms != self.cell_ms || self.stretch.length_squared() >= STRETCH * STRETCH;
        let (stretch, prev_len) = if reset {
            (DVec2::ZERO, 0.0)
        } else {
            (self.stretch, self.stretch.length())
        };
        let next = stretch + by;
        let cost = cell_ms * (next.length() - prev_len);
        let walk = Walk {
            stretch: next,
            cell_ms,
            back: (paces(from, to) == 1).then_some((from, cost)),
        };
        (cost, walk)
    }
}

#[cfg(test)]
mod tests {
    use std::f64::consts::SQRT_2;

    use super::*;

    /// A row of cells from `x = 0`: `.` ground, a digit ground that many 10s up, `#` obstacle,
    /// `~` water.
    fn row(cells: &'static str) -> impl Fn(IVec2) -> Ground {
        move |c: IVec2| match cells
            .as_bytes()
            .get(c.x as usize)
            .filter(|_| c.y == 0 && c.x >= 0)
        {
            Some(b'.') => Ground::Open { height: 0 },
            Some(&d @ b'0'..=b'9') => Ground::Open {
                height: i32::from(d - b'0') * 10,
            },
            Some(b'~') => Ground::Water,
            _ => Ground::Obstacle,
        }
    }

    fn dash_row(cells: &'static str) -> (i32, Option<(i32, i32)>) {
        let (end, leap) = dash(Vec2::ZERO, Vec2::X, 10.0, row(cells));
        (cell(end).x, leap.map(|(a, b)| (cell(a).x, cell(b).x)))
    }

    #[test]
    fn dash_leaps_thin_obstacles_and_stops_at_thick_ones() {
        assert_eq!(dash_row("............"), (10, None));
        assert_eq!(dash_row("..#........."), (10, Some((1, 3))));
        assert_eq!(dash_row("..#####....."), (10, Some((1, 7))));
        assert_eq!(dash_row("..######...."), (1, None));
        assert_eq!(dash_row("..#..##....."), (10, Some((1, 7))));
        assert_eq!(dash_row(".........###"), (8, None));
    }

    #[test]
    fn dash_stops_at_water() {
        assert_eq!(dash_row("...~........"), (2, None));
    }

    #[test]
    fn dash_climbs_stairs_but_not_onto_a_ledge() {
        assert_eq!(dash_row("..123456789."), (10, None));
        assert_eq!(dash_row("..#7777777777"), (1, None));
        assert_eq!(dash_row("..#666666666"), (10, Some((1, 3))));
        assert_eq!(dash_row("9999#......."), (10, Some((3, 5))));
    }

    #[test]
    fn regions_join_what_a_walk_reaches() {
        // 0 1 2
        // . # .      the wall splits the top row; the bottom row joins it, but its middle
        // . 9 .      cell is a ledge no step climbs onto.
        let open = |c: IVec2| match (c.x, c.y) {
            (1, 0) => None,
            (1, 1) => Some(90),
            _ => Some(0),
        };
        let r = regions(3, 2, open);
        assert_ne!(r[0], r[2]);
        assert_ne!(r[4], r[0]);
        assert_eq!(r[0], r[3]);
        assert_eq!(r[1], 0);
    }

    #[test]
    fn paces_is_a_metric() {
        let mut rng = crate::Rng::new(0x1001);
        for _ in 0..1000 {
            let pt = |r: &mut crate::Rng| IVec2::new(r.range(-500, 500), r.range(-500, 500));
            let (a, b, c) = (pt(&mut rng), pt(&mut rng), pt(&mut rng));
            assert_eq!(paces(a, a), 0);
            assert_eq!(paces(a, b), paces(b, a));
            assert!(paces(a, c) <= paces(a, b) + paces(b, c));
        }
    }

    #[test]
    fn regions_are_exact_walkable_connected_components() {
        let mut rng = crate::Rng::new(0x1002);
        for _ in 0..200 {
            let (w, h) = (rng.range(2, 16), rng.range(2, 16));
            let grid: Vec<Option<i32>> = (0..(w * h) as usize)
                .map(|_| (rng.usize(4) != 0).then(|| rng.range(-100, 200)))
                .collect();
            let open = |c: IVec2| grid[(c.y * w + c.x) as usize];
            let r = regions(w, h, open);
            // The cells one step from cell `i`.
            let next_to = |i: usize| {
                let (x, y) = (i as i32 % w, i as i32 / w);
                let around =
                    (y - 1..=y + 1).flat_map(move |y| (x - 1..=x + 1).map(move |x| (x, y)));
                let inside = around.filter(|(x, y)| (0..w).contains(x) && (0..h).contains(y));
                let cells = inside.map(|(x, y)| (y * w + x) as usize);
                let steps = |n: &usize| {
                    grid[i]
                        .zip(grid[*n])
                        .is_some_and(|(a, b)| (a - b).abs() <= STEP)
                };
                cells.filter(|&n| n != i).filter(steps).collect::<Vec<_>>()
            };
            for i in 0..r.len() {
                assert_eq!(grid[i].is_none(), r[i] == 0);
                assert!(next_to(i).into_iter().all(|n| r[n] == r[i]));
            }
            // Each region is one: a walk from any cell of it reaches the rest.
            let mut checked = vec![false; r.len()];
            for start in 0..r.len() {
                if r[start] == 0 || checked[start] {
                    continue;
                }
                let mut stack = vec![start];
                checked[start] = true;
                while let Some(i) = stack.pop() {
                    for n in next_to(i) {
                        if !std::mem::replace(&mut checked[n], true) {
                            stack.push(n);
                        }
                    }
                }
                let id = r[start];
                let reached = r.iter().zip(&checked).all(|(&ri, &seen)| ri != id || seen);
                assert!(reached, "disconnected cells share region id {id}");
            }
        }
    }

    #[test]
    fn dash_invariants_on_random_2d_terrain() {
        let mut rng = crate::Rng::new(0x1003);
        for _ in 0..300 {
            let (w, h) = (16, 16);
            // 0 = water, 1 = obstacle, 2.. = open with height
            let mut kinds = Vec::with_capacity((w * h) as usize);
            let mut heights = Vec::with_capacity((w * h) as usize);
            for _ in 0..(w * h) {
                let roll = rng.usize(10);
                if roll == 0 {
                    kinds.push(0u8);
                    heights.push(None);
                } else if roll <= 2 {
                    kinds.push(1u8);
                    heights.push(None);
                } else {
                    kinds.push(2u8);
                    heights.push(Some(rng.range(0, 120)));
                }
            }
            let ground = |c: IVec2| {
                if !(0..w).contains(&c.x) || !(0..h).contains(&c.y) {
                    return Ground::Obstacle;
                }
                let i = (c.y * w + c.x) as usize;
                match kinds[i] {
                    0 => Ground::Water,
                    1 => Ground::Obstacle,
                    _ => Ground::Open {
                        height: heights[i].unwrap(),
                    },
                }
            };
            let from = IVec2::new(rng.range(0, w - 1), rng.range(0, h - 1)).as_vec2();
            let dir = Vec2::new(rng.range(-5, 5) as f32, rng.range(-5, 5) as f32);
            let steps = rng.range(-2, 18);
            let (end, leap) = dash(from, dir, steps as f32, ground);
            let Ground::Open { .. } = ground(cell(from)) else {
                assert_eq!((end, leap), (from, None));
                continue;
            };
            if dir.length() < 1e-3 || steps <= 0 {
                assert_eq!((end, leap), (from, None));
                continue;
            }
            assert!(matches!(ground(cell(end)), Ground::Open { .. }));
            if let Some((start, land)) = leap {
                assert_ne!(start, land);
                assert!(matches!(ground(cell(start)), Ground::Open { .. }));
                assert!(matches!(ground(cell(land)), Ground::Open { .. }));
            }
        }
    }

    #[test]
    fn strike_landing_is_a_cell_before_its_target_or_beside_it() {
        let (from, target) = (Vec2::new(0.3, -0.2), Vec2::new(8.4, 5.1));
        let at = strike_landing(from, target, |_| true).unwrap();
        assert!((at.distance(target) - 1.0).abs() < 1e-3);
        assert!((at.distance(from) + 1.0 - from.distance(target)).abs() < 1e-3);
        assert_eq!(
            strike_landing(target + 0.5, target, |_| true),
            Some(target + 0.5)
        );
        assert_eq!(strike_landing(from, target, |_| false), None);
        let shut = cell(at);
        let beside = strike_landing(from, target, |c| c != shut).unwrap();
        assert_ne!(cell(beside), shut);
        assert_eq!(paces(cell(beside), cell(target)), 1);
    }

    #[test]
    fn ahead_is_heading_the_other_way() {
        for turn in 0..16 {
            let way = Vec2::from_angle(turn as f32 * 0.4);
            assert!(ahead(heading(way)).distance(way) < 1e-3, "{way}");
        }
    }

    #[test]
    fn a_dash_and_a_line_end_exactly_where_they_are_aimed() {
        let (from, aim) = (Vec2::new(3.37, 4.81), Vec2::new(9.13, 7.29));
        let far = from.distance(aim);
        let (end, leap) = dash(from, aim - from, far, |_| Ground::Open { height: 0 });
        assert!(end.distance(aim) < 1e-3 && leap.is_none());
        assert!(walkable_line(from, aim - from, far, |_| true).distance(aim) < 1e-3);
    }

    #[test]
    fn walkable_line_never_enters_or_crosses_blocked_cells() {
        let mut rng = crate::Rng::new(0x1005);
        for _ in 0..300 {
            let grid: Vec<bool> = (0..16 * 16).map(|_| rng.usize(4) != 0).collect();
            let walkable = |c: IVec2| {
                (0..16).contains(&c.x) && (0..16).contains(&c.y) && grid[(c.y * 16 + c.x) as usize]
            };
            let from = IVec2::new(rng.range(0, 15), rng.range(0, 15));
            let dir = Vec2::new(rng.range(-4, 4) as f32, rng.range(-4, 4) as f32);
            let steps = rng.range(0, 15);
            let end = cell(walkable_line(from.as_vec2(), dir, steps as f32, walkable));
            assert!(end == from || walkable(end));
        }
    }

    #[test]
    fn around_in_line_and_in_fan_bounds_and_order() {
        let mut rng = crate::Rng::new(0x1006);
        for _ in 0..300 {
            let n = rng.usize(40);
            let hostiles: Vec<(usize, IVec2)> = (0..n)
                .map(|i| (i, IVec2::new(rng.range(-15, 15), rng.range(-15, 15))))
                .collect();
            let spans = || hostiles.iter().map(|&(i, c)| (i, c.as_vec2(), c.as_vec2()));
            let point = |rng: &mut crate::Rng, r: i32| {
                IVec2::new(rng.range(-r, r), rng.range(-r, r)).as_vec2() / 4.0
            };
            let (origin, aim) = (point(&mut rng, 20), point(&mut rng, 40));
            let far = |id: usize| hostiles[id].1.as_vec2().distance(origin);
            let reach = rng.range(1, 12);
            let limit = rng.usize(25);
            let except = (rng.usize(2) == 0).then(|| rng.usize(n.max(1)));

            let a = around(spans(), origin, reach, limit, except);
            assert!(a.len() <= limit);
            for w in a.windows(2) {
                assert!(far(w[0]) <= far(w[1]));
            }
            for &id in &a {
                assert_ne!(Some(id), except);
                assert!(far(id) <= edge(reach));
            }

            let dir = (aim - origin).normalize_or_zero();
            let l = in_line(spans(), origin, dir, reach as f32, 1.5);
            assert!(l.len() <= MOST && l.windows(2).all(|w| w[0].1 <= w[1].1));
            if origin == aim {
                assert!(l.is_empty());
            }
            for &(_, along) in &l {
                assert!((0.0..=reach as f32 + BODY).contains(&along));
            }

            let f = in_fan(spans(), origin, aim, reach, 60.0);
            assert!(f.len() <= MOST);
            if origin == aim {
                assert!(f.is_empty());
            }
            for &id in &f {
                assert!(far(id) <= edge(reach));
            }
        }
    }

    #[test]
    fn areas_are_as_far_every_way() {
        let centre = Vec2::new(0.3, -0.2);
        for k in 0..32 {
            let way = Vec2::from_angle(k as f32 * std::f32::consts::TAU / 32.0);
            let at = |d: f32| [((), centre + way * d, centre + way * d)];
            assert!(!around(at(5.45), centre, 5, MOST, None).is_empty());
            assert!(around(at(5.55), centre, 5, MOST, None).is_empty());
            let fan = |d| {
                in_fan(
                    at(d),
                    centre,
                    centre + way.rotate(Vec2::from_angle(0.9)),
                    5,
                    60.0,
                )
            };
            assert!(!fan(5.45).is_empty() && fan(5.55).is_empty());
        }
        // Halfway through its step in, it is in.
        let step = [((), Vec2::new(8.0, 0.0), Vec2::new(5.0, 0.0))];
        assert_eq!(around(step, Vec2::ZERO, 5, MOST, None).len(), 1);
    }

    #[test]
    fn a_line_ends_in_a_point() {
        let hit = |x: f32, y: f32| {
            let p = Vec2::new(x, y);
            !in_line([((), p, p)], Vec2::ZERO, Vec2::X, 8.0, 2.0).is_empty()
        };
        assert!(hit(7.2, 1.9) && hit(8.4, 0.0) && hit(7.8, 1.0) && hit(-0.4, 1.9));
        assert!(!hit(8.6, 0.0) && !hit(8.0, 1.0) && !hit(6.0, 2.1) && !hit(-0.6, 0.0));
    }

    #[test]
    fn step_and_jump_elevation_limits() {
        let open = |_| true;
        // Walk/run: |delta| <= 25 (both up and down).
        for (height, may) in [(25, true), (26, false), (-25, true), (-26, false)] {
            let ground = |c| if c == IVec2::X { height } else { 0 };
            let steps = can_step(IVec2::ZERO, IVec2::X, open, ground);
            assert_eq!(steps, may, "{height}");
        }
        // Jump: highest cell along the line <= from + 200; dropping any height is allowed.
        for (x, height, may) in [
            (6, 200, true),
            (6, 201, false),
            (3, 201, false),
            (6, -500, true),
        ] {
            let ground = |c: IVec2| if c.x == x { height } else { 0 };
            let jumps = can_jump(Vec2::ZERO, Vec2::new(6.0, 0.0), open, ground);
            assert_eq!(jumps, may, "{height} at {x}");
        }
        // Jump range: <= 16 cells.
        assert!(can_jump(Vec2::ZERO, Vec2::new(16.0, 0.0), open, |_| 0));
        assert!(!can_jump(Vec2::ZERO, Vec2::new(17.0, 0.0), open, |_| 0));
    }

    #[test]
    fn a_line_reaches_as_far_every_way_and_catches_a_role_mid_step() {
        let me = Vec2::ZERO;
        for dir in [
            Vec2::X,
            Vec2::new(1.0, -1.0).normalize(),
            Vec2::new(1.0, 1.0).normalize(),
            Vec2::new(0.3, 0.9).normalize(),
        ] {
            let at = |d: f32| dir * d;
            let hit = |p: Vec2| !in_line([((), p, p)], me, dir, 8.0, 1.0).is_empty();
            assert!(hit(at(8.4)) && !hit(at(8.6)) && !hit(at(-0.6)));
            assert!(hit(at(4.0) + dir.perp() * 0.9) && !hit(at(4.0) + dir.perp() * 1.1));
        }
        assert!(
            !in_line(
                [((), Vec2::new(4.0, 2.0), Vec2::new(4.0, 0.0))],
                me,
                Vec2::X,
                8.0,
                0.5
            )
            .is_empty()
        );
    }

    /// What `cells` walked one after another at `cell_ms` cost in all.
    fn walked(cells: &[(i32, i32)], cell_ms: &[f64]) -> f64 {
        let (mut walk, mut total) = (Walk::default(), 0.0);
        for (pair, &ms) in cells.windows(2).zip(cell_ms.iter().cycle()) {
            let (cost, next) = walk.step(pair[0].into(), pair[1].into(), ms);
            (walk, total) = (next, total + cost);
        }
        total
    }

    fn line(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
        let n = (to.0 - from.0).abs().max((to.1 - from.1).abs());
        let s = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
        (0..=n)
            .map(|i| (from.0 + s.0 * i, from.1 + s.1 * i))
            .collect()
    }

    #[test]
    fn a_walk_pays_for_the_ground_it_covers() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(near(walked(&[(0, 0), (1, 0), (2, 0)], &[100.0]), 200.0));
        // A diagonal cell, its X and Y crossings apart or together.
        assert!(near(
            walked(&[(0, 0), (1, 0), (1, 1)], &[100.0]),
            100.0 * SQRT_2
        ));
        assert!(near(walked(&[(0, 0), (1, 1)], &[100.0]), 100.0 * SQRT_2));
        // Back and forth over one edge, as a turning walk crosses it.
        let wiggle = [(0, 0), (1, 0), (0, 0), (1, 0), (0, 0), (1, 0)];
        assert!(near(walked(&wiggle, &[100.0]), 100.0));
    }

    #[test]
    fn walking_back_gets_back_no_more_than_the_last_cell() {
        // 19 cells out and 19 back pay for all but the turn's cell out and back.
        let mut there_and_back = line((0, 0), (19, 0));
        there_and_back.extend(line((19, 0), (0, 0)).into_iter().skip(1));
        assert_eq!(walked(&there_and_back, &[100.0]), 3600.0);
        // A cell's worth out at a charge's pace gets back only what it cost.
        let charge_and_back = [(0, 0), (1, 0), (2, 0), (1, 0)];
        assert!(walked(&charge_and_back, &[50.0, 50.0, 100.0]) >= 50.0 - 1e-6);
        // Nor does one long step come back free.
        assert_eq!(walked(&[(0, 0), (5, 0), (0, 0)], &[100.0]), 1000.0);
    }

    #[test]
    fn no_walk_goes_further_than_it_pays_for() {
        // Any path at any mix of paces: what it has paid never falls below nothing, so it
        // can't take back a jump's cost, and covers how far it got, give or take a cell.
        let mut seed = 0x2545_f491_u32;
        let mut rand = |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        for _ in 0..2000 {
            let (mut walk, mut paid, mut at) = (Walk::default(), 0.0, IVec2::ZERO);
            for _ in 0..40 {
                let by = if rand(4) == 0 {
                    IVec2::new(rand(5) as i32 - 2, rand(5) as i32 - 2)
                } else {
                    IVec2::new(rand(3) as i32 - 1, rand(3) as i32 - 1)
                };
                let cell_ms = [50.0, 100.0, 210.0][rand(3) as usize];
                let (cost, next) = walk.step(at, at + by, cell_ms);
                (walk, paid, at) = (next, paid + cost, at + by);
                assert!(paid >= -1e-6, "{paid}");
                let far = at.as_dvec2().length();
                assert!(
                    paid >= 50.0 * (far - SQRT_2) - 1e-6,
                    "{paid} for {far} cells"
                );
            }
        }
    }
}
