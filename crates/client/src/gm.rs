//! What a game master has over the game: a bar along the top, and windows to change the hero,
//! take items and monsters, and tune movement and graphics. The world editor is in `editor`.

use std::collections::VecDeque;

use anyhow::{Context, Result, bail, ensure};
use glam::{IVec2, Vec2};
use rules::gear::is_arrow;
use winit::keyboard::KeyCode;

use crate::Game;
use crate::editor::{AMOUNTS, BRUSHES, Editor, Layer, New, SPREADS, Thing, Tool};
use crate::gfx::{Gfx, Graphics};
use crate::hero::Profession;
use crate::kit::{CREAM, Pen};
use crate::panel::{Board, Entry, Field, Icon, List, PAD, Panel, ROW, Row, TITLE};
use crate::skill::{Skill, class_skills};
use crate::text::PX;
use crate::ui::{Gear, Stack};

/// The bars along the top and bottom, the list on the left, and the windows.
pub(crate) const BAR: f32 = 42.0;
pub(crate) const OUTLINE: f32 = 262.0;
const WINDOW: f32 = 276.0;
const PICKER: f32 = 290.0;
const FRAME_HISTORY: usize = 120;
/// Room for the arrow on a button that drops a list.
const DROP: f32 = 22.0;
const TOAST_MS: f64 = 5000.0;
/// Faces are numbered below this.
const MAX_FACE: u16 = 1000;
/// The way each of the eight directions looks on screen.
const WAYS: [&str; 8] = [
    "Down",
    "Down right",
    "Right",
    "Up right",
    "Up",
    "Up left",
    "Left",
    "Down left",
];

/// What a class button makes the hero: level 1 in plain gear; level 139 in the same, with
/// every spell; level 139 in the best Super gear, every spell at its top level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Preset {
    #[default]
    Starter,
    Skilled,
    Maxed,
}

/// A class button: its first and last professions, the item families (id / 1000) each slot
/// takes from besides `JEWELS`, and what goes in the bag (the archer's knife for Path of Shadow).
struct Class {
    name: &'static str,
    first: u8,
    top: u8,
    gear: &'static [(Gear, &'static [u32])],
    bag: &'static [u32],
}

const JEWELS: [(Gear, &[u32]); 5] = [
    (Gear::Neck, &[120]),
    (Gear::Ring, &[150, 151]),
    (Gear::Boots, &[160]),
    (Gear::Steed, &[300]),
    (Gear::Crop, &[203]),
];

pub(crate) const CLASS_COUNT: usize = CLASSES.len();

const TAOIST_GEAR: &[(Gear, &[u32])] = &[
    (Gear::Head, &[114]),
    (Gear::Body, &[134]),
    (Gear::Right, &[421]),
    (Gear::Neck, &[121]),
    (Gear::Ring, &[152]),
];

const CLASSES: [Class; 8] = [
    Class {
        name: "Trojan",
        first: 10,
        top: 15,
        bag: &[],
        gear: &[
            (Gear::Head, &[118]),
            (Gear::Body, &[130]),
            (Gear::Right, &[420]),
            (Gear::Left, &[410]),
        ],
    },
    Class {
        name: "Warrior",
        first: 20,
        top: 25,
        bag: &[],
        gear: &[
            (Gear::Head, &[111]),
            (Gear::Body, &[131]),
            (Gear::Right, &[410]),
            (Gear::Left, &[900]),
        ],
    },
    Class {
        name: "Archer",
        first: 40,
        top: 45,
        bag: &[613],
        gear: &[
            (Gear::Head, &[113]),
            (Gear::Body, &[133]),
            (Gear::Right, &[500]),
            (Gear::Left, &[1050]),
        ],
    },
    Class {
        name: "Ninja",
        first: 50,
        top: 55,
        bag: &[511],
        gear: &[
            (Gear::Head, &[112, 123]),
            (Gear::Body, &[135]),
            (Gear::Right, &[601]),
            (Gear::Left, &[601]),
        ],
    },
    Class {
        name: "Monk",
        first: 60,
        top: 65,
        bag: &[],
        gear: &[
            (Gear::Body, &[136]),
            (Gear::Right, &[610]),
            (Gear::Left, &[610]),
        ],
    },
    Class {
        name: "Pirate",
        first: 70,
        top: 75,
        bag: &[],
        gear: &[
            (Gear::Body, &[139]),
            (Gear::Right, &[611]),
            (Gear::Left, &[612]),
        ],
    },
    Class {
        name: "Fire",
        first: 100,
        top: 145,
        bag: &[],
        gear: TAOIST_GEAR,
    },
    Class {
        name: "Water",
        first: 100,
        top: 135,
        bag: &[],
        gear: TAOIST_GEAR,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Win {
    Hero,
    Items,
    Monsters,
    Movement,
    Graphics,
}
const WINS: [(Win, &str); 5] = [
    (Win::Hero, "Hero"),
    (Win::Items, "Items"),
    (Win::Monsters, "Monsters"),
    (Win::Movement, "Movement"),
    (Win::Graphics, "Graphics"),
];

/// What the list with a search picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Picker {
    /// The map to go to.
    Map,
    Item,
    /// One monster to put in the world.
    Monster,
    NewNpc,
    NewSpawn,
    NewPortal,
    Look,
    Face,
    /// The monster of the picked spawn.
    Kind,
    /// Where the picked portal leads.
    Destination,
    /// The map of the picked revive point.
    ReviveMap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slide {
    Brush,
    Zoom,
    Amount,
    Spread,
    Walk,
    Run,
    RunBonus,
    RideWalk,
    RideRun,
    Steed,
    Charge,
    StepMs,
    JumpMs,
    Sharpen,
    Water,
    Clouds,
    Sand,
    Grade,
    Light,
    Rim,
    Shadows,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Close,
    Edit(Field),
    Slide(Slide),
    /// Takes a window by its title.
    Grip(Win),
    Window(Win),
    Picker(Picker),
    ClosePicker,
    /// The `n`th choice of the picker.
    Choose(usize),
    /// Edit the world, or play.
    EditWorld(bool),
    PlayHere,
    Tool(Tool),
    Layer(Layer),
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    WholeMap,
    Visit(Thing),
    ClosePicked,
    /// The look, face or monster beside the picked thing's.
    Step(Picker, i32),
    Turn(i32),
    Duplicate,
    Delete,
    /// Takes up the revive or start point, to put on this map.
    PutPoint,
    PickLanding,
    GoThrough,
    StopLanding,
    Class(usize),
    Preset(Preset),
    Become,
    SetLevel,
    Refill,
    Give,
    ClearBag,
    Filter,
    Edges,
    Vsync,
    Smoothing(u32),
    ResetGraphics,
    ResetMovement,
    /// Others see that the hero is a game master's, or do not.
    ShowRole,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Value {
    Map(net::MapId),
    Item(u32),
    Monster(&'static str),
    Look(u32),
    Face(Option<u16>),
}

/// One thing the picker lists.
struct Choice {
    value: Value,
    name: String,
    note: String,
    /// A face's picture.
    picture: String,
}

pub(crate) struct Gm {
    pub open: bool,
    pub editor: Editor,
    pub board: Board,
    pub graphics: Graphics,
    /// Frames drawn in the last second, and the slowest of them in ms.
    pub frames: (u32, f64),
    /// The last frames' times in ms, oldest first.
    frame_times: VecDeque<f32>,
    /// Frames so far this second, when the second began, its slowest frame, and the last frame.
    counting: (u32, f64, f64, f64),
    /// The GPU and its graphics API.
    adapter: String,
    /// The open windows, back to front, and how far each was moved.
    windows: Vec<Win>,
    moved: [Vec2; 5],
    grip: Option<(Win, Vec2)>,
    pub picker: Option<Picker>,
    /// What the picker and its search found, kept until either changes.
    choices: Vec<Choice>,
    chosen: Option<(Picker, String)>,
    /// The choice the arrow keys are on.
    cursor: usize,
    class: usize,
    preset: Preset,
    /// The item in hand.
    item: Option<u32>,
    sure: bool,
    /// Brings what is picked into view on the list.
    pub reveal: bool,
    toast: Option<(String, Option<f64>)>,
    pub overview_key: String,
}

impl Default for Gm {
    fn default() -> Self {
        let mut board = Board::default();
        board.set(Field::Amount, "1");
        Self {
            open: false,
            editor: Editor::new(),
            board,
            graphics: Graphics::default(),
            frames: (0, 0.0),
            frame_times: VecDeque::with_capacity(FRAME_HISTORY),
            counting: (0, 0.0, 0.0, 0.0),
            adapter: String::new(),
            windows: Vec::new(),
            moved: [Vec2::ZERO; 5],
            grip: None,
            picker: None,
            choices: Vec::new(),
            chosen: None,
            cursor: 0,
            class: 0,
            preset: Preset::default(),
            item: None,
            sure: false,
            reveal: false,
            toast: None,
            overview_key: String::new(),
        }
    }
}

impl Gm {
    pub fn set_adapter(&mut self, adapter: &wgpu::Adapter) {
        let info = adapter.get_info();
        self.adapter = format!("{}, {:?}", info.name, info.backend);
    }

    pub fn count_frame(&mut self, now: f64) {
        let (frames, since, worst, last) = &mut self.counting;
        *frames += 1;
        *worst = worst.max(now - *last);
        if self.frame_times.len() == FRAME_HISTORY {
            self.frame_times.pop_front();
        }
        self.frame_times.push_back((now - *last) as f32);
        *last = now;
        if now - *since >= 1000.0 {
            self.frames = (*frames, *worst);
            (*frames, *since, *worst) = (0, now, 0.0);
        }
    }

    /// Shows what went wrong.
    pub fn fail(&mut self, error: &str) {
        let mut chars = error.chars();
        let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
        self.toast = Some((first.unwrap_or_default() + chars.as_str(), None));
    }

    pub fn report(&mut self, result: Result<()>) {
        if let Err(e) = result {
            self.fail(&format!("{e:#}"));
        }
    }

    /// Shuts a picker that changes what was picked.
    pub fn close_side_picker(&mut self) {
        if !matches!(
            self.picker,
            None | Some(Picker::Map | Picker::Item | Picker::Monster)
        ) {
            self.picker = None;
        }
    }

    fn open_picker(&mut self, picker: Picker) {
        self.windows
            .retain(|w| !matches!(w, Win::Items | Win::Monsters));
        self.picker = Some(picker);
        self.chosen = None;
        self.board.set(Field::Search, "");
        self.board.edit(Field::Search);
        self.board.scroll_to(List::Picker, 0);
    }
}

/// Lowercase, Turkish letters as their plain Latin ones: "sulun" finds "Sülün".
fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'ı' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            c => c,
        })
        .filter(|&c| c != '\u{307}')
        .collect()
}

fn rank(choice: &Choice, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let (name, note) = (fold(&choice.name), fold(&choice.note));
    if note == query {
        return Some(0);
    }
    if note.starts_with(query) {
        return Some(1);
    }
    let first = query.split_whitespace().next().unwrap_or_default();
    query
        .split_whitespace()
        .all(|w| name.contains(w) || note.contains(w))
        .then(|| if name.starts_with(first) { 2 } else { 3 })
}

fn face_path(face: u16) -> String {
    format!("art/npc_{face}.png")
}

fn pair_text(at: [i32; 2]) -> String {
    format!("{}, {}", at[0], at[1])
}

/// Every monster, weakest first.
fn monster_kinds() -> Vec<&'static data::Monster> {
    let mut kinds: Vec<_> = (data::get().monsters.values())
        .filter(|m| !m.of_tower())
        .collect();
    kinds.sort_by_key(|m| (m.level, m.key.as_str()));
    kinds
}

