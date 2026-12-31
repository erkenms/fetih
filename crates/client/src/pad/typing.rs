//! The keyboard on the screen for what is typed with a controller.

use glam::Vec2;
use winit::keyboard::KeyCode;

use super::{CLEAR, Family, Key, Repeat, draw_key, next_place};
use crate::kit::{Look, Pen, Pill};
use crate::text::{Font, PX};
use crate::ui::Ui;

const ENGLISH: [&str; 4] = ["1234567890", "qwertyuiop", "asdfghjkl-", "zxcvbnm,.@"];
const TURKISH: [&str; 4] = [
    "1234567890.@",
    "qwertyuıopğü",
    "asdfghjklşi,",
    "zxcvbnmöç-_?",
];
const SIGNS: [&str; 4] = ["1234567890", "!?.,:;'\"()", "@#$%&*+-=/", "_~^`<>[]{}|\\"];

const CELL: Vec2 = Vec2::new(38.0, 27.0);
const GAP: f32 = 3.0;
const PAD: f32 = 14.0;
/// The keys under the letters, with the button that does the same from anywhere, and how many
/// letters wide they are of ten.
const FEET: [(Foot, Key, f32); 5] = [
    (Foot::Shift, Key::L2, 1.8),
    (Foot::Signs, Key::R2, 1.8),
    (Foot::Space, Key::North, 3.0),
    (Foot::Back, Key::West, 1.6),
    (Foot::Done, Key::Start, 1.8),
];

#[derive(Clone, Copy, PartialEq)]
enum Foot {
    Shift,
    Signs,
    Space,
    Back,
    Done,
}

/// What a press on it types: a key, or text.
pub(super) enum Typed {
    Key(KeyCode),
    Text(String),
    /// The player is done with it.
    Shut,
}

pub(super) struct Keyboard {
    /// The key it is on: its row, the feet last, and where in it.
    at: (usize, usize),
    shift: bool,
    signs: bool,
    repeat: Repeat,
    /// A button held goes on deleting or moving the cursor.
    held: Option<(Key, f64)>,
}

impl Keyboard {
    pub fn new() -> Self {
        Self {
            at: (1, 4),
            shift: false,
            signs: false,
            repeat: Repeat::default(),
            held: None,
        }
    }

