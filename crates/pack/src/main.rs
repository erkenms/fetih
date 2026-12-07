//! Builds what the game ships from the Conquer client: `cargo run --release -p pack`.
//! `assets/maps.txt` names the maps that go in; `pack picker` draws every map to choose from.

mod bake;
mod maps;
mod picker;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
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
    let vfs = Vfs::open(&client)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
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
        None => build(&vfs, &listed, &home.join("Developer/fetih-bake"), &root.join(".local"))?,
        Some(other) => anyhow::bail!("unknown command {other}"),
    }
    Ok(())
}

/// Writes `local/pack`: each map's upscaled textures under `maps/<map>/`, and `index.txt`, a line a
/// texture: the client's path, the copy's, and the border of neighbouring texels around it.
fn build(vfs: &Vfs, listed: &[String], tool: &Path, local: &Path) -> Result<()> {
    let out = &local.join("pack");
    let infos = game_maps(&vfs.read("ini/GameMap.dat").context("no GameMap.dat")?)?;
    let mut arts = Vec::new();
    for stem in listed {
        let info = infos.iter().find(|m| maps::stem(&m.file) == *stem).with_context(|| format!("{stem} is not in GameMap.dat"))?;
        arts.push((stem.as_str(), maps::art(vfs, info).with_context(|| stem.clone())?));
    }
    let grids = bake::grids(&arts.iter().map(|(_, a)| (a.tiles.as_slice(), a.tiles_w)).collect::<Vec<_>>());

    // The first map listed that shows a texture keeps it; the rest point there.
    let mut textures: Vec<(String, Option<bake::Grid>)> = Vec::new();
    let mut home: HashMap<String, &str> = HashMap::new();
    for (stem, art) in &arts {
        let frames = art.objects.iter().flat_map(|(f, _)| f);
        for path in art.tiles.iter().flatten().chain(frames) {
            let key = path.to_ascii_lowercase();
            if home.contains_key(&key) {
                continue;
            }
            home.insert(key.clone(), stem);
            textures.push((path.clone(), grids.get(path).cloned()));
        }
    }
    println!("{} maps, {} textures", arts.len(), textures.len());
    let baked = bake::bake(vfs, &textures, tool, &local.join("bake"))?;

    let _ = std::fs::remove_dir_all(out);
    let mut index = String::new();
    let mut taken = HashSet::new();
    for (path, _) in &textures {
        let Some(b) = baked.get(path) else { continue };
        let key = path.to_ascii_lowercase();
        let name = key.rsplit(['/', '\\']).next().unwrap_or(&key).rsplit_once('.').map_or(key.as_str(), |(n, _)| n);
        let mut file = format!("maps/{}/{name}.png", home[&key]);
        for n in 2.. {
            if taken.insert(file.clone()) {
                break;
            }
            file = format!("maps/{}/{name}-{n}.png", home[&key]);
        }
        std::fs::create_dir_all(out.join(&file).parent().unwrap())?;
        std::fs::copy(&b.file, out.join(&file))?;
        index.push_str(&format!("{key}\t{file}\t{}\n", b.border));
    }
    std::fs::write(out.join("index.txt"), index)?;
    println!("{} textures in {}", taken.len(), out.display());
    Ok(())
}
