//! The login screen, after the Windows client's Flash one (`data/main/flash/loginFlash.swf`,
//! drawn on a 1024 × 768 stage like the hero creation screens): the bars part from the middle,
//! the account panel sits on the lower one, and our one server waits between them.

use std::collections::HashMap;

use glam::Vec2;
use tq::Vfs;
use winit::keyboard::KeyCode;

use crate::create::{GOLD, Pen, inside};
use crate::gfx::{Frame, Gfx};
use crate::text::Font;

/// One of the movie's frames, in ms.
const TICK: f64 = 1000.0 / 30.0;
/// The bars' frames 24 to 26 of the movie's sprite 25: how far the upper one starts below its
/// place and the lower one above it, one frame apart.
const PART: [(f32, f32); 3] = [(232.9, -151.1), (112.4, -43.7), (0.0, 0.0)];
/// The account panel's top left; the fields, buttons and label edge are measured on it.
const PANEL: Vec2 = Vec2::new(258.0, 606.0);
const EMAIL: [f32; 4] = [468.0, 642.0, 126.0, 26.0];
const PASSWORD: [f32; 4] = [468.0, 672.0, 148.0, 24.0];
const LABEL_RIGHT: f32 = 464.0;
/// `saveBtn` and `clearBtn` where the movie places them.
const SAVE: [f32; 4] = [625.0, 647.0, 22.0, 19.0];
const CLEAR: [f32; 4] = [656.0, 648.0, 20.0, 20.0];
/// The server's picture, in the middle between the bars.
const SERVER: [f32; 4] = [434.0, 330.0, 156.0, 56.0];
/// `Group1`'s sprite 9, frames 2 to 6: how a button grows as the pointer comes onto it.
const BOUNCE: [f32; 5] = [1.057, 1.089, 0.994, 0.963, 1.0];
const EMAIL_LIMIT: usize = 254;
const PASSWORD_LIMIT: usize = 64;
const INK: [f32; 4] = [1.0, 0.96, 0.86, 1.0];
/// The red of the server list's names (`Group1`'s bitmap 6).
const SERVER_INK: [f32; 4] = [0.6, 0.0, 0.0, 1.0];

fn art(name: &str) -> String {
    format!("data/login/flash/{name}.png")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Email,
    Password,
    Save,
    Clear,
    Server,
}

const HITS: [(Hit, [f32; 4]); 5] = [
    (Hit::Email, EMAIL),
    (Hit::Password, PASSWORD),
    (Hit::Save, SAVE),
    (Hit::Clear, CLEAR),
    (Hit::Server, SERVER),
];

/// What the player decided.
pub enum Outcome {
    Enter {
        email: String,
        password: String,
        remember: bool,
    },
}

pub struct Login {
    email: String,
    password: String,
    /// Typing goes to the password, else to the e-mail.
    on_password: bool,
    remember: bool,
    note: String,
    opened: f64,
    mouse: Vec2,
    press: Option<Hit>,
    /// What the pointer is over, and since when.
    over: Option<(Hit, f64)>,
    font: Font,
    title: Font,
    sizes: HashMap<String, Vec2>,
    /// Set when a button was clicked, for its sound.
    pub clicked: bool,
}

impl Login {
    pub fn new(vfs: &Vfs, email: &str, note: &str, now: f64) -> anyhow::Result<Self> {
        Ok(Self {
            email: email.into(),
            password: String::new(),
            on_password: !email.is_empty(),
            remember: true,
            note: note.into(),
            opened: now,
            mouse: Vec2::splat(-1.0),
            press: None,
            over: None,
            font: Font::text(vfs)?,
            title: Font::title(vfs)?,
            sizes: HashMap::new(),
            clicked: false,
        })
    }

    /// The website or the server would not let the player in: why.
    pub fn refused(&mut self, why: &str) {
        self.note = why.into();
        self.password.clear();
        self.on_password = !self.email.is_empty();
    }

    fn hit(&self, p: Vec2) -> Option<Hit> {
        HITS.iter().find(|(_, r)| inside(p, *r)).map(|(h, _)| *h)
    }

    /// The pointer, in stage units.
    pub fn mouse_move(&mut self, p: Vec2, now: f64) {
        self.mouse = p;
        let hit = self.hit(p);
        if self.over.map(|(h, _)| h) != hit {
            self.over = hit.map(|h| (h, now));
        }
    }

    pub fn mouse_down(&mut self) {
        self.press = self.hit(self.mouse);
    }

