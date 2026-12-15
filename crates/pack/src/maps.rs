//! What a map shows: its ground tiles and the frames of its scenery.

use std::collections::HashMap;

use anyhow::{Context, Result};
use tq::Vfs;
use tq::map::{DMap, MapInfo, Puzzle, ani, scene};

pub struct Art {
    pub tile_px: u32,
    pub tiles_w: u32,
    pub tiles_h: u32,
    /// Ground tiles, row by row.
    pub tiles: Vec<Option<String>>,
    /// Each back puzzle's tiles, row by row, and its width.
    pub backs: Vec<(Vec<Option<String>>, u32)>,
    /// Scenery, back to front, each with its frames and its top-left in ground pixels.
    pub objects: Vec<(Vec<String>, (i32, i32))>,
    pub cells: (u32, u32),
}

pub fn art(vfs: &Vfs, info: &MapInfo) -> Result<Art> {
    let dmap = DMap::load(&vfs.read(&info.file).context("missing")?)?;
    let puzzle = Puzzle::parse(&vfs.read(&dmap.puzzle).context("no puzzle")?)?;
    let mut anis: HashMap<String, HashMap<String, Vec<String>>> = HashMap::new();
    let mut frames = |file: &str, section: &str| -> Option<Vec<String>> {
        let parsed = anis
            .entry(file.to_ascii_lowercase())
            .or_insert_with(|| vfs.read(file).map(|d| ani(&d)).unwrap_or_default());
        parsed
            .get(&section.to_ascii_lowercase())
            .filter(|f| !f.is_empty())
            .cloned()
    };
    let mut tiles_of = |puzzle: &Puzzle| -> Vec<Option<String>> {
        puzzle
            .tiles
            .iter()
            .map(|&t| {
                (t != u16::MAX)
                    .then(|| frames(&puzzle.ani, &format!("puzzle{t}"))?.first().cloned())
                    .flatten()
            })
            .collect()
    };
    let tiles = tiles_of(&puzzle);
    let backs = dmap
        .layers
        .iter()
        .flat_map(|l| &l.puzzles)
        .filter_map(|path| Puzzle::parse(&vfs.read(path)?).ok())
        .map(|back| (tiles_of(&back), back.width))
        .collect();

    // Placed as the client's `World::load` does.
    let tile = info.puzzle_size;
    let (w, h) = (dmap.width as i32, dmap.height as i32);
    let (bg_w, bg_h) = ((puzzle.width * tile) as i32, (puzzle.height * tile) as i32);
    let origin = (
        32 * w - bg_w / 2,
        16 * h - bg_h / 2 + if h % 2 == 1 { 16 } else { 0 },
    );
    let world = |x: i32, y: i32| {
        (
            32 * (x - y) + 32 * w - origin.0,
            16 * (x + y) + 16 - origin.1,
        )
    };
    let mut objects = Vec::new();
    for terrain in &dmap.terrains {
        for part in vfs
            .read(&terrain.scene)
            .and_then(|d| scene(&d).ok())
            .unwrap_or_default()
        {
            let (cx, cy) = (terrain.x + part.cell.0, terrain.y + part.cell.1);
            let (x, y) = world(cx, cy);
            if let Some(f) = frames(&part.ani, &part.section) {
                objects.push((cx + cy, f, (x + part.offset.0, y + part.offset.1)));
            }
        }
    }
    for c in &dmap.covers {
        let (x, y) = world(c.x, c.y);
        if let Some(f) = frames(&c.ani, &c.section) {
            objects.push((c.x + c.y, f, (x - c.offset.0, y - c.offset.1)));
        }
    }
    objects.sort_by_key(|o| o.0);
    Ok(Art {
        tile_px: tile,
        tiles_w: puzzle.width,
        tiles_h: puzzle.height,
        tiles,
        backs,
        objects: objects.into_iter().map(|(_, f, at)| (f, at)).collect(),
        cells: (dmap.width, dmap.height),
    })
}
