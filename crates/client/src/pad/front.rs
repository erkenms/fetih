//! A controller on the screens before the game: it goes from place to place there too, on their
//! 1024 × 768 stage.

use anyhow::Result;
use glam::Vec2;
use tq::cursor::CursorArt;
use winit::keyboard::KeyCode;

use super::typing::{Keyboard, Typed};
use super::{CLEAR, Input, Key, QUICK_MS, Repeat, draw_pointer, next_place};
use crate::Front;
use crate::create::inside;
use crate::gfx::{Frame, Gfx};
use crate::kit::Pen;

#[derive(Default)]
pub(crate) struct FrontPad {
    input: Input,
    down: Vec<Key>,
    point: Vec2,
    /// The place it is on; none while the right stick moves it freely.
    place: Option<String>,
    repeat: Repeat,
    keyboard: Option<Keyboard>,
    /// It holds a hero off its platform.
    lifts: bool,
    last: Option<(Key, f64)>,
    /// The keyboard came with the last press.
    fresh: bool,
    /// The last press went to the keyboard.
    typed: bool,
    /// A question or a menu is up.
    asks: bool,
    then: f64,
}

impl Front {
    pub(crate) fn pad_frame(&mut self, mut input: Input, now: f64) -> Result<()> {
        let keys = std::mem::take(&mut input.keys);
        let was = std::mem::replace(&mut self.pad.input, input).on;
        let passed = (now - std::mem::replace(&mut self.pad.then, now)).clamp(0.0, 100.0) as f32;
        if !self.pad.input.on {
            if was {
                self.pad.keyboard = None;
                self.pad_let_go(now)?;
                self.pad.down.clear();
            }
            return Ok(());
        }
        if !was {
            // The press that takes it up counts too.
            self.pad_point(0.0, now);
        }
        for &(key, down) in &keys {
            self.pad.down.retain(|&held| held != key);
            if down {
                self.pad.down.push(key);
                self.pad_press(key, now)?;
            }
        }
        if self.pad.keyboard.is_some() {
            return self.pad_types(now);
        }
        self.pad_point(passed, now);
        Ok(())
    }

    fn pad_let_go(&mut self, now: f64) -> Result<()> {
        if std::mem::take(&mut self.pad.lifts) {
            self.key(KeyCode::Escape, None, now)?;
            self.mouse_up(now)?;
            // Back to the hero, which jumps back too.
            self.pad.place = Some(String::new());
        }
        Ok(())
    }

    /// The places to go to now, the one to begin at first.
    fn pad_places(&self, now: f64) -> Vec<(String, [f32; 4])> {
        match (&self.create, &self.select) {
            (Some(create), _) => create.places(now),
            (None, Some(select)) => select.places(self.pad.lifts),
            _ => Vec::new(),
        }
    }

    fn pad_point(&mut self, passed: f32, now: f64) {
        let places = self.pad_places(now);
        let down = self.pad.down.clone();
        let step = self.pad.repeat.step(&down, self.pad.input.left, now);
        // The classes turn as with the arrow keys.
        if let (Some(way), Some(create)) = (step, &mut self.create)
            && way.y == 0.0
            && create.chooses()
        {
            let key = if way.x < 0.0 {
                KeyCode::ArrowLeft
            } else {
                KeyCode::ArrowRight
            };
            create.key(key, None, now);
        }
        if self.create.as_ref().is_some_and(|create| create.chooses()) {
            // The next page begins at its own first place.
            self.pad.place = Some(String::new());
            return;
        }
        let pad = &mut self.pad;
        let push = pad.input.right * pad.input.right.length();
        if push != Vec2::ZERO {
            pad.point = (pad.point + push * 0.7 * passed).clamp(Vec2::ZERO, crate::create::STAGE);
            pad.place = None;
        }
        let asks = (places.first())
            .is_some_and(|place| ["Cancel", "No", "Menu"].contains(&place.0.as_str()));
        if asks && !std::mem::replace(&mut pad.asks, asks) {
            pad.place = Some(String::new());
        }
        pad.asks = asks;
        let at = match &pad.place {
            Some(name) => places.iter().position(|place| place.0 == *name),
            None => places.iter().position(|place| inside(pad.point, place.1)),
        };
        let mut to = at.or((pad.place.is_some() || pad.point == Vec2::ZERO).then_some(0));
        let whole = |r: [f32; 4]| (Vec2::new(r[0], r[1]), Vec2::new(r[2], r[3]));
        if let Some(way) = step {
            if at.is_some_and(|i| places[i].0 == "Music")
                && way.y == 0.0
                && let Some(select) = &mut self.select
            {
                let music = select.panel.nudge(way.x);
                self.play_at(music);
                return;
            }
            let from = at.map_or((pad.point, Vec2::ZERO), |i| whole(places[i].1));
            let others = places.iter().enumerate().filter(|&(i, _)| Some(i) != at);
            let others = others.map(|(i, place)| (i, whole(place.1)));
            to = next_place(from, way, CLEAR, others).or(to);
        }
        if let Some((name, r)) = to.and_then(|i| places.get(i))
            && (pad.place.is_some() || step.is_some() || pad.point == Vec2::ZERO)
        {
            let (at, size) = whole(*r);
            let middle = at + size / 2.0;
            // A hero held swings along.
            let share = if pad.lifts {
                1.0 - (-passed / 70.0).exp()
            } else {
                1.0
            };
            pad.point += (middle - pad.point) * share;
            pad.place = Some(name.clone());
        }
        let point = pad.point;
        self.mouse_move(point, now);
    }

