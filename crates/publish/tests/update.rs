//! Publishes to a folder, serves it, and installs from it, with everything that can go wrong.
#![cfg(unix)]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ed25519_dalek::SigningKey;
use launcher::Problem;
use launcher::install::{Home, Recovery};
use launcher::manifest::{Manifest, platform};
use launcher::net::{Progress, Source};
use publish::release::{Release, live, prune, release, rollback};
use publish::store::Store;

/// What the server does wrong, and what it sent.
#[derive(Default)]
struct Line {
    down: AtomicBool,
    /// Parts break off after this many bytes; 0 is never.
    breaks: AtomicUsize,
    /// Parts whose names have this in them come damaged.
    damages: Mutex<Option<String>>,
    sent: AtomicU64,
    requests: AtomicU64,
    ranges: AtomicU64,
}

struct Site {
    dir: PathBuf,
    store: Store,
    key: SigningKey,
    line: Arc<Line>,
    home: Home,
    source: Source,
}

fn noise(seed: u8, size: usize) -> Vec<u8> {
    let mut out = vec![0; size];
    blake3::Hasher::new()
        .update(&[seed])
        .finalize_xof()
        .fill(&mut out);
    out
}

fn serve(root: PathBuf, line: Arc<Line>) -> String {
    let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
    let url = format!("http://{}", server.server_addr().to_ip().unwrap());
    for _ in 0..8 {
        let (server, line, root) = (server.clone(), line.clone(), root.clone());
        std::thread::spawn(move || {
            while let Ok(request) = server.recv() {
                let path = request.url().split('?').next().unwrap()[1..].to_string();
                let status = |code| tiny_http::Response::empty(code).boxed();
                line.requests.fetch_add(1, Relaxed);
                if line.down.load(Relaxed) {
                    let _ = request.respond(status(503));
                    continue;
                }
                let Ok(mut data) = fs::read(root.join(&path)) else {
                    let _ = request.respond(status(404));
                    continue;
                };
                let part = path.starts_with("parts/");
                if let Some(name) = &*line.damages.lock().unwrap()
                    && part
                    && path.contains(name.as_str())
                {
                    let middle = data.len() / 2;
                    data[middle] ^= 1;
                }
                let from = request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Range"))
                    .and_then(|h| h.value.as_str()[6..].trim_end_matches('-').parse().ok());
                let rest = data.split_off(from.unwrap_or(0));
                let whole = rest.len();
                let breaks = line.breaks.load(Relaxed);
                let sent = if part && breaks > 0 {
                    whole.min(breaks)
                } else {
                    whole
                };
                line.sent.fetch_add(sent as u64, Relaxed);
                line.ranges.fetch_add(from.is_some() as u64, Relaxed);
                let body = std::io::Cursor::new(rest).take(sent as u64);
                let code = if from.is_some() { 206 } else { 200 };
                // Claims the whole length, so a break shows as one.
                let _ = request.respond(tiny_http::Response::new(
                    code.into(),
                    vec![],
                    body,
                    Some(whole),
                    None,
                ));
            }
        });
    }
    url
}

impl Site {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("fetih-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (bucket, key) = (dir.join("bucket"), SigningKey::from_bytes(&[3; 32]));
        let line = Arc::new(Line::default());
        let url = serve(bucket.clone(), line.clone());
        let mut source = Source::new(&url, vec![key.verifying_key()]);
        source.patience = Duration::from_millis(1);
        let site = Self {
            store: Store::Folder(bucket),
            home: Home {
                root: dir.join("home"),
            },
            source,
            key,
            line,
            dir,
        };
        fs::create_dir_all(&site.home.root).unwrap();
        for (i, (file, size)) in [
            ("textures.bc7", 40 << 20),
            ("ui.bc7", 9 << 20),
            ("roles.bc7", 3 << 20),
            ("files.bin", 12 << 20),
            ("index.txt", 90_000),
            ("files/art/orb.png", 5_000),
        ]
        .into_iter()
        .enumerate()
        {
            site.pack(file, &noise(i as u8, size));
        }
        site.game("exec sleep 5");
        site
    }

