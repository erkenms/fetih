//! A game controller. It moves the same pointer and presses the same keys as a mouse and a
//! keyboard would, so whatever they can do it can do too: `play.rs` does so in the game, `front.rs`
//! on the screens before it, and `typing.rs` is its keyboard.

mod front;
mod play;
mod typing;

use glam::Vec2;
use serde::{Deserialize, Serialize};
use tq::cursor::CursorArt;
use tq::tex::Rgba;

pub(crate) use front::FrontPad;
pub(crate) use play::Pad;

use crate::kit::{self, Pen};
use crate::text::Font;

/// A button by where it is, as the makers print other letters on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) enum Key {
    South,
    East,
    West,
    North,
    L1,
    R1,
    L2,
    R2,
    L3,
    R3,
    Up,
    Down,
    Left,
    Right,
    Start,
    Select,
    /// What nothing is bound to.
    Unbound,
}

const KEYS: [(Key, &str); 16] = [
    (Key::South, "south"),
    (Key::East, "east"),
    (Key::West, "west"),
    (Key::North, "north"),
    (Key::L1, "l1"),
    (Key::R1, "r1"),
    (Key::L2, "l2"),
    (Key::R2, "r2"),
    (Key::L3, "l3"),
    (Key::R3, "r3"),
    (Key::Up, "up"),
    (Key::Down, "down"),
    (Key::Left, "left"),
    (Key::Right, "right"),
    (Key::Start, "start"),
    (Key::Select, "select"),
];

impl Key {
    /// The way a key of the cross points on the screen.
    fn way(self) -> Option<Vec2> {
        Some(match self {
            Key::Up => -Vec2::Y,
            Key::Down => Vec2::Y,
            Key::Left => -Vec2::X,
            Key::Right => Vec2::X,
            _ => return None,
        })
    }

    /// What is printed on it, or what it is called.
    pub fn word(self, family: Family) -> &'static str {
        use Family::*;
        let of = |xbox, playstation, nintendo| match family {
            Xbox => xbox,
            PlayStation => playstation,
            Nintendo => nintendo,
        };
        match self {
            Key::South => of("A", data::text("pad_cross"), "B"),
            Key::East => of("B", data::text("pad_circle"), "A"),
            Key::West => of("X", data::text("pad_square"), "Y"),
            Key::North => of("Y", data::text("pad_triangle"), "X"),
            Key::L1 => of("LB", "L1", "L"),
            Key::R1 => of("RB", "R1", "R"),
            Key::L2 => of("LT", "L2", "ZL"),
            Key::R2 => of("RT", "R2", "ZR"),
            Key::L3 => of("LS", "L3", "LS"),
            Key::R3 => of("RS", "R3", "RS"),
            Key::Up => "↑",
            Key::Down => "↓",
            Key::Left => "←",
            Key::Right => "→",
            Key::Start => of("Menu", "Options", "+"),
            Key::Select => of("View", "Create", "-"),
            Key::Unbound => "",
        }
    }
}

/// Whose letters and signs the buttons bear.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Family {
    #[default]
    Xbox,
    PlayStation,
    Nintendo,
}

/// What the controller did since it was last asked.
#[derive(Clone, Default)]
pub(crate) struct Input {
    /// The player's hands are on it, not on the mouse.
    pub on: bool,
    pub family: Family,
    /// Keys pressed (`true`) and let go, in order.
    pub keys: Vec<(Key, bool)>,
    /// The sticks, right and down positive, at most 1 long, zero at rest.
    pub left: Vec2,
    pub right: Vec2,
}

/// How far a stick leans before it counts, and where it counts as all the way: worn ones rest
/// off centre and no longer reach the rim.
const DEAD: f32 = 0.25;
const FULL: f32 = 0.95;

fn lean(raw: Vec2) -> Vec2 {
    let far = ((raw.length() - DEAD) / (FULL - DEAD)).clamp(0.0, 1.0);
    raw.normalize_or_zero() * far
}

