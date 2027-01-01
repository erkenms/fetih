//! `launcher`: updates the game and starts it. `--home DIR` keeps it in another folder,
//! `--lang en|tr` speaks a language for one run, `--check` only says whether this launcher
//! works, and `--shots DIR` draws the window as it can look.

// A window alone, with no console behind it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod window;

use std::collections::VecDeque;
use std::fs::File;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{
    ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle,
};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Window, WindowId};

use launcher::Problem;
use launcher::install::{Home, Recovery, ended};
use launcher::net::{Progress, Source};
use window::{Action, Art, SIZE, View};

/// A game that stops with an error before this didn't start.
const STARTS: Duration = Duration::from_secs(10);

const DOWNLOADS: &str = "https://fetihoyun.com/download";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Installation {
    Missing,
    Incomplete,
    Playable,
}

/// What the launcher is doing, or waits with.
#[derive(Debug, PartialEq)]
enum Stage {
    Checking,
    /// Fetching a newer launcher.
    Launcher,
    Updating,
    Repairing,
    Starting,
    /// May be played; with something to say, by its key in `text.toml`.
    Ready(&'static str),
    Failed(Problem, Installation),
}

struct Shared {
    home: Home,
    source: Source,
    progress: Progress,
    stage: Mutex<Stage>,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut root, mut check, mut shots) = (Home::default_root(), false, None);
    let mut lang = data::saved_lang();
    while let Some(flag) = args.next() {
        let mut value = || args.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--home" => root = Some(value()?.into()),
            "--lang" => {
                let code = value()?;
                lang = Some(
                    data::Lang::by_code(&code)
                        .with_context(|| format!("unknown language {code}"))?,
                );
            }
            "--shots" => shots = Some(PathBuf::from(value()?)),
            "--check" => check = true,
            // Finder's process number.
            other if other.starts_with("-psn") => {}
            other => bail!("unknown flag {other}"),
        }
    }
    if let Some(lang) = lang {
        data::set_lang(lang);
    }
    if !check && let Some(dir) = shots {
        return draw_all(&dir);
    }
    let source = Source::new(launcher::URL, launcher::manifest::keys(launcher::KEYS)?);
    if check {
        return works(&source);
    }
    let home = Home {
        root: std::path::absolute(root.context("no home folder")?)?,
    };
    if let Some(newer) = home.newer() {
        become_program(&newer);
    }

    let event_loop = EventLoop::<Told>::with_user_event().build()?;
    let shared = Arc::new(Shared {
        home,
        source,
        progress: Progress::default(),
        stage: Mutex::new(Stage::Checking),
    });
    let (jobs, todo) = channel();
    jobs.send(Action::Retry)?;
    let (worker, proxy) = (shared.clone(), event_loop.create_proxy());
    std::thread::spawn(move || work(&worker, &todo, &proxy));
    let mut app = App {
        shared,
        jobs,
        art: Art::load()?,
        shown: None,
        surface_size: (0, 0),
        confirmed: false,
        context: softbuffer::Context::new(event_loop.owned_display_handle())
            .map_err(|e| anyhow::anyhow!("no display: {e}"))?,
        pointer: (-1.0, -1.0),
        over: None,
        held: None,
        speed: VecDeque::new(),
        view: View::default(),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

/// What a new launcher must be able to do to replace this one: read the manifest, download a
/// part, so it can be replaced too, and draw its window.
fn works(source: &Source) -> Result<()> {
    let (_, manifest) = source.manifest().map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let parts = manifest.files().flat_map(|f| &f.parts);
    let part = parts.min_by_key(|p| p.2).context("no parts")?;
    let part = source.part(part, &Progress::default());
    part.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    Art::load()?.draw(&View::default(), 1.0, None, false);
    Ok(())
}

/// Runs another launcher in this one's place; returns if it can't.
fn become_program(program: &Path) {
    let mut command = Command::new(program);
    command.args(std::env::args_os().skip(1));
    #[cfg(unix)]
    let failed = std::os::unix::process::CommandExt::exec(&mut command);
    #[cfg(not(unix))]
    let failed = match command.spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => e,
    };
    eprintln!("{}: {failed}", program.display());
}

