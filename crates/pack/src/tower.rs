//! The tower's maps, joined from pieces of the client's mazes and ice crypts.
//!
//! A map is planned as rooms and ways on a grid of `BLOCK` cells. Its ground is then laid with
//! patches cut out of the old maps, as large as fit: every tile lies beside one that it lies
//! beside in an old map. A tile brings its open cells, and the walls that lean over the ground
//! bring the pictures drawn before who walks behind them.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use glam::IVec2;
use image::{RgbaImage, imageops};
use tq::Vfs;
use tq::map::{Cover, DMap, Puzzle, ani};

const COUNT: usize = 100;
/// How many floors one look lasts.
const LASTS: usize = 5;
const TILE: i32 = 128;
/// Cells along a side of the plan's squares: how far the walls' own pieces reach.
const BLOCK: i32 = 8;
const NONE: u16 = u16::MAX;
/// The rim's fire reaches so far from a hall's middle, and nobody may stand past it in the hall.
const RIM: i32 = 22;
const ANI: &str = "ani\\icecrypt.ani";

struct Look {
    name: &'static str,
    /// The old maps it is cut from.
    from: &'static [&'static str],
    /// Nothing but dark.
    void: Option<u16>,
    /// Leaning walls: the picture before each, and the tile of the wall that it goes with.
    leaning: &'static [(&'static str, &'static str)],
    /// Where a piece of wall would follow itself, and look stamped.
    again: &'static [(&'static str, &'static str)],
    /// What stands on open ground.
    pillars: &'static [&'static str],
}

const LOOKS: [Look; 3] = [
    Look {
        name: "rock",
        from: &[
            "maze01",
            "maze02",
            "maze03",
            "maze04",
            "maze05",
            "maze06",
            "maze07",
            "maze08",
            "maze09",
            "icecrypt-lev3",
            "icecrypt-lev4",
        ],
        void: None,
        leaning: &[
            ("icecrypt36.tga", "link/02/pic051"),
            ("icecrypt37.tga", "link/02/pic217"),
        ],
        again: &[
            ("link/02/pic128", "link/02/pic151"),
            ("link/02/pic008", "link/02/pic038"),
            ("link/02/pic032", "link/02/pic062"),
            ("link/02/pic056", "link/02/pic086"),
        ],
        pillars: &[
            "icecrypt26.tga",
            "icecrypt30.tga",
            "icecrypt31.tga",
            "icecrypt32.tga",
            "icecrypt34.tga",
        ],
    },
    Look {
        name: "ice",
        from: &["icecrypt-lev1", "icecrypt-lev2"],
        void: None,
        leaning: &[],
        again: &[
            ("link/01/pic060", "link/01/pic124"),
            ("link/01/pic084", "link/01/pic148"),
            ("link/01/pic108", "link/01/pic172"),
            ("link/01/pic132", "link/01/pic196"),
        ],
        pillars: &[
            "icecrypt17.tga",
            "icecrypt18.tga",
            "icecrypt19.tga",
            "icecrypt20.tga",
        ],
    },
    Look {
        name: "lava",
        from: &["icecrypt-lev5", "icecrypt-lev6"],
        void: Some(NONE),
        leaning: &[],
        again: &[],
        pillars: &[],
    },
];

/// SplitMix64: the same map from the same number, always.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn from(&mut self, low: i32, high: i32) -> i32 {
        low + self.below((high - low + 1) as usize) as i32
    }
}

/// A set of a kit's tiles.
type Set = [u64; 7];

fn has(set: &Set, i: usize) -> bool {
    set[i / 64] >> (i % 64) & 1 == 1
}

fn add(set: &mut Set, i: usize) {
    set[i / 64] |= 1 << (i % 64);
}

fn both(a: &Set, b: &Set) -> Set {
    std::array::from_fn(|i| a[i] & b[i])
}

fn count(set: &Set) -> u32 {
    set.iter().map(|w| w.count_ones()).sum()
}

fn members(set: &Set) -> impl Iterator<Item = usize> + '_ {
    (set.iter().enumerate()).flat_map(|(w, &bits)| {
        let mut bits = bits;
        std::iter::from_fn(move || {
            (bits != 0).then(|| {
                let i = bits.trailing_zeros() as usize;
                bits &= bits - 1;
                w * 64 + i
            })
        })
    })
}

/// Right, left, down and up.
const WAYS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

/// An old map's ground, in a kit's tiles.
struct Sheet {
    w: i32,
    h: i32,
    tiles: Vec<u16>,
}

impl Sheet {
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y))
            .then(|| self.tiles[(y * self.w + x) as usize] as usize)
    }
}

/// Everything cut out of a look's old maps.
struct Kit {
    look: &'static Look,
    /// The puzzle's number of each tile.
    ids: Vec<u16>,
    void: usize,
    /// What may lie on each side of each tile, by `WAYS`.
    beside: [Vec<Set>; 4],
    /// Its open cells: `spot`'s bits.
    open: Vec<u16>,
    /// Ground without an edge, and that without a hole.
    floor: Set,
    flat: Set,
    /// Walls and the dark: nearly nothing open.
    shut: Set,
    sheets: Vec<Sheet>,
    spots: Vec<Vec<(usize, i32, i32)>>,
    /// Pictures that go with a tile: how far their anchor is from its corner, in pixels.
    leaning: Vec<(usize, IVec2, Cover)>,
    pillars: Vec<Cover>,
    /// A cell's `surface`, by which steps sound.
    surface: u16,
    layers: Vec<u8>,
}

/// A cell's middle on the ground's picture, `width` cells and `size` tiles being the map's.
fn pixel(cell: IVec2, cells: i32, size: IVec2) -> IVec2 {
    let origin = IVec2::new(
        32 * cells - size.x * TILE / 2,
        16 * cells - size.y * TILE / 2,
    );
    IVec2::new(32 * (cell.x - cell.y + cells), 16 * (cell.x + cell.y) + 16) - origin
}

/// Which of a tile's 16 cells has its middle at `p`, from the tile's corner.
fn spot(p: IVec2) -> usize {
    (p.y / 16 * 2 + p.x / 64) as usize
}

fn middle(spot: usize) -> IVec2 {
    let (row, col) = (spot as i32 / 2, spot as i32 % 2);
    IVec2::new(col * 64 + if row % 2 == 0 { 32 } else { 0 }, row * 16)
}

struct Pictures<'a> {
    vfs: &'a Vfs,
    tiles: HashMap<String, Vec<String>>,
    covers: HashMap<String, Vec<String>>,
    seen: HashMap<String, Option<RgbaImage>>,
}

