use data::text;
use glam::Vec2;
use serde::{Deserialize, Serialize};
use winit::event::MouseButton;
use winit::keyboard::{KeyCode, ModifiersState};

use crate::kit::{self, BRASS, BRASS_DARK, CREAM};
use crate::panel::{Board, Panel};
use crate::{Game, Gfx, support_dir, text::PX};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(crate) enum Button {
    Key(KeyCode),
    Mouse(MouseButton),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Modifier {
    Plain,
    Shift,
    Ctrl,
    Alt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub button: Button,
    modifier: Modifier,
}

#[rustfmt::skip]
const KEYS: &[(KeyCode, &str)] = {
    use KeyCode::*;
    &[
        (KeyA, "A"), (KeyB, "B"), (KeyC, "C"), (KeyD, "D"),
        (KeyE, "E"), (KeyF, "F"), (KeyG, "G"), (KeyH, "H"),
        (KeyI, "I"), (KeyJ, "J"), (KeyK, "K"), (KeyL, "L"),
        (KeyM, "M"), (KeyN, "N"), (KeyO, "O"), (KeyP, "P"),
        (KeyQ, "Q"), (KeyR, "R"), (KeyS, "S"), (KeyT, "T"),
        (KeyU, "U"), (KeyV, "V"), (KeyW, "W"), (KeyX, "X"),
        (KeyY, "Y"), (KeyZ, "Z"), (Digit0, "0"), (Digit1, "1"),
        (Digit2, "2"), (Digit3, "3"), (Digit4, "4"), (Digit5, "5"),
        (Digit6, "6"), (Digit7, "7"), (Digit8, "8"), (Digit9, "9"),
        (Numpad0, "N0"), (Numpad1, "N1"), (Numpad2, "N2"), (Numpad3, "N3"),
        (Numpad4, "N4"), (Numpad5, "N5"), (Numpad6, "N6"), (Numpad7, "N7"),
        (Numpad8, "N8"), (Numpad9, "N9"), (F1, "F1"), (F2, "F2"),
        (F3, "F3"), (F4, "F4"), (F5, "F5"), (F6, "F6"),
        (F7, "F7"), (F8, "F8"), (F9, "F9"), (F10, "F10"),
        (F11, "F11"), (ArrowUp, "↑"), (ArrowDown, "↓"), (ArrowLeft, "←"),
        (ArrowRight, "→"), (Backquote, "`"), (Minus, "-"), (Equal, "="),
        (BracketLeft, "["), (BracketRight, "]"), (Backslash, "\\"), (Semicolon, ";"),
        (Quote, "'"), (Comma, ","), (Period, "."), (Slash, "/"),
        (PageUp, "PgUp"), (PageDown, "PgDn"), (Insert, "Ins"), (Delete, "Del"),
        (Home, "Home"), (End, "End"), (Space, "Sp"),
    ]
};

pub fn script_key(name: &str) -> Option<KeyCode> {
    KEYS.iter()
        .find(|(_, label)| label.eq_ignore_ascii_case(name))
        .map(|&(k, _)| k)
}

impl Binding {
    pub fn new(button: Button, mods: ModifiersState) -> Self {
        let modifier = if mods.shift_key() {
            Modifier::Shift
        } else if mods.alt_key() {
            Modifier::Alt
        } else if mods.control_key() || mods.super_key() {
            Modifier::Ctrl
        } else {
            Modifier::Plain
        };
        Self { button, modifier }
    }

    pub fn plain(self) -> Self {
        Self {
            modifier: Modifier::Plain,
            ..self
        }
    }
    pub fn shift(self) -> bool {
        self.modifier == Modifier::Shift
    }
    pub fn alt(self) -> bool {
        self.modifier == Modifier::Alt
    }
    pub fn ctrl(self) -> bool {
        self.modifier == Modifier::Ctrl
    }

    fn allowed(self) -> bool {
        match self.button {
            Button::Mouse(_) => true,
            Button::Key(key) => KEYS.iter().any(|&(k, _)| k == key),
        }
    }

    fn label(self, short: bool) -> String {
        use KeyCode::*;
        let prefix = match (self.modifier, short) {
            (Modifier::Plain, _) => "",
            (Modifier::Shift, true) => "S+",
            (Modifier::Ctrl, true) => "C+",
            (Modifier::Alt, true) => "A+",
            (Modifier::Shift, _) => "Shift+",
            (Modifier::Ctrl, _) => "Ctrl+",
            (Modifier::Alt, _) => "Alt+",
        };
        let label = match self.button {
            Button::Mouse(m) => {
                let (n, name) = match m {
                    MouseButton::Left => (1, "key_left_click"),
                    MouseButton::Right => (2, "key_right_click"),
                    MouseButton::Middle => (3, "key_middle_click"),
                    MouseButton::Back => (4, ""),
                    MouseButton::Forward => (5, ""),
                    MouseButton::Other(n) => (n, ""),
                };
                if short || name.is_empty() {
                    return format!("{prefix}M{n}");
                }
                text(name)
            }
            Button::Key(Space) if !short => text("key_space"),
            Button::Key(key) => KEYS.iter().find(|&&(k, _)| k == key).unwrap().1,
        };
        format!("{prefix}{label}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Move,
    Jump,
    Turn,
    Charge,
    Attack,
    Secondary,
    PickUp,
    Sit,
    Ride,
    Step(KeyCode),
    Inventory,
    Character,
    Map,
    BigMap,
    Path,
    Tree,
    UnreadPm,
    Settings,
    Skill(usize),
    Item(usize),
}

const fn key(k: KeyCode) -> Binding {
    Binding {
        button: Button::Key(k),
        modifier: Modifier::Plain,
    }
}

const fn click(modifier: Modifier) -> Binding {
    Binding {
        button: Button::Mouse(MouseButton::Left),
        modifier,
    }
}

const CONTROLS: &[(Action, &str, Binding)] = {
    use Action::*;
    use KeyCode::*;
    &[
        (Move, "bind_move", click(Modifier::Plain)),
        (Jump, "bind_jump", click(Modifier::Ctrl)),
        (Turn, "bind_turn", click(Modifier::Shift)),
        (Charge, "bind_charge", click(Modifier::Alt)),
        (Step(ArrowUp), "bind_up", key(ArrowUp)),
        (Step(ArrowDown), "bind_down", key(ArrowDown)),
        (Step(ArrowLeft), "bind_left", key(ArrowLeft)),
        (Step(ArrowRight), "bind_right", key(ArrowRight)),
        (Attack, "bind_attack", key(KeyA)),
        (
            Secondary,
            "bind_xp",
            Binding {
                button: Button::Mouse(MouseButton::Right),
                modifier: Modifier::Plain,
            },
        ),
        (PickUp, "bind_pick_up", key(KeyF)),
        (Sit, "bind_sit", key(Space)),
        (Ride, "bind_ride", key(KeyG)),
        (Inventory, "bind_inventory", key(KeyI)),
        (Character, "bind_character", key(KeyS)),
        (Map, "bind_map", key(KeyM)),
        (
            BigMap,
            "bind_big_map",
            Binding {
                modifier: Modifier::Shift,
                ..key(KeyM)
            },
        ),
        (Path, "bind_path", key(KeyP)),
        (Tree, "tree_title", key(KeyK)),
        (UnreadPm, "bind_unread_pm", key(KeyZ)),
        (Settings, "settings", key(KeyO)),
        (Skill(0), "skill1", key(KeyQ)),
        (Skill(1), "skill2", key(KeyW)),
        (Skill(2), "skill3", key(KeyE)),
        (Skill(3), "skill4", key(KeyR)),
        (Skill(4), "skill5", key(KeyT)),
        (Item(0), "item1", key(Digit1)),
        (Item(1), "item2", key(Digit2)),
        (Item(2), "item3", key(Digit3)),
        (Item(3), "item4", key(Digit4)),
        (Item(4), "item5", key(Digit5)),
        (Item(5), "item6", key(Digit6)),
    ]
};

/// Where `action` stands in `CONTROLS`.
fn control(action: Action) -> usize {
    CONTROLS.iter().position(|c| c.0 == action).unwrap()
}

fn action_name(i: usize) -> String {
    match CONTROLS[i].0 {
        Action::Skill(n) => text("bind_skill").replace("%s", &(n + 1).to_string()),
        Action::Item(n) => text("bind_item").replace("%s", &(n + 1).to_string()),
        _ => text(CONTROLS[i].1).into(),
    }
}

const SIZES: [(u8, &str); 3] = [
    (85, "settings_small"),
    (100, "settings_medium"),
    (120, "settings_large"),
];

/// How far the wheel takes the camera.
pub(crate) const FARTHEST: f32 = 0.5;
pub(crate) const NEAREST: f32 = 3.0;

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    pub music: u8,
    pub effects: u8,
    /// Whether it still sounds when another window is in front.
    pub background: bool,
    pub fullscreen: bool,
    /// How large the interface is, in percent.
    pub interface: u8,
    /// How near the camera is.
    pub zoom: f32,
    pub shake: bool,
    pub players: bool,
    pub monsters: bool,
    pub status: bool,
    pub kills: bool,
    /// A skill's key shows where it lands while held, and casts it when let go.
    pub hold_aim: bool,
    keys: std::collections::BTreeMap<String, Binding>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            music: 100,
            effects: 100,
            background: true,
            fullscreen: false,
            interface: 100,
            zoom: 1.0,
            shake: true,
            players: true,
            monsters: true,
            status: true,
            kills: true,
            hold_aim: false,
            keys: Default::default(),
        }
    }
}

