//! The installed game, all in one folder of its own:
//!
//! ```text
//! lock          held by the launcher that runs
//! state         which version is played (`State`)
//! parts/ab/…    every file's parts, unpacked; versions share them
//! versions/12/  manifest, client/, pack/, and lock, held by a game that plays it
//! launcher/     newer launchers than the one the player downloaded (`own.rs`)
//! ```
//!
//! A version is put together beside the one played and takes its name whole; then `state` names
//! it. Whatever stops an update before that leaves the last version as it was.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::Problem;
use crate::manifest::{FORMAT, File, Manifest, Part, hash_name, platform};
use crate::net::{Progress, Source, is};

const DOWNLOADS: usize = 6;
/// Room an update leaves on the disk.
const SPARE: u64 = 256 << 20;
static TMP: AtomicU64 = AtomicU64::new(0);

pub struct Home {
    pub root: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The version played.
    pub current: Option<u64>,
    /// The last one that ran, kept until the current one has.
    pub previous: Option<u64>,
    /// Whether the current version has run.
    pub proven: bool,
    /// A version that didn't run: not taken again.
    pub bad: Option<u64>,
    /// The latest version published; an older manifest is a replayed one.
    pub seen: u64,
}

/// What was done about a game that stopped as it started.
#[derive(Debug, PartialEq)]
pub enum Recovery {
    Repaired,
    RolledBack,
    /// Its files are right and there is no version before it.
    Nothing,
}

/// The files a version needs here, by the folder they go in.
fn wanted(manifest: &Manifest) -> Result<[(&'static str, &[File]); 2], Problem> {
    let client = manifest.client.get(&platform());
    match client {
        Some(client) if manifest.format <= FORMAT => {
            Ok([("client", client), ("pack", &manifest.pack)])
        }
        _ => Err(Problem::Unsupported),
    }
}

fn copy_bytes(folders: &[(&str, &[File])]) -> u64 {
    folders
        .iter()
        .flat_map(|(_, files)| *files)
        .filter(|f| !f.split)
        .map(File::size)
        .sum()
}

/// Every part of the files, once.
pub(crate) fn parts<'a>(files: impl IntoIterator<Item = &'a File>) -> Vec<Part> {
    let mut seen = HashSet::new();
    let parts = files.into_iter().flat_map(|f| &f.parts);
    parts.filter(|p| seen.insert(&p.0)).cloned().collect()
}

/// Writes a file whole, or leaves the one there.
pub(crate) fn write(path: &Path, data: &[u8]) -> Result<(), Problem> {
    write_file(path, data, false)
}

/// Like [`write`], flushed to disk before taking the file's name.
pub(crate) fn write_synced(path: &Path, data: &[u8]) -> Result<(), Problem> {
    write_file(path, data, true)
}

fn write_file(path: &Path, data: &[u8], sync: bool) -> Result<(), Problem> {
    fs::create_dir_all(path.parent().unwrap())?;
    let mut name = OsString::from(path.file_name().unwrap());
    name.push(format!(
        ".{}.{}.tmp",
        std::process::id(),
        TMP.fetch_add(1, Relaxed)
    ));
    let new = path.with_file_name(name);
    let written = fs::File::create(&new).and_then(|mut f| {
        f.write_all(data)?;
        if sync { f.sync_all() } else { Ok(()) }
    });
    if let Err(e) = written.and_then(|()| rename(&new, path)) {
        let _ = fs::remove_file(&new);
        return Err(e.into());
    }
    Ok(())
}

/// On Windows a virus scanner may hold what was just written for a moment.
pub(crate) fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(e) if cfg!(windows) && e.kind() == ErrorKind::PermissionDenied && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

