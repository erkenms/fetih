//! The game in a browser. It runs in a worker, which may wait for a file or for the server, and
//! draws on a canvas that the page lent it; `web/play-worker.js` has what this asks for. The page
//! (`web/play.js`) has the mouse, the keyboard, the speakers and what is stored.
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use glam::{UVec2, Vec2};
use rules::hero::Look;
use serde::Deserialize;
use wasm_bindgen::prelude::*;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};

pub use crate::speaker::ended;
use crate::window::{Event, Pane, Press};
use crate::{Args, Front, Instant, Launcher, POINTERS, Vfs, WindowState, cursor_art};

#[wasm_bindgen]
extern "C" {
    /// The bytes of a pack's file (`tq::Vfs::web`), if there is one.
    #[wasm_bindgen(js_namespace = globalThis)]
    fn ask(path: &str) -> Option<Vec<u8>>;
    /// Has the page do `what`.
    #[wasm_bindgen(js_namespace = globalThis)]
    pub fn tell(what: &str, with: &str);
    /// The website's answer to a form: its status, 0 if it can't be reached, then its words.
    #[wasm_bindgen(js_namespace = globalThis)]
    fn post(url: &str, form: &str) -> Vec<JsValue>;
    /// Has another worker do [`help`], and its answer given to [`helped`].
    #[wasm_bindgen(js_namespace = globalThis)]
    fn beside(id: u32, what: &str, with: &str);

    #[wasm_bindgen(js_namespace = globalThis)]
    pub fn play(
        id: u32,
        path: &str,
        looped: bool,
        skip: f64,
        delay: f64,
        speed: f32,
        gain: f32,
        volume: f32,
    );
    #[wasm_bindgen(js_namespace = globalThis)]
    pub fn volume(id: u32, volume: f32);
    #[wasm_bindgen(js_namespace = globalThis)]
    pub fn stop(id: u32);

    type Line;
    /// A WebSocket, in a worker of its own.
    #[wasm_bindgen(js_namespace = globalThis)]
    fn dial(url: &str) -> Line;
    /// Whether it opened, within `ms`.
    #[wasm_bindgen(method)]
    fn opened(this: &Line, ms: f64) -> bool;
    /// How many bytes came, waiting `ms` for the first; -1 once it is closed.
    #[wasm_bindgen(method)]
    fn read(this: &Line, into: &mut [u8], ms: f64) -> i32;
    #[wasm_bindgen(method)]
    fn write(this: &Line, bytes: &[u8]) -> bool;
    /// Has `bytes` said again and again while the game says nothing.
    #[wasm_bindgen(method)]
    fn keep(this: &Line, bytes: &[u8]);
    #[wasm_bindgen(method)]
    fn close(this: &Line);
}

/// How long the server may take to answer: nothing moves meanwhile.
const PATIENCE: Duration = Duration::from_secs(15);

/// Closed once nobody has it.
struct Held(Line);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// A WebSocket as [`std::net::TcpStream`] is used.
pub struct TcpStream {
    line: Rc<Held>,
    wait: Cell<Duration>,
}

impl TcpStream {
    pub fn connect(url: &str) -> io::Result<Self> {
        let line = Rc::new(Held(dial(url)));
        if !line.0.opened(PATIENCE.as_secs_f64() * 1000.0) {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        Ok(Self {
            line,
            wait: Cell::new(PATIENCE),
        })
    }

    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            line: self.line.clone(),
            wait: self.wait.clone(),
        })
    }

    /// Keeps the hero in the world while the game stops for a file, however long it takes.
    pub fn keep(&self) {
        let mut ping = Vec::new();
        if net::append(&mut ping, &net::Up::Ping).is_ok() {
            self.line.0.keep(&ping);
        }
    }

    pub fn set_nodelay(&self, _: bool) -> io::Result<()> {
        Ok(())
    }

    pub fn set_read_timeout(&self, wait: Option<Duration>) -> io::Result<()> {
        self.wait.set(wait.unwrap_or(PATIENCE));
        Ok(())
    }

    pub fn shutdown(&self, _: Shutdown) -> io::Result<()> {
        self.line.0.close();
        Ok(())
    }
}

impl Read for TcpStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self
            .line
            .0
            .read(buf, self.wait.get().as_secs_f64() * 1000.0)
        {
            0 if !buf.is_empty() => Err(io::ErrorKind::WouldBlock.into()),
            n => Ok(n.max(0) as usize),
        }
    }
}