impl Pictures<'_> {
    fn get(&mut self, path: &str) -> Option<&RgbaImage> {
        let vfs = self.vfs;
        (self.seen.entry(path.to_ascii_lowercase()))
            .or_insert_with(|| {
                let t = vfs.picture(path)?;
                RgbaImage::from_raw(t.width, t.height, t.pixels)
            })
            .as_ref()
    }

    fn tile_path(&self, id: u16) -> Option<String> {
        self.tiles.get(&format!("puzzle{id}"))?.first().cloned()
    }

    fn tile(&mut self, id: u16) -> Option<&RgbaImage> {
        let path = self.tile_path(id)?;
        self.get(&path)
    }

    /// Its place in the walls' picture, which is 24 tiles wide; `None` for another tile.
    fn number(&self, id: u16) -> Option<i32> {
        let path = self.tile_path(id)?;
        path.split_once("/link/")?
            .1
            .split_once("pic")?
            .1
            .split_once('.')?
            .0
            .parse()
            .ok()
    }

    fn cover(&mut self, section: &str) -> Option<&RgbaImage> {
        let path = self.covers.get(section)?.first()?.clone();
        self.get(&path)
    }
}

/// How bright and how blue the ground is round a cell's middle.
fn shade(picture: &RgbaImage, at: IVec2) -> Option<[f32; 3]> {
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for dy in -6..=6 {
        for dx in -12..=12 {
            let p = at + IVec2::new(dx, dy);
            if p.x < 0 || p.y < 0 || p.x >= picture.width() as i32 || p.y >= picture.height() as i32
            {
                continue;
            }
            let c = picture.get_pixel(p.x as u32, p.y as u32).0;
            let solid = f32::from(c[3]) / 255.0;
            for i in 0..3 {
                sum[i] += f32::from(c[i]) * solid;
            }
            n += 1.0;
        }
    }
    (n > 0.0).then(|| sum.map(|s| s / n))
}

