//! Maps: `ini/GameMap.dat`, `.DMap` (often inside a `.7z`), `.pul` puzzles, `.scene` parts
//! and `.ani` picture lists.
//!
//! DMap: u32 version, u32, char[260] puzzle, u32 width, height, then per row width ×
//! (u16 access, u16 surface, i16 altitude) and a u32 checksum; u32 portals × (x, y, index);
//! u32 objects × (u32 type, body): 1 terrain char[260] scene, i32 x, y; 4 cover char[260] ani,
//! char[128] section, i32 x, y, base w, h, offset x, y, interval; 10 effect char[64], i32 x, y;
//! 15 sound char[260], i32 x, y, range, volume; then u32 layers × (u32 index, u32 type):
//! 4 scene layer i32 move rate x, y (percent), u32 objects × (u32 type, body): 8 puzzle
//! char[260] path, 3 scene char[260] ani, char[128] section, i32 × 6.

use std::collections::HashMap;
use std::io::Cursor;

use anyhow::{Context, Result, bail};

use crate::{Vfs, cstr, i32_at, u32_at};

pub struct MapInfo {
    pub id: u32,
    pub file: String,
    pub puzzle_size: u32,
}

/// The `ini/GameMap.dat` entry of the client map whose file is named `art`.
pub fn find_art(vfs: &Vfs, art: &str) -> Result<MapInfo> {
    let maps = game_maps(&vfs.read("ini/GameMap.dat").context("no GameMap.dat")?)?;
    if let Some(map) = maps.into_iter().find(|m| art_name(&m.file) == art) {
        return Ok(map);
    }
    // A map of ours isn't in the client's list.
    let file = format!("map/map/{art}.7z");
    anyhow::ensure!(vfs.exists(&file), "no client map {art}");
    Ok(MapInfo {
        id: 0,
        file,
        puzzle_size: 128,
    })
}

/// A map file's name without folder or extension: `map/map/desert.7z` is `desert`.
pub fn art_name(file: &str) -> String {
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    name.split('.').next().unwrap_or(name).to_ascii_lowercase()
}

