//! The hero creation screens, as the Mac client 1383 draws them natively (`CDlgRoleChoose`,
//! `CDlgRoleCreate` and their confirmation, `GUI.ini` dialogs 150, 151 and 801) with its
//! `data/role` art: a 1024 × 768 stage, widened with its backgrounds on wider screens. The
//! original steps its animations once a frame at 30 frames a second; here they run in time,
//! between those steps.

use std::collections::HashMap;

use glam::Vec2;
use tq::Vfs;
use winit::keyboard::KeyCode;

use crate::gfx::{Camera, Frame, Gfx};
use crate::kit::{self, WHOLE};
use crate::text::Font;
use crate::ui::TextInput;

/// The stage, in its own units.
pub const STAGE: Vec2 = Vec2::new(1024.0, 768.0);
/// One of the original's frames, in ms.
const TICK: f64 = 1000.0 / 30.0;
pub(crate) const GOLD: [f32; 4] = kit::rgb(0xdb, 0xa9, 0x4c);
const NAME_LIMIT: usize = 15;
/// A choice on the first screen: its art, its hit box (`150-1200`…`150-1213`), where its
/// picture is from the box's left, where its silhouette stands on the second screen, its class
/// (a first rank's profession) and whether it's a woman.
struct Role {
    key: &'static str,
    picture: &'static str,
    silhouette: &'static str,
    face: &'static str,
    rect: [f32; 4],
    nudge: f32,
    stand: [f32; 2],
    profession: u8,
    woman: bool,
}

#[rustfmt::skip]
const ROLES: [Role; 14] = [
    Role { key: "female_archer", picture: "image82", silhouette: "image156", face: "image34", rect: [150.0, 250.0, 120.0, 430.0], nudge: -80.0, stand: [10.0, 0.0], profession: 40, woman: true },
    Role { key: "male_archer", picture: "image100", silhouette: "image154", face: "image32", rect: [330.0, 330.0, 170.0, 350.0], nudge: -150.0, stand: [-20.0, 0.0], profession: 40, woman: false },
    Role { key: "female_taoist", picture: "image111", silhouette: "female_taoist_mask", face: "image26", rect: [540.0, 210.0, 160.0, 480.0], nudge: -70.0, stand: [50.0, 0.0], profession: 100, woman: true },
    Role { key: "male_taoist", picture: "image122", silhouette: "image146", face: "image24", rect: [740.0, 210.0, 170.0, 480.0], nudge: -70.0, stand: [0.0, 0.0], profession: 100, woman: false },
    Role { key: "female_warrior", picture: "image133", silhouette: "image160", face: "image38", rect: [1010.0, 210.0, 160.0, 500.0], nudge: -180.0, stand: [-10.0, 10.0], profession: 20, woman: true },
    Role { key: "male_warrior", picture: "image144", silhouette: "male_warrior_mask", face: "image36", rect: [1210.0, 210.0, 230.0, 500.0], nudge: -230.0, stand: [10.0, 10.0], profession: 20, woman: false },
    Role { key: "male_pirate", picture: "male_piratec", silhouette: "male_pirate_mask", face: "male_pirate_face", rect: [1490.0, 210.0, 200.0, 500.0], nudge: -130.0, stand: [-100.0, 50.0], profession: 70, woman: false },
    Role { key: "female_pirate", picture: "female_piratec", silhouette: "female_pirate_mask", face: "female_pirate_face", rect: [1760.0, 210.0, 180.0, 500.0], nudge: -70.0, stand: [0.0, 50.0], profession: 70, woman: true },
    Role { key: "monk", picture: "image155", silhouette: "monk_mask", face: "image44", rect: [1980.0, 190.0, 200.0, 500.0], nudge: -100.0, stand: [-40.0, 100.0], profession: 60, woman: false },
    Role { key: "saint", picture: "image177", silhouette: "image168", face: "image46", rect: [2230.0, 190.0, 190.0, 500.0], nudge: -130.0, stand: [-40.0, 100.0], profession: 60, woman: true },
    Role { key: "male_ninja", picture: "image166", silhouette: "image162", face: "image40", rect: [2470.0, 190.0, 200.0, 500.0], nudge: -70.0, stand: [0.0, 0.0], profession: 50, woman: false },
    Role { key: "female_ninja", picture: "image188", silhouette: "image164", face: "image42", rect: [2700.0, 190.0, 160.0, 500.0], nudge: -70.0, stand: [0.0, 0.0], profession: 50, woman: true },
    Role { key: "male_trojan", picture: "image199", silhouette: "image150", face: "image28", rect: [2930.0, 210.0, 200.0, 500.0], nudge: -150.0, stand: [-70.0, 0.0], profession: 10, woman: false },
    Role { key: "female_trojan", picture: "image210", silhouette: "image152", face: "image30", rect: [3160.0, 290.0, 160.0, 400.0], nudge: -50.0, stand: [50.0, 0.0], profession: 10, woman: true },
];