impl Kit {
    fn cut(look: &'static Look, vfs: &Vfs, pictures: &mut Pictures) -> Result<Self> {
        let mut maps = Vec::new();
        for art in look.from {
            let (_, dmap) = DMap::find(vfs, art)?;
            let puzzle = Puzzle::parse(&vfs.read(&dmap.puzzle).context("no puzzle")?)?;
            maps.push((dmap, puzzle));
        }
        // Tiles of the other look stand in some corners by mistake.
        let mut seen: BTreeMap<u16, u32> = BTreeMap::new();
        for &t in maps.iter().flat_map(|(_, p)| &p.tiles) {
            *seen.entry(t).or_default() += 1;
        }
        let void = if look.void == Some(NONE) {
            NONE
        } else {
            let dark = (seen.iter()).filter(|&(&t, _)| {
                pictures
                    .tile(t)
                    .is_some_and(|p| p.pixels().all(|c| c.0[..3] == [0; 3]))
            });
            *dark.max_by_key(|&(_, n)| n).context("no dark tile")?.0
        };
        let ids: Vec<u16> = seen.keys().copied().collect();
        ensure!(ids.len() <= 64 * 7, "{} tiles", ids.len());
        let index = |t: u16| ids.binary_search(&t).unwrap();
        let void = index(void);

        let sheets: Vec<Sheet> = (maps.iter())
            .map(|(_, p)| Sheet {
                w: p.width as i32,
                h: p.height as i32,
                tiles: p.tiles.iter().map(|&t| index(t) as u16).collect(),
            })
            .collect();
        let mut spots = vec![Vec::new(); ids.len()];
        let mut pairs: [BTreeMap<(usize, usize), u32>; 2] = Default::default();
        for (s, sheet) in sheets.iter().enumerate() {
            for y in 0..sheet.h {
                for x in 0..sheet.w {
                    let t = sheet.at(x, y).unwrap();
                    spots[t].push((s, x, y));
                    for (way, pairs) in [(1, 0), (0, 1)].iter().zip(&mut pairs) {
                        if let Some(next) = sheet.at(x + way.0, y + way.1) {
                            *pairs.entry((t, next)).or_default() += 1;
                        }
                    }
                }
            }
        }
        // What the old maps' makers joined once by mistake shows as a seam.
        let mut beside: [Vec<Set>; 4] = std::array::from_fn(|_| vec![[0; 7]; ids.len()]);
        let mut torn = 0;
        for (down, pairs) in pairs.iter().enumerate() {
            // Most of a wall's tiles have one that always follows: the rest of the same wall.
            let mut sides: [BTreeMap<usize, (u32, u32)>; 2] = Default::default();
            for (&(a, b), &times) in pairs {
                for (side, t) in sides.iter_mut().zip([a, b]) {
                    let (all, most) = side.entry(t).or_default();
                    *all += times;
                    *most = times.max(*most);
                }
            }
            for (&(a, b), &times) in pairs {
                let walls = [a, b]
                    .iter()
                    .filter(|&&t| pictures.number(ids[t]).is_some())
                    .count();
                let seam = seam(pictures, ids[a], ids[b], down == 1);
                // A wall beside itself looks stamped.
                let is = |t: usize, end: &str| {
                    pictures.tile_path(ids[t]).is_some_and(|p| p.contains(end))
                };
                let same = a == b && walls > 0 && a != void
                    || look.again.iter().any(|(x, y)| is(a, x) && is(b, y));
                let broken = [sides[0][&a], sides[1][&b]]
                    .iter()
                    .any(|&(all, most)| times < 3 && most * 10 >= all * 8 && most > times);
                if same || broken || times < 3 && seam > 20.0 {
                    torn += 1;
                    continue;
                }
                add(&mut beside[down * 2][a], b);
                add(&mut beside[down * 2 + 1][b], a);
            }
        }

        // Open where it mostly is, but under what stands there.
        let mut votes = vec![[[0u32; 2]; 16]; ids.len()];
        let mut surfaces: BTreeMap<u16, u32> = BTreeMap::new();
        for (dmap, puzzle) in &maps {
            let size = IVec2::new(puzzle.width as i32, puzzle.height as i32);
            let mut under = vec![false; dmap.cells.len()];
            for c in &dmap.covers {
                for y in (c.y - c.base.1.min(20) + 1).max(0)..=c.y {
                    for x in (c.x - c.base.0.min(20) + 1).max(0)..=c.x {
                        under[(y * dmap.width as i32 + x) as usize] = true;
                    }
                }
            }
            for (i, cell) in dmap.cells.iter().enumerate() {
                let at = IVec2::new(i as i32 % dmap.width as i32, i as i32 / dmap.width as i32);
                let p = pixel(at, dmap.width as i32, size);
                let tile = IVec2::new(p.x.div_euclid(TILE), p.y.div_euclid(TILE));
                if under[i] || tile.cmplt(IVec2::ZERO).any() || tile.cmpge(size).any() {
                    continue;
                }
                let t = index(puzzle.tiles[(tile.y * size.x + tile.x) as usize]);
                votes[t][spot(p - tile * TILE)][usize::from(cell.access == 0)] += 1;
                if cell.access == 0 {
                    *surfaces.entry(cell.surface).or_default() += 1;
                }
            }
        }
        let mut open: Vec<u16> = (votes.iter())
            .map(|v| {
                let ours = |s: &usize| v[*s][1] * 10 >= (v[*s][0] + v[*s][1]) * 6 && v[*s][1] > 0;
                (0..16).filter(ours).fold(0, |bits, s| bits | 1 << s)
            })
            .collect();
        open[void] = 0;

        // The leaning walls' pictures, each as far from its wall as it mostly is.
        let size_of = |p: &Puzzle| IVec2::new(p.width as i32, p.height as i32);
        let mut leaning = Vec::new();
        for (section, with) in look.leaning {
            let with = (0..ids.len())
                .find(|&i| pictures.tile_path(ids[i]).is_some_and(|p| p.contains(with)))
                .with_context(|| format!("no {with}"))?;
            let mut places: BTreeMap<([i32; 2], [i32; 2], [i32; 2]), u32> = BTreeMap::new();
            for (dmap, puzzle) in &maps {
                for c in dmap.covers.iter().filter(|c| c.section == *section) {
                    let anchor = pixel(IVec2::new(c.x, c.y), dmap.width as i32, size_of(puzzle));
                    let corner = anchor - IVec2::from(c.offset);
                    let tile = corner.div_euclid(IVec2::splat(TILE));
                    for dy in -1..=6 {
                        for dx in -1..=4 {
                            let at = tile + IVec2::new(dx, dy);
                            let t = (at.cmpge(IVec2::ZERO).all()
                                && at.cmplt(size_of(puzzle)).all())
                            .then(|| puzzle.tiles[(at.y * puzzle.width as i32 + at.x) as usize]);
                            if t == Some(ids[with]) {
                                let key =
                                    ((anchor - at * TILE).into(), c.offset.into(), c.base.into());
                                *places.entry(key).or_default() += 1;
                            }
                        }
                    }
                }
            }
            let (&(from, offset, base), _) = places
                .iter()
                .max_by_key(|&(_, n)| n)
                .with_context(|| format!("no place of {section}"))?;
            let cover = Cover {
                ani: "ani\\mapscene02.ani".into(),
                section: (*section).into(),
                x: 0,
                y: 0,
                base: base.into(),
                offset: offset.into(),
                interval: 100,
            };
            // Its picture is the wall's: who stands on it would stand on the wall.
            let picture = pictures.cover(section).context("no picture")?.clone();
            let corner = IVec2::from(from) - IVec2::from(offset);
            let number = pictures.number(ids[with]).context("not a wall")?;
            for sheet in &sheets {
                for at in (0..sheet.w * sheet.h).map(|i| IVec2::new(i % sheet.w, i / sheet.w)) {
                    if sheet.at(at.x, at.y) != Some(with) {
                        continue;
                    }
                    for (dx, dy) in (-4..=4).flat_map(|dy| (-4..=4).map(move |dx| (dx, dy))) {
                        let Some(t) = sheet.at(at.x + dx, at.y + dy) else {
                            continue;
                        };
                        // Only the wall's own tiles: its number is as far off as it lies.
                        if pictures.number(ids[t]) != Some(number + dy * 24 + dx) {
                            continue;
                        }
                        for s in 0..16 {
                            let p = middle(s) + IVec2::new(dx, dy) * TILE - corner;
                            let inside = p.cmpge(IVec2::ZERO).all()
                                && p.x < picture.width() as i32
                                && p.y < picture.height() as i32;
                            if inside && picture.get_pixel(p.x as u32, p.y as u32).0[3] > 127 {
                                open[t] &= !(1 << s);
                            }
                        }
                    }
                }
            }
            leaning.push((with, IVec2::from(from), cover));
        }

        // The floor's own colour; an open cell that has another is a wall's or the void's.
        let element = |i: &usize| {
            pictures
                .tile_path(ids[*i])
                .is_some_and(|p| p.contains("/element/"))
        };
        let ground: BTreeSet<usize> = (0..ids.len()).filter(element).collect();
        let (mut floor, mut flat) = ([0; 7], [0; 7]);
        for &t in &ground {
            if open[t] != 0 {
                add(&mut floor, t);
            }
            if open[t] == u16::MAX {
                add(&mut flat, t);
            }
        }
        let mut mean = ([0.0f32; 3], 0.0f32);
        for t in members(&flat) {
            let Some(p) = pictures.tile(ids[t]) else {
                continue;
            };
            let c = shade(p, IVec2::splat(TILE / 2)).unwrap();
            mean = (std::array::from_fn(|i| mean.0[i] + c[i]), mean.1 + 1.0);
        }
        let mean = mean.0.map(|s| s / mean.1);
        let mut shut = 0;
        for t in 0..ids.len() {
            let Some(p) = pictures.tile(ids[t]) else {
                continue;
            };
            for s in (0..16)
                .filter(|s| open[t] >> s & 1 == 1)
                .collect::<Vec<_>>()
            {
                let c = shade(p, middle(s)).unwrap();
                let light = c.iter().sum::<f32>() / mean.iter().sum::<f32>();
                if !(0.55..1.75).contains(&light) {
                    open[t] &= !(1 << s);
                    shut += 1;
                }
            }
        }

        let mut walls = [0; 7];
        (0..ids.len())
            .filter(|&t| open[t].count_ones() <= 5)
            .for_each(|t| add(&mut walls, t));

        let mut pillars = Vec::new();
        for section in look.pillars {
            let mut all: Vec<&Cover> = (maps.iter())
                .flat_map(|(d, _)| &d.covers)
                .filter(|c| c.section == *section)
                .collect();
            all.sort_by_key(|c| (c.base, c.offset));
            let c = all
                .get(all.len() / 2)
                .with_context(|| format!("no {section}"))?;
            pillars.push(Cover {
                ani: c.ani.clone(),
                section: c.section.clone(),
                ..**c
            });
        }
        println!(
            "{}: {} tiles, {} floor, {} flat; {torn} torn joins left out; {shut} cells shut that lay on no floor",
            look.name,
            ids.len(),
            count(&floor),
            count(&flat)
        );
        let art = &vfs.read(&DMap::find(vfs, look.from[0])?.0.file).unwrap();
        Ok(Self {
            look,
            void,
            beside,
            open,
            floor,
            flat,
            shut: walls,
            sheets,
            spots,
            leaning,
            pillars,
            surface: *surfaces.iter().max_by_key(|&(_, n)| n).unwrap().0,
            layers: layers(art)?,
            ids,
        })
    }
}

/// How much two tiles differ along the edge they share.
fn seam(pictures: &mut Pictures, a: u16, b: u16, down: bool) -> f32 {
    let line = |pictures: &mut Pictures, t: u16, last: bool| -> Vec<[f32; 3]> {
        let Some(p) = pictures.tile(t) else {
            return vec![[0.0; 3]; TILE as usize];
        };
        let end = if last { TILE as u32 - 1 } else { 0 };
        (0..TILE as u32)
            .map(|i| {
                let c = if down {
                    p.get_pixel(i, end)
                } else {
                    p.get_pixel(end, i)
                }
                .0;
                std::array::from_fn(|k| f32::from(c[k]) * f32::from(c[3]) / 255.0)
            })
            .collect()
    };
    let (a, b) = (line(pictures, a, true), line(pictures, b, false));
    // Blurred along the edge: the ground is grainy.
    let soft = |l: &[[f32; 3]], i: usize| -> [f32; 3] {
        let part = &l[i.saturating_sub(4)..(i + 5).min(l.len())];
        std::array::from_fn(|k| part.iter().map(|c| c[k]).sum::<f32>() / part.len() as f32)
    };
    let mut worst = 0.0f32;
    for i in (0..TILE as usize).step_by(4) {
        let (x, y) = (soft(&a, i), soft(&b, i));
        let off = (0..3).map(|k| (x[k] - y[k]).abs()).sum::<f32>() / 3.0;
        worst = worst.max(off);
    }
    worst
}