pub fn game_maps(data: &[u8]) -> Result<Vec<MapInfo>> {
    let count = u32_at(data, 0)? as usize;
    let mut at = 4;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let id = u32_at(data, at)?;
        let len = u32_at(data, at + 4)? as usize;
        let file = cstr(
            data.get(at + 8..at + 8 + len)
                .context("GameMap.dat ends early")?,
        );
        let puzzle_size = u32_at(data, at + 8 + len)?;
        at += 12 + len;
        out.push(MapInfo {
            id,
            file,
            puzzle_size,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy, Default)]
pub struct Cell {
    pub access: u16,
    pub surface: u16,
    pub altitude: i16,
}

pub struct Terrain {
    pub scene: String,
    pub x: i32,
    pub y: i32,
}

#[derive(Clone)]
pub struct Cover {
    pub ani: String,
    pub section: String,
    pub x: i32,
    pub y: i32,
    pub base: (i32, i32),
    pub offset: (i32, i32),
    pub interval: u32,
}

pub struct MapEffect {
    pub name: String,
    /// World pixel coordinates (same space as `cell_to_world`).
    pub x: i32,
    pub y: i32,
}

/// A layer drawn behind the ground that follows the view at `move_rate` percent, around
/// the map centre.
pub struct BackLayer {
    pub move_rate: (i32, i32),
    pub puzzles: Vec<String>,
}

pub struct DMap {
    pub puzzle: String,
    pub width: u32,
    pub height: u32,
    pub cells: Vec<Cell>,
    pub terrains: Vec<Terrain>,
    pub covers: Vec<Cover>,
    pub effects: Vec<MapEffect>,
    pub layers: Vec<BackLayer>,
}

impl DMap {
    /// The client map whose file is named `art` (`map/map/desert.7z` is `desert`), and its
    /// DMap; the first `ini/GameMap.dat` entry, where several maps share a file.
    pub fn find(vfs: &Vfs, art: &str) -> Result<(MapInfo, Self)> {
        let info = find_art(vfs, art)?;
        let mut dmap = Self::load(
            &vfs.read(&info.file)
                .with_context(|| format!("no {}", info.file))?,
        )?;
        // The client's map leaves out this piece of the south gate's top, right above ct080.
        if art == "n-newplain"
            && let Some(below) = dmap.covers.iter().find(|c| c.section == "ct080.tga")
        {
            let (x, y) = below.offset;
            dmap.covers.push(Cover {
                section: "ct081.tga".into(),
                offset: (x, y + 116),
                ..below.clone()
            });
        }
        Ok((info, dmap))
    }

    /// A scene part standing on `(x, y)`, its last cell, overrides the ground under it.
    pub fn stamp(&mut self, x: i32, y: i32, part: &ScenePart) {
        let (width, height) = (self.width as i32, self.height as i32);
        for (i, &(access, _, alt)) in part.cells.iter().enumerate() {
            let (x, y) = (x - i as i32 % part.base.0, y - i as i32 / part.base.0);
            if (0..width).contains(&x) && (0..height).contains(&y) {
                let cell = &mut self.cells[(y * width + x) as usize];
                cell.access = (access != 0).into();
                cell.altitude = alt as i16;
            }
        }
    }

    /// Every terrain's scene stamped, for walking the map without drawing it.
    pub fn stamp_scenes(&mut self, vfs: &Vfs) {
        for terrain in std::mem::take(&mut self.terrains) {
            for part in vfs
                .read(&terrain.scene)
                .and_then(|d| scene(&d).ok())
                .unwrap_or_default()
            {
                self.stamp(terrain.x + part.cell.0, terrain.y + part.cell.1, &part);
            }
        }
    }

    pub fn load(file_bytes: &[u8]) -> Result<Self> {
        if file_bytes.starts_with(b"7z\xBC\xAF\x27\x1C") {
            let mut dmap = None;
            let size = file_bytes.len() as u64;
            let mut file = Cursor::new(file_bytes);
            let mut archive =
                sevenz_rust::Archive::read(&mut file, size, &[]).context("read map .7z")?;
            // Its own check goes a byte at a time, longer than all the rest; ours is the same sum.
            archive.folders.iter_mut().for_each(|f| f.has_crc = false);
            archive.files.iter_mut().for_each(|f| f.has_crc = false);
            let none = sevenz_rust::Password::empty();
            sevenz_rust::SevenZReader::from_archive(archive, file, none)
                .for_each_entries(|entry, reader| {
                    if dmap.is_none() && entry.name().to_ascii_lowercase().ends_with(".dmap") {
                        let mut buf = Vec::with_capacity(entry.size() as usize);
                        reader.read_to_end(&mut buf)?;
                        if ![0, u64::from(crc32fast::hash(&buf))].contains(&entry.crc) {
                            return Err(sevenz_rust::Error::ChecksumVerificationFailed);
                        }
                        dmap = Some(buf);
                    }
                    Ok(true)
                })
                .context("unpack map .7z")?;
            return Self::parse(&dmap.context("no .dmap in the .7z")?);
        }
        Self::parse(file_bytes)
    }

    fn parse(d: &[u8]) -> Result<Self> {
        let puzzle = cstr(d.get(8..268).context("short DMap")?);
        let (width, height) = (u32_at(d, 268)?, u32_at(d, 272)?);
        let mut at = 276;
        let mut cells = Vec::with_capacity((width * height) as usize);
        for _ in 0..height {
            let row = d
                .get(at..at + width as usize * 6)
                .context("DMap cells end early")?;
            cells.extend(row.as_chunks::<6>().0.iter().map(|c| Cell {
                access: u16::from_le_bytes([c[0], c[1]]),
                surface: u16::from_le_bytes([c[2], c[3]]),
                altitude: i16::from_le_bytes([c[4], c[5]]),
            }));
            at += width as usize * 6 + 4;
        }
        let portals = u32_at(d, at)? as usize;
        at += 4 + 12 * portals;
        let (mut terrains, mut covers, mut effects) = (Vec::new(), Vec::new(), Vec::new());
        let objects = u32_at(d, at)?;
        at += 4;
        for _ in 0..objects {
            let kind = u32_at(d, at)?;
            at += 4;
            match kind {
                1 => {
                    terrains.push(Terrain {
                        scene: cstr(d.get(at..at + 260).context("short DMap terrain")?),
                        x: i32_at(d, at + 260)?,
                        y: i32_at(d, at + 264)?,
                    });
                    at += 268;
                }
                4 => {
                    let n = |i: usize| i32_at(d, at + 388 + i * 4);
                    covers.push(Cover {
                        ani: cstr(d.get(at..at + 260).context("short DMap cover")?),
                        section: cstr(d.get(at + 260..at + 388).context("short DMap cover")?),
                        x: n(0)?,
                        y: n(1)?,
                        base: (n(2)?, n(3)?),
                        offset: (n(4)?, n(5)?),
                        interval: n(6)?.max(0) as u32,
                    });
                    at += 416;
                }
                10 => {
                    effects.push(MapEffect {
                        name: cstr(d.get(at..at + 64).context("short DMap effect")?),
                        x: i32_at(d, at + 64)?,
                        y: i32_at(d, at + 68)?,
                    });
                    at += 72;
                }
                15 => at += 276,
                other => bail!("unknown DMap object type {other}"),
            }
        }
        let mut layers = Vec::new();
        for _ in 0..u32_at(d, at).unwrap_or(0) {
            let kind = u32_at(d, at + 8)?;
            at += 12;
            if kind != 4 {
                continue;
            }
            let mut layer = BackLayer {
                move_rate: (i32_at(d, at)?, i32_at(d, at + 4)?),
                puzzles: Vec::new(),
            };
            let objects = u32_at(d, at + 8)?;
            at += 12;
            for _ in 0..objects {
                match u32_at(d, at)? {
                    8 => {
                        layer
                            .puzzles
                            .push(cstr(d.get(at + 4..at + 264).context("short DMap layer")?));
                        at += 264;
                    }
                    3 => at += 4 + 412,
                    other => bail!("unknown DMap layer object type {other}"),
                }
            }
            layers.push(layer);
        }
        Ok(Self {
            puzzle,
            width,
            height,
            cells,
            terrains,
            covers,
            effects,
            layers,
        })
    }
}

pub struct Puzzle {
    pub ani: String,
    pub width: u32,
    pub height: u32,
    /// Section `Puzzle<n>` of the ani per tile, `u16::MAX` for none.
    pub tiles: Vec<u16>,
    /// `PUZZLE2` only: how fast it scrolls by itself, wrapping around.
    pub roll: (i32, i32),
}

impl Puzzle {
    pub fn parse(d: &[u8]) -> Result<Self> {
        if !d.starts_with(b"PUZZLE") {
            bail!("not a puzzle");
        }
        let ani = cstr(d.get(8..264).context("short puzzle")?);
        let (width, height) = (u32_at(d, 264)?, u32_at(d, 268)?);
        let n = (width * height) as usize;
        let raw = d.get(272..272 + n * 2).context("puzzle tiles end early")?;
        let tiles = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let end = 272 + n * 2;
        let roll = if d.starts_with(b"PUZZLE2") {
            (i32_at(d, end)?, i32_at(d, end + 4)?)
        } else {
            (0, 0)
        };
        Ok(Self {
            ani,
            width,
            height,
            tiles,
            roll,
        })
    }
}

pub struct ScenePart {
    pub ani: String,
    pub section: String,
    pub offset: (i32, i32),
    pub interval: u32,
    pub base: (i32, i32),
    pub cell: (i32, i32),
    /// Row-major base cells: (access, surface, altitude).
    pub cells: Vec<(i32, i32, i32)>,
}

/// `.scene`: u32 parts, per part char[256] ani, char[64] section, i32 offset x, y,
/// interval, base w, h, thickness, cell x, y, height, then w × h × (access, surface, altitude).
pub fn scene(d: &[u8]) -> Result<Vec<ScenePart>> {
    let mut at = 4;
    let mut out = Vec::new();
    for _ in 0..u32_at(d, 0)? {
        let n = |i: usize| i32_at(d, at + 320 + i * 4);
        let (w, h) = (n(3)?.max(0), n(4)?.max(0));
        let mut part = ScenePart {
            ani: cstr(d.get(at..at + 256).context("short scene")?),
            section: cstr(d.get(at + 256..at + 320).context("short scene")?),
            offset: (n(0)?, n(1)?),
            interval: n(2)?.max(0) as u32,
            base: (w, h),
            cell: (n(6)?, n(7)?),
            cells: Vec::with_capacity((w * h) as usize),
        };
        at += 356;
        for _ in 0..w * h {
            part.cells
                .push((i32_at(d, at)?, i32_at(d, at + 4)?, i32_at(d, at + 8)?));
            at += 12;
        }
        out.push(part);
    }
    Ok(out)
}

/// `.ani`: ini-like sections of `FrameN=picture`.
#[derive(Clone, Copy)]
struct AniSection {
    name_start: u32,
    name_len: u16,
    frame_count: u16,
    frame_start: u32,
}

/// Compact read-only `.Ani` table backed by a single string buffer and sorted section index,
/// avoiding hundreds of thousands of `String`/`Vec` heap allocations for large icon tables.
#[derive(Default)]
pub struct AniTable {
    buf: String,
    frames: Vec<(u32, u32)>,
    sections: Vec<AniSection>,
}

impl AniTable {
    pub fn parse(d: &[u8]) -> Self {
        Self::parse_many(&[d])
    }

    /// Parses multiple `.Ani` files in order; later files overwrite earlier sections unless
    /// `keep_first` is handled by ordering (pass highest-priority files last, or use `parse_first_wins`).
    pub fn parse_many(files: &[&[u8]]) -> Self {
        let total_bytes: usize = files.iter().map(|f| f.len()).sum();
        let mut buf = String::with_capacity(total_bytes / 2);
        let mut frames = Vec::new();
        let mut raw_sections: Vec<AniSection> = Vec::new();

        for &d in files {
            let mut cur: Option<usize> = None;
            crate::lines(d, |line| {
                if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                    let name_start = buf.len() as u32;
                    for b in name.bytes() {
                        buf.push(b.to_ascii_lowercase() as char);
                    }
                    let name_len = (buf.len() as u32 - name_start) as u16;
                    let frame_start = frames.len() as u32;
                    cur = Some(raw_sections.len());
                    raw_sections.push(AniSection {
                        name_start,
                        name_len,
                        frame_count: 0,
                        frame_start,
                    });
                } else if let (Some(idx), Some((k, v))) = (cur, line.split_once('=')) {
                    let k = k.trim();
                    if k.len() > 5
                        && k[..5].eq_ignore_ascii_case("frame")
                        && k[5..].bytes().all(|b| b.is_ascii_digit())
                    {
                        let v = v.trim();
                        let start = buf.len() as u32;
                        buf.push_str(v);
                        let end = buf.len() as u32;
                        frames.push((start, end));
                        raw_sections[idx].frame_count =
                            raw_sections[idx].frame_count.saturating_add(1);
                    }
                }
            });
        }
        // Stable sort by section name; keep the last entry for duplicate section names
        // (matching `HashMap::extend` / overwrite semantics).
        raw_sections.sort_by(|a, b| {
            let sa = &buf[a.name_start as usize..a.name_start as usize + a.name_len as usize];
            let sb = &buf[b.name_start as usize..b.name_start as usize + b.name_len as usize];
            sa.cmp(sb)
        });
        let mut write = 0;
        for read in 0..raw_sections.len() {
            let keep = if read + 1 == raw_sections.len() {
                true
            } else {
                let a = raw_sections[read];
                let b = raw_sections[read + 1];
                let sa = &buf[a.name_start as usize..a.name_start as usize + a.name_len as usize];
                let sb = &buf[b.name_start as usize..b.name_start as usize + b.name_len as usize];
                sa != sb
            };
            if keep {
                raw_sections[write] = raw_sections[read];
                write += 1;
            }
        }
        raw_sections.truncate(write);
        raw_sections.shrink_to_fit();
        frames.shrink_to_fit();
        buf.shrink_to_fit();
        Self {
            buf,
            frames,
            sections: raw_sections,
        }
    }

    fn find(&self, section: &str) -> Option<AniSection> {
        let mut lower = [0u8; 128];
        let key: &str = if section.bytes().all(|b| !b.is_ascii_uppercase()) {
            section
        } else if section.len() <= lower.len() {
            for (d, s) in lower.iter_mut().zip(section.bytes()) {
                *d = s.to_ascii_lowercase();
            }
            // SAFETY: lowercasing ASCII bytes in valid UTF-8 preserves UTF-8.
            unsafe { std::str::from_utf8_unchecked(&lower[..section.len()]) }
        } else {
            return self.find(&section.to_ascii_lowercase());
        };
        let i = self
            .sections
            .binary_search_by(|s| {
                let name =
                    &self.buf[s.name_start as usize..s.name_start as usize + s.name_len as usize];
                name.cmp(key)
            })
            .ok()?;
        Some(self.sections[i])
    }

    pub fn first(&self, section: &str) -> Option<&str> {
        let s = self.find(section)?;
        let &(a, b) = self.frames.get(s.frame_start as usize)?;
        (s.frame_count > 0).then_some(&self.buf[a as usize..b as usize])
    }

    pub fn get(&self, section: &str, index: usize) -> Option<&str> {
        let s = self.find(section)?;
        if index >= s.frame_count as usize {
            return None;
        }
        let (a, b) = self.frames[s.frame_start as usize + index];
        Some(&self.buf[a as usize..b as usize])
    }

    pub fn len_of(&self, section: &str) -> usize {
        self.find(section).map_or(0, |s| s.frame_count as usize)
    }

    pub fn frames_vec(&self, section: &str) -> Option<Vec<String>> {
        let s = self.find(section)?;
        let start = s.frame_start as usize;
        let end = start + s.frame_count as usize;
        Some(
            self.frames[start..end]
                .iter()
                .map(|&(a, b)| self.buf[a as usize..b as usize].to_string())
                .collect(),
        )
    }
}