fn monster(key: &str) -> Option<&'static data::Monster> {
    data::get().monsters.get(key)
}

impl Game {
    /// Opens the game master's bar, or shuts it with all that is under it.
    pub(crate) fn toggle_gm(&mut self) {
        if !self.gm.open && !self.online.role.commands() {
            return;
        }
        self.gm_let_go();
        self.gm.item = None;
        self.gm.board.focus = None;
        self.gm.sure = false;
        if self.gm.open {
            self.edit_world(false);
            self.gm.editor.on = false;
            self.gm.open = false;
            self.gm.board.begin();
            self.gm.board.begin();
        } else {
            self.gm.open = true;
            self.read_class();
        }
    }

    /// Lets go of what the mouse and keys hold, putting it back.
    pub(crate) fn gm_let_go(&mut self) {
        self.put_back();
        self.gm.editor.let_go();
        self.gm.board.pressed = None;
        self.gm.grip = None;
    }

    fn read_class(&mut self) {
        let p = self.hero.profession.0;
        self.gm.class = CLASSES
            .iter()
            .position(|c| p / 10 == c.top / 10)
            .or_else(|| CLASSES.iter().position(|c| p / 10 == c.first / 10))
            .unwrap_or(self.gm.class);
    }

    /// The hero goes to `map`, to `cell` or where that map is entered.
    pub(crate) fn travel(&mut self, map: net::MapId, cell: Option<IVec2>, now: f64) -> Result<()> {
        self.change_map(map, cell, now)?;
        self.send_teleport();
        Ok(())
    }

    /// Puts the hero on `cell` of this map.
    pub(crate) fn gm_teleport(&mut self, cell: IVec2, now: f64) {
        self.reposition(cell, now);
        self.send_teleport();
    }

    /// A press of the main button; whether it was the game master's. `more` keeps what is put
    /// down in hand.
    pub(crate) fn gm_press(&mut self, more: bool, now: f64) -> bool {
        if !self.gm.open {
            return false;
        }
        let mouse = self.ui.mouse;
        if self.gm.board.over(mouse) {
            let action = self.gm.board.control_at(mouse);
            // What was typed takes hold before the button does.
            if self.gm.board.focus.map(Action::Edit) != action {
                self.leave_field(now);
            }
            self.ui.blur_chat();
            if let Some(action) = action {
                self.gm.board.pressed = Some(action);
                self.gm_action(action, now);
            }
            return true;
        }
        self.leave_field(now);
        if self.gm.item.is_some() {
            return true;
        }
        if self.editing() {
            if self.gm.picker == Some(Picker::Map) {
                self.gm.picker = None;
            }
            self.editor_press(more, now);
            return true;
        }
        if self.ui.over_ui() {
            let Some(point) = self.ui.minimap_point() else {
                return false;
            };
            let cell = self.world.nearest_walkable(self.world.world_to_cell(point));
            if self.world.walkable(cell) {
                self.gm_teleport(cell, now);
            }
            return true;
        }
        if self.gm.editor.adding.is_some() {
            self.editor_press(more, now);
            return true;
        }
        false
    }

    /// The mouse moved.
    pub(crate) fn gm_move(&mut self) {
        if !self.gm.open {
            return;
        }
        let mouse = self.ui.mouse;
        if let Some((win, from)) = self.gm.grip {
            self.gm.moved[win as usize] = mouse - from;
        } else if let Some(Action::Slide(slide)) = self.gm.board.pressed {
            if let Some(at) = self.gm.board.slide(Action::Slide(slide), mouse) {
                self.set_slide(slide, at);
            }
        } else if self.gm.board.pressed.is_none() && self.editing() {
            self.editor_move();
        }
    }

    /// The main button came up; whether it was the game master's.
    pub(crate) fn gm_release(&mut self, world_mouse: Option<Vec2>, now: f64) -> bool {
        if !self.gm.open {
            return false;
        }
        self.gm.grip = None;
        if let Some(action) = self.gm.board.pressed.take() {
            if let Action::Slide(Slide::Amount | Slide::Spread) = action
                && let Some(Thing::Spawn(id)) = self.gm.editor.picked
                && let Some(spawn) = self.edit_spawn(id).cloned()
            {
                self.change_spawn(id, spawn, true);
            }
            // An item dragged off its list drops where the button comes up.
            if !matches!(action, Action::Choose(_)) || self.gm.board.over(self.ui.mouse) {
                return true;
            }
        }
        if let Some(id) = self.gm.item {
            if !self.gm.board.over(self.ui.mouse)
                && let Some(pos) = world_mouse
            {
                self.gm.item = None;
                self.ui.cancel_pointer();
                let result = self.drop_item_in_hand(id, pos);
                self.gm.report(result);
            }
            return true;
        }
        if self.editing() {
            self.editor_release(now);
            return true;
        }
        false
    }

    /// A press of another button; whether the editor took it to move the view.
    pub(crate) fn gm_grab(&mut self) -> bool {
        let free = !self.gm.board.over(self.ui.mouse);
        if self.editing() && free {
            self.editor_grab();
        }
        self.gm.open && (self.editing() || !free)
    }

    /// Scrolls a list, or zooms or moves the editor's view; `lines` are notches of a wheel,
    /// `pixels` a finger's way on a trackpad.
    pub(crate) fn gm_scroll(&mut self, lines: f32, pixels: Option<Vec2>, zoom: bool) -> bool {
        if !self.gm.open {
            return false;
        }
        if self.gm.board.over(self.ui.mouse) {
            let small = lines.abs() < 1.0;
            let lines = if small { lines.round() } else { lines };
            self.gm.board.scroll(self.ui.mouse, lines as i32);
            return true;
        }
        if !self.editing() {
            return false;
        }
        match pixels {
            Some(by) if !zoom => {
                self.editor_pan(-by);
                self.editor_move();
            }
            Some(by) => self.editor_zoom((by.y * 0.004).exp(), true),
            None => self.editor_zoom(1.18f32.powf(lines), true),
        }
        true
    }

    pub(crate) fn gm_key(
        &mut self,
        code: Option<KeyCode>,
        text: Option<&str>,
        select: bool,
        shift: bool,
        repeat: bool,
        now: f64,
    ) -> bool {
        if code == Some(KeyCode::F12) {
            if !repeat {
                self.toggle_gm();
            }
            return true;
        }
        if !self.gm.open || self.ui.chat_focused() {
            return false;
        }
        if select && code == Some(KeyCode::KeyZ) {
            if !repeat {
                self.gm.board.focus = None;
                self.edit_history(shift);
            }
            return true;
        }
        if let Some(field) = self.gm.board.focus {
            self.field_key(field, code, text, select, shift, now);
            return true;
        }
        match code {
            Some(KeyCode::Tab) if !repeat => {
                self.gm_action(Action::EditWorld(!self.gm.editor.on), now);
            }
            Some(KeyCode::Escape) if self.gm.item.take().is_some() => {}
            Some(KeyCode::Escape)
                if self.gm.picker.is_some() && self.gm.editor.adding.is_none() =>
            {
                self.gm_action(Action::ClosePicker, now);
            }
            Some(KeyCode::Escape) if !self.editing() => {
                if self.gm.editor.adding.is_none() {
                    return false;
                }
                self.editor_escape(now);
            }
            Some(key) if self.editing() => self.editor_key(key, select, shift, now),
            _ => return self.editing(),
        }
        true
    }

    fn field_key(
        &mut self,
        field: Field,
        code: Option<KeyCode>,
        text: Option<&str>,
        select: bool,
        shift: bool,
        now: f64,
    ) {
        if field == Field::Search {
            self.update_choices();
        }
        match code {
            Some(KeyCode::Escape) => {
                self.gm.board.focus = None;
                match field {
                    Field::Search => self.gm_action(Action::ClosePicker, now),
                    Field::Outline => self.gm.board.set(Field::Outline, ""),
                    _ => {}
                }
            }
            Some(KeyCode::Tab) => {
                let mut fields = self.gm.board.fields();
                if shift {
                    fields.reverse();
                }
                self.leave_field(now);
                if let Some(i) = fields.iter().position(|&f| f == field) {
                    self.gm.board.edit(fields[(i + 1) % fields.len()]);
                }
            }
            Some(key @ (KeyCode::ArrowUp | KeyCode::ArrowDown)) if field == Field::Search => {
                let last = self.gm.choices.len().saturating_sub(1);
                let by = if key == KeyCode::ArrowUp { -1 } else { 1 };
                self.gm.cursor = self.gm.cursor.saturating_add_signed(by).min(last);
                let shown = self.picker_shown();
                self.gm.board.reveal(List::Picker, self.gm.cursor, shown);
                // A look, face or monster shows on the one picked at once.
                if matches!(
                    self.gm.picker,
                    Some(Picker::Look | Picker::Face | Picker::Kind)
                ) {
                    self.gm_action(Action::Choose(self.gm.cursor), now);
                }
            }
            Some(KeyCode::Enter | KeyCode::NumpadEnter) => match field {
                Field::Search => self.gm_action(Action::Choose(self.gm.cursor), now),
                Field::Amount => self.gm_action(Action::Give, now),
                _ => self.leave_field(now),
            },
            _ => {
                if self.gm.board.key(code, text, select) && field == Field::Search {
                    self.gm.cursor = 0;
                    self.gm.board.scroll_to(List::Picker, 0);
                }
            }
        }
    }

    /// Leaves the focused input; what was typed in it takes hold.
    pub(crate) fn leave_field(&mut self, now: f64) {
        if let Some(field) = self.gm.board.focus.take() {
            let result = self.commit(field, now);
            self.gm.report(result);
        }
    }

