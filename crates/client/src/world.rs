use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use anyhow::{Context, Result};
use glam::{IVec2, Vec2};
use tq::Vfs;
use tq::map::{DMap, Puzzle, ani, game_maps, map_relations, scene};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portal {
    pub cell: IVec2,
    pub dest_map: u32,
    pub dest_cell: IVec2,
}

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
    pub id: u32,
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
    pub portals: Vec<Portal>,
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

        let mut effects: Vec<MapEffect> = dmap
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
        // `CTerrainLayer::LoadDataPassage` spawns the "Exit" 3D effect at every DMap portal.
        effects.extend(dmap.portals.iter().map(|p| MapEffect {
            name: "Exit".into(),
            pos: to_world(p.x, p.y),
            base: Base::new(p.x, p.y, (1, 1)),
        }));

        let relations = vfs
            .read("ini/MapRelationInfo.ini")
            .map(|d| map_relations(&d))
            .unwrap_or_default();
        let rel_by_key: HashMap<(u32, u32), &tq::map::MapRelation> = relations
            .iter()
            .map(|r| ((r.map_id, r.index), r))
            .collect();
        let portals = dmap
            .portals
            .iter()
            .filter_map(|p| {
                let rel = rel_by_key.get(&(id, p.index))?;
                let dest = rel_by_key.get(&(rel.link_map_id, rel.link_index))?;
                Some(Portal {
                    cell: IVec2::new(p.x, p.y),
                    dest_map: rel.link_map_id,
                    dest_cell: IVec2::new(dest.x, dest.y),
                })
            })
            .collect();

        Ok(Self {
            id,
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
            portals,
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

    /// `CHero::ProcessChgMap` checks the 3×3 square around the hero for a DMap portal.
    /// Requiring entry into that square (or stepping onto the portal cell itself) stops a
    /// landing cell adjacent to the return portal (e.g. Twin City 68,351) from bouncing back.
    pub fn portal(&self, from: IVec2, to: IVec2) -> Option<Portal> {
        let near = |c: IVec2, p: IVec2| (c - p).abs().max_element() <= 1;
        self.portals
            .iter()
            .copied()
            .find(|p| near(to, p.cell) && (!near(from, p.cell) || to == p.cell))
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
        self.path_within(from, to, 0)
    }

    pub fn path_within(&self, from: IVec2, to: IVec2, range: i32) -> Vec<IVec2> {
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
        let Some(start_i) = self.at(from) else {
            return Vec::new();
        };
        let n = (self.width * self.height) as usize;
        let mut g_score = vec![i32::MAX; n];
        let mut parent = vec![u32::MAX; n];
        let h = |c: IVec2| {
            let d = ((c - to).abs() - IVec2::splat(range)).max(IVec2::ZERO);
            10 * d.x.max(d.y) + 4 * d.x.min(d.y)
        };
        if h(from) == 0 {
            return Vec::new();
        }
        g_score[start_i] = 0;
        parent[start_i] = start_i as u32;
        let mut open = BinaryHeap::from([Reverse((h(from), 0, from.x, from.y))]);
        let mut best = (h(from), from);
        while let Some(Reverse((f, g, x, y))) = open.pop() {
            let c = IVec2::new(x, y);
            let ci = (y * self.width + x) as usize;
            if g_score[ci] < g {
                continue;
            }
            if f == g {
                best = (0, c);
                break;
            }
            for (i, d) in DIRS.iter().enumerate() {
                let nb = c + *d;
                let Some(ni) = self.at(nb) else { continue };
                let ng = g + if i < 4 { 10 } else { 14 };
                if !self.can_step(c, nb) || g_score[ni] <= ng {
                    continue;
                }
                g_score[ni] = ng;
                parent[ni] = ci as u32;
                let nh = h(nb);
                if nh < best.0 {
                    best = (nh, nb);
                }
                open.push(Reverse((ng + nh, ng, nb.x, nb.y)));
            }
        }
        let mut c = best.1;
        let mut path = Vec::new();
        while c != from {
            path.push(c);
            let p = parent[(c.y * self.width + c.x) as usize] as i32;
            c = IVec2::new(p % self.width, p / self.width);
        }
        path.reverse();
        path
    }
}

/// Box-filters the map's ground tiles into one whole-map image for the minimap.
pub fn bake_minimap(vfs: &Vfs, tiles_w: i32, tiles_h: i32, tiles: &[Option<String>]) -> tq::tex::Rgba {
    let (tw, th) = (tiles_w.max(1) as u32, tiles_h.max(1) as u32);
    let s = (1024 / tw.max(th)).clamp(4, 32);
    let mut unique: Vec<&str> = tiles.iter().filter_map(|t| t.as_deref()).collect();
    unique.sort_unstable();
    unique.dedup();

    let jobs = std::sync::Mutex::new(unique.into_iter());
    let decoded = std::sync::Mutex::new(HashMap::<&str, Vec<u8>>::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(path) = jobs.lock().unwrap().next() {
                    if let Some(img) = vfs.read(path).and_then(|d| tq::tex::decode(&d).ok())
                        && img.width > 0
                        && img.height > 0
                    {
                        decoded.lock().unwrap().insert(path, downsample_tile(&img, s));
                    }
                }
            });
        }
    });
    let decoded = decoded.into_inner().unwrap();

    let (w, h) = (tw * s, th * s);
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    for ty in 0..th {
        for tx in 0..tw {
            let Some(path) = tiles[(ty * tw + tx) as usize].as_deref() else {
                continue;
            };
            let Some(block) = decoded.get(path) else {
                continue;
            };
            for y in 0..s {
                let dst = (((ty * s + y) * w + tx * s) * 4) as usize;
                let src = (y * s * 4) as usize;
                pixels[dst..dst + (s * 4) as usize].copy_from_slice(&block[src..src + (s * 4) as usize]);
            }
        }
    }
    tq::tex::Rgba { width: w, height: h, pixels }
}

