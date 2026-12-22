//! Builds all the game and the server read, into `build/pack`, from the originals:
//! `cargo run --release -p pack`. `assets/maps.txt` names the maps that go in; `pack files`
//! writes only the fonts, our own art in `art/`, the Mac client's hero creation art, the login
//! art of the Windows client's Flash and every file that has no upscaled copy; `pack ui` bakes
//! only the interface pictures `assets/ui.txt` names (made with the client's `--textures`), every spell
//! and item icon, emote and kill-count digit, and the hero creation art; `pack roles` bakes only the textures of every 3D model
//! (heroes' gear, steeds, monsters and NPCs); `pack icon [close|inset|flush]` builds just the desktop
//! icon; `pack launcher` makes the launcher's art and fonts, in `build/launcher`; `pack list` writes `build/assets.tsv`, every file the game needs and what it is;
//! `pack originals` copies those of the installed clients into `build/originals` and iCloud;
//! `pack picker` draws every map to choose from.

// intel_tex_2 ships objects without a platform, which ld mentions at each link.
#![allow(linker_messages)]

mod bake;
mod list;
mod maps;
mod picker;
mod swf;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use anyhow::{Context, Result};
use image::{GenericImageView, RgbaImage, imageops};
use tq::Vfs;
use tq::map::game_maps;

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    let mut flag = |name: &str| {
        let i = args.iter().position(|a| a == name)?;
        args.remove(i);
        (i < args.len()).then(|| args.remove(i))
    };
    let client = flag("--client").map_or_else(tq::client_dir, PathBuf::from);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // What a build makes, and the upscaler's Python and models (see AGENTS.md).
    let local = root.join("build");
    let tool = local.join("tools");
    if args.first().map(String::as_str) == Some("icon") {
        let gap = match args.get(1).map(String::as_str) {
            Some("close") => 6,
            None | Some("inset") => ICON_GAP,
            Some("flush") => 0,
            Some(other) => anyhow::bail!("unknown icon spacing {other}"),
        };
        return icon(&Vfs::open(&client)?, &local, gap);
    }
    // `files` writes the Mac client's and the Flash's art here, to be baked.
    let stage = local.join("files");
    let vfs = Vfs::open(&client)?.with_files(&stage);
    let listed: Vec<String> = std::fs::read_to_string(root.join("assets/maps.txt"))?
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();

    match args.first().map(String::as_str) {
        Some("picker") => {
            let mut names: std::collections::HashMap<String, String> = Default::default();
            for (_, map) in data::get().maps() {
                let name = names.entry(map.art.clone()).or_default();
                *name = if name.is_empty() {
                    map.name.clone()
                } else {
                    format!("{name}, {}", map.name)
                };
            }
            let out = local.join("picker");
            picker::write(&vfs, &out, &listed.iter().cloned().collect(), &names)?;
            println!("{}", out.join("index.html").display());
        }
        Some("files") => {
            files(&client, &root, &local)?;
            rest(&client, &root, &local)?;
        }
        Some("ui") => {
            ui(&vfs, &client, &root, &tool, &local)?;
            rest(&client, &root, &local)?;
        }
        Some("roles") => {
            roles(&vfs, &tool, &local)?;
            rest(&client, &root, &local)?;
        }
        Some("list") => {
            list::write(&vfs.with_pack(&local.join("pack")), &client, &root, &local)?;
        }
        Some("launcher") => {
            icon(&vfs, &local, ICON_GAP)?;
            launcher(&vfs, &root, &tool, &local)?;
        }
        Some("originals") => {
            let packed = Vfs::open(&client)?
                .with_files(&stage)
                .with_pack(&local.join("pack"));
            let needed = list::write(&packed, &client, &root, &local)?;
            originals(&vfs, &needed, &client, &root, &local)?;
        }
        None => {
            icon(&vfs, &local, ICON_GAP)?;
            files(&client, &root, &local)?;
            build(&vfs, &listed, &tool, &local)?;
            roles(&vfs, &tool, &local)?;
            // Opened again for the art `files` wrote.
            let vfs = Vfs::open(&client)?.with_files(&stage);
            ui(&vfs, &client, &root, &tool, &local)?;
            rest(&client, &root, &local)?;
        }
        Some(other) => anyhow::bail!("unknown command {other}"),
    }
    Ok(())
}