    fn commit(&mut self, field: Field, now: f64) -> Result<()> {
        let text = self.gm.board.value(field).to_owned();
        let number = || text.parse::<u32>().context("That is not a number");
        let cell = || -> Result<IVec2> {
            crate::pair(&text).context("A place is two numbers with a comma between")
        };
        let picked = self.gm.editor.picked;
        match (field, picked) {
            (Field::Search | Field::Outline | Field::Amount, _) => {}
            (Field::Level, _) => {
                let level = number()?;
                if level != self.hero.level {
                    self.set_level(level)?;
                }
            }
            (Field::Name | Field::Key, Some(Thing::Npc(id))) => {
                let Some((_, mut npc, at)) = self.edit_npc(id).cloned() else {
                    return Ok(());
                };
                ensure!(!text.is_empty(), "It can't be empty");
                if field == Field::Name {
                    npc.name = text;
                } else {
                    npc.key = text;
                }
                self.change_npc(id, npc, at);
            }
            (Field::Respawn, Some(Thing::Spawn(id))) => {
                let secs = number()?;
                ensure!(secs > 0, "Monsters take at least a second to come back");
                if let Some(mut spawn) = self.edit_spawn(id).cloned()
                    && spawn.respawn_secs != secs
                {
                    spawn.respawn_secs = secs;
                    self.change_spawn(id, spawn, true);
                }
            }
            (Field::Camp, Some(Thing::Spawn(id))) => {
                if let Some(mut spawn) = self.edit_spawn(id).cloned()
                    && spawn.camp != text
                {
                    spawn.camp = text;
                    self.change_spawn(id, spawn, true);
                }
            }
            (Field::Camp, Some(Thing::Camp(id))) => {
                if let Some(camp) = self.edit_spawn(id).map(|s| s.camp.clone())
                    && camp != text
                {
                    let (name, by) = (text, [0, 0]);
                    self.send_command(net::Command::ChangeCamp { camp, name, by });
                }
            }
            (Field::Landing, Some(Thing::Portal(id))) => {
                let Some(&portal) = self.edit_portal(id) else {
                    return Ok(());
                };
                let land = cell()?.to_array();
                if land != portal.land {
                    self.change_portal(id, net::PortalEdit { land, ..portal });
                }
            }
            (Field::Position, Some(thing)) => {
                let at = cell()?;
                // A revive point keeps the map it is on.
                match (thing, self.online.revive) {
                    (Thing::Revive, Some((map, old))) if map != self.world.id => {
                        if old != at.to_array() {
                            self.change_revive(Some((map, at.to_array())));
                        }
                    }
                    _ if self.cell_of(thing) != Some(at) => self.move_thing(thing, at, now)?,
                    _ => {}
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Shows what each input is about, but for the one being typed in.
    fn fill_fields(&mut self) {
        let mut fields = vec![(Field::Level, self.hero.level.to_string())];
        let at = |c: Option<IVec2>| c.map_or(String::new(), |c| pair_text(c.to_array()));
        if let Some(thing) = self.gm.editor.picked {
            let place = match thing {
                Thing::Revive => self.online.revive.map(|r| IVec2::from_array(r.1)),
                _ => self.cell_of(thing),
            };
            fields.push((Field::Position, at(place)));
            match thing {
                Thing::Npc(id) => {
                    if let Some((_, npc, _)) = self.edit_npc(id) {
                        fields.push((Field::Name, npc.name.clone()));
                        fields.push((Field::Key, npc.key.clone()));
                    }
                }
                Thing::Spawn(id) => {
                    if let Some(s) = self.edit_spawn(id) {
                        fields.push((Field::Respawn, s.respawn_secs.to_string()));
                        fields.push((Field::Camp, s.camp.clone()));
                    }
                }
                Thing::Camp(id) => {
                    if let Some(s) = self.edit_spawn(id) {
                        fields.push((Field::Camp, s.camp.clone()));
                    }
                }
                Thing::Portal(id) => {
                    if let Some(p) = self.edit_portal(id) {
                        fields.push((Field::Landing, pair_text(p.land)));
                    }
                }
                _ => {}
            }
        }
        for (field, value) in fields {
            if self.gm.board.focus != Some(field) {
                self.gm.board.set(field, &value);
            }
        }
    }

    pub(crate) fn gm_action(&mut self, action: Action, now: f64) {
        if action != Action::ClearBag {
            self.gm.sure = false;
        }
        let result = self.run_gm_action(action, now);
        self.gm.report(result);
    }

    fn run_gm_action(&mut self, action: Action, now: f64) -> Result<()> {
        match action {
            Action::Close => self.toggle_gm(),
            Action::Edit(field) => self.gm.board.edit(field),
            Action::Slide(_) => self.gm_move(),
            Action::Grip(win) => {
                self.gm.windows.retain(|&w| w != win);
                self.gm.windows.push(win);
                let at = self.gm.moved[win as usize];
                self.gm.grip = Some((win, self.ui.mouse - at));
            }
            Action::Window(win) => {
                let picker = match win {
                    Win::Items => Some(Picker::Item),
                    Win::Monsters => Some(Picker::Monster),
                    _ => None,
                };
                if self.gm.windows.contains(&win) {
                    self.gm.windows.retain(|&w| w != win);
                    if picker.is_some() {
                        self.close_picker();
                    }
                } else {
                    if let Some(picker) = picker {
                        self.take_up(None);
                        self.gm.open_picker(picker);
                    }
                    self.gm.windows.push(win);
                }
            }
            Action::Picker(picker) if self.gm.picker == Some(picker) => self.close_picker(),
            Action::Picker(picker) => {
                if !matches!(picker, Picker::Map) {
                    self.take_up(None);
                }
                self.gm.open_picker(picker);
            }
            Action::ClosePicker => self.close_picker(),
            Action::Choose(n) => return self.choose(n, now),
            Action::EditWorld(on) => {
                self.gm.windows.clear();
                self.gm.picker = None;
                self.edit_world(on);
            }
            Action::PlayHere => {
                let at = self.editor_middle();
                let cell = self.world.nearest_walkable(self.world.world_to_cell(at));
                ensure!(self.world.walkable(cell), "No open cell near here");
                self.gm_teleport(cell, now);
                self.gm.picker = None;
                self.edit_world(false);
            }
            Action::Tool(tool) => {
                self.take_up(None);
                self.gm.close_side_picker();
                self.gm.editor.tool = tool;
            }
            Action::Layer(layer) => self.gm.editor.toggle_layer(layer),
            Action::Undo => self.edit_history(false),
            Action::Redo => self.edit_history(true),
            Action::ZoomIn => self.editor_zoom(1.25, false),
            Action::ZoomOut => self.editor_zoom(0.8, false),
            Action::WholeMap => self.whole_map(),
            Action::Visit(thing) => self.visit(thing),
            Action::ClosePicked => self.pick(None),
            Action::Step(picker, by) => self.step(picker, by),
            Action::Turn(by) => self.turn(by),
            Action::Duplicate => self.duplicate(),
            Action::Delete => self.delete_picked(),
            Action::PutPoint if self.gm.editor.picked == Some(Thing::Revive) => {
                self.take_up(Some(New::Revive));
            }
            Action::PickLanding if let Some(Thing::Portal(id)) = self.gm.editor.picked => {
                return self.pick_landing(id, now);
            }
            Action::PutPoint | Action::PickLanding => {}
            Action::StopLanding => self.editor_escape(now),
            Action::GoThrough => {
                let portal = match self.gm.editor.picked {
                    Some(Thing::Portal(id)) => self.edit_portal(id),
                    _ => None,
                };
                let Some(&p) = portal else { return Ok(()) };
                let land = IVec2::from_array(p.land);
                if p.to != self.world.id {
                    self.travel(p.to, Some(land), now)?;
                } else {
                    self.gm_teleport(self.world.nearest_walkable(land), now);
                }
                self.visit(Thing::Hero);
            }
            Action::Class(n) => self.gm.class = n,
            Action::Preset(preset) => self.gm.preset = preset,
            Action::Become => self.become_class(self.gm.class, self.gm.preset),
            Action::SetLevel => return self.commit(Field::Level, now),
            // The server's word comes back in Vitals and Status.
            Action::Refill => self.send_command(net::Command::Refill),
            Action::Give => return self.give(),
            Action::ClearBag if !self.gm.sure => self.gm.sure = true,
            Action::ClearBag => {
                self.gm.sure = false;
                self.ui.inv.bag.fill(None);
                self.send_outfit();
            }
            Action::Filter => self.gm.graphics.filter ^= true,
            Action::Edges => self.gm.graphics.smooth_edges ^= true,
            Action::Vsync => self.gm.graphics.vsync ^= true,
            Action::Smoothing(n) => self.gm.graphics.smoothing = n,
            Action::ResetGraphics => self.gm.graphics = Graphics::default(),
            Action::ResetMovement => self.hero.movement = Default::default(),
            Action::ShowRole => self.show_role(!self.online.shows_role),
        }
        Ok(())
    }

    fn close_picker(&mut self) {
        self.gm.picker = None;
        self.gm.item = None;
        if !self.gm.editor.picking_landing() {
            self.take_up(None);
        }
        self.gm
            .windows
            .retain(|w| !matches!(w, Win::Items | Win::Monsters));
        if self.gm.board.focus == Some(Field::Search) {
            self.gm.board.focus = None;
        }
    }

    /// Finds what the open picker lists for what was typed.
    fn update_choices(&mut self) {
        let Some(picker) = self.gm.picker else {
            return;
        };
        let query = fold(self.gm.board.value(Field::Search));
        let key = (picker, query);
        if self.gm.chosen.as_ref() == Some(&key) {
            return;
        }
        let all = self.all_choices(picker).into_iter();
        let mut found: Vec<_> = all.filter_map(|c| Some((rank(&c, &key.1)?, c))).collect();
        found.sort_by_key(|f| f.0);
        self.gm.choices = found.into_iter().map(|f| f.1).collect();
        self.gm.cursor = 0;
        // It opens on what there is now.
        if key.1.is_empty()
            && let Some(now) = self.current(picker)
            && let Some(i) = self.gm.choices.iter().position(|c| c.value == now)
        {
            self.gm.cursor = i;
            let shown = self.picker_shown();
            let top = i.saturating_sub(shown / 2);
            self.gm.board.scroll_to(List::Picker, top);
        }
        self.gm.chosen = Some(key);
    }

    fn all_choices(&self, picker: Picker) -> Vec<Choice> {
        let choice = |value, name: String, note: String| Choice {
            value,
            name,
            note,
            picture: String::new(),
        };
        // Looks and faces have no names; the NPCs that have them name them.
        let named_by = |pick: &dyn Fn(&data::Npc) -> bool| {
            let npcs = data::get().npcs.iter().filter(|n| pick(n));
            let mut names: Vec<&str> = npcs.map(|n| n.name.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            names.join(", ")
        };
        match picker {
            Picker::Map | Picker::NewPortal | Picker::Destination | Picker::ReviveMap => {
                let mut maps: Vec<_> = data::get()
                    .maps()
                    .map(|(id, m)| choice(Value::Map(id), m.name.clone(), id.to_string()))
                    .collect();
                maps.sort_by_key(|c| fold(&c.name));
                maps
            }
            Picker::Item => {
                let mut items: Vec<_> = data::get().all_items().collect();
                items.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
                items
                    .into_iter()
                    .map(|i| choice(Value::Item(i.id), i.name.clone(), i.id.to_string()))
                    .collect()
            }
            Picker::Monster | Picker::NewSpawn | Picker::Kind => monster_kinds()
                .into_iter()
                .map(|m| {
                    let level = format!("Level {}", m.level);
                    choice(Value::Monster(&m.key), m.name.clone(), level)
                })
                .collect(),
            Picker::Look | Picker::NewNpc => self
                .db
                .npc_looks()
                .into_iter()
                .map(|look| {
                    let name = named_by(&|n| n.look == look);
                    choice(Value::Look(look), name, look.to_string())
                })
                .collect(),
            Picker::Face => (1..MAX_FACE)
                .filter(|&n| self.vfs.exists(&face_path(n)))
                .map(|face| Choice {
                    value: Value::Face(Some(face)),
                    name: named_by(&|n| n.face == Some(face)),
                    note: face.to_string(),
                    picture: face_path(face),
                })
                .collect(),
        }
    }

    /// What the thing a picker changes is now.
    fn current(&self, picker: Picker) -> Option<Value> {
        let (mut npc, mut spawn, mut portal) = (None, None, None);
        match self.gm.editor.picked {
            Some(Thing::Npc(id)) => npc = self.edit_npc(id).map(|n| &n.1),
            Some(Thing::Spawn(id)) => spawn = self.edit_spawn(id),
            Some(Thing::Portal(id)) => portal = self.edit_portal(id),
            _ => {}
        }
        let kind = |key: &str| monster(key).map(|m| Value::Monster(&m.key));
        match (picker, &self.gm.editor.adding) {
            (Picker::Map, _) => Some(Value::Map(self.world.id)),
            (Picker::Item, _) => self.gm.item.map(Value::Item),
            (Picker::NewNpc, Some(New::Npc(npc))) => Some(Value::Look(npc.look)),
            (Picker::Monster, Some(New::Monster(key))) => kind(key),
            (Picker::NewSpawn, Some(New::Spawn(s))) => kind(&s.monster),
            (Picker::NewPortal, Some(New::Portal(to))) => Some(Value::Map(*to)),
            (Picker::Look, _) => npc.map(|n| Value::Look(n.look)),
            (Picker::Face, _) => npc.map(|n| Value::Face(n.face)),
            (Picker::Kind, _) => kind(&spawn?.monster),
            (Picker::Destination, _) => portal.map(|p| Value::Map(p.to)),
            (Picker::ReviveMap, _) => self.online.revive.map(|r| Value::Map(r.0)),
            _ => None,
        }
    }

    fn choose(&mut self, n: usize, now: f64) -> Result<()> {
        let (Some(picker), Some(choice)) = (self.gm.picker, self.gm.choices.get(n)) else {
            return Ok(());
        };
        let (value, name) = (choice.value, choice.name.clone());
        self.gm.cursor = n;
        // Where a map is entered.
        let entry = |game: &Self, map: net::MapId| -> Result<IVec2> {
            let world;
            let world = if map == game.world.id {
                &game.world
            } else {
                world = crate::world::World::load(&game.vfs, map)?;
                &world
            };
            world.entry_cell().context("That map has no open cell")
        };
        match (picker, value) {
            (Picker::Map, Value::Map(map)) => {
                self.gm.picker = None;
                self.gm.board.focus = None;
                if map != self.world.id {
                    let far = self.gm.editor.far();
                    self.travel(map, None, now)?;
                    if far {
                        self.whole_map();
                    }
                }
            }
            (Picker::Item, Value::Item(id)) => self.gm.item = Some(id),
            (Picker::Monster, Value::Monster(key)) => {
                self.take_up(Some(New::Monster(key.to_owned())));
            }
            (Picker::NewNpc, Value::Look(look)) => {
                // Changing the look keeps the way it was turned.
                let dir = match &self.gm.editor.adding {
                    Some(New::Npc(npc)) => npc.dir,
                    _ => 0,
                };
                let npc = net::NpcEdit {
                    key: String::new(),
                    name: "NPC".into(),
                    look,
                    dir,
                    face: None,
                    shop: false,
                };
                self.take_up(Some(New::Npc(npc)));
            }
            (Picker::NewSpawn, Value::Monster(key)) => {
                let guard = monster(key).is_some_and(|m| m.guard);
                self.take_up(Some(New::Spawn(net::SpawnArea {
                    monster: key.to_owned(),
                    at: [0, 0],
                    dir: 0,
                    spread: if guard { 0 } else { 10 },
                    amount: if guard { 1 } else { 5 },
                    respawn_secs: 10,
                    camp: String::new(),
                })));
            }
            (Picker::NewPortal, Value::Map(to)) => self.take_up(Some(New::Portal(to))),
            (Picker::Look | Picker::Face | Picker::Kind, _) => self.set_picked(value),
            (Picker::Destination, Value::Map(to)) => {
                self.gm.picker = None;
                if let Some(Thing::Portal(id)) = self.gm.editor.picked
                    && let Some(&old) = self.edit_portal(id)
                    && old.to != to
                {
                    let land = entry(self, to)?.to_array();
                    self.change_portal(id, net::PortalEdit { to, land, ..old });
                }
            }
            (Picker::ReviveMap, Value::Map(map)) => {
                self.gm.picker = None;
                let at = entry(self, map)?.to_array();
                self.change_revive(Some((map, at)));
            }
            _ => bail!("{name} can't go there"),
        }
        Ok(())
    }

    /// Gives what is picked this look, face or monster.
    fn set_picked(&mut self, value: Value) {
        match (self.gm.editor.picked, value) {
            (Some(Thing::Npc(id)), _) => {
                let Some((_, mut npc, at)) = self.edit_npc(id).cloned() else {
                    return;
                };
                match value {
                    Value::Look(look) => npc.look = look,
                    Value::Face(face) => npc.face = face,
                    _ => {}
                }
                self.change_npc(id, npc, at);
            }
            (Some(Thing::Spawn(id)), Value::Monster(key)) => {
                if let Some(mut spawn) = self.edit_spawn(id).cloned()
                    && spawn.monster != key
                {
                    spawn.monster = key.to_owned();
                    self.change_spawn(id, spawn, true);
                }
            }
            _ => {}
        }
    }

    fn step(&mut self, picker: Picker, by: i32) {
        let mut values: Vec<Value> = match picker {
            Picker::Look => self.db.npc_looks().into_iter().map(Value::Look).collect(),
            Picker::Face => (1..MAX_FACE)
                .filter(|&n| self.vfs.exists(&face_path(n)))
                .map(|n| Value::Face(Some(n)))
                .collect(),
            _ => monster_kinds()
                .into_iter()
                .map(|m| Value::Monster(&m.key))
                .collect(),
        };
        if picker == Picker::Face {
            values.insert(0, Value::Face(None));
        }
        let now = self.current(picker);
        let at = values.iter().position(|v| Some(*v) == now).unwrap_or(0);
        let next = (at as i32 + by).rem_euclid(values.len() as i32) as usize;
        self.set_picked(values[next]);
    }

    fn set_level(&mut self, level: u32) -> Result<()> {
        let top = rules::hero::MAX_LEVEL;
        ensure!((1..=top).contains(&level), "A level is 1 to {top}");
        let (profession, _, _, hp, mp) = self.become_as_is();
        self.send_become(profession, level, 0, hp, mp);
        (self.hero.level, self.hero.exp) = (level, 0);
        Ok(())
    }

    fn show_role(&mut self, shows: bool) {
        self.online.shows_role = shows;
        self.send_command(net::Command::ShowRole(shows));
    }

    /// What `query` finds best in a picker's list.
    fn best(&self, picker: Picker, query: &str) -> Result<Value> {
        let query = fold(query);
        let all = self.all_choices(picker).into_iter();
        let found = all.filter_map(|c| {
            let name = fold(&c.name);
            Some(((name != query, rank(&c, &query)?, name.len()), c.value))
        });
        let best = found.min_by_key(|f| f.0).filter(|_| !query.is_empty());
        Ok(best.context(data::text("order_nothing"))?.1)
    }

    /// Does what a line of the chat that begins with / says.
    pub(crate) fn order(&mut self, line: &str, now: f64) {
        match self.run_order(line, now) {
            Ok(true) => {}
            Ok(false) => {
                self.ui.notice("orders_moderator");
                if self.online.role.commands() {
                    self.ui.notice("orders_gm");
                }
            }
            Err(e) => self.ui.refuse(net::Line::new(format!("{e:#}"))),
        }
    }

    /// False for an order there is not, or one that lacks something.
    fn run_order(&mut self, line: &str, now: f64) -> Result<bool> {
        let (order, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        // A number may follow a name.
        let (name, number) = match rest.rsplit_once(' ') {
            Some((name, n)) if let Ok(n) = n.parse::<u32>() => (name.trim(), Some(n)),
            _ => (rest, None),
        };
        let named = !name.is_empty();
        let gm = self.online.role.commands();
        match order {
            "/mute" if named => self.moderate(net::Moderation::Mute {
                name: name.into(),
                minutes: number.unwrap_or(net::MUTE_USUAL),
            }),
            "/unmute" if named => self.moderate(net::Moderation::Mute {
                name: rest.into(),
                minutes: 0,
            }),
            "/kick" if named => {
                self.moderate(net::Moderation::Kick { name: rest.into() });
            }
            "/gm" if gm => match rest {
                "" => self.show_role(!self.online.shows_role),
                "0" => self.show_role(false),
                "1" => self.show_role(true),
                _ => return Ok(false),
            },
            "/heal" if gm => self.send_command(net::Command::Refill),
            "/level" if gm && let Ok(level) = rest.parse() => self.set_level(level)?,
            "/goto" if gm && named => self.send_command(net::Command::GoTo(rest.into())),
            "/go" if gm && named => {
                let words: Vec<&str> = rest.split([' ', ',']).filter(|w| !w.is_empty()).collect();
                let (map, cell) = match words[..] {
                    [ref map @ .., x, y] if let (Ok(x), Ok(y)) = (x.parse(), y.parse()) => {
                        (map.join(" "), Some(IVec2::new(x, y)))
                    }
                    _ => (words.join(" "), None),
                };
                let map = match map.as_str() {
                    "" => self.world.id,
                    map => match self.best(Picker::Map, map)? {
                        Value::Map(map) => map,
                        _ => return Ok(false),
                    },
                };
                if map != self.world.id {
                    self.change_map(map, cell, now)?;
                }
                if let Some(cell) = cell {
                    let cell = self.world.nearest_walkable(cell);
                    ensure!(self.world.walkable(cell), "No open cell near here");
                    self.reposition(cell, now);
                }
                self.send_teleport();
            }
            "/item" if gm && named => {
                if let Value::Item(id) = self.best(Picker::Item, name)? {
                    self.give_item(id, number.unwrap_or(1))?;
                }
            }
            "/monster" if gm && named => {
                const MOST: usize = 20;
                if let Value::Monster(key) = self.best(Picker::Monster, name)? {
                    let here = self.hero.cell;
                    let mut cells: Vec<IVec2> = (-4..=4)
                        .flat_map(|x| (-4..=4).map(move |y| IVec2::new(x, y)))
                        .filter(|by| by.abs().max_element() > 1)
                        .map(|by| here + by)
                        .filter(|&cell| self.world.walkable(cell))
                        .collect();
                    cells.sort_by_key(|&cell| (cell - here).length_squared());
                    let count = (number.unwrap_or(1) as usize).min(MOST);
                    for cell in cells.into_iter().take(count) {
                        self.send_command(net::Command::SpawnMonster {
                            monster: key.to_owned(),
                            cell: cell.to_array(),
                        });
                    }
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Puts as many of the chosen item in the bag as asked.
    fn give(&mut self) -> Result<()> {
        let choice = self.gm.choices.get(self.gm.cursor);
        let Some(Value::Item(id)) = choice.map(|c| c.value) else {
            bail!("Choose an item");
        };
        let amount = self.gm.board.value(Field::Amount).parse().unwrap_or(0);
        self.give_item(id, amount)
    }

    fn give_item(&mut self, id: u32, amount: u32) -> Result<()> {
        ensure!(amount > 0, "How many?");
        // Arrows come in one stack; anything else one to a slot.
        let (count, each) = if is_arrow(id) {
            (1, amount)
        } else {
            (amount as usize, 1)
        };
        ensure!(
            count <= crate::ui::BAG && {
                let stacks = vec![Stack::from([id, each, 0]); count];
                self.ui.inv.room_for(&[], &stacks).is_some()
            },
            "Not enough room in the bag"
        );
        for _ in 0..count {
            self.send_command(net::Command::Give([id, each, 0]));
        }
        Ok(())
    }

    fn drop_item_in_hand(&mut self, id: u32, pos: Vec2) -> Result<()> {
        if let Some(cell) = self.ui.bag_cell_under_cursor() {
            let inv = &mut self.ui.inv;
            match inv.at_cell(cell) {
                Some(i) if inv.bag[i].is_some_and(|other| other.id == id && is_arrow(id)) => {
                    let other = inv.bag[i].as_mut().unwrap();
                    other.amount = other.amount.checked_add(1).context("The stack is full")?;
                }
                _ if inv.fits(cell, id) => {
                    inv.bag[cell] = Some([id, 1, 0].into());
                }
                _ => bail!("No room there in the bag"),
            }
            self.send_outfit();
            return Ok(());
        }
        ensure!(!self.ui.over_ui(), "Drop it on the ground or in the bag");
        let cell = self.world.world_to_cell(pos);
        ensure!(self.world.walkable(cell), "That cell is blocked");
        ensure!(
            !self.ground.iter().any(|item| item.cell == cell),
            "An item lies there already"
        );
        self.send_command(net::Command::SpawnItem {
            stack: [id, 1, 0],
            cell: cell.to_array(),
        });
        Ok(())
    }

    /// Dresses, levels and teaches the hero as `preset` makes `CLASSES[n]`, bag emptied. Plain
    /// gear is the lowest of each family (the level-1 Lucky weapons); Super gear the best the
    /// hero's level wears.
    pub(crate) fn become_class(&mut self, n: usize, preset: Preset) {
        let class = &CLASSES[n];
        let (level, profession) = match preset {
            Preset::Starter => (1, Profession(class.first)),
            _ => (139, Profession(class.top)),
        };
        let pick = |families: &[u32]| {
            let kin = data::get()
                .all_items()
                .filter(|i| families.contains(&(i.id / 1000)) && profession.meets(i.profession));
            let best = |i: &&data::Item| {
                let top = if rules::gear::is_steed(i.id) {
                    rules::gear::steed_lineage(i.id) == data::MAX_LINEAGE
                } else {
                    i.id % 10 == 9
                };
                (top, i.level, i.id)
            };
            let found = match preset {
                Preset::Maxed => kin.filter(|i| i.level <= level).max_by_key(best),
                _ => (kin.filter(|i| i.id % 10 <= 5)).min_by_key(|i| (i.level, i.id)),
            };
            found.map(|i| i.id)
        };
        let stack = |id: u32| Stack::from([id, if is_arrow(id) { 500 } else { 1 }, 0]);
        let inv = &mut self.ui.inv;
        inv.bag.fill(None);
        inv.worn.fill(None);
        inv.alt.fill(None);
        inv.alt_on = false;
        for &(gear, families) in JEWELS.iter().chain(class.gear) {
            inv.worn[gear as usize] = pick(families).map(stack);
        }
        for id in class.bag.iter().filter_map(|&family| pick(&[family])) {
            if let Some(cell) = inv.free_spot(id) {
                inv.bag[cell] = Some(stack(id));
            }
        }
        let mut skills = if preset == Preset::Starter {
            Vec::new()
        } else {
            class_skills(profession.0)
                .iter()
                .filter_map(|&id| {
                    let top = self.ui.magics.get(&id)?.ranks.len().checked_sub(1)?;
                    let level = if preset == Preset::Maxed { top } else { 0 };
                    Some(Skill { id, level })
                })
                .collect()
        };
        let starter = rules::skill::starter().into_iter();
        skills.extend(starter.map(|(id, level)| Skill { id, level }));
        self.send_become(profession.0, level, 0, u32::MAX, u32::MAX);
        crate::teach(&mut self.hero, &mut self.ui, skills);
        self.send_outfit();
        let (level_of_all, study) = match preset {
            Preset::Starter => (0, 0),
            Preset::Skilled => (3, 10_000),
            Preset::Maxed => (data::SUBCLASS_TOP, 0),
        };
        let mut subclasses = net::Subclasses {
            study,
            ..Default::default()
        };
        if level_of_all > 0 {
            let all = data::get().subclasses.iter().map(|s| s.key.clone());
            let level = level_of_all;
            subclasses.joined = all.map(|key| net::Subclass { key, level }).collect();
        }
        self.send_command(net::Command::Subclasses(subclasses.clone()));
        self.hero.subclasses = subclasses;
        self.hero.profession = profession;
        self.hero.level = level;
        self.hero.exp = 0;
        self.reset_combat();
        self.refresh_model();
        let stats = self.hero.stats(self.ui.worn_items());
        self.hero.hp = stats.max_hp;
        self.hero.mp = stats.max_mp;
        self.read_class();
    }

    fn reposition(&mut self, cell: IVec2, now: f64) {
        self.hero.teleport(&self.world, cell, now);
        self.target = None;
        self.pickup = None;
        self.landing_action = None;
        self.strikes.clear();
        self.arrows.clear();
        (self.next_swing, self.next_cast) = (now, now);
    }

    /// The hero's bag, gear and skills as they are now, for the server to take.
    fn send_outfit(&mut self) {
        let (bag, worn, alt) = self.ui.inv.stacks();
        let skills = self.hero.skills.iter().map(|s| (s.id, s.level)).collect();
        self.send_command(net::Command::Outfit {
            bag,
            worn,
            alt,
            alt_on: self.ui.inv.alt_on,
            skills,
        });
    }

    /// What a slider sets, between which values, in what steps; and how that reads.
    fn slide(&mut self, slide: Slide) -> Option<(&mut f32, f32, f32, f32, &'static str)> {
        let (m, g) = (&mut self.hero.movement, &mut self.gm.graphics);
        Some(match slide {
            Slide::Walk => (&mut m.walk, 0.5, 3.0, 0.02, ""),
            Slide::Run => (&mut m.run, 0.5, 3.0, 0.02, ""),
            Slide::RideWalk => (&mut m.ride_walk, 0.5, 3.0, 0.02, ""),
            Slide::RideRun => (&mut m.ride_run, 0.5, 3.0, 0.02, ""),
            Slide::RunBonus => (&mut m.run_bonus, 1.0, 1.5, 0.01, "×"),
            Slide::Charge => (&mut m.charge, 1.0, 3.0, 0.01, "×"),
            Slide::StepMs => (&mut m.frame_ms, 12.0, 45.0, 1.0, "ms"),
            Slide::JumpMs => (&mut m.jump_ms, 16.0, 60.0, 1.0, "ms"),
            Slide::Sharpen => (&mut g.sharpen, 0.0, 1.0, 0.01, "%"),
            Slide::Water => (&mut g.water, 0.0, 1.0, 0.01, "%"),
            Slide::Clouds => (&mut g.clouds, 0.0, 1.0, 0.01, "%"),
            Slide::Sand => (&mut g.sand, 0.0, 1.0, 0.01, "%"),
            Slide::Grade => (&mut g.grade, 0.0, 1.0, 0.01, "%"),
            Slide::Light => (&mut g.light, 0.0, 1.0, 0.01, "%"),
            Slide::Rim => (&mut g.rim, 0.0, 1.0, 0.01, "%"),
            Slide::Shadows => (&mut g.soft_shadows, 0.0, 1.0, 0.01, "%"),
            _ => return None,
        })
    }

    fn set_slide(&mut self, slide: Slide, at: f32) {
        if let Some((value, min, max, step, _)) = self.slide(slide) {
            let raw = min + at * (max - min);
            let stride = crate::hero::CELLS_PER_CLIP;
            *value = if step == 0.02 && (raw - stride).abs() < 0.01 {
                stride
            } else {
                (raw / step).round() * step
            };
            return;
        }
        let spawn = match self.gm.editor.picked {
            Some(Thing::Spawn(id)) => self.edit_spawn(id).cloned().map(|s| (id, s)),
            _ => None,
        };
        match (slide, spawn) {
            (Slide::Brush, _) => {
                self.gm.editor.brush = 1 + (at * (BRUSHES - 1) as f32).round() as i32;
            }
            (Slide::Zoom, _) => self.set_zoom_at(at),
            (Slide::Steed, _) => {
                self.hero.movement.steed = Some(1.0 + (at * 100.0).round() / 100.0);
            }
            (Slide::Amount, Some((id, mut s))) => {
                s.amount = (at * AMOUNTS as f32).round() as u32;
                self.change_spawn(id, s, false);
            }
            (Slide::Spread, Some((id, mut s))) => {
                s.spread = (at * SPREADS as f32).round() as i32;
                self.change_spawn(id, s, false);
            }
            _ => {}
        }
    }

    fn slider(&mut self, label: &'static str, slide: Slide) -> Row<'static> {
        let (at, value) = match slide {
            Slide::Steed => {
                let steed = self.hero.movement.steed.unwrap_or_else(|| {
                    if self.ui.inv.steed().is_some() {
                        self.hero.mount_speed
                    } else {
                        1.0 + rules::gear::BASE_STEED_BONUS as f32 / 100.0
                    }
                });
                (steed - 1.0, format!("{steed:.2}×"))
            }
            _ => {
                let (value, min, max, _, unit) = self.slide(slide).unwrap();
                let text = match unit {
                    "%" => format!("{:.0}%", *value * 100.0),
                    "ms" => format!("{value:.0} ms"),
                    unit => format!("{value:.2}{unit}"),
                };
                ((*value - min) / (max - min), text)
            }
        };
        Row::Slider(label, at, value, Action::Slide(slide))
    }

    /// How many rows of 20 a list has in a window as tall as the editor's, `taken` of it by
    /// other things.
    fn rows_down(&self, taken: f32) -> usize {
        let room = self.gm.editor.view.y / self.ui.scale - 2.0 * BAR - 8.0 - TITLE - 23.0 - taken;
        (room / 20.0).floor().max(3.0) as usize
    }

    fn picker_shown(&self) -> usize {
        match self.gm.picker {
            Some(Picker::Face) => 40,
            Some(Picker::Map) if self.editing() => self.rows_down(ROW + 5.0),
            Some(Picker::Item | Picker::Monster) => 14,
            _ => 22,
        }
    }

    /// The search and list of the open picker.
    fn picker_rows<'a>(
        board: &mut Board,
        choices: &'a [Choice],
        picker: Picker,
        shown: usize,
        now: Option<Value>,
        cursor: usize,
    ) -> Vec<Row<'a>> {
        let list = List::Picker;
        let view = board.view(list, choices.len(), shown);
        let entries = choices[view.clone()]
            .iter()
            .zip(view)
            .map(|(c, i)| Entry {
                label: if c.name.is_empty() { "–" } else { &c.name },
                note: &c.note,
                icon: match c.value {
                    Value::Item(id) => Icon::Item(id),
                    Value::Face(_) => Icon::Picture(&c.picture),
                    _ => Icon::None,
                },
                action: Some(Action::Choose(i)),
                on: now.map_or(i == cursor, |v| v == c.value),
            })
            .collect();
        let columns = if picker == Picker::Face { 5 } else { 1 };
        let list = Row::List {
            list,
            total: choices.len(),
            shown,
            columns,
            entries,
        };
        vec![Row::Input("", Field::Search, None), list]
    }

    /// The GM's bar and windows, shown once their pictures are in.
    pub(crate) fn build_gm(&mut self, gfx: &mut Gfx, screen: Vec2, dpi: f32, now: f64) {
        let window = gfx.begin_window(&self.hud_frame, "gm");
        self.gm_windows(gfx, screen, dpi, now);
        gfx.end_window(&mut self.hud_frame, window);
    }

    fn gm_windows(&mut self, gfx: &mut Gfx, screen: Vec2, dpi: f32, now: f64) {
        // Asked while the board still has the last frame's windows.
        let cell = self.cell_line().filter(|_| self.editing());
        self.gm.board.begin();
        if !self.gm.open {
            return;
        }
        self.update_choices();
        self.fill_fields();
        let mut f = std::mem::take(&mut self.hud_frame);
        // The windows are built from the game and drawn with its interface, so the board is out
        // of the way of both.
        let mut board = std::mem::take(&mut self.gm.board);
        let pen = &mut Pen::new(gfx, &mut f, dpi);
        if self.editing() {
            self.editor_panels(pen, &mut board, screen, cell);
        } else {
            self.play_panels(pen, &mut board, screen, now);
        }
        let mut p = Panel::new(&self.ui, pen, &mut board);
        if let Some((text, until)) = &mut self.gm.toast {
            let until = *until.get_or_insert(now + TOAST_MS);
            let w = p.width(text) + 2.0 * PAD + 8.0;
            let at = Vec2::new(((screen.x - w) / 2.0).round(), BAR + 8.0);
            p.window(at, Vec2::new(w, 36.0));
            let red = [1.0, 0.45, 0.3, 1.0];
            p.text(text, at + Vec2::new(PAD + 4.0, 11.0), PX, red);
            if now > until {
                self.gm.toast = None;
            }
        }
        if let Some(id) = self.gm.item
            && self.ui.mouse.x >= 0.0
        {
            let at = self.ui.mouse + Vec2::new(10.0, 8.0);
            self.ui.icon_at(p.pen, id, at, Vec2::splat(29.0), 29.0);
        }
        for &(at, size) in &board.windows {
            self.ui.cover(at, size);
        }
        self.gm.board = board;
        self.hud_frame = f;
    }

    fn play_panels(&mut self, pen: &mut Pen, board: &mut Board, screen: Vec2, now: f64) {
        let map = self.world.id.get().name.as_str();
        let mut p = Panel::new(&self.ui, pen, board);
        let labels = [map, "Edit world", "Show [GM]"];
        let names = labels.into_iter().chain(WINS.map(|w| w.1));
        let width = names.map(|s| wide_of(&p, s) + 6.0).sum::<f32>() + 2.0 * PAD + 42.0 + DROP;
        // Right of the status line, left of the minimap.
        let at = Vec2::new(((screen.x - width) / 2.0).round(), 0.0);
        p.window(at, Vec2::new(width, BAR));
        let mut x = at + Vec2::new(PAD, 10.0);
        let on = self.gm.picker == Some(Picker::Map);
        let wide = wide_of(&p, map) + DROP;
        x.x += drop_pill(&mut p, map, x, wide, on) + 6.0;
        x.x += p.pill("Edit world", Action::EditWorld(true), x, 0.0, false) + 14.0;
        for (win, name) in WINS {
            let on = self.gm.windows.contains(&win);
            x.x += p.pill(name, Action::Window(win), x, 0.0, on) + 6.0;
        }
        x.x += 8.0;
        p.pill(
            "Show [GM]",
            Action::ShowRole,
            x,
            0.0,
            self.online.shows_role,
        );
        p.close(Action::Close, at + Vec2::new(width - PAD - 15.0, 13.0));
        let choices = std::mem::take(&mut self.gm.choices);
        for win in self.gm.windows.clone() {
            let rows = self.window_rows(win, board, &choices, pen.gfx, now);
            let n = win as usize;
            let home = Vec2::new(12.0 + 22.0 * n as f32, BAR + 14.0 + 22.0 * n as f32);
            let far = (screen - 40.0).max(Vec2::splat(60.0));
            let at = (home + self.gm.moved[n]).clamp(Vec2::new(60.0 - WINDOW, 0.0), far);
            let prev = pen.f.set_snap_origin(at);
            let mut p = Panel::new(&self.ui, pen, board);
            let (close, grip) = (Some(Action::Window(win)), Some(Action::Grip(win)));
            let lists = matches!(win, Win::Items | Win::Monsters);
            let width = if lists { PICKER + 20.0 } else { WINDOW };
            p.rows(WINS[n].1, at, width, rows, close, grip);
            pen.f.restore_snap_origin(prev);
        }
        self.gm.choices = choices;
        if self.gm.picker == Some(Picker::Map) {
            self.map_picker(pen, board, Vec2::new(at.x, BAR + 4.0));
        }
    }

    fn map_picker(&self, pen: &mut Pen, board: &mut Board, at: Vec2) {
        let picker = Picker::Map;
        let now = self.current(picker);
        let now = now.filter(|_| board.value(Field::Search).is_empty());
        self.picker_window(pen, board, picker, "Maps", at, now);
    }

    fn picker_window(
        &self,
        pen: &mut Pen,
        board: &mut Board,
        picker: Picker,
        title: &str,
        at: Vec2,
        now: Option<Value>,
    ) {
        let (shown, cursor) = (self.picker_shown(), self.gm.cursor);
        let rows = Self::picker_rows(board, &self.gm.choices, picker, shown, now, cursor);
        let mut p = Panel::new(&self.ui, pen, board);
        p.rows(title, at, PICKER, rows, Some(Action::ClosePicker), None);
    }

    /// The rows of a window in play.
    fn window_rows<'a>(
        &mut self,
        win: Win,
        board: &mut Board,
        choices: &'a [Choice],
        gfx: &Gfx,
        now: f64,
    ) -> Vec<Row<'a>> {
        match win {
            Win::Hero => {
                let classes = CLASSES.iter().enumerate();
                let class =
                    |(i, c): (usize, &Class)| (c.name, Action::Class(i), self.gm.class == i);
                let presets = [
                    ("Starter", Preset::Starter),
                    ("Skilled", Preset::Skilled),
                    ("Maxed", Preset::Maxed),
                ];
                let presets = presets.map(|(s, p)| (s, Action::Preset(p), self.gm.preset == p));
                let name = self.ui.profession_name(self.hero.profession);
                vec![
                    Row::Line("Now", format!("{name}, level {}", self.hero.level)),
                    Row::Heading("Become"),
                    Row::Radios("", classes.map(class).collect()),
                    Row::Radios("", presets.to_vec()),
                    Row::Buttons(vec![("Become", Action::Become)]),
                    Row::Heading("Change"),
                    Row::Input("Level", Field::Level, Some(("Set", Action::SetLevel))),
                    Row::Buttons(vec![("Fill life & mana", Action::Refill)]),
                ]
            }
            Win::Items | Win::Monsters => {
                let items = win == Win::Items;
                let picker = if items { Picker::Item } else { Picker::Monster };
                let shown = self.picker_shown();
                let (current, cursor) = (self.current(picker), self.gm.cursor);
                let mut rows = Self::picker_rows(board, choices, picker, shown, current, cursor);
                if items {
                    let sure = self.gm.sure;
                    let empty = if sure { "Empty it?" } else { "Empty bag" };
                    let add = Some(("Add to bag", Action::Give));
                    rows.push(Row::Input("How many", Field::Amount, add));
                    rows.push(Row::Buttons(vec![(empty, Action::ClearBag)]));
                }
                rows
            }
            Win::Movement => {
                let h = &mut self.hero;
                let speed = h.cells_per_ms(now, &self.db, &mut self.model) * 1000.0;
                let frame_ms = h.step_frame_ms(now);
                let action = h.step_actions(&self.db, &mut self.model)[0];
                let frames = self.model.frames(&self.vfs, &self.db, action);
                let stride = speed * frame_ms * frames as f32 / 1000.0;
                vec![
                    Row::Line("Speed", format!("{speed:.2} cells/s")),
                    Row::Line("Stride", format!("{stride:.2} cells")),
                    Row::Line("Frame", format!("{frame_ms:.1} ms")),
                    Row::Heading("Stride on foot"),
                    self.slider("Walk", Slide::Walk),
                    self.slider("Run", Slide::Run),
                    self.slider("Run bonus", Slide::RunBonus),
                    Row::Heading("Stride mounted"),
                    self.slider("Walk", Slide::RideWalk),
                    self.slider("Run", Slide::RideRun),
                    self.slider("Steed", Slide::Steed),
                    self.slider("Charge", Slide::Charge),
                    Row::Heading("Time a frame"),
                    self.slider("Steps", Slide::StepMs),
                    self.slider("Jump", Slide::JumpMs),
                    Row::Buttons(vec![("Restore defaults", Action::ResetMovement)]),
                ]
            }
            Win::Graphics => {
                let g = self.gm.graphics;
                let (fps, slowest) = self.gm.frames;
                let frames = [&self.frame, &self.ui_frame, &self.hud_frame].map(|f| f.counts());
                let draws: usize = frames.iter().map(|f| f.0).sum();
                let triangles: usize = frames.iter().map(|f| f.1).sum();
                let smooth = [("Off", 0), ("Low", 1), ("High", 2)];
                let smooth = smooth.map(|(s, n)| (s, Action::Smoothing(n), g.smoothing == n));
                vec![
                    Row::Line("GPU", self.gm.adapter.clone()),
                    Row::Line("Frames", format!("{fps}/s, slowest {slowest:.0} ms")),
                    Row::Graph(self.gm.frame_times.iter().copied().collect()),
                    Row::Line("Draws", draws.to_string()),
                    Row::Line("Triangles", triangles.to_string()),
                    Row::Line("Textures", gfx.textures().to_string()),
                    Row::Checks(vec![
                        ("VSync", Action::Vsync, g.vsync),
                        ("Edge filter", Action::Filter, g.filter),
                        ("Smooth edges", Action::Edges, g.smooth_edges),
                    ]),
                    self.slider("Sharpen", Slide::Sharpen),
                    Row::Heading("World"),
                    self.slider("Water", Slide::Water),
                    self.slider("Clouds", Slide::Clouds),
                    self.slider("Sandstorm", Slide::Sand),
                    self.slider("Colour", Slide::Grade),
                    Row::Heading("Characters"),
                    Row::Radios("Smoothing", smooth.to_vec()),
                    self.slider("Light", Slide::Light),
                    self.slider("Rim light", Slide::Rim),
                    self.slider("Shadows", Slide::Shadows),
                    Row::Buttons(vec![("Restore defaults", Action::ResetGraphics)]),
                ]
            }
        }
    }

    fn editor_panels(
        &mut self,
        pen: &mut Pen,
        board: &mut Board,
        screen: Vec2,
        cell: Option<String>,
    ) {
        let e = &self.gm.editor;
        let mut p = Panel::new(&self.ui, pen, board);
        p.window(Vec2::ZERO, Vec2::new(screen.x, BAR));
        let mut x = Vec2::new(PAD, 10.0);
        if e.picking_landing() {
            p.text(&self.world.id.get().name, x + Vec2::Y * 5.0, PX, CREAM);
            x.x += p.width(&self.world.id.get().name) + 16.0;
            p.pill("Cancel", Action::StopLanding, x, 0.0, false);
        } else {
            let on = self.gm.picker == Some(Picker::Map);
            let map = &self.world.id.get().name;
            x.x += drop_pill(&mut p, map, x, OUTLINE - 22.0, on) + 22.0;
            let tools = [
                ("Select", Tool::Select),
                ("Block", Tool::Block),
                ("Open", Tool::Open),
            ];
            for (name, tool) in tools {
                let at = x + Vec2::Y * 2.0;
                x.x += p.radio(name, Action::Tool(tool), at, e.tool == tool) + 16.0;
            }
            if e.tool != Tool::Select {
                p.text("Brush", x + Vec2::Y * 4.0, PX, crate::kit::BRASS);
                x.x += p.width("Brush") + 8.0;
                let along = (e.brush - 1) as f32 / (BRUSHES - 1) as f32;
                p.slider(Action::Slide(Slide::Brush), x, 130.0, along);
                x.x += 138.0;
                p.text(&e.brush.to_string(), x + Vec2::Y * 4.0, PX, CREAM);
                x.x += 28.0;
            }
            x.x += 6.0;
            x.x += p.pill("Undo", Action::Undo, x, 0.0, false) + 6.0;
            p.pill("Redo", Action::Redo, x, 0.0, false);
        }
        let mut x = Vec2::new(screen.x - PAD - 15.0, 13.0);
        p.close(Action::Close, x);
        x = Vec2::new(x.x - 14.0 - wide_of(&p, "Play here"), 10.0);
        let here = x;
        x.x -= 6.0 + wide_of(&p, "Play");
        p.pill("Play here", Action::PlayHere, here, 0.0, false);
        p.pill("Play", Action::EditWorld(false), x, 0.0, false);

        let foot = Vec2::new(0.0, screen.y - BAR);
        p.window(foot, Vec2::new(screen.x, BAR));
        if let Some(line) = cell {
            p.text(&line, foot + Vec2::new(PAD, 14.0), PX, CREAM);
        }
        let mut x = foot + Vec2::new(OUTLINE + 10.0, 12.0);
        for (name, layer) in [
            ("NPCs", Layer::Npcs),
            ("Monsters", Layer::Monsters),
            ("Portals", Layer::Portals),
            ("Blocked cells", Layer::Blocked),
            ("Heights", Layer::Heights),
        ] {
            x.x += p.check(name, Action::Layer(layer), x, e.layer(layer)) + 16.0;
        }
        let whole = wide_of(&p, "Whole map");
        let mut x = foot + Vec2::new(screen.x - PAD - whole, 10.0);
        p.pill("Whole map", Action::WholeMap, x, 0.0, false);
        x.x -= 28.0;
        p.icon("button00", Action::ZoomIn, x, Vec2::new(18.0, 20.0));
        x.x -= 146.0;
        p.slider(Action::Slide(Slide::Zoom), x, 140.0, self.zoom_at());
        x.x -= 24.0;
        p.icon("button01", Action::ZoomOut, x, Vec2::new(18.0, 20.0));

        if self.gm.editor.picking_landing() {
            return;
        }
        self.outline(pen, board);
        let inspector = Vec2::new(screen.x - WINDOW - 4.0, BAR + 4.0);
        if let Some((title, rows)) = self.inspector() {
            let mut p = Panel::new(&self.ui, pen, board);
            let close = Some(Action::ClosePicked);
            p.rows(title, inspector, WINDOW, rows, close, None);
        }
        let Some(picker) = self.gm.picker else { return };
        let left = Vec2::new(OUTLINE + 8.0, BAR + 4.0);
        let beside = inspector - Vec2::X * (PICKER + 4.0);
        let (title, at) = match picker {
            Picker::Map => return self.map_picker(pen, board, Vec2::new(4.0, BAR + 4.0)),
            Picker::NewNpc => ("New NPC", left),
            Picker::NewSpawn => ("New monsters", left),
            Picker::NewPortal => ("New portal to", left),
            Picker::Look => ("Look", beside),
            Picker::Face => ("Portrait", beside),
            Picker::Kind => ("Monster", beside),
            _ => ("Map", beside),
        };
        self.picker_window(pen, board, picker, title, at, self.current(picker));
    }

    /// The list of all that is on the map.
    fn outline(&mut self, pen: &mut Pen, board: &mut Board) {
        let query = fold(board.value(Field::Outline));
        let o = &self.online;
        let place = |map: net::MapId, at: net::Cell| {
            if map == self.world.id {
                pair_text(at)
            } else {
                map.get().name.clone()
            }
        };
        let revive = o.revive.map_or("None".into(), |(m, at)| place(m, at));
        let points = vec![
            (Thing::Hero, self.hero.name.clone(), String::new()),
            (Thing::Revive, "Revive".into(), revive),
        ];
        let portals = o.edit_portals.iter();
        let portals =
            portals.map(|(id, p)| (Thing::Portal(*id), p.to.get().name.clone(), pair_text(p.at)));
        let npcs = o.edit_npcs.iter().map(|(id, n, at)| {
            let at = at.to_array();
            let name = stall(self.world.id, at).unwrap_or_else(|| n.name.clone());
            (Thing::Npc(*id), name, pair_text(at))
        });
        let spawns = o.spawns.iter().map(|(id, s)| {
            let name = monster(&s.monster).map_or(s.monster.as_str(), |m| &m.name);
            let name = format!("{name} ×{}", s.amount);
            (Thing::Spawn(*id), name, pair_text(s.at))
        });
        let camps = self.camps().into_iter().filter_map(|id| {
            let at = self.cell_of(Thing::Camp(id))?;
            let name = self.edit_spawn(id)?.camp.clone();
            Some((Thing::Camp(id), name, pair_text(at.to_array())))
        });
        let mut groups: [(&str, Vec<_>); 5] = [
            ("Points", points),
            ("Portals", portals.collect()),
            ("NPCs", npcs.collect()),
            ("Camps", camps.collect()),
            ("Monsters", spawns.collect()),
        ];
        let mut rows: Vec<(Option<Thing>, String, String)> = Vec::new();
        for (name, things) in &mut groups {
            things.retain(|(_, label, _)| fold(label).contains(&query));
            if *name != "Points" {
                things.sort_by_cached_key(|t| match t.1.rsplit_once(' ') {
                    Some((word, n)) if n.parse::<u32>().is_ok() => {
                        (fold(word), n.parse::<u32>().ok())
                    }
                    _ => (fold(&t.1), None),
                });
            }
            if !things.is_empty() {
                rows.push((None, format!("{name} ({})", things.len()), String::new()));
                rows.extend(things.drain(..).map(|(t, a, b)| (Some(t), a, b)));
            }
        }
        let shown = self.rows_down(2.0 * (ROW + 5.0));
        let picked = self.gm.editor.picked;
        if std::mem::take(&mut self.gm.reveal)
            && let Some(i) = rows.iter().position(|r| r.0.is_some() && r.0 == picked)
        {
            board.reveal(List::Outline, i, shown);
        }
        let view = board.view(List::Outline, rows.len(), shown);
        let entries = rows[view]
            .iter()
            .map(|(thing, label, note)| Entry {
                label,
                note,
                icon: thing.map_or(Icon::None, |t| Icon::Mark(t.color())),
                action: thing.map(Action::Visit),
                on: thing.is_some() && *thing == picked,
            })
            .collect();
        let mut p = Panel::new(&self.ui, pen, board);
        let rows = vec![
            Row::Buttons(vec![
                ("+ NPC", Action::Picker(Picker::NewNpc)),
                ("+ Monsters", Action::Picker(Picker::NewSpawn)),
                ("+ Portal", Action::Picker(Picker::NewPortal)),
            ]),
            Row::Input("", Field::Outline, None),
            Row::List {
                list: List::Outline,
                total: rows.len(),
                shown,
                columns: 1,
                entries,
            },
        ];
        let at = Vec2::new(4.0, BAR + 4.0);
        p.rows("On this map", at, OUTLINE, rows, None, None);
    }

    /// The window on what is picked.
    fn inspector(&self) -> Option<(&'static str, Vec<Row<'_>>)> {
        let step = |p| Some([Action::Step(p, -1), Action::Step(p, 1)]);
        let facing = |dir: u8| {
            Row::Pick(
                "Direction",
                WAYS[usize::from(dir % 8)].into(),
                Action::Turn(1),
                Some([Action::Turn(-1), Action::Turn(1)]),
            )
        };
        let end = Row::Buttons(vec![
            ("Duplicate", Action::Duplicate),
            ("Delete", Action::Delete),
        ]);
        let position = Row::Input("Position", Field::Position, None);
        let point = |map: String, picker| {
            vec![
                Row::Pick("Map", map, Action::Picker(picker), None),
                Row::Input("Position", Field::Position, None),
            ]
        };
        Some(match self.gm.editor.picked? {
            Thing::Npc(id) => {
                let (_, npc, _) = self.edit_npc(id)?;
                let mut rows = vec![
                    Row::Input("Name", Field::Name, None),
                    Row::Input("Key", Field::Key, None),
                    Row::Pick(
                        "Look",
                        npc.look.to_string(),
                        Action::Picker(Picker::Look),
                        step(Picker::Look),
                    ),
                ];
                if !npc.shop {
                    let face = npc.face.map_or("None".into(), |f| f.to_string());
                    rows.push(Row::Pick(
                        "Portrait",
                        face,
                        Action::Picker(Picker::Face),
                        step(Picker::Face),
                    ));
                    if let Some(face) = npc.face {
                        let action = Action::Picker(Picker::Face);
                        rows.push(Row::Picture(face_path(face), action));
                    }
                }
                rows.extend([facing(npc.dir), position, end]);
                (if npc.shop { "Shop" } else { "NPC" }, rows)
            }
            Thing::Spawn(id) => {
                let s = self.edit_spawn(id)?;
                let kind = monster(&s.monster);
                let mut rows = vec![
                    Row::Pick(
                        "Monster",
                        kind.map_or(s.monster.clone(), |m| m.name.clone()),
                        Action::Picker(Picker::Kind),
                        step(Picker::Kind),
                    ),
                    Row::Slider(
                        "Amount",
                        s.amount as f32 / AMOUNTS as f32,
                        s.amount.to_string(),
                        Action::Slide(Slide::Amount),
                    ),
                    Row::Slider(
                        "Spread",
                        s.spread as f32 / SPREADS as f32,
                        s.spread.to_string(),
                        Action::Slide(Slide::Spread),
                    ),
                    Row::Input("Respawn (s)", Field::Respawn, None),
                    Row::Input("Camp", Field::Camp, None),
                ];
                if s.spread == 0 {
                    rows.push(facing(s.dir));
                }
                rows.extend([position, end]);
                if let Some(m) = kind {
                    rows.insert(1, Row::Line("Level", m.level.to_string()));
                    rows.insert(2, Row::Line("Life", m.life.to_string()));
                }
                ("Monsters", rows)
            }
            Thing::Camp(id) => {
                let (_, rim) = self.camp_ground(id)?;
                let rows = vec![
                    Row::Input("Name", Field::Camp, None),
                    Row::Line("Rim", rim.to_string()),
                    position,
                ];
                ("Camp", rows)
            }
            Thing::Portal(id) => {
                let p = self.edit_portal(id)?;
                let pick = Some(("Pick", Action::PickLanding));
                let rows = vec![
                    Row::Pick(
                        "Leads to",
                        p.to.get().name.clone(),
                        Action::Picker(Picker::Destination),
                        None,
                    ),
                    Row::Input("Lands at", Field::Landing, pick),
                    Row::Buttons(vec![("Go through", Action::GoThrough)]),
                    position,
                    end,
                ];
                ("Portal", rows)
            }
            Thing::Revive => {
                let map = self.online.revive.map(|r| r.0.get().name.clone());
                let mut rows = point(map.unwrap_or("None".into()), Picker::ReviveMap);
                rows.push(Row::Buttons(vec![
                    ("Put on this map", Action::PutPoint),
                    ("Delete", Action::Delete),
                ]));
                ("Revive", rows)
            }
            Thing::Hero => return None,
        })
    }
}

/// A stall's post has no name of its own, only its number.
pub(crate) fn stall(map: net::MapId, at: net::Cell) -> Option<String> {
    data::get().npcs.iter().find_map(|n| match n.job {
        Some(data::Job::Booth(number)) if (n.place.map, n.place.at) == (map, at) => {
            Some(format!("Stall {number}"))
        }
        _ => None,
    })
}

fn wide_of(p: &Panel, label: &str) -> f32 {
    p.ui.pill.width(label) + 8.0
}

/// The button with the map's name, which drops the list of maps.
fn drop_pill(p: &mut Panel, map: &str, at: Vec2, width: f32, on: bool) -> f32 {
    let wide = p.pill(map, Action::Picker(Picker::Map), at, width, on);
    if let Some(path) = p.ui.picture("auction_downarrowpic", 0) {
        let arrow = at + Vec2::new(wide - 18.0, 2.0);
        p.ui.pic(p.pen, path, arrow);
    }
    wide
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_picked_from_the_list_waits_in_hand_till_it_is_put_somewhere() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.toggle_gm();
        game.gm_action(Action::EditWorld(false), 0.0);
        game.gm_action(Action::Window(Win::Items), 0.0);
        game.gm_key(None, Some("108800"), false, false, false, 0.0);
        game.update_choices();
        let is = |c: &Choice| c.value == Value::Item(1088001);
        let row = game.gm.choices.iter().position(is).unwrap();
        game.gm_action(Action::Choose(row), 0.0);
        assert!(game.gm_release(None, 0.0));
        assert_eq!(game.gm.item, Some(1088001));
        let pos = game.world.cell_to_world(game.hero.cell);
        assert!(game.gm_release(Some(pos), 0.0));
        assert_eq!(game.gm.item, None);
        assert!(game.ground.is_empty(), "the server puts it there");
        assert!(!game.gm_release(Some(pos), 0.0));
    }

    #[test]
    fn game_master_orders_go_to_the_server() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.toggle_gm();
        assert!(game.gm.open && !game.editing());
        game.gm_key(Some(KeyCode::Tab), None, false, false, false, 0.0);
        assert!(game.editing());
        game.gm_key(Some(KeyCode::Escape), None, false, false, false, 0.0);
        assert!(game.gm.open && !game.editing(), "Escape plays on");

        game.gm.board.set(Field::Level, "3");
        game.run_gm_action(Action::SetLevel, 0.0).unwrap();
        assert_eq!(game.hero.level, 3);
        game.gm.board.set(Field::Level, "0");
        assert!(game.run_gm_action(Action::SetLevel, 0.0).is_err());

        game.ui.inv.bag[0] = Some([410009, 1, 0].into());
        game.gm_action(Action::ClearBag, 0.0);
        assert!(game.ui.inv.bag[0].is_some());
        game.gm_action(Action::ClearBag, 0.0);
        assert!(game.ui.inv.bag.iter().all(Option::is_none));

        game.toggle_gm();
        game.online.role = net::Role::Player;
        game.toggle_gm();
        assert!(!game.gm.open, "only for game masters");
    }

    #[test]
    fn the_picked_map_is_gone_to() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.toggle_gm();
        game.edit_world(true);
        game.gm_action(Action::Picker(Picker::Map), 0.0);
        game.gm_key(None, Some("desert_city"), false, false, false, 0.0);
        game.gm_key(Some(KeyCode::Enter), None, false, false, false, 0.0);
        assert_eq!(game.world.id.key(), "desert_city");
        assert!(game.editing() && game.gm.picker.is_none());
    }

    #[test]
    fn applying_a_preset_dresses_levels_and_teaches_the_selected_class() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let archer = CLASSES.iter().position(|c| c.name == "Archer").unwrap();
        let bare = |game: &Game| {
            let inv = &game.ui.inv;
            inv.bag.iter().chain(&inv.worn).all(Option::is_none)
        };
        let previous = (game.hero.profession.0, game.hero.level);
        game.gm_action(Action::Class(archer), 0.0);
        game.gm_action(Action::Preset(Preset::Starter), 0.0);
        assert_eq!((game.hero.profession.0, game.hero.level), previous);
        assert!(bare(&game));
        game.gm_action(Action::Become, 0.0);
        assert_eq!((game.hero.level, game.hero.profession.0), (1, 40));
        game.gm.class = 0;
        game.toggle_gm();
        assert_eq!(
            game.gm.class, archer,
            "the window opens on the hero's class"
        );
        assert!(
            game.hero
                .skills
                .iter()
                .any(|s| s.id == rules::skill::RIDING_ID)
        );
        let bow = game.ui.inv.worn(Gear::Right).unwrap();
        assert_eq!(data::get().item(bow).unwrap().level, 1);
        assert!(game.ui.inv.arrows().is_some_and(|s| s.amount == 500));
        assert!(game.ui.inv.bag[0].is_some_and(|s| s.id / 1000 == 613));

        game.gm_action(Action::Preset(Preset::Skilled), 0.0);
        assert_eq!(game.hero.level, 1);
        game.gm_action(Action::Become, 0.0);
        assert_eq!(
            (game.hero.level, game.ui.inv.worn(Gear::Right)),
            (139, Some(bow))
        );
        assert!(
            game.hero.skills.iter().any(|s| s.id == 8001)
                && game.hero.skills.iter().all(|s| s.level == 0)
        );
        let row = [
            Some("rapid_fire"),
            Some("scatter"),
            Some("star_arrow"),
            Some("arrow_rain"),
            Some("snare"),
            Some("fly"),
        ];
        let row = row.map(|key| key.map(|key| data::get().skills[key].kind));
        assert_eq!(game.ui.quick, row);

        game.gm_action(Action::Preset(Preset::Maxed), 0.0);
        assert_eq!(game.ui.inv.worn(Gear::Right), Some(bow));
        game.gm_action(Action::Become, 0.0);
        let bow = game.ui.inv.worn(Gear::Right).unwrap();
        assert_eq!(
            (bow % 10, data::get().item(bow).unwrap().level <= 139),
            (9, true)
        );
        let rapid = game.hero.skills.iter().find(|s| s.id == 8000).unwrap();
        assert_eq!(rapid.level, game.ui.magics[&8000].ranks.len() - 1);
        assert_eq!(game.hero.hp, game.hero.stats(game.ui.worn_items()).max_hp);
    }
}
