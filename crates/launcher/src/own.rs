//! The launcher's own updates. The one the player downloaded is never touched: newer ones go
//! into the game's folder, `launcher/ID/`, and the downloaded one starts the newest that is
//! known to work. A new one is first asked to check itself, then started under the eyes of the
//! one that fetched it, which goes on if it doesn't open its window.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::Problem;
use crate::install::{Home, ended, install_name, matches, remove_dir, write};
use crate::manifest::{Manifest, hash_name, platform, stays_inside};
use crate::net::{Progress, Source};

/// Failed starts in a row after which a launcher is left alone.
const TRIES: u32 = 2;
/// How long a new launcher has to check itself, and to open its window.
const PATIENCE: Duration = Duration::from_secs(30);

/// A launcher in the game's folder. The newest is first.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Own {
    id: String,
    program: String,
    /// Starts since it last opened its window.
    tries: u32,
    /// Whether it ever opened its window.
    proven: bool,
}

impl Home {
    fn list(&self) -> std::io::Result<Vec<Own>> {
        match fs::read(self.root.join("launcher/list")) {
            Ok(data) => {
                let mut list: Vec<Own> = serde_json::from_slice(&data).unwrap_or_default();
                list.retain(|own| hash_name(&own.id, 16) && stays_inside(&own.program));
                Ok(list)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn keep_list(&self, list: &[Own]) -> Result<(), Problem> {
        let list = serde_json::to_vec(list).unwrap();
        write(&self.root.join("launcher/list"), &list)
    }

    fn own_dir(&self, id: &str) -> PathBuf {
        self.root.join("launcher").join(id)
    }

    /// Whether `own` is the program running.
    fn is_me(&self, own: &Own) -> bool {
        let program = self.own_dir(&own.id).join(&own.program);
        let me = std::env::current_exe().and_then(|p| p.canonicalize());
        matches!((me, program.canonicalize()), (Ok(a), Ok(b)) if a == b)
    }

    /// The launcher to run instead of this one, counted as a try.
    pub fn newer(&self) -> Option<PathBuf> {
        let mut list = self.list().ok()?;
        for i in 0..list.len() {
            if self.is_me(&list[i]) {
                return None;
            }
            let program = self.own_dir(&list[i].id).join(&list[i].program);
            if list[i].proven && list[i].tries < TRIES && program.is_file() {
                list[i].tries += 1;
                self.keep_list(&list).ok()?;
                return Some(program);
            }
        }
        None
    }

    /// This launcher has opened its window.
    pub fn alive(&self) -> bool {
        let Ok(mut list) = self.list() else {
            return false;
        };
        if let Some(me) = list.iter_mut().find(|own| self.is_me(own))
            && (me.tries > 0 || !me.proven)
        {
            me.tries = 0;
            me.proven = true;
            if let Err(e) = self.keep_list(&list) {
                eprintln!("launcher list: {e:?}");
                return false;
            }
        }
        true
    }

    /// Fetches the manifest's launcher when this one is another, and has it check itself.
    /// Returns its ID when it is ready to take over.
    pub fn update_launcher(
        &self,
        source: &Source,
        manifest: &Manifest,
        progress: &Progress,
    ) -> Result<Option<String>, Problem> {
        let Some(files) = manifest.launcher.get(&platform()) else {
            return Ok(None);
        };
        let program = files.iter().find(|f| f.exec).ok_or(Problem::Refused)?;
        let me = std::env::current_exe()?;
        if manifest.version < self.state().seen || matches(&me, program) {
            return Ok(None);
        }
        let id = blake3::hash(&serde_json::to_vec(files).unwrap()).to_hex()[..16].to_string();
        let mut list = self.list()?;
        let mut new = match list.iter().position(|own| own.id == id) {
            Some(i) => Own {
                program: program.path.clone(),
                ..list.remove(i)
            },
            None => Own {
                id: id.clone(),
                program: program.path.clone(),
                tries: 0,
                proven: false,
            },
        };
        if new.tries >= TRIES {
            return Ok(None);
        }
        // Only the last one that works stays beside it.
        list.retain(|own| own.proven && own.tries < TRIES);
        list.truncate(1);
        let folder = self.root.join("launcher");
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !hash_name(install_name(name), 16) {
                continue;
            }
            let kept = list.iter().map(|own| &own.id).chain([&id]);
            if !me.starts_with(entry.path())
                && entry.path().is_dir()
                && !kept.into_iter().any(|id| name == id.as_str())
            {
                let _ = remove_dir(&entry.path());
            }
        }
        let dir = self.own_dir(&id);
        let path = dir.join(&program.path);
        if !files
            .iter()
            .all(|file| matches(&dir.join(&file.path), file))
        {
            self.assembled(source, &dir, &[("", files)], progress, |_| Ok(()))?;
        }
        new.tries += 1;
        list.insert(0, new);
        self.keep_list(&list)?;
        if !checks_itself(&path) {
            eprintln!("launcher {id} failed its own check");
            return Ok(None);
        }
        Ok(Some(id))
    }

    /// Starts the new launcher and waits for its window; says whether it opened. The folder's
    /// lock must be free for it.
    pub fn hand_over(&self, id: &str) -> bool {
        let find = || self.list().ok()?.into_iter().find(|own| own.id == id);
        let Some(own) = find() else { return false };
        let program = self.own_dir(id).join(&own.program);
        let args = std::env::args_os().skip(1);
        let Ok(mut child) = Command::new(program).args(args).spawn() else {
            return false;
        };
        let start = Instant::now();
        loop {
            let exited = match child.try_wait() {
                Ok(None) => false,
                Ok(Some(status)) if status.success() => true,
                _ => break,
            };
            if find().is_some_and(|own| own.proven && own.tries == 0) {
                return true;
            }
            if exited || start.elapsed() >= PATIENCE {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
        let Ok(mut list) = self.list() else {
            return false;
        };
        if let Some(own) = list.iter_mut().find(|own| own.id == id) {
            own.tries = TRIES;
            let _ = self.keep_list(&list);
        }
        eprintln!("launcher {id} did not open");
        false
    }
}

/// Runs the launcher with `--check`: it reads the manifest and draws its window unseen.
fn checks_itself(program: &std::path::Path) -> bool {
    let args = std::env::args_os().skip(1);
    let child = Command::new(program)
        .args(args)
        .arg("--check")
        .stdin(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    if let Ok(Some(status)) = ended(&mut child, PATIENCE) {
        return status.success();
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
