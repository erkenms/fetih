//! The game's files for a browser: `/game/VERSION/` has the programs that draw a hero's page
//! (`crates/sheet`) and run the whole game (`crates/play`), and what `tq::Vfs::web` asks for. A
//! version's files never change, so they are kept for good.
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use flate2::Compression;
use flate2::write::GzEncoder;
use tiny_http::Response;
use tq::Vfs;
use tq::map::AniTable;

use crate::{Reply, header};

/// Bytes of packed files kept to send again.
const KEPT: usize = 32 << 20;

/// How wide a skill's own part of its picture is.
const SKILL: u32 = 50;

#[derive(Default)]
pub struct Files {
    pack: Vfs,
    /// `ItemMinIcon.Ani` and what the skills are drawn with.
    items: AniTable,
    skills: AniTable,
    sheet: PathBuf,
    /// The files packed last. Locked while one is packed, so that many asked for at once leave a
    /// processor and the memory free.
    packed: Mutex<HashMap<String, Vec<u8>>>,
    /// Changes with any of the files, and with the scripts that read them.
    pub version: String,
    /// Bytes of the program that runs the whole game.
    pub game_size: u64,
}

impl Files {
    /// The pack, and the program in `sheet`. Without them there are no pictures of heroes.
    pub fn open(web: &Path, sheet: &Path) -> Self {
        let dir = tq::pack_dir();
        let pack = Vfs::pack(&dir).unwrap_or_else(|e| {
            store::log::error("load_failed", format!("{e:#}"))
                .with("what", "pack")
                .send();
            Vfs::default()
        });
        let mut all = DefaultHasher::new();
        let scripts = [
            "profile.js",
            "figures.js",
            "items.js",
            "sheet-worker.js",
            "game-files.js",
            "play.js",
            "play-worker.js",
            "play-socket.js",
        ]
        .map(|name| web.join(name));
        for file in program(sheet).iter().chain(&scripts) {
            std::fs::read(file).unwrap_or_default().hash(&mut all);
        }
        for (blob, index) in [tq::vfs::FILES].into_iter().chain(tq::vfs::BLOBS) {
            std::fs::read(dir.join(index))
                .unwrap_or_default()
                .hash(&mut all);
            let changed = std::fs::metadata(dir.join(blob)).and_then(|m| m.modified());
            changed.ok().hash(&mut all);
        }
        hash_files(&dir.join("files"), &mut all);
        let read = |file| pack.read(file).unwrap_or_default();
        let items = AniTable::parse(&read("ani/ItemMinIcon.Ani"));
        let skills = ["ani/Control1.Ani", "ani/Control.Ani", "ani/Magic.Ani"].map(read);
        let skills = AniTable::parse_many(&skills.each_ref().map(Vec::as_slice));
        Self {
            pack,
            items,
            skills,
            sheet: sheet.to_owned(),
            packed: Mutex::default(),
            version: format!("{:016x}", all.finish()),
            game_size: std::fs::metadata(&program(sheet)[3]).map_or(0, |m| m.len()),
        }
    }

    pub fn answer(&self, path: &str, compress: bool) -> Option<Reply> {
        let (version, path) = path.split_once('/')?;
        // A page opened before the last deployment goes on with the game's files, but may not mix
        // programs.
        if version != self.version && !path.contains('/') {
            return None;
        }
        let path = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?;
        let mime = match &*path {
            "sheet.js" | "play.js" => "text/javascript",
            "sheet_bg.wasm.bin" | "play_bg.wasm.bin" => "application/wasm",
            _ => "application/octet-stream",
        };
        let mut reply = if compress {
            Response::from_data(self.packed(&path)?).with_header(header("Content-Encoding", "gzip"))
        } else {
            Response::from_data(self.read(&path)?)
        };
        reply.add_header(header("Vary", "Accept-Encoding"));
        reply.add_header(header("Content-Type", mime));
        reply.add_header(header(
            "Cache-Control",
            "public, max-age=31536000, immutable",
        ));
        Some(reply)
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        Some(match path.split_once('/') {
            None => {
                let [script, code, game, game_code] = program(&self.sheet);
                let file = match path {
                    "sheet.js" => script,
                    "sheet_bg.wasm.bin" => code,
                    "play.js" => game,
                    "play_bg.wasm.bin" => game_code,
                    _ => return None,
                };
                std::fs::read(file).ok()?
            }
            // Cloudflare keeps files by how their names end.
            Some((kind, path)) => {
                let path = path.strip_suffix(".bin")?;
                match kind {
                    "file" => self.pack.read(path)?,
                    "copy" => self.pack.hd(path)?.to_bytes(),
                    "small" => self.pack.hd(path)?.to_small_bytes()?,
                    _ => return None,
                }
            }
        })
    }

