//! What the game is built from, in the private bucket under the paths it has here.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use launcher::install::each;

use crate::store::{FRESH, Held, Store, md5, walk};

/// Its folders, by their names in the bucket.
pub const NAMES: [&str; 8] = [
    // The clients' files we use.
    "originals",
    // Finished upscaled copies: as pictures, and in BC7, which is all a build without the
    // pictures needs. `bc7` last: `pack` takes it when it is the newer.
    "done",
    "bc7",
    // Our own art as the game draws it, and as painted.
    "art",
    "sources",
    "fonts",
    "launcher",
    // The upscaler's.
    "models",
];

const REQUESTS: usize = 32;

fn folder(root: &Path, name: &str) -> PathBuf {
    let build = root.join("build");
    match name {
        "done" | "bc7" => build.join("upscale").join(name),
        "art" => root.join("art"),
        // Beside `art`, which may be a link.
        "sources" => {
            let art = root.join("art");
            art.canonicalize().unwrap_or(art).with_file_name("sources")
        }
        "models" => build.join("tools/models"),
        _ => build.join(name),
    }
}

fn chosen(names: &[String]) -> Result<Vec<&'static str>> {
    for name in names {
        ensure!(
            NAMES.contains(&name.as_str()),
            "no {name}; there are {}",
            NAMES.join(", ")
        );
    }
    Ok(NAMES
        .into_iter()
        .filter(|n| names.is_empty() || names.iter().any(|name| name == n))
        .collect())
}

/// Uploads what is new or changed, all of it or the folders named. What is only in the bucket
/// is named, and with `delete` removed.
pub fn push(store: &Store, root: &Path, names: &[String], delete: bool) -> Result<()> {
    for name in chosen(names)? {
        let dir = folder(root, name);
        if !dir.exists() {
            println!("{name}: none here");
            continue;
        }
        let files = walk(&dir)?;
        let held = store.list(&format!("{name}/"))?;
        let held: BTreeMap<&str, &Held> = held
            .iter()
            .map(|(key, held)| (&key[name.len() + 1..], held))
            .collect();
        let sent = Mutex::new((0, 0));
        each::<_, anyhow::Error>(files.iter().map(Ok), REQUESTS, |(path, file)| {
            let data = std::fs::read(file).with_context(|| file.display().to_string())?;
            let there = held.get(path.as_str());
            if there.is_some_and(|h| h.size == data.len() as u64 && h.md5 == md5(&data)) {
                return Ok(());
            }
            store.put(&format!("{name}/{path}"), &data, FRESH)?;
            if there.is_some() {
                println!("{name}/{path} replaced");
            }
            let mut sent = sent.lock().unwrap();
            *sent = (sent.0 + 1, sent.1 + data.len());
            Ok(())
        })?;
        let (count, bytes) = sent.into_inner().unwrap();
        println!(
            "{name}: {count} of {} uploaded, {:.1} MB",
            files.len(),
            bytes as f64 / 1e6
        );
        let gone = held.keys().filter(|path| !files.contains_key(**path));
        for path in gone {
            if delete {
                store.delete(&format!("{name}/{path}"))?;
                println!("{name}/{path} deleted");
            } else {
                println!("{name}/{path} is only in the bucket (--delete removes it)");
            }
        }
    }
    Ok(())
}

/// Downloads what isn't here. A file that differs is named, and with `force` replaced.
pub fn pull(store: &Store, root: &Path, names: &[String], force: bool) -> Result<()> {
    for name in chosen(names)? {
        let dir = folder(root, name);
        let held = store.list(&format!("{name}/"))?;
        let got = Mutex::new((0, 0));
        each::<_, anyhow::Error>(held.iter().map(Ok), REQUESTS, |(key, held)| {
            let path = dir.join(&key[name.len() + 1..]);
            if let Ok(data) = std::fs::read(&path) {
                if data.len() as u64 == held.size && md5(&data) == held.md5 {
                    return Ok(());
                }
                if !force {
                    println!("{} differs (--force replaces it)", path.display());
                    return Ok(());
                }
            }
            let data = store.get(key)?.with_context(|| format!("no {key}"))?;
            ensure!(md5(&data) == held.md5, "{key} came damaged");
            std::fs::create_dir_all(path.parent().unwrap())?;
            let new = path.with_added_extension("tmp");
            std::fs::write(&new, &data)?;
            std::fs::rename(new, path)?;
            let mut got = got.lock().unwrap();
            *got = (got.0 + 1, got.1 + data.len());
            Ok(())
        })?;
        let (count, bytes) = got.into_inner().unwrap();
        println!(
            "{name}: {count} of {} downloaded, {:.1} MB",
            held.len(),
            bytes as f64 / 1e6
        );
    }
    Ok(())
}