    fn pack(&self, file: &str, data: &[u8]) {
        let path = self.dir.join("pack").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    /// The game is a script.
    fn game(&self, does: &str) {
        fs::create_dir_all(self.dir.join("client")).unwrap();
        let script = format!("#!/bin/sh\necho \"$@\" > ran\n{does}\n");
        fs::write(self.dir.join("client/client"), script).unwrap();
    }

    fn publish(&self) -> Manifest {
        let what = Release {
            pack: Some(self.dir.join("pack")),
            client: vec![(platform(), self.dir.join("client"))],
            args: Some(vec!["--server".into(), "play".into()]),
            level: 1,
            ..Default::default()
        };
        release(&self.store, &self.key, &what).unwrap().0
    }

    /// Updates as the launcher does, and says how much was downloaded.
    fn update(&self) -> Result<u64, Problem> {
        let before = self.line.sent.load(Relaxed);
        let (sealed, manifest) = self.source.manifest()?;
        self.home
            .update(&self.source, &sealed, &manifest, &Progress::default())?;
        Ok(self.line.sent.load(Relaxed) - before)
    }

    /// The version played, checked to the last byte against what `pack` holds.
    fn check(&self, version: u64, pack: &Path) {
        assert_eq!(self.home.playable(), Some(version));
        let installed = self.home.root.join(format!("versions/{version}/pack"));
        for (file, path) in publish::store::walk(pack).unwrap() {
            let whole = fs::read(path).unwrap();
            let here = match fs::read_to_string(installed.join(format!("{file}.parts"))) {
                Ok(list) => {
                    let mut lines = list.lines();
                    let folder = installed.join(lines.next().unwrap());
                    let parts = lines.map(|l| fs::read(folder.join(l.split_once(' ').unwrap().0)));
                    parts.collect::<Result<Vec<_>, _>>().unwrap().concat()
                }
                Err(_) => fs::read(installed.join(&file)).unwrap(),
            };
            assert!(whole == here, "{file}");
        }
    }

    fn parts(&self) -> usize {
        let parts = publish::store::walk(&self.home.root.join("parts"));
        parts.unwrap().len()
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn installs_then_downloads_only_what_changed() {
    let site = Site::new("install");
    assert_eq!(site.publish().version, 1);
    let first = site.update().unwrap();
    site.check(1, &site.dir.join("pack"));
    assert_eq!(
        site.update().unwrap(),
        fs::metadata(site.dir.join("bucket/manifest"))
            .unwrap()
            .len()
    );

    // The game starts with its pack, and its program may run.
    let mut game = site.home.play().unwrap();
    let pack = site.home.root.join("versions/1/pack");
    let told = format!("--pack {} --server play\n", pack.display());
    let mut ran = String::new();
    for _ in 0..200 {
        ran = fs::read_to_string(site.home.root.join("versions/1/ran")).unwrap_or_default();
        if ran == told {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(ran, told);
    game.kill().unwrap();
    game.wait().unwrap();
    site.home.proven().unwrap();

    // One texture of 90 KB is repainted, and a file is taken out.
    let mut textures = noise(0, 40 << 20);
    textures[20 << 20..][..90_000].fill(1);
    site.pack("textures.bc7", &textures);
    fs::remove_file(site.dir.join("pack/files/art/orb.png")).unwrap();
    site.publish();
    let small = site.update().unwrap();
    println!("{first} bytes to install, {small} to update");
    assert!(first > 60 << 20 && small < 16 << 20, "{first} {small}");
    site.check(2, &site.dir.join("pack"));
    assert!(
        !site
            .home
            .root
            .join("versions/2/pack/files/art/orb.png")
            .exists()
    );

    // Once it has run, the version before goes, and its parts, at the next update.
    assert!(site.home.root.join("versions/1").exists());
    site.home.proven().unwrap();
    let before = site.parts();
    let (_, manifest) = site.source.manifest().unwrap();
    fs::write(site.home.root.join("versions/notes.txt"), "mine").unwrap();
    site.home.clean(&manifest).unwrap();
    assert!(!site.home.root.join("versions/1").exists());
    assert!(site.home.root.join("versions/notes.txt").exists());
    assert!(site.parts() < before);
    site.check(2, &site.dir.join("pack"));
}

#[test]
fn a_broken_download_goes_on_where_it_was() {
    let site = Site::new("broken");
    site.publish();
    // Each part breaks off every 700 KB, and is still finished.
    site.line.breaks.store(700_000, Relaxed);
    let sent = site.update().unwrap();
    assert!(site.line.ranges.load(Relaxed) > 20);
    site.check(1, &site.dir.join("pack"));
    let whole = fs::metadata(site.dir.join("bucket/manifest"))
        .unwrap()
        .len()
        + site
            .source
            .manifest()
            .unwrap()
            .1
            .files()
            .flat_map(|f| &f.parts)
            .map(|p| u64::from(p.2))
            .sum::<u64>();
    assert_eq!(sent, whole, "nothing came twice");
}

#[test]
fn a_lost_network_leaves_the_last_version_and_what_came() {
    let site = Site::new("offline");
    site.publish();
    site.update().unwrap();
    site.home.proven().unwrap();
    let old = site.dir.join("old");
    fs::rename(site.dir.join("pack"), &old).unwrap();
    for (file, seed) in [
        ("textures.bc7", 20),
        ("ui.bc7", 21),
        ("roles.bc7", 22),
        ("files.bin", 23),
    ] {
        site.pack(file, &noise(seed, 20 << 20));
    }
    site.publish();
    let (sealed, manifest) = site.source.manifest().unwrap();

    // The network goes when a part of it is here.
    let progress = Progress::default();
    let before = site.parts();
    std::thread::scope(|s| {
        s.spawn(|| {
            while site.parts() < before + 3 {
                std::thread::sleep(Duration::from_millis(1));
            }
            site.line.down.store(true, Relaxed);
        });
        let update = site
            .home
            .update(&site.source, &sealed, &manifest, &progress);
        assert_eq!(update, Err(Problem::Offline));
    });
    let came = site.parts() - before;
    assert!(came >= 3);
    assert_eq!(site.source.manifest().unwrap_err(), Problem::Offline);
    site.check(1, &old);

    // Back again, only the rest comes.
    site.line.down.store(false, Relaxed);
    let requests = site.line.requests.load(Relaxed);
    site.update().unwrap();
    let asked = site.line.requests.load(Relaxed) - requests - 1;
    let new = site.parts() - before;
    assert_eq!(asked as usize, new - came);
    site.check(2, &site.dir.join("pack"));
}

#[test]
fn damaged_downloads_and_files_never_get_in() {
    let site = Site::new("damaged");
    let manifest = site.publish();
    let textures = manifest
        .pack
        .iter()
        .find(|f| f.path == "textures.bc7")
        .unwrap();
    let part = textures.parts[2].clone();
    *site.line.damages.lock().unwrap() = Some(part.0.clone());
    assert_eq!(site.update(), Err(Problem::Damaged));
    assert_eq!(site.home.playable(), None);
    assert!(!site.home.root.join(part.key()).exists());
    *site.line.damages.lock().unwrap() = None;
    site.update().unwrap();
    site.home.proven().unwrap();
    let progress = Progress::default();
    assert!(!site.home.repair(&site.source, &progress).unwrap());

    // A part and a file of it are damaged here, at their right sizes.
    let mut data = fs::read(site.home.root.join(part.key())).unwrap();
    data[100] ^= 1;
    fs::write(site.home.root.join(part.key()), &data).unwrap();
    // Without a network it all stays as it is.
    site.line.down.store(true, Relaxed);
    assert_eq!(
        site.home.repair(&site.source, &progress),
        Err(Problem::Offline)
    );
    assert_eq!(site.home.playable(), Some(1));
    site.line.down.store(false, Relaxed);
    let index = site.home.root.join("versions/1/pack/index.txt");
    fs::write(&index, noise(99, 90_000)).unwrap();
    let before = site.line.sent.load(Relaxed);
    assert!(site.home.repair(&site.source, &progress).unwrap());
    assert_eq!(site.line.sent.load(Relaxed) - before, u64::from(part.2));
    site.check(1, &site.dir.join("pack"));

    // A file removed is put back at the next start.
    fs::remove_file(&index).unwrap();
    assert_eq!(site.home.playable(), None);
    site.update().unwrap();
    site.check(1, &site.dir.join("pack"));
}

#[test]
fn only_our_own_and_newer_manifests_are_taken() {
    let site = Site::new("signed");
    site.publish();
    let bucket = site.dir.join("bucket");
    let first = fs::read(bucket.join("manifest")).unwrap();
    site.update().unwrap();
    site.game("exit 0");
    let second = site.publish();
    fs::write(
        bucket.join("manifest"),
        second.seal(&SigningKey::from_bytes(&[4; 32])),
    )
    .unwrap();
    assert_eq!(site.update(), Err(Problem::Refused));
    site.check(1, &site.dir.join("pack"));
    fs::write(bucket.join("manifest"), second.seal(&site.key)).unwrap();
    site.update().unwrap();
    // An old one signed by us, played back by another.
    fs::write(bucket.join("manifest"), first).unwrap();
    site.update().unwrap();
    assert_eq!(site.home.playable(), Some(2));
    // Nor to repair a version whose own manifest is lost.
    fs::remove_file(site.home.root.join("versions/2/manifest")).unwrap();
    let repaired = site.home.repair(&site.source, &Progress::default());
    assert_eq!(repaired, Err(Problem::Refused));
}

#[test]
fn a_version_that_does_not_run_is_taken_back() {
    let site = Site::new("rollback");
    site.publish();
    site.update().unwrap();
    site.home.proven().unwrap();
    site.game("exit 3");
    site.publish();
    site.update().unwrap();
    assert_eq!(site.home.state().current, Some(2));
    assert!(!site.home.play().unwrap().wait().unwrap().success());
    let progress = Progress::default();
    let recovery = site.home.recover(&site.source, &progress).unwrap();
    assert_eq!(recovery, Recovery::RolledBack);
    site.check(1, &site.dir.join("pack"));
    // It isn't taken again, but what is published after it is.
    site.update().unwrap();
    assert_eq!(site.home.playable(), Some(1));

    // The publisher goes back to the first one: under a new number, with nothing to download.
    let bucket = |m: &Manifest| (m.pack.clone(), m.client.clone());
    let again = rollback(&site.store, &site.key, 1).unwrap();
    assert_eq!(again.version, 3);
    let sent = site.update().unwrap();
    assert!(sent < 20_000, "{sent}");
    site.check(3, &site.dir.join("pack"));
    let first = fs::read(site.dir.join("bucket/versions/000001")).unwrap();
    let first = Manifest::open(&first, &[site.key.verifying_key()]).unwrap();
    assert_eq!(bucket(&first), bucket(&again));

    // One that ran before isn't taken back when it stops later.
    site.home.proven().unwrap();
    assert_eq!(
        site.home.recover(&site.source, &progress).unwrap(),
        Recovery::Nothing
    );
}

#[test]
fn a_running_game_keeps_its_files_and_there_is_one_launcher() {
    let site = Site::new("running");
    site.publish();
    site.update().unwrap();
    let lock = site.home.lock().unwrap();
    assert_eq!(site.home.lock().unwrap_err(), Problem::Busy);
    drop(lock);
    site.home.lock().unwrap();

    // What `tq::Vfs` holds while a game plays.
    let playing = fs::File::open(site.home.root.join("versions/1/pack/lock")).unwrap();
    playing.lock_shared().unwrap();
    let progress = Progress::default();
    assert_eq!(
        site.home.repair(&site.source, &progress),
        Err(Problem::Running)
    );
    let old = site.dir.join("old");
    fs::rename(site.dir.join("pack"), &old).unwrap();
    for (file, seed) in [
        ("textures.bc7", 30),
        ("ui.bc7", 31),
        ("roles.bc7", 32),
        ("files.bin", 33),
    ] {
        site.pack(file, &noise(seed, 5 << 20));
    }
    site.publish();
    site.update().unwrap();
    site.home.proven().unwrap();
    let (_, manifest) = site.source.manifest().unwrap();
    site.home.clean(&manifest).unwrap();
    assert!(site.home.root.join("versions/1").exists());
    let parts = site.parts();
    drop(playing);
    site.home.clean(&manifest).unwrap();
    assert!(!site.home.root.join("versions/1").exists());
    assert!(site.parts() < parts);
    site.check(2, &site.dir.join("pack"));
}

#[test]
fn a_new_launcher_that_fails_is_left_alone() {
    let site = Site::new("own");
    site.publish();
    let try_launcher = |script: &str| {
        let dir = site.dir.join("launcher");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("launcher"), format!("#!/bin/sh\n{script}\n")).unwrap();
        let what = Release {
            launcher: vec![(platform(), dir)],
            level: 1,
            ..Default::default()
        };
        release(&site.store, &site.key, &what).unwrap();
        let (_, manifest) = site.source.manifest().unwrap();
        site.home
            .update_launcher(&site.source, &manifest, &Progress::default())
            .unwrap()
    };
    let list = site.home.root.join("launcher/list");
    // One that opens its window, as `Home::alive` writes it.
    let opens = format!(
        "case \"$*\" in *--check) exit 0;; esac\n\
         sed 's/\"tries\":[0-9]*,\"proven\":false/\"tries\":0,\"proven\":true/' '{0}' > '{0}.x' && mv '{0}.x' '{0}'\n\
         sleep 1 # good",
        list.display()
    );

    // Fails its own check, twice, and isn't asked again.
    assert_eq!(try_launcher("exit 1"), None);
    assert_eq!(try_launcher("exit 1"), None);
    let checked = fs::read(&list).unwrap();
    assert_eq!(try_launcher("exit 1"), None);
    assert_eq!(fs::read(&list).unwrap(), checked);
    assert_eq!(site.home.newer(), None);

    // A good one takes over, and is the one started from then on.
    let good = try_launcher(&opens).unwrap();
    assert!(site.home.hand_over(&good));
    let program = site.home.newer().unwrap();
    assert!(program.starts_with(site.home.root.join("launcher").join(&good)));

    // The next passes its check but never opens a window: the good one stays.
    let bad = try_launcher("case \"$*\" in *--check) exit 0;; esac\nexit 1").unwrap();
    assert!(!site.home.hand_over(&bad));
    assert_eq!(site.home.newer(), Some(program.clone()));
    // And if the good one stops opening too, the one downloaded by the player goes on.
    assert_eq!(site.home.newer(), None);
}

#[test]
fn old_versions_go_and_their_parts_with_them() {
    let site = Site::new("prune");
    for seed in 40..44 {
        site.pack("roles.bc7", &noise(seed, 3 << 20));
        site.publish();
    }
    let names = |prune: Vec<String>| prune.iter().filter(|n| n.starts_with("versions/")).count();
    let run = |keep, days, delete| prune(&site.store, &site.key, keep, days, delete).unwrap();
    // All were published just now.
    assert!(run(1, 1, true).is_empty());
    std::thread::sleep(Duration::from_millis(1100));
    let gone = run(2, 0, false);
    assert!(site.dir.join("bucket").join(&gone[0]).exists());
    // Their last seconds may fall together: the one published now and the one before stay.
    assert!(names(run(2, 0, true)) >= 1);
    assert_eq!(live(&site.store, &site.key).unwrap().unwrap().version, 4);
    assert!(rollback(&site.store, &site.key, 1).is_err());
    site.update().unwrap();
    site.check(4, &site.dir.join("pack"));
    rollback(&site.store, &site.key, 3).unwrap();
    site.update().unwrap();
    assert_eq!(site.home.playable(), Some(5));
}