impl Write for TcpStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.line.0.write(buf) {
            Ok(buf.len())
        } else {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// What the server says, read as it is asked for.
pub struct Inbox {
    reader: net::link::Reader<TcpStream>,
    heard: Vec<u8>,
    /// How much of it was given out.
    given: usize,
}

impl Inbox {
    pub fn new(mut reader: net::link::Reader<TcpStream>) -> Self {
        let _ = reader.get_mut().set_read_timeout(Some(Duration::ZERO));
        Self {
            reader,
            heard: Vec::new(),
            given: 0,
        }
    }

    /// Waits for it, as long as the server may take.
    pub fn recv(&mut self) -> Result<net::Down, TryRecvError> {
        let _ = self.reader.get_mut().set_read_timeout(Some(PATIENCE));
        let said = self.try_recv();
        let _ = self.reader.get_mut().set_read_timeout(Some(Duration::ZERO));
        said
    }

    pub fn try_recv(&mut self) -> Result<net::Down, TryRecvError> {
        loop {
            let left = &self.heard[self.given..];
            if let Some((len, body)) = left.split_first_chunk() {
                let size = usize::from(u16::from_le_bytes(*len));
                if body.len() >= size {
                    self.given += 2 + size;
                    return net::recv(&mut &left[..2 + size])
                        .map_err(|_| TryRecvError::Disconnected);
                }
            }
            self.heard.drain(..std::mem::take(&mut self.given));
            let (start, more) = (self.heard.len(), 64 << 10);
            self.heard.resize(start + more, 0);
            let read = self.reader.read(&mut self.heard[start..]);
            self.heard.truncate(start + read.as_ref().map_or(0, |&n| n));
            match read {
                Ok(0) => return Err(TryRecvError::Disconnected),
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Err(TryRecvError::Empty),
                Err(_) => return Err(TryRecvError::Disconnected),
            }
        }
    }
}

/// Posts a form to the website: its answer, or the status and words of its refusal.
pub fn post_form(url: &str, form: &[(&str, &str)]) -> Result<String, Option<String>> {
    let mut body = String::new();
    for (name, value) in form {
        body += if body.is_empty() { "" } else { "&" };
        body += name;
        body.push('=');
        for b in value.bytes() {
            if b.is_ascii_alphanumeric() {
                body.push(b as char);
            } else {
                body += &format!("%{b:02X}");
            }
        }
    }
    let answer = post(url, &body);
    let status = answer.first().and_then(JsValue::as_f64).unwrap_or(0.0);
    let words = answer.get(1).and_then(JsValue::as_string);
    match status {
        200.0 => Ok(words.unwrap_or_default()),
        // While it is published, Cloudflare answers for it.
        0.0 | 502.0.. => Err(None),
        _ => Err(Some(words.unwrap_or_default())),
    }
}

/// What the other worker answers.
#[derive(Default)]
pub struct Help {
    pub numbers: [f32; 2],
    pub bytes: Vec<u8>,
}

static ASKED: Mutex<(u32, Option<HashMap<u32, Sender<Help>>>)> = Mutex::new((0, None));

/// Has the other worker do work too long for a frame: see [`help`].
pub fn ask_help(what: &str, with: &str) -> Receiver<Help> {
    let (tx, rx) = channel();
    let mut asked = ASKED.lock().unwrap();
    asked.0 += 1;
    let id = asked.0;
    asked.1.get_or_insert_default().insert(id, tx);
    beside(id, what, with);
    rx
}

pub fn helped(id: u32, numbers: [f32; 2], bytes: Vec<u8>) {
    let mut asked = ASKED.lock().unwrap();
    if let Some(tx) = asked.1.as_mut().and_then(|all| all.remove(&id)) {
        let _ = tx.send(Help { numbers, bytes });
    }
}

/// The files that [`help`] will read many of, to have them come together.
pub fn before_help(what: &str, with: &str) -> Vec<String> {
    if what != "small" {
        return Vec::new();
    }
    let world = data::MapId::by_key(with).map(|map| crate::World::load(&Vfs::web(ask), map));
    let Some(Ok(world)) = world else {
        return Vec::new();
    };
    let tiles: HashSet<_> = world.tiles.iter().flatten().collect();
    let small = |path: &String| format!("small/{}", path.to_ascii_lowercase().replace('\\', "/"));
    tiles.into_iter().map(small).collect()
}

/// The other worker's part: `small` and `whole` are pictures of a map, `loudness` a sound's.
pub fn help(what: &str, with: &str) -> Option<Help> {
    let vfs = Vfs::web(ask);
    let of = |img: tq::tex::Rgba| Help {
        numbers: [img.width as f32, img.height as f32],
        bytes: img.pixels,
    };
    let world = || crate::World::load(&vfs, data::MapId::by_key(with)?).ok();
    Some(match what {
        "small" => of(crate::minimap(&vfs, &world()?)),
        "whole" => of(crate::world::Overview::of(&world()?).bake(&vfs)),
        "loudness" => {
            let (loud, at) = crate::sound::loudness_of(vfs.read(with)?.into())?;
            Help {
                numbers: [loud, at as f32],
                bytes: Vec::new(),
            }
        }
        _ => return None,
    })
}

/// The picture of a map that the other worker makes.
pub fn map_picture(what: &str, map: net::MapId) -> Receiver<Help> {
    ask_help(what, map.key())
}

impl Help {
    /// None if there was no answer.
    pub fn picture(self) -> Option<tq::tex::Rgba> {
        let [width, height] = self.numbers.map(|n| n as u32);
        (!self.bytes.is_empty()).then_some(tq::tex::Rgba {
            width,
            height,
            pixels: self.bytes,
        })
    }
}

/// The controller last touched, as the page sees it: whose it is, which of the 16 buttons of a
/// browser's standard controller are down, and the two sticks.
pub static PAD: Mutex<Option<(u8, u32, [f32; 4])>> = Mutex::new(None);

/// The game and its canvas.
pub struct Player {
    launcher: Launcher,
    hidden: bool,
    /// What the files last told by [`Player::ahead`] are for.
    ready_for: Option<Scene>,
    /// What the figures of the looks' shop wear.
    worn: Vec<u32>,
    /// How many heroes there were to choose from then.
    shown: usize,
}

/// A map, and what the hero there wears and knows.
type Scene = (net::MapId, Look, Vec<(u32, usize)>);

impl Player {
    pub async fn open(
        canvas: web_sys::OffscreenCanvas,
        (web, server): (String, String),
    ) -> Result<Self> {
        if let Some(lang) = crate::saved_lang() {
            data::set_lang(lang);
        }
        let size = (canvas.width(), canvas.height());
        let vfs = Arc::new(Vfs::web(ask));
        let args = Args {
            size,
            web,
            server,
            ..Args::default()
        };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas))
            .context("no GPU")?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .context("no GPU")?;
        tell("gpu", &adapter.get_info().name);
        let (device, queue) = adapter
            .request_device(&crate::gfx::wanted(&adapter))
            .await
            .context("no GPU")?;
        // Else the picture would stand still for good, and the game go on.
        device.set_device_lost_callback(|why, words| {
            if why != wgpu::DeviceLostReason::Destroyed {
                tell("failed", &format!("the GPU is lost: {words}"));
            }
        });
        let cursors = cursor_art(&vfs);
        show_pointers(&cursors)?;
        let front = Front::new(&args, vfs.clone(), true)?;
        let mut launcher = Launcher::new(vfs.clone(), front, cursors, None);
        let made = (surface, adapter, device, queue);
        launcher.show_on(WindowState::new(Pane::default(), made, size, vfs)?);
        Ok(Self {
            launcher,
            hidden: false,
            ready_for: None,
            worn: Vec::new(),
            shown: 0,
        })
    }

    fn state(&mut self) -> Option<&mut WindowState> {
        match &mut self.launcher.playing {
            Some(app) => app.state.as_mut(),
            None => self.launcher.state.as_mut(),
        }
    }

    fn event(&mut self, event: Event) {
        self.launcher.event(event);
    }

    /// Goes on by one picture, or while nobody sees it without one; true once the player quits.
    pub fn frame(&mut self) -> bool {
        if !self.hidden && self.launcher.idle().is_none_or(|due| due <= Instant::now()) {
            self.event(Event::RedrawRequested);
        } else if self.hidden {
            self.launcher.idle();
        }
        self.launcher.quit
    }

    /// The textures it waits for, for [`Player::load`].
    pub fn asked(&mut self) -> Vec<String> {
        self.state().map(|s| s.gfx.asked()).unwrap_or_default()
    }

    pub fn load(&mut self, path: String) {
        let vfs = self.launcher.vfs.clone();
        if let Some(s) = self.state() {
            s.gfx.load(&vfs, path);
        }
    }

    /// Files the game will want, told once: each would stop it while it came. They are those of the
    /// hero's skills, of whoever lives on the map, and of the hero's motions.
    pub fn ahead(&mut self) -> Vec<String> {
        let Some(app) = &self.launcher.playing else {
            let Some(select) = &self.launcher.front.select else {
                return Vec::new();
            };
            if self.shown == select.shown() {
                return Vec::new();
            }
            self.shown = select.shown();
            let (maps, files) = select.ahead();
            for map in maps.into_iter().collect::<HashSet<_>>() {
                // The other worker reads the map for its picture, and the browser keeps what it read.
                drop(map_picture("small", map));
            }
            return files;
        };
        let game = &app.game;
        let worn = game.ui.mall_ahead();
        if self.worn != worn {
            let looks: Vec<_> = worn.iter().filter_map(|&id| game.shop_look(id, false)).collect();
            self.worn = worn;
            return game.db.files(&looks, &[]);
        }
        let look = Look {
            mount: None,
            ..game.model.look_key()
        };
        let skills = game.hero.skills.iter().map(|s| (s.id, s.level)).collect();
        let scene = (game.world.id, look, skills);
        if self.ready_for.as_ref() == Some(&scene) {
            return Vec::new();
        }
        let data = data::get();
        let (map, look, skills) = &scene;
        let mut files = Vec::new();
        for &(id, level) in skills {
            let rank = game.ui.magics.get(&id).and_then(|m| m.ranks.get(level));
            for name in rank.into_iter().flat_map(|rank| rank.art.effects()) {
                files.extend(game.effects.files(name).map(str::to_owned));
            }
        }
        let here = data.spawns.iter().filter(|s| s.map == *map);
        let kinds = here.map(|s| &data.monsters[&s.monster]);
        let (npcs, monsters): (Vec<_>, Vec<_>) =
            kinds.filter(|k| !k.steed).partition(|kind| kind.npc);
        let people = data.npcs.iter().filter(|n| n.place.map == *map);
        let npcs: Vec<_> = (people.map(|n| n.look))
            .chain(npcs.iter().map(|k| k.look))
            .collect();
        let monsters: Vec<_> = monsters.iter().map(|k| Look::monster(k.look)).collect();
        files.extend(game.db.files(&monsters, &npcs));
        files.extend(game.db.files(&[*look], &[]));
        let mut told = HashSet::new();
        files.retain(|file| told.insert(file.to_ascii_lowercase()));
        self.ready_for = Some(scene);
        files
    }

    pub fn resize(&mut self, width: u32, height: u32, full: bool) {
        if let Some(s) = self.state() {
            s.pane.full = full;
        }
        self.event(Event::Resized(UVec2::new(width, height)));
    }

    pub fn focus(&mut self, on: bool) {
        if let Some(s) = self.state() {
            s.pane.focus = on;
        }
        self.event(Event::Focused(on));
    }

    pub fn hide(&mut self, hidden: bool) {
        self.hidden = hidden;
        self.event(Event::Occluded(hidden));
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.event(Event::CursorMoved(Vec2::new(x, y)));
    }

    pub fn mouse_leave(&mut self) {
        self.event(Event::CursorLeft);
    }

    /// `button` as a browser numbers them.
    pub fn mouse_button(&mut self, button: u16, down: bool) {
        self.event(Event::MouseInput {
            state: if down {
                ElementState::Pressed
            } else {
                ElementState::Released
            },
            button: match button {
                0 => MouseButton::Left,
                1 => MouseButton::Middle,
                2 => MouseButton::Right,
                3 => MouseButton::Back,
                4 => MouseButton::Forward,
                other => MouseButton::Other(other),
            },
        });
    }

    /// By so many pixels, or lines; `pinch` is two fingers drawing apart.
    pub fn wheel(&mut self, x: f64, y: f64, lines: bool, pinch: bool) {
        self.event(if pinch {
            Event::PinchGesture(y / 100.0)
        } else if lines {
            Event::MouseWheel(MouseScrollDelta::LineDelta(x as f32, y as f32))
        } else {
            Event::MouseWheel(MouseScrollDelta::PixelDelta((x, y).into()))
        });
    }

    /// Shift, Ctrl, Alt and Cmd, from the lowest bit up.
    pub fn modifiers(&mut self, held: u8) {
        let all = [
            ModifiersState::SHIFT,
            ModifiersState::CONTROL,
            ModifiersState::ALT,
            ModifiersState::SUPER,
        ];
        let held = (all.into_iter().enumerate()).filter(|(i, _)| held & (1 << i) != 0);
        self.event(Event::ModifiersChanged(held.map(|(_, m)| m).collect()));
    }

    pub fn key(&mut self, code: &str, text: Option<String>, down: bool, repeat: bool) {
        // Winit has the web's names, but for these two.
        let name = match code {
            "MetaLeft" => "SuperLeft",
            "MetaRight" => "SuperRight",
            _ => code,
        };
        let name = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name);
        let code = KeyCode::deserialize(name).ok();
        self.event(Event::Key(Press {
            code,
            down,
            repeat,
            pastes: code == Some(KeyCode::KeyV) && text.is_some(),
            text,
        }));
    }
}

/// Gives the page the pointers' pictures, each named by its kind and its frame.
fn show_pointers(cursors: &[Option<tq::cursor::CursorArt>; POINTERS]) -> Result<()> {
    for (kind, art) in cursors.iter().enumerate() {
        for (i, frame) in art.iter().flat_map(|a| &a.frames).enumerate() {
            let mut png = io::Cursor::new(Vec::new());
            frame.image.write_to(&mut png, image::ImageFormat::Png)?;
            let hex: String = (png.get_ref().iter()).map(|b| format!("{b:02x}")).collect();
            let [x, y] = frame.hotspot;
            tell("pointer", &format!("{kind} {i} {x} {y} {hex}"));
        }
    }
    Ok(())
}