pub fn ani(d: &[u8]) -> HashMap<String, Vec<String>> {
    let text: String = d.iter().map(|&b| b as char).collect();
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    let mut section = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let key = name.to_ascii_lowercase();
            out.entry(key.clone()).or_default();
            section = Some(key);
        } else if let (Some(s), Some((k, v))) = (&section, line.split_once('=')) {
            let k = k.trim();
            if k.len() > 5
                && k[..5].eq_ignore_ascii_case("frame")
                && k[5..].bytes().all(|b| b.is_ascii_digit())
            {
                // MapScene sometimes names the mask instead of its matching texture.
                let mut frame = v.trim().to_string();
                if let Some((stem, ext)) = frame.rsplit_once('.')
                    && ext.eq_ignore_ascii_case("msk")
                {
                    frame = format!("{stem}.dds");
                }
                out.get_mut(s).unwrap().push(frame);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_scene_uses_the_texture_beside_the_mask() {
        let frames = ani(
            b"[bridge06.tga]\nFrame0=data/bridge06.msk\nFrame1=data/end.MSK\nFrame2=data/post.tga",
        );
        assert_eq!(
            frames["bridge06.tga"],
            ["data/bridge06.dds", "data/end.dds", "data/post.tga"]
        );
    }

    #[test]
    fn dmap_stamp_bounds_and_coordinates() {
        let mut s = 0x8001u64;
        let mut next = || {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        for _ in 0..200 {
            let (w, h) = (1 + (next() % 12) as u32, 1 + (next() % 12) as u32);
            let mut dmap = DMap {
                width: w,
                height: h,
                puzzle: String::new(),
                cells: vec![
                    Cell {
                        access: 0,
                        surface: 0,
                        altitude: 0
                    };
                    (w * h) as usize
                ],
                terrains: Vec::new(),
                covers: Vec::new(),
                effects: Vec::new(),
                layers: Vec::new(),
            };
            let (pw, ph) = (1 + (next() % 5) as i32, 1 + (next() % 5) as i32);
            let cells: Vec<(i32, i32, i32)> = (0..(pw * ph))
                .map(|_| ((next() % 3) as i32, 0, ((next() % 200) as i32) - 100))
                .collect();
            let part = ScenePart {
                ani: String::new(),
                section: String::new(),
                offset: (0, 0),
                interval: 0,
                base: (pw, ph),
                cell: (0, 0),
                cells,
            };
            let (sx, sy) = ((next() % 20) as i32 - 4, (next() % 20) as i32 - 4);
            dmap.stamp(sx, sy, &part);
            for (i, &(access, _, alt)) in part.cells.iter().enumerate() {
                let (cx, cy) = (sx - i as i32 % pw, sy - i as i32 / pw);
                if (0..w as i32).contains(&cx) && (0..h as i32).contains(&cy) {
                    let c = dmap.cells[(cy as u32 * w + cx as u32) as usize];
                    assert_eq!(c.access, u16::from(access != 0));
                    assert_eq!(c.altitude, alt as i16);
                }
            }
        }
    }
}
