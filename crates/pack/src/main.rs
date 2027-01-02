//! Builds all the game and the server read, `build/pack`, from the finished assets in
//! `assets/game`: `cargo run --release -p pack`. It only joins them, so it takes seconds.
//! `pack take` adds to `assets/game` what `data/` and the code need and it hasn't: textures
//! upscaled, the rest as it is, from `assets/originals`, and those first from an installed
//! client that `FETIH_CLIENT` names. `maps.txt` names the maps that are upscaled, `ui.txt` the
//! interface's pictures. `pack put PICTURE PATH` puts a picture of ours in a texture's place, or
//! in `art/`. `pack list` writes `build/assets.tsv`, every asset and what it is. `pack picker`
//! draws every map to choose from. `pack tower` makes the tower's maps, or those numbered, and
//! draws them in `build/tower`.

// intel_tex_2 ships objects without a platform, which ld mentions at each link.
#![allow(linker_messages)]

mod bake;
mod dds;
mod list;
mod maps;
mod picker;
mod tower;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use tq::Vfs;
use tq::map::game_maps;

// Nor does it name the C++ library its objects need, which only Linux misses.
#[cfg(target_os = "linux")]
#[link(name = "stdc++")]
unsafe extern "C" {}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let root = &Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let client = &tq::client_dir();
    match args[..] {
        [] => build(root),
        ["take"] => {
            build(root)?;
            take(client, root)?;
            build(root)
        }
        ["put", picture, path] => dds::put(&root.join("assets/game"), Path::new(picture), path),
        ["list"] => list::write(client, root),
        ["picker"] => {
            let mut names: std::collections::HashMap<String, String> = Default::default();
            for (_, map) in data::get().maps() {
                let name = names.entry(map.art.clone()).or_default();
                *name = if name.is_empty() {
                    map.name.clone()
                } else {
                    format!("{name}, {}", map.name)
                };
            }
            let out = root.join("build/picker");
            let listed = listed(root)?.into_iter().collect();
            picker::write(&Vfs::open(client)?, &out, &listed, &names)?;
            println!("{}", out.join("index.html").display());
            Ok(())
        }
        ["tower", ref which @ ..] => tower::make(root, which),
        _ => anyhow::bail!("pack [take | put PICTURE PATH | list | picker | tower [N ...]]"),
    }
}

/// The maps that are upscaled.
fn listed(root: &Path) -> Result<Vec<String>> {
    Ok(std::fs::read_to_string(root.join("crates/pack/maps.txt"))?
        .split_whitespace()
        .map(str::to_ascii_lowercase)
        .collect())
}

/// Joins `assets/game` into `build/pack`: the finished textures in `tq::vfs::BLOBS`, our art and
/// the fonts loose, the rest in `tq::vfs::FILES`.
fn build(root: &Path) -> Result<()> {
    let game = root.join("assets/game");
    let out = root.join("build/pack");
    std::fs::create_dir_all(&out)?;
    let mut paths = Vec::new();
    list::walk(&game, &game, &mut paths)?;
    // What players download again is what moves in a file.
    paths.sort_by_cached_key(|(path, _)| path.to_ascii_lowercase());
    let loose = out.join("files.tmp");
    let current = out.join("files");
    let old = out.join("files.old.tmp");
    if old.try_exists()? && !current.try_exists()? {
        std::fs::rename(&old, &current)?;
    }
    if loose.try_exists()? {
        std::fs::remove_dir_all(&loose)?;
    }
    for dir in ["art", "fonts"] {
        std::fs::create_dir_all(loose.join(dir))?;
        for file in std::fs::read_dir(game.join(dir))? {
            let file = file?;
            let path = file.path();
            if list::ignored(&path) {
                continue;
            }
            std::fs::copy(path, loose.join(dir).join(file.file_name()))?;
        }
    }
    let [maps, ui, roles] = tq::vfs::BLOBS;
    let mut blobs = Vec::new();
    for names in [maps, ui, roles, tq::vfs::FILES] {
        blobs.push((NewBlob::create(&out, names)?, String::new(), 0));
    }
    for (path, _) in paths {
        let from = game.join(&path);
        let path = path.to_ascii_lowercase();
        if path == "icon.png" {
            std::fs::copy(from, out.join(path))?;
            continue;
        }
        // The launcher builds its own in, and the website serves its own.
        let apart = ["art/", "fonts/", "launcher/", "web/"];
        if apart.iter().any(|dir| path.starts_with(dir)) {
            continue;
        }
        let data = std::fs::read(from)?;
        let (into, data, line) = match dds::info(&data) {
            Some(i) => {
                let into = match i.width / i.original.0.max(1) {
                    4.. => 1,
                    _ if path.starts_with("data/map/") => 0,
                    _ => 2,
                };
                let path = list::client_path(&path);
                let (w, h) = i.original;
                let line = format!("{}\t{}\t{}\t{w}\t{h}", i.width, i.height, i.border);
                (into, &data[dds::HEAD..], (path.to_string(), line))
            }
            None => (3, &data[..], (path, data.len().to_string())),
        };
        let (blob, index, at) = &mut blobs[into];
        blob.blob.write_all(data)?;
        writeln!(index, "{}\t{at}\t{}", line.0, line.1)?;
        *at += data.len();
    }
    for (file, index, _) in &mut blobs {
        file.blob.flush()?;
        std::fs::write(&file.places[1].0, index)?;
    }
    if old.try_exists()? {
        std::fs::remove_dir_all(&old)?;
    }
    let replacing = current.try_exists()?;
    if replacing {
        std::fs::rename(&current, &old)?;
    }
    if let Err(e) = std::fs::rename(loose, &current) {
        if replacing {
            std::fs::rename(&old, &current)?;
        }
        return Err(e.into());
    }
    for (blob, index, size) in blobs {
        let place = blob.finish()?;
        println!(
            "{} files, {} MB, in {}",
            index.lines().count(),
            size >> 20,
            place.display()
        );
    }
    if replacing {
        std::fs::remove_dir_all(old)?;
    }
    Ok(())
}

