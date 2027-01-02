use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};
use glam::{IVec2, Vec2};
use net::MapId;
use tq::Vfs;
use tq::map::{DMap, Puzzle, ani, scene};

use crate::gfx::Water;

/// How much higher than usual a jump goes to clear a wall, in steps of 8 pixels.
const RISE: u32 = 25;

/// Another role the hero walks round: where it stands, in cells (`World::cell_at`), and whether
/// the hero may pass through it once there's no way round (a hero or an NPC, not a monster).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub at: Vec2,
    pub soft: bool,
}

/// How near two roles' middles come, in cells: each fills its own cell, and one walks between
/// two that stand a cell apart.
pub const GAP: f32 = 0.9;
/// How wide of a role a planned way keeps: a little more than `GAP`, so walking it never rubs.
const CLEARANCE: f32 = 0.95;
/// Searches keep off the roles this near the hero, in cells; those farther will have moved on.
pub const NEAR: i32 = 12;
/// What a way through a hero or NPC costs a search, as so many straight steps (10 each): it goes
/// round them when it can.
const THROUGH: i32 = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Portal {
    pub cell: IVec2,
    pub dest_map: MapId,
    pub dest_cell: IVec2,
}

pub struct Sprite {
    pub pos: Vec2,
    pub frames: Vec<String>,
    pub interval: u32,
    pub base: Base,
    /// Scene parts host the roles standing on their base; covers don't.
    pub part: bool,
    /// What one can walk on, as a bridge: it is ground to all that stands or lies there.
    pub deck: bool,
    pub plant: Option<crate::air::Plant>,
    pub shape: OnceLock<Arc<Shape>>,
}

/// Shared wall hit-mask cache keyed by texture path so repeated wall sprites decode once.
fn cached_shape(vfs: &Vfs, path: &str) -> Arc<Shape> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Shape>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(shape) = cache.lock().unwrap().get(path) {
        return Arc::clone(shape);
    }
    let shape = Arc::new(
        vfs.picture(path)
            .map(|img| Shape::new(&img))
            .unwrap_or_default(),
    );
    cache
        .lock()
        .unwrap()
        .insert(path.to_owned(), Arc::clone(&shape));
    shape
}

/// Flat CSR 2D spatial grid (512 px cells) for fast viewport and jump queries.
#[derive(Default)]
struct SpatialGrid {
    origin: Vec2,
    cols: usize,
    rows: usize,
    offsets: Vec<u32>,
    indices: Vec<u32>,
}

impl SpatialGrid {
    const CELL: f32 = 512.0;

    fn build(positions: impl ExactSizeIterator<Item = Vec2> + Clone) -> Self {
        let len = positions.len();
        if len == 0 {
            return Self::default();
        }
        let (mut min, mut max) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
        for p in positions.clone() {
            min = min.min(p);
            max = max.max(p);
        }
        let origin = (min / Self::CELL).floor() * Self::CELL;
        let span = ((max - origin) / Self::CELL).floor().as_ivec2() + IVec2::ONE;
        let cols = (span.x.max(1) as usize).min(256);
        let rows = (span.y.max(1) as usize).min(256);
        let cell_of = |p: Vec2| {
            let rel = ((p - origin) / Self::CELL).floor().as_ivec2();
            let cx = rel.x.clamp(0, cols as i32 - 1) as usize;
            let cy = rel.y.clamp(0, rows as i32 - 1) as usize;
            cy * cols + cx
        };
        let mut counts = vec![0u32; cols * rows];
        for p in positions.clone() {
            counts[cell_of(p)] += 1;
        }
        let mut offsets = Vec::with_capacity(cols * rows + 1);
        let mut total = 0u32;
        for c in counts {
            offsets.push(total);
            total += c;
        }
        offsets.push(total);
        let mut cursor = offsets[..cols * rows].to_vec();
        let mut indices = vec![0u32; len];
        for (i, p) in positions.enumerate() {
            let cell = cell_of(p);
            let slot = cursor[cell] as usize;
            indices[slot] = i as u32;
            cursor[cell] += 1;
        }
        Self {
            origin,
            cols,
            rows,
            offsets,
            indices,
        }
    }

    fn query(&self, min: Vec2, max: Vec2, out: &mut Vec<usize>) {
        out.clear();
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        let lo = ((min - self.origin) / Self::CELL).floor().as_ivec2();
        let hi = ((max - self.origin) / Self::CELL).floor().as_ivec2();
        if hi.x < 0 || hi.y < 0 || lo.x >= self.cols as i32 || lo.y >= self.rows as i32 {
            return;
        }
        let x0 = lo.x.max(0) as usize;
        let y0 = lo.y.max(0) as usize;
        let x1 = hi.x.min(self.cols as i32 - 1) as usize;
        let y1 = hi.y.min(self.rows as i32 - 1) as usize;
        for cy in y0..=y1 {
            let row = cy * self.cols;
            let start = self.offsets[row + x0] as usize;
            let end = self.offsets[row + x1 + 1] as usize;
            out.extend(self.indices[start..end].iter().map(|&idx| idx as usize));
        }
        out.sort_unstable();
    }
}

/// Which of a picture's squares of `SQUARE` pixels are painted, row by row.
#[derive(Default)]
pub struct Shape {
    wide: usize,
    painted: Vec<bool>,
}

const SQUARE: usize = 8;

impl Shape {
    fn new(img: &tq::tex::Rgba) -> Self {
        let (w, h) = (img.width as usize, img.height as usize);
        let alpha = |x, y| img.pixels[(y * w + x) * 4 + 3];
        let middles = |n| (SQUARE / 2..n).step_by(SQUARE);
        Self {
            wide: middles(w).count(),
            painted: middles(h)
                .flat_map(|y| middles(w).map(move |x| alpha(x, y) > 128))
                .collect(),
        }
    }

    /// How many painted squares have their middle between two points of the picture.
    fn within(&self, min: Vec2, max: Vec2) -> usize {
        if self.wide == 0 {
            return 0;
        }
        let size = Vec2::new(self.wide as f32, (self.painted.len() / self.wide) as f32);
        let at = |p: Vec2| {
            (p / SQUARE as f32)
                .round()
                .clamp(Vec2::ZERO, size)
                .as_uvec2()
        };
        let (a, b) = (at(min), at(max));
        (a.y..b.y)
            .map(|y| {
                let row = y as usize * self.wide;
                let row = &self.painted[row + a.x as usize..row + b.x.max(a.x) as usize];
                row.iter().filter(|&&p| p).count()
            })
            .sum()
    }
}

/// A sprite that a jump begins on one side of and ends on the other: `behind` it or before it
/// until the share `at` of the jump.
pub struct Pass {
    pub sprite: usize,
    pub behind: bool,
    pub at: f32,
    /// Through a gate's front, not over it.
    pub through: bool,
}

/// How high a jump is after the share `t` of it, from its heights at take-off, landing and the top.
pub fn arc([start, end, peak]: [f32; 3], t: f32) -> f32 {
    let from = if t <= 0.5 { start } else { end };
    from + (peak - from) * (std::f32::consts::PI * t).sin()
}

pub struct MapEffect {
    pub name: String,
    pub pos: Vec2,
    pub base: Base,
}

/// A puzzle drawn behind the ground, through its gaps (`CSceneLayer`).
pub struct Back {
    /// Its top-left while the view is on the map's middle.
    pub origin: Vec2,
    /// How far it follows the view.
    pub follow: Vec2,
    /// World pixels a millisecond it scrolls by itself, wrapping around.
    pub roll: Vec2,
    pub tiles_w: i32,
    pub tiles_h: i32,
    pub tiles: Vec<Option<String>>,
}

pub struct World {
    pub id: MapId,
    pub width: i32,
    pub height: i32,
    blocked: Vec<bool>,
    surface: Vec<u16>,
    water: Vec<u8>,
    /// One bit per cell for the viewport and per-sprite reflection tests.
    wet: Vec<u64>,
    altitude: Vec<i16>,
    /// The map's own altitude, before scene parts stack bridges and stairs on it.
    ground: Vec<i16>,
    /// `geo::landings`, once someone flies here.
    landings: OnceLock<Vec<Option<u32>>>,
    /// Where one can walk, once asked for.
    ways: OnceLock<Ways>,
    pub tile_px: f32,
    pub tile_origin: Vec2,
    pub tiles_w: i32,
    pub tiles_h: i32,
    pub tiles: Vec<Option<String>>,
    pub backs: Vec<Back>,
    pub sprites: Vec<Sprite>,
    pub effects: Vec<MapEffect>,
    pub portals: Vec<Portal>,
    dmap_effects: usize,
    sprite_grid: SpatialGrid,
    effect_grid: SpatialGrid,
    /// What the graphics card gets of its water, if made ahead.
    water_picture: Option<Water>,
}

fn wet_bits(water: &[u8]) -> Vec<u64> {
    let mut wet = Vec::new();
    for (i, &coverage) in water.iter().enumerate() {
        if coverage != 0 {
            if wet.is_empty() {
                wet.resize(water.len().div_ceil(64), 0);
            }
            wet[i / 64] |= 1 << (i % 64);
        }
    }
    wet
}

/// A bridge (surface 15) and the bare strips beside it (0) hide the water they cross:
/// a run of them from water to water is water too.
fn span_bridges(width: usize, cells: &[tq::map::Cell], water: &mut [u8]) {
    let height = cells.len() / width;
    for (lines, length, line, step) in [(height, width, width, 1), (width, height, 1, width)] {
        for start in (0..lines).map(|l| l * line) {
            let mut bank = None;
            let mut bridge = false;
            for i in (0..length).map(|n| start + n * step) {
                match cells[i].surface {
                    1 => {
                        if let Some(bank) = bank.filter(|_| bridge) {
                            for j in (bank..i).step_by(step) {
                                water[j] = 255;
                            }
                        }
                        (bank, bridge) = (Some(i), false);
                    }
                    15 => bridge = true,
                    0 => {}
                    _ => bank = None,
                }
            }
        }
    }
}

// Some maps use ground or vegetation footprints in the middle of painted water.
// Keep those cells only where water encloses them. The shader checks the paint.
fn water_coverage(art: &str, width: usize, cells: &[tq::map::Cell]) -> Vec<u8> {
    let mut water: Vec<u8> = cells
        .iter()
        .map(|c| match (c.surface, art) {
            (1, _) | (15, "island") => 255,
            (0, "brave") | (19, "woods") => 192,
            (3, "island" | "p-arena") | (0, "desert") | (12, "faction") if c.access != 0 => 192,
            _ => 0,
        })
        .collect();
    span_bridges(width, cells, &mut water);
    if !matches!(art, "desert" | "brave" | "faction" | "p-arena" | "woods") {
        return water;
    }
    let mut land = Vec::new();
    // Flood inward from dry neighbours and the map boundary.
    for i in 0..water.len() {
        if water[i] != 192 {
            continue;
        }
        let x = i % width;
        if x == 0
            || x + 1 == width
            || i < width
            || i + width >= water.len()
            || [i - 1, i + 1, i - width, i + width]
                .iter()
                .any(|&j| water[j] == 0)
        {
            land.push(i);
        }
    }
    for &i in &land {
        water[i] = 0;
    }
    while let Some(i) = land.pop() {
        // All boundary cells are dry or water by now, so a row cannot wrap.
        for j in [i.wrapping_sub(1), i + 1, i.wrapping_sub(width), i + width] {
            if water.get(j) == Some(&192) {
                water[j] = 0;
                land.push(j);
            }
        }
    }
    // The narrow inlet at (361, 208) fails the shader's wide blue-area test.
    if art == "woods" {
        for coverage in &mut water {
            if *coverage == 192 {
                *coverage = 255;
            }
        }
    }
    water
}

