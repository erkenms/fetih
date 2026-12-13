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

/// The most height a walker climbs or drops in one step.
pub const STEP: i32 = 25;
/// The most cells of obstacle a dash leaps: rails, fences, rims and trees, not houses or walls.
pub const LEAP: i32 = 4;
/// The most a dash climbs from where it stands to where it lands.
pub const DASH_CLIMB: i32 = 60;

/// What a cell is to a dash.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ground {
    /// Standing room at `height`, in the `region` every cell walkable from it shares.
    Open { height: i32, region: u32 },
    Obstacle,
    Water,
}

/// Each cell's region: cells a walker can reach from each other share one; blocked cells get 0.
pub fn regions(width: i32, height: i32, open: impl Fn(IVec2) -> Option<i32>) -> Vec<u32> {
    let mut region = vec![0u32; (width * height) as usize];
    let mut next = 0;
    let mut stack = Vec::new();
    for start in 0..width * height {
        let cell = IVec2::new(start % width, start / width);
        if region[start as usize] != 0 || open(cell).is_none() {
            continue;
        }
        next += 1;
        region[start as usize] = next;
        stack.push(cell);
        while let Some(cell) = stack.pop() {
            let h = open(cell).unwrap_or(0);
            for d in [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y, IVec2::ONE, IVec2::NEG_ONE, IVec2::new(1, -1), IVec2::new(-1, 1)] {
                let n = cell + d;
                if !(0..width).contains(&n.x) || !(0..height).contains(&n.y) {
                    continue;
                }
                let i = (n.y * width + n.x) as usize;
                if region[i] == 0 && open(n).is_some_and(|nh| (nh - h).abs() <= STEP) {
                    region[i] = next;
                    stack.push(n);
                }
            }
        }
    }
    region
}

/// Where a dash of `steps` cells along `dir` lands, and the cells it leaps from and onto.
/// It lands only where its caster could have walked, at most `DASH_CLIMB` up, and leaps up to
/// `LEAP` cells of anything else but water.
pub fn dash(from: IVec2, dir: Vec2, steps: i32, ground: impl Fn(IVec2) -> Ground) -> (IVec2, Option<(IVec2, IVec2)>) {
    let Ground::Open { height: mut stand, region } = ground(from) else { return (from, None) };
    let len = dir.length();
    if len < 1e-3 || steps <= 0 {
        return (from, None);
    }
    let unit = dir / len;
    let (mut last, mut seen) = (from, from);
    let (mut over, mut leap) = (0, None);
    for step in 1..=steps {
        let cell = from + (unit * step as f32).round().as_ivec2();
        if cell == seen {
            continue;
        }
        seen = cell;
        match ground(cell) {
            Ground::Open { height, region: r } if r == region && height - stand <= DASH_CLIMB => {
                if over > 0 {
                    let start = leap.map_or(last, |(start, _)| start);
                    leap = Some((start, cell));
                }
                (last, stand, over) = (cell, height, 0);
            }
            Ground::Water => break,
            _ if over < LEAP => over += 1,
            _ => break,
        }
    }
    (last, leap)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of cells from `x = 0`: `.` ground, a digit ground that many 10s up, `p` ground no walk
    /// reaches, `#` obstacle, `~` water.
    fn row(cells: &'static str) -> impl Fn(IVec2) -> Ground {
        move |c: IVec2| match cells.as_bytes().get(c.x as usize).filter(|_| c.y == 0 && c.x >= 0) {
            Some(b'.') => Ground::Open { height: 0, region: 1 },
            Some(&d @ b'0'..=b'9') => Ground::Open { height: i32::from(d - b'0') * 10, region: 1 },
            Some(b'p') => Ground::Open { height: 0, region: 2 },
            Some(b'~') => Ground::Water,
            _ => Ground::Obstacle,
        }
    }

    fn dash_row(cells: &'static str) -> (i32, Option<(i32, i32)>) {
        let (end, leap) = dash(IVec2::ZERO, Vec2::X, 10, row(cells));
        (end.x, leap.map(|(a, b)| (a.x, b.x)))
    }

    #[test]
    fn dash_leaps_thin_obstacles_and_stops_at_thick_ones() {
        assert_eq!(dash_row("............"), (10, None));
        assert_eq!(dash_row("..#........."), (10, Some((1, 3))));
        assert_eq!(dash_row("..####......"), (10, Some((1, 6))));
        assert_eq!(dash_row("..#####....."), (1, None));
        assert_eq!(dash_row("..#..##....."), (10, Some((1, 7))));
        assert_eq!(dash_row(".........###"), (8, None));
    }

    #[test]
    fn dash_stops_at_water_and_lands_only_where_walkable() {
        assert_eq!(dash_row("...~........"), (2, None));
        assert_eq!(dash_row("..#p#......."), (10, Some((1, 5))));
        assert_eq!(dash_row("..#ppppp...."), (1, None));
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
}
