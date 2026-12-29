//! What the game is built from, in the private bucket under the paths it has here.

use std::collections::BTreeMap;
use std::io::{IsTerminal, Write, stderr};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use launcher::install::each;
use launcher::manifest::stays_inside;

use crate::store::{FRESH, Held, Store, md5, walk};

/// Its folders of `assets/`: what everything was made from, and every finished asset.
pub const NAMES: [&str; 2] = ["originals", "game"];

const REQUESTS: usize = 32;

fn chosen(names: &[String]) -> Result<Vec<&str>> {
    if names.is_empty() {
        return Ok(NAMES.to_vec());
    }
    let mut chosen = Vec::new();
    for name in names {
        let name = name.trim_end_matches('/');
        let folder = name.split('/').next().unwrap();
        ensure!(
            NAMES.contains(&folder) && stays_inside(name),
            "no {name}; there are {}",
            NAMES.join(", ")
        );
        chosen.push(name);
    }
    Ok(chosen)
}

enum Did {
    Same,
    New,
    Changed,
    Kept,
}

#[derive(Default)]
struct Count {
    /// By [`Did`].
    files: [usize; 4],
    seen: u64,
    moved: u64,
    shown: Option<Instant>,
}

/// Counts what happens to a folder's files, on a line that keeps changing in a terminal.
struct Tally<'a> {
    name: &'a str,
    files: usize,
    bytes: u64,
    start: Instant,
    live: bool,
    count: Mutex<Count>,
}

impl<'a> Tally<'a> {
    fn new(name: &'a str, files: usize, bytes: u64) -> Self {
        Self {
            name,
            files,
            bytes,
            start: Instant::now(),
            live: stderr().is_terminal(),
            count: Mutex::default(),
        }
    }

    fn add(&self, did: Did, size: u64) {
        let count = &mut *self.count.lock().unwrap();
        if matches!(did, Did::New | Did::Changed) {
            count.moved += size;
        }
        count.files[did as usize] += 1;
        count.seen += size;
        let due = |at: Instant| at.elapsed() > Duration::from_millis(200);
        if self.live && count.shown.is_none_or(due) {
            count.shown = Some(Instant::now());
            let [_, new, changed, _] = count.files;
            let moved = count.moved as f64 / 1e6;
            eprint!(
                "\r{}: {}%, {} of {} files, {new} new, {changed} changed, {moved:.1} MB, {:.1} MB/s\x1b[K",
                self.name,
                count.seen * 100 / self.bytes.max(1),
                count.files.iter().sum::<usize>(),
                self.files,
                moved / self.start.elapsed().as_secs_f64(),
            );
            let _ = stderr().flush();
        }
    }

    /// Prints `line` above the one that changes.
    fn say(&self, line: &str) {
        let _count = self.count.lock().unwrap();
        self.clear();
        println!("{line}");
    }

    fn clear(&self) {
        if self.live {
            eprint!("\r\x1b[K");
        }
    }

    fn done(&self, moved: &str) {
        let count = self.count.lock().unwrap();
        self.clear();
        let [same, new, changed, kept] = count.files;
        let kept = if kept > 0 {
            format!(", {kept} left as they are (--force replaces them)")
        } else {
            String::new()
        };
        let secs = self.start.elapsed().as_secs();
        println!(
            "{}: {new} new, {changed} changed, {same} the same{kept}; {:.1} MB {moved} in {}:{:02}",
            self.name,
            count.moved as f64 / 1e6,
            secs / 60,
            secs % 60
        );
    }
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
        let sizes = files.values().map(|f| f.metadata().map_or(0, |m| m.len()));
        let tally = Tally::new(name, files.len(), sizes.sum());
        each::<_, anyhow::Error>(files.iter().map(Ok), REQUESTS, |(path, file)| {
            let data = std::fs::read(file).with_context(|| file.display().to_string())?;
            let size = data.len() as u64;
            let there = held.get(path.as_str());
            if there.is_some_and(|h| h.size == size && h.md5 == md5(&data)) {
                tally.add(Did::Same, size);
                return Ok(());
            }
            store.put(&format!("{name}/{path}"), &data, FRESH)?;
            if there.is_some() {
                tally.say(&format!("{name}/{path} changed"));
            }
            tally.add(there.map_or(Did::New, |_| Did::Changed), size);
            Ok(())
        })?;
        tally.done("uploaded");
        let gone = held.keys().filter(|path| !files.contains_key(**path));
        let mut count = 0;
        for path in gone {
            count += 1;
            if delete {
                store.delete(&format!("{name}/{path}"))?;
                println!("{name}/{path} deleted");
            } else {
                println!("{name}/{path} is only in the bucket");
            }
        }
        match (count, delete) {
            (0, _) => {}
            (_, true) => println!("{name}: {count} deleted"),
            (_, false) => println!("{name}: {count} only in the bucket (--delete removes them)"),
        }
    }
    Ok(())
}

/// Downloads what isn't here. A file that differs is named, and with `force` replaced.
pub fn pull(store: &Store, root: &Path, names: &[String], force: bool) -> Result<()> {
    for name in chosen(names)? {
        let dir = root.join("assets").join(name);
        let held = store.list(&format!("{name}/"))?;
        let tally = Tally::new(name, held.len(), held.values().map(|h| h.size).sum());
        each::<_, anyhow::Error>(held.iter().map(Ok), REQUESTS, |(key, held)| {
            ensure!(stays_inside(key), "bad name {key:?}");
            let path = dir.join(&key[name.len() + 1..]);
            let mut did = Did::New;
            match std::fs::read(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e).with_context(|| path.display().to_string()),
                Ok(data) => {
                    if data.len() as u64 == held.size && md5(&data) == held.md5 {
                        tally.add(Did::Same, held.size);
                        return Ok(());
                    }
                    if !force {
                        tally.say(&format!("{} differs", path.display()));
                        tally.add(Did::Kept, held.size);
                        return Ok(());
                    }
                    did = Did::Changed;
                }
            }
            let data = store.get(key)?.with_context(|| format!("no {key}"))?;
            ensure!(md5(&data) == held.md5, "{key} came damaged");
            std::fs::create_dir_all(path.parent().unwrap())?;
            let new = path.with_added_extension("tmp");
            std::fs::write(&new, &data)?;
            std::fs::rename(new, path)?;
            tally.add(did, held.size);
            Ok(())
        })?;
        tally.done("downloaded");
    }
    Ok(())
}
