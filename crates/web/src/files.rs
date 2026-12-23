//! The game's files a hero's page is drawn from in the browser: `/game/VERSION/` has the program
//! (`crates/sheet`), and what `tq::Vfs::web` asks for. A version's files never change, so they
//! are kept for good.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;
use tiny_http::Response;
use tq::Vfs;

use crate::{Reply, header};

#[derive(Default)]
pub struct Files {
    pack: Vfs,
    sheet: PathBuf,
    /// Changes with any of the files, and with the scripts that read them.
    pub version: String,
}

impl Files {
    /// The pack, and the program in `sheet`. Without them there are no pictures of heroes.
    pub fn open(web: &Path, sheet: &Path) -> Self {
        let dir = tq::pack_dir();
        let pack = Vfs::pack(&dir).unwrap_or_else(|e| {
            eprintln!("web: {e:#}");
            Vfs::default()
        });
        let mut all = DefaultHasher::new();
        let lists = ["files.txt", "ui.txt", "roles.txt"].map(|name| dir.join(name));
        let scripts = ["profile.js", "sheet-worker.js"].map(|name| web.join(name));
        for file in lists.iter().chain(&program(sheet)).chain(&scripts) {
            std::fs::read(file).unwrap_or_default().hash(&mut all);
        }
        // `files/` and pictures put in another's place are in no list.
        for blob in ["files", "ui.bc7", "roles.bc7"] {
            let changed = std::fs::metadata(dir.join(blob)).and_then(|m| m.modified());
            changed.ok().hash(&mut all);
        }
        Self {
            pack,
            sheet: sheet.to_owned(),
            version: format!("{:016x}", all.finish()),
        }
    }

    pub fn answer(&self, path: &str) -> Option<Reply> {
        let (version, path) = path.split_once('/')?;
        if version != self.version {
            return None;
        }
        let path = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .ok()?;
        let (bytes, mime) = match path.split_once('/') {
            None => {
                let [script, code] = program(&self.sheet);
                let (file, mime) = match &*path {
                    "sheet.js" => (script, "text/javascript"),
                    "sheet_bg.wasm.bin" => (code, "application/wasm"),
                    _ => return None,
                };
                (std::fs::read(file).ok()?, mime)
            }
            // Cloudflare keeps files by how their names end.
            Some((kind, path)) => {
                let path = path.strip_suffix(".bin")?;
                let bytes = match kind {
                    "file" => self.pack.read(path)?,
                    "copy" => self.pack.hd(path)?.to_bytes(),
                    _ => return None,
                };
                (bytes, "application/octet-stream")
            }
        };
        let mut small = GzEncoder::new(Vec::new(), Compression::default());
        small.write_all(&bytes).ok()?;
        Some(
            Response::from_data(small.finish().ok()?)
                .with_header(header("Content-Type", mime))
                .with_header(header("Content-Encoding", "gzip"))
                .with_header(header(
                    "Cache-Control",
                    "public, max-age=31536000, immutable",
                )),
        )
    }

    /// The picture of face `id`, if there is one.
    pub fn portrait(&self, id: u16) -> Option<Reply> {
        let img = self.pack.picture(&format!("data/playerface/{id}.dds"))?;
        let img = image::RgbaImage::from_raw(img.width, img.height, img.pixels)?;
        let mut png = Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).ok()?;
        Some(
            Response::from_data(png.into_inner())
                .with_header(header("Content-Type", "image/png"))
                .with_header(header("Cache-Control", "public, max-age=3600")),
        )
    }
}

fn program(sheet: &Path) -> [PathBuf; 2] {
    ["sheet.js", "sheet_bg.wasm"].map(|name| sheet.join(name))
}