/// `Role_EffectSelect`: light rising under the chosen one, a frame each 35 ms.
const GLOW: [u32; 13] = [19, 23, 27, 35, 39, 43, 47, 55, 59, 63, 71, 75, 77];
const GLOW_MS: f64 = 35.0;
/// Chosen at first: the plainest class to play.
const WARRIOR: usize = 5;
const PIRATE: usize = 6;
/// Where the backdrop and the roles start, and how far they go (`CDlgRoleChoose::MoveScroll`,
/// `MoveRole`).
const SCROLL: [f32; 2] = [-800.0, -90.0];
const SHIFT: [f32; 2] = [-2330.0, -90.0];
/// Roles slide 2.5 times as far as a drag moves the backdrop.
const PARALLAX: f32 = 2.5;
/// A press that moves less than this is a click.
const CLICK_SLOP: f32 = 6.0;
/// How quickly a fling's speed falls away, per ms.
const FLING_FADE: f32 = 1.0 / 220.0;
/// How far a press of the arrows beside the roles moves the backdrop.
const ARROW_SLIDE: f32 = 280.0;
/// How long a picture takes to light up or dim when chosen.
const FADE_MS: f64 = 180.0;

/// The scroll's landscape and its size on the stage; the second screen shows it from a little
/// further in.
pub(crate) const LANDSCAPE: &str = "art/hero_landscape.jpg";
const LANDSCAPE_SIZE: Vec2 = Vec2::new(1866.0, 570.0);
const MAKE_SCROLL: f32 = -86.0;
const ROD: &str = "art/hero_rod.png";
/// Where the name is typed.
const FIELD: [f32; 4] = [780., 156., 195., 38.];
/// A class's name and what the seals say, in linear light as all colours drawn.
const NAME_INK: [f32; 4] = [0.024, 0.015, 0.009, 1.0];
const SEAL_INK: [f32; 4] = [0.27, 0.04, 0.034, 1.0];

/// What of `s` a name can have.
fn letters(s: &str) -> String {
    s.chars().filter(|&c| net::in_name(c)).collect()
}

/// A picture in `data/role`: a PNG unless its name says otherwise.
fn art(name: &str) -> String {
    if name.contains('.') {
        format!("data/role/{name}")
    } else {
        format!("data/role/{name}.png")
    }
}

