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
    pub depth: i32,
}

pub struct World {
    pub id: u32,
    pub width: i32,
    pub height: i32,
    blocked: Vec<bool>,
    altitude: Vec<i16>,
    pub tile_px: f32,
    pub tile_origin: Vec2,
    pub tiles_w: i32,
    pub tiles_h: i32,
    pub tiles: Vec<Option<String>>,
    pub sprites: Vec<Sprite>,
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
        let mut altitude: Vec<i16> = dmap.cells.iter().map(|c| c.altitude).collect();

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
                        depth: depth(cx, cy, part.base),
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
                    depth: depth(c.x, c.y, c.base),
                });
            }
        }
        sprites.sort_by_key(|s| s.depth);

        Ok(Self {
            id,
            width,
            height,
            blocked,
            altitude,
            tile_px,
            tile_origin,
            tiles_w,
            tiles_h,
            tiles,
            sprites,
        })
    }

    pub fn cell_to_world(&self, c: IVec2) -> Vec2 {
        cell_to_world(self.width, c)
    }

    pub fn world_to_cell(&self, p: Vec2) -> IVec2 {
        let a = (p.x - 32.0 * self.width as f32) / 32.0;
        let b = (p.y - 16.0) / 16.0;
        IVec2::new(
            ((a + b) / 2.0).round() as i32,
            ((b - a) / 2.0).round() as i32,
        )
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

    pub fn can_step(&self, from: IVec2, to: IVec2) -> bool {
        self.walkable(to) && (self.altitude(to) - self.altitude(from)).abs() <= 25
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

pub fn cell_to_world(width: i32, c: IVec2) -> Vec2 {
    Vec2::new(
        (32 * (c.x - c.y) + 32 * width) as f32,
        (16 * (c.x + c.y) + 16) as f32,
    )
}

/// Sort key for the interactive layer: twice the base's centre on x + y.
pub fn depth(x: i32, y: i32, base: (i32, i32)) -> i32 {
    2 * (x + y) - (base.0.max(1) - 1) - (base.1.max(1) - 1)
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