pub(crate) fn remove_dir(dir: &Path) -> std::io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Does `work` for each item on `threads` threads; the first failure stops the rest.
pub fn each<T: Send, E: Send>(
    mut items: impl Iterator<Item = Result<T, E>> + Send,
    threads: usize,
    work: impl Fn(T) -> Result<(), E> + Sync,
) -> Result<(), E> {
    if threads <= 1 {
        return items.try_for_each(|item| item.and_then(&work));
    }
    let items = Mutex::new(Some(items));
    std::thread::scope(|s| {
        let one = || {
            loop {
                // Dropped at a failure, which ends the others' loops.
                let next = items.lock().unwrap().as_mut().and_then(Iterator::next);
                let Some(item) = next else { return Ok(()) };
                if let Err(e) = item.and_then(&work) {
                    *items.lock().unwrap() = None;
                    return Err(e);
                }
            }
        };
        let threads: Vec<_> = (0..threads).map(|_| s.spawn(one)).collect();
        let done: Vec<Result<(), E>> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        done.into_iter().collect()
    })
}

/// How the program ended, if it did within `time`.
pub fn ended(child: &mut Child, time: Duration) -> std::io::Result<Option<ExitStatus>> {
    let start = Instant::now();
    while start.elapsed() < time {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(None)
}

pub(crate) fn install_name(name: &str) -> &str {
    name.strip_suffix(".old")
        .or_else(|| name.strip_suffix(".new"))
        .unwrap_or(name)
}

impl Home {
    /// The player's own, where no administrator is needed.
    pub fn default_root() -> Option<PathBuf> {
        let folder = if cfg!(target_os = "macos") {
            data::support_dir()?
        } else if let Some(local) = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            local.join(data::APP_NAME)
        } else {
            let share = std::env::var_os("XDG_DATA_HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute());
            share
                .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")))?
                .join(data::APP_NAME)
        };
        folder.is_absolute().then(|| folder.join("game"))
    }

    /// Takes the folder for this launcher; a second one gets `Busy`.
    pub fn lock(&self) -> Result<fs::File, Problem> {
        fs::create_dir_all(&self.root)?;
        let file = fs::File::create(self.root.join("lock"))?;
        file.try_lock().map_err(|error| match error {
            fs::TryLockError::WouldBlock => Problem::Busy,
            fs::TryLockError::Error(e) => e.into(),
        })?;
        Ok(file)
    }

    pub fn state(&self) -> State {
        fs::read(self.root.join("state"))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default()
    }

    fn keep(&self, state: &State) -> Result<(), Problem> {
        write_synced(
            &self.root.join("state"),
            &serde_json::to_vec(state).unwrap(),
        )
    }

    fn version(&self, version: u64) -> PathBuf {
        self.root.join("versions").join(version.to_string())
    }

    fn part(&self, part: &Part) -> PathBuf {
        self.root.join(part.key())
    }

    /// An installed version's manifest, as signed. Its signature was checked when it came.
    fn installed(&self, version: u64) -> Option<(Vec<u8>, Manifest)> {
        let sealed = fs::read(self.version(version).join("manifest")).ok()?;
        let body = &sealed[sealed.iter().position(|&b| b == b'\n')? + 1..];
        let manifest: Manifest = serde_json::from_slice(body).ok()?;
        if manifest.version != version {
            return None;
        }
        manifest.validate().ok()?;
        Some((sealed, manifest))
    }

    /// Whether the version's files and parts are all there, at their sizes.
    fn whole(&self, version: u64) -> bool {
        self.installed(version)
            .is_some_and(|(_, manifest)| self.intact(&manifest))
    }

    fn intact(&self, manifest: &Manifest) -> bool {
        let version = manifest.version;
        let Ok(folders) = wanted(manifest) else {
            return false;
        };
        if !self.version(version).join("pack/lock").is_file() {
            return false;
        }
        let is_size =
            |path: PathBuf, size| fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size);
        folders.iter().all(|(folder, files)| {
            let dir = self.version(version).join(folder);
            files.iter().all(|file| {
                let path = dir.join(&file.path);
                if !file.split {
                    return is_size(path, file.size());
                }
                // The reader prefers a whole file over the split index.
                !path.exists()
                    && fs::read_to_string(path.with_added_extension("parts"))
                        .is_ok_and(|list| list == self.part_list(&dir, file))
                    && file
                        .parts
                        .iter()
                        .all(|p| is_size(self.part(p), u64::from(p.1)))
            })
        })
    }

    /// The version to play now, if one is there whole.
    pub fn playable(&self) -> Option<u64> {
        self.state().current.filter(|&v| self.whole(v))
    }

    /// Whether a game is running from this version.
    fn played(&self, version: u64) -> Result<bool, Problem> {
        let lock = match fs::File::open(self.version(version).join("pack/lock")) {
            Ok(lock) => lock,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
        };
        match lock.try_lock() {
            Ok(()) => Ok(false),
            Err(fs::TryLockError::WouldBlock) => Ok(true),
            Err(fs::TryLockError::Error(e)) => Err(e.into()),
        }
    }

    /// Installs what the manifest names, unless it is there or was tried and didn't run.
    pub fn update(
        &self,
        source: &Source,
        sealed: &[u8],
        manifest: &Manifest,
        progress: &Progress,
    ) -> Result<(), Problem> {
        let mut state = self.state();
        if manifest.version < state.seen || state.bad == Some(manifest.version) {
            if self.playable().is_some() {
                return Ok(());
            }
            if manifest.version < state.seen {
                return Err(Problem::Refused);
            }
            return self.repair(source, progress).map(|_| ());
        }
        if state.current == Some(manifest.version)
            && fs::read(self.version(manifest.version).join("manifest"))
                .is_ok_and(|cached| cached == sealed)
            && self.intact(manifest)
        {
            return Ok(());
        }
        wanted(manifest)?;
        self.clean(manifest)?;
        self.install(source, sealed, manifest, progress)?;
        if state.current != Some(manifest.version) {
            if state.proven || state.previous.is_none() {
                state.previous = state.current;
            }
            state.current = Some(manifest.version);
            state.proven = false;
        }
        state.seen = state.seen.max(manifest.version);
        self.keep(&state)
    }

    /// Downloads the parts that are missing and puts the version together from them.
    fn install(
        &self,
        source: &Source,
        sealed: &[u8],
        manifest: &Manifest,
        progress: &Progress,
    ) -> Result<(), Problem> {
        let folders = wanted(manifest)?;
        if self.played(manifest.version)? {
            return Err(Problem::Running);
        }
        let dir = self.version(manifest.version);
        self.assembled(source, &dir, &folders, progress, |new| {
            write_synced(&new.join("manifest"), sealed)?;
            write(&new.join("pack/lock"), b"")
        })
    }

    /// Fills `dir` with the folders of files, from parts already here and from `source`.
    /// `finish` adds to it before it takes its name.
    pub(crate) fn assembled(
        &self,
        source: &Source,
        dir: &Path,
        folders: &[(&str, &[File])],
        progress: &Progress,
        finish: impl Fn(&Path) -> Result<(), Problem>,
    ) -> Result<(), Problem> {
        let (new, old) = (
            dir.with_added_extension("new"),
            dir.with_added_extension("old"),
        );
        let all = parts(folders.iter().flat_map(|(_, files)| *files));
        remove_dir(&new)?;
        self.fetch(source, &all, folders, progress)?;
        let made = folders
            .iter()
            .try_for_each(|(folder, files)| {
                self.assemble(&new.join(folder), files, source, progress)
            })
            .and_then(|()| finish(&new));
        if let Err(error) = made {
            let _ = remove_dir(&new);
            return Err(error);
        }
        remove_dir(&old)?;
        let replacing = dir.try_exists()?;
        if replacing {
            rename(dir, &old)?;
        }
        if let Err(error) = rename(&new, dir) {
            if replacing {
                let _ = rename(&old, dir);
            }
            let _ = remove_dir(&new);
            return Err(error.into());
        }
        let _ = remove_dir(&old);
        Ok(())
    }

    fn check_space(&self, need: u64) -> Result<(), Problem> {
        fs::create_dir_all(&self.root)?;
        if let Ok(free) = fs4::available_space(&self.root)
            && free < need
        {
            return Err(Problem::DiskFull(need - free));
        }
        Ok(())
    }

    /// Downloads those of the parts that aren't here.
    fn fetch(
        &self,
        source: &Source,
        parts: &[Part],
        folders: &[(&str, &[File])],
        progress: &Progress,
    ) -> Result<(), Problem> {
        let missing: Vec<Part> = parts
            .iter()
            .filter(|p| {
                !fs::metadata(self.part(p)).is_ok_and(|m| m.is_file() && m.len() == u64::from(p.1))
            })
            .cloned()
            .collect();
        let need =
            missing.iter().map(|p| u64::from(p.1)).sum::<u64>() + copy_bytes(folders) + SPARE;
        self.check_space(need)?;
        progress.begin(missing.iter().map(|p| u64::from(p.2)).sum());
        self.download(source, &missing, progress)
    }

    fn download(
        &self,
        source: &Source,
        parts: &[Part],
        progress: &Progress,
    ) -> Result<(), Problem> {
        if parts.is_empty() {
            return Ok(());
        }
        // Largest first so big parts don't trail at the end.
        let mut ordered: Vec<&Part> = parts.iter().collect();
        ordered.sort_unstable_by_key(|p| std::cmp::Reverse(p.2));
        let cancel = AtomicBool::new(false);
        let first = Mutex::new(None);
        let result = each(
            ordered.into_iter().map(Ok),
            DOWNLOADS.min(parts.len()),
            |part| {
                let done = source
                    .part_until(part, progress, &cancel)
                    .and_then(|data| write(&self.part(part), &data));
                if let Err(problem) = done {
                    if problem != Problem::Stopped {
                        first.lock().unwrap().get_or_insert(problem);
                        cancel.store(true, Relaxed);
                        return Err(Problem::Stopped);
                    }
                    return Err(problem);
                }
                Ok(())
            },
        );
        match result {
            Ok(()) => Ok(()),
            Err(problem) => Err(first.into_inner().unwrap().unwrap_or(problem)),
        }
    }

    fn part_list(&self, dir: &Path, file: &File) -> String {
        // From versions/12/pack, or wherever `dir` is in the folder.
        let up = dir.strip_prefix(&self.root).unwrap().components().count();
        let mut list = format!("{}parts\n", "../".repeat(up));
        for Part(name, size, _) in &file.parts {
            list += &format!("{}/{name} {size}\n", &name[..2]);
        }
        list
    }

    /// Writes the files into `dir` (a `.new` staging folder) from their parts; those that stay
    /// in them, as a list of them (`tq::vfs`).
    fn assemble(
        &self,
        dir: &Path,
        files: &[File],
        source: &Source,
        progress: &Progress,
    ) -> Result<(), Problem> {
        let threads = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .min(files.len());
        each(files.iter().map(Ok), threads, |file| {
            progress.stopped()?;
            let path = dir.join(&file.path);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            if file.split {
                let list = self.part_list(dir, file);
                fs::write(path.with_added_extension("parts"), list.as_bytes())?;
                return Ok(());
            }
            let mut out = fs::File::create(&path)?;
            for part in &file.parts {
                progress.stopped()?;
                let part_path = self.part(part);
                let data = match fs::read(&part_path) {
                    Ok(data) if is(part, &data) => data,
                    _ => {
                        progress.total.fetch_add(u64::from(part.2), Relaxed);
                        let data = source.part(part, progress)?;
                        write(&part_path, &data)?;
                        data
                    }
                };
                out.write_all(&data)?;
            }
            #[cfg(unix)]
            if file.exec {
                use std::os::unix::fs::PermissionsExt;
                out.set_permissions(fs::Permissions::from_mode(0o755))?;
            }
            Ok(())
        })
    }

    /// Checks every byte of the version played and makes what is wrong right. Says whether
    /// anything was.
    pub fn repair(&self, source: &Source, progress: &Progress) -> Result<bool, Problem> {
        let state = self.state();
        let installed = state
            .current
            .and_then(|v| Some((v, self.installed(v)?)))
            // Its own manifest is what broke: take it all from the source's.
            .map_or_else(
                || {
                    let (sealed, manifest) = source.manifest()?;
                    if manifest.version < state.seen || state.bad == Some(manifest.version) {
                        return Err(Problem::Refused);
                    }
                    Ok::<_, Problem>((manifest.version, (sealed, manifest)))
                },
                Ok,
            )?;
        let (version, (sealed, manifest)) = installed;
        if self.played(version)? {
            return Err(Problem::Running);
        }
        let folders = wanted(&manifest)?;
        let mut all = parts(folders.iter().flat_map(|(_, files)| *files));
        all.sort_unstable_by_key(|p| std::cmp::Reverse(p.1));
        progress.begin(all.iter().map(|p| u64::from(p.1)).sum());
        let damaged = Mutex::new(Vec::new());
        let cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
        each(
            all.iter().map(Ok::<_, Problem>),
            cpus.min(all.len()),
            |part| {
                progress.stopped()?;
                if !part_matches(&self.part(part), part) {
                    damaged.lock().unwrap().push(part.clone());
                }
                progress.done.fetch_add(u64::from(part.1), Relaxed);
                Ok(())
            },
        )?;
        let damaged = damaged.into_inner().unwrap();
        let whole_files = if damaged.is_empty() && state.current == Some(version) {
            let files: Vec<_> = folders
                .iter()
                .flat_map(|(folder, files)| {
                    let dir = self.version(version).join(folder);
                    files
                        .iter()
                        .filter(|file| !file.split)
                        .map(move |file| (dir.join(&file.path), file))
                })
                .collect();
            match each(
                files.iter().map(Ok),
                cpus.min(files.len()),
                |(path, file)| {
                    progress.stopped().map_err(Some)?;
                    matches(path, file).then_some(()).ok_or(None)
                },
            ) {
                Ok(()) => true,
                Err(None) => false,
                Err(Some(problem)) => return Err(problem),
            }
        } else {
            false
        };
        if whole_files && self.intact(&manifest) {
            return Ok(false);
        }
        let extra: u64 = damaged
            .iter()
            .map(|p| {
                let have = fs::metadata(self.part(p))
                    .ok()
                    .filter(|m| m.is_file())
                    .map_or(0, |m| m.len());
                u64::from(p.1).saturating_sub(have)
            })
            .sum();
        self.check_space(extra + copy_bytes(&folders) + SPARE)?;
        // Each takes the place of the damaged one, which stays if there is no network.
        progress.begin(damaged.iter().map(|p| u64::from(p.2)).sum());
        self.download(source, &damaged, progress)?;
        self.install(source, &sealed, &manifest, progress)?;
        if state.current != Some(version) {
            let seen = state.seen.max(version);
            self.keep(&State {
                current: Some(version),
                previous: state.previous.filter(|&v| v != version),
                proven: false,
                bad: state.bad,
                seen,
            })?;
        }
        Ok(true)
    }

    /// Starts the version played.
    pub fn play(&self) -> Result<Child, Problem> {
        let version = self.state().current.ok_or(Problem::Unsupported)?;
        let (_, manifest) = self.installed(version).ok_or(Problem::Damaged)?;
        let [(folder, client), (pack, _)] = wanted(&manifest)?;
        let dir = self.version(version);
        let program = client.iter().find(|f| f.exec).ok_or(Problem::Damaged)?;
        Ok(Command::new(dir.join(folder).join(&program.path))
            .arg("--pack")
            .arg(dir.join(pack))
            .args(&manifest.args)
            .env(data::LAUNCHED, "1")
            .current_dir(&dir)
            .spawn()?)
    }

    /// The version played has run, so the one before isn't needed.
    pub fn proven(&self) -> Result<(), Problem> {
        let mut state = self.state();
        if !state.proven {
            state.proven = true;
            state.previous = None;
            self.keep(&state)?;
        }
        Ok(())
    }

    /// The game stopped as it started: its files are made right, or if they are, the version
    /// before is played again.
    pub fn recover(&self, source: &Source, progress: &Progress) -> Result<Recovery, Problem> {
        if self.repair(source, progress)? {
            return Ok(Recovery::Repaired);
        }
        let mut state = self.state();
        match state.previous.filter(|&v| !state.proven && self.whole(v)) {
            Some(previous) => {
                state.bad = state.current;
                state.current = Some(previous);
                state.previous = None;
                state.proven = true;
                self.keep(&state)?;
                Ok(Recovery::RolledBack)
            }
            None => Ok(Recovery::Nothing),
        }
    }

    /// Removes versions and parts nothing names any more: not the version played, the one
    /// before it, `next`, nor one a game runs from. Touches only names this file writes.
    pub fn clean(&self, next: &Manifest) -> Result<(), Problem> {
        let state = self.state();
        if state.current.is_none() {
            // A missing or unreadable state file does not mean every version is obsolete.
            return Ok(());
        }
        let names = |dir: &Path| -> std::io::Result<Vec<String>> {
            let entries = fs::read_dir(dir)?;
            entries
                .map(|e| e.map(|entry| entry.file_name().to_string_lossy().into_owned()))
                .collect()
        };
        let mut kept = Vec::new();
        let versions = self.root.join("versions");
        let Ok(entries) = names(&versions) else {
            return Ok(());
        };
        for name in entries {
            let base = install_name(&name);
            let Ok(version) = base.parse::<u64>() else {
                continue;
            };
            if base != version.to_string() {
                continue;
            }
            let needed = [state.current, state.previous].contains(&Some(version));
            if name != base || !needed && !self.played(version).unwrap_or(true) {
                // One still in use on Windows goes another time.
                let _ = remove_dir(&versions.join(&name));
            } else if let Some((_, manifest)) = self.installed(version) {
                kept.push(manifest);
            } else {
                // A running game may still need any of the shared parts.
                return Ok(());
            }
        }
        let used: HashSet<&str> = kept
            .iter()
            .chain([next])
            .flat_map(Manifest::files)
            .flat_map(|f| f.parts.iter().map(|p| p.0.as_str()))
            .collect();
        let folder = self.root.join("parts");
        for ab in names(&folder)
            .unwrap_or_default()
            .iter()
            .filter(|n| hash_name(n, 2) && !folder.join(n).is_symlink())
        {
            for name in names(&folder.join(ab)).unwrap_or_default() {
                let (hash, tmp) = match name.strip_suffix(".tmp") {
                    Some(stem) => (stem.split('.').next().unwrap_or(stem), true),
                    None => (name.as_str(), false),
                };
                let ours = hash.starts_with(ab) && hash_name(hash, 64);
                if ours && (tmp || !used.contains(name.as_str())) {
                    let _ = fs::remove_file(folder.join(ab).join(name));
                }
            }
        }
        Ok(())
    }
}

