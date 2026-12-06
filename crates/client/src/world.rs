use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use anyhow::{Context, Result};
use glam::{IVec2, Vec2};
use tq::Vfs;
use tq::map::{DMap, Puzzle, ani, game_maps, scene};

pub struct Sprite {
    pub pos: Vec2,
    pub frames: Vec<String>,
    pub interval: u32,
    pub base: Base,
    /// Scene parts host the roles standing on their base; covers don't.
    pub part: bool,
}

pub struct MapEffect {
    pub name: String,
    pub pos: Vec2,
    pub base: Base,
}

pub struct World {
    pub width: i32,
    pub height: i32,
    blocked: Vec<bool>,
    altitude: Vec<i16>,
    /// The map's own altitude, before scene parts stack bridges and stairs on it.
    ground: Vec<i16>,
    pub tile_px: f32,
    pub tile_origin: Vec2,
    pub tiles_w: i32,
    pub tiles_h: i32,
    pub tiles: Vec<Option<String>>,
    pub sprites: Vec<Sprite>,
    pub effects: Vec<MapEffect>,
}

impl World {
    pub fn load(vfs: &Vfs, id: u32) -> Result<Self> {
        let maps = game_maps(&vfs.read("ini/GameMap.dat").context("no GameMap.dat")?)?;
        let info = maps
            .iter()
            .find(|m| m.id == id)
            .with_context(|| format!("no map {id}"))?;
        let dmap = DMap::load(
            &vfs.read(&info.file)
                .with_context(|| format!("no {}", info.file))?,
        )?;
        let puzzle = Puzzle::parse(
            &vfs.read(&dmap.puzzle)
                .with_context(|| format!("no {}", dmap.puzzle))?,
        )?;
        let mut anis = AniCache {
            vfs,
            files: HashMap::new(),
        };

        let (width, height) = (dmap.width as i32, dmap.height as i32);
        let mut blocked: Vec<bool> = dmap.cells.iter().map(|c| c.access != 0).collect();
        let ground: Vec<i16> = dmap.cells.iter().map(|c| c.altitude).collect();
        let mut altitude = ground.clone();

        let tile_px = info.puzzle_size as f32;
        let (tiles_w, tiles_h) = (puzzle.width as i32, puzzle.height as i32);
        let (bg_w, bg_h) = (tiles_w as f32 * tile_px, tiles_h as f32 * tile_px);
        let odd = if height % 2 == 1 { 16.0 } else { 0.0 };
        let tile_origin = Vec2::new(
            32.0 * width as f32 - bg_w / 2.0,
            16.0 * height as f32 - bg_h / 2.0 + odd,
        );
        let puzzle_ani = puzzle.ani.clone();
        let tiles = puzzle
            .tiles
            .iter()
            .map(|&t| {
                (t != u16::MAX).then(|| {
                    anis.frames(&puzzle_ani, &format!("puzzle{t}"))?
                        .first()
                        .cloned()
                })?
            })
            .collect();

        let to_world = |x: i32, y: i32| cell_to_world(width, IVec2::new(x, y));
        let mut sprites = Vec::new();
        for terrain in &dmap.terrains {
            let Some(parts) = vfs.read(&terrain.scene).and_then(|d| scene(&d).ok()) else {
                continue;
            };
            for part in parts {
                let (cx, cy) = (terrain.x + part.cell.0, terrain.y + part.cell.1);
                for (i, &(access, _, alt)) in part.cells.iter().enumerate() {
                    let (x, y) = (cx - i as i32 % part.base.0, cy - i as i32 / part.base.0);
                    if (0..width).contains(&x) && (0..height).contains(&y) {
                        let at = (y * width + x) as usize;
                        blocked[at] = access != 0;
                        altitude[at] = alt as i16;
                    }
                }
                if let Some(frames) = anis.frames(&part.ani, &part.section) {
                    sprites.push(Sprite {
                        pos: to_world(cx, cy)
                            + Vec2::new(part.offset.0 as f32, part.offset.1 as f32),
                        frames,
                        interval: part.interval,
                        base: Base::new(cx, cy, part.base),
                        part: true,
                    });
                }
            }
        }
        for c in &dmap.covers {
            if let Some(frames) = anis.frames(&c.ani, &c.section) {
                sprites.push(Sprite {
                    pos: to_world(c.x, c.y) - Vec2::new(c.offset.0 as f32, c.offset.1 as f32),
                    frames,
                    interval: c.interval,
                    base: Base::new(c.x, c.y, c.base),
                    part: false,
                });
            }
        }

        let effects = dmap
            .effects
            .into_iter()
            .map(|e| {
                let pos = Vec2::new(e.x as f32, e.y as f32);
                let cell = world_to_cell(width, pos);
                MapEffect {
                    name: e.name,
                    pos,
                    base: Base::new(cell.x, cell.y, (1, 1)),
                }
            })
            .collect();

        Ok(Self {
            width,
            height,
            blocked,
            altitude,
            ground,
            tile_px,
            tile_origin,
            tiles_w,
            tiles_h,
            tiles,
            sprites,
            effects,
        })
    }