/// Adds to `assets/game` the files needed that it hasn't.
fn take(client: &Path, root: &Path) -> Result<()> {
    let (game, kept) = (root.join("assets/game"), root.join("assets/originals"));
    let pack = root.join("build/pack");
    let all = Vfs::open(client)?.with_pack(&pack);
    let need = list::find(&all, client, root)?;
    let has = |path: &str| game.join(path).exists() || dds::place(&game, path).exists();
    let new: Vec<&String> = need.files.keys().filter(|path| !has(path)).collect();
    let vfs = Vfs::open(client)?;
    for path in &new {
        let to = kept.join(path);
        if !to.exists() {
            let data = vfs.read(path).with_context(|| format!("no {path}"))?;
            dds::save(&to, &data)?;
        }
    }
    let vfs = Vfs::open(&kept)?;
    let wanted: HashSet<&str> = new.iter().map(|path| path.as_str()).collect();
    let wanted = |path: &String| wanted.contains(path.to_ascii_lowercase().as_str());
    if !new.is_empty() {
        let mut maps = maps(&vfs, &listed(root)?)?;
        maps.retain(|(path, _)| wanted(path));
        bake::bake(&vfs, &maps, 2, root)?;
        for (mut paths, times) in [(roles(&vfs)?, 2), (ui(&vfs, root)?, 4)] {
            paths.retain(wanted);
            let textures: Vec<_> = paths.into_iter().map(|path| (path, None)).collect();
            bake::bake(&vfs, &textures, times, root)?;
        }
    }
    for path in &new {
        if !has(path) {
            dds::save(&game.join(path), &std::fs::read(kept.join(path))?)?;
        }
        println!("{path}");
    }
    println!("{} files added", new.len());
    Ok(())
}

/// The maps' textures, each with its ground grid.
fn maps(vfs: &Vfs, listed: &[String]) -> Result<Vec<(String, Option<bake::Grid>)>> {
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
    Ok(textures)
}

/// The interface's pictures: those in `ui.txt`, every spell and item icon, emote and kill-count
/// digit, and the heroes' faces.
fn ui(vfs: &Vfs, root: &Path) -> Result<Vec<String>> {
    let list = std::fs::read_to_string(root.join("crates/pack/ui.txt"))?;
    let mut paths: Vec<String> = list
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect();
    for list in ["ani/Magic.Ani", "ani/emotionico.ani"] {
        let ani = vfs.read(list).map(|d| tq::map::ani(&d)).unwrap_or_default();
        paths.extend(ani.into_values().flatten());
    }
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
        rules::hero::Look::all_faces()
            .map(|id| format!("data/playerface/{id}.dds"))
            .filter(|p| vfs.exists(p)),
    );
    paths.extend(rules::hero::COUNTRIES.map(flag));
    paths.sort_by_cached_key(|p| p.to_ascii_lowercase());
    paths.dedup_by_key(|p| p.to_ascii_lowercase());
    Ok(paths)
}

/// The flag of a country of `rules::hero::COUNTRIES`.
fn flag(country: &str) -> String {
    ["data/interface/style01/national/", country, "pic.dds"].concat()
}

/// The textures of every 3D model: the parts of each armour (monsters' bodies too), helmet,
/// weapon, steed and NPC.
fn roles(vfs: &Vfs) -> Result<Vec<String>> {
    let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
    let names = tq::dbc::paths(&read("ini/3DTexture.dbc")?, false)?;
    let mut parts = Vec::new();
    for table in ["armor", "armet", "weapon", "mount"] {
        let table = tq::dbc::parts(&read(&format!("ini/{table}.dbc"))?)?;
        parts.extend(table.into_values().flatten());
    }
    let simple = tq::dbc::simple_parts(&read("ini/3DSimpleObj.dbc")?)?;
    parts.extend(simple.into_values().flatten());
    let mut ids: Vec<u64> = parts.iter().map(|p| u64::from(p.texture)).collect();
    ids.sort_unstable();
    let mut seen = HashSet::new();
    Ok(ids
        .into_iter()
        .filter_map(|id| names.get(&id))
        .filter(|p| seen.insert(p.to_ascii_lowercase()) && vfs.exists(p))
        .cloned()
        .collect())
}

/// A file of the pack and its index, which take their names once whole, so a stopped run leaves
/// the last pack as it was.
struct NewBlob {
    blob: std::io::BufWriter<std::fs::File>,
    /// Where the file and its index are written, and what they become.
    places: [(PathBuf, PathBuf); 2],
}

impl NewBlob {
    fn create(out: &Path, (blob, index): (&str, &str)) -> Result<Self> {
        let places = [blob, index].map(|name| (out.join(format!("{name}.tmp")), out.join(name)));
        let blob = std::io::BufWriter::new(std::fs::File::create(&places[0].0)?);
        Ok(Self { blob, places })
    }

    fn finish(self) -> Result<PathBuf> {
        drop(self.blob);
        for (new, place) in &self.places {
            std::fs::rename(new, place)?;
        }
        let [(_, blob), _] = self.places;
        Ok(blob)
    }
}