/// A map file's layers behind the ground, as they are.
fn layers(file: &[u8]) -> Result<Vec<u8>> {
    let mut out = None;
    sevenz_rust::decompress_with_extract_fn(Cursor::new(file), ".", |entry, reader, _| {
        if entry.name().to_ascii_lowercase().ends_with(".dmap") {
            let mut buf = Vec::new();
            reader.read_to_end(&mut buf)?;
            out = Some(buf);
        }
        Ok(true)
    })?;
    let d = out.context("no .dmap")?;
    let word = |at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap()) as usize;
    let mut at = 276 + word(272) * (word(268) * 6 + 4);
    at += 4 + 12 * word(at);
    let objects = word(at);
    at += 4;
    for _ in 0..objects {
        at += 4 + match word(at) {
            1 => 268,
            4 => 416,
            10 => 72,
            _ => 276,
        };
    }
    Ok(d[at..].to_vec())
}

#[derive(Clone, Copy)]
struct Room {
    at: IVec2,
    size: IVec2,
}

impl Room {
    fn squares(self) -> impl Iterator<Item = IVec2> {
        (0..self.size.x * self.size.y)
            .map(move |i| self.at + IVec2::new(i % self.size.x, i / self.size.x))
    }

    fn middle(self) -> IVec2 {
        self.at * BLOCK + self.size * BLOCK / 2
    }

    /// Squares between it and `other`, along the farther way.
    fn gap(self, other: Self) -> i32 {
        let a = other.at - (self.at + self.size);
        let b = self.at - (other.at + other.size);
        a.max(b).max_element()
    }

    /// A room of `size` against its side `way`, moved `by` along it.
    fn beside(self, way: IVec2, size: IVec2, by: i32) -> Self {
        let along = if way.x != 0 { IVec2::Y } else { IVec2::X };
        let at = match (way.x, way.y) {
            (1, _) => IVec2::new(self.at.x + self.size.x, self.at.y),
            (-1, _) => IVec2::new(self.at.x - size.x, self.at.y),
            (_, 1) => IVec2::new(self.at.x, self.at.y + self.size.y),
            _ => IVec2::new(self.at.x, self.at.y - size.y),
        };
        Self {
            at: at + along * by,
            size,
        }
    }
}

struct Plan {
    ground: BTreeSet<(i32, i32)>,
    start: IVec2,
    halls: Vec<IVec2>,
    /// Where the side ways end.
    sides: Vec<IVec2>,
    end: IVec2,
}

const TURNS: [IVec2; 4] = [IVec2::X, IVec2::Y, IVec2::NEG_X, IVec2::NEG_Y];

/// Squares of nothing between two rooms that don't meet, for the walls between them.
const APART: i32 = 3;

fn plan(dice: &mut Dice, halls: usize) -> Plan {
    'again: loop {
        let mut rooms = vec![Room {
            at: IVec2::ZERO,
            size: IVec2::new(dice.from(2, 3), dice.from(2, 3)),
        }];
        let mut cut: BTreeSet<(i32, i32)> = BTreeSet::new();
        let mut hall_at = Vec::new();
        let mut way = TURNS[dice.below(4)];
        // From room `from` a way of `long` squares, and what it leads to.
        let grow = |rooms: &mut Vec<Room>,
                    dice: &mut Dice,
                    from: usize,
                    way: IVec2,
                    long: i32,
                    to: Option<IVec2>| {
            let along = if way.x != 0 { IVec2::Y } else { IVec2::X };
            let lane = way.abs() * long + along * 2;
            let side = |size: IVec2| (size * along).element_sum();
            let room = rooms[from].beside(way, lane, dice.from(0, side(rooms[from].size) - 2));
            let clear = |new: Room, but: usize| {
                (rooms.iter().enumerate()).all(|(i, r)| i == but || r.gap(new) >= APART)
            };
            if !clear(room, from) {
                return false;
            }
            let next = to.map(|size| room.beside(way, size, -dice.from(0, side(size) - 2)));
            if next.is_some_and(|next| {
                !clear(next, rooms.len()) || next.gap(rooms[from]) < long.min(APART)
            }) {
                return false;
            }
            rooms.push(room);
            rooms.extend(next);
            true
        };
        for hall in 0..=halls {
            let from = rooms.len() - 1;
            let last = hall == halls;
            let size = if last {
                IVec2::new(2, 2)
            } else {
                [IVec2::new(5, 5), IVec2::new(4, 5), IVec2::new(5, 4)][dice.below(3)]
            };
            let long = if last { 3 } else { dice.from(3, 5) };
            let turned = (0..12).any(|_| {
                let turn = TURNS[dice.below(4)];
                // On straight ahead now and then, never back.
                if turn == -way || turn == way && dice.below(3) > 0 {
                    return false;
                }
                let grown = grow(&mut rooms, dice, from, turn, long, Some(size));
                if grown {
                    way = turn;
                }
                grown
            });
            if !turned {
                continue 'again;
            }
            if !last {
                hall_at.push(rooms.len() - 1);
            }
        }
        let main = rooms.len();
        let mut sides = Vec::new();
        for _ in 0..dice.from(2, 3) {
            let grown = (0..24).any(|_| {
                let from = dice.below(main - 2);
                let long = dice.from(3, 5);
                let turn = TURNS[dice.below(4)];
                let end = [IVec2::new(2, 2), IVec2::new(3, 2), IVec2::new(2, 3)][dice.below(3)];
                let bend = (dice.below(3) > 0).then_some(end);
                grow(&mut rooms, dice, from, turn, long, bend)
            });
            if !grown {
                continue 'again;
            }
            sides.push(rooms.len() - 1);
        }
        // Halls aren't boxes: corners that lead nowhere fall away.
        for &h in &hall_at {
            let hall = rooms[h];
            for corner in 0..4 {
                if dice.below(5) < 2 {
                    continue;
                }
                let bite = if dice.below(2) == 0 {
                    IVec2::new(1, 2)
                } else {
                    IVec2::new(2, 1)
                };
                let off = IVec2::new(corner % 2, corner / 2) * (hall.size - bite);
                let bite = Room {
                    at: hall.at + off,
                    size: bite,
                };
                let used = (rooms.iter().enumerate()).any(|(i, r)| i != h && r.gap(bite) < 1);
                if !used && (hall.size.min_element() > 4 || dice.below(2) == 0) {
                    cut.extend(bite.squares().map(|s| (s.x, s.y)));
                }
            }
        }
        let ground: BTreeSet<_> = (rooms.iter())
            .flat_map(|r| r.squares())
            .map(|s| (s.x, s.y))
            .filter(|s| !cut.contains(s))
            .collect();
        return Plan {
            ground,
            start: rooms[0].middle(),
            halls: hall_at.iter().map(|&h| rooms[h].middle()).collect(),
            sides: sides.iter().map(|&s| rooms[s].middle()).collect(),
            end: rooms[main - 1].middle(),
        };
    }
}

