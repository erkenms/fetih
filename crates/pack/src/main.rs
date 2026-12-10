//! Builds what the game ships from the Conquer client: `cargo run --release -p pack`.
//! `assets/maps.txt` names the maps that go in; `pack files` writes only the files
//! the client reads over its own (Turkish pictures, fonts);
//! `pack ui` bakes only the interface pictures `assets/ui.txt` names (made with the client's
//! `--textures`), every spell icon, emote and kill-count digit;
//! `pack icon [close|inset|flush]` builds just the desktop icon;
//! `pack picker` draws every map to choose from.

mod bake;
mod maps;
mod picker;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use image::{GenericImageView, RgbaImage, imageops};
use tq::Vfs;
use tq::map::game_maps;

fn main() -> Result<()> {
    let home = PathBuf::from(std::env::var_os("HOME").context("no HOME")?);
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let mut flag = |name: &str| {
        let i = args.iter().position(|a| a == name)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    let client = flag("--client").map_or_else(|| home.join("Developer/co-clients/win/5939"), PathBuf::from);
    let tr = flag("--turkish").map_or_else(|| home.join("Developer/fetih-legacy/.local/client/fo_3105"), PathBuf::from);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let tool = home.join("Developer/fetih-bake");
    let local = root.join(".local");
    if args.first().map(String::as_str) == Some("icon") {
        let gap = match args.get(1).map(String::as_str) {
            Some("close") => 5,
            None | Some("inset") => ICON_GAP,
            Some("flush") => 0,
            Some(other) => anyhow::bail!("unknown icon spacing {other}"),
        };
        return icon(&Vfs::open(&tr)?, &local, gap);
    }
    let vfs = Vfs::open(&client)?;
    let listed: Vec<String> = std::fs::read_to_string(root.join("assets/maps.txt"))?
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();

    match args.first().map(String::as_str) {
        Some("picker") => {
            let names = std::fs::read_to_string(home.join("Developer/fetih-legacy/data/maps.json"))
                .map(|t| picker::legacy_names(&t))
                .unwrap_or_default();
            let out = root.join(".local/maps");
            picker::write(&vfs, &out, &listed.iter().cloned().collect(), &names)?;
            println!("{}", out.join("index.html").display());
        }
        Some("files") => files(&vfs, &Vfs::open(&tr)?, &local)?,
        Some("ui") => ui(&client, &root, &tool, &local)?,
        None => {
            let tr = Vfs::open(&tr)?;
            icon(&tr, &local, ICON_GAP)?;
            files(&vfs, &tr, &local)?;
            build(&vfs, &listed, &tool, &local)?;
            ui(&client, &root, &tool, &local)?;
        }
        Some(other) => anyhow::bail!("unknown command {other}"),
    }
    Ok(())
}

/// Writes `local/pack`'s `textures.bc7` and `index.txt`: each map's upscaled textures.
fn build(vfs: &Vfs, listed: &[String], tool: &Path, local: &Path) -> Result<()> {
    let out = &local.join("pack");
    let infos = game_maps(&vfs.read("ini/GameMap.dat").context("no GameMap.dat")?)?;
    let mut arts = Vec::new();
    for stem in listed {
        let info = infos.iter().find(|m| maps::stem(&m.file) == *stem).with_context(|| format!("{stem} is not in GameMap.dat"))?;
        arts.push(maps::art(vfs, info).with_context(|| stem.clone())?);
    }
    let grids = bake::grids(&arts.iter().map(|a| (a.tiles.as_slice(), a.tiles_w)).collect::<Vec<_>>());

    let mut textures: Vec<(String, Option<bake::Grid>)> = Vec::new();
    let mut seen = HashSet::new();
    for art in &arts {
        let frames = art.objects.iter().flat_map(|(f, _)| f);
        for path in art.tiles.iter().flatten().chain(frames) {
            if seen.insert(path.to_ascii_lowercase()) {
                textures.push((path.clone(), grids.get(path).cloned()));
            }
        }
    }
    println!("{} maps, {} textures", arts.len(), textures.len());
    let baked = bake::bake(vfs, &textures, 2, tool, &local.join("bake"))?;
    let paths: Vec<_> = textures.iter().map(|(path, _)| path.clone()).collect();
    write(&paths, &baked, out, tq::vfs::BLOBS[0])
}

/// Bakes the interface's pictures at 4× into `local/pack`'s `ui.bc7` and `ui.txt`: those in
/// `assets/ui.txt`, and every spell icon, emote and kill-count digit. Read with the pack's
/// `files/`, so a Turkish picture is the one baked.
fn ui(client: &Path, root: &Path, tool: &Path, local: &Path) -> Result<()> {
    let vfs = Vfs::open(client)?.with_pack(&local.join("pack"));
    let list = std::fs::read_to_string(root.join("assets/ui.txt"))?;
    let mut paths: Vec<String> = list.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect();
    for list in ["ani/Magic.Ani", "ani/emotionico.ani"] {
        let ani = vfs.read(list).map(|d| tq::map::ani(&d)).unwrap_or_default();
        paths.extend(ani.into_values().flatten());
    }
    paths.extend("0123456789z".chars().map(|c| format!("c3/effect/countb/countb{c}.dds")));
    let mut seen = HashSet::new();
    paths.retain(|p| seen.insert(p.to_ascii_lowercase()));
    let textures: Vec<_> = paths.iter().map(|p| (p.clone(), None)).collect();
    println!("{} interface pictures", textures.len());
    let baked = bake::bake(&vfs, &textures, 4, tool, &local.join("bake"))?;
    write(&paths, &baked, &local.join("pack"), tq::vfs::BLOBS[1])
}

/// Writes the copies of `paths` there are, in BC7, into `out`'s `blob` file, and its index, a
/// line a texture: the client's path, then where its copy is (see `Vfs::with_pack`).
fn write(paths: &[String], baked: &std::collections::HashMap<String, bake::Baked>, out: &Path, (blob, index): (&str, &str)) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(out.join(blob))?);
    let (mut index_text, mut at) = (String::new(), 0u64);
    let copies: Vec<_> = paths.iter().filter_map(|path| Some((path, baked.get(path)?))).collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    for chunk in copies.chunks(threads * 8) {
        let encoded: Vec<_> = std::thread::scope(|s| {
            let parts: Vec<_> = chunk
                .chunks(chunk.len().div_ceil(threads))
                .map(|part| s.spawn(move || part.iter().map(|(_, b)| bc7(&b.file)).collect::<Vec<_>>()))
                .collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        for ((path, b), e) in chunk.iter().zip(encoded) {
            let (width, height, data) = e?;
            file.write_all(&data)?;
            let _ = writeln!(index_text, "{}\t{at}\t{width}\t{height}\t{}", path.to_ascii_lowercase(), b.border);
            at += data.len() as u64;
        }
    }
    file.flush()?;
    std::fs::write(out.join(index), index_text)?;
    println!("{} textures, {} MB, in {}", copies.len(), at >> 20, out.display());
    Ok(())
}

/// The copy's levels in BC7, each padded out to whole 4×4 blocks with its edge texels.
fn bc7(file: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let img = image::open(file).with_context(|| file.display().to_string())?.to_rgba8();
    let (width, height) = img.dimensions();
    let mut data = Vec::new();
    for level in tq::tex::mips(&tq::tex::Rgba { width, height, pixels: img.into_raw() }) {
        let (w, h) = (level.width.next_multiple_of(4), level.height.next_multiple_of(4));
        let padded;
        let pixels = if w == level.width && h == level.height {
            &level.pixels
        } else {
            padded = {
                let mut p = vec![0u8; (w * h * 4) as usize];
                for y in 0..h {
                    for x in 0..w {
                        let from = ((y.min(level.height - 1) * level.width + x.min(level.width - 1)) * 4) as usize;
                        let to = ((y * w + x) * 4) as usize;
                        p[to..to + 4].copy_from_slice(&level.pixels[from..from + 4]);
                    }
                }
                p
            };
            &padded
        };
        let surface = intel_tex_2::RgbaSurface { data: pixels, width: w, height: h, stride: w * 4 };
        data.extend(intel_tex_2::bc7::compress_blocks(&intel_tex_2::bc7::alpha_basic_settings(), &surface));
    }
    Ok((width, height, data))
}

const ICON_GAP: u32 = 12;

fn icon(tr: &Vfs, local: &Path, gap: u32) -> Result<()> {
    const SOURCE: &str = "data/main/DialogRoleChoose1024.dds";
    let art = tq::tex::decode(&tr.read(SOURCE).with_context(|| format!("missing {SOURCE}"))?)?;
    anyhow::ensure!((art.width, art.height) == (1024, 1024), "unexpected size for {SOURCE}");
    let art = RgbaImage::from_raw(art.width, art.height, art.pixels).context("invalid icon artwork")?;

    // Bounds of the engraved ring on the Turkish character selection sheet.
    let (x, y, width, height) = (332, 96, 352, 340);
    let margin = 18;
    let face = 352;
    let inset = 24;
    let diameter = face - 2 * gap;
    let crop = imageops::crop_imm(&art, x - margin, y - margin, width + 2 * margin, height + 2 * margin);
    let scaled = |span| diameter + 2 * ((margin * diameter + span / 2) / span);
    let art = imageops::resize(&crop.to_image(), scaled(width), scaled(height), imageops::FilterType::Lanczos3);
    let art = imageops::crop_imm(&art, (art.width() - face) / 2, (art.height() - face) / 2, face, face);

    let mut icon = RgbaImage::new(face + 2 * inset, face + 2 * inset);
    let center = |p| 2.0 * (p as f32 + 0.5) / face as f32 - 1.0;
    let tone = |v| {
        let level = ((f32::from(v) - 25.0) / (106.0 - 25.0)).clamp(0.0, 1.0);
        (255.0 * level.powf(1.40)).round() as u8
    };
    for (x, y, pixel) in art.pixels() {
        let radius = (center(x).powi(4) + center(y).powi(4)).powf(0.25);
        let coverage = (0.5 + (1.0 - radius) * face as f32 / 2.0).clamp(0.0, 1.0);
        let [r, g, b, _] = pixel.0.map(tone);
        let alpha = (255.0 * coverage).round() as u8;
        icon.put_pixel(x + inset, y + inset, image::Rgba([r, g, b, alpha]));
    }
    let out = local.join("pack");
    std::fs::create_dir_all(&out)?;
    let path = out.join("icon.png");
    let temporary = out.join(format!("icon.{}.tmp", std::process::id()));
    icon.save_with_format(&temporary, image::ImageFormat::Png)?;
    std::fs::rename(temporary, &path)?;
    println!("desktop icon in {}", path.display());
    Ok(())
}

/// Fonts from Google Fonts, at a fixed revision: the client draws digits with glyphs it
/// finds by number in these files (`text.rs`). Kept in `local/fonts` once fetched.
const FONTS: &str = "https://raw.githubusercontent.com/google/fonts/1179807583d55291a13604e30b6affd988d08bb4/ofl";
const FONT_FILES: [(&str, &str); 3] = [
    ("alegreya/Alegreya%5Bwght%5D.ttf", "Alegreya.ttf"),
    ("alegreyasc/AlegreyaSC-Bold.ttf", "AlegreyaSC-Bold.ttf"),
    ("alegreya/OFL.txt", "OFL.txt"),
];

/// Writes `pack/files/`, which the client reads over its own: the Turkish pictures and text,
/// and the fonts under `fonts/`.
fn files(en: &Vfs, tr: &Vfs, local: &Path) -> Result<()> {
    let out = local.join("pack/files");
    let _ = std::fs::remove_dir_all(&out);
    turkish(en, tr, &out)?;
    turkish_text(en, tr, &out)?;
    std::fs::create_dir_all(out.join("fonts"))?;
    for (url, name) in FONT_FILES {
        let kept = local.join("fonts").join(name);
        if !kept.exists() {
            std::fs::create_dir_all(kept.parent().unwrap())?;
            let ok = std::process::Command::new("curl")
                .args(["-sfL", "-o"])
                .arg(&kept)
                .arg(format!("{FONTS}/{url}"))
                .status()?
                .success();
            anyhow::ensure!(ok, "could not fetch {url}");
        }
        std::fs::copy(&kept, out.join("fonts").join(name))?;
    }
    println!("fonts in {}", out.join("fonts").display());
    Ok(())
}

/// `ini/MagicEffect.ini` with each spell's `Name`, `Desc` and `DescEx` and `ini/StrRes.ini`
/// with each line in Turkish where 3105 has them, else 5939's (newer classes and skills), in
/// UTF-8: 5939's text is Latin-1, 3105's Windows-1254.
fn turkish_text(en: &Vfs, tr: &Vfs, out: &Path) -> Result<()> {
    let latin1 = |d: Vec<u8>| d.into_iter().map(char::from).collect::<String>();
    let read = |vfs: &Vfs, path: &str, decode: &dyn Fn(Vec<u8>) -> String| {
        vfs.read(path).map(decode).with_context(|| format!("no {path}"))
    };
    std::fs::create_dir_all(out.join("ini"))?;

    let tr_effects = tq::ini_text(&read(tr, "ini/MagicEffect.ini", &cp1254)?);
    let mut text = String::new();
    let mut turkish = 0;
    for (section, mut keys) in tq::ini_text(&read(en, "ini/MagicEffect.ini", &latin1)?) {
        if let Some(theirs) = tr_effects.get(&section) {
            turkish += 1;
            for key in ["name", "desc", "descex"] {
                if let Some(value) = theirs.get(key) {
                    keys.insert(key.into(), value.clone());
                }
            }
        }
        let _ = writeln!(text, "[{section}]");
        for (key, value) in keys {
            let _ = writeln!(text, "{key}={value}");
        }
    }
    std::fs::write(out.join("ini/MagicEffect.ini"), text)?;

    // Its comments are Chinese, its lines `number=text`.
    let lines = |text: String| -> Vec<(u32, String)> {
        text.lines()
            .filter_map(|l| l.split_once('=').and_then(|(k, v)| Some((k.trim().parse().ok()?, v.trim_end().to_string()))))
            .collect()
    };
    let mut strings: std::collections::BTreeMap<u32, String> = lines(read(en, "ini/StrRes.ini", &latin1)?).into_iter().collect();
    strings.extend(lines(read(tr, "ini/StrRes.ini", &cp1254)?));
    let text: String = strings.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    std::fs::write(out.join("ini/StrRes.ini"), text)?;
    println!("{turkish} Turkish spell texts and {} lines in {}", strings.len(), out.join("ini").display());
    Ok(())
}

/// Windows-1254: Latin-1 but for its Turkish letters and the 0x80–0x9f punctuation.
fn cp1254(data: Vec<u8>) -> String {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', '\u{8e}', '\u{8f}',
        '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', '\u{9e}', 'Ÿ',
    ];
    data.into_iter()
        .map(|b| match b {
            0x80..=0x9f => HIGH[b as usize - 0x80],
            0xd0 => 'Ğ',
            0xdd => 'İ',
            0xde => 'Ş',
            0xf0 => 'ğ',
            0xfd => 'ı',
            0xfe => 'ş',
            _ => char::from(b),
        })
        .collect()
}

/// Every interface picture an `ani/` list names that the Turkish client (3105) has at the same
/// path and size drawn differently, which is its label in Turkish.
fn turkish(en: &Vfs, tr: &Vfs, out: &Path) -> Result<()> {
    let mut paths = HashSet::new();
    for list in ["ani/Control.Ani", "ani/Control1.Ani", "ani/Control2.Ani", "ani/Common.Ani"] {
        let frames = en.read(list).map(|d| tq::map::ani(&d)).unwrap_or_default();
        paths.extend(frames.into_values().flatten().map(|p| p.replace('\\', "/").to_ascii_lowercase()));
    }
    let mut n = 0;
    for path in &paths {
        let (Some(a), Some(b)) = (en.read(path), tr.read(path)) else { continue };
        // A picture of another size is other art, such as a whole window where 5939 stacks parts.
        let size = |d: &[u8]| tq::tex::decode(d).ok().map(|t| (t.width, t.height));
        if a != b && size(&a) == size(&b) {
            let file = out.join(path);
            std::fs::create_dir_all(file.parent().unwrap())?;
            std::fs::write(file, b)?;
            n += 1;
        }
    }
    println!("{n} Turkish pictures in {}", out.display());
    Ok(())
}
