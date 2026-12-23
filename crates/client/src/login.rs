//! The account panel on the first screen's lower bar, after the Windows client's Flash login
//! (`data/main/flash/loginFlash.swf`): an e-mail and a password, or once signed in, the
//! account and the server. Its places are the movie's on its 1024 × 768 stage; the screen
//! draws the bar smaller, through `Low`.

use glam::Vec2;
use winit::keyboard::KeyCode;

use crate::create::{GOLD, Pen, inside};
use crate::text::Font;
use crate::ui::TextInput;

/// The account panel's top left; the fields, buttons and label edge are measured on it.
const PANEL: Vec2 = Vec2::new(258.0, 606.0);
const EMAIL: [f32; 4] = [468.0, 642.0, 148.0, 26.0];
const PASSWORD: [f32; 4] = [468.0, 672.0, 148.0, 24.0];
/// The labels' room.
const LABEL_LEFT: f32 = 408.0;
const LABEL_RIGHT: f32 = 464.0;
/// `saveBtn` and `clearBtn` where the movie places them.
const SAVE: [f32; 4] = [625.0, 647.0, 22.0, 19.0];
const CLEAR: [f32; 4] = [656.0, 648.0, 20.0, 20.0];
const LANGUAGE: [f32; 4] = [656.0, 676.0, 60.0, 20.0];
const REGISTER: [f32; 4] = [326.0, 676.0, 66.0, 20.0];
const FORGOT: [f32; 4] = [274.0, 700.0, 118.0, 20.0];
const NOTE: [f32; 4] = [262.0, 710.0, 500.0, 40.0];
const EMAIL_LIMIT: usize = 254;
const PASSWORD_LIMIT: usize = 64;
const INK: [f32; 4] = [1.0, 0.96, 0.86, 1.0];
const TEXT: f32 = 15.0;

pub const PANEL_ART: &str = "art/hero_panel.png";
const PANEL_SIZE: Vec2 = Vec2::new(508.0, 98.0);

fn art(name: &str) -> String {
    format!("data/login/flash/{name}.png")
}

/// The lower bar drawn `scale` times its size, its bottom and middle kept.
#[derive(Clone, Copy)]
pub struct Low {
    pub scale: f32,
}

impl Low {
    pub fn point(self, p: Vec2) -> Vec2 {
        Vec2::new(
            512.0 + (p.x - 512.0) * self.scale,
            768.0 - (768.0 - p.y) * self.scale,
        )
    }

    pub fn rect(self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let at = self.point(Vec2::new(x, y));
        [at.x, at.y, w * self.scale, h * self.scale]
    }