/// The ground being laid.
struct Bed<'a> {
    kit: &'a Kit,
    w: i32,
    h: i32,
    /// What the plan lets lie there.
    plan: Vec<Set>,
    may: Vec<Set>,
    laid: Vec<bool>,
}

impl Bed<'_> {
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.w).contains(&x) && (0..self.h).contains(&y)).then(|| (y * self.w + x) as usize)
    }

    /// Takes away what no longer fits beside `from`; whether something still fits everywhere.
    fn settle(&mut self, from: impl IntoIterator<Item = usize>) -> bool {
        let mut waits: VecDeque<usize> = from.into_iter().collect();
        while let Some(i) = waits.pop_front() {
            let (x, y) = (i as i32 % self.w, i as i32 / self.w);
            for (way, (dx, dy)) in WAYS.into_iter().enumerate() {
                let Some(j) = self.at(x + dx, y + dy) else {
                    continue;
                };
                let mut fits: Set = [0; 7];
                for t in members(&self.may[i]) {
                    let more = &self.kit.beside[way][t];
                    fits.iter_mut().zip(more).for_each(|(a, b)| *a |= b);
                }
                let left = both(&self.may[j], &fits);
                if left == self.may[j] {
                    continue;
                }
                if left == [0; 7] {
                    return false;
                }
                self.may[j] = left;
                waits.push_back(j);
            }
        }
        true
    }

    /// The patch round tile `at` of a sheet that may lie round `i`, within `reach`.
    fn patch(&self, i: usize, (s, sx, sy): (usize, i32, i32), reach: i32) -> Vec<(usize, usize)> {
        let (x, y) = (i as i32 % self.w, i as i32 / self.w);
        let sheet = &self.kit.sheets[s];
        let side = 2 * reach + 1;
        let mut seen = vec![false; (side * side) as usize];
        let mut out = Vec::new();
        let mut waits = VecDeque::from([(0, 0)]);
        seen[(reach * side + reach) as usize] = true;
        while let Some((dx, dy)) = waits.pop_front() {
            let (Some(j), Some(t)) = (self.at(x + dx, y + dy), sheet.at(sx + dx, sy + dy)) else {
                continue;
            };
            if !has(&self.may[j], t) {
                continue;
            }
            out.push((j, t));
            for (wx, wy) in WAYS {
                let (nx, ny) = (dx + wx, dy + wy);
                if nx.abs() <= reach && ny.abs() <= reach {
                    let k = ((ny + reach) * side + nx + reach) as usize;
                    if !std::mem::replace(&mut seen[k], true) {
                        waits.push_back((nx, ny));
                    }
                }
            }
        }
        out
    }

    /// Lays patches until all is ground, and says how many tiles came in each.
    fn lay(&mut self, dice: &mut Dice) -> Option<Vec<usize>> {
        let mut sizes = Vec::new();
        if !self.settle(0..self.may.len()) {
            return None;
        }
        let mut torn = 0;
        loop {
            // Where the fewest fit, walls first.
            let next = (0..self.may.len())
                .filter(|&i| !self.laid[i])
                .min_by_key(|&i| (self.plan[i] == self.kit.floor, count(&self.may[i]), i));
            let Some(i) = next else { return Some(sizes) };
            let spots: Vec<_> = members(&self.may[i])
                .flat_map(|t| &self.kit.spots[t])
                .collect();
            let mut patches: Vec<Vec<(usize, usize)>> = (0..48)
                .map(|_| self.patch(i, *spots[dice.below(spots.len())], 6))
                .collect();
            patches.sort_by_key(|p| std::cmp::Reverse(p.len()));
            patches.truncate(6);
            for reach in [3, 1, 0] {
                patches.push(self.patch(i, *spots[dice.below(spots.len())], reach));
            }
            let before = self.may.clone();
            let done = patches.iter().find(|patch| {
                self.may.clone_from(&before);
                for &(j, t) in *patch {
                    self.may[j] = [0; 7];
                    add(&mut self.may[j], t);
                }
                self.settle(patch.iter().map(|&(j, _)| j))
            });
            if let Some(patch) = done {
                let new = patch.iter().filter(|&&(j, _)| !self.laid[j]).count();
                patch.iter().for_each(|&(j, _)| self.laid[j] = true);
                sizes.push(new);
                continue;
            }
            // Nothing fits: takes up what lies round it.
            torn += 1;
            if torn > 60 {
                return None;
            }
            let reach = 4 + torn % 4;
            let (x, y) = (i as i32 % self.w, i as i32 / self.w);
            for j in 0..self.may.len() {
                let (jx, jy) = (j as i32 % self.w, j as i32 / self.w);
                if (jx - x).abs() <= reach && (jy - y).abs() <= reach {
                    self.laid[j] = false;
                }
                self.may[j] = if self.laid[j] {
                    before[j]
                } else {
                    self.plan[j]
                };
            }
            if !self.settle(0..self.may.len()) {
                return None;
            }
        }
    }
}

struct Map {
    n: usize,
    look: usize,
    dmap: DMap,
    tiles: Vec<u16>,
    size: IVec2,
    start: IVec2,
    halls: Vec<IVec2>,
    sides: Vec<IVec2>,
    end: IVec2,
}

/// Which look map `n`, the first being 1, has.
fn look_of(n: usize) -> usize {
    (n - 1) / LASTS % LOOKS.len()
}