impl Preferences {
    pub fn load() -> Self {
        let Some(file) = support_dir().map(|d| d.join("settings.toml")) else {
            return Self::default();
        };
        let mut prefs: Self = std::fs::read_to_string(file)
            .ok()
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default();
        prefs.music = prefs.music.min(100);
        prefs.effects = prefs.effects.min(100);
        prefs.interface = prefs.interface.clamp(SIZES[0].0, SIZES[2].0);
        prefs.zoom = prefs.zoom.clamp(FARTHEST, NEAREST);
        if (0..CONTROLS.len())
            .any(|i| !prefs.binding(i).allowed() || prefs.find(prefs.binding(i)) != Some(i))
        {
            prefs.keys.clear();
        }
        prefs
    }

    fn save(&self) {
        let Some(dir) = support_dir() else { return };
        let result = std::fs::create_dir_all(&dir).and_then(|_| {
            let tmp = dir.join("settings.tmp");
            let content = toml::to_string(self).map_err(std::io::Error::other)?;
            std::fs::write(&tmp, content)?;
            std::fs::rename(tmp, dir.join("settings.toml"))
        });
        if let Err(e) = result {
            eprintln!("saving settings: {e}")
        }
    }

    fn binding(&self, i: usize) -> Binding {
        let (_, name, default) = CONTROLS[i];
        self.keys.get(name).copied().unwrap_or(default)
    }