impl World {
    pub fn load(vfs: &Vfs, id: MapId) -> Result<Self> {
        let (info, mut dmap) = DMap::find(vfs, &id.get().art)?;
        let puzzle = Puzzle::parse(
            &vfs.read(&dmap.puzzle)
                .with_context(|| format!("no {}", dmap.puzzle))?,
        )?;
        let mut anis = AniCache {
            vfs,
            files: HashMap::new(),
        };

        let (width, height) = (dmap.width as i32, dmap.height as i32);
        let ground: Vec<i16> = dmap.cells.iter().map(|c| c.altitude).collect();

        let tile_px = info.puzzle_size as f32;
        let (tiles_w, tiles_h) = (puzzle.width as i32, puzzle.height as i32);
        let (bg_w, bg_h) = (tiles_w as f32 * tile_px, tiles_h as f32 * tile_px);
        let odd = if height % 2 == 1 { 16.0 } else { 0.0 };
        let tile_origin = Vec2::new(
            32.0 * width as f32 - bg_w / 2.0,
            16.0 * height as f32 - bg_h / 2.0 + odd,
        );
        let mut key_buf = String::with_capacity(16);
        let tiles = puzzle
            .tiles
            .iter()
            .map(|&t| {
                (t != u16::MAX).then(|| {
                    key_buf.clear();
                    let _ = write!(&mut key_buf, "puzzle{t}");
                    anis.first(&puzzle.ani, &key_buf)
                })?
            })
            .collect();

        let middle = Vec2::new(32.0 * width as f32, 16.0 * height as f32);
        let mut backs = Vec::new();
        for layer in std::mem::take(&mut dmap.layers) {
            let follow = Vec2::new(layer.move_rate.0 as f32, layer.move_rate.1 as f32) / 100.0;
            for path in layer.puzzles {
                let Some(back) = vfs.read(&path).and_then(|d| Puzzle::parse(&d).ok()) else {
                    continue;
                };
                let (w, h) = (back.width as i32, back.height as i32);
                let tiles = back
                    .tiles
                    .iter()
                    .map(|&t| {
                        (t != u16::MAX).then(|| {
                            key_buf.clear();
                            let _ = write!(&mut key_buf, "puzzle{t}");
                            anis.first(&back.ani, &key_buf)
                        })?
                    })
                    .collect();
                backs.push(Back {
                    origin: middle - Vec2::new(w as f32, h as f32) * tile_px / 2.0,
                    follow,
                    roll: Vec2::new(back.roll.0 as f32, back.roll.1 as f32) * follow / 1000.0,
                    tiles_w: w,
                    tiles_h: h,
                    tiles,
                });
            }
        }

        let to_world = |x: i32, y: i32| cell_to_world(width, IVec2::new(x, y));
        let mut sprites = Vec::new();
        for terrain in std::mem::take(&mut dmap.terrains) {
            let Some(parts) = vfs.read(&terrain.scene).and_then(|d| scene(&d).ok()) else {
                continue;
            };
            for part in parts {
                let (cx, cy) = (terrain.x + part.cell.0, terrain.y + part.cell.1);
                dmap.stamp(cx, cy, &part);
                if let Some(frames) = anis.frames(&part.ani, &part.section) {
                    sprites.push(Sprite {
                        pos: to_world(cx, cy)
                            + Vec2::new(part.offset.0 as f32, part.offset.1 as f32),
                        frames,
                        interval: part.interval,
                        base: Base::new(cx, cy, part.base),
                        part: true,
                        deck: false,
                        plant: None,
                        shape: OnceLock::new(),
                    });
                }
            }
        }
        for c in &dmap.covers {
            if let Some(frames) = anis.frames(&c.ani, &c.section) {
                sprites.push(Sprite {
                    plant: crate::air::Plant::new(&frames[0], c.offset),
                    pos: to_world(c.x, c.y) - Vec2::new(c.offset.0 as f32, c.offset.1 as f32),
                    frames,
                    interval: c.interval,
                    base: Base::new(c.x, c.y, c.base),
                    part: false,
                    deck: false,
                    shape: OnceLock::new(),
                });
            }
        }

        let cell = |x: i32, y: i32| {
            let inside = (0..width).contains(&x) && (0..height).contains(&y);
            inside.then(|| &dmap.cells[(y * width + x) as usize])
        };
        let open = |x, y| cell(x, y).is_some_and(|c| c.access == 0);
        for s in &mut sprites {
            let Base { x, y, w, h } = s.base;
            s.deck = if s.part {
                s.base.cells().any(|c| open(c.x, c.y))
            } else {
                // Planks painted as a cover along a bridge's far rail, with nobody behind it.
                w > 3
                    && h == 1
                    && (x - w + 1..=x).all(|x| {
                        let bridge = cell(x, y + 1).is_some_and(|c| c.surface == 15);
                        bridge && open(x, y + 1) && !open(x, y - 1)
                    })
            };
        }

        let effects: Vec<MapEffect> = std::mem::take(&mut dmap.effects)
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
        let dmap_effects = effects.len();

        let portals: Vec<Portal> = id
            .get()
            .exits
            .iter()
            .map(|e| Portal {
                cell: IVec2::from_array(e.at),
                dest_map: e.to,
                dest_cell: IVec2::from_array(e.land),
            })
            .collect();

        let surface: Vec<u16> = dmap.cells.iter().map(|c| c.surface).collect();
        let sprite_grid = SpatialGrid::build(sprites.iter().map(|s| s.pos));
        let mut world = Self {
            id,
            width,
            height,
            blocked: dmap.cells.iter().map(|c| c.access != 0).collect(),
            altitude: dmap.cells.iter().map(|c| c.altitude).collect(),
            surface,
            wet: Vec::new(),
            water: Vec::new(),
            ground,
            landings: OnceLock::new(),
            ways: OnceLock::new(),
            tile_px,
            tile_origin,
            tiles_w,
            tiles_h,
            tiles,
            backs,
            sprites,
            effects,
            portals: Vec::new(),
            dmap_effects,
            sprite_grid,
            effect_grid: SpatialGrid::default(),
            water_picture: None,
        };
        world.set_portals(portals);
        let water = || water_coverage(&id.get().art, width as usize, &dmap.cells);
        // So that the first way doesn't wait for it.
        let ways = || Ways::new(&world);
        #[cfg(not(target_arch = "wasm32"))]
        let (water, ways) = rayon::join(water, ways);
        #[cfg(target_arch = "wasm32")]
        let (water, ways) = (water(), ways());
        world.wet = wet_bits(&water);
        world.water = water;
        world.ways = ways.into();
        Ok(world)
    }