fn downsample_tile(img: &tq::tex::Rgba, s: u32) -> Vec<u8> {
    let mut out = vec![0u8; (s * s * 4) as usize];
    let (w, h) = (img.width, img.height);
    for oy in 0..s {
        let (y0, y1) = (oy * h / s, ((oy + 1) * h / s).max(oy * h / s + 1));
        for ox in 0..s {
            let (x0, x1) = (ox * w / s, ((ox + 1) * w / s).max(ox * w / s + 1));
            let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    r += img.pixels[i] as u32;
                    g += img.pixels[i + 1] as u32;
                    b += img.pixels[i + 2] as u32;
                    a += img.pixels[i + 3] as u32;
                    n += 1;
                }
            }
            let o = ((oy * s + ox) * 4) as usize;
            out[o..o + 4].copy_from_slice(&[(r / n) as u8, (g / n) as u8, (b / n) as u8, (a / n) as u8]);
        }
    }
    out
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn melee_path_stops_at_the_cheapest_reachable_neighbor() {
        let mut world = World {
            id: 0,
            width: 5,
            height: 5,
            blocked: vec![false; 25],
            altitude: vec![0; 25],
            ground: vec![0; 25],
            tile_px: 0.0,
            tile_origin: Vec2::ZERO,
            tiles_w: 0,
            tiles_h: 0,
            tiles: vec![],
            sprites: vec![],
            effects: vec![],
            portals: vec![],
        };
        let mob = IVec2::new(3, 2);
        let start = IVec2::new(1, 2);
        let adjacent = IVec2::new(2, 2);
        assert_eq!(world.path(start, mob), [adjacent, mob]);
        assert_eq!(world.path_within(start, mob, 1), [adjacent]);
        assert!(world.path_within(adjacent, mob, 1).is_empty());

        let blocked = world.at(adjacent).unwrap();
        world.blocked[blocked] = true;
        assert_eq!(world.path_within(start, mob, 1), [IVec2::new(2, 1)]);
    }

    #[test]
    fn client_portals_resolve_and_trigger() {
        let root = PathBuf::from(std::env::var("HOME").unwrap_or_default())
            .join("Developer/co-clients/win/5939");
        if !root.join("c3.wdf").exists() {
            return;
        }
        let vfs = Vfs::open(&root).unwrap();

        let tc = World::load(&vfs, 1002).unwrap();
        let job = tc
            .portal(IVec2::new(275, 289), IVec2::new(274, 288))
            .expect("Twin City -> Job Center portal");
        assert_eq!(job.dest_map, 1004);
        assert_eq!(job.dest_cell, IVec2::new(51, 70));

        let stable = tc
            .portal(IVec2::new(256, 289), IVec2::new(255, 288))
            .expect("Twin City -> Stable portal");
        assert_eq!(stable.dest_map, 1006);
        assert_eq!(stable.dest_cell, IVec2::new(37, 31));

        // Landing cell 68,351 is adjacent to Desert portal 67,350: leaving it does not bounce,
        // stepping onto the portal cell itself still enters.
        assert!(tc.portal(IVec2::new(68, 351), IVec2::new(69, 351)).is_none());
        assert!(tc.portal(IVec2::new(68, 351), IVec2::new(67, 351)).is_none());
        let desert = tc
            .portal(IVec2::new(68, 351), IVec2::new(67, 350))
            .expect("Twin City -> Desert portal");
        assert_eq!(desert.dest_map, 1000);

        let jc = World::load(&vfs, 1004).unwrap();
        let back_jc = jc
            .portal(IVec2::new(51, 71), IVec2::new(51, 72))
            .expect("Job Center -> Twin City portal");
        assert_eq!(back_jc.dest_map, 1002);
        assert_eq!(back_jc.dest_cell, IVec2::new(276, 294));

        let st = World::load(&vfs, 1006).unwrap();
        let back_st = st
            .portal(IVec2::new(39, 31), IVec2::new(40, 31))
            .expect("Stable -> Twin City portal");
        assert_eq!(back_st.dest_map, 1002);
        assert_eq!(back_st.dest_cell, IVec2::new(258, 290));
    }
}