    pub fn cell_to_world(&self, c: IVec2) -> Vec2 {
        cell_to_world(self.width, c)
    }

    pub fn world_to_cell(&self, p: Vec2) -> IVec2 {
        world_to_cell(self.width, p)
    }

    fn at(&self, c: IVec2) -> Option<usize> {
        ((0..self.width).contains(&c.x) && (0..self.height).contains(&c.y))
            .then(|| (c.y * self.width + c.x) as usize)
    }

    pub fn walkable(&self, c: IVec2) -> bool {
        self.at(c).is_some_and(|i| !self.blocked[i])
    }

    pub fn altitude(&self, c: IVec2) -> i32 {
        self.at(c).map_or(0, |i| self.altitude[i] as i32)
    }

    /// Height of a bridge or stair above the map's own ground, in pixels.
    pub fn stacked(&self, c: IVec2) -> i32 {
        self.at(c)
            .map_or(0, |i| (self.altitude[i] - self.ground[i]) as i32)
    }

    pub fn can_step(&self, from: IVec2, to: IVec2) -> bool {
        self.walkable(to) && (self.altitude(to) - self.altitude(from)).abs() <= 25
    }

    /// The cell with the highest ground on the line to `to`.
    pub fn highest(&self, from: IVec2, to: IVec2) -> IVec2 {
        line(from, to)
            .into_iter()
            .rev()
            .max_by_key(|&c| self.altitude(c))
            .unwrap_or(from)
    }

    /// A jump may climb at most 200 over the highest ground it crosses, up to 16 cells.
    fn can_jump(&self, from: IVec2, to: IVec2) -> bool {
        to != from
            && (to - from).as_vec2().length().round() <= JUMP_RANGE
            && self.walkable(to)
            && self.altitude(self.highest(from, to)) - self.altitude(from) <= 200
    }

    /// Where a jump toward `target` lands: the target itself, or the farthest cell that can
    /// be reached in its direction, or a neighbour of a blocked cell on the way.
    pub fn jump_target(&self, from: IVec2, target: IVec2) -> Option<IVec2> {
        if self.can_jump(from, target) {
            return Some(target);
        }
        let d = (target - from).as_vec2();
        let end = if d.length() > JUMP_RANGE {
            from + (d * JUMP_RANGE / d.length()).round().as_ivec2()
        } else {
            target
        };
        for c in line(from, end).into_iter().rev() {
            if self.can_jump(from, c) {
                return Some(c);
            }
            let side = [IVec2::X, IVec2::NEG_X, IVec2::Y, IVec2::NEG_Y]
                .map(|o| c + o)
                .into_iter()
                .filter(|&n| self.can_jump(from, n))
                .min_by_key(|&n| (n - target).length_squared());
            if side.is_some() {
                return side;
            }
        }
        None
    }

    pub fn nearest_walkable(&self, c: IVec2) -> IVec2 {
        for r in 0..64 {
            for dy in -r..=r {
                for dx in -r..=r {
                    let p = c + IVec2::new(dx, dy);
                    if (dx.abs() == r || dy.abs() == r) && self.walkable(p) {
                        return p;
                    }
                }
            }
        }
        c
    }