    /// The map with all that its first frame needs, for who has the time.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_ahead(vfs: &Vfs, id: MapId) -> Result<Self> {
        // On a thread of its own, as each frame waits for those that all else shares.
        rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()?
            .install(|| {
                let mut world = Self::load(vfs, id)?;
                world.water_picture = Some(world.take_water());
                Ok(world)
            })
    }

    pub fn take_water(&mut self) -> Water {
        self.water_picture.take().unwrap_or_else(|| {
            let size = (self.width as u32, self.height as u32);
            let sandstorm = self.id.get().sandstorm.is_some();
            Water::new(size, &self.water_mask(), sandstorm)
        })
    }

    /// Indices of sprites whose `pos` lies inside `[min, max]`, in ascending `sprites` order.
    pub fn sprites_in(&self, min: Vec2, max: Vec2, out: &mut Vec<usize>) {
        self.sprite_grid.query(min, max, out);
        out.retain(|&i| {
            let p = self.sprites[i].pos;
            p.cmpge(min).all() && p.cmple(max).all()
        });
    }

    /// Indices of map effects whose `pos` lies inside `[min, max]`, in ascending `effects` order.
    pub fn effects_in(&self, min: Vec2, max: Vec2, out: &mut Vec<usize>) {
        self.effect_grid.query(min, max, out);
        out.retain(|&i| {
            let p = self.effects[i].pos;
            p.cmpge(min).all() && p.cmple(max).all()
        });
    }

    /// Bridge sprites in draw order, each with its image path and offset from `tile_origin`.
    pub fn minimap_bridges(&self) -> Vec<(String, Vec2)> {
        let bridges: Vec<&Sprite> = self
            .sprites
            .iter()
            .filter(|s| s.frames.first().is_some_and(|p| is_bridge(p)))
            .collect();
        let bases: Vec<Base> = bridges.iter().map(|s| s.base).collect();
        order(&bases)
            .into_iter()
            .map(|i| bridges[i])
            .map(|s| (s.frames[0].clone(), s.pos - self.tile_origin))
            .collect()
    }

    /// Replaces the map's exits and refreshes their "Exit" 3D effects.
    pub fn set_portals(&mut self, portals: Vec<Portal>) {
        self.effects.truncate(self.dmap_effects);
        let width = self.width;
        self.effects.extend(portals.iter().map(|p| MapEffect {
            name: "Exit".into(),
            pos: cell_to_world(width, p.cell),
            base: Base::new(p.cell.x, p.cell.y, (1, 1)),
        }));
        self.portals = portals;
        self.effect_grid = SpatialGrid::build(self.effects.iter().map(|e| e.pos));
    }

    /// Red marks water (192 for uncertain ground, 255 for water).
    /// Green approximates distance to shore in sixteenths of a cell.
    pub fn water_mask(&self) -> Vec<u8> {
        let width = self.width as usize;
        let mut mask: Vec<[u8; 2]> = self
            .water
            .iter()
            .map(|&v| [v, if v == 0 { 0 } else { 255 }])
            .collect();
        // Two chamfer sweeps. Reversing the grid turns the second pass into the first.
        for _ in 0..2 {
            for i in 0..mask.len() {
                if mask[i][0] == 0 {
                    continue;
                }
                let x = i % width;
                let mut d = mask[i][1];
                if x > 0 {
                    d = d.min(mask[i - 1][1].saturating_add(16));
                }
                if i >= width {
                    let above = i - width;
                    d = d.min(mask[above][1].saturating_add(16));
                    if x > 0 {
                        d = d.min(mask[above - 1][1].saturating_add(23));
                    }
                    if x + 1 < width {
                        d = d.min(mask[above + 1][1].saturating_add(23));
                    }
                }
                mask[i][1] = d;
            }
            mask.reverse();
        }
        mask.into_flattened()
    }

    /// Whether `p` is over land; past the map's edge, as at its edge.
    pub fn dry(&self, p: Vec2) -> bool {
        let last = IVec2::new(self.width, self.height) - 1;
        let cell = self.world_to_cell(p).clamp(IVec2::ZERO, last);
        self.water[(cell.y * self.width + cell.x) as usize] == 0
    }

    /// Whether any water cell can fall inside the world-pixel rectangle `[min, max]`.
    pub fn has_water_in(&self, min: Vec2, max: Vec2) -> bool {
        if self.wet.is_empty() {
            return false;
        }
        // Projected centres are (32 * (width + x - y), 16 * (1 + x + y)).
        // Intersect the two diagonal strips on each map row, including the filter margin.
        let left = ((min.x - 64.0) / 32.0).ceil() as i32 - self.width;
        let right = ((max.x + 64.0) / 32.0).floor() as i32 - self.width;
        let top = ((min.y - 32.0) / 16.0).ceil() as i32 - 1;
        let bottom = ((max.y + 32.0) / 16.0).floor() as i32 - 1;
        let first = ((top - right + 1) >> 1).max(0);
        let last = ((bottom - left) >> 1).min(self.height - 1);
        for y in first..=last {
            let x0 = (left + y).max(top - y).max(0);
            let x1 = (right + y).min(bottom - y).min(self.width - 1);
            if x0 > x1 {
                continue;
            }
            let start = (y * self.width + x0) as usize;
            let end = (y * self.width + x1) as usize;
            let mut mask = u64::MAX << (start % 64);
            for word in &self.wet[start / 64..end / 64] {
                if word & mask != 0 {
                    return true;
                }
                mask = u64::MAX;
            }
            mask &= u64::MAX >> (63 - end % 64);
            if self.wet[end / 64] & mask != 0 {
                return true;
            }
        }
        false
    }

    pub fn cell_to_world(&self, c: IVec2) -> Vec2 {
        cell_to_world(self.width, c)
    }

    pub fn world_to_cell(&self, p: Vec2) -> IVec2 {
        world_to_cell(self.width, p)
    }

    /// Where `p` is in cells, between their middles.
    pub fn cell_at(&self, p: Vec2) -> Vec2 {
        cell_delta(p - cell_to_world(self.width, IVec2::ZERO))
    }

    /// The world point `c` cells from the first cell's middle: `cell_at` the other way.
    pub fn point_at(&self, c: Vec2) -> Vec2 {
        cell_to_world(self.width, IVec2::ZERO) + rules::geo::screen(c)
    }

    fn at(&self, c: IVec2) -> Option<usize> {
        ((0..self.width).contains(&c.x) && (0..self.height).contains(&c.y))
            .then(|| (c.y * self.width + c.x) as usize)
    }

    /// Whether cell `to` can be walked on, and is not too much higher or lower than `from`.
    fn level(&self, from: usize, to: usize) -> bool {
        let climb = i32::from(self.altitude[to]) - i32::from(self.altitude[from]);
        !self.blocked[to] && climb.abs() <= rules::geo::STEP
    }

    pub fn set_blocked(&mut self, cell: net::Cell, blocked: bool) {
        if let Some(i) = self.at(IVec2::from_array(cell)) {
            self.blocked[i] = blocked;
            self.landings.take();
            if let Some(mut ways) = self.ways.take() {
                ways.renew(self, IVec2::from_array(cell));
                self.ways = ways.into();
            }
        }
    }

    pub fn walkable(&self, c: IVec2) -> bool {
        self.at(c).is_some_and(|i| !self.blocked[i])
    }

    pub fn entry_cell(&self) -> Option<IVec2> {
        if let Some(r) = self.id.get().revive.filter(|r| r.map == self.id) {
            let landing = self.nearest_walkable(IVec2::from_array(r.at));
            if self.walkable(landing) {
                return Some(landing);
            }
        }
        let center = self.nearest_walkable(IVec2::new(self.width / 2, self.height / 2));
        if self.walkable(center) {
            return Some(center);
        }
        let i = self.blocked.iter().position(|&blocked| !blocked)? as i32;
        Some(IVec2::new(i % self.width, i / self.width))
    }

    pub fn tile(&self, c: IVec2) -> Option<tq::map::Cell> {
        let i = self.at(c)?;
        Some(tq::map::Cell {
            access: self.blocked[i].into(),
            surface: self.surface[i],
            altitude: self.altitude[i],
        })
    }

    fn altitude(&self, c: IVec2) -> i32 {
        self.at(c).map_or(0, |i| self.altitude[i] as i32)
    }

    /// The way through a wall that `c` is in.
    pub fn gate_at(&self, c: IVec2) -> Option<[IVec2; 2]> {
        let mut gates = self.id.get().gates.iter();
        gates
            .find(|[a, b]| (a[0]..=b[0]).contains(&c.x) && (a[1]..=b[1]).contains(&c.y))
            .map(|gate| gate.map(IVec2::from))
    }

    /// Whether who stands on `c` is drawn before `s`, so under it.
    fn hidden_by(&self, c: IVec2, s: &Base) -> bool {
        self.gate_at(c).is_some_and(|[a, b]| s.of_gate(a, b))
            || Base::new(c.x, c.y, (1, 1)).before(s)
    }

    /// When a jump goes from behind each wall to before it, or back: as little as can be of the
    /// hero is over its picture then. And the jump's top, high enough for that if it may `rise`.
    pub fn passes(
        &self,
        vfs: &Vfs,
        (from, to): (Vec2, Vec2),
        [start, end, top]: [f32; 3],
        mounted: bool,
        rise: bool,
    ) -> (f32, Vec<Pass>) {
        const STEPS: usize = 48;
        let (half, tall) = if mounted {
            (56.0, 140.0)
        } else {
            (20.0, 100.0)
        };
        let first = self.world_to_cell(from);
        let (land, to) = (self.point_at(to), rules::geo::cell(to));
        let feet: Vec<Vec2> = (0..=STEPS)
            .map(|i| from.lerp(land, i as f32 / STEPS as f32))
            .collect();
        let (low, high) = (from.min(land), from.max(land));
        // The way under a gate has a roof. All of its wall is passed at once, at its front.
        let gate = feet
            .iter()
            .find_map(|&p| self.gate_at(self.world_to_cell(p)));
        let under = |p: &Vec2| self.gate_at(self.world_to_cell(*p)).is_some();
        let front = |behind| {
            if behind {
                feet.iter().rposition(under).map(|i| i + 1)
            } else {
                feet.iter().position(under)
            }
        };
        let mut walls = Vec::new();
        let mut through = Vec::new();
        let mut nearby = Vec::new();
        self.sprites_in(
            low - Vec2::splat(800.0),
            high + Vec2::splat(200.0),
            &mut nearby,
        );
        for i in nearby {
            let s = &self.sprites[i];
            let near = (s.pos - high).max_element() < 200.0 && (low - s.pos).max_element() < 800.0;
            let behind = self.hidden_by(first, &s.base);
            let solid = s.plant.is_none() && !s.part && !s.deck;
            if !near || !solid || behind == self.hidden_by(to, &s.base) {
                continue;
            }
            if let Some([a, b]) = gate.filter(|&[a, b]| s.base.of_gate(a, b)) {
                let out = |c: IVec2| (c - b).dot(along(a, b)) > 0;
                let crosses = out(first) != out(to);
                through.push(Pass {
                    sprite: i,
                    behind: behind || !crosses,
                    // Short of its front, the wall is over the hero all the way.
                    at: match front(behind) {
                        Some(step) if crosses => step as f32 / STEPS as f32,
                        _ => f32::INFINITY,
                    },
                    through: crosses,
                });
                continue;
            }
            let shape = s
                .shape
                .get_or_init(|| cached_shape(vfs, &s.frames[0]))
                .as_ref();
            let crossed = feet
                .iter()
                .rposition(|&p| self.hidden_by(self.world_to_cell(p), &s.base) == behind)
                .map_or(0, |i| i + 1);
            walls.push((i, behind, crossed, s.pos, shape));
        }
        if walls.is_empty() {
            return (top, through);
        }
        let mut passes = Vec::with_capacity(walls.len());
        let fill_at_top = |top: f32, near: usize, stop_on_hit: bool, out: &mut Vec<Pass>| -> bool {
            out.clear();
            for &(sprite, behind, crossed, pos, shape) in &walls {
                let (painted, _, i) = feet
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| i.abs_diff(crossed) <= near)
                    .map(|(i, &p)| {
                        let lift = arc([start, end, top], i as f32 / STEPS as f32);
                        let p = p - pos - Vec2::Y * lift;
                        let painted =
                            shape.within(p - Vec2::new(half, tall), p + Vec2::new(half, 0.0));
                        (painted, i.abs_diff(crossed), i)
                    })
                    .min()
                    .unwrap();
                if stop_on_hit && painted > 0 {
                    return false;
                }
                out.push(Pass {
                    sprite,
                    behind,
                    at: i as f32 / STEPS as f32,
                    through: false,
                });
            }
            true
        };
        if rise && gate.is_none() {
            for more in (0..=RISE).map(|n| n as f32 * 8.0) {
                if fill_at_top(top + more, STEPS / 4, true, &mut passes) {
                    return (top + more, passes);
                }
            }
        }
        fill_at_top(top, STEPS, false, &mut passes);
        through.extend(passes);
        (top, through)
    }

    /// Height of a bridge or stair above the map's own ground, in pixels.
    pub fn stacked(&self, c: IVec2) -> i32 {
        self.at(c).map_or(0, |i| {
            i32::from(self.altitude[i]) - i32::from(self.ground[i])
        })
    }

    /// How many pixels a cell the ground rises at `p` toward `facing`, as painted.
    pub fn climb(&self, p: Vec2, facing: f32) -> f32 {
        let way = 1.5 * cell_delta(crate::role::way(facing)).normalize();
        let at = self.cell_at(p);
        let [ahead, behind] = [at + way, at - way].map(|c| c.round().as_ivec2());
        if !self.walkable(ahead) || !self.walkable(behind) {
            return 0.0;
        }
        let steep = rules::geo::STEP as f32;
        let rise = self.altitude(ahead) - self.altitude(behind);
        (rise as f32 / 3.0).clamp(-steep, steep)
    }

    pub fn what(&self, c: IVec2) -> rules::geo::Ground {
        use rules::geo::Ground;
        match self.at(c) {
            Some(i) if !self.blocked[i] => Ground::Open {
                height: self.altitude(c),
            },
            Some(i) if self.surface[i] == 1 => Ground::Water,
            _ => Ground::Obstacle,
        }
    }

    fn landings(&self) -> &[Option<u32>] {
        self.landings.get_or_init(|| {
            let altitude = |c| self.altitude(c);
            rules::geo::landings(self.width, self.height, |c| self.what(c), altitude)
        })
    }

    fn ways(&self) -> &Ways {
        self.ways.get_or_init(|| Ways::new(self))
    }

    /// The height of the ground one flying over `c` would land on, `None` where it can't fly.
    fn flight(&self, c: IVec2) -> Option<i32> {
        let i = self.at(c)?;
        if !self.blocked[i] {
            return Some(i32::from(self.altitude[i]));
        }
        let on = self.landings()[i]?;
        Some(i32::from(self.altitude[on as usize]))
    }

    /// Whether one can be on `c`: walking, or flying (`fly`).
    pub fn enterable(&self, fly: bool, c: IVec2) -> bool {
        self.walkable(c) || fly && self.flight(c).is_some()
    }

    fn can_step(&self, fly: bool, from: IVec2, to: IVec2) -> bool {
        if fly {
            return rules::geo::can_fly(from, to, |c| self.flight(c));
        }
        rules::geo::can_step(from, to, |c| self.walkable(c), |c| self.altitude(c))
    }

    /// Where a dash of at most `distance` cells from `from` toward `aim` lands, and where it
    /// leaps from and onto.
    pub fn dash(&self, from: Vec2, aim: Vec2, distance: i32) -> (Vec2, Option<(Vec2, Vec2)>) {
        let reach = rules::skill::dash_reach(from, aim, distance);
        rules::geo::dash(from, aim - from, reach, |c| self.what(c))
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
        rules::geo::highest(from, to, |c| self.altitude(c))
    }

    /// A jump may climb at most 200 over the highest ground it crosses, up to 16 cells.
    pub(crate) fn can_jump(&self, fly: bool, from: Vec2, to: Vec2) -> bool {
        let altitude = |c| match fly.then(|| self.flight(c)).flatten() {
            Some(height) => height,
            None => self.altitude(c),
        };
        rules::geo::can_jump(from, to, |c| self.enterable(fly, c), altitude)
    }

    /// Where a jump toward `target` lands: there, or the farthest place on the way, or a little
    /// beside it, that can be reached.
    pub fn jump_target(&self, fly: bool, from: Vec2, target: Vec2) -> Option<Vec2> {
        let can = |to: &Vec2| self.can_jump(fly, from, *to);
        if can(&target) {
            return Some(target);
        }
        let way = (target - from).clamp_length_max(JUMP_RANGE);
        let steps = (way.length() * 2.0).ceil().max(1.0);
        let mut stops = (1..=steps as i32).rev();
        stops.find_map(|k| round(from + way * k as f32 / steps, 0.5, 1.0).find(can))
    }

    pub fn nearest_walkable(&self, c: IVec2) -> IVec2 {
        if self.walkable(c) {
            return c;
        }
        for r in 1i32..64 {
            for dy in -r..=r {
                let step = if dy.abs() == r { 1 } else { 2 * r };
                let mut dx = -r;
                while dx <= r {
                    let p = c + IVec2::new(dx, dy);
                    if self.walkable(p) {
                        return p;
                    }
                    dx += step;
                }
            }
        }
        c
    }

    /// Whether a straight walk from `from` to `to` crosses only cells it could step through.
    pub fn clear_walk(&self, fly: bool, from: Vec2, to: Vec2) -> bool {
        self.reach(fly, from, to) >= 1.0 && self.enterable(fly, self.world_to_cell(to))
    }

    /// And passes `bodies` no nearer than `CLEARANCE`, or than it already stands.
    pub fn clear_among(&self, fly: bool, from: Vec2, to: Vec2, bodies: &[Body]) -> bool {
        self.clear_walk(fly, from, to) && self.body_reach(from, to, bodies) >= 1.0
    }

    /// How far (0 to 1) a straight walk from `from` to `to` gets before it comes nearer one of
    /// `bodies` than `CLEARANCE`, or nearer at all than it already stands.
    fn body_reach(&self, from: Vec2, to: Vec2, bodies: &[Body]) -> f32 {
        let (a, d) = (self.cell_at(from), cell_delta(to - from));
        let len2 = d.length_squared();
        if len2 < 1e-8 {
            return 1.0;
        }
        let clearance2 = CLEARANCE * CLEARANCE;
        bodies.iter().fold(1.0, |reach, body| {
            let f = a - body.at;
            let b = f.dot(d);
            if b >= 0.0 {
                return reach;
            }
            let f2 = f.length_squared();
            let keep = if f2 < clearance2 {
                f2.sqrt() - 1e-4
            } else {
                CLEARANCE - 1e-4
            };
            // Where |f + d t| = keep, entering.
            let c = f2 - keep * keep;
            let disc = b * b - len2 * c;
            if disc < 0.0 {
                return reach;
            }
            let t = (-b - disc.sqrt()) / len2;
            if t <= 1.0 {
                reach.min(t.max(0.0))
            } else {
                reach
            }
        })
    }

    /// The cells of `bodies` within `NEAR` of `around` a search keeps off, and at what cost:
    /// a monster's it can't pass, a hero's or an NPC's it can.
    fn held<'a>(
        &self,
        around: IVec2,
        bodies: &'a [Body],
    ) -> impl Iterator<Item = (IVec2, i32)> + 'a {
        bodies.iter().filter_map(move |b| {
            let c = b.at.round().as_ivec2();
            let toll = if b.soft { THROUGH } else { i32::MAX };
            ((c - around).abs().max_element() <= NEAR).then_some((c, toll))
        })
    }

    /// Where a step from `from` toward `to` ends among `bodies`: past one it would walk into,
    /// round its side; at `from` where it's caught between two or a role and a wall. One it
    /// already stands in lets it go any way but deeper; with `phase`, heroes and NPCs not at all.
    pub fn shove(&self, from: Vec2, to: Vec2, bodies: &[Body], phase: bool) -> Vec2 {
        let a = self.cell_at(from);
        let mut p = self.cell_at(to);
        let reach = GAP + (p - a).length() + 0.1;
        let reach2 = reach * reach;
        let mut stack = [(Vec2::ZERO, 0.0); 16];
        let mut len = 0;
        let mut extra = Vec::new();
        for b in bodies {
            if phase && b.soft {
                continue;
            }
            let d2 = b.at.distance_squared(a);
            if d2 < reach2 {
                let entry = (b.at, GAP.min(d2.sqrt()));
                if len < stack.len() {
                    stack[len] = entry;
                    len += 1;
                } else {
                    extra.push(entry);
                }
            }
        }
        if len == 0 {
            return to;
        }
        let near = || stack[..len].iter().chain(extra.iter());
        for _ in 0..4 {
            let mut pushed = false;
            for &(at, keep) in near() {
                let off = p - at;
                let d2 = off.length_squared();
                let limit = (keep - 1e-4).max(0.0);
                if d2 < limit * limit {
                    let d = d2.sqrt();
                    let out = if d > 1e-4 {
                        off / d
                    } else {
                        (a - at).try_normalize().unwrap_or(Vec2::X)
                    };
                    p = at + out * keep;
                    pushed = true;
                }
            }
            if !pushed {
                break;
            }
        }
        if near().any(|&(at, keep)| {
            let limit = (keep - 1e-3).max(0.0);
            p.distance_squared(at) < limit * limit
        }) {
            return from;
        }
        let end = self.point_at(p);
        if end != to && !self.clear_walk(false, from, end) {
            return from;
        }
        end
    }

    /// The middle of the cell nearest `at` (within 2) it can walk straight to and stand on clear
    /// of `bodies`; `seed` picks among equals, so two on one spot step off different ways.
    pub fn open_spot(&self, at: Vec2, bodies: &[Body], seed: u32) -> Option<Vec2> {
        let cell = self.world_to_cell(at);
        let clear2 = CLEARANCE * CLEARANCE;
        (-2..=2)
            .flat_map(|y| (-2..=2).map(move |x| IVec2::new(x, y)))
            .filter_map(|off| {
                let c = cell + off;
                if !self.walkable(c) {
                    return None;
                }
                let cf = c.as_vec2();
                if bodies.iter().any(|b| b.at.distance_squared(cf) < clear2) {
                    return None;
                }
                let p = self.cell_to_world(c);
                if !self.clear_walk(false, at, p) {
                    return None;
                }
                let u = (off + IVec2::splat(2)).as_uvec2();
                let turn = (u.y * 5 + u.x).wrapping_add(seed.wrapping_mul(7)) % 25;
                Some((cells_between(at, p), turn, p))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(.., p)| p)
    }

    /// How far (0 to 1) a straight walk from `from` to `to` gets before a cell it can't step into.
    pub fn reach(&self, fly: bool, from: Vec2, to: Vec2) -> f32 {
        self.trace(from, to, |cell, next, corner| {
            // Through a corner, a walker rounds into either cell beside it.
            if let Some(step) = corner
                && !(self.can_step(fly, cell, cell + IVec2::new(step.x, 0))
                    && self.can_step(fly, cell, cell + IVec2::new(0, step.y)))
            {
                return false;
            }
            self.can_step(fly, cell, next)
        })
    }

    /// Visits each crossed edge until stopped. At a corner also gives the diagonal step.
    pub fn trace(
        &self,
        from: Vec2,
        to: Vec2,
        mut visit: impl FnMut(IVec2, IVec2, Option<IVec2>) -> bool,
    ) -> f32 {
        let mut cell = self.world_to_cell(from);
        let end = self.world_to_cell(to);
        let delta = cell_delta(to - from);
        let step = (end - cell).signum();
        // Where along the walk (0 to 1) it crosses the next cell edge on each axis.
        let offset = cell_delta(from - self.cell_to_world(cell));
        let finite = |e: f32| if e.is_finite() { e } else { f32::INFINITY };
        let mut edge = Vec2::new(
            finite((step.x as f32 * 0.5 - offset.x) / delta.x),
            finite((step.y as f32 * 0.5 - offset.y) / delta.y),
        );
        let interval = Vec2::new(finite(delta.x.abs().recip()), finite(delta.y.abs().recip()));
        for _ in 0..(end - cell).abs().element_sum() {
            if cell == end {
                break;
            }
            let x = if cell.x == end.x {
                f32::INFINITY
            } else {
                edge.x
            };
            let y = if cell.y == end.y {
                f32::INFINITY
            } else {
                edge.y
            };
            let corner = (x - y).abs() * delta.abs().max_element() < 0.02;
            let mut next = cell;
            if x <= y {
                next.x += step.x;
                edge.x += interval.x;
            }
            if y <= x {
                next.y += step.y;
                edge.y += interval.y;
            }
            if !visit(cell, next, corner.then_some(step)) {
                return x.min(y).clamp(0.0, 1.0);
            }
            cell = next;
        }
        1.0
    }

    /// Points to walk through from `from` to `to`, or to within `range` cells of its cell.
    /// Straight when nothing is in the way; round it when the way round is short; otherwise
    /// `to` only gives the direction, walked until a wall and then along it.
    pub fn route(&self, from: Vec2, to: Vec2, range: i32) -> Vec<Vec2> {
        self.route_among(false, from, to, range, &[])
    }

    /// The same, round `bodies`; a goal one stands on is gone to the cell beside it.
    pub fn route_among(
        &self,
        fly: bool,
        from: Vec2,
        to: Vec2,
        range: i32,
        bodies: &[Body],
    ) -> Vec<Vec2> {
        if range == 0 && self.clear_among(fly, from, to, bodies) {
            return vec![to];
        }
        let start = self.world_to_cell(from);
        let goal = self.world_to_cell(to);
        if range == 0 && !self.enterable(fly, goal) {
            return self.toward(fly, from, to, bodies).into_iter().collect();
        }
        let goal_held = range == 0 && self.held(start, bodies).any(|(c, _)| c == goal);
        let (range, exact) = if goal_held {
            (1, false)
        } else {
            (range, range == 0)
        };
        let max_cost = if exact {
            (MAX_DETOUR * 10.0) as i32
        } else {
            i32::MAX
        };
        let mut points: Vec<Vec2> = self
            .search(
                fly,
                start,
                &[goal],
                range,
                max_cost,
                BUDGET,
                self.held(start, bodies),
            )
            .into_iter()
            .map(|c| self.cell_to_world(c))
            .collect();
        if exact {
            // A detour past a screen's walk, or more than twice the straight way, is not
            // what a click or a held cursor means.
            let straight = cells_between(from, to);
            let long = path_cells(from, points.iter().copied());
            let reached = points.last() == Some(&self.cell_to_world(goal));
            if !reached || long > MAX_DETOUR || long > 2.0 * straight + 4.0 {
                return self.toward(fly, from, to, bodies).into_iter().collect();
            }
            if let Some(last) = points.last_mut() {
                *last = to;
            }
        }
        self.taut(fly, from, &points, bodies, &[])
    }

    /// The whole way to `to`, however far round, for a goal picked on the minimap: an A* path
    /// pulled taut, or the way to the closest cell it can reach; round `bodies` near `from`, and
    /// off the portals it isn't going to.
    pub fn travel(&self, fly: bool, from: Vec2, to: Vec2, bodies: &[Body]) -> Vec<Vec2> {
        let start = self.world_to_cell(from);
        let goal = self.world_to_cell(to);
        let shun = self.shunned(start, &[goal]);
        if self.clear_among(fly, from, to, bodies) && !crosses(from, to, &shun, self) {
            return vec![to];
        }
        let held = self
            .held(start, bodies)
            .chain(shun.iter().flat_map(|&p| around(p)).map(|c| (c, i32::MAX)));
        let mut points: Vec<Vec2> = self
            .search(fly, start, &[goal], 0, i32::MAX, usize::MAX, held)
            .into_iter()
            .map(|c| self.cell_to_world(c))
            .collect();
        if let Some(last) = points.last_mut()
            && self.world_to_cell(*last) == goal
        {
            *last = to;
        }
        self.taut(fly, from, &points, bodies, &shun)
    }

    /// The cells of the whole way to `to`, however far round, off the portals it isn't going to.
    pub fn hops(&self, fly: bool, from: Vec2, to: Vec2) -> Vec<IVec2> {
        self.way(
            fly,
            self.world_to_cell(from),
            &[self.world_to_cell(to)],
            0,
            &[],
        )
    }

    /// The cells of the shortest way to within `range` of any of `goals`, or to the closest cell
    /// it can reach, off the portals it isn't going to; round the `watched` places, each with how
    /// far it sees, where that isn't much longer.
    pub fn way(
        &self,
        fly: bool,
        from: IVec2,
        goals: &[IVec2],
        range: i32,
        watched: &[(IVec2, i32)],
    ) -> Vec<IVec2> {
        let shun = self.shunned(from, goals);
        let held = shun.iter().flat_map(|&p| around(p)).map(|c| (c, i32::MAX));
        let seen = watched.iter().flat_map(|&(at, sight)| {
            let side = -sight..=sight;
            side.clone().flat_map(move |y| {
                side.clone().map(move |x| {
                    let d = IVec2::new(x, y);
                    (at + d, 10 + sight - d.abs().max_element())
                })
            })
        });
        let held = held.chain(seen);
        self.search(fly, from, goals, range, i32::MAX, usize::MAX, held)
    }

    /// The points to ride through along `way`, never far off it.
    pub fn ride(&self, from: Vec2, way: &[IVec2]) -> Vec<Vec2> {
        let mut points = Vec::new();
        for part in way.chunks(12) {
            let part: Vec<Vec2> = part.iter().map(|&c| self.cell_to_world(c)).collect();
            let at = points.last().copied().unwrap_or(from);
            points.extend(self.taut(false, at, &part, &[], &[]));
        }
        points
    }

    /// The portals a way from `from` to `goals` keeps out of: all but those at its ends.
    fn shunned(&self, from: IVec2, goals: &[IVec2]) -> Vec<IVec2> {
        let near = |p: IVec2, c: IVec2| (p - c).abs().max_element() <= 1;
        self.portals
            .iter()
            .map(|p| p.cell)
            .filter(|&p| !near(p, from) && !goals.iter().any(|&c| near(p, c)))
            .collect()
    }

    /// `points` from `from` with each corner the straight walk can skip left out; it skips none
    /// through the portals in `shun`.
    fn taut(
        &self,
        fly: bool,
        from: Vec2,
        points: &[Vec2],
        bodies: &[Body],
        shun: &[IVec2],
    ) -> Vec<Vec2> {
        let mut out = Vec::new();
        let mut at = from;
        // Off its cell's centre, the walk to the first cell may clip a corner beside it.
        if points
            .first()
            .is_some_and(|&first| !self.clear_walk(fly, from, first))
        {
            at = self.cell_to_world(self.world_to_cell(from));
            out.push(at);
        }
        let mut i = 0;
        while i < points.len() {
            let mut j = i;
            while j + 1 < points.len()
                && self.clear_among(fly, at, points[j + 1], bodies)
                && !crosses(at, points[j + 1], shun, self)
            {
                j += 1;
            }
            at = points[j];
            out.push(at);
            i = j + 1;
        }
        out
    }

    /// As far as a straight walk toward `to` goes, short of `bodies`; when a wall is right
    /// ahead, along it, the way the cursor leans.
    pub fn toward(&self, fly: bool, from: Vec2, to: Vec2, bodies: &[Body]) -> Option<Vec2> {
        const SHY: f32 = 0.05;
        let d = cell_delta(to - from);
        let mut best: Option<(f32, Vec2)> = None;
        for dir in [d, Vec2::new(d.x, 0.0), Vec2::new(0.0, d.y)] {
            let len = dir.length();
            if len < STILL {
                continue;
            }
            let off = rules::geo::screen(dir);
            let end = from + off;
            let go = len
                * self
                    .reach(fly, from, end)
                    .min(self.body_reach(from, end, bodies))
                - SHY;
            if go < STILL || best.is_some_and(|(b, _)| b >= go) {
                continue;
            }
            best = Some((go, from + off * (go / len)));
            // Straight ahead wins when it gets anywhere at all.
            if dir == d && go >= 0.5 {
                break;
            }
        }
        best.map(|(_, p)| p)
    }

    /// 8-way A*; when the goal can't be reached, the path to the closest cell found.
    #[cfg(test)]
    pub fn path(&self, from: IVec2, to: IVec2) -> Vec<IVec2> {
        self.path_within(from, to, 0)
    }

    #[cfg(test)]
    fn path_within(&self, from: IVec2, to: IVec2, range: i32) -> Vec<IVec2> {
        self.search(false, from, &[to], range, i32::MAX, BUDGET, [])
    }

    /// A* to within `range` of any of `goals` that gives up on ways costing more than `max_cost`
    /// (10 a straight step), or after looking at `budget` cells; through the cells in `held` only
    /// at their cost, and never at `i32::MAX`.
    fn search(
        &self,
        fly: bool,
        from: IVec2,
        goals: &[IVec2],
        range: i32,
        max_cost: i32,
        budget: usize,
        held: impl IntoIterator<Item = (IVec2, i32)>,
    ) -> Vec<IVec2> {
        let Some(start) = self.at(from) else {
            return Vec::new();
        };
        let h = |c: IVec2| {
            let left = goals.iter().map(|&to| {
                if rules::geo::near(c, to, range) {
                    return 0;
                }
                let d = ((c - to).abs() - IVec2::splat(range)).max(IVec2::ZERO);
                (10 * d.x.max(d.y) + 4 * d.x.min(d.y)).max(10)
            });
            left.min().unwrap_or(0)
        };
        if h(from) == 0 {
            return Vec::new();
        }
        // The least `h` of the cells it may get to.
        let floor = if fly || self.blocked[start] {
            0
        } else {
            self.ways().least(self, start, goals, range, &h)
        };
        if floor >= h(from) {
            return Vec::new();
        }
        let landings = fly.then(|| self.landings());
        let steps = |at: usize, c: IVec2| {
            let Some(landings) = landings else {
                return self.ways().steps[at];
            };
            let height = |on: u32| i32::from(self.altitude[on as usize]);
            let from_h = landings[at].map(height);
            allowed(|d| {
                (self.at(c + d))
                    .and_then(|at| landings[at])
                    .is_some_and(|on| {
                        from_h.is_none_or(|h| (height(on) - h).abs() <= rules::geo::FLIGHT)
                    })
            })
        };
        let mut scratch = SCRATCH.take();
        let Scratch { cells, used } = &mut scratch;
        let mut open = Open::new(h(from));
        for i in used.drain(..) {
            cells[i] = Seen::default();
        }
        if cells.len() < self.blocked.len() {
            cells.resize_with(self.blocked.len(), Seen::default);
        }
        for (c, toll) in held {
            if let Some(i) = self.at(c) {
                if cells[i].toll == 0 {
                    used.push(i);
                }
                cells[i].toll = cells[i].toll.max(toll);
            }
        }
        if cells[start].toll == 0 {
            used.push(start);
        }
        cells[start].cost = 1;
        let index = |c: IVec2| (c.y * self.width + c.x) as usize;
        open.push(h(from), 0, from);
        let mut best = (h(from), from);
        let mut expanded = 0;
        let offsets = DIRS.map(|d| d.y as isize * self.width as isize + d.x as isize);
        while let Some((f, g, c)) = open.pop() {
            let ci = index(c);
            if cells[ci].cost <= g {
                continue;
            }
            if f == g {
                best = (0, c);
                break;
            }
            expanded += 1;
            // The way to where it is nearest is the shortest by now.
            if expanded > budget || best == (floor, c) {
                break;
            }
            let mut ways = steps(ci, c);
            for (i, past) in PAST.iter().enumerate() {
                let held = || cells[ci.wrapping_add_signed(offsets[i])].toll == i32::MAX;
                if ways & 1 << i != 0 && held() {
                    ways &= !past;
                }
            }
            while ways != 0 {
                let i = ways.trailing_zeros() as usize;
                ways &= ways - 1;
                let at = ci.wrapping_add_signed(offsets[i]);
                let cell = &mut cells[at];
                if cell.toll == i32::MAX {
                    continue;
                }
                let ng = g + if i < 4 { 10 } else { 14 } + cell.toll;
                if (1..=ng + 1).contains(&cell.cost) {
                    continue;
                }
                let nb = c + DIRS[i];
                let nh = h(nb);
                if ng + nh > max_cost {
                    continue;
                }
                if cell.cost == 0 && cell.toll == 0 {
                    used.push(at);
                }
                (cell.cost, cell.came) = (ng + 1, i as u8);
                if nh < best.0 {
                    best = (nh, nb);
                }
                open.push(ng + nh, ng, nb);
            }
        }
        let mut c = best.1;
        let mut path = Vec::new();
        while c != from {
            path.push(c);
            c -= DIRS[cells[index(c)].came as usize];
        }
        path.reverse();
        SCRATCH.set(scratch);
        path
    }
}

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

