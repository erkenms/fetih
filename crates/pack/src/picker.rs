//! A page of every map in the client, drawn at 1/8, to pick which go in the pack.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::Result;
use image::{RgbaImage, imageops};
use tq::Vfs;
use tq::map::{art_name, game_maps};

use crate::maps::art;

const SCALE: u32 = 8;
const THUMB: u32 = 640;

/// `names`: what `data/maps.toml` calls the maps drawn with each file.
pub fn write(
    vfs: &Vfs,
    out: &Path,
    listed: &HashSet<String>,
    names: &HashMap<String, String>,
) -> Result<()> {
    std::fs::create_dir_all(out)?;
    // Many ids share one map file; draw each file once.
    let mut files: BTreeMap<String, Vec<tq::map::MapInfo>> = BTreeMap::new();
    for m in game_maps(&vfs.read("ini/GameMap.dat").unwrap_or_default())? {
        files.entry(art_name(&m.file)).or_default().push(m);
    }
    let files: Vec<_> = files.into_iter().collect();
    let cards = Mutex::new(Vec::new());
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let Some((stem, infos)) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match draw(vfs, &infos[0]) {
                        Ok((img, cells)) => {
                            let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
                            let (w, h) = rgb.dimensions();
                            let k = (THUMB as f32 / w.max(h) as f32).min(1.0);
                            let small = imageops::resize(
                                &rgb,
                                ((w as f32 * k) as u32).max(1),
                                ((h as f32 * k) as u32).max(1),
                                imageops::FilterType::Lanczos3,
                            );
                            let saved = rgb
                                .save(out.join(format!("{stem}.jpg")))
                                .and(small.save(out.join(format!("{stem}-small.jpg"))));
                            if let Err(e) = saved {
                                eprintln!("{stem}: {e}");
                                continue;
                            }
                            let ids: Vec<u32> = infos.iter().map(|m| m.id).collect();
                            cards.lock().unwrap().push((ids, stem.clone(), cells));
                        }
                        Err(e) => eprintln!("{stem}: {e:#}"),
                    }
                }
            });
        }
    });
    let mut cards = cards.into_inner().unwrap();
    cards.sort_by_key(|c| c.0[0]);
    let mut maps = String::new();
    for (ids, stem, cells) in &cards {
        let name = names.get(stem).cloned().unwrap_or_default();
        let ids = ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        writeln!(
            maps,
            r#"{{file:"{stem}",name:"{name}",ids:[{ids}],size:"{}×{}"}},"#,
            cells.0, cells.1
        )?;
    }
    let listed = listed
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(",");
    let page = include_str!("picker.html")
        .replace("/*MAPS*/", &maps)
        .replace("/*LISTED*/", &listed);
    std::fs::write(out.join("index.html"), page)?;
    Ok(())
}

fn draw(vfs: &Vfs, info: &tq::map::MapInfo) -> Result<(RgbaImage, (u32, u32))> {
    fn get_pic<'a>(
        vfs: &Vfs,
        pics: &'a mut HashMap<String, Option<RgbaImage>>,
        path: &str,
    ) -> Option<&'a RgbaImage> {
        pics.entry(path.to_ascii_lowercase())
            .or_insert_with(|| {
                let t = tq::tex::decode(&vfs.read(path)?).ok()?;
                let img = RgbaImage::from_raw(t.width, t.height, t.pixels)?;
                let (w, h) = ((t.width / SCALE).max(1), (t.height / SCALE).max(1));
                Some(imageops::resize(&img, w, h, imageops::FilterType::Triangle))
            })
            .as_ref()
    }
    let art = art(vfs, info)?;
    let mut pics: HashMap<String, Option<RgbaImage>> = HashMap::new();
    let step = art.tile_px / SCALE;
    let mut img = RgbaImage::from_pixel(
        art.tiles_w * step,
        art.tiles_h * step,
        [20, 20, 20, 255].into(),
    );
    for (i, t) in art.tiles.iter().enumerate() {
        if let Some(p) = t.as_deref().and_then(|path| get_pic(vfs, &mut pics, path)) {
            let (x, y) = (i as u32 % art.tiles_w * step, i as u32 / art.tiles_w * step);
            imageops::overlay(&mut img, p, x as i64, y as i64);
        }
    }
    for (frames, (x, y)) in &art.objects {
        if let Some(p) = get_pic(vfs, &mut pics, &frames[0]) {
            let s = SCALE as i32;
            imageops::overlay(&mut img, p, (x / s) as i64, (y / s) as i64);
        }
    }
    Ok((img, art.cells))
}