    pub fn mouse_up(&mut self) -> Option<Outcome> {
        let pressed = self.press.take()?;
        if self.hit(self.mouse) != Some(pressed) {
            return None;
        }
        match pressed {
            Hit::Email => self.on_password = false,
            Hit::Password => self.on_password = true,
            Hit::Save => {
                self.clicked = true;
                self.remember = !self.remember;
            }
            Hit::Clear => {
                self.clicked = true;
                self.email.clear();
                self.password.clear();
                self.note.clear();
                self.on_password = false;
            }
            Hit::Server => {
                self.clicked = true;
                return self.submit();
            }
        }
        None
    }

    /// Lets the player in with what's typed, or puts the cursor where something is missing.
    fn submit(&mut self) -> Option<Outcome> {
        if self.email.trim().is_empty() {
            self.on_password = false;
            return None;
        }
        if self.password.is_empty() {
            self.on_password = true;
            return None;
        }
        self.note.clear();
        Some(Outcome::Enter {
            email: self.email.trim().into(),
            password: self.password.clone(),
            remember: self.remember,
        })
    }

    /// A key: Tab moves between the fields and Return lets the player in.
    pub fn key(&mut self, key: KeyCode, text: Option<&str>) -> Option<Outcome> {
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.clicked = true;
                return self.submit();
            }
            KeyCode::Tab => self.on_password = !self.on_password,
            KeyCode::Backspace => {
                if self.on_password {
                    self.password.pop();
                } else {
                    self.email.pop();
                }
            }
            _ => {
                let (field, limit) = if self.on_password {
                    (&mut self.password, PASSWORD_LIMIT)
                } else {
                    (&mut self.email, EMAIL_LIMIT)
                };
                for c in text.unwrap_or_default().chars() {
                    if !c.is_control() && field.chars().count() < limit {
                        field.push(c);
                    }
                }
            }
        }
        None
    }

    /// How far the bars still are from their places.
    fn parting(&self, now: f64) -> (f32, f32) {
        let t = ((now - self.opened) / TICK).max(0.0) as f32;
        let i = (t.floor() as usize).min(PART.len() - 1);
        let next = PART[(i + 1).min(PART.len() - 1)];
        let f = t.fract();
        let (a, b) = (PART[i], next);
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    }

    /// Draws the screen: `span` is the stage's left and right edge on screen, `dpi` its
    /// pixels to a unit.
    pub fn draw(&mut self, gfx: &mut Gfx, f: &mut Frame, span: [f32; 2], dpi: f32, now: f64) {
        f.clear();
        let mut sizes = std::mem::take(&mut self.sizes);
        let mut pen = Pen {
            gfx,
            f,
            sizes: &mut sizes,
            clip: f32::INFINITY,
            dpi,
        };
        let [left, right] = span;
        let width = right - left;
        pen.stretch("data/login/bg.jpg", [left, 90.0, width, 637.0], 1.0);
        self.draw_server(&mut pen, now);
        let (up, down) = self.parting(now);
        // The upper bar and its dragon, and the dark it parts from.
        pen.stretch("", [left, 0.0, width, up], 1.0);
        pen.stretch("data/login/image398.png", [left, up, width, 116.0], 1.0);
        pen.image("data/role/dtop.png", Vec2::new(265.0, 28.0 + up), 1.0);
        pen.stretch("", [left, 768.0 + down, width, -down], 1.0);
        pen.stretch(
            "data/login/image399.png",
            [left, 628.0 + down, width, 140.0],
            1.0,
        );
        self.draw_panel(&mut pen, down, now);
        if !self.note.is_empty() {
            pen.paragraphs(
                &self.font,
                &self.note,
                [262., 710., 500., 40.],
                15.,
                GOLD,
                true,
            );
        }
        self.sizes = sizes;
    }

    fn draw_server(&self, pen: &mut Pen, now: f64) {
        let scale = match self.over {
            Some((Hit::Server, since)) => {
                BOUNCE[(((now - since) / TICK) as usize).min(BOUNCE.len() - 1)]
            }
            _ => 1.0,
        };
        let [x, y, w, h] = SERVER;
        let middle = Vec2::new(x + w / 2.0, y + h / 2.0);
        let size = Vec2::new(w, h) * scale;
        let at = middle - size / 2.0;
        pen.stretch(&art("server"), [at.x, at.y, size.x, size.y], 1.0);
        let name = data::text("server_name");
        pen.center(&self.title, name, 512.0, y + h + 8.0, 18.0, SERVER_INK);
    }

    fn draw_panel(&self, pen: &mut Pen, down: f32, now: f64) {
        let shift = |r: [f32; 4]| [r[0], r[1] + down, r[2], r[3]];
        pen.image(&art("panel"), PANEL + Vec2::new(0.0, down), 1.0);
        for (key, r) in [("login_account", EMAIL), ("login_password", PASSWORD)] {
            let label = data::text(key);
            let x = LABEL_RIGHT - self.font.width(label, 15.0);
            let y = r[1] + down + r[3] / 2.0 - 9.0;
            self.font
                .draw(pen.gfx, pen.f, label, Vec2::new(x, y), 15.0, GOLD, pen.dpi);
        }
        let dots = "•".repeat(self.password.chars().count());
        for (text, r, focused) in [
            (self.email.as_str(), EMAIL, !self.on_password),
            (dots.as_str(), PASSWORD, self.on_password),
        ] {
            let [x, y, w, h] = shift(r);
            // The end of what's typed, as much as fits.
            let mut shown = text;
            while self.font.width(shown, 15.0) > w - 10.0 {
                let mut chars = shown.chars();
                chars.next();
                shown = chars.as_str();
            }
            let pos = Vec2::new(x + 4.0, y + h / 2.0 - 9.0);
            self.font
                .draw(pen.gfx, pen.f, shown, pos, 15.0, INK, pen.dpi);
            if focused && ((now - self.opened) / 500.0) as i64 % 2 == 0 {
                let caret = pos.x + self.font.width(shown, 15.0) + 1.0;
                pen.f.quad(
                    "white",
                    Vec2::new(caret, y + 5.0),
                    Vec2::new(1.0, h - 10.0),
                    [0.0, 0.0, 1.0, 1.0],
                    INK,
                );
            }
        }
        for (hit, r, name) in [(Hit::Save, SAVE, "save"), (Hit::Clear, CLEAR, "clear")] {
            let over = self.over.is_some_and(|(h, _)| h == hit);
            let down_state = self.press == Some(hit) && over || hit == Hit::Save && self.remember;
            let picture = if down_state {
                format!("{name}_down")
            } else if over {
                format!("{name}_over")
            } else {
                name.to_string()
            };
            let [x, y, _, _] = shift(r);
            pen.image(&art(&picture), Vec2::new(x, y), 1.0);
        }
        // The movie's tips for its two buttons, over them.
        let tip = match self.over {
            Some((Hit::Save, _)) => Some((data::text("login_remember"), SAVE)),
            Some((Hit::Clear, _)) => Some((data::text("login_clear"), CLEAR)),
            _ => None,
        };
        if let Some((tip, r)) = tip {
            let w = self.font.width(tip, 13.0) + 12.0;
            let at = Vec2::new(r[0] + r[2] / 2.0 - w / 2.0, r[1] + down - 26.0);
            pen.stretch("", [at.x, at.y, w, 20.0], 0.75);
            self.font.draw(
                pen.gfx,
                pen.f,
                tip,
                at + Vec2::new(6.0, 2.0),
                13.0,
                INK,
                pen.dpi,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(email: &str) -> Option<Login> {
        let pack = std::path::Path::new(crate::PACK_DIR);
        if !tq::client_dir().join("c3.wdf").exists() || !pack.join("files/fonts").exists() {
            return None;
        }
        let vfs = Vfs::open(&tq::client_dir()).unwrap().with_pack(pack);
        Some(Login::new(&vfs, email, "", 0.).unwrap())
    }

    #[test]
    fn return_asks_for_what_is_missing_then_lets_in() {
        let Some(mut ui) = screen("") else { return };
        assert!(ui.key(KeyCode::Enter, None).is_none());
        assert!(!ui.on_password);
        ui.key(KeyCode::KeyA, Some("a@b.co"));
        assert!(ui.key(KeyCode::Enter, None).is_none());
        assert!(ui.on_password);
        ui.key(KeyCode::KeyA, Some("gizli"));
        ui.key(KeyCode::Backspace, None);
        let Some(Outcome::Enter {
            email,
            password,
            remember,
        }) = ui.key(KeyCode::Enter, None)
        else {
            panic!("no login");
        };
        assert_eq!((email.as_str(), password.as_str()), ("a@b.co", "gizl"));
        assert!(remember);
        ui.refused("Parola yanlış.");
        assert!(ui.password.is_empty() && ui.on_password);
    }

    #[test]
    fn a_remembered_email_waits_for_the_password_and_clear_empties_both() {
        let Some(mut ui) = screen("a@b.co") else {
            return;
        };
        assert!(ui.on_password);
        ui.key(KeyCode::KeyA, Some("gizli"));
        let middle = |r: [f32; 4]| Vec2::new(r[0] + r[2] / 2., r[1] + r[3] / 2.);
        for (at, now) in [(SAVE, 1.), (CLEAR, 2.)] {
            ui.mouse_move(middle(at), now);
            ui.mouse_down();
            assert!(ui.mouse_up().is_none());
        }
        assert!(!ui.remember);
        assert!(ui.email.is_empty() && ui.password.is_empty() && !ui.on_password);
    }
}