    /// 8-way A*; when the goal can't be reached, the path to the closest cell found.
    pub fn path(&self, from: IVec2, to: IVec2) -> Vec<IVec2> {
        const DIRS: [IVec2; 8] = [
            IVec2::new(1, 0),
            IVec2::new(-1, 0),
            IVec2::new(0, 1),
            IVec2::new(0, -1),
            IVec2::new(1, 1),
            IVec2::new(-1, -1),
            IVec2::new(1, -1),
            IVec2::new(-1, 1),
        ];
        let h = |c: IVec2| {
            let d = (c - to).abs();
            10 * d.x.max(d.y) + 4 * d.x.min(d.y)
        };
        let mut open = BinaryHeap::from([Reverse((h(from), 0, from.x, from.y))]);
        let mut came: HashMap<IVec2, (IVec2, i32)> = HashMap::from([(from, (from, 0))]);
        let mut best = (h(from), from);
        while let Some(Reverse((_, g, x, y))) = open.pop() {
            let c = IVec2::new(x, y);
            if c == to || came.len() > 20_000 {
                break;
            }
            if came[&c].1 < g {
                continue;
            }
            for (i, d) in DIRS.iter().enumerate() {
                let n = c + *d;
                let ng = g + if i < 4 { 10 } else { 14 };
                if !self.can_step(c, n) || came.get(&n).is_some_and(|&(_, og)| og <= ng) {
                    continue;
                }
                came.insert(n, (c, ng));
                if h(n) < best.0 {
                    best = (h(n), n);
                }
                open.push(Reverse((ng + h(n), ng, n.x, n.y)));
            }
        }
        let mut c = if came.contains_key(&to) { to } else { best.1 };
        let mut path = Vec::new();
        while c != from {
            path.push(c);
            c = came[&c].0;
        }
        path.reverse();
        path
    }
}

pub const JUMP_RANGE: f32 = 16.0;

/// The client's line of cells from `from` (left out) to `to`.
fn line(from: IVec2, to: IVec2) -> Vec<IVec2> {
    let d = to - from;
    let steep = d.x.abs() <= d.y.abs();
    let (major, minor) = if steep { (d.y, d.x) } else { (d.x, d.y) };
    let n = major.abs();
    (1..=n)
        .map(|k| {
            let m = (minor.signum() * n + 2 * minor * k) / (2 * n);
            let a = major.signum() * k;
            from + if steep { IVec2::new(m, a) } else { IVec2::new(a, m) }
        })
        .collect()
}

pub fn cell_to_world(width: i32, c: IVec2) -> Vec2 {
    Vec2::new(
        (32 * (c.x - c.y) + 32 * width) as f32,
        (16 * (c.x + c.y) + 16) as f32,
    )
}

fn world_to_cell(width: i32, p: Vec2) -> IVec2 {
    let a = (p.x - 32.0 * width as f32) / 32.0;
    let b = (p.y - 16.0) / 16.0;
    IVec2::new(
        ((a + b) / 2.0).round() as i32,
        ((b - a) / 2.0).round() as i32,
    )
}

/// A map object's base: cells x in (x − w, x], y in (y − h, y].
#[derive(Clone, Copy)]
pub struct Base {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Base {
    pub fn new(x: i32, y: i32, (w, h): (i32, i32)) -> Self {
        Self {
            x,
            y,
            w: w.max(1),
            h: h.max(1),
        }
    }

    pub fn contains(&self, c: IVec2) -> bool {
        c.x <= self.x && c.y <= self.y && c.x > self.x - self.w && c.y > self.y - self.h
    }

    /// The client's rule: a base wholly past the other on x, then on y, is in front;
    /// overlapping ones go by x + y.
    fn before(&self, o: &Base) -> bool {
        if o.x - o.w >= self.x {
            return true;
        }
        if self.x - self.w >= o.x {
            return false;
        }
        if o.y - o.h >= self.y {
            return true;
        }
        if self.y - self.h >= o.y {
            return false;
        }
        self.x + self.y < o.x + o.y
    }
}

/// Draw order: each base goes after the last one it must follow, starting from x + y order.
pub fn order(bases: &[Base]) -> Vec<usize> {
    let mut start: Vec<usize> = (0..bases.len()).collect();
    start.sort_by_key(|&i| (bases[i].x + bases[i].y, bases[i].x));
    let mut out: Vec<usize> = Vec::with_capacity(bases.len());
    for i in start {
        let at = out
            .iter()
            .rposition(|&j| bases[j].before(&bases[i]))
            .map_or(0, |p| p + 1);
        out.insert(at, i);
    }
    out
}

struct AniCache<'a> {
    vfs: &'a Vfs,
    files: HashMap<String, HashMap<String, Vec<String>>>,
}

impl AniCache<'_> {
    fn frames(&mut self, file: &str, section: &str) -> Option<Vec<String>> {
        let key = file.to_ascii_lowercase();
        if !self.files.contains_key(&key) {
            let parsed = self.vfs.read(file).map(|d| ani(&d)).unwrap_or_default();
            self.files.insert(key.clone(), parsed);
        }
        self.files[&key]
            .get(&section.to_ascii_lowercase())
            .filter(|f| !f.is_empty())
            .cloned()
    }
}