/// The controllers plugged in. The one last touched is the player's.
#[derive(Default)]
pub(crate) struct Pads {
    #[cfg(not(target_arch = "wasm32"))]
    driver: Option<gilrs::Gilrs>,
    #[cfg(not(target_arch = "wasm32"))]
    chosen: Option<gilrs::GamepadId>,
    #[cfg(not(target_arch = "wasm32"))]
    shaking: Option<gilrs::ff::Effect>,
    down: Vec<Key>,
    /// A stick leans far: only as it begins to is it taken up.
    leans: bool,
    /// The last call gave a press.
    pressed: bool,
    now: Input,
}

impl Pads {
    #[cfg(target_arch = "wasm32")]
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn new() -> Self {
        // A trigger is a button once it is a third of the way down.
        let driver = gilrs::GilrsBuilder::new()
            .with_default_filters(false)
            .set_axis_to_btn(0.35, 0.25)
            .build();
        let driver = match driver {
            Ok(driver) | Err(gilrs::Error::NotImplemented(driver)) => Some(driver),
            Err(e) => {
                crate::fault::tell("pad_failed", e);
                None
            }
        };
        Self {
            driver,
            ..Self::default()
        }
    }

    /// What happened since the last call, up to the first press: what it opens or turns to is
    /// drawn, and gone to, before the next one counts, two frames later. Nothing while the window is
    /// `away` behind another.
    pub fn poll(&mut self, away: bool) -> Input {
        let on = self.now.on;
        self.hear();
        if away {
            self.let_go();
            self.now.on &= on;
        }
        let mut now = Input {
            keys: std::mem::take(&mut self.now.keys),
            ..self.now
        };
        if away {
            // Only what was let go.
            return Input {
                keys: now.keys.into_iter().filter(|key| !key.1).collect(),
                ..now
            };
        }
        let pressed = std::mem::take(&mut self.pressed);
        if now.on
            && let Some(first) = now.keys.iter().position(|key| key.1)
        {
            self.pressed = !pressed;
            self.now.keys = now.keys.split_off(first + usize::from(self.pressed));
        }
        now
    }

    /// The mouse or a key is used again; whether the player's hands were on it.
    pub fn rest(&mut self) -> bool {
        let on = std::mem::take(&mut self.now.on);
        if on {
            self.let_go();
        }
        on
    }

    /// Whether the player's hands are on it.
    pub fn on(&self) -> bool {
        self.now.on
    }

    /// Lets go of all: a button still down counts again only once pressed anew.
    fn let_go(&mut self) {
        let down = std::mem::take(&mut self.down);
        self.now
            .keys
            .extend(down.into_iter().map(|key| (key, false)));
        (self.now.left, self.now.right) = (Vec2::ZERO, Vec2::ZERO);
    }

    fn press(&mut self, key: Key, down: bool) {
        if down == self.down.contains(&key) {
            return;
        }
        if down {
            self.down.push(key);
            self.now.on = true;
        } else {
            self.down.retain(|&k| k != key);
        }
        self.now.keys.push((key, down));
    }

    fn tilt(&mut self, left: Vec2, right: Vec2) {
        (self.now.left, self.now.right) = (lean(left), lean(right));
        // A nudge of the table takes nobody off the mouse.
        let leans = self.now.left.length().max(self.now.right.length()) > 0.5;
        self.now.on |= leans && !self.leans;
        self.leans = leans;
    }

