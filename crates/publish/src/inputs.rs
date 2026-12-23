//! What the game is built from, in the private bucket under the paths it has here.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result, ensure};
use launcher::install::each;
use launcher::manifest::stays_inside;

use crate::store::{FRESH, Held, Store, md5, walk};

/// Its folders of `assets/`: what everything was made from, and every finished asset.
pub const NAMES: [&str; 2] = ["originals", "game"];

const REQUESTS: usize = 32;

fn chosen(names: &[String]) -> Result<Vec<&str>> {
    for name in names {
        let folder = name.split('/').next().unwrap();
        ensure!(
            NAMES.contains(&folder),
            "no {name}; there are {}",
            NAMES.join(", ")
        );
    }
    if names.is_empty() {
        return Ok(NAMES.to_vec());
    }
    Ok(names.iter().map(String::as_str).collect())
}

/// Uploads what is new or changed, all of it or the folders named (`game/launcher`). What is only in the bucket
/// is named, and with `delete` removed.
pub fn push(store: &Store, root: &Path, names: &[String], delete: bool) -> Result<()> {
    for name in chosen(names)? {
        let dir = root.join("assets").join(name);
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
        let dir = root.join("assets").join(name);
        let held = store.list(&format!("{name}/"))?;
        let got = Mutex::new((0, 0));
        each::<_, anyhow::Error>(held.iter().map(Ok), REQUESTS, |(key, held)| {
            ensure!(stays_inside(key), "bad name {key:?}");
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