    fn find(&self, b: Binding) -> Option<usize> {
        (0..CONTROLS.len()).find(|&i| self.binding(i) == b)
    }

    pub fn cap(&self, action: Action) -> String {
        self.binding(control(action)).label(true)
    }

    pub fn action(&self, b: Binding) -> Option<Action> {
        self.find(b).map(|i| CONTROLS[i].0)
    }

    pub fn uses(&self, action: Action, button: Button) -> bool {
        CONTROLS
            .iter()
            .enumerate()
            .any(|(i, c)| c.0 == action && self.binding(i).button == button)
    }

    fn assign(&mut self, i: usize, b: Binding) {
        if let Some(other) = self.find(b) {
            self.keys.insert(CONTROLS[other].1.into(), self.binding(i));
        }
        self.keys.insert(CONTROLS[i].1.into(), b);
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Tab {
    #[default]
    General,
    Controls,
    Bars,
}

/// From one shortcut's row to the next.
const ROW_STEP: f32 = 29.;

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Drag,
    Close,
    Tab(Tab),
    Music,
    Effects,
    Background,
    Fullscreen,
    Shake,
    Players,
    Monsters,
    Status,
    Kills,
    HoldAim,
    Interface(u8),
    Language(data::Lang),
    Bind(usize),
    Reset,
    Confirm,
    Cancel,
}

#[derive(Clone, Copy)]
enum Pending {
    Listen(usize),
    Swap(usize, usize),
    Reset,
}

#[derive(Default)]
pub(crate) struct Window {
    pub open: bool,
    pub persist: bool,
    tab: Tab,
    board: Board<Control>,
    at: Option<Vec2>,
    grip: Vec2,
    pending: Option<Pending>,
}

impl Window {
    pub fn bounds(&self, screen: Vec2) -> Option<(Vec2, Vec2)> {
        if !self.open {
            return None;
        }
        let size = Vec2::new(
            506.,
            match self.tab {
                Tab::General => 466.,
                Tab::Controls => {
                    let rows = control(Action::Skill(0)) - control(Action::Attack);
                    145. + ROW_STEP * rows as f32
                }
                Tab::Bars => 362.,
            },
        );
        let at = self
            .at
            .unwrap_or((screen - size) / 2.)
            .clamp(Vec2::ZERO, (screen - size).max(Vec2::ZERO));
        Some((at, size))
    }