    fn pad_press(&mut self, key: Key, now: f64) -> Result<()> {
        let last = self.pad.last.replace((key, now));
        let quick = last.is_some_and(|(same, at)| same == key && now - at < QUICK_MS);
        self.pad.fresh &= quick;
        let typed = std::mem::replace(&mut self.pad.typed, self.pad.keyboard.is_some());
        let types = self.pad.keyboard.is_some() && !self.pad.fresh;
        let shut = typed && !types && key == Key::East;
        if quick && (shut || !types && matches!(key, Key::South | Key::Start)) {
            // Meant for the screen before, if this is another.
            self.pad.typed = shut;
            return Ok(());
        }
        if let Some(keyboard) = &mut self.pad.keyboard {
            let typed = keyboard.press(key, now);
            return self.pad_typed(typed, now);
        }
        let on = self.pad.place.clone().unwrap_or_else(|| {
            let mut places = self.pad_places(now).into_iter();
            let on = places.find(|place| inside(self.pad.point, place.1));
            on.map_or(String::new(), |place| place.0)
        });
        if self.create.as_ref().is_some_and(|create| create.chooses()) {
            match key {
                Key::South | Key::Start => return self.key(KeyCode::Enter, None, now),
                Key::East => return self.key(KeyCode::Escape, None, now),
                _ => {}
            }
        }
        match key {
            Key::South | Key::West if self.pad.lifts => {
                self.pad.lifts = false;
                self.mouse_up(now)?;
            }
            Key::South | Key::Start => {
                if matches!(on.as_str(), "Email" | "Password" | "Name") {
                    self.pad.keyboard = Some(Keyboard::new());
                    self.pad.fresh = true;
                }
                self.mouse_down(now);
                self.mouse_up(now)?;
            }
            Key::East if self.pad.lifts => self.pad_let_go(now)?,
            Key::East if self.create.is_some() || self.lobby.is_some() => {
                self.key(KeyCode::Escape, None, now)?;
            }
            Key::North => self.right_down(now),
            Key::West if on.starts_with("Hero ") && self.create.is_none() => {
                self.mouse_down(now);
                self.pad.point.y -= 14.0;
                let point = self.pad.point;
                self.mouse_move(point, now);
                self.pad.lifts = self.select().holds();
                if !self.pad.lifts {
                    // An empty platform.
                    self.mouse_up(now)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn pad_types(&mut self, now: f64) -> Result<()> {
        let Some(mut keyboard) = self.pad.keyboard.take() else {
            return Ok(());
        };
        keyboard.steer(&self.pad.down, self.pad.input.left, now);
        let typed = keyboard.again(&self.pad.down, now);
        self.pad.keyboard = Some(keyboard);
        self.pad_typed(typed, now)
    }

    fn pad_typed(&mut self, typed: Option<Typed>, now: f64) -> Result<()> {
        match typed {
            Some(Typed::Text(text)) => self.key(KeyCode::KeyA, Some(&text), now)?,
            Some(Typed::Key(KeyCode::Enter)) if self.create.is_some() => {
                self.pad.keyboard = None;
                self.pad.place = Some("Big".into());
            }
            Some(Typed::Key(KeyCode::Enter)) => {
                self.key(KeyCode::Enter, None, now)?;
                // It stays for the password that is still wanted.
                let wants = self.select.as_ref().is_some_and(|s| s.panel.wants());
                if wants {
                    self.pad.keyboard = Some(Keyboard::new());
                    self.pad.fresh = true;
                    self.pad.place = Some("Password".into());
                } else {
                    self.pad.keyboard = None;
                    self.pad.place = Some(String::new());
                }
            }
            Some(Typed::Key(code)) => self.key(code, None, now)?,
            Some(Typed::Shut) => self.pad.keyboard = None,
            None => {}
        }
        Ok(())
    }

    pub(crate) fn draw_pad(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        cursors: &[Option<CursorArt>],
        dpi: f32,
    ) {
        let (pad, Some(select)) = (&self.pad, &self.select) else {
            return;
        };
        if !pad.input.on || select.opens(pad.then) {
            return;
        }
        let pen = &mut Pen::new(gfx, f, dpi);
        if let Some(keyboard) = &pad.keyboard {
            let size = Keyboard::size();
            let at = Vec2::new((crate::create::STAGE.x - size.x) / 2.0, 590.0 - size.y).round();
            keyboard.draw(pen, select.fonts(), pad.input.family, at);
        } else if !self.create.as_ref().is_some_and(|create| create.chooses()) {
            draw_pointer(pen, cursors, (0, 0), pad.point);
        }
    }
}