/// The second screen's silhouette of a class's hero, by the class's key.
pub(crate) fn silhouette(class: &str, woman: bool) -> String {
    let class = |r: &&Role| data::get().class(r.profession).key == class;
    let role = ROLES
        .iter()
        .filter(class)
        .find(|r| r.woman == woman)
        .or_else(|| ROLES.iter().find(class))
        .unwrap_or(&ROLES[0]);
    art(role.silhouette)
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Choose,
    Make,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Button {
    Back,
    Next,
    Left,
    Right,
    Big,
    Small,
    Create,
    Ok,
    Cancel,
}

/// What the player decided.
pub enum Outcome {
    Make {
        name: String,
        profession: u8,
        body: u32,
    },
    Quit,
}

pub struct Creation {
    page: Page,
    /// When the page opened (ms).
    opened: f64,
    /// When the first page began to close, and whether to go on (else back out of the game).
    closing: Option<(f64, bool)>,
    /// The backdrop's and the roles' offsets once the opening slide is done; drags move them.
    scroll: f32,
    shift: f32,
    chosen: usize,
    /// The one chosen before, and when the choice changed, to fade between them.
    was: usize,
    chose_at: f64,
    big: bool,
    sized_at: f64,
    name: TextInput,
    confirm: Option<f64>,
    /// What went wrong, by its key in `text.toml`.
    note: String,
    /// A press: where, the button under it, and whether it has dragged.
    press: Option<(Vec2, Option<Button>, bool)>,
    fling: f32,
    mouse: Vec2,
    /// The pointer's last moves, to fling with on release.
    trail: Vec<(f64, f32)>,
    last: f64,
    font: Font,
    names: Font,
    /// Pictures' sizes, once loaded.
    sizes: HashMap<String, Vec2>,
    /// Set when a button was clicked, for its sound.
    pub clicked: bool,
}

impl Creation {
    pub fn new(vfs: &Vfs, name: &str, now: f64) -> anyhow::Result<Self> {
        Ok(Self {
            page: Page::Choose,
            opened: now,
            closing: None,
            scroll: -350.0,
            shift: -810.0,
            chosen: WARRIOR,
            was: WARRIOR,
            chose_at: f64::MIN,
            big: true,
            sized_at: f64::MIN,
            name: TextInput::with(NAME_LIMIT, &letters(name)),
            confirm: None,
            note: String::new(),
            press: None,
            fling: 0.0,
            mouse: Vec2::splat(-1.0),
            trail: Vec::new(),
            last: now,
            font: Font::text(vfs)?,
            names: Font::class_names(vfs)?,
            sizes: HashMap::new(),
            clicked: false,
        })
    }

    /// The server would not make the hero: why, under the name.
    pub fn refused(&mut self, why: &str) {
        self.confirm = None;
        self.note = why.to_string();
    }

    /// How the stage fits a screen `size` pixels big: a camera, and the stage's span it shows.
    pub fn view(size: (u32, u32)) -> (Camera, [f32; 2]) {
        let px = Vec2::new(size.0 as f32, size.1 as f32);
        let scale = (px / STAGE).min_element();
        let shown = px / scale;
        let origin = (STAGE - shown) / 2.0;
        (Camera { origin, scale }, [origin.x, origin.x + shown.x])
    }

    /// Steps the original's per-frame motion to `now`, and says what the player decided.
    pub fn update(&mut self, now: f64) -> Option<Outcome> {
        let dt = (now - self.last).max(0.0) as f32;
        self.last = now;
        if self.press.is_none() && self.fling != 0.0 {
            let decay = (-dt * FLING_FADE).exp();
            self.slide(self.fling * (1.0 - decay) / FLING_FADE);
            self.fling *= decay;
            if self.fling.abs() < 0.005 {
                self.fling = 0.0;
            }
        }
        // `CDlgRoleChoose::Show`'s state 3: the wipe draws back, 150 a frame, to -100.
        let (_, next) = self.closing?;
        if self.wipe(now) > -100.0 {
            return None;
        }
        self.closing = None;
        if !next {
            return Some(Outcome::Quit);
        }
        self.page = Page::Make;
        self.opened = now;
        self.big = true;
        self.note.clear();
        None
    }

    /// Ticks since the page opened.
    fn age(&self, now: f64) -> f32 {
        ((now - self.opened) / TICK) as f32
    }

    /// Where the reveal ends, `x + 70` of `CDlgRoleChoose`'s 0x2270 (45 a frame from -90, back
    /// 150 a frame) or `CDlgRoleCreate`'s 0x1cd8 (70 a frame from -90), as a share of the width.
    fn wipe(&self, now: f64) -> f32 {
        let x = match self.page {
            Page::Choose => -90.0 + 45.0 * self.age(now).min(24.0),
            Page::Make => -90.0 + 70.0 * self.age(now).min(16.0),
        };
        match self.closing {
            Some((at, _)) => x - 150.0 * ((now - at) / TICK) as f32,
            None => x,
        }
    }

    fn revealed(&self, now: f64) -> f32 {
        ((self.wipe(now) + 70.0) / STAGE.x).clamp(0.0, 1.0)
    }

    /// The opening slide (states 0 and 1): the backdrop rolls out 30 a frame for 24 frames and
    /// back for 15 (the original's 10 stop at the pirate), the roles 80 a frame; then where drags leave them.
    fn offsets(&self, now: f64) -> (f32, f32) {
        let t = self.age(now);
        if self.page != Page::Choose || t >= 39.0 {
            (self.scroll, self.shift)
        } else if t < 24.0 {
            ((-90.0 - 30.0 * t).max(SCROLL[0]), -90.0 - 80.0 * t)
        } else {
            (-800.0 + 30.0 * (t - 24.0), -2010.0 + 80.0 * (t - 24.0))
        }
    }

    fn settled(&self, now: f64) -> bool {
        self.closing.is_none() && self.age(now) >= 39.0
    }

    /// Drags the backdrop `dx`, and the roles 2.5 times that.
    fn slide(&mut self, dx: f32) {
        self.scroll = (self.scroll + dx).clamp(SCROLL[0], SCROLL[1]);
        self.shift = (self.shift + dx * PARALLAX).clamp(SHIFT[0], SHIFT[1]);
    }

    fn choose(&mut self, i: usize, now: f64) {
        if i != self.chosen {
            self.was = self.chosen;
            self.chosen = i;
            self.chose_at = now;
        }
    }

    fn size(&mut self, big: bool, now: f64) {
        if big != self.big {
            self.big = big;
            self.sized_at = now;
        }
    }

    fn page_buttons(&self) -> &'static [(Button, [f32; 4])] {
        match self.page {
            Page::Choose => &[
                (Button::Back, [56.0, 713.0, 120.0, 30.0]),
                (Button::Next, [856.0, 713.0, 120.0, 30.0]),
                (Button::Left, [12.0, 400.0, 40.0, 44.0]),
                (Button::Right, [972.0, 400.0, 40.0, 44.0]),
            ],
            Page::Make => &[
                (Button::Back, [56.0, 713.0, 120.0, 30.0]),
                (Button::Create, [854.0, 713.0, 153.0, 30.0]),
                (Button::Big, [784.0, 242.0, 80.0, 34.0]),
                (Button::Small, [891.0, 242.0, 80.0, 34.0]),
            ],
        }
    }

    /// Those that work now.
    fn buttons(&self) -> &'static [(Button, [f32; 4])] {
        match self.confirm {
            None => self.page_buttons(),
            Some(_) => &[
                (Button::Ok, [377.0, 521.0, 100.0, 28.0]),
                (Button::Cancel, [549.0, 521.0, 100.0, 28.0]),
            ],
        }
    }

    /// Whether the player is choosing a class.
    pub fn chooses(&self) -> bool {
        self.page == Page::Choose
    }

    /// Where a controller can go, the place to begin at first.
    pub fn places(&self, now: f64) -> Vec<(String, [f32; 4])> {
        if self.closing.is_some() || self.chooses() && !self.settled(now) {
            return Vec::new();
        }
        let buttons = self.buttons().iter();
        let mut places: Vec<_> = buttons.map(|(b, r)| (format!("{b:?}"), *r)).collect();
        if self.confirm.is_some() {
            places.reverse();
        } else if self.page == Page::Make {
            places.insert(0, ("Name".into(), FIELD));
        }
        places
    }

    fn button_at(&self, p: Vec2) -> Option<Button> {
        let mut buttons = self.buttons().iter();
        buttons.find(|(_, r)| inside(p, *r)).map(|(b, _)| *b)
    }

    /// The pointer, in stage units.
    pub fn mouse_move(&mut self, p: Vec2, now: f64) {
        let dx = p.x - self.mouse.x;
        self.mouse = p;
        let settled = self.settled(now);
        if let Some((from, None, dragged)) = &mut self.press
            && self.page == Page::Choose
            && settled
        {
            *dragged |= (p - *from).length() > CLICK_SLOP;
            if *dragged {
                self.slide(dx);
                self.trail.push((now, dx));
                self.trail.retain(|(at, _)| now - at < 80.0);
            }
        }
    }

    pub fn mouse_down(&mut self) {
        self.fling = 0.0;
        self.trail.clear();
        self.press = Some((self.mouse, self.button_at(self.mouse), false));
    }

    pub fn mouse_up(&mut self, now: f64) -> Option<Outcome> {
        let (_, pressed, dragged) = self.press.take()?;
        if dragged {
            self.trail.retain(|(at, _)| now - at < 80.0);
            let moved: f32 = self.trail.iter().map(|t| t.1).sum();
            let since = self.trail.iter().fold(now, |first, t| first.min(t.0));
            if now > since {
                self.fling = (moved / (now - since) as f32).clamp(-6.0, 6.0);
            }
            return None;
        }
        if let Some(button) = pressed {
            if self.button_at(self.mouse) == Some(button) {
                self.clicked = true;
                return self.act(button, now);
            }
            return None;
        }
        let p = self.mouse;
        match self.page {
            Page::Choose if self.settled(now) => {
                if let Some(i) = ROLES.iter().position(|r| inside(p, self.rect(r))) {
                    self.choose(i, now);
                }
            }
            Page::Make if self.confirm.is_none() => {
                let [big, small] = self.figures();
                if inside(p, big) {
                    self.size(true, now);
                } else if inside(p, small) {
                    self.size(false, now);
                }
            }
            _ => {}
        }
        None
    }

    /// The wheel or a trackpad slides the roles, as a drag does.
    pub fn scroll(&mut self, dx: f32, now: f64) {
        if self.page == Page::Choose && self.settled(now) {
            self.fling = 0.0;
            self.slide(dx);
        }
    }

    fn act(&mut self, button: Button, now: f64) -> Option<Outcome> {
        match button {
            Button::Back if self.page == Page::Choose => {
                self.fling = 0.0;
                if self.closing.is_none() {
                    self.closing = Some((now, false));
                }
            }
            Button::Back => {
                self.page = Page::Choose;
                self.opened = now - 39.0 * TICK;
            }
            Button::Next if self.settled(now) => {
                self.fling = 0.0;
                self.closing = Some((now, true));
            }
            Button::Next => {}
            Button::Left => self.fling = ARROW_SLIDE * FLING_FADE,
            Button::Right => self.fling = -ARROW_SLIDE * FLING_FADE,
            Button::Big => self.size(true, now),
            Button::Small => self.size(false, now),
            Button::Create if self.name.text.chars().count() < 2 => {
                self.note = "name_rules".into();
            }
            Button::Create => {
                self.note.clear();
                self.confirm = Some(now);
            }
            Button::Cancel => self.confirm = None,
            Button::Ok => {
                self.confirm = None;
                let role = &ROLES[self.chosen];
                let body = match (role.woman, self.big) {
                    (true, false) => 1,
                    (true, true) => 2,
                    (false, false) => 3,
                    (false, true) => 4,
                };
                return Some(Outcome::Make {
                    name: self.name.text.clone(),
                    profession: role.profession,
                    body,
                });
            }
        }
        None
    }

    /// A key: the name takes what's typed; Return goes on and Escape steps back.
    pub fn key(&mut self, key: KeyCode, text: Option<&str>, now: f64) -> Option<Outcome> {
        let typing = self.page == Page::Make && self.confirm.is_none();
        match key {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                let button = match (self.page, self.confirm.is_some()) {
                    (Page::Choose, _) if !self.settled(now) => return None,
                    (Page::Choose, _) => Button::Next,
                    (Page::Make, false) => Button::Create,
                    (Page::Make, true) => Button::Ok,
                };
                self.clicked = true;
                return self.act(button, now);
            }
            KeyCode::Escape if self.confirm.is_some() => self.confirm = None,
            KeyCode::Escape => return self.act(Button::Back, now),
            KeyCode::ArrowLeft | KeyCode::ArrowRight
                if self.page == Page::Choose && self.settled(now) =>
            {
                let left = key == KeyCode::ArrowLeft;
                let step = if left { ROLES.len() - 1 } else { 1 };
                self.choose((self.chosen + step) % ROLES.len(), now);
                let [x, _, width, _] = ROLES[self.chosen].rect;
                let off = STAGE.x / 2.0 - x - width / 2.0 - self.shift;
                self.scroll(off / PARALLAX, now);
            }
            _ if typing && self.name.edit_key(key) => self.note.clear(),
            _ if typing => {
                let text = text.unwrap_or_default();
                let typed = letters(text);
                if !typed.is_empty() {
                    self.name.insert(&typed);
                    self.note.clear();
                }
                if typed != text && !text.contains(char::is_control) {
                    self.note = "name_rules".into();
                }
            }
            _ => {}
        }
        None
    }

    /// A role's box where it is now.
    fn rect(&self, r: &Role) -> [f32; 4] {
        [r.rect[0] + self.shift, r.rect[1], r.rect[2], r.rect[3]]
    }

    /// The big and the small silhouette's boxes (`CDlgRoleCreate::Show`): the big one stands
    /// 30 from the left, the small one, at 0.7 of its size, past it; both on the line at 680.
    fn figures(&self) -> [[f32; 4]; 2] {
        let r = &ROLES[self.chosen];
        let size = self.sizes.get(&art(r.silhouette)).copied();
        Self::stands(r, size.unwrap_or(Vec2::new(300.0, 500.0)))
    }

    fn stands(r: &Role, size: Vec2) -> [[f32; 4]; 2] {
        let [dx, dy] = r.stand;
        let big = [30.0 + dx, 680.0 - size.y + dy, size.x, size.y];
        let (x, y) = (30.0 + size.x + 2.0 * dx, 680.0 - 0.7 * size.y + dy);
        [big, [x, y, 0.7 * size.x, 0.7 * size.y]]
    }

    /// Fades from 0 to 1 over `FADE_MS` after `since`.
    fn fade(since: f64, now: f64) -> f32 {
        ((now - since) / FADE_MS).clamp(0.0, 1.0) as f32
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
        // `Login_Bg` behind it all, and the bars; wider screens stretch them.
        let foot = crate::select::BAR_FOOT;
        pen.stretch("data/login/bg.jpg", [left, foot, width, 727.0 - foot], 1.0);
        let reveal = left + width * self.revealed(now);
        pen.clip = reveal;
        match self.page {
            Page::Choose => self.draw_choose(&mut pen, span, now),
            Page::Make => self.draw_make(&mut pen, span, now),
        }
        pen.clip = f32::INFINITY;
        if self.page == Page::Choose {
            pen.seal(&self.font, data::text("create_pick_class"));
        }
        // The first screen's bars, so the frame stays when the player comes here.
        crate::select::draw_bars(&mut pen, span, 0.0, 0.0);
        crate::select::draw_dragon(&mut pen, 0.0);
        pen.stretch("art/hero_dragons.png", [360., 630., 320., 74.], 1.0);
        if self.page == Page::Choose {
            let (scroll, _) = self.offsets(now);
            for x in [scroll + (left - SCROLL[1]).min(0.), scroll + 2980.0] {
                pen.stretch(ROD, [x + 7., 40., 103., 699.], 1.0);
            }
            // `Role_Scrolling`: the rod the scroll unrolls from rides the reveal's edge.
            if self.closing.is_some() || !self.settled(now) && reveal < right {
                pen.image(&art("image92"), Vec2::new(reveal - 70.0, 40.0), 1.0);
            }
        }
        self.draw_buttons(&mut pen, self.page_buttons(), 1.);
        let role = &ROLES[self.chosen];
        if self.page == Page::Choose {
            let class = &data::get().class(role.profession).key;
            let info = data::text(&format!("class_info_{class}"));
            pen.paragraphs(&self.font, info, [192., 694., 640., 68.], 14., GOLD, true);
        } else if !self.note.is_empty() {
            let note = net::Line::new(&*self.note).say();
            pen.center(&self.font, &note, 512., 708., 16., GOLD);
        }
        let Some(asked) = self.confirm else {
            self.sizes = sizes;
            return;
        };
        // The confirmation (`GUI.ini` 801) over the second page.
        let shade = Self::fade(asked, now);
        let corner = Vec2::new(300.0, 300.0);
        pen.stretch("", [left, 0.0, width, STAGE.y], 0.6 * shade);
        // The right margin of the panel has the dividers without the raster lettering.
        let (size, ground) = (Vec2::new(426., 274.), [0.15, 0.11, 0.08, shade]);
        pen.f.quad("white", corner, size, WHOLE, ground);
        let panel = [300., 300., 426., 274.];
        pen.quad(&art("image3"), panel, shade, [0.85, 0.96]);
        let gold = [1., 0.81, 0.42, shade];
        let ask = data::text("create_confirm");
        pen.center(&self.font, ask, 513., 305., 21., gold);
        pen.image(&art(role.face), corner + Vec2::new(10., 50.), shade);
        let size = data::text(if self.big { "body_big" } else { "body_small" });
        let vocation = data::text(&format!("role_{}", role.key));
        for (label, value, y) in [
            ("create_name", self.name.text.as_str(), 364.),
            ("create_body", size, 409.),
            ("create_class", vocation, 454.),
        ] {
            let label = data::text(label);
            let x = 540. - self.font.width(label, 16.);
            pen.text(&self.font, label, Vec2::new(x, y + 2.), 16., gold);
            // A long one shrinks to stay in the panel.
            let px = self.font.fit(value, 158., 18.);
            let at = Vec2::new(554., y + 18. - px);
            pen.text(&self.font, value, at, px, [1., 0.96, 0.86, shade]);
        }
        self.draw_buttons(&mut pen, self.buttons(), shade);
        self.sizes = sizes;
    }

    fn draw_buttons(&self, pen: &mut Pen, buttons: &[(Button, [f32; 4])], alpha: f32) {
        for &(button, rect) in buttons {
            let word = match button {
                Button::Left if self.shift >= SHIFT[1] => continue,
                Button::Right if self.shift <= SHIFT[0] => continue,
                Button::Left => "<",
                Button::Right => ">",
                Button::Back => data::text("create_back"),
                Button::Next => data::text("create_next"),
                Button::Create => data::text("create_make"),
                Button::Big => data::text("body_big"),
                Button::Small => data::text("body_small"),
                Button::Ok => data::text("create_ok"),
                Button::Cancel => data::text("create_cancel"),
            };
            let on = match button {
                Button::Big if self.big => true,
                Button::Small if !self.big => true,
                _ => {
                    self.button_at(self.mouse) == Some(button)
                        || matches!(self.press, Some((_, Some(b), _)) if b == button)
                }
            };
            let look = if on { "_on" } else { "" };
            let picture = format!("art/hero_button{look}.png");
            pen.frame(&picture, Vec2::new(120., 30.), 8., rect, alpha);
            let [x, y, w, h] = rect;
            let size = self.font.fit(word, w - 20., 17.);
            let ink = [1., 0.87, 0.55, alpha];
            let at = Vec2::new(x + w / 2., y + h / 2. - size * 0.62);
            pen.center(&self.font, word, at.x, at.y, size, ink);
        }
    }

    fn draw_choose(&self, pen: &mut Pen, [left, right]: [f32; 2], now: f64) {
        let (scroll, shift) = self.offsets(now);
        pen.parchment([left, right], scroll);
        let lit = Self::fade(self.chose_at, now);
        for (i, r) in ROLES.iter().enumerate() {
            let x = r.rect[0] + shift;
            let alpha = if i == self.chosen {
                0.5 + 0.5 * lit
            } else if i == self.was {
                1.0 - 0.5 * lit
            } else {
                0.5
            };
            let picture = Vec2::new(x + r.nudge, r.rect[1]);
            if picture.x < right && picture.x + 700.0 > left {
                pen.image(&art(r.picture), picture, alpha);
            }
            if i == self.chosen {
                let dx = if i == PIRATE { -10.0 } else { -50.0 };
                // Scrolled away from, its name stays at the edge it left by.
                let at = Vec2::new((x + dx).clamp(left + 26., right - 282.), r.rect[1]);
                pen.stretch("art/hero_name.png", [at.x - 6., at.y - 6., 268., 46.], lit);
                let name = data::text(&format!("role_{}", r.key));
                let ink = [NAME_INK[0], NAME_INK[1], NAME_INK[2], lit];
                pen.center(&self.names, name, at.x + 128., at.y + 2., 24., ink);
            }
        }
        // `EffectSelect` around the chosen one, once still: 40 left of its box, at 180, its
        // width and 90 more wide and 500 high.
        if self.settled(now) {
            let r = &ROLES[self.chosen];
            let at = [r.rect[0] + shift - 40.0, 180.0, r.rect[2] + 90.0, 500.0];
            pen.glow(at, now, lit);
        }
    }

    fn draw_make(&self, pen: &mut Pen, [left, right]: [f32; 2], now: f64) {
        pen.parchment([left, right], MAKE_SCROLL);
        let r = &ROLES[self.chosen];
        let figure = art(r.silhouette);
        if let Some(size) = pen.size(&figure) {
            let turn = Self::fade(self.sized_at, now);
            let (on, off) = (0.5 + 0.5 * turn, 1.0 - 0.5 * turn);
            let [big, small] = Self::stands(r, size);
            let (big_alpha, small_alpha) = if self.big { (on, off) } else { (off, on) };
            pen.stretch(&figure, big, big_alpha);
            pen.stretch(&figure, small, small_alpha);
            pen.glow(if self.big { big } else { small }, now, 1.0);
        }
        pen.seal(&self.font, data::text("create_pick_body"));
        pen.frame("art/hero_field.png", Vec2::new(160., 24.), 6., FIELD, 1.);
        let clip = pen.clip;
        let shown = |x: f32| ((clip - x) / 100.0).clamp(0.0, 1.0);
        let ink = [0., 0., 0., shown(680.)];
        for (key, y) in [("create_name", 163.), ("create_body", 248.)] {
            let text = data::text(key);
            let at = Vec2::new(765. - self.font.width(text, 18.), y);
            pen.text(&self.font, text, at, 18., ink);
        }
        let alpha = shown(790.);
        let name = &self.name.text;
        let size = self.font.fit(name, 163., 18.);
        let pos = Vec2::new(794., 175. - size * 0.66);
        let color = [1., 0.96, 0.86, alpha];
        pen.text(&self.font, name, pos, size, color);
        if self.confirm.is_none() && (now / 500.) as i64 % 2 == 0 {
            let x = pos.x + self.font.width(&name[..self.name.cursor], size) + 2.;
            let (at, bar) = (Vec2::new(x, 174. - size / 2.), Vec2::new(1., size + 2.));
            pen.f.quad("white", at, bar, WHOLE, color);
        }
        let class = &data::get().class(r.profession).key;
        let about = data::text(&format!("class_about_{class}"));
        pen.paragraphs(&self.font, about, [680., 345., 300., 310.], 15., ink, false);
    }
}

