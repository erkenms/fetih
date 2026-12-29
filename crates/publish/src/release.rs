//! Publishes a version, goes back to one, and removes old ones.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use launcher::install::each;
use launcher::manifest::{FORMAT, File, Manifest, Part};

use crate::cut;
use crate::store::{FOREVER, FRESH, Store, walk};

/// The pack's files that players' games read in parts (`tq::vfs`).
const SPLIT: [&str; 4] = ["files.bin", "textures.bc7", "ui.bc7", "roles.bc7"];

/// What changes; the rest stays as last published.
#[derive(Default)]
pub struct Release {
    pub pack: Option<PathBuf>,
    /// Folders by platform.
    pub client: Vec<(String, PathBuf)>,
    pub launcher: Vec<(String, PathBuf)>,
    /// What the game is started with.
    pub args: Option<Vec<String>>,
    /// Zstd's.
    pub level: i32,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn version_key(version: u64) -> String {
    format!("versions/{version:06}")
}

fn open(sealed: &[u8], key: &SigningKey) -> Result<Manifest> {
    let manifest = Manifest::open(sealed, &[key.verifying_key()])?;
    ensure!(manifest.format <= FORMAT, "published by a newer `publish`");
    Ok(manifest)
}

/// The version published now.
pub fn live(store: &Store, key: &SigningKey) -> Result<Option<Manifest>> {
    store
        .get("manifest")?
        .map(|sealed| open(&sealed, key))
        .transpose()
        .context("cannot read the published manifest")
}

/// A program, which must start on systems that mark those; a folder that came through GitHub
/// has lost the mark.
fn is_program(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap();
    matches!(name, "client" | "launcher" | "client.exe" | "launcher.exe")
}

/// Uploads the parts of a folder's files that the store doesn't have. `held` is what it has:
/// each part's size there.
fn upload(
    store: &Store,
    dir: &Path,
    level: i32,
    pack: bool,
    held: &Mutex<HashMap<String, u32>>,
    sent: &AtomicU64,
) -> Result<Vec<File>> {
    let files: Vec<(String, PathBuf)> = walk(dir)?.into_iter().collect();
    ensure!(!files.is_empty(), "{} is empty", dir.display());
    let mut destinations = HashSet::new();
    if pack {
        destinations.insert("lock".to_string());
        destinations.extend(SPLIT.map(|name| format!("{name}.parts")));
    }
    for (name, _) in &files {
        ensure!(
            destinations.insert(name.to_ascii_lowercase()),
            "duplicate installation path for {name}"
        );
    }
    for path in &destinations {
        for (slash, _) in path.match_indices('/') {
            ensure!(
                !destinations.contains(&path[..slash]),
                "file blocks directory in {path}"
            );
        }
    }
    let parts = files.iter().enumerate().flat_map(|(i, (_, path))| {
        let (file, failed) = match std::fs::File::open(path) {
            Ok(file) => (Some(file), None),
            Err(e) => (None, Some(Err(e.into()))),
        };
        let parts = file.into_iter().flat_map(cut::parts).chain(failed);
        parts.enumerate().map(move |(n, part)| Ok(((i, n), part?)))
    });
    let done: Mutex<BTreeMap<(usize, usize), Part>> = Mutex::default();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    each::<_, anyhow::Error>(parts, threads, |(place, data)| {
        let name = blake3::hash(&data).to_hex().to_string();
        let mut part = Part(name, data.len() as u32, 0);
        let key = part.key();
        let there = held.lock().unwrap().get(&key).copied();
        part.2 = match there {
            Some(size) => size,
            None => {
                let packed = zstd::bulk::compress(&data, level)?;
                store.put(&key, &packed, FOREVER)?;
                sent.fetch_add(packed.len() as u64, Relaxed);
                let size = packed.len() as u32;
                // The same bytes twice at once may have gone up in two sizes only if `level`
                // changed between, which it doesn't.
                held.lock().unwrap().insert(key, size);
                size
            }
        };
        done.lock().unwrap().insert(place, part);
        Ok(())
    })?;
    let mut parts = done.into_inner().unwrap().into_iter().peekable();
    Ok(files
        .into_iter()
        .enumerate()
        .map(|(i, (path, _))| File {
            exec: !pack && is_program(&path),
            split: pack && SPLIT.contains(&path.as_str()),
            parts: std::iter::from_fn(|| parts.next_if(|((of, _), _)| *of == i))
                .map(|(_, part)| part)
                .collect(),
            path,
        })
        .collect())
}

fn held(store: &Store) -> Result<HashMap<String, u32>> {
    let parts = store.list("parts/")?;
    Ok(parts
        .into_iter()
        .filter(|(_, held)| held.size > 0)
        .filter_map(|(key, held)| Some((key, u32::try_from(held.size).ok()?)))
        .collect())
}

/// Makes `manifest` the version players get, once every part it names is there.
fn put(store: &Store, key: &SigningKey, manifest: &Manifest) -> Result<()> {
    let held = held(store)?;
    for part in manifest.files().flat_map(|f| &f.parts) {
        let key = part.key();
        ensure!(held.get(&key) == Some(&part.2), "part {key} isn't there");
    }
    let sealed = manifest.seal(key);
    ensure!(
        sealed.len() <= launcher::manifest::MAX_MANIFEST,
        "manifest exceeds launcher download limit"
    );
    open(&sealed, key).context("players couldn't read it")?;
    store.put(&version_key(manifest.version), &sealed, FRESH)?;
    store.put("manifest", &sealed, FRESH)
}

/// Uploads what is new, then the manifest. Returns it, and the bytes uploaded.
pub fn release(store: &Store, key: &SigningKey, release: &Release) -> Result<(Manifest, u64)> {
    let last = live(store, key)?;
    let mut manifest = last.clone().unwrap_or_default();
    let (held, sent) = (Mutex::new(held(store)?), AtomicU64::new(0));
    let up = |dir: &Path, pack| upload(store, dir, release.level, pack, &held, &sent);
    if let Some(pack) = &release.pack {
        manifest.pack = up(pack, true)?;
        for name in SPLIT {
            ensure!(
                manifest.pack.iter().any(|f| f.path == name),
                "no {name} in the pack"
            );
        }
    }
    let programs = [
        ("client", &release.client, &mut manifest.client),
        ("launcher", &release.launcher, &mut manifest.launcher),
    ];
    for (role, folders, published) in programs {
        for (platform, dir) in folders {
            let files = up(dir, false)?;
            let mut programs = files.iter().filter(|f| f.exec);
            let name = programs.next().and_then(|f| Path::new(&f.path).file_stem());
            ensure!(
                name.is_some_and(|name| name == role) && programs.next().is_none(),
                "expected only the {role} program in {}",
                dir.display()
            );
            published.insert(platform.clone(), files);
        }
    }
    if let Some(args) = &release.args {
        manifest.args = args.clone();
    }
    ensure!(
        !manifest.pack.is_empty() && !manifest.client.is_empty(),
        "the first version needs a pack and a client"
    );
    manifest.format = FORMAT;
    manifest.version += 1;
    manifest.time = now();
    put(store, key, &manifest)?;
    for platform in manifest.client.keys() {
        println!(
            "{platform}: {:.1} MB to install, {:.1} MB to update",
            download(&manifest, None, platform) as f64 / 1e6,
            download(&manifest, last.as_ref(), platform) as f64 / 1e6,
        );
    }
    Ok((manifest, sent.into_inner()))
}

/// The bytes a player on `platform` downloads for this version, having another.
fn download(to: &Manifest, from: Option<&Manifest>, platform: &str) -> u64 {
    let parts = |m: &Manifest| -> HashMap<String, u32> {
        let client = m.client.get(platform).into_iter().flatten();
        let parts = client.chain(&m.pack).flat_map(|f| &f.parts);
        parts.map(|p| (p.0.clone(), p.2)).collect()
    };
    let had = from.map(parts).unwrap_or_default();
    let new = parts(to);
    let new = new.iter().filter(|(name, _)| !had.contains_key(*name));
    new.map(|(_, &size)| u64::from(size)).sum()
}

/// Publishes an old version again, under a new number.
pub fn rollback(store: &Store, key: &SigningKey, version: u64) -> Result<Manifest> {
    let live = live(store, key)?.context("nothing is published")?;
    let sealed = store.get(&version_key(version))?;
    let sealed = sealed.with_context(|| format!("no version {version}"))?;
    let mut manifest = open(&sealed, key)?;
    ensure!(
        manifest.version == version,
        "wrong manifest for version {version}"
    );
    // A launcher that works isn't taken back with the game.
    manifest.launcher = live.launcher;
    manifest.version = live.version + 1;
    manifest.time = now();
    put(store, key, &manifest)?;
    Ok(manifest)
}

/// Names what no version needs that is among the last `keep`, or was still published less than
/// `days` ago; and with `delete`, removes it. Not to be run beside a `release`, whose new parts
/// no version names yet.
pub fn prune(
    store: &Store,
    key: &SigningKey,
    keep: usize,
    days: u64,
    delete: bool,
) -> Result<Vec<String>> {
    let live = live(store, key)?.context("nothing is published")?;
    let mut versions = Vec::new();
    for name in store.list("versions/")?.into_keys() {
        let sealed = store.get(&name)?.with_context(|| name.clone())?;
        // One that doesn't open stops it all: its parts can't be known.
        let manifest = open(&sealed, key).with_context(|| name.clone())?;
        ensure!(
            name == version_key(manifest.version),
            "wrong manifest at {name}"
        );
        versions.push((name, manifest));
    }
    versions.sort_by_key(|(_, m)| m.version);
    if versions.last().map(|(_, m)| m) != Some(&live) {
        bail!("the version published isn't among those kept");
    }
    let since = now().saturating_sub(days.saturating_mul(24 * 3600));
    let count = versions.len();
    let ends: Vec<u64> = versions.iter().skip(1).map(|(_, m)| m.time).collect();
    let old = |i: usize| i < count.saturating_sub(keep.max(1)) && ends[i] < since;
    let mut used = HashSet::new();
    let mut gone = Vec::new();
    for (i, (name, manifest)) in versions.iter().enumerate() {
        if old(i) {
            gone.push(name.clone());
        } else {
            used.extend(manifest.files().flat_map(|f| &f.parts).map(Part::key));
        }
    }
    let parts = store.list("parts/")?;
    gone.extend(parts.into_keys().filter(|key| {
        let Some((prefix, hash)) = key.strip_prefix("parts/").and_then(|s| s.split_once('/'))
        else {
            return false;
        };
        prefix.len() == 2
            && hash.starts_with(prefix)
            && launcher::manifest::hash_name(hash, 64)
            && !used.contains(key)
    }));
    if delete {
        // Versions first: one without its parts couldn't be gone back to.
        for name in &gone {
            store.delete(name)?;
        }
    }
    Ok(gone)
}
