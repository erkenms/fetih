//! The account panel on the first screen's lower bar, after the Windows client's Flash login
//! (`data/main/flash/loginFlash.swf`): an e-mail and a password, or once signed in, the
//! account and the server. Its places are the movie's on its 1024 × 768 stage; the screen
//! draws the bar smaller, through `Low`.

use glam::Vec2;
use winit::keyboard::KeyCode;

use crate::create::{GOLD, Pen, inside};
use crate::kit::{self, BRASS_DARK, WHOLE};
use crate::panel::TRACK;
use crate::select::Outcome;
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
/// Beside the password, under the two round buttons.
const SIGN: [f32; 4] = [629.0, 675.0, 88.0, 25.0];
/// The rest stand in the bar's two corners, this far from the screen's edge.
const EDGE: f32 = 30.0;
const ROW: [f32; 2] = [706.0, 28.0];
/// Between two of a kind, and between the music and the languages.
const GAP: f32 = 18.0;
const APART: f32 = 48.0;
/// The client's radio button, and its room before the word.
const RADIO: f32 = 16.0;
const RADIO_ROOM: f32 = 21.0;
const RADIO_OFF: &str = "data/interface/style01/faction/radio_button1pic.dds";
/// The original's red dot before a link.
const DOT: &str = "art/login_dot.png";
const RADIO_ON: &str = "data/interface/style01/faction/radio_button2pic.dds";
const HORN: f32 = 27.0;
const MUSIC: f32 = 120.0;
const KNOB: Vec2 = Vec2::new(19.0, 25.0);
const NOTE: [f32; 4] = [396.0, 706.0, 236.0, 60.0];
const EMAIL_LIMIT: usize = 254;
/// The website's `maxlength` too, or a longer one made there would never open the game.
const PASSWORD_LIMIT: usize = 256;
const INK: [f32; 4] = [1.0, 0.96, 0.86, 1.0];
const TEXT: f32 = 15.0;

pub const PANEL_ART: &str = "art/hero_panel.png";
const PANEL_SIZE: Vec2 = Vec2::new(508.0, 98.0);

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
    Sign,
    Horn,
    Music,
    Language(data::Lang),
    Register,
    Forgot,
    Browser,
}

pub struct Panel {
    email: TextInput,
    password: TextInput,
    /// Set once signed in: the panel then shows the account.
    pub signed_in: bool,
    /// Typing goes to the password, else to the e-mail.
    on_password: bool,
    remember: bool,
    /// How loud the music is, in percent.
    pub music: u8,
    /// What went wrong, by its key in `text.toml`.
    note: String,
    /// The pointer on the movie's stage.
    mouse: Vec2,
    /// The screen's left and right edges there, and how wide the corners' words are, as drawn.
    edges: [f32; 2],
    links: [f32; 3],
    langs: [f32; data::Lang::ALL.len()],
    /// The music's level before the horn silenced it.
    loud: u8,
    press: Option<Hit>,
    /// Set when a button was clicked, for its sound.
    pub clicked: bool,
}

impl Panel {
    pub fn new(email: &str, note: &str) -> Self {
        Self {
            email: TextInput::with(EMAIL_LIMIT, email),
            password: TextInput::new(PASSWORD_LIMIT),
            signed_in: false,
            on_password: !email.is_empty(),
            remember: true,
            music: 100,
            note: note.into(),
            mouse: Vec2::splat(-1.0),
            edges: [0.0, 1024.0],
            links: [80.0; 3],
            langs: [50.0; data::Lang::ALL.len()],
            loud: 100,
            press: None,
            clicked: false,
        }
    }