pub(crate) fn inside(p: Vec2, r: [f32; 4]) -> bool {
    p.x >= r[0] && p.x < r[0] + r[2] && p.y >= r[1] && p.y < r[1] + r[3]
}

/// Draws pictures cut at the reveal's edge.
pub(crate) struct Pen<'a> {
    pub gfx: &'a mut Gfx,
    pub f: &'a mut Frame,
    pub sizes: &'a mut HashMap<String, Vec2>,
    /// Nothing shows right of this.
    pub clip: f32,
    pub dpi: f32,
}

impl Pen<'_> {
    pub fn center(&mut self, font: &Font, text: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
        let pos = Vec2::new(x - font.width(text, size) * 0.5, y);
        self.text(font, text, pos, size, color);
    }

    pub fn text(&mut self, font: &Font, s: &str, at: Vec2, px: f32, color: [f32; 4]) {
        font.draw(self.gfx, self.f, s, at, px, color, self.dpi);
    }

    pub fn paragraphs(
        &mut self,
        font: &Font,
        text: &str,
        [x, y, w, h]: [f32; 4],
        mut size: f32,
        color: [f32; 4],
        center: bool,
    ) {
        loop {
            let lines = font.wrap(text, w, size);
            let step = size + 2.;
            let height = step * lines.len() as f32;
            if height <= h || size <= 10. {
                let mut top = if center { y + (h - height) * 0.5 } else { y };
                for line in lines.iter() {
                    if center {
                        self.center(font, line, x + w * 0.5, top, size, color);
                    } else {
                        self.text(font, line, Vec2::new(x, top), size, color);
                    }
                    top += step;
                }
                return;
            }
            size -= 0.5;
        }
    }

    /// A picture's size once it's loaded.
    pub fn size(&mut self, path: &str) -> Option<Vec2> {
        let (size, _) = self.gfx.ground_tile(path)?;
        self.sizes.insert(path.to_string(), size);
        Some(size)
    }

    /// A picture at its own size.
    pub fn image(&mut self, path: &str, at: Vec2, alpha: f32) {
        if let Some(size) = self.size(path) {
            self.stretch(path, [at.x, at.y, size.x, size.y], alpha);
        }
    }

    /// A picture filling `r`; with no path, black.
    pub fn stretch(&mut self, path: &str, r: [f32; 4], alpha: f32) {
        self.quad(path, r, alpha, [0., 1.]);
    }

    /// The seal in the scroll's corner, with what to do.
    fn seal(&mut self, font: &Font, text: &str) {
        let shown = [59., 123., 91., 46.];
        self.stretch("art/hero_seal.png", shown, 1.);
        self.paragraphs(font, text, [66., 129., 77., 34.], 14., SEAL_INK, true);
    }

    /// A picture `size` big over `r`, its edges and corners, `edge` wide, kept as they are.
    pub fn frame(&mut self, path: &str, size: Vec2, edge: f32, r: [f32; 4], alpha: f32) {
        let Some((_, [u0, v0, u1, v1])) = self.gfx.ground_tile(path) else {
            return;
        };
        let spans = |at: f32, long: f32, own: f32| {
            let k = edge / own;
            [
                (at, edge, 0., k),
                (at + edge, long - 2. * edge, k, 1. - k),
                (at + long - edge, edge, 1. - k, 1.),
            ]
        };
        for (y, h, va, vb) in spans(r[1], r[3], size.y) {
            for (x, w, ua, ub) in spans(r[0], r[2], size.x) {
                let shown = ((self.clip - x) / w).clamp(0., 1.);
                let ub = ua + (ub - ua) * shown;
                let [u, v] = [u1 - u0, v1 - v0];
                let uv = [u0 + u * ua, v0 + v * va, u0 + u * ub, v0 + v * vb];
                let size = Vec2::new(w * shown, h);
                (self.f).quad(path, Vec2::new(x, y), size, uv, [1., 1., 1., alpha]);
            }
        }
    }

    pub fn parchment(&mut self, [left, right]: [f32; 2], origin: f32) {
        let size = LANDSCAPE_SIZE;
        let foot = crate::select::BAR_FOOT;
        let first = ((left - origin) / size.x).floor() as i32;
        let end = ((right - origin) / size.x).ceil() as i32;
        for i in first..end {
            let uv = if i % 2 == 0 { [0., 1.] } else { [1., 0.] };
            let at = [origin + i as f32 * size.x, foot, size.x, 679. - foot];
            self.quad(LANDSCAPE, at, 1., uv);
        }
    }

    pub fn quad(&mut self, path: &str, [x, y, w, h]: [f32; 4], alpha: f32, [a, b]: [f32; 2]) {
        if alpha <= 0.0 || x >= self.clip {
            return;
        }
        let (texture, light, [u0, v0, u1, v1]) = if path.is_empty() {
            ("white", 0.0, WHOLE)
        } else if let Some((_, uv)) = self.gfx.ground_tile(path) {
            (path, 1.0, uv)
        } else {
            return;
        };
        let (u0, u1) = (u0 + (u1 - u0) * a, u0 + (u1 - u0) * b);
        let shown = ((self.clip - x) / w).min(1.0);
        let u1 = u0 + (u1 - u0) * shown;
        let (at, size) = (Vec2::new(x, y), Vec2::new(w * shown, h));
        let color = [light, light, light, alpha];
        self.f.quad(texture, at, size, [u0, v0, u1, v1], color);
    }

    /// `Role_EffectSelect` over `r`, each frame melting into the next.
    pub fn glow(&mut self, r: [f32; 4], now: f64, alpha: f32) {
        let at = now / GLOW_MS;
        let frame = at.floor() as usize;
        let blend = at.fract() as f32;
        let path = |i: usize| format!("data/role/effect1/image{}.png", GLOW[i % GLOW.len()]);
        self.stretch(&path(frame), r, alpha * (1.0 - blend));
        self.stretch(&path(frame + 1), r, alpha * blend);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Option<Creation> {
        if !tq::pack_dir()
            .join("files/art/letters_class_names.ttf")
            .exists()
        {
            return None;
        }
        let vfs = Vfs::pack(&tq::pack_dir()).unwrap();
        Some(Creation::new(&vfs, "Duru", 0.).unwrap())
    }

    #[test]
    fn fling_distance_is_independent_of_refresh_rate() {
        let Some(mut ui) = screen() else { return };
        let mut travel = |hz| {
            ui.last = 1500.;
            ui.shift = -1210.;
            ui.scroll = -500.;
            ui.fling = 1.;
            for i in 1..=hz {
                ui.update(1500. + 1000. * i as f64 / hz as f64);
            }
            ui.shift
        };
        assert!((travel(30) - travel(144)).abs() < 0.01);
    }

    #[test]
    fn keys_wait_for_the_opening_and_cycle_roles() {
        let Some(mut ui) = screen() else { return };
        ui.key(KeyCode::Enter, None, 0.);
        assert!(!ui.clicked);
        ui.choose(0, 1500.);
        ui.key(KeyCode::ArrowLeft, None, 1600.);
        assert_eq!(ui.chosen, ROLES.len() - 1);
        ui.key(KeyCode::ArrowRight, None, 1700.);
        assert_eq!(ui.chosen, 0);
        ui.key(KeyCode::Escape, None, 1800.);
        assert!(matches!(ui.update(2400.), Some(Outcome::Quit)));
    }

    #[test]
    fn an_empty_name_never_reaches_confirmation() {
        let Some(mut ui) = screen() else { return };
        ui.name.clear();
        ui.key(KeyCode::Enter, None, 1500.);
        ui.update(2000.);
        ui.key(KeyCode::Enter, None, 2700.);
        assert!(ui.confirm.is_none());
        assert_eq!(ui.note, "name_rules");
        ui.key(KeyCode::KeyA, Some("Salih"), 2800.);
        assert!(ui.note.is_empty());
        ui.key(KeyCode::Enter, None, 2900.);
        assert!(ui.confirm.is_some());
    }

    #[test]
    fn the_name_edits_at_its_cursor() {
        let Some(mut ui) = screen() else { return };
        ui.key(KeyCode::Enter, None, 1500.);
        ui.update(2000.);
        ui.key(KeyCode::Home, None, 2700.);
        ui.key(KeyCode::KeyX, Some("X"), 2710.);
        ui.key(KeyCode::Delete, None, 2720.);
        assert_eq!(ui.name.text, "Xuru");
        ui.key(KeyCode::End, None, 2730.);
        ui.key(KeyCode::ArrowLeft, None, 2740.);
        ui.key(KeyCode::Backspace, None, 2750.);
        assert_eq!(ui.name.text, "Xuu");
        ui.key(KeyCode::ArrowRight, None, 2760.);
        ui.key(KeyCode::KeyA, Some("a"), 2770.);
        assert_eq!(ui.name.text, "Xuua");
    }

    #[test]
    fn every_role_and_body_requires_confirmation() {
        let Some(mut ui) = screen() else { return };
        for (index, role) in ROLES.iter().enumerate() {
            let start = index as f64 * 4000.;
            ui.choose(index, start + 1500.);
            ui.key(KeyCode::Enter, None, start + 1600.);
            ui.update(start + 2000.);
            for big in [false, true] {
                ui.size(big, start + 2700.);
                assert!(ui.key(KeyCode::Enter, None, start + 2800.).is_none());
                assert!(ui.key(KeyCode::Escape, None, start + 2900.).is_none());
                assert!(ui.key(KeyCode::Enter, None, start + 3000.).is_none());
                let Some(Outcome::Make {
                    name,
                    profession,
                    body,
                }) = ui.key(KeyCode::Enter, None, start + 3300.)
                else {
                    panic!("no confirmation for {}", role.key)
                };
                assert_eq!(name, "Duru");
                assert_eq!(profession, role.profession);
                assert_eq!(body, if role.woman { 1 } else { 3 } + u32::from(big));
            }
            ui.key(KeyCode::Escape, None, start + 3400.);
            assert!(ui.settled(start + 3400.));
        }
    }
}