fn build(kits: &[Kit], n: usize) -> Result<Map> {
    let look = look_of(n);
    let kit = &kits[look];
    // Not every plan fits on the tiles as it lies: each is moved a little before it's given up.
    const MOVES: u64 = 6;
    let halls = [1, 2, 2, 3][Dice(n as u64).below(4)];
    for try_ in 0..400 * MOVES {
        let mut dice = Dice(n as u64 * 1000 + try_ / MOVES);
        let plan = plan(&mut dice, halls);
        let mut dice = Dice(dice.next() ^ (try_ % MOVES));
        let by = IVec2::new(dice.from(0, 7), dice.from(0, 7));
        // The tiles that show it, with room for the walls and the dark round them.
        let picture = |s: (f32, f32)| (32.0 * 8.0 * (s.0 - s.1), 16.0 * 8.0 * (s.0 + s.1));
        let mut low = (f32::MAX, f32::MAX);
        let mut high = (f32::MIN, f32::MIN);
        for &(x, y) in &plan.ground {
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = picture(((x + dx) as f32, (y + dy) as f32));
                low = (low.0.min(p.0), low.1.min(p.1));
                high = (high.0.max(p.0), high.1.max(p.1));
            }
        }
        let corner = IVec2::new((low.0 / 128.0) as i32 - 10, (low.1 / 128.0) as i32 - 10);
        let size = IVec2::new((high.0 / 128.0) as i32 + 10, (high.1 / 128.0) as i32 + 10) - corner;
        // Even, so that the ground's middle and the cells' are one.
        let size = (size + 1) / 2 * 2;
        let mut void: Set = [0; 7];
        add(&mut void, kit.void);
        let all: Set = {
            let mut all = [0; 7];
            (0..kit.ids.len()).for_each(|i| add(&mut all, i));
            all
        };
        let off = by.as_vec2() / BLOCK as f32;
        let on = |p: (f32, f32)| {
            plan.ground
                .contains(&((p.0 - off.x).floor() as i32, (p.1 - off.y).floor() as i32))
        };
        let sets: Vec<Set> = (0..size.x * size.y)
            .map(|i| {
                let t = corner + IVec2::new(i % size.x, i / size.x);
                if i % size.x < 2
                    || i / size.x < 2
                    || i % size.x >= size.x - 2
                    || i / size.x >= size.y - 2
                {
                    return void;
                }
                let (x, y) = (t.x as f32 + 0.5, t.y as f32 + 0.5);
                let (u, v) = ((y + x / 2.0) / 2.0, (y - x / 2.0) / 2.0);
                let near = |by: f32| {
                    [-by, 0.0, by]
                        .map(|a| [-by, 0.0, by].map(|b| on((u + a, v + b))))
                        .concat()
                };
                if near(0.7).iter().all(|&on| on) {
                    return kit.floor;
                }
                // The pieces for a corner reach farther than those for a straight wall.
                let corner = (-1..=2)
                    .flat_map(|a| (-1..=2).map(move |b| (a, b)))
                    .any(|(a, b)| {
                        let (cu, cv) = (
                            (u - off.x).floor() + a as f32,
                            (v - off.y).floor() + b as f32,
                        );
                        let far = (u - off.x - cu).abs().max((v - off.y - cv).abs());
                        let round = [(-1, -1), (0, -1), (-1, 0), (0, 0)];
                        let ground = round.iter().filter(|&&(x, y)| {
                            plan.ground.contains(&(cu as i32 + x, cv as i32 + y))
                        });
                        far < 1.25 && ground.count() % 2 == 1
                    });
                if corner || near(0.45).iter().any(|&on| on) {
                    return all;
                }
                // A wall stands higher than the ground's edge, and a cliff hangs under it.
                let edge = (-7..=11).any(|k| {
                    let k = k as f32 / 4.0;
                    [-1.3, -0.65, 0.0, 0.65, 1.3]
                        .iter()
                        .any(|a| on((u + k + a, v + k - a)))
                });
                if edge { kit.shut } else { void }
            })
            .collect();
        let mut bed = Bed {
            kit,
            w: size.x,
            h: size.y,
            may: sets.clone(),
            laid: sets.iter().map(|s| *s == void).collect(),
            plan: sets,
        };
        let Some(patches) = bed.lay(&mut dice) else {
            continue;
        };
        let tiles: Vec<usize> = bed.may.iter().map(|s| members(s).next().unwrap()).collect();

        let cells = 2 * size.x + 4 * size.y;
        // A plan's cell as the map's: the ground's middle is the map's.
        let middle = corner * 2 + size;
        let moved = |c: IVec2| {
            // The middle of the ground, in half tiles, as a cell of the plan.
            let at = IVec2::new(middle.y + middle.x / 2, middle.y - middle.x / 2);
            c + by - at * 2 + IVec2::splat(cells / 2)
        };
        let mut map = Map {
            n,
            look,
            dmap: DMap {
                puzzle: format!("map\\puzzle\\{}.pul", name(n)),
                width: cells as u32,
                height: cells as u32,
                cells: vec![
                    tq::map::Cell {
                        access: 1,
                        surface: kit.surface,
                        altitude: 0
                    };
                    (cells * cells) as usize
                ],
                terrains: Vec::new(),
                covers: Vec::new(),
                effects: Vec::new(),
                layers: Vec::new(),
            },
            tiles: tiles.iter().map(|&t| kit.ids[t]).collect(),
            size,
            start: moved(plan.start),
            halls: plan.halls.iter().map(|&h| moved(h)).collect(),
            sides: plan.sides.iter().map(|&s| moved(s)).collect(),
            end: moved(plan.end),
        };
        for i in 0..cells * cells {
            let p = pixel(IVec2::new(i % cells, i / cells), cells, size);
            let tile = p.div_euclid(IVec2::splat(TILE));
            if tile.cmpge(IVec2::ZERO).all() && tile.cmplt(size).all() {
                let t = tiles[(tile.y * size.x + tile.x) as usize];
                let open = kit.open[t] >> spot(p - tile * TILE) & 1 == 1;
                map.dmap.cells[i as usize].access = (!open).into();
            }
        }
        for (i, &t) in tiles.iter().enumerate() {
            for (with, from, cover) in &kit.leaning {
                if t != *with {
                    continue;
                }
                let tile = IVec2::new(i as i32 % size.x, i as i32 / size.x);
                let cell = cell_at(tile * TILE + *from, cells, size);
                map.dmap.covers.push(Cover {
                    ani: cover.ani.clone(),
                    section: cover.section.clone(),
                    x: cell.x,
                    y: cell.y,
                    ..*cover
                });
            }
        }
        if let Some(from) = finish(&mut map, kit, &tiles, &mut dice) {
            let small: usize = patches.iter().filter(|&&p| p < 4).sum();
            let all: usize = patches.iter().sum();
            println!(
                "{} {}: plan {}, {} halls, {} patches for {all} tiles, {small} of them in patches under 4; {from} steps to the gate",
                name(n),
                kit.look.name,
                try_ / MOVES + 1,
                map.halls.len(),
                patches.len()
            );
            return Ok(map);
        }
    }
    anyhow::bail!("map {n} fits nowhere")
}

/// The cell whose middle is at `p` on the ground.
fn cell_at(p: IVec2, cells: i32, size: IVec2) -> IVec2 {
    let zero = pixel(IVec2::ZERO, cells, size);
    let (a, b) = ((p.x - zero.x) / 32, (p.y - zero.y) / 16);
    IVec2::new((a + b) / 2, (b - a) / 2)
}

fn open(dmap: &DMap, c: IVec2) -> bool {
    let side = IVec2::new(dmap.width as i32, dmap.height as i32);
    c.cmpge(IVec2::ZERO).all()
        && c.cmplt(side).all()
        && dmap.cells[(c.y * side.x + c.x) as usize].access == 0
}

/// The cells within `reach` of the middle.
fn around(reach: i32) -> impl Iterator<Item = IVec2> {
    let side = 2 * reach + 1;
    (0..side * side).map(move |i| IVec2::new(i % side, i / side) - reach)
}

/// Steps from `from` to every open cell.
fn walk(dmap: &DMap, from: IVec2) -> HashMap<IVec2, u32> {
    let open = |c| open(dmap, c);
    let mut seen = HashMap::new();
    if open(from) {
        seen.insert(from, 0);
    }
    let mut waits: VecDeque<IVec2> = seen.keys().copied().collect();
    while let Some(at) = waits.pop_front() {
        let steps = seen[&at] + 1;
        for d in around(1) {
            let to = at + d;
            if !seen.contains_key(&to) && rules::geo::can_step(at, to, open, |_| 0) {
                seen.insert(to, steps);
                waits.push_back(to);
            }
        }
    }
    seen
}