/// The straight steps beside each diagonal in `DIRS[4..8]`, both of which it needs.
const CORNERS: [(usize, usize); 4] = [(0, 2), (1, 3), (0, 3), (1, 2)];

/// Each straight step with the diagonals that need it, a bit for each of `DIRS`.
const PAST: [u8; 4] = [0b0101_0001, 0b1010_0010, 0b1001_0100, 0b0110_1000];

/// The steps of `DIRS` that `ok` lets go, a bit each.
fn allowed(ok: impl Fn(IVec2) -> bool) -> u8 {
    let straight: [bool; 4] = std::array::from_fn(|i| ok(DIRS[i]));
    let straight_bits = (0..4).fold(0, |bits, i| bits | u8::from(straight[i]) << i);
    (4..8).fold(straight_bits, |bits, i| {
        let (a, b) = CORNERS[i - 4];
        bits | u8::from(straight[a] && straight[b] && ok(DIRS[i])) << i
    })
}

/// The steps one can walk from `c`.
fn steps(world: &World, c: IVec2) -> u8 {
    let at = (c.y * world.width + c.x) as usize;
    allowed(|d| world.at(c + d).is_some_and(|to| world.level(at, to)))
}

/// Where one can walk.
struct Ways {
    /// The steps out of each cell.
    steps: Vec<u8>,
    /// Another cell of the same area, or the cell itself for one of each: no step leads out of
    /// an area, though not all of it may be reached.
    area: Vec<u32>,
}