    /// Where on the movie's stage a point of the screen is.
    pub fn back(self, p: Vec2) -> Vec2 {
        Vec2::new(
            512.0 + (p.x - 512.0) / self.scale,
            768.0 - (768.0 - p.y) / self.scale,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Email,
    Password,
    Save,
    Clear,
    Language,
    Register,
    Forgot,
}

/// What the player decided.
pub enum Outcome {
    SignIn {
        email: String,
        password: String,
        remember: bool,
    },
    SignOut,
    /// Signed in, whether the login is kept.
    Remember(bool),
    /// The next language, please.
    Language,
    /// The website's page that makes accounts.
    Register,
    /// Its page for a lost password.
    Forgot,
}

pub struct Panel {
    email: TextInput,
    password: TextInput,
    /// Set once signed in: the panel then shows the account, and its clear button signs out.
    pub signed_in: bool,
    /// Typing goes to the password, else to the e-mail.
    on_password: bool,
    remember: bool,
    /// What went wrong, by its key in `text.toml`.
    note: String,
    /// The pointer on the movie's stage.
    mouse: Vec2,
    press: Option<Hit>,
    /// Set when a button was clicked, for its sound.
    pub clicked: bool,
}

fn typed_email(email: &str) -> TextInput {
    let mut field = TextInput::new(EMAIL_LIMIT);
    field.insert(email);
    field
}

impl Panel {
    pub fn new(email: &str, note: &str) -> Self {
        Self {
            email: typed_email(email),
            password: TextInput::new(PASSWORD_LIMIT),
            signed_in: false,
            on_password: !email.is_empty(),
            remember: true,
            note: note.into(),
            mouse: Vec2::splat(-1.0),
            press: None,
            clicked: false,
        }
    }

    /// Signed in as `email`, remembered or not.
    pub fn sign_in(&mut self, email: &str, remember: bool) {
        self.email = typed_email(email);
        self.password.clear();
        self.remember = remember;
        self.signed_in = true;
        self.note.clear();
    }

    /// Back to the fields, the e-mail kept, saying why.
    pub fn sign_out(&mut self, note: &str) {
        self.signed_in = false;
        self.password.clear();
        self.on_password = !self.email.text.is_empty();
        self.remember = true;
        self.note = note.into();
    }

    /// What went wrong, under the panel.
    pub fn refused(&mut self, why: &str) {
        self.note = why.into();
        if !self.signed_in {
            self.password.clear();
            self.on_password = !self.email.text.is_empty();
        }
    }

    pub fn clear_note(&mut self) {
        self.note.clear();
    }

    fn hit(&self, p: Vec2) -> Option<Hit> {
        let fields = [
            (Hit::Email, EMAIL),
            (Hit::Password, PASSWORD),
            (Hit::Register, REGISTER),
            (Hit::Forgot, FORGOT),
        ];
        let buttons = [
            (Hit::Save, SAVE),
            (Hit::Clear, CLEAR),
            (Hit::Language, LANGUAGE),
        ];
        let shown = if self.signed_in { &[][..] } else { &fields[..] };
        shown
            .iter()
            .chain(&buttons)
            .find(|(_, r)| inside(p, *r))
            .map(|(h, _)| *h)
    }

    /// Whether the pointer is on the panel's controls.
    pub fn over(&self) -> bool {
        self.hit(self.mouse).is_some()
    }

    /// The pointer, on the movie's stage.
    pub fn mouse_move(&mut self, p: Vec2) {
        self.mouse = p;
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
                if self.signed_in {
                    return Some(Outcome::Remember(self.remember));
                }
            }
            Hit::Register => {
                self.clicked = true;
                return Some(Outcome::Register);
            }
            Hit::Forgot => {
                self.clicked = true;
                return Some(Outcome::Forgot);
            }
            Hit::Language => {
                self.clicked = true;
                return Some(Outcome::Language);
            }
            Hit::Clear if self.signed_in => {
                self.clicked = true;
                return Some(Outcome::SignOut);
            }
            Hit::Clear => {
                self.clicked = true;
                self.email.clear();
                self.password.clear();
                self.note.clear();
                self.on_password = false;
            }
        }
        None
    }

    /// Lets the player in with what's typed, or puts the cursor where something is missing.
    fn submit(&mut self) -> Option<Outcome> {
        if self.email.text.trim().is_empty() {
            self.on_password = false;
            return None;
        }
        if self.password.text.is_empty() {
            self.on_password = true;
            return None;
        }
        self.note.clear();
        Some(Outcome::SignIn {
            email: self.email.text.trim().into(),
            password: self.password.text.clone(),
            remember: self.remember,
        })
    }