/// What the worker tells the window.
#[derive(Debug)]
enum Told {
    Changed,
    Quit,
}

fn installation(home: &Home) -> Installation {
    if home.playable().is_some() {
        Installation::Playable
    } else if home.state().current.is_some() {
        Installation::Incomplete
    } else {
        Installation::Missing
    }
}

/// Does what the window asks for, one job after another.
fn work(shared: &Shared, todo: &Receiver<Action>, window: &EventLoopProxy<Told>) {
    let (home, source, progress) = (&shared.home, &shared.source, &shared.progress);
    let stage = |stage| {
        *shared.stage.lock().unwrap() = stage;
        let _ = window.send_event(Told::Changed);
    };
    let mut lock: Option<File> = None;
    let update = |lock: &mut Option<File>| -> Result<(), Problem> {
        stage(Stage::Checking);
        let (sealed, manifest) = source.manifest()?;
        progress.begin(0);
        stage(Stage::Launcher);
        if let Some(id) = home.update_launcher(source, &manifest, progress)? {
            *lock = None;
            if home.hand_over(&id) {
                let _ = window.send_event(Told::Quit);
                return Err(Problem::Stopped);
            }
            *lock = Some(home.lock()?);
        }
        progress.begin(0);
        stage(Stage::Updating);
        home.update(source, &sealed, &manifest, progress)
    };
    for job in todo {
        if lock.is_none() {
            match home.lock() {
                Ok(file) => lock = Some(file),
                Err(problem) => {
                    stage(Stage::Failed(problem, installation(home)));
                    continue;
                }
            }
        }
        let done = match job {
            Action::Retry => update(&mut lock).map(|()| "launcher_ready"),
            Action::Repair => {
                progress.begin(0);
                stage(Stage::Repairing);
                home.repair(source, progress)
                    .map(|repaired| match repaired {
                        true => "launcher_repaired",
                        false => "launcher_whole",
                    })
            }
            Action::Play => {
                stage(Stage::Starting);
                match starts(home) {
                    Started::Plays => {
                        let _ = home.proven();
                        let _ = window.send_event(Told::Quit);
                        return;
                    }
                    // Other files wouldn't help.
                    Started::NoGpu => {
                        stage(Stage::Ready("game_no_gpu"));
                        continue;
                    }
                    Started::Broke => {}
                }
                progress.begin(0);
                stage(Stage::Repairing);
                home.recover(source, progress).map(|done| match done {
                    Recovery::Repaired => "launcher_repaired",
                    Recovery::RolledBack => "launcher_rolled_back",
                    Recovery::Nothing => "launcher_broken",
                })
            }
            Action::Get | Action::Language => continue,
        };
        match done {
            Ok(said) => stage(Stage::Ready(said)),
            Err(Problem::Stopped) => return,
            Err(problem) => {
                if !matches!(
                    problem,
                    Problem::Running | Problem::Busy | Problem::DiskFull(_)
                ) {
                    tell(home, "launcher_failed", format!("{job:?}: {problem:?}"));
                }
                stage(Stage::Failed(problem, installation(home)));
            }
        }
    }
}

fn browse(url: &'static str) {
    let mut open = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut open = Command::new("rundll32");
        open.arg("url.dll,FileProtocolHandler");
        open
    } else {
        Command::new("xdg-open")
    };
    std::thread::spawn(move || match open.arg(url).status() {
        Ok(status) if status.success() => {}
        Ok(status) => eprintln!("opening {url}: {status}"),
        Err(e) => eprintln!("opening {url}: {e}"),
    });
}

/// Tells the website what went wrong, for its log.
fn tell(home: &Home, what: &'static str, mut why: String) {
    eprintln!("{what}: {why}");
    let build = home.state().current.unwrap_or_default().to_string();
    std::thread::spawn(move || {
        // The player's folder has their name; `Debug` doubles a path's backslashes.
        if let Some(dir) = std::env::home_dir() {
            let dir = dir.display().to_string();
            if dir.len() > 1 {
                why = why
                    .replace(&dir, "~")
                    .replace(&dir.replace('\\', "\\\\"), "~");
            }
        }
        let why: String = why.chars().take(4000).collect();
        let system = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let form = [
            ("from", "launcher"),
            ("what", what),
            ("why", &why),
            ("build", &build),
            ("system", &system),
        ];
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(20))
            .https_only(launcher::WEB.starts_with("https:"));
        let _ = (agent.build().post(&format!("{}/fault", launcher::WEB))).send_form(&form);
    });
}