    pub fn over(&self, p: Vec2) -> bool {
        self.open && self.board.over(p)
    }
    pub fn over_control(&self, p: Vec2) -> bool {
        self.board.over_control(p)
    }
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.board.begin();
        self.cancel();
    }

    pub fn cancel(&mut self) {
        self.pending = None;
        self.board.pressed = None;
    }

    pub fn escape(&mut self) -> bool {
        if !self.open {
            return false;
        }
        if self.pending.take().is_none() {
            self.toggle()
        }
        true
    }
}

impl Game {
    fn bindings_changed(&mut self) {
        self.held = None;
        self.arrow_keys.clear();
        self.ui.show_big_map(false);
        self.save_settings();
    }

    pub(crate) fn save_settings(&self) {
        if self.settings.persist {
            self.ui.prefs.save()
        }
    }

    /// Speaks `lang` from now on: what is open says it at once, and what came into view by
    /// name is named again.
    fn set_lang(&mut self, lang: data::Lang) {
        if data::lang() == lang {
            return;
        }
        data::set_lang(lang);
        if self.settings.persist {
            crate::keep_lang();
        }
        self.kinds = &data::get().monsters;
        for m in &mut self.monsters {
            if let Some(kind) = self.kinds.get(&m.kind.key) {
                m.kind.name.clone_from(&kind.name);
            }
        }
        for npc in &mut self.online.npcs {
            npc.relang();
        }
        crate::skill::relang(&mut self.ui.magics);
    }

    pub(crate) fn toggle_settings(&mut self) {
        self.settings_release();
        self.settings.toggle();
        self.sound.click(&self.vfs);
    }

    pub(crate) fn capture_binding(&mut self, b: Binding) -> bool {
        let Some(Pending::Listen(i)) = self.settings.pending else {
            return false;
        };
        if b.button == Button::Key(KeyCode::Escape) {
            self.settings.pending = None;
        } else if b.allowed() {
            if let Some(other) = self.ui.prefs.find(b).filter(|&j| j != i) {
                self.settings.pending = Some(Pending::Swap(i, other));
            } else {
                self.ui.prefs.assign(i, b);
                self.settings.pending = None;
                self.bindings_changed();
            }
            self.sound.click(&self.vfs);
        }
        true
    }

    pub(crate) fn settings_press(&mut self, b: Binding, now: f64) -> bool {
        use Control::*;
        if !self.settings.open || self.editing() {
            return false;
        }
        let mouse = self.ui.mouse;
        let control = self.settings.board.control_at(mouse);
        let listening_here =
            matches!(self.settings.pending, Some(Pending::Listen(i)) if control == Some(Bind(i)));
        if (b.button != Button::Mouse(MouseButton::Left) || control.is_none() || listening_here)
            && self.capture_binding(b)
        {
            return true;
        }
        if !self.settings.over(mouse) {
            return false;
        }
        if b.button != Button::Mouse(MouseButton::Left) {
            return true;
        }
        self.ui.blur_chat();
        self.leave_field(now);
        if let Some(c @ Language(lang)) = control {
            self.settings.board.pressed = Some(c);
            self.set_lang(lang);
            self.sound.click(&self.vfs);
            return true;
        }
        let w = &mut self.settings;
        let Some(c) = control else { return true };
        w.board.pressed = Some(c);
        let prefs = &mut self.ui.prefs;
        match c {
            Drag => {
                w.grip = mouse - w.at.unwrap();
                return true;
            }
            Music | Effects => {
                self.settings_move();
                return true;
            }
            Close => w.toggle(),
            Tab(tab) => {
                w.tab = tab;
                w.pending = None;
            }
            Interface(percent) => {
                prefs.interface = percent;
                self.save_settings();
            }
            Bind(i) => w.pending = Some(Pending::Listen(i)),
            Reset => w.pending = Some(Pending::Reset),
            Cancel => w.pending = None,
            Confirm => {
                match w.pending.take() {
                    Some(Pending::Swap(i, j)) => prefs.assign(i, prefs.binding(j)),
                    Some(Pending::Reset) => prefs.keys.clear(),
                    _ => {}
                }
                self.bindings_changed();
            }
            _ => {
                let check = match c {
                    Background => &mut prefs.background,
                    Fullscreen => &mut prefs.fullscreen,
                    Shake => &mut prefs.shake,
                    Players => &mut prefs.players,
                    Monsters => &mut prefs.monsters,
                    Status => &mut prefs.status,
                    Kills => &mut prefs.kills,
                    HoldAim => &mut prefs.hold_aim,
                    _ => unreachable!(),
                };
                *check = !*check;
                self.save_settings();
            }
        }
        self.sound.click(&self.vfs);
        true
    }

