//! Tells the website what went wrong on the player's computer: it goes to the log.

use std::fmt::Display;
use std::sync::{Mutex, OnceLock};

/// Of one run: what fails in each frame is told once.
const MOST: usize = 10;
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The graphics card drawn with.
pub static GPU: OnceLock<String> = OnceLock::new();

pub fn tell(what: &str, why: impl Display) {
    let why = why.to_string();
    eprintln!("{what}: {why}");
    let mut told = TOLD.lock().unwrap();
    if told.len() < MOST && !told.contains(&why) {
        send(what, &why);
        told.push(why);
    }
}

#[cfg(all(target_arch = "wasm32", feature = "game"))]
fn send(what: &str, why: &str) {
    crate::browser::tell("fault", &format!("{what}\n{why}"));
}

#[cfg(all(target_arch = "wasm32", not(feature = "game")))]
fn send(_: &str, _: &str) {}

#[cfg(not(target_arch = "wasm32"))]
pub use native::*;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::sync::{OnceLock, mpsc};
    use std::time::{Duration, Instant};

    use crate::{Saved, online, support_dir};

    /// The website told; none for a scripted run that plays elsewhere than here.
    static WEB: OnceLock<String> = OnceLock::new();
    /// The launcher says itself that the game stopped, if it does before this (its `STARTS`).
    const STARTS: Duration = Duration::from_secs(10);

    pub(super) fn send(what: &str, why: &str) {
        let (what, why) = (what.to_string(), why.to_string());
        std::thread::spawn(move || post(&what, &why));
    }

    fn system() -> String {
        let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
        let gpu = super::GPU.get().map_or("", String::as_str);
        format!("{os} {arch} {gpu}").trim_end().to_string()
    }

    fn post(what: &str, why: &str) -> bool {
        let Some(web) = WEB.get() else { return false };
        // The player's folder has their name.
        let home = std::env::home_dir().map(|dir| dir.display().to_string());
        let why = match home.filter(|dir| dir.len() > 1) {
            Some(dir) => why.replace(&dir, "~"),
            None => why.to_string(),
        };
        let form = [
            ("from", "game"),
            ("what", what),
            ("why", &why.chars().take(4000).collect::<String>()),
            ("build", &net::build().to_string()),
            ("system", &system()),
            ("session", &Saved::load().session.unwrap_or_default()),
        ];
        online::post(web, "fault", &form).is_ok()
    }

    /// From now on `web` is told.
    pub fn to(web: &str) {
        let _ = WEB.set(web.into());
    }

    /// Keeps why the game broke down in `crash.txt`, for a player to send: it may have no
    /// console, and no connection.
    pub fn note_crash(why: &str) {
        if let Some(dir) = support_dir() {
            let _ = std::fs::create_dir_all(&dir);
            let (system, build) = (system(), net::build());
            let text = format!("{system}, build {build}\n{why}\n");
            let _ = std::fs::write(dir.join("crash.txt"), text);
        }
    }

    /// Tells of the last run's end, if it couldn't itself. Away from `crash.txt`, which this run
    /// may write meanwhile.
    pub fn tell_last() {
        let Some(dir) = support_dir() else { return };
        let _ = std::fs::rename(dir.join("crash.txt"), dir.join("crash-last.txt"));
        std::thread::spawn(|| tell_crash("crash-last.txt"));
    }

    fn tell_crash(name: &str) {
        let Some(dir) = support_dir() else { return };
        let file = dir.join(name);
        if let Ok(why) = std::fs::read_to_string(&file)
            && post(if no_gpu(&why) { "no_gpu" } else { "crashed" }, &why)
        {
            let _ = std::fs::rename(&file, dir.join("crash-sent.txt"));
        }
    }

    fn no_gpu(why: &str) -> bool {
        why.contains("no GPU")
    }

    /// The game broke down, as `crash.txt` says: tells the website and the player, and ends it.
    pub fn end(since: Instant) -> ! {
        let why = support_dir().and_then(|dir| std::fs::read_to_string(dir.join("crash.txt")).ok());
        let no_gpu = why.is_some_and(|why| no_gpu(&why));
        let (done, wait) = mpsc::channel();
        std::thread::spawn(move || {
            tell_crash("crash.txt");
            let _ = done.send(());
        });
        let _ = wait.recv_timeout(Duration::from_secs(5));
        if since.elapsed() > STARTS || std::env::var_os(data::LAUNCHED).is_none() {
            let key = if no_gpu { "game_no_gpu" } else { "game_stopped" };
            alert(data::text(key));
        }
        std::process::exit(if no_gpu { data::NO_GPU } else { 1 })
    }

    #[cfg(target_os = "macos")]
    fn alert(line: &str) {
        let script = "on run argv\ndisplay alert (item 1 of argv) message (item 2 of argv) \
                      as critical\nend run";
        let mut show = std::process::Command::new("osascript");
        let _ = show.args(["-e", script, data::APP_NAME, line]).spawn();
    }

    #[cfg(windows)]
    fn alert(line: &str) {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(
                owner: *const std::ffi::c_void,
                text: *const u16,
                title: *const u16,
                kind: u32,
            ) -> i32;
        }
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(line), wide(data::APP_NAME));
        const ICON_ERROR: u32 = 0x10;
        // SAFETY: both end with a zero and outlive the call.
        unsafe { MessageBoxW(std::ptr::null(), text.as_ptr(), title.as_ptr(), ICON_ERROR) };
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    fn alert(_: &str) {}
}
#[cfg(not(target_arch = "wasm32"))]
use native::send;