    /// A key while signed out: Tab moves between the fields and Return signs in.
    pub fn key(&mut self, key: KeyCode, text: Option<&str>) -> Option<Outcome> {
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.clicked = true;
                return self.submit();
            }
            KeyCode::Tab => self.on_password = !self.on_password,
            _ => {
                let field = if self.on_password {
                    &mut self.password
                } else {
                    &mut self.email
                };
                if !field.edit_key(key) {
                    field.insert(text.unwrap_or_default());
                }
            }
        }
        None
    }

    /// Draws the panel `down` below its place, through `low`; `opened` times the caret.
    pub fn draw(&self, pen: &mut Pen, font: &Font, low: Low, down: f32, now: f64, opened: f64) {
        let k = low.scale;
        let at = |r: [f32; 4]| low.rect([r[0], r[1] + down, r[2], r[3]]);
        let p = low.point(PANEL + Vec2::new(0.0, down));
        let size = PANEL_SIZE * k;
        pen.stretch(PANEL_ART, [p.x, p.y, size.x, size.y], 1.0);
        let server = data::text("server_name");
        let hidden = |s: &str| "•".repeat(s.chars().count());
        let dots = hidden(&self.password.text);
        let caret = if self.on_password {
            hidden(&self.password.text[..self.password.cursor]).len()
        } else {
            self.email.cursor
        };
        let rows = if self.signed_in {
            [
                ("login_email", EMAIL, self.email.text.as_str(), false),
                ("login_server", PASSWORD, server, false),
            ]
        } else {
            [
                (
                    "login_email",
                    EMAIL,
                    self.email.text.as_str(),
                    !self.on_password,
                ),
                ("login_password", PASSWORD, dots.as_str(), self.on_password),
            ]
        };
        let size = TEXT * k;
        for (key, r, text, focused) in rows {
            let [x, y, w, h] = at(r);
            let label = data::text(key);
            let edge = low.point(Vec2::new(LABEL_RIGHT, 0.0)).x;
            let ly = y + h / 2.0 - 9.0 * k;
            // A long one shrinks to stay in the panel.
            let room = (LABEL_RIGHT - LABEL_LEFT) * k;
            let fit = size * (room / font.width(label, size)).min(1.0);
            let lx = edge - font.width(label, fit);
            font.draw(pen.gfx, pen.f, label, Vec2::new(lx, ly), fit, GOLD, pen.dpi);
            // As much of what's typed as fits, its start first unless the caret is further.
            let room = w - 10.0 * k;
            let caret = if focused { caret } else { 0 };
            let (mut from, mut to) = (0, text.len());
            while font.width(&text[from..caret], size) > room {
                from += text[from..].chars().next().map_or(0, char::len_utf8);
            }
            while font.width(&text[from..to], size) > room {
                to -= text[..to].chars().next_back().map_or(0, char::len_utf8);
            }
            let pos = Vec2::new(x + 4.0 * k, ly);
            font.draw(pen.gfx, pen.f, &text[from..to], pos, size, INK, pen.dpi);
            if focused && ((now - opened) / 500.0) as i64 % 2 == 0 {
                let caret = pos.x + font.width(&text[from..caret], size) + 1.0;
                pen.f.quad(
                    "white",
                    Vec2::new(caret, y + 5.0 * k),
                    Vec2::new(1.0, h - 10.0 * k),
                    [0.0, 0.0, 1.0, 1.0],
                    INK,
                );
            }
        }
        let over = self.hit(self.mouse);
        for (hit, r, name) in [(Hit::Save, SAVE, "save"), (Hit::Clear, CLEAR, "clear")] {
            let on = over == Some(hit);
            let pressed = self.press == Some(hit) && on || hit == Hit::Save && self.remember;
            let picture = if pressed {
                format!("{name}_down")
            } else if on {
                format!("{name}_over")
            } else {
                name.to_string()
            };
            let [x, y, _, _] = at(r);
            if let Some(size) = pen.size(&art(&picture)) {
                pen.stretch(&art(&picture), [x, y, size.x * k, size.y * k], 1.0);
            }
        }
        let mut words = vec![(Hit::Language, LANGUAGE, data::lang().name())];
        if !self.signed_in {
            words.push((Hit::Register, REGISTER, data::text("login_register")));
            words.push((Hit::Forgot, FORGOT, data::text("login_forgot")));
        }
        for (hit, r, word) in words {
            let [x, y, w, h] = at(r);
            // The two left of the panel end together beside it.
            let along = if hit == Hit::Language { 0.5 } else { 1.0 };
            let pos = Vec2::new(
                x + (w - font.width(word, size)) * along,
                y + h / 2.0 - 9.0 * k,
            );
            let ink = if over == Some(hit) { INK } else { GOLD };
            font.draw(pen.gfx, pen.f, word, pos, size, ink, pen.dpi);
        }
        // The movie's tips for its two buttons, over them.
        let tip = match over {
            Some(Hit::Save) => Some((data::text("login_remember"), SAVE)),
            Some(Hit::Clear) if self.signed_in => Some((data::text("login_sign_out"), CLEAR)),
            Some(Hit::Clear) => Some((data::text("login_clear"), CLEAR)),
            _ => None,
        };
        if let Some((tip, r)) = tip {
            let [x, y, w, _] = at(r);
            let tw = font.width(tip, 13.0) + 12.0;
            let at = Vec2::new(x + w / 2.0 - tw / 2.0, y - 24.0);
            pen.stretch("", [at.x, at.y, tw, 20.0], 0.75);
            font.draw(
                pen.gfx,
                pen.f,
                tip,
                at + Vec2::new(6.0, 2.0),
                13.0,
                INK,
                pen.dpi,
            );
        }
        if !self.note.is_empty() {
            let note = net::Line::new(&*self.note).say();
            pen.paragraphs(font, &note, at(NOTE), TEXT * k, GOLD, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_asks_for_what_is_missing_then_lets_in() {
        let mut ui = Panel::new("", "");
        assert!(ui.key(KeyCode::Enter, None).is_none());
        assert!(!ui.on_password);
        ui.key(KeyCode::KeyA, Some("a@bco"));
        ui.key(KeyCode::ArrowLeft, None);
        ui.key(KeyCode::ArrowLeft, None);
        ui.key(KeyCode::KeyA, Some("."));
        assert!(ui.key(KeyCode::Enter, None).is_none());
        assert!(ui.on_password);
        ui.key(KeyCode::KeyA, Some("secret"));
        ui.key(KeyCode::Backspace, None);
        let Some(Outcome::SignIn {
            email,
            password,
            remember,
        }) = ui.key(KeyCode::Enter, None)
        else {
            panic!("no login");
        };
        assert_eq!((email.as_str(), password.as_str()), ("a@b.co", "secre"));
        assert!(remember);
        ui.refused("wrong_password");
        assert!(ui.password.text.is_empty() && ui.on_password);
    }

    fn click(ui: &mut Panel, r: [f32; 4]) -> Option<Outcome> {
        ui.mouse_move(Vec2::new(r[0] + r[2] / 2., r[1] + r[3] / 2.));
        ui.mouse_down();
        ui.mouse_up()
    }

    #[test]
    fn a_remembered_email_waits_for_the_password_and_clear_empties_both() {
        let mut ui = Panel::new("a@b.co", "");
        assert!(ui.on_password);
        ui.key(KeyCode::KeyA, Some("secret"));
        assert!(click(&mut ui, SAVE).is_none());
        assert!(click(&mut ui, CLEAR).is_none());
        assert!(!ui.remember);
        assert!(ui.email.text.is_empty() && ui.password.text.is_empty() && !ui.on_password);
    }

    #[test]
    fn signed_in_the_fields_rest_save_toggles_and_clear_signs_out() {
        let mut ui = Panel::new("", "");
        ui.sign_in("a@b.co", true);
        assert!(click(&mut ui, EMAIL).is_none());
        assert!(matches!(
            click(&mut ui, SAVE),
            Some(Outcome::Remember(false))
        ));
        assert!(matches!(
            click(&mut ui, SAVE),
            Some(Outcome::Remember(true))
        ));
        assert!(matches!(click(&mut ui, CLEAR), Some(Outcome::SignOut)));
        ui.sign_out("");
        assert!(!ui.signed_in && ui.on_password && ui.email.text == "a@b.co");
    }
}