/// Writes `build/pack`'s `textures.bc7` and `index.txt`: each map's upscaled textures.
fn build(vfs: &Vfs, listed: &[String], tool: &Path, local: &Path) -> Result<()> {
    let out = &local.join("pack");
    let infos = game_maps(&vfs.read("ini/GameMap.dat").context("no GameMap.dat")?)?;
    let mut arts = Vec::new();
    for stem in listed {
        let info = infos
            .iter()
            .find(|m| tq::map::art_name(&m.file) == *stem)
            .with_context(|| format!("{stem} is not in GameMap.dat"))?;
        arts.push(maps::art(vfs, info).with_context(|| stem.clone())?);
    }
    let grids = bake::grids(
        &arts
            .iter()
            .flat_map(|a| {
                let backs = a.backs.iter().map(|(t, w)| (t.as_slice(), *w));
                std::iter::once((a.tiles.as_slice(), a.tiles_w)).chain(backs)
            })
            .collect::<Vec<_>>(),
    );

    let mut textures: Vec<(String, Option<bake::Grid>)> = Vec::new();
    let mut seen = HashSet::new();
    for art in &arts {
        let frames = art.objects.iter().flat_map(|(f, _)| f);
        let backs = art.backs.iter().flat_map(|(t, _)| t.iter().flatten());
        for path in art.tiles.iter().flatten().chain(backs).chain(frames) {
            if seen.insert(path.to_ascii_lowercase()) {
                textures.push((path.clone(), grids.get(path).cloned()));
            }
        }
    }
    println!("{} maps, {} textures", arts.len(), textures.len());
    let baked = bake::bake(vfs, &textures, 2, tool, &local.join("upscale"))?;
    let paths: Vec<_> = textures.iter().map(|(path, _)| path.clone()).collect();
    write(&paths, &baked, out, 2, tq::vfs::BLOBS[0])
}

/// Our copy of one of the client's pictures, at 4×, if `art.py` made one.
pub fn repainted(root: &Path, path: &str) -> PathBuf {
    let name = path.to_ascii_lowercase().replace(['/', '\\'], "__");
    root.join("art/over").join(name + ".png")
}