impl Ways {
    fn new(world: &World) -> Self {
        let (width, count) = (world.width as usize, world.blocked.len());
        let mut out = vec![0; count];
        let mut rows: Vec<_> = (0..).zip(out.chunks_mut(width)).collect();
        crate::in_threads(&mut rows, |(y, row)| {
            for (x, out) in (0..).zip(row.iter_mut()) {
                *out = steps(world, IVec2::new(x, *y));
            }
        });
        let mut ways = Self {
            steps: out,
            area: (0..count as u32).collect(),
        };
        for y in 0..world.height {
            for x in 0..world.width {
                // The rest are joined from the other side.
                ways.join(world, IVec2::new(x, y), [1, 3, 5, 6]);
            }
        }
        for i in 0..count {
            ways.area[i] = ways.area[ways.area[i] as usize];
        }
        ways
    }

    /// Makes `c` one area with the cells at `dirs` that it can be gone to from, or from it.
    fn join(&mut self, world: &World, c: IVec2, dirs: impl IntoIterator<Item = usize>) {
        let at = (c.y * world.width + c.x) as usize;
        if world.blocked[at] {
            return;
        }
        for i in dirs {
            if let Some(to) = world.at(c + DIRS[i])
                && self.area[to] != self.area[at]
                && world.level(at, to)
            {
                let (from, to) = (self.root(at), self.root(to));
                self.area[from.max(to)] = from.min(to) as u32;
                self.area[at] = from.min(to) as u32;
            }
        }
    }

    /// Looks again round `cell`, which was opened or blocked.
    fn renew(&mut self, world: &World, cell: IVec2) {
        for y in -1..=1 {
            for x in -1..=1 {
                let c = cell + IVec2::new(x, y);
                if let Some(at) = world.at(c) {
                    self.steps[at] = steps(world, c);
                }
            }
        }
        self.join(world, cell, 0..8);
    }

    fn root(&self, mut at: usize) -> usize {
        while self.area[at] as usize != at {
            at = self.area[at] as usize;
        }
        at
    }

    /// The least `h` in the area of `start`, looked for in squares round each goal.
    fn least(
        &self,
        world: &World,
        start: usize,
        goals: &[IVec2],
        range: i32,
        h: impl Fn(IVec2) -> i32,
    ) -> i32 {
        let home = self.root(start);
        let last = IVec2::new(world.width, world.height) - 1;
        let mut least = i32::MAX;
        for &goal in goals {
            // The goal may be off the map.
            let nearest = (goal - goal.clamp(IVec2::ZERO, last)).abs().max_element();
            let farthest = goal.abs().max((goal - last).abs()).max_element();
            for r in nearest..=farthest {
                if least == 0 {
                    return 0;
                }
                if 10 * (r - range) >= least {
                    break;
                }
                let (lo, hi) = (goal - r, goal + r);
                let (from, to) = (lo.max(IVec2::ZERO), hi.min(last));
                let rows = [lo.y, hi.y]
                    .into_iter()
                    .filter(|y| (0..=last.y).contains(y));
                let sides = [lo.x, hi.x]
                    .into_iter()
                    .filter(|x| (0..=last.x).contains(x));
                let rows = rows.flat_map(|y| (from.x..=to.x).map(move |x| IVec2::new(x, y)));
                let sides = sides.flat_map(|x| (from.y..=to.y).map(move |y| IVec2::new(x, y)));
                for c in rows.chain(sides) {
                    let at = (c.y * world.width + c.x) as usize;
                    if !world.blocked[at] && self.root(at) == home {
                        least = least.min(h(c));
                    }
                }
            }
        }
        least
    }
}

/// The cells to look at next: those with the least whole cost first, then the least so far.
struct Open {
    /// By whole cost from `base` on, the cost so far with the cell after it.
    cells: Vec<BinaryHeap<Reverse<u64>>>,
    /// The whole cost of the first cell. No other has less: `h` never falls by more than a step
    /// costs.
    base: i32,
    least: usize,
}

impl Open {
    fn new(base: i32) -> Self {
        Self {
            cells: Vec::new(),
            base,
            least: 0,
        }
    }

    fn push(&mut self, whole: i32, cost: i32, c: IVec2) {
        let whole = (whole - self.base) as usize;
        if whole >= self.cells.len() {
            self.cells.resize_with(whole + 1, BinaryHeap::new);
        }
        self.least = self.least.min(whole);
        let cell = (c.x as u64) << 16 | c.y as u64;
        self.cells[whole].push(Reverse((cost as u64) << 32 | cell));
    }

    fn pop(&mut self) -> Option<(i32, i32, IVec2)> {
        while let Some(cells) = self.cells.get_mut(self.least) {
            if let Some(Reverse(next)) = cells.pop() {
                let c = IVec2::new((next >> 16 & 0xFFFF) as i32, (next & 0xFFFF) as i32);
                return Some((self.base + self.least as i32, (next >> 32) as i32, c));
            }
            self.least += 1;
        }
        None
    }
}

/// What a search found of a cell.
#[derive(Clone, Default)]
struct Seen {
    /// One more than the cost so far, 0 if unseen.
    cost: i32,
    /// What it costs to enter for who holds it.
    toll: i32,
    /// The step (of `DIRS`) that came here.
    came: u8,
}

/// A search's cells, kept for the next: clearing a whole map took longer than most searches.
#[derive(Default)]
struct Scratch {
    cells: Vec<Seen>,
    /// Those not as they start.
    used: Vec<usize>,
}

thread_local! {
    static SCRATCH: std::cell::RefCell<Scratch> = std::cell::RefCell::default();
}

/// The 3 × 3 cells that take a hero through the portal at `p` (`World::portal`).
fn around(p: IVec2) -> impl Iterator<Item = IVec2> {
    (0..9).map(move |i| p + IVec2::new(i % 3 - 1, i / 3 - 1))
}

/// Whether the straight walk from `a` to `b` goes through one of `portals`.
fn crosses(a: Vec2, b: Vec2, portals: &[IVec2], world: &World) -> bool {
    if portals.is_empty() {
        return false;
    }
    let (a, b) = (world.cell_at(a), world.cell_at(b));
    let lo = a.min(b) - Vec2::splat(1.5);
    let hi = a.max(b) + Vec2::splat(1.5);
    if !portals.iter().any(|&p| {
        let pf = p.as_vec2();
        pf.cmpge(lo).all() && pf.cmple(hi).all()
    }) {
        return false;
    }
    let steps = (2.0 * a.distance(b)).ceil() as i32;
    (0..=steps).any(|i| {
        let at = a.lerp(b, i as f32 / steps.max(1) as f32).round().as_ivec2();
        portals.iter().any(|&p| (p - at).abs().max_element() <= 1)
    })
}

/// Moves `pos` up to `cells` (in ground cells) along `route`, dropping the points it reaches;
/// returns the direction it last moved in. `leg` is where the walk toward the next point
/// began, and that point: each step is put back on the line between them, as small steps far
/// from the origin round the same way each time and drift into the cells beside it.
pub fn advance(
    pos: &mut Vec2,
    leg: &mut (Vec2, Vec2),
    route: &mut VecDeque<Vec2>,
    mut cells: f32,
) -> Option<Vec2> {
    let mut dir = None;
    while cells > 0.0
        && let Some(&next) = route.front()
    {
        if leg.1 != next {
            *leg = (*pos, next);
        }
        let (from, d) = (leg.0, next - leg.0);
        let cd = cell_delta(d);
        let len2 = cd.length_squared();
        let len = len2.sqrt();
        let done = if len2 > 0.0 {
            cell_delta(*pos - from).dot(cd) / len2
        } else {
            1.0
        };
        if d != Vec2::ZERO {
            dir = Some(d);
        }
        if (1.0 - done) * len <= cells {
            *pos = next;
            route.pop_front();
            cells -= (1.0 - done).max(0.0) * len;
        } else {
            *pos = from + d * (done + cells / len);
            cells = 0.0;
        }
    }
    dir
}

/// `at`, and the points round it, nearest first, every `step` cells as far as `most`.
pub fn round(at: Vec2, step: f32, most: f32) -> impl Iterator<Item = Vec2> {
    let rings = 1..=(most / step).ceil() as i32;
    let ring = move |r| {
        (0..16).map(move |k| {
            at + Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_8) * (r as f32 * step)
        })
    };
    std::iter::once(at).chain(rings.flat_map(ring))
}

/// Total ground cells along `points`, starting from `from`.
pub fn path_cells(mut from: Vec2, points: impl IntoIterator<Item = Vec2>) -> f32 {
    let mut total = 0.0;
    for to in points {
        total += cells_between(from, to);
        from = to;
    }
    total
}

/// Ground cells between two world points.
pub fn cells_between(a: Vec2, b: Vec2) -> f32 {
    cell_delta(b - a).length()
}