enum Started {
    /// It kept running, or was closed in order.
    Plays,
    NoGpu,
    Broke,
}

fn starts(home: &Home) -> Started {
    let mut game = match home.play() {
        Ok(game) => game,
        Err(e) => {
            tell(home, "game_didnt_start", format!("{e:?}"));
            return Started::Broke;
        }
    };
    match ended(&mut game, STARTS) {
        Ok(None) => Started::Plays,
        Ok(Some(status)) if status.success() => Started::Plays,
        // It told why itself.
        Ok(Some(status)) if status.code() == Some(data::NO_GPU) => Started::NoGpu,
        Ok(Some(status)) => {
            tell(home, "game_didnt_start", status.to_string());
            Started::Broke
        }
        Err(e) => {
            tell(home, "game_didnt_start", e.to_string());
            Started::Broke
        }
    }
}

/// Bytes in the words of the player's language: `312 MB`, `3.4 GB`.
fn bytes(n: u64) -> String {
    let mb = n as f64 / 1e6;
    if mb >= 1000.0 {
        format!("{} GB", data::number(format!("{:.2}", mb / 1000.0)))
    } else if mb >= 100.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{} MB", data::number(format!("{mb:.1}")))
    }
}

fn say(key: &str, fills: &[String]) -> String {
    let mut line = data::try_text(key).unwrap_or(key).to_string();
    for fill in fills {
        line = line.replacen("%s", fill, 1);
    }
    line
}

/// The window for a stage; `rate` is in bytes a second.
fn view(stage: &Stage, done: u64, total: u64, rate: Option<f64>) -> View {
    let how_far = done as f32 / total.max(1) as f32;
    let amount = [bytes(done), bytes(total)];
    let (line, bar) = match stage {
        Stage::Launcher | Stage::Updating if total > 0 => {
            let key = match stage {
                Stage::Launcher => "launcher_own",
                _ => "launcher_updating",
            };
            let mut line = say(key, &amount);
            if let Some(rate) = rate {
                line += &format!("   {}/s", bytes(rate as u64));
            }
            (line, how_far)
        }
        Stage::Checking | Stage::Launcher | Stage::Updating => {
            (data::text("launcher_checking").into(), 0.0)
        }
        Stage::Repairing => (say("launcher_repairing", &amount), how_far),
        Stage::Starting => (data::text("launcher_starting").into(), 1.0),
        Stage::Ready(said) => (say(said, &[]), 1.0),
        Stage::Failed(problem, _) => {
            let key = match problem {
                Problem::Offline => "launcher_offline",
                Problem::Refused => "launcher_refused",
                Problem::Damaged => "launcher_damaged",
                Problem::DiskFull(0) => "launcher_disk_full",
                Problem::DiskFull(_) => "launcher_disk_room",
                Problem::Running => "launcher_running",
                Problem::Busy => "launcher_busy",
                Problem::Unsupported => "launcher_unsupported",
                Problem::Stopped => "",
                Problem::Io(_) => "launcher_io",
            };
            let fill = match problem {
                Problem::DiskFull(more) => bytes(*more),
                Problem::Io(why) => why.clone(),
                _ => String::new(),
            };
            (say(key, &[fill]), 0.0)
        }
    };
    let (buttons, links) = match stage {
        Stage::Ready(_) => (vec![Action::Play], vec![Action::Language, Action::Repair]),
        Stage::Failed(Problem::Busy, _) => (vec![Action::Retry], vec![Action::Language]),
        Stage::Failed(Problem::Unsupported, Installation::Playable) => {
            (vec![Action::Play, Action::Get], vec![Action::Language])
        }
        Stage::Failed(Problem::Unsupported, _) => (vec![Action::Get], vec![Action::Language]),
        Stage::Failed(_, Installation::Playable) => (
            vec![Action::Play, Action::Retry],
            vec![Action::Language, Action::Repair],
        ),
        Stage::Failed(_, Installation::Incomplete) => {
            (vec![Action::Retry], vec![Action::Language, Action::Repair])
        }
        Stage::Failed(_, Installation::Missing) => (vec![Action::Retry], vec![Action::Language]),
        _ => (vec![], vec![Action::Language]),
    };
    View {
        line,
        bar,
        buttons,
        links,
    }
}