    /// A script's hands: `down KEY`, `up KEY`, `left X,Y`, `right X,Y`, `sony`, `nintendo`.
    pub fn script(&mut self, words: &str) -> anyhow::Result<()> {
        use anyhow::Context;
        let (what, rest) = words.split_once(' ').unwrap_or((words, ""));
        let key = || {
            let known = KEYS.iter().find(|(_, name)| *name == rest);
            known
                .map(|k| k.0)
                .with_context(|| format!("no button {rest}"))
        };
        let stick = || {
            let (x, y) = rest.split_once(',').context("a stick takes X,Y")?;
            anyhow::Ok(Vec2::new(x.trim().parse()?, y.trim().parse()?))
        };
        // The other stick stays as it leans.
        let kept = |lean: Vec2| lean.normalize_or_zero() * (DEAD + lean.length() * (FULL - DEAD));
        let (left, right) = (kept(self.now.left), kept(self.now.right));
        match what {
            "down" => self.press(key()?, true),
            "up" => self.press(key()?, false),
            "left" => self.tilt(stick()?, right),
            "right" => self.tilt(left, stick()?),
            "sony" => self.now.family = Family::PlayStation,
            "nintendo" => self.now.family = Family::Nintendo,
            "gone" => self.gone(),
            "mouse" => _ = self.rest(),
            _ => anyhow::bail!("unknown controller command {what}"),
        }
        Ok(())
    }