fn is_bridge(path: &str) -> bool {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase()
        .contains("bridge")
}

/// Box-filters the map's ground tiles and bridge sprites into one whole-map image for the minimap.
pub fn bake_minimap(
    vfs: &Vfs,
    tiles_w: i32,
    tiles_h: i32,
    tiles: &[Option<String>],
    tile_px: f32,
    bridges: &[(String, Vec2)],
) -> tq::tex::Rgba {
    let (tw, th) = (tiles_w.max(1) as u32, tiles_h.max(1) as u32);
    let s = (1024 / tw.max(th)).clamp(4, 32);
    let scale = s as f32 / tile_px.max(1.0);
    let ground: std::collections::HashSet<&str> =
        tiles.iter().filter_map(|t| t.as_deref()).collect();
    let mut unique: Vec<&str> = ground.iter().copied().collect();
    unique.extend(bridges.iter().map(|(p, _)| p.as_str()));
    unique.sort_unstable();
    unique.dedup();

    let jobs = std::sync::Mutex::new(unique.into_iter());
    let decoded = std::sync::Mutex::new(HashMap::<&str, tq::tex::Rgba>::new());
    crate::task::each(4, |_| {
        loop {
            let Some(path) = jobs.lock().unwrap().next() else {
                break;
            };
            let img = if ground.contains(path) {
                vfs.glimpse(path)
            } else {
                vfs.picture(path)
            };
            if let Some(img) = img
                && img.width > 0
                && img.height > 0
            {
                let size = |n: u32| ((n as f32 * scale).round() as u32).max(1);
                let (w, h) = if ground.contains(path) {
                    (s, s)
                } else {
                    (size(img.width), size(img.height))
                };
                decoded.lock().unwrap().insert(path, downsample(&img, w, h));
            }
        }
    });
    let decoded = decoded.into_inner().unwrap();

    let (w, h) = (tw * s, th * s);
    let mut out = tq::tex::Rgba {
        width: w,
        height: h,
        pixels: vec![0u8; (w * h * 4) as usize],
    };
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
                out.pixels[dst..dst + (s * 4) as usize]
                    .copy_from_slice(&block.pixels[src..src + (s * 4) as usize]);
            }
        }
    }
    for (path, pos) in bridges {
        if let Some(img) = decoded.get(path.as_str()) {
            let at = (*pos * scale).round().as_ivec2();
            lay(&mut out, img, at.x, at.y);
        }
    }
    out
}

/// What the whole map drawn small is made of.
pub struct Overview {
    tiles_w: u32,
    tiles_h: u32,
    tiles: Vec<Option<String>>,
    tile_px: f32,
    /// Back to front: each thing's picture and where it goes on the ground.
    sprites: Vec<(String, Vec2)>,
}

impl Overview {
    /// The picture's longest side at most, and its pixels to one of the world's.
    const SIDE: u32 = 6144;
    const SCALE: f32 = 0.25;

    pub fn of(w: &World) -> Self {
        let order = order(&w.sprites.iter().map(|s| s.base).collect::<Vec<_>>());
        Self {
            tiles_w: w.tiles_w.max(1) as u32,
            tiles_h: w.tiles_h.max(1) as u32,
            tiles: w.tiles.clone(),
            tile_px: w.tile_px,
            sprites: order
                .into_iter()
                .map(|i| &w.sprites[i])
                .map(|s| (s.frames[0].clone(), s.pos - w.tile_origin))
                .collect(),
        }
    }

    pub fn bake(&self, vfs: &Vfs) -> tq::tex::Rgba {
        let most = Self::SIDE / self.tiles_w.max(self.tiles_h);
        let side = ((self.tile_px * Self::SCALE) as u32).min(most).max(4);
        let scale = side as f32 / self.tile_px;
        let mut paths: Vec<&str> = self.tiles.iter().flatten().map(String::as_str).collect();
        let ground: std::collections::HashSet<&str> = paths.iter().copied().collect();
        paths.extend(self.sprites.iter().map(|(p, _)| p.as_str()));
        paths.sort_unstable();
        paths.dedup();
        let jobs = std::sync::Mutex::new(paths.into_iter());
        let small = std::sync::Mutex::new(HashMap::<&str, tq::tex::Rgba>::new());
        crate::task::each(4, |_| {
            loop {
                let Some(path) = jobs.lock().unwrap().next() else {
                    break;
                };
                let Some(img) = vfs.picture(path) else {
                    continue;
                };
                let size = |n: u32| ((n as f32 * scale).round() as u32).max(1);
                let (w, h) = if ground.contains(path) {
                    (side, side)
                } else {
                    (size(img.width), size(img.height))
                };
                let img = downsample(&img, w, h);
                small.lock().unwrap().insert(path, img);
            }
        });
        let small = small.into_inner().unwrap();
        let (w, h) = (self.tiles_w * side, self.tiles_h * side);
        let mut out = tq::tex::Rgba {
            width: w,
            height: h,
            pixels: vec![0; (w * h * 4) as usize],
        };
        for (i, path) in self.tiles.iter().enumerate() {
            if let Some(img) = path.as_deref().and_then(|p| small.get(p)) {
                let at = (i as u32 % self.tiles_w, i as u32 / self.tiles_w);
                lay(&mut out, img, (at.0 * side) as i32, (at.1 * side) as i32);
            }
        }
        for (path, pos) in &self.sprites {
            if let Some(img) = small.get(path.as_str()) {
                let at = (*pos * scale).round().as_ivec2();
                lay(&mut out, img, at.x, at.y);
            }
        }
        out
    }
}

/// Blends `img` over `out` with its top left at `x`, `y`.
fn lay(out: &mut tq::tex::Rgba, img: &tq::tex::Rgba, x: i32, y: i32) {
    let (w, h) = (out.width as i32, out.height as i32);
    for sy in (-y).max(0)..(img.height as i32).min(h - y) {
        for sx in (-x).max(0)..(img.width as i32).min(w - x) {
            let s = ((sy * img.width as i32 + sx) * 4) as usize;
            let d = (((y + sy) * w + x + sx) * 4) as usize;
            let a = u32::from(img.pixels[s + 3]);
            if a == 0 {
                continue;
            }
            for c in 0..3 {
                let (over, under) = (img.pixels[s + c], out.pixels[d + c]);
                let mix = u32::from(over) * a + u32::from(under) * (255 - a);
                out.pixels[d + c] = (mix / 255) as u8;
            }
            out.pixels[d + 3] = out.pixels[d + 3].max(a as u8);
        }
    }
}

/// `img` at `w` × `h`, each pixel the mean of those it covers, by how solid they are.
fn downsample(img: &tq::tex::Rgba, w: u32, h: u32) -> tq::tex::Rgba {
    let span = |o: u32, n: u32, of: u32| (o * of / n, ((o + 1) * of / n).max(o * of / n + 1));
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for oy in 0..h {
        let (y0, y1) = span(oy, h, img.height);
        for ox in 0..w {
            let (x0, x1) = span(ox, w, img.width);
            let (mut sum, mut a) = ([0u32; 3], 0u32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * img.width + x) * 4) as usize;
                    let alpha = u32::from(img.pixels[i + 3]);
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u32::from(img.pixels[i + c]) * alpha;
                    }
                    a += alpha;
                }
            }
            pixels.extend(sum.map(|s| (s / a.max(1)) as u8));
            pixels.push((a / ((x1 - x0) * (y1 - y0))) as u8);
        }
    }
    tq::tex::Rgba {
        width: w,
        height: h,
        pixels,
    }
}

pub use rules::geo::JUMP_RANGE;
/// Cells A* looks at before settling for the closest: a goal walled off from the hero
/// otherwise floods the whole town, 30 ms on Twin City.
const BUDGET: usize = 4000;
/// The longest way round (in cells) a walk order takes: about a screen across.
const MAX_DETOUR: f32 = 30.0;
/// Shorter than this (in cells) a walk is no move at all.
pub const STILL: f32 = 0.25;

fn cell_to_world(width: i32, c: IVec2) -> Vec2 {
    rules::geo::cell_to_world(width, c)
}

fn cell_delta(p: Vec2) -> Vec2 {
    Vec2::new(p.x / 64.0 + p.y / 32.0, p.y / 32.0 - p.x / 64.0)
}

fn world_to_cell(width: i32, p: Vec2) -> IVec2 {
    cell_delta(p - cell_to_world(width, IVec2::ZERO))
        .round()
        .as_ivec2()
}

/// Which way one goes out through the gate from `a` to `b`: toward the viewer.
fn along(a: IVec2, b: IVec2) -> IVec2 {
    let size = b - a;
    if size.y > size.x { IVec2::Y } else { IVec2::X }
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

    fn cells(&self) -> impl Iterator<Item = IVec2> {
        let Base { x, y, w, h } = *self;
        (y - h + 1..=y).flat_map(move |y| (x - w + 1..=x).map(move |x| IVec2::new(x, y)))
    }

    /// Whether it is a piece of the wall whose gate is the cells from `a` to `b`, and not of what
    /// leads there.
    pub fn of_gate(&self, a: IVec2, b: IVec2) -> bool {
        self.x >= a.x - 4
            && self.x - self.w < b.x + 4
            && self.y >= a.y - 4
            && self.y - self.h < b.y + 4
            && (IVec2::new(self.x, self.y) - a).dot(along(a, b)) >= 0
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
    let mut start: Vec<(Base, usize)> = bases
        .iter()
        .copied()
        .enumerate()
        .map(|(i, b)| (b, i))
        .collect();
    start.sort_by_key(|&(b, _)| (b.x + b.y, b.x));
    let mut placed: Vec<(Base, usize)> = Vec::with_capacity(bases.len());
    for (base, i) in start {
        let at = placed
            .iter()
            .rposition(|&(b, _)| b.before(&base))
            .map_or(0, |p| p + 1);
        placed.insert(at, (base, i));
    }
    placed.into_iter().map(|(_, i)| i).collect()
}

struct AniCache<'a> {
    vfs: &'a Vfs,
    files: HashMap<String, HashMap<String, Vec<String>>>,
}