/// Puts the places on open ground and the pillars up, shuts what nobody can reach, and counts
/// the steps to the gate; `None` where the map doesn't do.
fn finish(map: &mut Map, kit: &Kit, tiles: &[usize], dice: &mut Dice) -> Option<u32> {
    let side = map.dmap.width as i32;
    let roomy = |dmap: &DMap, c: IVec2, r: i32| around(r).all(|d| open(dmap, c + d));
    let near = |dmap: &DMap, c: IVec2, r: i32, within: i32| {
        let mut all: Vec<IVec2> = around(within).collect();
        all.sort_by_key(|d| (d.length_squared(), d.x, d.y));
        all.into_iter().map(|d| c + d).find(|&p| roomy(dmap, p, r))
    };
    map.start = near(&map.dmap, map.start, 2, 8)?;
    map.end = near(&map.dmap, map.end, 2, 8)?;
    for i in 0..map.halls.len() {
        map.halls[i] = near(&map.dmap, map.halls[i], 3, 6)?;
    }
    for i in 0..map.sides.len() {
        map.sides[i] = near(&map.dmap, map.sides[i], 2, 8)?;
    }
    let reached = walk(&map.dmap, map.start);
    if !map.sides.iter().all(|s| reached.contains_key(s)) {
        return None;
    }
    // Pillars stand in the halls, off their middle, where the ground is flat all round.
    for hall in map.halls.clone() {
        if kit.pillars.is_empty() {
            break;
        }
        let mut stand: Vec<IVec2> = Vec::new();
        for _ in 0..30 {
            if stand.len() >= 3 {
                break;
            }
            let at = hall + IVec2::new(dice.from(-14, 14), dice.from(-14, 14));
            let p = pixel(at, side, map.size).div_euclid(IVec2::splat(TILE));
            let flat = (-1..=1).all(|dy| {
                (-1..=1).all(|dx| {
                    has(
                        &kit.flat,
                        tiles[((p.y + dy) * map.size.x + p.x + dx) as usize],
                    )
                })
            });
            if rules::geo::paces(at, hall) < 8
                || !flat
                || !roomy(&map.dmap, at, 4)
                || stand.iter().any(|&s| rules::geo::paces(s, at) < 9)
            {
                continue;
            }
            stand.push(at);
            let c = &kit.pillars[dice.below(kit.pillars.len())];
            map.dmap.covers.push(Cover {
                ani: c.ani.clone(),
                section: c.section.clone(),
                x: at.x,
                y: at.y,
                ..*c
            });
            for y in 0..c.base.1 {
                for x in 0..c.base.0 {
                    map.dmap.cells[((at.y - y) * side + at.x - x) as usize].access = 1;
                }
            }
        }
    }
    for (i, cell) in map.dmap.cells.iter_mut().enumerate() {
        let at = IVec2::new(i as i32 % side, i as i32 / side);
        if !reached.contains_key(&at) {
            cell.access = 1;
        }
    }
    check(map)
}

/// The steps from the start through each hall to the gate, where all of it can be walked and the
/// rim has its room in every hall.
fn check(map: &Map) -> Option<u32> {
    let mut steps = 0;
    let mut at = map.start;
    let halls = &map.halls;
    for &to in halls.iter().chain([&map.end]) {
        steps += walk(&map.dmap, at).get(&to)?;
        at = to;
    }
    for &hall in halls {
        // The last fire leaves an eye of 6 paces; before it one steps in from as far as 14.
        let eye = around(6).filter(|&d| open(&map.dmap, hall + d)).count();
        let hall_ = around(14).filter(|&d| open(&map.dmap, hall + d)).count();
        if eye * 10 < 13 * 13 * 9 || hall_ * 10 < 29 * 29 * 6 {
            return None;
        }
        // Whoever comes in stands past the fire.
        if rules::geo::paces(map.start, hall) <= RIM {
            return None;
        }
    }
    Some(steps)
}

fn name(n: usize) -> String {
    format!("tower{n:03}")
}

/// The client's own formats, as `tq::map` reads them.
fn files(map: &Map, kit: &Kit) -> Result<[(String, Vec<u8>); 2]> {
    let text = |out: &mut Vec<u8>, s: &str, len: usize| {
        out.extend(s.bytes());
        out.resize(out.len() + len - s.len(), 0);
    };
    let word = |out: &mut Vec<u8>, n: i32| out.extend(n.to_le_bytes());
    let dmap = &map.dmap;
    let mut d = Vec::new();
    word(&mut d, 1004);
    word(&mut d, 0);
    text(&mut d, &dmap.puzzle, 260);
    word(&mut d, dmap.width as i32);
    word(&mut d, dmap.height as i32);
    for (y, row) in dmap.cells.chunks(dmap.width as usize).enumerate() {
        let mut sum = 0u32;
        for (x, c) in row.iter().enumerate() {
            d.extend(c.access.to_le_bytes());
            d.extend(c.surface.to_le_bytes());
            d.extend(c.altitude.to_le_bytes());
            let (access, surface) = (u32::from(c.access), u32::from(c.surface));
            sum = sum.wrapping_add(access * (surface + y as u32 + 1));
            sum = sum.wrapping_add((c.altitude as i32 + 2) as u32 * (x as u32 + 1 + surface));
        }
        d.extend(sum.to_le_bytes());
    }
    word(&mut d, 0);
    word(&mut d, dmap.covers.len() as i32);
    for c in &dmap.covers {
        word(&mut d, 4);
        text(&mut d, &c.ani, 260);
        text(&mut d, &c.section, 128);
        for n in [
            c.x,
            c.y,
            c.base.0,
            c.base.1,
            c.offset.0,
            c.offset.1,
            c.interval as i32,
        ] {
            word(&mut d, n);
        }
    }
    d.extend(&kit.layers);
    let mut packed = sevenz_rust::SevenZWriter::new(Cursor::new(Vec::new()))?;
    let mut entry = sevenz_rust::SevenZArchiveEntry::new();
    entry.name = format!("{}.DMap", name(map.n));
    packed.push_archive_entry(entry, Some(&d[..]))?;

    let mut p = b"PUZZLE\0\0".to_vec();
    text(&mut p, ANI, 256);
    word(&mut p, map.size.x);
    word(&mut p, map.size.y);
    p.extend(map.tiles.iter().flat_map(|t| t.to_le_bytes()));
    Ok([
        (
            format!("map/map/{}.7z", name(map.n)),
            packed.finish()?.into_inner(),
        ),
        (format!("map/puzzle/{}.pul", name(map.n)), p),
    ])
}