    /// It was unplugged, or its battery is empty: the mouse shows again.
    fn gone(&mut self) {
        self.let_go();
        self.now.on = false;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn hear(&mut self) {
        use gilrs::EventType::*;
        let Some(mut driver) = self.driver.take() else {
            return;
        };
        while let Some(event) = driver.next_event() {
            let ours = self.chosen == Some(event.id);
            let wakes = match event.event {
                ButtonPressed(button, _) => key_of(button).is_some(),
                AxisChanged(axis, by, _) => {
                    use gilrs::Axis::*;
                    let sticks = [
                        LeftStickX,
                        LeftStickY,
                        RightStickX,
                        RightStickY,
                        DPadX,
                        DPadY,
                    ];
                    sticks.contains(&axis) && by.abs() > 0.5
                }
                Disconnected if ours => {
                    self.chosen = None;
                    self.gone();
                    false
                }
                _ => false,
            };
            // Another one is taken up only while the first rests: some programs show one
            // controller as two, each press on both.
            let rests =
                self.down.is_empty() && self.now.left.length().max(self.now.right.length()) < 0.5;
            if wakes && !ours && (rests || self.chosen.is_none()) {
                self.let_go();
                self.chosen = Some(event.id);
                self.shaking = None;
                self.now.family = match driver.gamepad(event.id).vendor_id() {
                    Some(0x054c) => Family::PlayStation,
                    Some(0x057e) => Family::Nintendo,
                    _ => Family::Xbox,
                };
            }
            if self.chosen != Some(event.id) {
                continue;
            }
            match event.event {
                ButtonPressed(button, _) | ButtonReleased(button, _) => {
                    let down = matches!(event.event, ButtonPressed(..));
                    if let Some(key) = key_of(button) {
                        self.press(key, down);
                    }
                }
                // Some have a cross that is a stick.
                AxisChanged(axis @ (gilrs::Axis::DPadX | gilrs::Axis::DPadY), by, _) => {
                    let [less, more] = match axis {
                        gilrs::Axis::DPadX => [Key::Left, Key::Right],
                        _ => [Key::Down, Key::Up],
                    };
                    self.press(less, by < -0.5);
                    self.press(more, by > 0.5);
                }
                _ => {}
            }
        }
        if let Some(pad) = self.chosen.and_then(|id| driver.connected_gamepad(id)) {
            let stick = |x, y| Vec2::new(pad.value(x), -pad.value(y));
            use gilrs::Axis::*;
            let left = stick(LeftStickX, LeftStickY);
            self.tilt(left, stick(RightStickX, RightStickY));
        }
        self.driver = Some(driver);
    }

    /// The page says how the one last touched is held.
    #[cfg(target_arch = "wasm32")]
    fn hear(&mut self) {
        const ORDER: [Key; 16] = [
            Key::South,
            Key::East,
            Key::West,
            Key::North,
            Key::L1,
            Key::R1,
            Key::L2,
            Key::R2,
            Key::Select,
            Key::Start,
            Key::L3,
            Key::R3,
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
        ];
        let held = *crate::browser::PAD.lock().unwrap();
        let Some((family, buttons, [lx, ly, rx, ry])) = held else {
            if self.now.on {
                self.gone();
            }
            return;
        };
        self.now.family = match family {
            1 => Family::PlayStation,
            2 => Family::Nintendo,
            _ => Family::Xbox,
        };
        for (i, key) in ORDER.into_iter().enumerate() {
            self.press(key, buttons & (1 << i) != 0);
        }
        self.tilt(Vec2::new(lx, ly), Vec2::new(rx, ry));
    }

    /// Shakes the controller, `hard` from 0 to 1, for a moment.
    pub fn rumble(&mut self, hard: f32) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
            let (Some(driver), Some(id)) = (&mut self.driver, self.chosen) else {
                return;
            };
            if !driver.gamepad(id).is_ff_supported() {
                return;
            }
            if self.shaking.is_none() {
                let play_for = Ticks::from_ms(180);
                let scheduling = Replay {
                    play_for,
                    ..Default::default()
                };
                let of = |kind| BaseEffect {
                    kind,
                    scheduling,
                    ..Default::default()
                };
                let effect = EffectBuilder::new()
                    .add_effect(of(BaseEffectType::Strong { magnitude: 58_000 }))
                    .add_effect(of(BaseEffectType::Weak { magnitude: 40_000 }))
                    .repeat(gilrs::ff::Repeat::For(play_for))
                    .gamepads(&[id])
                    .finish(driver);
                self.shaking = effect.ok();
            }
            if let Some(shaking) = &self.shaking {
                // A controller that will not shake is no loss.
                let _ = shaking.set_gain(hard).and_then(|()| shaking.play());
            }
        }
        #[cfg(target_arch = "wasm32")]
        crate::browser::tell("rumble", &hard.to_string());
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn key_of(button: gilrs::Button) -> Option<Key> {
    use gilrs::Button::*;
    Some(match button {
        South => Key::South,
        East => Key::East,
        West => Key::West,
        North => Key::North,
        LeftTrigger => Key::L1,
        RightTrigger => Key::R1,
        LeftTrigger2 => Key::L2,
        RightTrigger2 => Key::R2,
        LeftThumb => Key::L3,
        RightThumb => Key::R3,
        DPadUp => Key::Up,
        DPadDown => Key::Down,
        DPadLeft => Key::Left,
        DPadRight => Key::Right,
        Start => Key::Start,
        Select => Key::Select,
        C | Z | Mode | Unknown => return None,
    })
}

/// How far `p` is from a box round the middle, its corners `round`, all in the picture's side.
fn outside(p: Vec2, half: Vec2, round: f32) -> f32 {
    let q = p.abs() - half + round;
    q.max(Vec2::ZERO).length() + q.max_element().min(0.0) - round
}

fn segment(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
    p.distance(a + (b - a) * along)
}

/// A button's picture but for its letters, which the font writes.
fn paint(key: Key, family: Family) -> Rgba {
    const SIDE: u32 = 64;
    const DISC: [f32; 3] = [22.0, 26.0, 34.0];
    const RIM: [f32; 3] = [122.0, 110.0, 76.0];
    let sign = family == Family::PlayStation;
    let cross = key.way();
    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for i in 0..SIDE * SIDE {
        let p = (Vec2::new((i % SIDE) as f32, (i / SIDE) as f32) + 0.5) / SIDE as f32 - 0.5;
        let far = match key {
            _ if cross.is_some() => {
                let arm = |half: Vec2| outside(p, half, 0.05);
                arm(Vec2::new(0.47, 0.17)).min(arm(Vec2::new(0.17, 0.47)))
            }
            Key::L1 | Key::R1 | Key::L2 | Key::R2 | Key::Start | Key::Select => {
                outside(p, Vec2::new(0.48, 0.36), 0.14)
            }
            _ => p.length() - 0.47,
        };
        let cover = |far: f32| (0.5 - far * SIDE as f32).clamp(0.0, 1.0);
        let mut rgb = glam::Vec3::from(DISC).lerp(RIM.into(), cover((far + 0.03).abs() - 0.025));
        let mut ink = |far: f32, color: [f32; 3]| rgb = rgb.lerp(color.into(), cover(far));
        let line = 0.035;
        if let Some(way) = cross {
            let arm = p - way * 0.3;
            ink(outside(arm, Vec2::splat(0.13), 0.03), [236.0, 226.0, 196.0]);
        }
        match key {
            Key::South if sign => {
                let far = segment(p.abs(), Vec2::ZERO, Vec2::splat(0.2));
                ink(far - line, [140.0, 176.0, 232.0]);
            }
            Key::East if sign => {
                ink((p.length() - 0.23).abs() - line, [236.0, 118.0, 112.0]);
            }
            Key::West if sign => {
                let far = outside(p, Vec2::splat(0.2), 0.02).abs();
                ink(far - line, [226.0, 150.0, 200.0]);
            }
            Key::North if sign => {
                let (top, foot) = (Vec2::new(0.0, -0.26), Vec2::new(0.24, 0.16));
                let q = Vec2::new(p.x.abs(), p.y);
                let base = segment(q, Vec2::new(0.0, foot.y), foot);
                ink(
                    segment(q, top, foot).min(base) - line,
                    [106.0, 204.0, 172.0],
                );
            }
            // Three lines, and two panes one behind the other.
            Key::Start if family != Family::Nintendo => {
                for y in [-0.14, 0.0, 0.14] {
                    let (a, b) = (Vec2::new(-0.2, y), Vec2::new(0.2, y));
                    ink(segment(p, a, b) - line, [236.0, 226.0, 196.0]);
                }
            }
            Key::Select if family != Family::Nintendo => {
                for (at, half) in [(-0.07, 0.13), (0.07, 0.13)] {
                    let pane = outside(p - Vec2::splat(at), Vec2::new(half + 0.03, half), 0.02);
                    ink(pane, DISC);
                    ink(pane.abs() - line * 0.8, [236.0, 226.0, 196.0]);
                }
            }
            _ => {}
        }
        pixels.extend([
            rgb.x as u8,
            rgb.y as u8,
            rgb.z as u8,
            (cover(far) * 255.0) as u8,
        ]);
    }
    Rgba {
        width: SIDE,
        height: SIDE,
        pixels,
    }
}

/// Draws a button `side` wide and high with its top left at `at`.
pub(crate) fn draw_key(
    pen: &mut Pen,
    font: &Font,
    (key, family): (Key, Family),
    at: Vec2,
    side: f32,
) {
    if key == Key::Unbound {
        return;
    }
    let name = format!("pad {family:?} {key:?}");
    if !pen.gfx.has(&name) {
        let picture = paint(key, family);
        pen.gfx.upload(&name, &picture);
    }
    pen.f
        .quad(&name, at, Vec2::splat(side), kit::WHOLE, [1.0; 4]);
    let face = matches!(key, Key::South | Key::East | Key::West | Key::North);
    let painted = key.way().is_some()
        || face && family == Family::PlayStation
        || matches!(key, Key::Start | Key::Select) && family != Family::Nintendo;
    if painted {
        return;
    }
    // The letters' colours are as Microsoft prints them.
    let ink = match key {
        Key::South if family == Family::Xbox => kit::rgb(132, 208, 96),
        Key::East if family == Family::Xbox => kit::rgb(238, 104, 90),
        Key::West if family == Family::Xbox => kit::rgb(96, 172, 240),
        Key::North if family == Family::Xbox => kit::rgb(244, 200, 80),
        _ => kit::CREAM,
    };
    let word = key.word(family);
    let px = font.fit(
        word,
        side * 0.8,
        side * if word.len() > 1 { 0.62 } else { 0.78 },
    );
    let middle = at + side / 2.0 - font.ink_center(word, px, pen.dpi);
    let to = pen.f.snap_point(middle);
    pen.text(font, word, to, px, ink);
}

/// Draws the game's own pointer at `at`: the system's does not follow a controller.
pub(crate) fn draw_pointer(
    pen: &mut Pen,
    cursors: &[Option<CursorArt>],
    (kind, frame): (usize, usize),
    at: Vec2,
) {
    let Some(art) = cursors.get(kind).and_then(Option::as_ref) else {
        return;
    };
    let shown = &art.frames[frame];
    let (width, height) = shown.image.dimensions();
    let name = format!("pointer {kind} {frame}");
    if !pen.gfx.has(&name) {
        let pixels = shown.image.as_raw().clone();
        let picture = Rgba {
            width,
            height,
            pixels,
        };
        pen.gfx.upload(&name, &picture);
    }
    let [x, y] = shown.hotspot.map(f32::from);
    let size = Vec2::new(width as f32, height as f32);
    pen.f
        .quad(&name, at - Vec2::new(x, y), size, kit::WHOLE, [1.0; 4]);
}

/// Presses of one button at most this far apart are quick.
const QUICK_MS: f64 = 280.0;

/// How far ahead a place lies at least for each step aside, to be straight enough that way.
const CLEAR: f32 = 0.4;

/// The place to go to from `from` the way `way` points: near, and straight ahead rather than
/// aside, within `cone`.
fn next_place(
    from: (Vec2, Vec2),
    way: Vec2,
    cone: f32,
    places: impl Iterator<Item = (usize, (Vec2, Vec2))>,
) -> Option<usize> {
    let across = Vec2::new(way.y.abs(), way.x.abs());
    let middle = |(at, size): (Vec2, Vec2)| at + size / 2.0;
    places
        .filter_map(|(i, to)| {
            let off = middle(to) - middle(from);
            // The room between the two boxes, along the way and across it.
            let room = (off.abs() - (from.1 + to.1) / 2.0).max(Vec2::ZERO);
            let (along, aside) = (room.dot(way.abs()), room.dot(across));
            let ahead = off.dot(way);
            (ahead > 1.0 && ahead > aside * cone).then(|| {
                let bent = off.abs().dot(across);
                (i, along + 2.5 * aside + 0.3 * bent + 0.05 * ahead)
            })
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// A way held down goes on by itself, first after a while and then quickly.
#[derive(Default)]
struct Repeat {
    way: Option<Vec2>,
    /// The last step came of holding on.
    again: bool,
    next: f64,
}

impl Repeat {
    const FIRST_MS: f64 = 340.0;
    const THEN_MS: f64 = 85.0;

    /// The step to take now, from the cross's held keys and a stick.
    fn step(&mut self, down: &[Key], stick: Vec2, now: f64) -> Option<Vec2> {
        let held = down.iter().rev().find_map(|key| key.way());
        // A stick pushed stays pushed a little while it comes back.
        let enough = if self.way.is_some() { 0.35 } else { 0.55 };
        let way = held.or_else(|| {
            let sideways = stick.x.abs() > stick.y.abs();
            let way = if sideways {
                Vec2::X * stick.x.signum()
            } else {
                Vec2::Y * stick.y.signum()
            };
            (stick.length() > enough).then_some(way)
        });
        if way != self.way {
            self.way = way;
            self.next = now + Self::FIRST_MS;
            self.again = false;
            return way;
        }
        if way.is_some() && now >= self.next {
            self.next = now + Self::THEN_MS;
            self.again = true;
            return way;
        }
        None
    }
}