impl AniCache<'_> {
    fn get_slice(&mut self, file: &str, section: &str) -> Option<&[String]> {
        let file_lower = file.bytes().any(|b| b.is_ascii_uppercase());
        let map = if !file_lower && self.files.contains_key(file) {
            &self.files[file]
        } else {
            let key = file.to_ascii_lowercase();
            self.files
                .entry(key)
                .or_insert_with(|| self.vfs.read(file).map(|d| ani(&d)).unwrap_or_default())
        };
        let list = if !section.bytes().any(|b| b.is_ascii_uppercase()) {
            map.get(section)
        } else {
            map.get(&section.to_ascii_lowercase())
        }?;
        (!list.is_empty()).then_some(list.as_slice())
    }

    fn frames(&mut self, file: &str, section: &str) -> Option<Vec<String>> {
        self.get_slice(file, section).map(|s| s.to_vec())
    }

    fn first(&mut self, file: &str, section: &str) -> Option<String> {
        self.get_slice(file, section).map(|s| s[0].clone())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn flat_world(n: i32) -> World {
        let cells = (n * n) as usize;
        World {
            id: data::get().home().map,
            width: n,
            height: n,
            blocked: vec![false; cells],
            surface: vec![0; cells],
            water: vec![0; cells],
            wet: vec![],
            altitude: vec![0; cells],
            ground: vec![0; cells],
            landings: OnceLock::new(),
            ways: OnceLock::new(),
            tile_px: 0.0,
            tile_origin: Vec2::ZERO,
            tiles_w: 0,
            tiles_h: 0,
            tiles: vec![],
            backs: vec![],
            sprites: vec![],
            effects: vec![],
            portals: vec![],
            dmap_effects: 0,
            sprite_grid: SpatialGrid::default(),
            effect_grid: SpatialGrid::default(),
            water_picture: None,
        }
    }

    #[test]
    fn water_visibility_matches_projected_centres() {
        let mut world = flat_world(37);
        world.height = 29;
        world.water.truncate(37 * 29);
        let cells = [(0, 0), (36, 0), (0, 28), (36, 28), (15, 17), (20, 6)];
        for (x, y) in cells {
            world.water[y * 37 + x] = 192;
        }
        world.wet = wet_bits(&world.water);
        for (x, y) in cells {
            let centre = world.cell_to_world(IVec2::new(x as i32, y as i32));
            for dx in [-128.25, -64.01, -64.0, 0.0, 64.0, 64.01, 96.5] {
                for dy in [-320.0, -32.01, -32.0, 0.0, 32.0, 32.01] {
                    let min = centre + Vec2::new(dx, dy);
                    for span in [Vec2::ZERO, Vec2::new(96.0, 250.0), Vec2::new(1440.0, 900.0)] {
                        let max = min + span;
                        let margin = Vec2::new(64.0, 32.0);
                        let expected = cells.iter().any(|&(x, y)| {
                            let p = world.cell_to_world(IVec2::new(x as i32, y as i32));
                            p.cmpge(min - margin).all() && p.cmple(max + margin).all()
                        });
                        assert_eq!(world.has_water_in(min, max), expected, "{min}..{max}");
                    }
                }
            }
        }
    }

    #[test]
    fn enclosed_water_gaps_stop_at_land_and_map_edges() {
        let water = tq::map::Cell {
            surface: 1,
            ..Default::default()
        };
        for (art, surface, access, coverage) in [
            ("desert", 0, 1, 192),
            ("brave", 0, 0, 192),
            ("woods", 19, 0, 255),
            ("woods", 19, 1, 255),
            ("faction", 12, 1, 192),
            ("p-arena", 3, 1, 192),
        ] {
            let mut cells = [water; 25];
            let gap = tq::map::Cell {
                surface,
                access,
                altitude: 0,
            };
            cells[11..14].fill(gap);
            assert_eq!(&water_coverage(art, 5, &cells)[11..14], &[coverage; 3]);
            cells[13].surface = 9;
            assert_eq!(&water_coverage(art, 5, &cells)[11..14], &[0; 3]);
            cells[13..15].fill(gap);
            assert_eq!(&water_coverage(art, 5, &cells)[11..15], &[0; 4]);
        }
    }

    #[test]
    fn island_water_continues_across_blocked_ground_and_bridge_cells() {
        let mut world = flat_world(5);
        let mut cells = vec![
            tq::map::Cell {
                surface: 1,
                ..Default::default()
            };
            25
        ];
        for (c, (surface, access)) in
            cells[10..14]
                .iter_mut()
                .zip([(3, 0), (3, 1), (15, 1), (15, 0)])
        {
            c.surface = surface;
            c.access = access;
        }
        world.water = water_coverage("island", 5, &cells);
        let mask = world.water_mask();
        assert_eq!(&mask[20..28], &[0, 0, 192, 16, 255, 32, 255, 48]);
        assert_eq!(water_coverage("n-newplain", 5, &cells)[11], 0);
    }

    #[test]
    fn water_runs_under_a_bridge_but_not_its_landings() {
        let cells: Vec<_> = [
            [13, 0, 15, 0, 13],
            [1, 0, 15, 0, 1],
            [1, 0, 15, 0, 1],
            [1, 0, 0, 0, 1],
            [1, 0, 15, 0, 13],
        ]
        .as_flattened()
        .iter()
        .map(|&surface| tq::map::Cell {
            surface,
            ..Default::default()
        })
        .collect();
        let water = water_coverage("woods", 5, &cells);
        assert_eq!(water[..5], [0; 5]);
        assert_eq!(water[5..15], [255; 10]);
        assert_eq!(water[15..20], [255, 0, 0, 0, 255]);
        assert_eq!(water[20..], [255, 0, 0, 0, 0]);
    }

    #[test]
    fn water_distance_reaches_both_sides_without_wrapping_rows() {
        let mut world = flat_world(5);
        world.water.fill(255);
        world.water[10] = 0;
        let mask = world.water_mask();
        let cell = |i: usize| [mask[2 * i], mask[2 * i + 1]];
        assert_eq!(cell(10), [0, 0]);
        assert_eq!(cell(6), [255, 23]);
        assert_eq!(cell(16), [255, 23]);
        assert_eq!(cell(9), [255, 71]);
        assert_eq!(cell(14), [255, 64]);
    }

    #[test]
    fn melee_path_stops_at_the_cheapest_reachable_neighbor() {
        let mut world = flat_world(5);
        let mob = IVec2::new(3, 2);
        let start = IVec2::new(1, 2);
        let adjacent = IVec2::new(2, 2);
        assert_eq!(world.path(start, mob), [adjacent, mob]);
        assert_eq!(world.path_within(start, mob, 1), [adjacent]);
        assert!(world.path_within(adjacent, mob, 1).is_empty());

        let blocked = world.at(adjacent).unwrap();
        world.blocked[blocked] = true;
        // Not diagonally past the blocked cell's corner, but round it.
        assert_eq!(
            world.path_within(start, mob, 1),
            [IVec2::new(1, 1), IVec2::new(2, 1)]
        );
    }

    fn dash(world: &World, from: IVec2, aim: IVec2) -> (IVec2, Option<(IVec2, IVec2)>) {
        use rules::geo::cell;
        let (to, leap) = world.dash(from.as_vec2(), aim.as_vec2(), 14);
        (cell(to), leap.map(|(a, b)| (cell(a), cell(b))))
    }

    #[test]
    fn blade_tempest_leaps_a_rail_but_not_water() {
        let mut world = flat_world(16);
        let rail = world.at(IVec2::new(3, 1)).unwrap();
        world.blocked[rail] = true;
        let from = IVec2::new(1, 1);
        assert_eq!(
            dash(&world, from, IVec2::new(11, 1)),
            (
                IVec2::new(11, 1),
                Some((IVec2::new(2, 1), IVec2::new(4, 1)))
            )
        );
        world.surface[rail] = 1;
        assert_eq!(
            dash(&world, from, IVec2::new(11, 1)),
            (IVec2::new(2, 1), None)
        );
    }

    #[test]
    fn blade_tempest_leaps_out_of_enclosed_platform() {
        let mut world = flat_world(20);
        let center = IVec2::new(5, 5);
        // Enclose `center` completely with a 1-cell ring of obstacles.
        for dy in -1..=1 {
            for dx in -1..=1 {
                if dx != 0 || dy != 0 {
                    let i = world.at(center + IVec2::new(dx, dy)).unwrap();
                    world.blocked[i] = true;
                }
            }
        }
        assert_eq!(
            dash(&world, center, IVec2::new(15, 5)),
            (
                IVec2::new(15, 5),
                Some((IVec2::new(5, 5), IVec2::new(7, 5)))
            )
        );
        // Elevate the enclosed platform like a roof: dashing off works, dashing up does not.
        let ci = world.at(center).unwrap();
        world.altitude[ci] = 100;
        assert_eq!(
            dash(&world, center, IVec2::new(15, 5)),
            (
                IVec2::new(15, 5),
                Some((IVec2::new(5, 5), IVec2::new(7, 5)))
            )
        );
        assert_eq!(
            dash(&world, IVec2::new(3, 5), IVec2::new(15, 5)),
            (
                IVec2::new(15, 5),
                Some((IVec2::new(3, 5), IVec2::new(7, 5)))
            )
        );
    }

    #[test]
    fn straight_walk_checks_each_crossed_cell() {
        let mut world = flat_world(5);
        let from = world.cell_to_world(IVec2::new(1, 1)) + Vec2::new(2.0, 1.0);
        let to = world.cell_to_world(IVec2::new(3, 2)) + Vec2::new(3.0, 2.0);
        assert!(world.clear_walk(false, from, to));
        for middle in [IVec2::new(2, 1), IVec2::new(2, 2)] {
            let index = world.at(middle).unwrap();
            world.blocked[index] = true;
            assert!(!world.clear_walk(false, from, to));
            assert!(!world.clear_walk(false, to, from));
            world.blocked[index] = false;
        }
        // Straight along a cell axis, where one of the edge distances divides by zero.
        let a = world.cell_to_world(IVec2::new(0, 2));
        assert!(world.clear_walk(false, a, world.cell_to_world(IVec2::new(4, 2))));
    }

    fn body(x: f32, y: f32, soft: bool) -> Body {
        Body {
            at: Vec2::new(x, y),
            soft,
        }
    }

    /// How near any of `bodies` the walk along `points` from `from` comes, in cells.
    fn nearest(world: &World, from: Vec2, points: &[Vec2], bodies: &[Body]) -> f32 {
        let mut near = f32::INFINITY;
        let mut at = world.cell_at(from);
        for &p in points {
            let to = world.cell_at(p);
            for b in bodies {
                let d = to - at;
                let t = ((b.at - at).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
                near = near.min((at + d * t).distance(b.at));
            }
            at = to;
        }
        near
    }

    /// Walks as the hero does, frame by frame: along a planned way, slid round who it brushes,
    /// planning again once it presses into someone, and stopping if that doesn't help. The
    /// steps it took, and where it ended.
    fn walk(world: &World, from: Vec2, to: Vec2, bodies: &[Body]) -> (Vec<Vec2>, Vec2) {
        let mut pos = from;
        let mut route: VecDeque<Vec2> = world.route_among(false, pos, to, 0, bodies).into();
        let mut leg = (Vec2::NAN, Vec2::NAN);
        let mut steps = Vec::new();
        let (mut pressed, mut looked) = (0, 0u32);
        for _ in 0..2000 {
            if route.is_empty() {
                break;
            }
            // Someone in the stretch ahead: it plans again.
            if route
                .front()
                .is_some_and(|&next| !world.clear_among(false, pos, next, bodies))
                && looked == 0
            {
                route = world.route_among(false, pos, to, 0, bodies).into();
                looked = 9;
            }
            looked = looked.saturating_sub(1);
            let Some(_) = route.front() else { break };
            let start = pos;
            advance(&mut pos, &mut leg, &mut route, 0.15);
            let want = pos;
            pos = world.shove(start, want, bodies, false);
            if pos != want
                && let Some(&next) = route.front()
            {
                leg = (pos, next);
            }
            let (asked, gone) = (cells_between(start, want), cells_between(start, pos));
            if gone < 0.25 * asked {
                pressed += 1;
                match pressed {
                    1 => route = world.route_among(false, pos, to, 0, bodies).into(),
                    3.. => route.clear(),
                    _ => {}
                }
            } else {
                pressed = 0;
            }
            if pos != start {
                steps.push(pos - start);
            }
        }
        (steps, pos)
    }

    #[test]
    fn a_walk_slides_round_a_role_it_brushes_and_never_into_it() {
        let world = flat_world(16);
        let roles = [body(7.0, 7.0, false)];
        let from = world.point_at(Vec2::new(3.0, 7.3));
        let to = world.point_at(Vec2::new(11.0, 7.3));
        let mut pos = from;
        let mut leg = (Vec2::NAN, Vec2::NAN);
        let mut route = VecDeque::from([to]);
        for _ in 0..200 {
            let start = pos;
            advance(&mut pos, &mut leg, &mut route, 0.1);
            let want = pos;
            pos = world.shove(start, want, &roles, false);
            if pos != want {
                leg = (pos, to);
            }
            assert!(world.cell_at(pos).distance(roles[0].at) >= GAP - 1e-3);
            assert!(
                cells_between(start, pos) > 0.02 || route.is_empty(),
                "stuck at {pos}"
            );
        }
        assert_eq!(pos, to);
    }

    #[test]
    fn a_way_goes_round_a_role_and_beside_one_on_the_goal() {
        let world = flat_world(16);
        let roles = [body(7.0, 7.0, false)];
        let from = world.point_at(Vec2::new(3.0, 7.0));
        let to = world.point_at(Vec2::new(11.0, 7.0));
        assert!(!world.clear_among(false, from, to, &roles));
        let way = world.route_among(false, from, to, 0, &roles);
        assert_eq!(way.last(), Some(&to));
        assert!(nearest(&world, from, &way, &roles) >= GAP, "{way:?}");

        let on = world.route_among(false, from, world.cell_to_world(IVec2::splat(7)), 0, &roles);
        let end = world.world_to_cell(*on.last().unwrap());
        assert_eq!((end - IVec2::splat(7)).abs().max_element(), 1, "{on:?}");
        assert!(nearest(&world, from, &on, &roles) >= GAP);
    }

    #[test]
    fn a_hero_or_npc_in_a_doorway_is_passed_but_a_monster_is_not() {
        // A wall down x = 6 with a door at (6, 5).
        let mut world = flat_world(12);
        for y in 0..12 {
            if y != 5 {
                world.set_blocked([6, y], true);
            }
        }
        let from = world.cell_to_world(IVec2::new(2, 5));
        let to = world.cell_to_world(IVec2::new(10, 5));
        let through = |soft| {
            let way = world.route_among(false, from, to, 0, &[body(6.0, 5.0, soft)]);
            way.last().is_some_and(|&p| world.world_to_cell(p).x > 6)
        };
        assert!(through(true), "a hero in the door is passed through");
        assert!(!through(false), "a monster in the door is not");
        // With a way round, even a hero is walked round.
        let open = flat_world(12);
        let way = open.route_among(false, from, to, 0, &[body(6.0, 5.0, true)]);
        assert!(nearest(&open, from, &way, &[body(6.0, 5.0, true)]) >= GAP);
    }

    #[test]
    fn two_on_one_spot_step_off_different_ways() {
        let world = flat_world(12);
        let at = world.cell_to_world(IVec2::splat(5));
        let here = [body(5.0, 5.0, true)];
        let a = world.open_spot(at, &here, 1).unwrap();
        let b = world.open_spot(at, &here, 2).unwrap();
        assert_ne!(a, b);
        for spot in [a, b] {
            assert!(world.cell_at(spot).distance(here[0].at) >= GAP);
            assert!(cells_between(at, spot) < 1.5);
        }
        // From exactly on another, any way out is free.
        let out = world.shove(at, a, &here, false);
        assert_eq!(out, a);
    }

    #[test]
    fn walking_through_crowds_never_jitters_nor_enters_a_role() {
        let mut rng = crate::monster::Rng(0x5eed_1234);
        let mut arrived = 0;
        for _ in 0..300 {
            let world = flat_world(24);
            let mut roles = Vec::new();
            for _ in 0..rng.range(1, 9) {
                let c = IVec2::new(rng.range(6, 17) as i32, rng.range(6, 17) as i32);
                if roles.iter().all(|b: &Body| b.at != c.as_vec2()) {
                    roles.push(body(c.x as f32, c.y as f32, rng.below(2) == 0));
                }
            }
            let side = |rng: &mut crate::monster::Rng| rng.range(10, 90) as f32 / 10.0;
            let from = world.point_at(Vec2::new(side(&mut rng), 1.0 + side(&mut rng) / 4.0));
            let to = world.point_at(Vec2::new(
                side(&mut rng) + 12.0,
                20.0 + side(&mut rng) / 4.0,
            ));
            let (steps, end) = walk(&world, from, to, &roles);
            let mut at = world.cell_at(from);
            // Where it turned more than a right angle: once in a while, as it finds a way round,
            // but never back and forth.
            let mut turns = Vec::new();
            for (i, step) in steps.iter().enumerate() {
                let next = world.cell_at(world.point_at(at) + *step);
                for b in &roles {
                    let keep = GAP.min(at.distance(b.at));
                    assert!(next.distance(b.at) >= keep - 2e-3, "{next} inside {b:?}");
                }
                if i > 0 && cell_delta(steps[i - 1]).dot(cell_delta(*step)) < 0.0 {
                    assert!(
                        turns.last().is_none_or(|&t| i - t > 4),
                        "back and forth at {next}"
                    );
                    turns.push(i);
                }
                at = next;
            }
            assert!(turns.len() <= 3, "{} turns: {roles:?}", turns.len());
            if cells_between(end, to) < 0.3 {
                arrived += 1;
            }
        }
        assert!(arrived > 250, "only {arrived} of 300 walks got there");
    }

    #[test]
    fn route_goes_round_a_short_wall_but_not_a_long_one() {
        let mut world = flat_world(12);
        let wall = |world: &mut World, ys: std::ops::Range<i32>| {
            for y in ys {
                let i = world.at(IVec2::new(4, y)).unwrap();
                world.blocked[i] = true;
            }
        };
        wall(&mut world, 0..3);
        let from = world.cell_to_world(IVec2::new(1, 1));
        let to = world.cell_to_world(IVec2::new(7, 1)) + Vec2::new(5.0, 3.0);
        let route = world.route(from, to, 0);
        assert_eq!(route.last(), Some(&to));
        let cells = world.path(IVec2::new(1, 1), IVec2::new(7, 1)).len();
        assert!(route.len() * 2 < cells, "{route:?}");
        let mut at = from;
        for &p in &route {
            assert!(world.clear_walk(false, at, p));
            at = p;
        }

        // Walled off nearly to the edge: it walks up to the wall rather than all the way round.
        wall(&mut world, 3..11);
        let route = world.route(from, to, 0);
        assert_eq!(route.len(), 1);
        assert_eq!(world.world_to_cell(route[0]), IVec2::new(3, 1));

        // A blocked goal is walked toward, up to the wall.
        let goal = world.cell_to_world(IVec2::new(4, 2));
        let near = world.route(world.cell_to_world(IVec2::new(1, 2)), goal, 0);
        assert_eq!(
            near.last().map(|&p| world.world_to_cell(p)),
            Some(IVec2::new(3, 2))
        );

        // At the wall, a cursor beyond it slides the hero along it.
        let at_wall = near[0];
        let slide = world.route(at_wall, world.cell_to_world(IVec2::new(6, 6)), 0);
        assert_eq!(slide.len(), 1);
        let cell = world.world_to_cell(slide[0]);
        assert_eq!(cell.x, 3);
        assert!(cell.y > 2, "{cell:?}");
    }

    #[test]
    fn hero_walks_any_way_and_turns_back_at_once() {
        use crate::hero::{Hero, Profession};
        use crate::role::{Look, Model, RoleDb};

        let root = tq::pack_dir();
        if !root.exists() {
            return;
        }
        let vfs = std::sync::Arc::new(Vfs::pack(&root).unwrap());
        let db = RoleDb::load(&vfs).unwrap();
        let look = Look {
            body: 3,
            armor: 130250,
            head: 0,
            stance: 420,
            right: Some(420309),
            left: None,
            mount: None,
        };
        let mut model = Model::load(&vfs, &db, &look).unwrap();
        let world = flat_world(9);
        let mut hero = Hero::new(&world, IVec2::splat(4), Profession(10), 1);
        let origin = hero.pos;
        let mut now = 0.0;
        let tick = |hero: &mut Hero, model: &mut Model, now: &mut f64| {
            *now += 8.0;
            hero.update(*now, &world, None, &db, model);
        };

        hero.walk_to_point(origin + Vec2::new(40.0, 7.0));
        tick(&mut hero, &mut model, &mut now);
        tick(&mut hero, &mut model, &mut now);
        assert!(hero.pos.x > origin.x);

        let previous = hero.pos;
        let back = origin - Vec2::new(30.0, 11.0);
        hero.walk_to_point(back);
        tick(&mut hero, &mut model, &mut now);
        assert!(hero.pos.x < previous.x);
        for _ in 0..200 {
            tick(&mut hero, &mut model, &mut now);
        }
        assert_eq!(hero.pos, back);
        assert!(!hero.busy());

        // A cursor held on the hero doesn't move or turn it.
        let facing = hero.pose(now, &mut model, &db).facing_deg;
        for offset in [Vec2::X * 2.0, Vec2::NEG_X * 3.0, Vec2::Y] {
            hero.walk_to_point(back + offset);
            tick(&mut hero, &mut model, &mut now);
            assert_eq!(hero.pos, back);
            assert_eq!(hero.pose(now, &mut model, &db).facing_deg, facing);
        }
    }

    #[test]
    fn hero_walks_round_others_and_steps_off_one_it_stands_on() {
        use crate::hero::{Hero, Profession};
        use crate::role::{Look, Model, RoleDb};

        let root = tq::pack_dir();
        if !root.exists() {
            return;
        }
        let vfs = std::sync::Arc::new(Vfs::pack(&root).unwrap());
        let db = RoleDb::load(&vfs).unwrap();
        let look = Look {
            body: 3,
            armor: 130250,
            head: 0,
            stance: 420,
            right: Some(420309),
            left: None,
            mount: None,
        };
        let mut model = Model::load(&vfs, &db, &look).unwrap();
        let world = flat_world(16);
        let monster = body(8.0, 8.0, false);
        let mut hero = Hero::new(&world, IVec2::new(4, 8), Profession(10), 1);
        hero.bodies = vec![monster];
        let goal = world.cell_to_world(IVec2::new(12, 8));
        let mut now = 0.0;
        for _ in 0..400 {
            now += 16.0;
            hero.walk_to_point(goal);
            hero.update(now, &world, None, &db, &mut model);
            let at = world.cell_at(hero.pos);
            assert!(
                at.distance(monster.at) >= GAP - 1e-3,
                "{at} inside the monster"
            );
        }
        assert!(
            cells_between(hero.pos, goal) < 0.1,
            "stopped at {}",
            hero.pos
        );

        // Come in on another hero's cell, it steps off by itself.
        let mut hero = Hero::new(&world, IVec2::splat(4), Profession(10), 1);
        hero.bodies = vec![body(4.0, 4.0, true)];
        for _ in 0..120 {
            now += 16.0;
            hero.update(now, &world, None, &db, &mut model);
        }
        assert!(world.cell_at(hero.pos).distance(Vec2::splat(4.0)) >= GAP);
        assert!(!hero.busy());

        // A jump onto a monster lands beside it.
        let mut hero = Hero::new(&world, IVec2::new(2, 2), Profession(10), 1);
        hero.bodies = vec![body(9.0, 9.0, false)];
        hero.jump_to(Vec2::splat(9.0));
        for _ in 0..120 {
            now += 16.0;
            hero.update(now, &world, None, &db, &mut model);
        }
        let off = world.cell_at(hero.pos).distance(Vec2::splat(9.0));
        assert!((GAP..1.5).contains(&off), "{off}");
    }

    #[test]
    fn a_far_way_goes_to_the_nearest_goal_and_keeps_out_of_other_portals() {
        let mut world = flat_world(24);
        let (door, goal) = (IVec2::new(12, 12), IVec2::new(12, 20));
        let map = MapId::by_key("twin_city").unwrap();
        world.portals = vec![Portal {
            cell: door,
            dest_map: map,
            dest_cell: IVec2::ZERO,
        }];
        let from = IVec2::new(12, 4);
        let near_door = |c: IVec2| (c - door).abs().max_element() <= 1;
        let way = world.way(false, from, &[IVec2::new(23, 23), goal], 0, &[]);
        assert_eq!(way.last(), Some(&goal));
        assert!(!way.iter().any(|&c| near_door(c)), "{way:?}");
        let way = world.way(false, from, &[goal], 3, &[]);
        assert_eq!(way.last().unwrap().y, 17);
        // Walking there, no leg cuts across it either; going to it, the way ends on it.
        let mut at = world.cell_to_world(from);
        for next in world.travel(false, at, world.cell_to_world(goal), &[]) {
            assert!(!crosses(at, next, &[door], &world));
            at = next;
        }
        assert_eq!(world.way(false, from, &[door], 0, &[]).last(), Some(&door));
    }

    #[test]
    fn client_portals_resolve_and_trigger() {
        let root = tq::pack_dir();
        if !root.exists() {
            return;
        }
        let vfs = Vfs::pack(&root).unwrap();

        // Every exit takes whoever steps onto it where the data says.
        for key in ["twin_city", "job_center", "stable"] {
            let map = MapId::by_key(key).unwrap();
            let world = World::load(&vfs, map).unwrap();
            for exit in &map.get().exits {
                let at = IVec2::from_array(exit.at);
                let portal = world
                    .portal(at + IVec2::ONE, at)
                    .unwrap_or_else(|| panic!("{key} -> {} portal", exit.to));
                assert_eq!(portal.dest_map, exit.to);
                assert_eq!(portal.dest_cell, IVec2::from_array(exit.land));
            }
        }

        let tc = World::load(&vfs, MapId::by_key("twin_city").unwrap()).unwrap();
        // Landing cell 68,351 is adjacent to Desert portal 67,350: leaving it does not bounce,
        // stepping onto the portal cell itself still enters.
        assert!(
            tc.portal(IVec2::new(68, 351), IVec2::new(69, 351))
                .is_none()
        );
        assert!(
            tc.portal(IVec2::new(68, 351), IVec2::new(67, 351))
                .is_none()
        );
        let desert = tc
            .portal(IVec2::new(68, 351), IVec2::new(67, 350))
            .expect("Twin City -> Desert portal");
        assert_eq!(desert.dest_map.key(), "desert_city");

        // Removing or moving a portal must also remove its "Exit" effect.
        let mut tc = tc;
        assert!(tc.effects.iter().any(|e| e.name == "Exit"));
        tc.set_portals(Vec::new());
        assert!(tc.effects.iter().all(|e| e.name != "Exit"));
    }

    #[test]
    fn minimap_bridges_picks_bridge_sprites_in_order() {
        assert!(is_bridge("data/map/mapobj/1-plain/plain/bridge06.dds"));
        assert!(is_bridge("data/map/mapobj/1-canyon/cbridge04.dds"));
        assert!(is_bridge("data/map/mapobj/woods/wbridge01.dds"));
        assert!(!is_bridge("data/map/puzzle/seabed/bridge/pic0001.dds"));
        assert!(!is_bridge("data/map/mapobj/1-plain/plain/tree01.dds"));

        let mut w = flat_world(10);
        w.tile_origin = Vec2::new(100.0, 50.0);
        w.sprites = vec![
            Sprite {
                pos: Vec2::new(120.0, 70.0),
                frames: vec!["data/map/mapobj/1-plain/plain/tree01.dds".into()],
                interval: 0,
                base: Base::new(1, 1, (1, 1)),
                part: false,
                deck: false,
                plant: None,
                shape: OnceLock::new(),
            },
            Sprite {
                pos: Vec2::new(140.0, 90.0),
                frames: vec!["data/map/mapobj/1-canyon/cbridge05.dds".into()],
                interval: 0,
                base: Base::new(5, 5, (1, 1)),
                part: false,
                deck: false,
                plant: None,
                shape: OnceLock::new(),
            },
            Sprite {
                pos: Vec2::new(110.0, 60.0),
                frames: vec!["data/map/mapobj/1-plain/plain/bridge06.dds".into()],
                interval: 0,
                base: Base::new(2, 2, (1, 1)),
                part: true,
                deck: true,
                plant: None,
                shape: OnceLock::new(),
            },
        ];
        assert_eq!(
            w.minimap_bridges(),
            vec![
                (
                    "data/map/mapobj/1-plain/plain/bridge06.dds".into(),
                    Vec2::new(10.0, 10.0),
                ),
                (
                    "data/map/mapobj/1-canyon/cbridge05.dds".into(),
                    Vec2::new(40.0, 40.0),
                ),
            ]
        );
    }
}