type Surface = softbuffer::Surface<OwnedDisplayHandle, Arc<Window>>;

struct App {
    shared: Arc<Shared>,
    jobs: Sender<Action>,
    art: Art,
    shown: Option<(Arc<Window>, Surface)>,
    surface_size: (u32, u32),
    context: softbuffer::Context<OwnedDisplayHandle>,
    /// In the window's own pixels.
    pointer: (f32, f32),
    over: Option<Action>,
    held: Option<Action>,
    /// When how much had come, over the last seconds.
    speed: VecDeque<(Instant, u64)>,
    view: View,
    confirmed: bool,
}

impl App {
    /// Takes the stage and the bar's progress into the view.
    fn look(&mut self) {
        let progress = &self.shared.progress;
        let (done, total) = (progress.done.load(Relaxed), progress.total.load(Relaxed));
        let stage = self.shared.stage.lock().unwrap();
        let rate = if matches!(*stage, Stage::Launcher | Stage::Updating) && total > 0 {
            let now = Instant::now();
            if self.speed.back().is_some_and(|&(_, had)| done < had) {
                self.speed.clear();
            }
            self.speed.push_back((now, done));
            while self
                .speed
                .front()
                .is_some_and(|&(at, _)| now - at >= Duration::from_secs(5))
                && self.speed.len() > 1
            {
                self.speed.pop_front();
            }
            let (since, had) = self.speed[0];
            let time = (now - since).as_secs_f64();
            (time > 1.0).then(|| done.saturating_sub(had) as f64 / time)
        } else {
            self.speed.clear();
            None
        };
        let view = view(&stage, done, total, rate);
        drop(stage);
        if view != self.view {
            self.view = view;
            self.sync_hover(false);
            self.redraw();
        }
    }

    fn sync_hover(&mut self, redraw: bool) {
        let over = self.art.hit(&self.view, self.pointer);
        if over != self.over {
            self.over = over;
            if let Some((window, _)) = &self.shown {
                window.set_cursor(match over {
                    Some(_) => CursorIcon::Pointer,
                    None => CursorIcon::Default,
                });
            }
            if redraw {
                self.redraw();
            }
        }
    }

    fn redraw(&self) {
        if let Some((window, _)) = &self.shown {
            window.request_redraw();
        }
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Language => {
                let at = data::Lang::ALL
                    .iter()
                    .position(|&l| l == data::lang())
                    .unwrap();
                data::set_lang(data::Lang::ALL[(at + 1) % data::Lang::ALL.len()]);
                data::keep_lang();
            }
            Action::Get => browse(DOWNLOADS),
            _ => {
                // Its button goes at once, so it isn't pressed twice.
                self.speed.clear();
                let next = match action {
                    Action::Play => Stage::Starting,
                    Action::Repair => {
                        self.shared.progress.begin(0);
                        Stage::Repairing
                    }
                    _ => Stage::Checking,
                };
                *self.shared.stage.lock().unwrap() = next;
                let _ = self.jobs.send(action);
            }
        }
        self.look();
    }

    fn draw(&mut self) -> Result<()> {
        let Some((window, surface)) = &mut self.shown else {
            return Ok(());
        };
        let held = self.held.is_some() && self.held == self.over;
        let scale = window.scale_factor() as f32;
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return Ok(());
        };
        let image = self.art.draw(&self.view, scale, self.over, held);
        let fail = |e: softbuffer::SoftBufferError| anyhow::anyhow!("window: {e}");
        if self.surface_size != (w.get(), h.get()) {
            surface.resize(w, h).map_err(fail)?;
            self.surface_size = (w.get(), h.get());
        }
        let mut buffer = surface.buffer_mut().map_err(fail)?;
        if image.dimensions() == (w.get(), h.get()) {
            for (to, &[r, g, b, _]) in buffer.iter_mut().zip(image.as_raw().as_chunks::<4>().0) {
                *to = u32::from_be_bytes([0, r, g, b]);
            }
        } else {
            for (y, row) in buffer.chunks_exact_mut(w.get() as usize).enumerate() {
                for (x, to) in row.iter_mut().enumerate() {
                    let p = image.get_pixel_checked(x as u32, y as u32);
                    let [r, g, b, _] = p.map_or([0; 4], |p| p.0);
                    *to = u32::from_be_bytes([0, r, g, b]);
                }
            }
        }
        window.pre_present_notify();
        buffer.present().map_err(fail)?;
        if !self.confirmed {
            self.confirmed = self.shared.home.alive();
        }
        Ok(())
    }
}