/// Bakes the interface's pictures at 4× into `build/pack`'s `ui.bc7` and `ui.txt`: those in
/// `assets/ui.txt`, every spell and item icon, emote and kill-count digit, and the hero creation
/// and login art `files` wrote.
fn ui(vfs: &Vfs, client: &Path, root: &Path, tool: &Path, local: &Path) -> Result<()> {
    let list = std::fs::read_to_string(root.join("assets/ui.txt"))?;
    let mut paths: Vec<String> = list
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    for file in std::fs::read_dir(root.join("art/over"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = file.file_name().to_string_lossy().replace("__", "/");
        paths.extend(name.strip_suffix(".png").map(str::to_string));
    }
    for list in ["ani/Magic.Ani", "ani/emotionico.ani"] {
        let ani = vfs.read(list).map(|d| tq::map::ani(&d)).unwrap_or_default();
        paths.extend(ani.into_values().flatten());
    }
    paths.extend(CREATION_ART.iter().chain([&LOGIN_ART]).flat_map(|dir| {
        let files = std::fs::read_dir(local.join("files").join(dir))
            .into_iter()
            .flatten();
        let mut names: Vec<_> = files
            .flatten()
            .filter(|f| f.path().is_file())
            .map(|f| format!("{dir}/{}", f.file_name().to_string_lossy()))
            .collect();
        names.sort();
        names
    }));
    paths.extend(
        "0123456789z"
            .chars()
            .map(|c| format!("c3/effect/countb/countb{c}.dds")),
    );
    // Every item's icon (as the client picks it), drawn up to two cells wide in the bag.
    let icons = vfs
        .read("ani/ItemMinIcon.Ani")
        .map(|d| tq::map::ani(&d))
        .unwrap_or_default();
    let keys = data::get()
        .all_items()
        .filter_map(|item| {
            [item.id, 3_000_000 + item.id]
                .into_iter()
                .find(|id| icons.contains_key(&format!("item{id}")))
        })
        .chain((0..25).map(|coat| 30_000_000 + coat));
    paths.extend(keys.filter_map(|id| icons.get(&format!("item{id}"))?.first().cloned()));
    // Player avatars shown in the beautician picker, team panel, and hover tags.
    paths.extend(
        (1..=107u16)
            .chain(109..=113)
            .chain(129..=163)
            .chain(201..=296)
            .chain(300..=305)
            .chain(320..=355)
            .chain(360..=363)
            .map(|id| format!("data/playerface/{id}.dds"))
            .filter(|p| vfs.exists(p)),
    );
    // Maps give them in another order each time, and what moves in the file, players download
    // again.
    paths.sort_by_cached_key(|p| p.to_ascii_lowercase());
    paths.dedup_by_key(|p| p.to_ascii_lowercase());
    let (needed, _) = list::find(vfs, client, root, local)?;
    paths.retain(|p| needed.files.contains_key(&p.to_ascii_lowercase()));
    println!("{} interface pictures", paths.len());
    // Ours need no copy of the client's.
    let textures: Vec<_> = paths
        .iter()
        .filter(|p| !repainted(root, p).exists())
        .map(|p| (p.clone(), None))
        .collect();
    let mut baked = bake::bake(vfs, &textures, 4, tool, &local.join("upscale"))?;
    for path in &paths {
        let file = repainted(root, path);
        if file.exists() {
            baked.insert(path.clone(), bake::Baked { file, border: 0 });
        }
    }
    write(&paths, &baked, &local.join("pack"), 4, tq::vfs::BLOBS[1])
}

/// Bakes the textures of every 3D model at 2× into `build/pack`'s `roles.bc7` and
/// `roles.txt`: the parts of each armour (monsters' bodies too), helmet, weapon, steed and NPC.
fn roles(vfs: &Vfs, tool: &Path, local: &Path) -> Result<()> {
    let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
    let names = tq::dbc::paths(&read("ini/3DTexture.dbc")?, false)?;
    let mut ids: Vec<u64> = Vec::new();
    for table in [
        "ini/armor.dbc",
        "ini/armet.dbc",
        "ini/weapon.dbc",
        "ini/mount.dbc",
    ] {
        ids.extend(
            tq::dbc::parts(&read(table)?)?
                .values()
                .flatten()
                .map(|p| p.texture as u64),
        );
    }
    ids.extend(
        tq::dbc::simple_parts(&read("ini/3DSimpleObj.dbc")?)?
            .values()
            .flatten()
            .map(|p| p.texture as u64),
    );
    ids.sort_unstable();
    let mut seen = HashSet::new();
    let paths: Vec<String> = ids
        .into_iter()
        .filter_map(|id| names.get(&id))
        .filter(|p| seen.insert(p.to_ascii_lowercase()) && vfs.exists(p))
        .cloned()
        .collect();
    let textures: Vec<_> = paths.iter().map(|p| (p.clone(), None)).collect();
    println!("{} model textures", textures.len());
    let baked = bake::bake(vfs, &textures, 2, tool, &local.join("upscale"))?;
    write(&paths, &baked, &local.join("pack"), 2, tq::vfs::BLOBS[2])
}

/// Writes the files the game needs that have no copy into `build/pack`'s `tq::vfs::FILES`.
fn rest(client: &Path, root: &Path, local: &Path) -> Result<()> {
    let out = local.join("pack");
    let from = Vfs::open(client)?.with_files(&local.join("files"));
    let packed = Vfs::open(client)?
        .with_files(&local.join("files"))
        .with_pack(&out);
    let needed = list::write(&packed, client, root, local)?;
    let (blob, index) = tq::vfs::FILES;
    let (new_blob, new_index) = (
        out.join(format!("{blob}.tmp")),
        out.join(format!("{index}.tmp")),
    );
    let mut file = std::io::BufWriter::new(std::fs::File::create(&new_blob)?);
    let (mut text, mut at, mut count) = (String::new(), 0, 0);
    for path in needed.iter().filter(|path| packed.hd(path).is_none()) {
        let data = from.read(path).with_context(|| format!("no {path}"))?;
        file.write_all(&data)?;
        let _ = writeln!(text, "{path}\t{at}\t{}", data.len());
        at += data.len();
        count += 1;
    }
    file.flush()?;
    std::fs::write(&new_index, text)?;
    std::fs::rename(new_blob, out.join(blob))?;
    std::fs::rename(new_index, out.join(index))?;
    println!(
        "{count} files, {} MB, in {}",
        at >> 20,
        out.join(blob).display()
    );
    Ok(())
}

/// Writes the copies of `paths` there are, in BC7, into `out`'s `blob` file, and its index, a
/// line a texture: the client's path, then where its copy is (see `Vfs::with_pack`). Both take
/// their names once whole, so a stopped run leaves the last pack as it was.
fn write(
    paths: &[String],
    baked: &std::collections::HashMap<String, bake::Baked>,
    out: &Path,
    times: u32,
    (blob, index): (&str, &str),
) -> Result<()> {
    std::fs::create_dir_all(out)?;
    let kept = &out.with_file_name("upscale").join("bc7");
    let (new_blob, new_index) = (
        out.join(format!("{blob}.tmp")),
        out.join(format!("{index}.tmp")),
    );
    let mut file = std::io::BufWriter::new(std::fs::File::create(&new_blob)?);
    let (mut index_text, mut at) = (String::new(), 0u64);
    let copies: Vec<_> = paths
        .iter()
        .filter_map(|path| Some((path, baked.get(path)?)))
        .collect();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    for chunk in copies.chunks(threads * 8) {
        let encoded: Vec<_> = std::thread::scope(|s| {
            let parts: Vec<_> = chunk
                .chunks(chunk.len().div_ceil(threads))
                .map(|part| {
                    s.spawn(move || {
                        part.iter()
                            .map(|(_, b)| compressed(&b.file, kept))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            parts.into_iter().flat_map(|p| p.join().unwrap()).collect()
        });
        for ((path, b), e) in chunk.iter().zip(encoded) {
            let (width, height, data) = e?;
            file.write_all(&data)?;
            let _ = writeln!(
                index_text,
                "{}\t{at}\t{width}\t{height}\t{}\t{}\t{}",
                path.to_ascii_lowercase(),
                b.border,
                (width - 2 * b.border) / times,
                (height - 2 * b.border) / times,
            );
            at += data.len() as u64;
        }
    }
    file.flush()?;
    drop(file);
    std::fs::write(&new_index, index_text)?;
    std::fs::rename(new_blob, out.join(blob))?;
    std::fs::rename(new_index, out.join(index))?;
    println!(
        "{} textures, {} MB, in {}",
        copies.len(),
        at >> 20,
        out.display()
    );
    Ok(())
}

/// `bc7` of a copy, kept in `build/upscale/bc7` after its width and height, and made again only
/// when the copy is newer. Delete its `.bc7` files when `bc7` changes.
fn compressed(file: &Path, dir: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let kept = dir.join(file.file_name().unwrap()).with_extension("bc7");
    let made = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified());
    if made(&kept).is_ok_and(|at| made(file).map_or(true, |copy| copy <= at)) {
        let mut data = std::fs::read(&kept)?;
        let side = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let (width, height) = (side(0), side(4));
        data.drain(..8);
        return Ok((width, height, data));
    }
    let (width, height, data) = bc7(file)?;
    std::fs::create_dir_all(dir)?;
    // Textures with the same pixels share a copy, and two threads may keep it at once.
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let new = dir.join(format!("{}.{next}.tmp", std::process::id()));
    let head = [width.to_le_bytes(), height.to_le_bytes()].concat();
    std::fs::write(&new, [&head, &data[..]].concat())?;
    std::fs::rename(new, kept)?;
    Ok((width, height, data))
}

/// The copy's levels in BC7, each padded out to whole 4×4 blocks with its edge texels.
fn bc7(file: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let img = image::open(file)
        .with_context(|| file.display().to_string())?
        .to_rgba8();
    let (width, height) = img.dimensions();
    let mut data = Vec::new();
    for level in tq::tex::mips(&tq::tex::Rgba {
        width,
        height,
        pixels: img.into_raw(),
    }) {
        let (w, h) = (
            level.width.next_multiple_of(4),
            level.height.next_multiple_of(4),
        );
        let padded;
        let pixels = if w == level.width && h == level.height {
            &level.pixels
        } else {
            padded = {
                let mut p = vec![0u8; (w * h * 4) as usize];
                for y in 0..h {
                    for x in 0..w {
                        let from = ((y.min(level.height - 1) * level.width
                            + x.min(level.width - 1))
                            * 4) as usize;
                        let to = ((y * w + x) * 4) as usize;
                        p[to..to + 4].copy_from_slice(&level.pixels[from..from + 4]);
                    }
                }
                p
            };
            &padded
        };
        let surface = intel_tex_2::RgbaSurface {
            data: pixels,
            width: w,
            height: h,
            stride: w * 4,
        };
        data.extend(intel_tex_2::bc7::compress_blocks(
            &intel_tex_2::bc7::alpha_basic_settings(),
            &surface,
        ));
    }
    Ok((width, height, data))
}

const ICON_GAP: u32 = 14;

fn icon(vfs: &Vfs, local: &Path, gap: u32) -> Result<()> {
    let art = tq::tex::decode(
        &vfs.read(ICON_ART)
            .with_context(|| format!("missing {ICON_ART}"))?,
    )?;
    anyhow::ensure!(
        (art.width, art.height) == (1024, 1024),
        "unexpected size for {ICON_ART}"
    );
    let art =
        RgbaImage::from_raw(art.width, art.height, art.pixels).context("invalid icon artwork")?;

    // Bounds of the engraved ring on the character selection sheet.
    let (x, y, width, height) = (332, 96, 352, 340);
    let margin = 18;
    // Apple's macOS icon grid: an 824 px face on a 1024 px canvas, here halved.
    let face = 412;
    let inset = 50;
    let diameter = face - 2 * gap;
    let crop = imageops::crop_imm(
        &art,
        x - margin,
        y - margin,
        width + 2 * margin,
        height + 2 * margin,
    );
    let scaled = |span| diameter + 2 * ((margin * diameter + span / 2) / span);
    let art = imageops::resize(
        &crop.to_image(),
        scaled(width),
        scaled(height),
        imageops::FilterType::Lanczos3,
    );
    let art = imageops::crop_imm(
        &art,
        (art.width() - face) / 2,
        (art.height() - face) / 2,
        face,
        face,
    );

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

/// The launcher's window at twice its size, after the Windows client's patcher: 640 × 466, a
/// painting over a strip with a bar in it. Its own paintings carry Conquer's name, so the
/// painting is the part of another above that name.
fn launcher(vfs: &Vfs, root: &Path, tool: &Path, local: &Path) -> Result<()> {
    const PAINTING: (u32, u32, u32, u32) = (108, 0, 509, 330);
    const PICTURE: u32 = 415;
    let paths = LAUNCHER_ART.map(|path| (path.to_string(), None));
    let baked = bake::bake(vfs, &paths, 4, tool, &local.join("upscale"))?;
    let copy = |path: &str| -> Result<RgbaImage> {
        let file = &baked
            .get(path)
            .with_context(|| format!("no copy of {path}"))?
            .file;
        Ok(image::open(file)
            .with_context(|| format!("{} (its picture is needed)", file.display()))?
            .into_rgba8())
    };
    let part = |img: &RgbaImage, (x, y, w, h): (u32, u32, u32, u32), to: (u32, u32)| {
        let part = imageops::crop_imm(img, x * 4, y * 4, w * 4, h * 4).to_image();
        imageops::resize(&part, to.0 * 2, to.1 * 2, imageops::FilterType::Lanczos3)
    };
    let [painting, window, bar] = LAUNCHER_ART.map(copy);
    let (painting, window) = (painting?, window?);
    let mut whole = part(&window, (0, 0, 640, 466), (640, 466));
    let painting = part(&painting, PAINTING, (640, PICTURE));
    imageops::replace(&mut whole, &painting, 0, 0);
    let out = local.join("launcher");
    std::fs::create_dir_all(&out)?;
    let jpeg = std::fs::File::create(out.join("window.jpg"))?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(jpeg, 92)
        .encode_image(&image::DynamicImage::from(whole).into_rgb8())?;
    // As long as the bar's well (`GUI.ini`), without its magenta corners.
    part(&bar?, (8, 0, 592, 17), (592, 17)).save(out.join("bar.png"))?;
    let button = image::open(root.join("art/button.png"))?.into_rgba8();
    imageops::resize(&button, 184, 60, imageops::FilterType::Lanczos3)
        .save(out.join("button.png"))?;
    std::fs::copy(local.join("pack/icon.png"), out.join("icon.png"))?;
    for font in ["Arimo.ttf", "Caladea-Bold.ttf"] {
        let kept = local.join("fonts").join(font);
        std::fs::copy(&kept, out.join(font))
            .with_context(|| format!("no {} (pack files)", kept.display()))?;
    }
    println!("launcher art in {}", out.display());
    Ok(())
}

/// Fonts from Google Fonts, at a fixed revision. Kept in `build/fonts` once fetched.
const FONTS: &str =
    "https://raw.githubusercontent.com/google/fonts/1179807583d55291a13604e30b6affd988d08bb4/ofl";
const FONT_FILES: [(&str, &str); 4] = [
    ("arimo/Arimo%5Bwght%5D.ttf", "Arimo.ttf"),
    ("caladea/Caladea-Bold.ttf", "Caladea-Bold.ttf"),
    ("arimo/OFL.txt", "Arimo-OFL.txt"),
    ("caladea/OFL.txt", "Caladea-OFL.txt"),
];

/// The picture whose engraved ring is the desktop icon.
const ICON_ART: &str = "data/main/DialogRoleChoose1024.dds";
/// Flash that `swf::login_art` reads.
const LOGIN_FLASH: &str = "data/main/flash/loginFlash.swf";
/// The patcher's pictures (`AutoPatch.exe`): a painting, its window with one bar, and the bar.
const LAUNCHER_ART: [&str; 3] = [
    "autopatch/2.bmp",
    "autopatch/s1.bmp",
    "autopatch/schedule.bmp",
];
/// What `web/art.py` shows on the website.
const WEB_ART: [&str; 14] = [
    "autopatch/1.bmp",
    "data/itemminicon/2000096.dds",
    "data/itemminicon/350003.dds",
    "data/itemminicon/119340.dds",
    "data/itemminicon/713029.dds",
    "data/itemminicon/1020010.dds",
    "data/itemminicon/711006.dds",
    "data/itemminicon/2000095.dds",
    "data/itemminicon/2000207.dds",
    "data/itemminicon/2000168.dds",
    "data/itemminicon/2000166.dds",
    "data/itemminicon/2000165.dds",
    "data/itemminicon/2000039.dds",
    "data/itemminicon/1041000.dds",
];

/// Copies the original files `needed` from the installed clients into `build/originals`, and
/// all there is there into `originals.zip` in iCloud Drive, if we use it. What is there stays as it is, also
/// when nothing needs it any more.
fn originals(vfs: &Vfs, needed: &[String], client: &Path, root: &Path, local: &Path) -> Result<()> {
    let out = local.join("originals");
    std::fs::create_dir_all(&out)?;
    anyhow::ensure!(
        client.canonicalize()? != out.canonicalize()?,
        "FETIH_CLIENT and FETIH_MAC_CLIENT name the installed clients to copy from"
    );
    let mut copied = 0;
    let mut keep = |path: &str, bytes: Vec<u8>| -> Result<()> {
        let to = out.join(path);
        std::fs::create_dir_all(to.parent().unwrap())?;
        std::fs::write(to, bytes)?;
        copied += 1;
        Ok(())
    };
    let extra = WEB_ART.iter().chain(&LAUNCHER_ART);
    let extra = extra.chain([&LOGIN_FLASH, &ICON_ART]);
    for path in needed.iter().map(String::as_str).chain(extra.copied()) {
        if out.join(path).exists() {
            continue;
        }
        match vfs.read(path) {
            Some(bytes) => keep(path, bytes)?,
            // Made by `files`, from the Mac client and the Flash.
            None => anyhow::ensure!(
                path.starts_with("data/role/") || path.starts_with("data/login/"),
                "no {path}"
            ),
        }
    }
    let mac = tq::mac_client_dir();
    for dir in CREATION_ART {
        let files = std::fs::read_dir(mac.join(dir))
            .with_context(|| format!("no {dir} in {} (FETIH_MAC_CLIENT)", mac.display()))?;
        for file in files.flatten().filter(|f| f.path().is_file()) {
            let path = format!("mac/{dir}/{}", file.file_name().to_string_lossy());
            if !out.join(&path).exists() {
                keep(&path, std::fs::read(file.path())?)?;
            }
        }
    }
    println!("{copied} files copied into {}", out.display());

    // While `art` is in iCloud Drive, they are kept there too.
    if !root.join("art").is_symlink() {
        return Ok(());
    }
    let store = root.join("art").canonicalize()?.with_file_name("originals");
    std::fs::create_dir_all(&store)?;
    let made = local.join("originals.zip");
    let _ = std::fs::remove_file(&made);
    let ok = std::process::Command::new("zip")
        .args(["-qrX", "../originals.zip", ".", "-x", "*.DS_Store"])
        .current_dir(&out)
        .status()?
        .success();
    anyhow::ensure!(ok, "zip failed");
    let zip = store.join("originals.zip");
    std::fs::copy(&made, &zip)?;
    std::fs::remove_file(&made)?;
    println!("{}", zip.display());
    Ok(())
}

/// Writes `pack/files/`, which the client reads over its own: the fonts, under `fonts/`, and
/// our own art, under `art/`.
/// The Mac client's folders of hero creation art (`CDlgRoleChoose`, `CDlgRoleCreate`), which
/// the Windows client has only in Flash.
const CREATION_ART: [&str; 3] = ["data/role", "data/role/effect1", "data/login"];
/// What `swf::login_art` takes from the Windows client's Flash login.
const LOGIN_ART: &str = "data/login/flash";

/// The glow around the creation screens' heroes without its dither, which shows as dots when
/// upscaled: its pale half-clear texels blurred among themselves, the hero left as it is.
fn smooth_glow(img: &image::DynamicImage) -> RgbaImage {
    let mut img = img.to_rgba8();
    let glows = |p: &image::Rgba<u8>| p[3] < 70 || p[3] < 253 && p[0] > 170 && p[1] > 160;
    let layer = |f: &dyn Fn([f32; 4]) -> [f32; 4]| {
        let layer = image::Rgba32FImage::from_fn(img.width(), img.height(), |x, y| {
            let p = img.get_pixel(x, y);
            image::Rgba(if glows(p) {
                f(p.0.map(|v| f32::from(v) / 255.0))
            } else {
                [0.0; 4]
            })
        });
        imageops::blur(&layer, 2.0)
    };
    let color = layer(&|[r, g, b, a]| [r * a, g * a, b * a, a]);
    let count = layer(&|_| [1.0; 4]);
    for ((p, c), n) in img.pixels_mut().zip(color.pixels()).zip(count.pixels()) {
        let [r, g, b, a] = c.0;
        if glows(p) && a > 0.0 {
            p.0 = [r / a, g / a, b / a, a / n[0]].map(|v| (v * 255.0).round() as u8);
        }
    }
    img
}

fn files(client: &Path, root: &Path, local: &Path) -> Result<()> {
    let out = local.join("pack/files");
    let stage = local.join("files");
    let _ = std::fs::remove_dir_all(&out);
    let _ = std::fs::remove_dir_all(&stage);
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
    let mac = tq::mac_client_dir();
    let code = ["create", "select", "login"]
        .map(|f| std::fs::read_to_string(root.join(format!("crates/client/src/{f}.rs"))))
        .into_iter()
        .collect::<std::io::Result<String>>()?;
    for dir in CREATION_ART {
        let to = stage.join(dir);
        std::fs::create_dir_all(&to)?;
        let from = std::fs::read_dir(mac.join(dir))
            .with_context(|| format!("no {dir} in {} (FETIH_MAC_CLIENT)", mac.display()))?;
        for file in from.flatten().filter(|f| f.path().is_file()) {
            let name = file.file_name().into_string().unwrap_or_default();
            let stem = name.trim_end_matches(".png");
            let named = [format!("\"{stem}\""), format!("{dir}/{name}\"")];
            // The glow's frames are named by number.
            if !dir.ends_with("effect1") && !named.iter().any(|n| code.contains(n)) {
                continue;
            }
            let img = image::open(file.path())?;
            if dir == "data/role" && img.color().has_alpha() && img.height() > 300 {
                smooth_glow(&img).save(to.join(name))?;
            } else {
                std::fs::copy(file.path(), to.join(name))?;
            }
        }
    }
    swf::login_art(client, &stage.join(LOGIN_ART))?;
    println!(
        "hero creation and login art in {}",
        stage.join("data").display()
    );
    // Our own art, kept out of git (`art` links to it in iCloud Drive).
    if let Ok(art) = std::fs::read_dir(root.join("art")) {
        std::fs::create_dir_all(out.join("art"))?;
        let ours = |f: &std::fs::DirEntry| f.path().is_file() && f.file_name() != ".DS_Store";
        for file in art.flatten().filter(ours) {
            std::fs::copy(file.path(), out.join("art").join(file.file_name()))?;
        }
    }
    Ok(())
}