/// Checks `part.1` bytes read from `reader` against `part.0` without allocating.
fn hash_part(reader: &mut impl Read, part: &Part, buf: &mut [u8; 64 << 10]) -> bool {
    let mut left = part.1 as usize;
    let mut hasher = blake3::Hasher::new();
    while left > 0 {
        let want = left.min(buf.len());
        match reader.read(&mut buf[..want]) {
            Ok(0) => return false,
            Ok(n) => {
                hasher.update(&buf[..n]);
                left -= n;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    hasher.finalize().to_hex().as_str() == part.0
}

fn part_matches(path: &Path, part: &Part) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    file.metadata()
        .is_ok_and(|m| m.is_file() && m.len() == u64::from(part.1))
        && hash_part(&mut file, part, &mut [0; 64 << 10])
}

/// Whether the file on disk is the one named.
pub fn matches(path: &Path, file: &File) -> bool {
    let Ok(mut handle) = fs::File::open(path) else {
        return false;
    };
    let Ok(meta) = handle.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() != file.size() {
        return false;
    }
    #[cfg(unix)]
    if file.exec {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 {
            return false;
        }
    }
    let mut buf = [0u8; 64 << 10];
    file.parts
        .iter()
        .all(|part| hash_part(&mut handle, part, &mut buf))
}
