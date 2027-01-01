//! The game for browsers: `/play` on the website. `crates/sheet/build.sh` compiles it to
//! WebAssembly; `web/play-worker.js` runs it.
#![cfg(target_arch = "wasm32")]

use client::browser;
use wasm_bindgen::prelude::*;
use web_sys::OffscreenCanvas;

#[wasm_bindgen]
pub struct Game(browser::Player);

/// In each worker, as the program starts.
#[wasm_bindgen(start)]
fn tell_panics() {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&info.to_string().into());
        browser::tell("panicked", &info.to_string());
    }));
}

/// Takes a file the page has stored, before [`open`].
#[wasm_bindgen]
pub fn restore(file: &str, text: String) {
    data::files::restore(file, text);
}

/// The files to store, each a name and its text, or none to remove it.
#[wasm_bindgen]
pub fn changed() -> Vec<JsValue> {
    let changed = data::files::changed().into_iter();
    changed
        .flat_map(|(file, text)| [file.into(), text.into()])
        .collect()
}

/// Opens the game on `canvas`, for the website at `web` and the server at `server`.
#[wasm_bindgen]
pub async fn open(canvas: OffscreenCanvas, web: String, server: String) -> Result<Game, JsError> {
    let player = browser::Player::open(canvas, (web, server)).await;
    player
        .map(Game)
        .map_err(|e| JsError::new(&format!("{e:#}")))
}

/// What another worker does for the game: two numbers and bytes.
#[wasm_bindgen]
pub struct Help(browser::Help);

#[wasm_bindgen]
impl Help {
    pub fn numbers(&self) -> Vec<f32> {
        self.0.numbers.to_vec()
    }

    pub fn bytes(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0.bytes)
    }
}

/// The files to have before [`help`].
#[wasm_bindgen]
pub fn before_help(what: &str, with: &str) -> Vec<String> {
    browser::before_help(what, with)
}

#[wasm_bindgen]
pub fn help(what: &str, with: &str) -> Option<Help> {
    browser::help(what, with).map(Help)
}

/// Its answer, back in the game; no numbers if it had none.
#[wasm_bindgen]
pub fn helped(id: u32, numbers: &[f32], bytes: Vec<u8>) {
    let numbers = numbers.try_into().unwrap_or([f32::INFINITY; 2]);
    browser::helped(id, numbers, bytes);
}

/// A sound came to its end.
#[wasm_bindgen]
pub fn ended(id: u32) {
    browser::ended(id);
}

/// How the controller last touched is held; no sticks when there is none.
#[wasm_bindgen]
pub fn pad(family: u8, buttons: u32, sticks: &[f32]) {
    let sticks: Option<[f32; 4]> = sticks.try_into().ok();
    *browser::PAD.lock().unwrap() = sticks.map(|sticks| (family, buttons, sticks));
}

#[wasm_bindgen]
impl Game {
    /// Whether the player has left.
    pub fn frame(&mut self) -> bool {
        self.0.frame()
    }

    pub fn asked(&mut self) -> Vec<String> {
        self.0.asked()
    }

    pub fn ahead(&mut self) -> Vec<String> {
        self.0.ahead()
    }

    pub fn load(&mut self, path: String) {
        self.0.load(path);
    }

    pub fn resize(&mut self, width: u32, height: u32, full: bool) {
        self.0.resize(width, height, full);
    }

    pub fn focus(&mut self, on: bool) {
        self.0.focus(on);
    }

    pub fn hide(&mut self, hidden: bool) {
        self.0.hide(hidden);
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.0.mouse_move(x, y);
    }

    pub fn mouse_leave(&mut self) {
        self.0.mouse_leave();
    }

    pub fn mouse_button(&mut self, button: u16, down: bool) {
        self.0.mouse_button(button, down);
    }

    pub fn wheel(&mut self, x: f64, y: f64, lines: bool, pinch: bool) {
        self.0.wheel(x, y, lines, pinch);
    }

    pub fn modifiers(&mut self, held: u8) {
        self.0.modifiers(held);
    }

    pub fn key(&mut self, code: &str, text: Option<String>, down: bool, repeat: bool) {
        self.0.key(code, text, down, repeat);
    }
}