    fn packed(&self, path: &str) -> Option<Vec<u8>> {
        let mut packed = self.packed.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(small) = packed.get(path) {
            return Some(small.clone());
        }
        let bytes = self.read(path)?;
        let mut small = GzEncoder::new(Vec::new(), Compression::default());
        small.write_all(&bytes).ok()?;
        let small = small.finish().ok()?;
        if small.len() > KEPT {
            return Some(small);
        }
        if packed.values().map(Vec::len).sum::<usize>() + small.len() > KEPT {
            packed.clear();
        }
        packed.insert(path.to_owned(), small.clone());
        Some(small)
    }

    /// The picture that `name` is the address of: a face's, an item's or a skill's, by its
    /// number, or an icon's of the windows.
    pub fn picture(&self, name: &str) -> Option<Reply> {
        let (kind, id) = name.strip_suffix(".png")?.split_once('/')?;
        let path = match kind {
            "icon" => match id.starts_with("nob_") {
                _ if id.contains(['/', '.', '\\']) => return None,
                true => format!("data/interface/style01/nobility/{id}.dds"),
                false => format!("art/{id}.png"),
            },
            _ => self.pictured(kind, id.parse().ok()?)?,
        };
        let img = self.pack.picture(&path)?;
        let mut img = image::RgbaImage::from_raw(img.width, img.height, img.pixels)?;
        if kind == "skill" {
            let side = SKILL.min(img.width());
            img = image::imageops::crop_imm(&img, 0, 0, side, side).to_image();
        }
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(
            Response::from_data(png.into_inner())
                .with_header(header("Content-Type", "image/png"))
                .with_header(header("Cache-Control", "public, max-age=3600")),
        )
    }

    /// The path of the picture of face, item or skill `id`.
    fn pictured(&self, kind: &str, id: u32) -> Option<String> {
        Some(match kind {
            "portrait" => format!("data/playerface/{id}.dds"),
            "item" => {
                let icons = rules::gear::icons(id);
                icons.iter().find_map(|i| self.items.first(i))?.to_owned()
            }
            "skill" => self.skill(id)?.to_owned(),
            _ => return None,
        })
    }

    /// The path of a skill's picture, as the client chooses it.
    fn skill(&self, id: u32) -> Option<&str> {
        let id = rules::skill::base(id);
        if let Some((_, path)) = rules::skill::PICTURES.iter().find(|p| p.0 == id) {
            return Some(path);
        }
        let plain = self.skills.first(&format!("magicskilltype{id}"));
        plain
            .filter(|path| !path.to_lowercase().ends_with("relive01.dds"))
            .or_else(|| self.skills.first(&format!("xpskilltype{id}")))
    }
}

fn hash_files(dir: &Path, all: &mut DefaultHasher) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    entries.sort_by_key(|e| e.file_name());
    entries.len().hash(all);
    for entry in entries {
        entry.file_name().hash(all);
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            hash_files(&entry.path(), all);
        } else if let Ok(meta) = entry.metadata() {
            meta.len().hash(all);
            meta.modified().ok().hash(all);
        }
    }
}

fn program(sheet: &Path) -> [PathBuf; 4] {
    ["sheet.js", "sheet_bg.wasm", "play.js", "play_bg.wasm"].map(|name| sheet.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_packed_once_and_only_so_many_are_kept() {
        let dir = std::env::temp_dir().join(format!("fetih-web-packed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sheet.js"), "first").unwrap();
        let files = Files {
            sheet: dir.clone(),
            ..Files::default()
        };
        let first = files.packed("sheet.js");
        assert!(first.is_some());
        std::fs::write(dir.join("sheet.js"), "second").unwrap();
        assert_eq!(files.packed("sheet.js"), first);
        files
            .packed
            .lock()
            .unwrap()
            .insert("full".into(), vec![0; KEPT]);
        std::fs::write(dir.join("sheet_bg.wasm"), "code").unwrap();
        assert!(files.packed("sheet_bg.wasm.bin").is_some());
        assert_eq!(files.packed.lock().unwrap().len(), 1);
        for path in ["../sheet.js", "file/../sheet.js.bin", "other/sheet.js.bin"] {
            assert!(files.packed(path).is_none(), "{path}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
