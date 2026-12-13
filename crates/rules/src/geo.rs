//! Who stands where a skill reaches, cell by cell. `hostiles` are the roles that may be hit,
//! each with its cell.

use glam::{IVec2, Vec2};

/// The most roles one blow reaches.
pub const MOST: usize = 28;

/// Paces between two cells: the longer of the two ways.
pub fn paces(a: IVec2, b: IVec2) -> i32 {
    (a - b).abs().max_element()
}

/// Up to `limit` of `hostiles` within `reach` of `centre`, nearest first, but `except`.
pub fn around<T: Copy + PartialEq>(hostiles: impl IntoIterator<Item = (T, IVec2)>, centre: IVec2, reach: i32, limit: usize, except: Option<T>) -> Vec<T> {
    let mut near: Vec<_> = hostiles.into_iter()
        .filter(|&(target, cell)| Some(target) != except && paces(cell, centre) <= reach)
        .collect();
    near.sort_by_key(|&(_, cell)| (cell - centre).length_squared());
    near.into_iter().take(limit).map(|(target, _)| target).collect()
}

/// Those of `hostiles` within `width` of the line from `from` to `to`, nearest first.
pub fn in_line<T: Copy>(hostiles: impl IntoIterator<Item = (T, IVec2)>, from: IVec2, to: IVec2, width: f32) -> Vec<T> {
    let seg = (to - from).as_vec2();
    let len_sq = seg.length_squared();
    if len_sq < 1e-3 {
        return Vec::new();
    }
    let len = len_sq.sqrt();
    let mut hits: Vec<_> = hostiles.into_iter()
        .filter_map(|(target, cell)| {
            let off = (cell - from).as_vec2();
            let along = off.dot(seg) / len;
            if along < -0.5 || along > len + 0.75 {
                return None;
            }
            let perp = (off.x * seg.y - off.y * seg.x).abs() / len;
            (perp <= width).then_some((target, along))
        })
        .collect();
    hits.sort_by(|a, b| a.1.total_cmp(&b.1));
    hits.into_iter().take(MOST).map(|(i, _)| i).collect()
}

/// Those of `hostiles` within `reach` of `origin` and `half` degrees of the way to `aim`.
pub fn in_fan<T: Copy>(hostiles: impl IntoIterator<Item = (T, IVec2)>, origin: IVec2, aim: IVec2, reach: i32, half: f32) -> Vec<T> {
    let half = half.to_radians();
    let toward = (aim - origin).as_vec2();
    hostiles.into_iter()
        .filter(|&(_, cell)| {
            let off = (cell - origin).as_vec2();
            off.abs().max_element() <= reach as f32
                && toward != Vec2::ZERO
                && (off == Vec2::ZERO || toward.angle_to(off).abs() <= half)
        })
        .take(MOST)
        .map(|(target, _)| target)
        .collect()
}

/// The last cell `steps` cells from `from` along `dir` before blocked ground.
pub fn walkable_line(from: IVec2, dir: Vec2, steps: i32, walkable: impl Fn(IVec2) -> bool) -> IVec2 {
    let len = dir.length();
    if len < 1e-3 || steps <= 0 {
        return from;
    }
    let unit = dir / len;
    let mut last = from;
    for step in 1..=steps {
        let cell = from + (unit * step as f32).round().as_ivec2();
        if cell == last {
            continue;
        }
        if !walkable(cell) {
            break;
        }
        last = cell;
    }
    last
}

/// World pixels between two cells' middles: a cell is 64 across and 32 down.
pub fn pixels(a: IVec2, b: IVec2) -> f32 {
    offset(a, b).length()
}

/// The way a role at `from` faces to look at `to`, in the client's degrees.
pub fn facing(from: IVec2, to: IVec2) -> f32 {
    let delta = offset(from, to);
    -(2.0 * delta.y).atan2(delta.x).to_degrees() - 270.0
}

/// Where a Fatal Strike from `from` lands: beside `target` on walkable ground, nearest `from`.
pub fn strike_landing(from: IVec2, target: IVec2, walkable: impl Fn(IVec2) -> bool) -> Option<IVec2> {
    if (target - from).abs().max_element() <= 1 {
        return Some(from);
    }
    (-1..=1)
        .flat_map(|y| (-1..=1).map(move |x| target + IVec2::new(x, y)))
        .filter(|&c| c != target && walkable(c))
        .min_by_key(|&c| (c - from).length_squared())
}

/// The unit way from `from` toward `to` in cells.
pub fn cell_direction(from: IVec2, to: IVec2) -> Vec2 {
    (to - from).as_vec2().normalize_or_zero()
}

/// Where `to` is from `from` in world pixels, a cell being 64×32.
pub fn offset(from: IVec2, to: IVec2) -> Vec2 {
    let d = to - from;
    Vec2::new((32 * (d.x - d.y)) as f32, (16 * (d.x + d.y)) as f32)
}

/// The unit way from `from` toward `to` on screen, its height counted twice as the waves do.
pub fn direction(from: IVec2, to: IVec2) -> Vec2 {
    (offset(from, to) * Vec2::new(1.0, 2.0)).normalize_or_zero()
}

#[test]
fn strike_lands_beside_the_target_around_walls() {
    let (from, target) = (IVec2::ZERO, IVec2::new(5, 0));
    assert_eq!(strike_landing(from, target, |_| true), Some(IVec2::new(4, 0)));
    let landing = strike_landing(from, target, |c| c.x != 4);
    assert!(landing.is_some_and(|c| c.x == 5 || c.x == 6));
    assert_eq!(strike_landing(from, target, |c| c == target), None);
}