/// Reads a map's files back and proves it: from the start through each hall to the gate on foot,
/// and no open cell over the void, on a wall's top or where nobody comes. Its steps and cells.
fn prove(map: &Map, [dmap, puzzle]: [&[u8]; 2], pictures: &mut Pictures) -> Result<(u32, usize)> {
    let dmap = DMap::load(dmap)?;
    let puzzle = Puzzle::parse(puzzle)?;
    let size = IVec2::new(puzzle.width as i32, puzzle.height as i32);
    let side = dmap.width as i32;
    let ways: Vec<IVec2> = [map.start]
        .iter()
        .chain(&map.halls)
        .chain([&map.end])
        .copied()
        .collect();
    let mut steps = 0;
    for way in ways.windows(2) {
        steps += walk(&dmap, way[0])
            .get(&way[1])
            .with_context(|| format!("no way to {}", way[1]))?;
    }
    let reached = walk(&dmap, map.start);
    let opened = dmap.cells.iter().filter(|c| c.access == 0).count();
    ensure!(
        reached.len() == opened,
        "{} of {opened} open cells can be reached",
        reached.len()
    );
    let leaning = |c: &&Cover| {
        LOOKS
            .iter()
            .any(|l| l.leaning.iter().any(|(s, _)| *s == c.section))
    };
    for &cell in reached.keys() {
        let p = pixel(cell, side, size);
        let tile = p.div_euclid(IVec2::splat(TILE));
        let inside = tile.cmpge(IVec2::ZERO).all() && tile.cmplt(size).all();
        ensure!(inside, "{cell} is off the ground");
        let t = puzzle.tiles[(tile.y * size.x + tile.x) as usize];
        let picture = pictures
            .tile(t)
            .with_context(|| format!("{cell} is over nothing"))?;
        // The ground under a foot, not its very middle: a dark crack is no void.
        let c = shade(picture, p - tile * TILE).unwrap();
        ensure!(
            c.iter().sum::<f32>() > 45.0,
            "{cell} is over the void: {c:?}"
        );
        for c in dmap.covers.iter().filter(leaning) {
            let at = p - pixel(IVec2::new(c.x, c.y), side, size) + IVec2::from(c.offset);
            let wall = pictures.cover(&c.section).context("no picture")?;
            let on = at.cmpge(IVec2::ZERO).all()
                && at.x < wall.width() as i32
                && at.y < wall.height() as i32
                && wall.get_pixel(at.x as u32, at.y as u32).0[3] > 127;
            ensure!(!on, "{cell} is on a wall");
        }
    }
    Ok((steps, opened))
}

/// The map as the game draws it, `small` times smaller, and over it, if asked, its open cells.
fn draw(map: &Map, pictures: &mut Pictures, small: u32, cells: bool) -> RgbaImage {
    let step = TILE as u32 / small;
    let shrink = |p: &RgbaImage| {
        let (w, h) = ((p.width() / small).max(1), (p.height() / small).max(1));
        imageops::resize(p, w, h, imageops::FilterType::Triangle)
    };
    let mut out = RgbaImage::from_pixel(
        map.size.x as u32 * step,
        map.size.y as u32 * step,
        [70, 20, 8, 255].into(),
    );
    let mut done: HashMap<u16, RgbaImage> = HashMap::new();
    for (i, &t) in map.tiles.iter().enumerate() {
        let Some(p) = pictures.tile(t) else { continue };
        let p = done.entry(t).or_insert_with(|| shrink(p));
        let (x, y) = (i as u32 % map.size.x as u32, i as u32 / map.size.x as u32);
        imageops::overlay(&mut out, p, (x * step).into(), (y * step).into());
    }
    let side = map.dmap.width as i32;
    let mut covers: Vec<&Cover> = map.dmap.covers.iter().collect();
    covers.sort_by_key(|c| c.x + c.y);
    for c in covers {
        let at = pixel(IVec2::new(c.x, c.y), side, map.size) - IVec2::from(c.offset);
        if let Some(p) = pictures.cover(&c.section) {
            let at = at / small as i32;
            imageops::overlay(&mut out, &shrink(p), at.x.into(), at.y.into());
        }
    }
    let mut mark = |c: IVec2, r: i32, colour: [u8; 4]| {
        let p = pixel(c, side, map.size) / small as i32;
        for dy in -r..=r {
            for dx in -2 * r..=2 * r {
                let (x, y) = (p.x + dx, p.y + dy);
                if x >= 0 && y >= 0 && x < out.width() as i32 && y < out.height() as i32 {
                    out.put_pixel(x as u32, y as u32, colour.into());
                }
            }
        }
    };
    if cells {
        for (i, c) in map.dmap.cells.iter().enumerate() {
            if c.access == 0 {
                mark(
                    IVec2::new(i as i32 % side, i as i32 / side),
                    0,
                    [60, 255, 60, 255],
                );
            }
        }
        mark(map.start, 3, [80, 160, 255, 255]);
        map.halls
            .iter()
            .for_each(|&h| mark(h, 3, [255, 60, 60, 255]));
        mark(map.end, 3, [255, 230, 60, 255]);
    }
    out
}

/// Makes the maps numbered `which`, or all, in `assets/game`.
pub fn make(root: &Path, which: &[&str]) -> Result<()> {
    let which: Vec<usize> = match which {
        [] => (1..=COUNT).collect(),
        some => some.iter().map(|n| n.parse()).collect::<Result<_, _>>()?,
    };
    let vfs = Vfs::pack(&tq::pack_dir())?;
    let list = |path: &str| -> Result<_> {
        Ok(ani(&vfs
            .read(path)
            .with_context(|| format!("no {path}"))?))
    };
    let mut pictures = Pictures {
        vfs: &vfs,
        tiles: list("ani/icecrypt.ani")?,
        covers: list("ani/mapscene02.ani")?,
        seen: HashMap::new(),
    };
    let kits = (LOOKS.iter())
        .map(|look| Kit::cut(look, &vfs, &mut pictures).with_context(|| look.name))
        .collect::<Result<Vec<_>>>()?;
    let next = std::sync::atomic::AtomicUsize::new(0);
    let made = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get().min(8)) {
            s.spawn(|| {
                while let Some(&n) =
                    which.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let map = build(&kits, n);
                    made.lock().unwrap().push((n, map));
                }
            });
        }
    });
    let mut made = made.into_inner().unwrap();
    made.sort_by_key(|m| m.0);
    let out = root.join("build/tower");
    std::fs::create_dir_all(&out)?;
    let mut places = String::from(
        "# The tower's rooms, the maps `tower001` and on. `pack tower` writes this: don't change it by hand.\n",
    );
    for (n, map) in made {
        let map = map?;
        let files = files(&map, &kits[map.look])?;
        let (steps, cells) = prove(&map, files.each_ref().map(|f| &f.1[..]), &mut pictures)
            .with_context(|| name(n))?;
        println!("{}: {steps} steps, all {cells} cells good", name(n));
        let list = |all: &[IVec2]| {
            let all: Vec<String> = all.iter().map(|c| format!("[{}, {}]", c.x, c.y)).collect();
            all.join(", ")
        };
        places += &format!(
            "\n[[rooms]]\nlook = \"{}\"\nstart = {}\nhalls = [{}]\nsides = [{}]\nend = {}\n",
            LOOKS[map.look].name,
            list(&[map.start]),
            list(&map.halls),
            list(&map.sides),
            list(&[map.end]),
        );
        for (path, data) in files {
            crate::dds::save(&root.join("assets/game").join(path), &data)?;
        }
        for (cells, end) in [(false, ""), (true, "-cells")] {
            let picture =
                image::DynamicImage::ImageRgba8(draw(&map, &mut pictures, 4, cells)).to_rgb8();
            picture.save(out.join(format!("{}{end}.jpg", name(n))))?;
        }
    }
    if which.len() == COUNT {
        std::fs::write(root.join("data/tower_rooms.toml"), places)?;
    }
    println!("drawn in {}", out.display());
    Ok(())
}