    pub(crate) fn settings_move(&mut self) {
        let w = &mut self.settings;
        let mouse = self.ui.mouse;
        match w.board.pressed {
            Some(Control::Drag) => w.at = Some(mouse - w.grip),
            Some(c @ (Control::Music | Control::Effects)) => {
                if let Some(v) = w.board.slide(c, mouse) {
                    let p = &mut self.ui.prefs;
                    let value = (v * 100.).round() as u8;
                    if c == Control::Music {
                        p.music = value
                    } else {
                        p.effects = value
                    }
                    self.sound.levels(p);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn settings_release(&mut self) -> bool {
        let Some(c) = self.settings.board.pressed.take() else {
            return false;
        };
        if matches!(c, Control::Music | Control::Effects) {
            self.save_settings();
            if c == Control::Effects {
                self.sound.click(&self.vfs);
            }
        }
        true
    }

    /// The settings window, shown once its pictures are in.
    pub(crate) fn draw_settings(&mut self, gfx: &mut Gfx, screen: Vec2, dpi: f32) {
        let window = gfx.begin_window(&self.hud_frame, "settings");
        self.settings_window(gfx, screen, dpi);
        gfx.end_window(&mut self.hud_frame, window);
    }

    fn settings_window(&mut self, gfx: &mut Gfx, screen: Vec2, dpi: f32) {
        let w = &mut self.settings;
        let Some((at, size)) = w.bounds(screen) else {
            return;
        };
        let prev = self.hud_frame.set_snap_origin(at);
        w.board.begin();
        w.at = Some(at);
        let mut p = Panel {
            ui: &self.ui,
            gfx,
            f: &mut self.hud_frame,
            board: &mut w.board,
            dpi,
        };
        p.window(at, size);
        p.control(Control::Drag, at, Vec2::new(size.x, 32.));
        let title = text("settings");
        let pos = at
            + Vec2::new(
                ((size.x - p.ui.title.width(title, PX + 2.)) / 2.).round(),
                11.,
            );
        p.ui.title.draw(p.gfx, p.f, title, pos, PX + 2., BRASS, dpi);
        p.close(Control::Close, at + Vec2::new(size.x - 30., 12.));
        for (i, (tab, label)) in [
            (Tab::General, "settings_general"),
            (Tab::Controls, "settings_controls"),
            (Tab::Bars, "settings_bars"),
        ]
        .into_iter()
        .enumerate()
        {
            p.pill(
                text(label),
                Control::Tab(tab),
                at + Vec2::new(19. + 158. * i as f32, 38.),
                152.,
                w.tab == tab,
            );
        }

        let prefs = &self.ui.prefs;
        let content = at + Vec2::new(24., 73.);
        if w.tab == Tab::General {
            heading(&mut p, "settings_audio", content, 458.);
            for (y, label, c, v) in [
                (24., "settings_music", Control::Music, prefs.music),
                (55., "settings_effects", Control::Effects, prefs.effects),
            ] {
                let row = content + Vec2::Y * y;
                p.text(text(label), row + Vec2::Y * 5., PX, CREAM);
                p.slider(c, row + Vec2::X * 126., 280., v as f32 / 100.);
                let value = data::percent(v);
                p.text(
                    &value,
                    row + Vec2::new(458. - p.width(&value), 5.),
                    PX,
                    CREAM,
                );
            }
            p.check(
                text("settings_background"),
                Control::Background,
                content + Vec2::Y * 86.,
                prefs.background,
            );
            let content = content + Vec2::Y * 30.;
            heading(&mut p, "settings_display", content + Vec2::Y * 93., 458.);
            for (i, (label, c, on)) in [
                ("settings_fullscreen", Control::Fullscreen, prefs.fullscreen),
                ("settings_shake", Control::Shake, prefs.shake),
                ("settings_players", Control::Players, prefs.players),
                ("settings_monsters", Control::Monsters, prefs.monsters),
                ("settings_status", Control::Status, prefs.status),
                ("settings_kills", Control::Kills, prefs.kills),
            ]
            .into_iter()
            .enumerate()
            {
                p.check(
                    text(label),
                    c,
                    content + Vec2::new((i % 2) as f32 * 242., 122. + (i / 2) as f32 * 30.),
                    on,
                );
            }
            let row = content + Vec2::Y * 222.;
            heading(&mut p, "settings_interface", row, 458.);
            for (i, (percent, label)) in SIZES.into_iter().enumerate() {
                p.pill(
                    text(label),
                    Control::Interface(percent),
                    row + Vec2::new(i as f32 * 155., 24.),
                    148.,
                    prefs.interface == percent,
                );
            }
            let row = content + Vec2::Y * 282.;
            heading(&mut p, "settings_language", row, 458.);
            for (i, lang) in data::Lang::ALL.into_iter().enumerate() {
                p.pill(
                    lang.name(),
                    Control::Language(lang),
                    row + Vec2::new(i as f32 * 155., 24.),
                    148.,
                    data::lang() == lang,
                );
            }
            return;
        }

        let groups = if w.tab == Tab::Controls {
            let actions = control(Action::Attack);
            [
                ("settings_movement", 0..actions),
                ("settings_actions", actions..control(Action::Skill(0))),
            ]
        } else {
            [
                (
                    "settings_skills",
                    control(Action::Skill(0))..control(Action::Item(0)),
                ),
                ("settings_items", control(Action::Item(0))..CONTROLS.len()),
            ]
        };
        for (column, (title, range)) in groups.into_iter().enumerate() {
            let pos = content + Vec2::X * (column as f32 * 242.);
            heading(&mut p, title, pos, 216.);
            for (r, i) in range.enumerate() {
                let row = pos + Vec2::Y * (23. + r as f32 * ROW_STEP);
                let active = matches!(w.pending, Some(Pending::Listen(n)) if n == i);
                let swap = matches!(w.pending, Some(Pending::Swap(a, b)) if i == a || i == b);
                p.text(
                    &action_name(i),
                    row + Vec2::Y * 4.,
                    PX,
                    if active || swap { BRASS } else { CREAM },
                );
                let key = if active {
                    text("bind_listen").to_owned()
                } else {
                    prefs.binding(i).label(false)
                };
                // The buttons' font has no arrows.
                let arrow = key.contains(['↑', '↓', '←', '→']);
                let place = row + Vec2::X * 102.;
                p.pill(
                    if arrow { "" } else { &key },
                    Control::Bind(i),
                    place,
                    114.,
                    active || swap,
                );
                if arrow {
                    let x = ((114. - p.width(&key)) / 2.).round();
                    p.text(&key, place + Vec2::new(x, 4.), PX, CREAM);
                }
            }
        }
        if w.tab == Tab::Bars {
            p.check(
                text("settings_hold_aim"),
                Control::HoldAim,
                content + Vec2::Y * 207.,
                prefs.hold_aim,
            );
        }
        let bottom = at + Vec2::new(24., size.y - 43.);
        match w.pending {
            Some(Pending::Reset | Pending::Swap(..)) => {
                let (question, yes) = if let Some(Pending::Swap(i, j)) = w.pending {
                    (
                        text("bind_swap")
                            .replacen("%s", &action_name(i), 1)
                            .replacen("%s", &action_name(j), 1),
                        "bind_swap_yes",
                    )
                } else {
                    (text("bind_reset_question").to_owned(), "bind_reset_yes")
                };
                let px = p.ui.font.fit(&question, 266., PX);
                p.text(&question, bottom + Vec2::Y * 4., px, CREAM);
                p.pill(
                    text(yes),
                    Control::Confirm,
                    bottom + Vec2::X * 272.,
                    90.,
                    false,
                );
                p.pill(
                    text("bind_cancel"),
                    Control::Cancel,
                    bottom + Vec2::X * 368.,
                    90.,
                    false,
                );
            }
            Some(Pending::Listen(_)) => {
                p.pill(
                    text("bind_cancel"),
                    Control::Cancel,
                    bottom + Vec2::X * 149.,
                    160.,
                    false,
                );
            }
            None => {
                p.pill(
                    text("bind_reset"),
                    Control::Reset,
                    bottom + Vec2::X * 149.,
                    160.,
                    false,
                );
            }
        }
        self.hud_frame.restore_snap_origin(prev);
    }
}

fn heading(p: &mut Panel<Control>, label: &str, at: Vec2, width: f32) {
    let s = text(label);
    p.text(s, at, PX, BRASS);
    let x = p.width(s) + 9.;
    kit::fill(
        p.gfx,
        p.f,
        at + Vec2::new(x, 8.),
        Vec2::new(width - x, 1.),
        BRASS_DARK,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode::*;

    #[test]
    fn defaults_are_distinct_and_cover_both_bars() {
        let p = Preferences::default();
        for &(a, _, b) in CONTROLS {
            assert!(b.allowed());
            assert_eq!(p.action(b), Some(a));
        }
        for k in 0..crate::ui::QUICK {
            assert_eq!(p.cap(Action::Skill(k)), ["Q", "W", "E", "R", "T"][k]);
        }
        for k in 0..crate::ui::bar::SLOTS {
            assert_eq!(p.cap(Action::Item(k)), (k + 1).to_string());
        }
        for reserved in [Escape, Enter, Tab, F12, ControlLeft] {
            assert!(!key(reserved).allowed());
        }
    }

    #[test]
    fn preferences_round_trip_including_mouse_buttons_and_modifiers() {
        let mut p = Preferences {
            music: 0,
            effects: 67,
            players: false,
            ..Default::default()
        };
        let sit = p.find(key(Space)).unwrap();
        p.assign(sit, click(Modifier::Plain));
        let alt = Binding::new(Button::Mouse(MouseButton::Back), ModifiersState::ALT);
        p.assign(p.find(key(KeyT)).unwrap(), alt);
        let extra = Binding::new(
            Button::Mouse(MouseButton::Other(9)),
            ModifiersState::empty(),
        );
        p.assign(p.find(key(KeyR)).unwrap(), extra);
        let p: Preferences = toml::from_str(&toml::to_string(&p).unwrap()).unwrap();
        assert_eq!(p.action(extra), Some(Action::Skill(3)));
        assert_eq!((p.music, p.effects, p.players), (0, 67, false));
        assert_eq!(p.action(key(Space)), Some(Action::Move));
        assert_eq!(p.action(click(Modifier::Plain)), Some(Action::Sit));
        assert_eq!(p.action(alt), Some(Action::Skill(4)));
        assert_eq!(p.action(key(KeyT)), None);
    }

    #[test]
    fn settings_respect_chat_and_capture_only_the_requested_input() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.ui.focus_chat();
        g.press_binding(key(KeyO), None, 0.);
        assert!(!g.settings.open);
        g.ui.blur_chat();
        g.press_binding(key(KeyO), None, 0.);
        assert!(g.settings.open);
        let q = g.ui.prefs.find(key(KeyQ)).unwrap();
        g.settings.pending = Some(Pending::Listen(q));
        assert!(g.capture_binding(key(KeyW)));
        assert!(matches!(g.settings.pending, Some(Pending::Swap(..))));
        assert_eq!(g.ui.prefs.cap(Action::Skill(0)), "Q");
        assert!(g.settings.escape());
        assert!(g.settings.open);
        g.settings.pending = Some(Pending::Listen(q));
        assert!(g.capture_binding(key(KeyH)));
        assert_eq!(g.ui.prefs.cap(Action::Skill(0)), "H");
        assert!(!g.capture_binding(key(KeyQ)));
        assert!(g.settings.escape());
        assert!(!g.settings.open);
    }

    #[test]
    fn remapped_movement_ends_on_release_even_after_modifiers_change() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        let up = g.ui.prefs.find(key(ArrowUp)).unwrap();
        let b = Binding::new(Button::Mouse(MouseButton::Middle), ModifiersState::SHIFT);
        g.ui.prefs.assign(up, b);
        g.press_binding(b, None, 0.);
        assert!(g.arrow_keys.contains(&ArrowUp));
        g.release_button(b.button);
        assert!(g.arrow_keys.is_empty());
        let walk = g.ui.prefs.find(click(Modifier::Plain)).unwrap();
        g.ui.prefs.assign(walk, key(KeyH));
        g.press_binding(key(KeyH), Some(g.hero.pos + Vec2::X * 50.), 1.);
        assert_eq!(g.held, Some(Button::Key(KeyH)));
        g.release_button(Button::Mouse(MouseButton::Left));
        assert!(g.held.is_some());
        g.release_button(Button::Key(KeyH));
        assert!(g.held.is_none());
    }
}