    fn rows(&self) -> &'static [&'static str; 4] {
        match data::lang() {
            _ if self.signs => &SIGNS,
            data::Lang::Tr => &TURKISH,
            data::Lang::En => &ENGLISH,
        }
    }

    pub fn size() -> Vec2 {
        let columns = match data::lang() {
            data::Lang::Tr => 12.0,
            data::Lang::En => 10.0,
        };
        Vec2::new(columns, 5.0) * (CELL + GAP) - GAP + 2.0 * PAD
    }

    /// Every key and where it is on a board of `size`.
    fn keys(&self) -> Vec<((usize, usize), (Vec2, Vec2))> {
        let inner = Self::size().x - 2.0 * PAD;
        let mut keys = Vec::new();
        for (row, letters) in self.rows().iter().enumerate() {
            let count = letters.chars().count();
            let wide = (inner + GAP) / count as f32 - GAP;
            for column in 0..count {
                let at = Vec2::new(column as f32 * (wide + GAP), row as f32 * (CELL.y + GAP));
                keys.push(((row, column), (at + PAD, Vec2::new(wide, CELL.y))));
            }
        }
        let mut x = PAD;
        let shares: f32 = FEET.iter().map(|foot| foot.2).sum();
        let room = inner - GAP * (FEET.len() - 1) as f32;
        for (column, &(_, _, share)) in FEET.iter().enumerate() {
            let wide = room * share / shares;
            let at = Vec2::new(x, PAD + 4.0 * (CELL.y + GAP));
            keys.push(((4, column), (at, Vec2::new(wide, CELL.y))));
            x += wide + GAP;
        }
        keys
    }

    fn letter(&self, letter: char) -> String {
        match (self.shift, letter, data::lang()) {
            (false, ..) => letter.to_string(),
            (true, 'i', data::Lang::Tr) => "İ".into(),
            (true, 'ı', _) => "I".into(),
            (true, ..) => letter.to_uppercase().collect(),
        }
    }

    /// Whether the cross or the stick moved to another key.
    pub fn steer(&mut self, down: &[Key], stick: Vec2, now: f64) -> bool {
        let Some(way) = self.repeat.step(down, stick, now) else {
            return false;
        };
        let keys = self.keys();
        let Some(from) = keys.iter().find(|key| key.0 == self.at) else {
            self.at = (1, 4);
            return true;
        };
        let places = keys.iter().enumerate();
        let places = places.filter(|(_, key)| way.x == 0.0 || key.0.0 == self.at.0);
        let to =
            next_place(from.1, way, CLEAR, places.map(|(i, key)| (i, key.1))).map(|i| keys[i].0);
        // Past the end of a row it goes on at its other end.
        let to = to.unwrap_or_else(|| {
            let mut row = keys.iter().filter(|key| key.0.0 == self.at.0);
            let end = match way.x {
                x if x > 0.0 => row.next(),
                x if x < 0.0 => row.next_back(),
                _ => None,
            };
            end.map_or(self.at, |key| key.0)
        });
        std::mem::replace(&mut self.at, to) != to
    }

    pub fn press(&mut self, key: Key, now: f64) -> Option<Typed> {
        let foot = match key {
            Key::South if self.at.0 < 4 => {
                let letter = self.rows()[self.at.0].chars().nth(self.at.1)?;
                let text = self.letter(letter);
                self.shift = false;
                return Some(Typed::Text(text));
            }
            Key::South => FEET[self.at.1].0,
            Key::East => return Some(Typed::Shut),
            // As on a keyboard: the other field, or whom the line goes to.
            Key::Select => return Some(Typed::Key(KeyCode::Tab)),
            Key::L1 | Key::R1 => {
                self.held = Some((key, now + Repeat::FIRST_MS));
                return Self::moves(key);
            }
            _ => FEET.iter().find(|foot| foot.1 == key)?.0,
        };
        match foot {
            Foot::Shift => self.shift = !self.shift,
            Foot::Signs => {
                self.signs = !self.signs;
                let last = self.rows().get(self.at.0).map(|row| row.chars().count());
                self.at.1 = last.map_or(self.at.1, |count| self.at.1.min(count - 1));
            }
            Foot::Space => return Some(Typed::Text(" ".into())),
            Foot::Back => {
                self.held = Some((key, now + Repeat::FIRST_MS));
                return Some(Typed::Key(KeyCode::Backspace));
            }
            Foot::Done => return Some(Typed::Key(KeyCode::Enter)),
        }
        None
    }

    fn moves(key: Key) -> Option<Typed> {
        Some(Typed::Key(match key {
            Key::L1 => KeyCode::ArrowLeft,
            Key::R1 => KeyCode::ArrowRight,
            _ => KeyCode::Backspace,
        }))
    }

    /// What a button that is still held does again.
    pub fn again(&mut self, down: &[Key], now: f64) -> Option<Typed> {
        let (key, due) = self.held.as_mut()?;
        if !down.contains(key) {
            self.held = None;
            return None;
        }
        if now < *due {
            return None;
        }
        *due = now + Repeat::THEN_MS;
        Self::moves(*key)
    }

    pub fn draw(&self, pen: &mut Pen, (font, pill): (&Font, &Pill), family: Family, at: Vec2) {
        Ui::draw_window(pen, at, Self::size());
        for (key, (place, size)) in self.keys() {
            let place = (at + place, size);
            let look = |lit: bool| if lit { Look::On } else { Look::Up };
            if key.0 < 4 {
                let letter = self.rows()[key.0].chars().nth(key.1).unwrap();
                pill.draw_in(pen, place, &self.letter(letter), look(key == self.at));
                continue;
            }
            let (foot, button, _) = FEET[key.1];
            let held = foot == Foot::Shift && self.shift || foot == Foot::Signs && self.signs;
            let look = if held && key != self.at {
                Look::Held
            } else {
                look(key == self.at)
            };
            let word = match foot {
                Foot::Shift => "Aa",
                Foot::Signs => "?!#",
                Foot::Space => "",
                Foot::Back => data::text("pad_delete"),
                Foot::Done => data::text("create_ok"),
            };
            pill.draw_in(pen, (place.0, size), "", look);
            let side = 18.0;
            let ink = if look == Look::On {
                crate::kit::BLACK
            } else {
                crate::kit::CREAM
            };
            let px = font.fit(word, size.x - side - 14.0, PX);
            let middle = place.0 + Vec2::new((size.x + side + 4.0) / 2.0, size.y / 2.0);
            let to = pen
                .f
                .snap_point(middle - font.ink_center(word, px, pen.dpi));
            pen.text(font, word, to, px, ink);
            let cap = place.0 + Vec2::new(5.0, (size.y - side) / 2.0);
            draw_key(pen, font, (button, family), cap, side);
        }
    }
}