    /// Signed in as `email`, remembered or not.
    pub fn sign_in(&mut self, email: &str, remember: bool) {
        self.email = TextInput::with(EMAIL_LIMIT, email);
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
            if !matches!(why, "cant_connect" | "busy") {
                self.password.clear();
            }
            self.on_password = !self.email.text.is_empty();
        }
    }

    pub fn clear_note(&mut self) {
        self.note.clear();
    }

    /// What can be clicked now, and where.
    fn places(&self) -> Vec<(Hit, [f32; 4])> {
        let [y, h] = ROW;
        let mut places = vec![(Hit::Save, SAVE), (Hit::Clear, CLEAR)];
        if !self.signed_in {
            let left = self.edges[0] + EDGE;
            let [register, forgot, browser] = self.links.map(|word| RADIO_ROOM + word);
            places.extend([
                (Hit::Email, EMAIL),
                (Hit::Password, PASSWORD),
                (Hit::Sign, SIGN),
                (Hit::Register, [left, y, register, h]),
                (Hit::Forgot, [left + register + GAP, y, forgot, h]),
            ]);
            // In a browser the website's login is the game's already.
            if cfg!(not(target_arch = "wasm32")) {
                let left = left + register + forgot + 2.0 * GAP;
                places.push((Hit::Browser, [left, y, browser, h]));
            }
        }
        let mut right = self.edges[1] - EDGE;
        for (lang, word) in data::Lang::ALL.into_iter().zip(self.langs).rev() {
            let w = RADIO_ROOM + word;
            places.push((Hit::Language(lang), [right - w, y, w, h]));
            right -= w + GAP;
        }
        // Half the knob passes the track's ends.
        right -= APART - GAP + MUSIC + KNOB.x / 2.0;
        places.push((Hit::Music, [right, y, MUSIC + KNOB.x, h]));
        let horn = [right - 3.0 - HORN, y + (h - HORN) / 2.0, HORN, HORN];
        places.push((Hit::Horn, horn));
        places
    }

    /// The places by name for a controller, on the screen's stage; what is missing first.
    pub fn pad_places(&self, low: Low) -> Vec<(String, [f32; 4])> {
        let mut places = self.places();
        let first = match (self.email.text.is_empty(), self.password.text.is_empty()) {
            (true, _) => Hit::Email,
            (_, true) => Hit::Password,
            _ => Hit::Sign,
        };
        places.sort_by_key(|&(hit, _)| hit != first);
        let named = |(hit, r): (Hit, [f32; 4])| {
            let r = match hit {
                Hit::Music => {
                    let along = MUSIC * f32::from(self.music) / 100.0;
                    [r[0] + along, r[1], KNOB.x, r[3]]
                }
                _ => r,
            };
            (format!("{hit:?}"), low.rect(r))
        };
        places.into_iter().map(named).collect()
    }

    /// Whether a password is still to be typed.
    pub fn wants(&self) -> bool {
        !self.signed_in && self.password.text.is_empty()
    }

    /// Moves the music's slider a notch; its level then.
    pub fn nudge(&mut self, by: f32) -> u8 {
        self.music = self.music.saturating_add_signed(by as i8 * 5).min(100);
        self.music
    }

    fn hit(&self, p: Vec2) -> Option<Hit> {
        let mut places = self.places().into_iter();
        places.find(|(_, r)| inside(p, *r)).map(|(h, _)| h)
    }

    /// Whether the login is to be kept.
    pub fn remembers(&self) -> bool {
        self.remember
    }

    pub fn email(&self) -> &str {
        &self.email.text
    }

    /// The music's level while its slider is held, if the pointer changed it.
    pub fn slide(&mut self) -> Option<u8> {
        if self.press != Some(Hit::Music) {
            return None;
        }
        let mut places = self.places().into_iter();
        let (_, [x, ..]) = places.find(|(h, _)| *h == Hit::Music)?;
        let along = (self.mouse.x - x - KNOB.x / 2.0) / MUSIC;
        let music = (along.clamp(0.0, 1.0) * 100.0).round() as u8;
        (std::mem::replace(&mut self.music, music) != music).then_some(music)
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
        self.clicked |= !matches!(pressed, Hit::Email | Hit::Password | Hit::Music);
        match pressed {
            Hit::Email => self.on_password = false,
            Hit::Password => self.on_password = true,
            Hit::Save => {
                self.remember = !self.remember;
                return self.signed_in.then_some(Outcome::Remember(self.remember));
            }
            Hit::Music => {}
            Hit::Horn => {
                if self.music > 0 {
                    self.loud = self.music;
                    self.music = 0;
                } else {
                    self.music = self.loud;
                }
                return Some(Outcome::Music(self.music));
            }
            Hit::Register => return Some(Outcome::Register),
            Hit::Forgot => return Some(Outcome::Forgot),
            Hit::Browser => return Some(Outcome::Browser),
            Hit::Language(lang) => return Some(Outcome::Language(lang)),
            Hit::Sign => return self.submit(),
            Hit::Clear => {
                self.email.clear();
                self.password.clear();
                self.note.clear();
                self.on_password = false;
                return self.signed_in.then_some(Outcome::SignOut);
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
    pub fn draw(
        &mut self,
        pen: &mut Pen,
        font: &Font,
        low: Low,
        span: [f32; 2],
        down: f32,
        now: f64,
        opened: f64,
        alpha: f32,
    ) {
        let wide = |word: &str| font.width(word, TEXT * low.scale) / low.scale;
        self.edges = span.map(|x| low.back(Vec2::new(x, 0.0)).x);
        self.links =
            ["login_register", "login_forgot", "login_browser"].map(|word| wide(data::text(word)));
        self.langs = data::Lang::ALL.map(|lang| wide(lang.name()));
        if alpha <= 0.0 {
            return;
        }
        let fade = |[r, g, b, a]: [f32; 4]| [r, g, b, a * alpha];
        let k = low.scale;
        let at = |r: [f32; 4]| low.rect([r[0], r[1] + down, r[2], r[3]]);
        let p = low.point(PANEL + Vec2::new(0.0, down));
        let size = PANEL_SIZE * k;
        pen.stretch(PANEL_ART, [p.x, p.y, size.x, size.y], alpha);
        let server = data::text("server_name");
        let hidden = |s: &str| "•".repeat(s.chars().count());
        let dots = hidden(&self.password.text);
        let caret = if self.on_password {
            hidden(&self.password.text[..self.password.cursor]).len()
        } else {
            self.email.cursor
        };
        let typing = !self.signed_in;
        let second = if typing {
            ("login_password", PASSWORD, dots.as_str(), self.on_password)
        } else {
            ("login_server", PASSWORD, server, false)
        };
        let email = self.email.text.as_str();
        let first = ("login_email", EMAIL, email, typing && !self.on_password);
        let size = TEXT * k;
        // The longer label shrinks both to stay in the panel.
        let widest = [first, second].map(|(key, ..)| font.width(data::text(key), size));
        let room = (LABEL_RIGHT - LABEL_LEFT) * k;
        let fit = size * (room / widest[0].max(widest[1])).min(1.0);
        for (key, r, text, focused) in [first, second] {
            let [x, y, w, h] = at(r);
            let label = data::text(key);
            let edge = low.point(Vec2::new(LABEL_RIGHT, 0.0)).x;
            let ly = y + h / 2.0 - 9.0 * k;
            let lx = edge - font.width(label, fit);
            let low = ly + (size - fit) / 2.0;
            pen.text(font, label, Vec2::new(lx, low), fit, fade(GOLD));
            // As much of what's typed as fits, its start first unless the caret is further.
            let room = w - 10.0 * k;
            let caret = if focused { caret } else { 0 };
            let shown = font.window(text, caret, size, room);
            let from = shown.start;
            let pos = Vec2::new(x + 4.0 * k, ly);
            pen.text(font, &text[shown], pos, size, fade(INK));
            if focused && ((now - opened) / 500.0) as i64 % 2 == 0 {
                let caret = pos.x + font.width(&text[from..caret], size) + 1.0;
                let bar = Vec2::new(1.0, h - 10.0 * k);
                (pen.f).quad(
                    "white",
                    Vec2::new(caret, y + 5.0 * k),
                    bar,
                    WHOLE,
                    fade(INK),
                );
            }
        }
        let over = self.hit(self.mouse);
        let icons = [(Hit::Save, SAVE, "save"), (Hit::Clear, CLEAR, "clear")];
        for (hit, r, name) in icons {
            let on = over == Some(hit);
            let lit = on || hit == Hit::Save && self.remember;
            let look = if lit { "_over" } else { "" };
            let picture = format!("data/login/flash/{name}{look}.png");
            let [x, y, _, _] = at(r);
            if let Some(size) = pen.size(&picture) {
                pen.stretch(&picture, [x, y, size.x * k, size.y * k], alpha);
            }
        }
        let sign = data::text("login_sign_in");
        for (hit, r) in self.places() {
            let [x, y, w, h] = at(r);
            let on = over == Some(hit);
            let ink = if on { INK } else { GOLD };
            let middle = y + h / 2.0;
            let (word, mark) = match hit {
                Hit::Register => (data::text("login_register"), DOT),
                Hit::Forgot => (data::text("login_forgot"), DOT),
                Hit::Browser => (data::text("login_browser"), DOT),
                Hit::Language(lang) if lang == data::lang() => (lang.name(), RADIO_ON),
                Hit::Language(lang) => (lang.name(), RADIO_OFF),
                Hit::Sign => {
                    let look = if on { "_on" } else { "" };
                    let picture = format!("art/hero_button{look}.png");
                    pen.frame(&picture, Vec2::new(120.0, 30.0), 6.0, [x, y, w, h], alpha);
                    let px = font.fit(sign, w - 14.0, size);
                    pen.center(font, sign, x + w / 2.0, middle - px * 0.62, px, fade(ink));
                    continue;
                }
                Hit::Horn => {
                    // A wave more for each third.
                    let waves = self.music.div_ceil(34);
                    let picture = format!("art/login_sound_{waves}.png");
                    pen.stretch(&picture, [x, y, w, h], alpha);
                    continue;
                }
                Hit::Music => {
                    let (knob, track) = (KNOB * k, MUSIC * k);
                    let left = x + knob.x / 2.0;
                    let along = track * f32::from(self.music) / 100.0;
                    for (inset, w, color) in [
                        (0.0, track, BRASS_DARK),
                        (1.0, track, kit::BLACK),
                        (1.0, along, TRACK),
                    ] {
                        let at = Vec2::new(left + inset, middle - 3.0 + inset);
                        let size = Vec2::new((w - 2.0 * inset).max(0.0), 6.0 - 2.0 * inset);
                        pen.f.quad("white", at, size, WHOLE, fade(color));
                    }
                    let knob = [x + along, middle - knob.y / 2.0, knob.x, knob.y];
                    pen.stretch("art/slider_knob.png", knob, alpha);
                    continue;
                }
                Hit::Email | Hit::Password | Hit::Save | Hit::Clear => continue,
            };
            let dot = RADIO * k;
            pen.stretch(mark, [x, middle - dot / 2.0, dot, dot], alpha);
            let pos = Vec2::new(x + RADIO_ROOM * k, middle - 9.0 * k);
            pen.text(font, word, pos, size, fade(ink));
        }
        // The movie's tips for its two buttons, over them.
        let tip = match over {
            Some(Hit::Save) => Some(("login_remember", SAVE)),
            Some(Hit::Clear) => Some(("login_clear", CLEAR)),
            _ => None,
        };
        if let Some((tip, r)) = tip {
            let tip = data::text(tip);
            let [x, y, w, _] = at(r);
            let tw = font.width(tip, 13.0) + 12.0;
            let at = Vec2::new(x + w / 2.0 - tw / 2.0, y - 24.0);
            pen.stretch("", [at.x, at.y, tw, 20.0], 0.75 * alpha);
            pen.text(font, tip, at + Vec2::new(6.0, 2.0), 13.0, fade(INK));
        }
        if !self.note.is_empty() {
            let note = net::Line::new(&*self.note).say();
            pen.paragraphs(font, &note, at(NOTE), TEXT * k, fade(GOLD), true);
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
        for kept in [false, true] {
            let saved = click(&mut ui, SAVE);
            assert!(matches!(saved, Some(Outcome::Remember(on)) if on == kept));
        }
        assert!(click(&mut ui, SIGN).is_none());
        assert!(matches!(click(&mut ui, CLEAR), Some(Outcome::SignOut)));
        assert!(ui.email().is_empty());
    }
}