impl ApplicationHandler<Told> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.shown.is_some() {
            return;
        }
        let icon = window::icon().and_then(|i| {
            let (w, h) = i.dimensions();
            winit::window::Icon::from_rgba(i.into_raw(), w, h).ok()
        });
        let attributes = Window::default_attributes()
            .with_title(data::APP_NAME)
            .with_inner_size(LogicalSize::new(SIZE.0, SIZE.1))
            .with_resizable(false)
            .with_window_icon(icon);
        let window = Arc::new(el.create_window(attributes).expect("window"));
        let surface = softbuffer::Surface::new(&self.context, window.clone()).expect("surface");
        self.shown = Some((window, surface));
        self.look();
    }

    fn user_event(&mut self, el: &ActiveEventLoop, told: Told) {
        match told {
            Told::Changed => self.look(),
            Told::Quit => el.exit(),
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let busy = matches!(
            *self.shared.stage.lock().unwrap(),
            Stage::Launcher | Stage::Updating | Stage::Repairing
        );
        el.set_control_flow(if busy {
            self.look();
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100))
        } else {
            ControlFlow::Wait
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.shared.progress.stop.store(true, Relaxed);
                el.exit();
            }
            WindowEvent::RedrawRequested => {
                if let Err(e) = self.draw() {
                    eprintln!("{e:#}");
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let Some((window, _)) = &self.shown else {
                    return;
                };
                let p = position.to_logical::<f32>(window.scale_factor());
                self.pointer = (p.x, p.y);
                self.sync_hover(true);
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = (-1.0, -1.0);
                self.sync_hover(true);
            }
            WindowEvent::Focused(false) => {
                if self.held.take().is_some() {
                    self.redraw();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => {
                    if self.over.is_some() {
                        self.held = self.over;
                        self.redraw();
                    }
                }
                ElementState::Released => {
                    if let Some(held) = self.held.take() {
                        if Some(held) == self.over {
                            self.act(held);
                        }
                        self.redraw();
                    }
                }
            },
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && !event.repeat
                    && event.logical_key == Key::Named(NamedKey::Enter) =>
            {
                if let Some(&first) = self.view.buttons.first() {
                    self.act(first);
                }
            }
            _ => {}
        }
    }
}

/// Every look of the window, in both languages, to look at.
fn draw_all(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut art = Art::load()?;
    use Installation::*;
    let stages = [
        ("checking", Stage::Checking),
        ("launcher", Stage::Launcher),
        ("updating", Stage::Updating),
        ("repairing", Stage::Repairing),
        ("ready", Stage::Ready("launcher_ready")),
        ("rolled-back", Stage::Ready("launcher_rolled_back")),
        ("broken", Stage::Ready("launcher_broken")),
        ("offline", Stage::Failed(Problem::Offline, Playable)),
        ("incomplete", Stage::Failed(Problem::Offline, Incomplete)),
        (
            "disk",
            Stage::Failed(Problem::DiskFull(2_300_000_000), Missing),
        ),
        ("refused", Stage::Failed(Problem::Refused, Playable)),
        ("busy", Stage::Failed(Problem::Busy, Playable)),
    ];
    for lang in data::Lang::ALL {
        data::set_lang(lang);
        for (name, stage) in &stages {
            let view = view(stage, 1_284_000_000, 3_512_000_000, Some(11.8e6));
            let file = dir.join(format!("{name}-{}.png", lang.code()));
            art.draw(&view, 2.0, None, false).save(file)?;
        }
    }
    Ok(())
}
