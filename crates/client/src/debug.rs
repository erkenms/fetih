use std::collections::{HashSet, VecDeque};

use anyhow::{Context, Result, bail, ensure};
use data::Item;
use glam::{IVec2, Vec2};
use rules::gear::is_arrow;
use winit::keyboard::KeyCode;

use crate::gfx::{Camera, Frame, Gfx, Graphics};
use crate::hero::Profession;
use crate::skill::{Skill, class_skills};
use crate::ui::{Gear, Stack, TextInput, Ui};
use crate::{Game, pair};

// sRGB colours as linear values: the panel draws into an sRGB target.
const BG: [f32; 4] = [0.0075, 0.0097, 0.0130, 1.0];
const HEADER: [f32; 4] = [0.0110, 0.0144, 0.0194, 1.0];
const LINE: [f32; 4] = [0.0232, 0.0307, 0.0409, 1.0];
const INPUT: [f32; 4] = [0.0037, 0.0048, 0.0060, 1.0];
const INPUT_LINE: [f32; 4] = [0.0343, 0.0452, 0.0612, 1.0];
const BUTTON: [f32; 4] = [0.0232, 0.0319, 0.0452, 1.0];
const HOVER: [f32; 4] = [0.0369, 0.0513, 0.0723, 1.0];
const SELECT: [f32; 4] = [0.0252, 0.1022, 0.2346, 1.0];
const PRIMARY: [f32; 4] = [0.0284, 0.2122, 0.6308, 1.0];
const PRIMARY_HOVER: [f32; 4] = [0.0423, 0.2747, 0.7454, 1.0];
const DANGER: [f32; 4] = [0.1946, 0.0232, 0.0185, 1.0];
const WHITE: [f32; 4] = [1.0; 4];
const TEXT: [f32; 4] = [0.8070, 0.8388, 0.8714, 1.0];
const MUTED: [f32; 4] = [0.2542, 0.3005, 0.3564, 1.0];
const FAINT: [f32; 4] = [0.1046, 0.1301, 0.1620, 1.0];
const ACCENT: [f32; 4] = [0.1144, 0.4508, 1.0000, 1.0];
const OK: [f32; 4] = [0.1144, 0.6514, 0.2664, 1.0];
const ERROR: [f32; 4] = [1.0000, 0.1946, 0.1470, 1.0];
const SEARCH_ROWS: usize = 5;

/// What a class button makes the hero: level 1 in plain gear; level 139 in the same, with
/// every spell; level 139 in the best Super gear, every spell at its top level.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Preset {
    #[default]
    Starter,
    Skilled,
    Maxed,
}

/// A class button: its first and last professions, the item families (id / 1000) each slot
/// takes from, and what goes in the bag (the archer's knife for Path of Shadow).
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

const CLASSES: [Class; 7] = [
    Class {
        name: "Trojan",
        first: 10,
        top: 15,
        bag: &[614, 614],
        gear: &[
            (Gear::Head, &[118]),
            (Gear::Body, &[130]),
            (Gear::Right, &[420]),
            (Gear::Left, &[410]),
            JEWELS[0],
            JEWELS[1],
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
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
            JEWELS[0],
            JEWELS[1],
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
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
            JEWELS[0],
            JEWELS[1],
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
        ],
    },
    Class {
        name: "Ninja",
        first: 50,
        top: 55,
        bag: &[511, 616, 616],
        gear: &[
            (Gear::Head, &[112, 123]),
            (Gear::Body, &[135]),
            (Gear::Right, &[601]),
            (Gear::Left, &[601]),
            JEWELS[0],
            JEWELS[1],
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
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
            JEWELS[0],
            JEWELS[1],
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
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
            JEWELS[0],
            JEWELS[1],
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
        ],
    },
    Class {
        name: "Taoist",
        first: 100,
        top: 145,
        bag: &[],
        gear: &[
            (Gear::Head, &[114]),
            (Gear::Body, &[134]),
            (Gear::Right, &[421]),
            (Gear::Neck, &[121]),
            (Gear::Ring, &[152]),
            JEWELS[2],
            JEWELS[3],
            JEWELS[4],
        ],
    },
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    World,
    #[default]
    Hero,
    Npcs,
    Spawns,
    Portals,
    Items,
    Graphics,
    Speed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Map,
    Cell,
    Level,
    Item,
    Amount,
    NpcKey,
    NpcName,
    Look,
    Face,
    Dir,
    Monster,
    /// The monster to place or spawn.
    Catalog,
    Spread,
    Count,
    Respawn,
    PortalAt,
    PortalTo,
    PortalLand,
    ReviveMap,
    ReviveCell,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Toggle,
    Page(Tab),
    Edit(Field),
    Teleport,
    MinimapTeleport,
    Overlay(Overlay),
    Paint(bool),
    SetLevel,
    Refill,
    FillXp,
    Preset(Preset),
    Class(usize),
    ApplyPreset,
    /// A search result, by its row.
    Result(usize),
    GrabItem,
    Give,
    ClearBag,
    Graphics(Setting),
    Slide(&'static str),
    ResetSpeed,
    /// The previous or next look, face, direction or monster, saved at once.
    Step(Field, i32),
    SaveNpc,
    /// Starts dragging a new NPC into the game.
    AddNpc,
    RemoveNpc,
    /// Picks the NPC and goes to it.
    PickNpc(u32),
    SaveSpawn,
    AddSpawn,
    /// Starts placing one monster.
    PlaceMonster,
    RemoveSpawn,
    PickSpawn(u32),
    SavePortal,
    AddPortal,
    RemovePortal,
    PickPortal(u32),
    VisitPortal,
    PlaceRevive,
    SetReviveHere,
    SaveRevive,
    ClearRevive,
    PlaceStart,
    SetStartHere,
}

/// What is being dragged into the game, by the server's id, and how far its cell is from the
/// cursor's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Moving {
    Npc(u32, IVec2),
    NewNpc,
    Spawn(u32, IVec2),
    NewSpawn,
    NewMonster,
    Portal(u32, IVec2),
    NewPortal,
    Revive,
    Start,
}

impl Moving {
    fn offset(self) -> IVec2 {
        match self {
            Moving::Npc(_, off) | Moving::Spawn(_, off) | Moving::Portal(_, off) => off,
            _ => IVec2::ZERO,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Setting {
    Hd,
    Filter,
    Edges,
    Vsync,
    Smoothing(u32),
    Reset,
}

#[derive(Clone, Copy)]
pub(crate) enum Overlay {
    Blocked,
    Height,
    Depth,
}

struct Control {
    action: Action,
    at: Vec2,
    size: Vec2,
}

/// One thing a search field can pick: `value` goes in the field.
#[derive(Clone)]
struct Row {
    value: String,
    name: String,
    note: String,
    icon: Icon,
}

#[derive(Clone, Copy)]
enum Icon {
    None,
    Item(u32),
    Face(i32),
}

#[derive(Default)]
struct Search {
    field: Option<Field>,
    query: Option<String>,
    rows: Vec<Row>,
    offset: usize,
    selected: usize,
    bounds: Option<(Vec2, Vec2)>,
}

impl Search {
    fn contains(&self, at: Vec2) -> bool {
        self.bounds
            .is_some_and(|(min, max)| at.cmpge(min).all() && at.cmplt(max).all())
    }

    /// The rows matching `query`, best first, the rest in `choices`' order.
    fn update(&mut self, field: Field, query: &str, choices: impl FnOnce() -> Vec<Row>) {
        let query = fold(query);
        if self.field == Some(field) && self.query.as_deref() == Some(query.as_str()) {
            return;
        }
        let mut matches: Vec<_> = choices()
            .into_iter()
            .filter_map(|row| Some((search_rank(&row, &query)?, row)))
            .collect();
        matches.sort_by_key(|(rank, _)| *rank);
        self.rows = matches.into_iter().map(|(_, row)| row).collect();
        self.offset = 0;
        self.selected = 0;
        self.query = Some(query);
        self.field = Some(field);
    }

    fn select(&mut self, step: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(step)
            .min(self.rows.len().saturating_sub(1));
        self.offset = self
            .offset
            .clamp(self.selected.saturating_sub(SEARCH_ROWS - 1), self.selected);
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

fn search_rank(row: &Row, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let (name, value) = (fold(&row.name), fold(&row.value));
    if value == query {
        return Some(0);
    }
    if value.starts_with(query) {
        return Some(1);
    }
    let first = query.split_whitespace().next().unwrap_or_default();
    query
        .split_whitespace()
        .all(|w| name.contains(w) || value.contains(w))
        .then(|| if name.starts_with(first) { 2 } else { 3 })
}

/// What search field `field` picks from, in the order it lists them.
fn search_choices(field: Field, db: &crate::role::RoleDb, faces: &[i32]) -> Vec<Row> {
    let row = |value: String, name: String, note: String, icon| Row {
        value,
        name,
        note,
        icon,
    };
    // Looks and faces have no names; the NPCs that have them name them.
    let named_by = |pick: &dyn Fn(&data::Npc) -> bool| {
        let mut names: Vec<&str> = data::get()
            .npcs
            .iter()
            .filter(|n| pick(n))
            .map(|n| n.name.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names.join(", ")
    };
    match field {
        Field::Item => {
            let mut items: Vec<_> = data::get().all_items().collect();
            items.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
            items
                .into_iter()
                .map(|i| {
                    row(
                        i.id.to_string(),
                        i.name.clone(),
                        i.id.to_string(),
                        Icon::Item(i.id),
                    )
                })
                .collect()
        }
        Field::Map | Field::PortalTo | Field::ReviveMap => data::get()
            .maps()
            .map(|(id, m)| row(id.to_string(), m.name.clone(), id.to_string(), Icon::None))
            .collect(),
        Field::Monster | Field::Catalog => monster_kinds()
            .into_iter()
            .map(|m| {
                row(
                    m.key.clone(),
                    m.name.clone(),
                    format!("Level {}", m.level),
                    Icon::None,
                )
            })
            .collect(),
        Field::Look => db
            .npc_looks()
            .into_iter()
            .map(|look| {
                row(
                    look.to_string(),
                    named_by(&|n| n.look == look),
                    look.to_string(),
                    Icon::None,
                )
            })
            .collect(),
        Field::Face => faces
            .iter()
            .map(|&face| {
                row(
                    face.to_string(),
                    named_by(&|n| n.face.map(i32::from) == Some(face)),
                    face.to_string(),
                    Icon::Face(face),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Fields that pick a thing by searching for it.
fn searched(field: Field) -> bool {
    matches!(
        field,
        Field::Map
            | Field::PortalTo
            | Field::ReviveMap
            | Field::Item
            | Field::Look
            | Field::Face
            | Field::Monster
            | Field::Catalog
    )
}

fn find_item(query: &str) -> Result<&'static Item> {
    ensure!(!query.is_empty(), "Enter an item ID or name");
    if let Ok(id) = query.parse::<u32>() {
        return data::get().item(id).context("Unknown item ID");
    }
    let mut matches = data::get()
        .all_items()
        .filter(|i| i.name.eq_ignore_ascii_case(query));
    let item = matches.next().context("Unknown item name")?;
    ensure!(
        matches.next().is_none(),
        "Multiple items share that name. Enter an item ID."
    );
    Ok(item)
}

/// Faces are numbered below this.
const MAX_FACE: i32 = 1000;

fn face_path(face: i32) -> String {
    format!("data/npcface/{face}.dds")
}

/// Every monster, weakest first.
fn monster_kinds() -> Vec<&'static data::Monster> {
    let mut kinds: Vec<_> = data::get().monsters.values().collect();
    kinds.sort_by_key(|m| (m.level, m.key.as_str()));
    kinds
}

/// A small label centred on `at`, on a dark backing.
fn tag(
    gfx: &mut Gfx,
    f: &mut Frame,
    font: &crate::text::Font,
    s: &str,
    at: Vec2,
    color: [f32; 4],
    dpi: f32,
) {
    let w = font.width(s, 10.0);
    let at = (at - Vec2::new(w / 2.0, 6.0)).round();
    crate::kit::fill(
        gfx,
        f,
        at - Vec2::X * 2.0,
        Vec2::new(w + 4.0, 13.0),
        [0.008, 0.018, 0.024, 0.78],
    );
    font.draw(gfx, f, s, at, 10.0, color, dpi);
}

/// A diamond's edge, `width` thick, inside it.
fn outline(f: &mut Frame, center: Vec2, half: Vec2, width: f32, color: [f32; 4]) {
    let k = (1.0 - width / half.y.max(width)).max(0.0);
    let corners = [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|p| half * p);
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        f.quad_points(
            "white",
            [center + a, center + b, center + b * k, center + a * k],
            [0.0, 0.0, 1.0, 1.0],
            color,
        );
    }
}

pub(crate) struct Debug {
    pub open: bool,
    pub graphics: Graphics,
    /// Frames drawn in the last second, and the slowest of them in ms.
    pub frames: (u32, f64),
    /// The last frames' times in ms, oldest first.
    pub frame_times: VecDeque<f32>,
    /// Frames so far this second, when the second began, its slowest frame, and the last frame.
    counting: (u32, f64, f64, f64),
    /// The GPU and its graphics API.
    pub adapter: String,
    sliding: Option<&'static str>,
    tab: Tab,
    fields: [TextInput; Field::ReviveCell as usize + 1],
    focus: Option<Field>,
    select_all: bool,
    confirm_clear_bag: bool,
    preset: Preset,
    class: usize,
    scroll_y: f32,
    scroll_max: f32,
    body_bottom: f32,
    controls: Vec<Control>,
    pub(crate) status: Option<(String, bool)>,
    paint: Option<bool>,
    stroke: Option<Stroke>,
    /// The tile Alt-click chose, as it is.
    cell: IVec2,
    picked_monster: Option<usize>,
    overlays: [bool; 3],
    minimap_teleport: bool,
    dragged: Option<u32>,
    /// The NPC, spawn and portal picked to change, by the server's id.
    npc: Option<u32>,
    spawn: Option<u32>,
    portal: Option<u32>,
    moving: Option<Moving>,
    confirm_remove: bool,
    /// Where a new NPC or spawn went, to pick it when the server has it.
    awaiting: Option<IVec2>,
    /// What is dragged stays in hand when let go over the panel, until a click in the game
    /// puts it down.
    sticky: bool,
    /// The press put something down; its release does nothing else.
    eat_release: bool,
    /// The NPCs' or spawns' list: its first row shown, where it is, and whether to bring the
    /// picked row into view.
    list_offset: usize,
    list_bounds: Option<(Vec2, Vec2)>,
    reveal: bool,
    /// The faces the client has.
    faces: Option<Vec<i32>>,
    search: Search,
    /// Alt is held: a click in the game inspects instead of playing.
    pub inspect_key: bool,
    pub frame: Frame,
}

impl Default for Debug {
    fn default() -> Self {
        let mut debug = Self {
            open: false,
            graphics: Graphics::default(),
            frames: (0, 0.0),
            frame_times: VecDeque::with_capacity(FRAME_HISTORY),
            counting: (0, 0.0, 0.0, 0.0),
            adapter: String::new(),
            sliding: None,
            tab: Tab::default(),
            fields: std::array::from_fn(|_| TextInput::new(48)),
            focus: None,
            select_all: false,
            confirm_clear_bag: false,
            preset: Preset::default(),
            class: 0,
            scroll_y: 0.0,
            scroll_max: 0.0,
            body_bottom: 0.0,
            controls: Vec::new(),
            status: None,
            paint: None,
            stroke: None,
            cell: IVec2::ZERO,
            picked_monster: None,
            overlays: [false; 3],
            minimap_teleport: true,
            dragged: None,
            npc: None,
            spawn: None,
            portal: None,
            moving: None,
            confirm_remove: false,
            awaiting: None,
            sticky: false,
            eat_release: false,
            list_offset: 0,
            list_bounds: None,
            reveal: false,
            faces: None,
            search: Search::default(),
            inspect_key: false,
            frame: Frame::default(),
        };
        debug.set(Field::Amount, 1);
        debug
    }
}

impl Debug {
    pub fn set_adapter(&mut self, adapter: &wgpu::Adapter) {
        let info = adapter.get_info();
        self.adapter = format!("{} · {:?}", info.name, info.backend);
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

    pub fn width(&self, window: u32, dpi: f32) -> u32 {
        if self.open {
            ((340.0 * dpi).round() as u32).min(window / 2)
        } else {
            0
        }
    }

    fn set(&mut self, field: Field, value: impl ToString) {
        let input = &mut self.fields[field as usize];
        input.clear();
        input.insert(&value.to_string());
    }

    fn value(&self, field: Field) -> &str {
        self.fields[field as usize].text.trim()
    }

    fn parse<T: std::str::FromStr>(&self, field: Field, label: &str) -> Result<T> {
        self.value(field)
            .parse()
            .map_err(|_| anyhow::anyhow!("Invalid {label}"))
    }

    pub fn blur(&mut self) {
        self.focus = None;
        self.select_all = false;
    }

    pub fn click(&mut self, at: Vec2) -> Option<Action> {
        let in_search = self.search.contains(at);
        self.blur();
        self.controls.iter().rev().find_map(|c| {
            let header = matches!(c.action, Action::Toggle | Action::Page(_));
            let result = matches!(c.action, Action::Result(_));
            let visible = if header {
                at.y < HEADER_HEIGHT
            } else if result {
                in_search
            } else {
                (HEADER_HEIGHT..self.body_bottom).contains(&at.y)
            };
            (visible
                && result == in_search
                && at.cmpge(c.at).all()
                && at.cmplt(c.at + c.size).all())
            .then_some(c.action)
        })
    }

    pub fn scroll(&mut self, at: Vec2, lines: i32) {
        if self
            .list_bounds
            .is_some_and(|(min, max)| at.cmpge(min).all() && at.cmplt(max).all())
            && !self.search.contains(at)
        {
            self.list_offset = self.list_offset.saturating_add_signed(-lines as isize);
        } else if self.focus.is_some() && self.search.contains(at) {
            self.search.offset = self
                .search
                .offset
                .saturating_add_signed(-lines as isize)
                .min(self.search.rows.len().saturating_sub(SEARCH_ROWS));
            self.search.selected = self
                .search
                .selected
                .clamp(self.search.offset, self.search.offset + SEARCH_ROWS - 1);
        } else if lines != 0 && self.scroll_max > 0.0 {
            self.blur();
            self.scroll_y = (self.scroll_y - lines as f32 * 36.0).clamp(0.0, self.scroll_max);
        }
    }

    pub(crate) fn cancel_drag(&mut self) {
        self.dragged = None;
        self.sliding = None;
        self.stroke = None;
        self.paint = None;
        self.moving = None;
        self.sticky = false;
    }

    pub fn key(
        &mut self,
        code: Option<KeyCode>,
        text: Option<&str>,
        select: bool,
        shift: bool,
    ) -> bool {
        if code == Some(KeyCode::Escape)
            && (self.paint.take().is_some()
                || self.dragged.take().is_some()
                || self.moving.take().is_some())
        {
            self.stroke = None;
            self.sticky = false;
            self.blur();
            return true;
        }
        let Some(mut field) = self.focus else {
            return false;
        };
        if code == Some(KeyCode::Tab) {
            let mut fields: Vec<_> = self
                .controls
                .iter()
                .filter_map(|c| match c.action {
                    Action::Edit(field) => Some((field, c.at.y)),
                    _ => None,
                })
                .collect();
            if shift {
                fields.reverse();
            }
            if let Some(i) = fields.iter().position(|&(f, _)| f == field) {
                let (next, y) = fields[(i + 1) % fields.len()];
                field = next;
                let delta = if y < HEADER_HEIGHT {
                    y - HEADER_HEIGHT
                } else {
                    (y + ROW - self.body_bottom).max(0.0)
                };
                self.scroll_y = (self.scroll_y + delta).clamp(0.0, self.scroll_max);
            }
            self.focus = Some(field);
            self.select_all = true;
            return true;
        }
        if code == Some(KeyCode::Escape) {
            self.blur();
            return true;
        }
        let input = &mut self.fields[field as usize];
        match code {
            Some(KeyCode::KeyA) if select => {
                self.select_all = true;
                return true;
            }
            Some(KeyCode::Backspace | KeyCode::Delete) if self.select_all => input.clear(),
            Some(KeyCode::Home | KeyCode::ArrowLeft) if self.select_all => input.home(),
            Some(KeyCode::End | KeyCode::ArrowRight) if self.select_all => input.end(),
            Some(k) if input.edit_key(k) => {}
            _ => {
                if let Some(text) = text.filter(|s| s.chars().any(|c| !c.is_control())) {
                    if self.select_all {
                        input.clear();
                    }
                    input.insert(text);
                    self.select_all = false;
                }
                return true;
            }
        }
        self.select_all = false;
        true
    }

    pub fn reset_map(&mut self, map: net::MapId, cell: IVec2) {
        self.stroke = None;
        self.paint = None;
        self.set(Field::Map, map);
        self.set(Field::Cell, format!("{},{}", cell.x, cell.y));
        self.cell = cell;
        self.picked_monster = None;
        self.dragged = None;
        (
            self.npc,
            self.spawn,
            self.portal,
            self.moving,
            self.awaiting,
        ) = (None, None, None, None, None);
    }
}

#[derive(Default)]
struct Stroke {
    last: Option<Vec2>,
    cells: HashSet<IVec2>,
}

impl Game {
    /// Opens the panel for a game master, or closes it.
    pub(crate) fn toggle_debug(&mut self) {
        if !self.debug.open && !self.online.role.commands() {
            return;
        }
        self.debug.open = !self.debug.open;
        self.debug.blur();
        self.debug.cancel_drag();
        self.debug.confirm_clear_bag = false;
        self.debug.controls.clear();
        self.debug.status = None;
        if self.debug.open {
            self.read_debug_hero();
        }
    }

    fn read_debug_hero(&mut self) {
        let p = self.hero.profession.0;
        self.debug.class = CLASSES
            .iter()
            .position(|c| (c.first..=c.top).contains(&p))
            .unwrap_or(self.debug.class);
        self.debug.set(Field::Level, self.hero.level);
    }

    /// Alt-click: shows the monster or tile under the cursor in its tab, ready to edit.
    pub(crate) fn debug_inspect(&mut self, pos: Vec2) {
        let monster = self.monster_at(pos);
        let cell = monster.map_or_else(|| self.world.world_to_cell(pos), |i| self.monsters[i].cell);
        if self.world.tile(cell).is_none() {
            self.debug.status = Some(("Cell is outside this map".into(), true));
            return;
        };
        self.debug.picked_monster = monster;
        self.debug.blur();
        self.debug.cell = cell;
        self.debug.status = None;
        self.debug.scroll_y = 0.0;
        self.debug.tab = Tab::World;
    }

    pub(crate) fn debug_action(&mut self, action: Action, now: f64) {
        if !matches!(action, Action::ClearBag) {
            self.debug.confirm_clear_bag = false;
        }
        if !matches!(
            action,
            Action::RemoveNpc | Action::RemoveSpawn | Action::RemovePortal
        ) {
            self.debug.confirm_remove = false;
        }
        if let Action::Edit(field) = action {
            self.debug.focus = Some(field);
            self.debug.select_all = true;
            return;
        }
        let result = self.run_debug_action(action, now);
        self.debug_result(result);
    }

    fn debug_result(&mut self, result: Result<Option<String>>) {
        self.debug.status = match result {
            Ok(message) => message.map(|s| (s, false)),
            Err(error) => {
                let error = format!("{error:#}");
                let mut chars = error.chars();
                let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
                Some((first.unwrap_or_default() + chars.as_str(), true))
            }
        };
    }

    fn run_debug_action(&mut self, action: Action, now: f64) -> Result<Option<String>> {
        match action {
            Action::Toggle => self.toggle_debug(),
            Action::Page(tab) => {
                if self.debug.tab != tab {
                    self.debug.scroll_y = 0.0;
                }
                self.debug.tab = tab;
                self.debug.cancel_drag();
            }
            Action::Edit(_) => unreachable!(),
            Action::Teleport => {
                let map: net::MapId = self.debug.parse(Field::Map, "map")?;
                let cell = self.debug.value(Field::Cell);
                if map == self.world.id {
                    return self.debug_teleport(pair(cell)?, now);
                }
                // A cell left from the old map lands on the new one's entry if it's not on it.
                let cell = pair(cell).ok();
                self.change_map(map, cell, now)
                    .or_else(|_| self.change_map(map, None, now))?;
                self.send_teleport();
                return Ok(Some(format!("Went to {map}")));
            }
            Action::MinimapTeleport => {
                self.debug.minimap_teleport = !self.debug.minimap_teleport;
                if self.debug.minimap_teleport {
                    self.ui.open_minimap();
                }
            }
            Action::Paint(blocked) => {
                self.debug.paint = (self.debug.paint != Some(blocked)).then_some(blocked);
                self.debug.overlays[Overlay::Blocked as usize] = true;
            }
            Action::Overlay(overlay) => {
                if matches!(overlay, Overlay::Blocked) {
                    self.debug.paint = None;
                }
                self.debug.overlays[overlay as usize] ^= true;
            }
            // The server's word comes back in Vitals and Status.
            Action::Refill => self.send_command(net::Command::Refill),
            Action::FillXp => {
                let (profession, level, exp, hp, mp, _) = self.become_as_is();
                self.send_become(profession, level, exp, hp, mp, crate::skill::XP_MAX);
            }
            Action::SetLevel => return self.debug_level(),
            Action::Preset(preset) => self.debug.preset = preset,
            Action::Class(n) => self.debug.class = n,
            Action::ApplyPreset => {
                return Ok(Some(self.become_class(self.debug.class, self.debug.preset)));
            }
            Action::Result(row) => return self.pick_result(row, now),
            Action::GrabItem => {
                let id = find_item(self.debug.value(Field::Item))?.id;
                (self.debug.dragged, self.debug.sticky) = (Some(id), true);
            }
            Action::Give => return self.debug_give(),
            Action::ClearBag => {
                if !self.debug.confirm_clear_bag {
                    self.debug.confirm_clear_bag = true;
                    return Ok(None);
                }
                self.debug.confirm_clear_bag = false;
                self.ui.inv.bag.fill(None);
                self.send_outfit();
                return Ok(Some("Bag emptied".into()));
            }
            Action::Slide(label) => self.debug.sliding = Some(label),
            Action::ResetSpeed => self.hero.movement = Default::default(),
            Action::Graphics(setting) => {
                let g = &mut self.debug.graphics;
                match setting {
                    Setting::Hd => g.hd = !g.hd,
                    Setting::Filter => g.filter = !g.filter,
                    Setting::Edges => g.smooth_edges = !g.smooth_edges,
                    Setting::Vsync => g.vsync = !g.vsync,
                    Setting::Smoothing(n) => g.smoothing = n,
                    Setting::Reset => *g = Graphics::default(),
                }
            }
            Action::Step(field, step) => return self.step(field, step),
            Action::SaveNpc => return self.save_npc(),
            Action::AddNpc => self.arm(Moving::NewNpc),
            Action::RemoveNpc => {
                return self.confirm_remove(
                    self.debug.npc,
                    "Pick an NPC",
                    |d| d.npc = None,
                    net::Command::RemoveNpc,
                );
            }
            Action::PickNpc(id) => {
                self.select_npc(id);
                let cell = self.edit_npc(id).context("No such NPC")?.2;
                return self.debug_teleport(self.world.nearest_walkable(cell), now);
            }
            Action::SaveSpawn => return self.save_spawn(),
            Action::AddSpawn | Action::PlaceMonster => {
                let monster = self.debug.value(Field::Catalog);
                ensure!(
                    data::get().monsters.contains_key(monster),
                    "Choose a monster"
                );
                self.arm(if matches!(action, Action::AddSpawn) {
                    Moving::NewSpawn
                } else {
                    Moving::NewMonster
                });
            }
            Action::RemoveSpawn => {
                return self.confirm_remove(
                    self.debug.spawn,
                    "Pick a spawn",
                    |d| d.spawn = None,
                    net::Command::RemoveSpawn,
                );
            }
            Action::PickSpawn(id) => {
                self.select_spawn(id);
                let at = self.edit_spawn(id).context("No such spawn")?.at;
                return self
                    .debug_teleport(self.world.nearest_walkable(IVec2::from_array(at)), now);
            }
            Action::SavePortal => return self.save_portal(),
            Action::AddPortal => self.arm(Moving::NewPortal),
            Action::RemovePortal => {
                return self.confirm_remove(
                    self.debug.portal,
                    "Pick a portal",
                    |d| d.portal = None,
                    net::Command::RemovePortal,
                );
            }
            Action::PickPortal(id) => {
                self.select_portal(id);
                let at = self.edit_portal(id).context("No such portal")?.at;
                return self
                    .debug_teleport(self.world.nearest_walkable(IVec2::from_array(at)), now);
            }
            Action::VisitPortal => {
                let to: net::MapId = self.debug.parse(Field::PortalTo, "destination map")?;
                let land = pair(self.debug.value(Field::PortalLand))?;
                if to == self.world.id {
                    return self.debug_teleport(self.world.nearest_walkable(land), now);
                }
                self.change_map(to, Some(land), now)?;
                self.send_teleport();
                return Ok(Some(format!("Went to {to} ({},{})", land.x, land.y)));
            }
            Action::PlaceRevive => self.arm(Moving::Revive),
            Action::SetReviveHere => {
                let (map, cell) = (self.world.id, self.hero.cell);
                self.send_command(net::Command::SetRevive(Some((map, cell.to_array()))));
                return Ok(Some(format!("Spawn set to {map} {},{}", cell.x, cell.y)));
            }
            Action::SaveRevive => return self.save_revive(),
            Action::ClearRevive => {
                ensure!(
                    self.world.id.key() != "twin_city",
                    "Twin City keeps a default spawn point"
                );
                self.send_command(net::Command::SetRevive(None));
                return Ok(Some("Spawn reset to Twin City".into()));
            }
            Action::PlaceStart => self.arm(Moving::Start),
            Action::SetStartHere => {
                let (map, cell) = (self.world.id, self.hero.cell);
                self.send_command(net::Command::SetStart {
                    map,
                    cell: cell.to_array(),
                });
                return Ok(Some(format!("Start set to {map} {},{}", cell.x, cell.y)));
            }
        }
        Ok(None)
    }

    /// Dresses, levels and teaches the hero as `preset` makes `CLASSES[n]`, bag emptied. Plain
    /// gear is the lowest of each family (the level-1 Lucky weapons); Super gear the best the
    /// hero's level wears.
    pub(crate) fn become_class(&mut self, n: usize, preset: Preset) -> String {
        let class = &CLASSES[n];
        let (level, profession) = match preset {
            Preset::Starter => (1, Profession(class.first)),
            _ => (139, Profession(class.top)),
        };
        let pick = |families: &[u32]| {
            let kin = data::get()
                .all_items()
                .filter(|i| families.contains(&(i.id / 1000)) && profession.meets(i.profession));
            match preset {
                Preset::Maxed => kin
                    .filter(|i| i.level <= level)
                    .max_by_key(|i| {
                        let top = if rules::gear::is_steed(i.id) {
                            rules::gear::steed_lineage(i.id) == data::MAX_LINEAGE
                        } else {
                            i.id % 10 == 9
                        };
                        (top, i.level, i.id)
                    })
                    .map(|i| i.id),
                _ => kin
                    .filter(|i| i.id % 10 <= 5)
                    .min_by_key(|i| (i.level, i.id))
                    .map(|i| i.id),
            }
        };
        let stack = |id: u32| Stack {
            id,
            amount: if is_arrow(id) { 500 } else { 1 },
        };
        let worn = class
            .gear
            .iter()
            .map(|&(gear, families)| (gear, pick(families)))
            .collect::<Vec<_>>();
        let bag: Vec<_> = class
            .bag
            .iter()
            .filter_map(|&family| pick(&[family]))
            .collect();
        self.ui.inv.worn.fill(None);
        self.ui.inv.alt.fill(None);
        self.ui.inv.alt_on = false;
        for (gear, id) in worn {
            self.ui.inv.worn[gear as usize] = id.map(stack);
        }
        self.ui.inv.bag.fill(None);
        for id in bag {
            if let Some(cell) = self.ui.inv.free_spot(id) {
                self.ui.inv.bag[cell] = Some(stack(id));
            }
        }
        let mut skills = if preset == Preset::Starter {
            Vec::new()
        } else {
            class_skills(profession.0)
                .iter()
                .filter_map(|&id| {
                    let top = self.ui.magics.get(&id)?.ranks.len().checked_sub(1)?;
                    Some(Skill {
                        id,
                        level: if preset == Preset::Maxed { top } else { 0 },
                    })
                })
                .collect()
        };
        skills.extend(
            rules::skill::starter()
                .into_iter()
                .map(|(id, level)| Skill { id, level }),
        );
        self.send_become(profession.0, level, 0, u32::MAX, u32::MAX, 0);
        crate::teach(&mut self.hero, &mut self.ui, skills);
        self.send_outfit();
        let tier = match preset {
            Preset::Starter => 0,
            Preset::Skilled => 3,
            Preset::Maxed => data::SUBCLASS_TOP,
        };
        let subclasses = net::Subclasses {
            joined: (tier > 0)
                .then(|| data::get().subclasses.iter())
                .into_iter()
                .flatten()
                .map(|s| net::Subclass {
                    key: s.key.clone(),
                    level: tier,
                })
                .collect(),
            study: if preset == Preset::Skilled { 10_000 } else { 0 },
        };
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
        self.read_debug_hero();
        format!("{} at level {level}", self.ui.profession_name(profession))
    }

    pub(crate) fn debug_minimap_press(&mut self, now: f64) -> bool {
        if !(self.debug.open && self.debug.minimap_teleport) {
            return false;
        }
        let Some(point) = self.ui.minimap_point() else {
            return false;
        };
        let cell = self.world.world_to_cell(point);
        let result = if self.world.tile(cell).is_some() {
            self.debug_teleport(self.world.nearest_walkable(cell), now)
        } else {
            Err(anyhow::anyhow!("Choose a point inside the map"))
        };
        self.debug_result(result);
        true
    }

    /// Arrows and Enter pick a search result; Enter in any other field runs its action.
    pub(crate) fn debug_field_key(&mut self, code: Option<KeyCode>, now: f64) -> bool {
        let step = match code {
            Some(KeyCode::ArrowUp) => -1,
            Some(KeyCode::ArrowDown) => 1,
            Some(KeyCode::Enter | KeyCode::NumpadEnter) => 0,
            _ => return false,
        };
        if !self.update_search() {
            let Some(focus) = self.debug.focus.filter(|_| step == 0) else {
                return false;
            };
            self.debug.blur();
            let action = match focus {
                Field::Map | Field::Cell => Action::Teleport,
                Field::Level => Action::SetLevel,
                Field::Item | Field::Amount => Action::Give,
                Field::NpcKey | Field::NpcName | Field::Look | Field::Face | Field::Dir => {
                    Action::SaveNpc
                }
                Field::Monster | Field::Spread | Field::Count | Field::Respawn => Action::SaveSpawn,
                Field::PortalAt | Field::PortalTo | Field::PortalLand => Action::SavePortal,
                Field::ReviveMap | Field::ReviveCell => Action::SaveRevive,
                Field::Catalog => return true,
            };
            self.debug_action(action, now);
            return true;
        }
        if step != 0 {
            self.debug.search.select(step);
        } else {
            let result = self.pick_result(self.debug.search.selected, now);
            self.debug.dragged = None;
            self.debug_result(result);
        }
        true
    }

    fn debug_teleport(&mut self, cell: IVec2, now: f64) -> Result<Option<String>> {
        ensure!(self.world.walkable(cell), "Choose a walkable cell");
        self.debug_reposition(cell, now);
        self.send_teleport();
        self.debug
            .set(Field::Cell, format!("{},{}", cell.x, cell.y));
        self.debug.cell = cell;
        Ok(Some(format!("Teleported to {},{}", cell.x, cell.y)))
    }

    pub(crate) fn paint_to(&mut self, mouse: Option<Vec2>) {
        let Some(stroke) = &mut self.debug.stroke else {
            return;
        };
        let world = &self.world;
        let mouse =
            mouse.filter(|&p| !self.ui.over_ui() && world.tile(world.world_to_cell(p)).is_some());
        let last = std::mem::replace(&mut stroke.last, mouse);
        if let Some(to) = mouse {
            self.debug.cell = world.world_to_cell(to);
            stroke.cells.insert(self.debug.cell);
            if let Some(from) = last {
                world.trace(from, to, |_, next, _| {
                    stroke.cells.insert(next);
                    true
                });
            }
        }
    }

    pub(crate) fn edit_history(&mut self, redo: bool) {
        if self.debug.stroke.take().is_some() {
            return;
        }
        self.debug.status = None;
        self.debug.blur();
        self.send_command(if redo {
            net::Command::Redo
        } else {
            net::Command::Undo
        });
    }

    pub(crate) fn debug_release(&mut self, world_mouse: Option<Vec2>) -> bool {
        self.paint_to(world_mouse);
        if let Some(stroke) = self.debug.stroke.take() {
            if stroke.cells.len() > net::MAX_STROKE {
                self.debug.status = Some(("Stroke too long".into(), true));
            } else if !stroke.cells.is_empty()
                && let Some(blocked) = self.debug.paint
            {
                self.send_command(net::Command::SetBlocked {
                    map: self.world.id,
                    cells: stroke.cells.into_iter().map(|c| c.to_array()).collect(),
                    blocked,
                });
            }
            return true;
        }
        if self.debug.sliding.take().is_some() {
            return true;
        }
        if std::mem::take(&mut self.debug.eat_release) {
            return true;
        }
        let in_game = world_mouse.filter(|_| !self.ui.over_ui());
        if in_game.is_none()
            && self.debug.sticky
            && (self.debug.moving.is_some() || self.debug.dragged.is_some())
        {
            return true;
        }
        self.debug.sticky = false;
        if let Some(moving) = self.debug.moving.take() {
            if let Some(pos) = in_game {
                let result = self.drop_moving(moving, self.world.world_to_cell(pos));
                self.debug_result(result);
            }
            return true;
        }
        let Some(id) = self.debug.dragged.take() else {
            return false;
        };
        self.ui.cancel_pointer();
        if let Some(pos) = world_mouse {
            let result = self.drop_catalog_item(id, pos);
            self.debug_result(result);
        }
        true
    }

    fn drop_catalog_item(&mut self, id: u32, pos: Vec2) -> Result<Option<String>> {
        let stack = Stack { id, amount: 1 };
        if let Some(cell) = self.ui.bag_cell_under_cursor() {
            let inv = &mut self.ui.inv;
            match inv.at_cell(cell) {
                Some(i) if inv.bag[i].is_some_and(|other| other.id == id && is_arrow(id)) => {
                    let other = inv.bag[i].as_mut().unwrap();
                    other.amount = other.amount.checked_add(1).context("Arrow stack is full")?;
                }
                _ if inv.fits(cell, id) => inv.bag[cell] = Some(stack),
                _ => bail!("Choose an empty place in the bag"),
            }
            self.send_outfit();
        } else {
            ensure!(!self.ui.over_ui(), "Drop on the ground or into the bag");
            let cell = self.world.world_to_cell(pos);
            ensure!(self.world.walkable(cell), "Choose a walkable drop cell");
            ensure!(
                !self.ground.iter().any(|item| item.cell == cell),
                "A ground item already occupies this cell"
            );
            self.send_command(net::Command::SpawnItem {
                stack: [stack.id, stack.amount],
                cell: cell.to_array(),
            });
            return Ok(None);
        }
        Ok(Some(format!(
            "Spawned {}",
            data::get().item(id).map_or("", |i| i.name.as_str())
        )))
    }

    fn debug_reposition(&mut self, cell: IVec2, now: f64) {
        self.hero.teleport(&self.world, cell, now);
        self.target = None;
        self.pickup = None;
        self.landing_action = None;
        self.strikes.clear();
        self.arrow = None;
        self.next_swing = now;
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

    fn debug_level(&mut self) -> Result<Option<String>> {
        let level: u32 = self.debug.parse(Field::Level, "level")?;
        ensure!(
            (1..=rules::hero::MAX_LEVEL).contains(&level),
            "Level must be 1–{}",
            rules::hero::MAX_LEVEL
        );
        let (profession, _, _, hp, mp, xp) = self.become_as_is();
        self.send_become(profession, level, 0, hp, mp, xp);
        self.hero.level = level;
        self.hero.exp = 0;
        Ok(Some(format!("Level {level}")))
    }

    fn debug_give(&mut self) -> Result<Option<String>> {
        let item = find_item(self.debug.value(Field::Item))?;
        let (id, name) = (item.id, item.name.clone());
        let amount: u32 = self.debug.parse(Field::Amount, "quantity")?;
        ensure!(amount > 0, "Quantity must be positive");
        // Arrows come in one stack; anything else one to a slot.
        let (count, each) = if is_arrow(id) {
            (1, amount)
        } else {
            (amount as usize, 1)
        };
        ensure!(count <= crate::ui::BAG, "Not enough room in the bag");
        let room = self
            .ui
            .inv
            .room_for(&[], &vec![Stack { id, amount: each }; count]);
        ensure!(room.is_some(), "Not enough room in the bag");
        for _ in 0..count {
            self.send_command(net::Command::Give([id, each]));
        }
        Ok(Some(format!("Spawned {amount} × {name}")))
    }

    /// Takes up something new to put in the game, by dragging or by the next click there.
    fn arm(&mut self, moving: Moving) {
        (self.debug.moving, self.debug.sticky) = (Some(moving), true);
    }

    /// Two-click removal shared by NPCs, spawns and portals.
    fn confirm_remove(
        &mut self,
        picked: Option<u32>,
        missing: &'static str,
        clear: impl FnOnce(&mut Debug),
        command: impl FnOnce(u32) -> net::Command,
    ) -> Result<Option<String>> {
        let id = picked.context(missing)?;
        if !std::mem::replace(&mut self.debug.confirm_remove, true) {
            return Ok(None);
        }
        self.debug.confirm_remove = false;
        clear(&mut self.debug);
        self.send_command(command(id));
        Ok(Some("Removed".into()))
    }

    /// A press in the game while something is in hand: puts it down there.
    pub(crate) fn place_press(&mut self, p: Vec2) -> bool {
        if !self.debug.sticky {
            return false;
        }
        self.debug.sticky = false;
        self.debug_release(Some(p));
        self.debug.eat_release = true;
        true
    }

    /// A press on the panel lets go of what is in hand.
    pub(crate) fn drop_held(&mut self) {
        if std::mem::take(&mut self.debug.sticky) {
            (self.debug.moving, self.debug.dragged) = (None, None);
        }
    }

    /// Fills the focused search field's results; false when no search field has focus.
    fn update_search(&mut self) -> bool {
        let Some(field) = self.debug.focus.filter(|&f| searched(f)) else {
            return false;
        };
        let query = if self.debug.select_all {
            String::new()
        } else {
            self.debug.value(field).to_owned()
        };
        if field == Field::Face && self.debug.faces.is_none() {
            self.debug.faces = Some(
                (1..MAX_FACE)
                    .filter(|&n| self.vfs.exists(&face_path(n)))
                    .collect(),
            );
        }
        let (db, debug) = (&self.db, &mut self.debug);
        let faces = debug.faces.as_deref().unwrap_or_default();
        debug
            .search
            .update(field, &query, || search_choices(field, db, faces));
        true
    }

    /// Puts search result `row` in its field, and saves what it changes.
    fn pick_result(&mut self, row: usize, now: f64) -> Result<Option<String>> {
        let (Some(field), Some(row)) = (
            self.debug.search.field,
            self.debug.search.rows.get(row).cloned(),
        ) else {
            return Ok(None);
        };
        self.debug.set(field, &row.value);
        self.debug.blur();
        match field {
            Field::Item => self.debug.dragged = row.value.parse().ok(),
            Field::Look | Field::Face => return self.save_npc(),
            Field::Monster => return self.save_spawn(),
            Field::Map => {
                self.debug.set(Field::Cell, "");
                return self.run_debug_action(Action::Teleport, now);
            }
            Field::PortalTo | Field::ReviveMap => {
                if let Ok(map) = row.value.parse::<net::MapId>()
                    && let Some(r) = map.get().revive.filter(|r| r.map == map)
                {
                    let dst = if field == Field::PortalTo {
                        Field::PortalLand
                    } else {
                        Field::ReviveCell
                    };
                    self.debug.set(dst, format!("{},{}", r.at[0], r.at[1]));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    fn edit_npc(&self, id: u32) -> Option<&(u32, net::NpcEdit, IVec2)> {
        self.online.edit_npcs.iter().find(|(n, ..)| *n == id)
    }

    fn edit_spawn(&self, id: u32) -> Option<&net::SpawnArea> {
        self.online
            .spawns
            .iter()
            .find(|(s, _)| *s == id)
            .map(|(_, s)| s)
    }

    fn edit_portal(&self, id: u32) -> Option<&net::PortalEdit> {
        self.online
            .edit_portals
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, p)| p)
    }

    fn select_portal(&mut self, id: u32) {
        let Some(&p) = self.edit_portal(id) else {
            return;
        };
        let d = &mut self.debug;
        (d.portal, d.confirm_remove, d.reveal) = (Some(id), false, true);
        d.set(Field::PortalAt, format!("{},{}", p.at[0], p.at[1]));
        d.set(Field::PortalTo, p.to);
        d.set(Field::PortalLand, format!("{},{}", p.land[0], p.land[1]));
    }

    fn select_npc(&mut self, id: u32) {
        let Some((_, npc, _)) = self.edit_npc(id).cloned() else {
            return;
        };
        let d = &mut self.debug;
        (d.npc, d.confirm_remove, d.reveal) = (Some(id), false, true);
        d.set(Field::NpcKey, &npc.key);
        d.set(Field::NpcName, &npc.name);
        d.set(Field::Look, npc.look);
        d.set(
            Field::Face,
            npc.face.map_or(String::new(), |f| f.to_string()),
        );
        d.set(Field::Dir, npc.dir);
    }

    fn select_spawn(&mut self, id: u32) {
        let Some(s) = self.edit_spawn(id).cloned() else {
            return;
        };
        let d = &mut self.debug;
        (d.spawn, d.confirm_remove, d.reveal) = (Some(id), false, true);
        d.set(Field::Monster, &s.monster);
        d.set(Field::Spread, s.spread);
        d.set(Field::Count, s.amount);
        d.set(Field::Respawn, s.respawn_secs);
    }

    /// The server's NPCs and spawns changed: lets go of those gone, and picks the one just added.
    pub(crate) fn edited(&mut self) {
        if self.debug.npc.is_some_and(|id| self.edit_npc(id).is_none()) {
            self.debug.npc = None;
        }
        if self
            .debug
            .spawn
            .is_some_and(|id| self.edit_spawn(id).is_none())
        {
            self.debug.spawn = None;
        }
        if self
            .debug
            .portal
            .is_some_and(|id| self.edit_portal(id).is_none())
        {
            self.debug.portal = None;
        }
        if self.debug.focus.is_none() {
            match self.debug.tab {
                Tab::Npcs if let Some(id) = self.debug.npc => self.select_npc(id),
                Tab::Spawns if let Some(id) = self.debug.spawn => self.select_spawn(id),
                _ => {}
            }
        }
        if let Some(id) = self.debug.portal
            && !matches!(
                self.debug.focus,
                Some(Field::PortalAt | Field::PortalTo | Field::PortalLand)
            )
            && let Some(&p) = self.edit_portal(id)
        {
            self.debug
                .set(Field::PortalAt, format!("{},{}", p.at[0], p.at[1]));
            self.debug.set(Field::PortalTo, p.to);
            self.debug
                .set(Field::PortalLand, format!("{},{}", p.land[0], p.land[1]));
        }
        if !matches!(self.debug.focus, Some(Field::ReviveMap | Field::ReviveCell)) {
            match self.online.revive {
                Some((map, at)) => {
                    self.debug.set(Field::ReviveMap, map);
                    self.debug
                        .set(Field::ReviveCell, format!("{},{}", at[0], at[1]));
                }
                None => {
                    self.debug.set(Field::ReviveMap, "");
                    self.debug.set(Field::ReviveCell, "");
                }
            }
        }
        let Some(cell) = self.debug.awaiting else {
            return;
        };
        let npc = self
            .online
            .edit_npcs
            .iter()
            .filter(|(_, _, c)| *c == cell)
            .map(|(id, ..)| *id)
            .max();
        let spawn = self
            .online
            .spawns
            .iter()
            .filter(|(_, s)| IVec2::from_array(s.at) == cell)
            .map(|(id, _)| *id)
            .max();
        let portal = self
            .online
            .edit_portals
            .iter()
            .filter(|(_, p)| IVec2::from_array(p.at) == cell)
            .map(|(id, _)| *id)
            .max();
        match (self.debug.tab, npc, spawn, portal) {
            (Tab::Npcs, Some(id), _, _) => self.select_npc(id),
            (Tab::Spawns, _, Some(id), _) => self.select_spawn(id),
            (Tab::Portals, _, _, Some(id)) => self.select_portal(id),
            _ => return,
        }
        self.debug.awaiting = None;
    }

    /// Sets `field` to the look, face, direction or monster before or after its own, and saves it.
    fn step(&mut self, field: Field, step: i32) -> Result<Option<String>> {
        let value = self.debug.value(field).to_owned();
        let next = match field {
            Field::Look => {
                let looks = self.db.npc_looks();
                let now: u32 = value.parse().unwrap_or(0);
                let next = if step > 0 {
                    looks.iter().find(|&&l| l > now)
                } else {
                    looks.iter().rev().find(|&&l| l < now)
                };
                next.context("No more looks")?.to_string()
            }
            Field::Face => {
                let now: i32 = value.parse().unwrap_or(0);
                let next = (1..)
                    .map(|i| now + i * step)
                    .take_while(|n| (0..MAX_FACE).contains(n))
                    .find(|&n| n == 0 || self.vfs.exists(&face_path(n)));
                match next.context("No more faces")? {
                    0 => String::new(),
                    n => n.to_string(),
                }
            }
            Field::Dir => (value.parse::<i32>().unwrap_or(0) + step)
                .rem_euclid(8)
                .to_string(),
            Field::Monster => {
                let kinds = monster_kinds();
                let next = kinds.iter().position(|m| m.key == value).map_or(0, |i| {
                    (i as i32 + step).rem_euclid(kinds.len() as i32) as usize
                });
                kinds[next].key.clone()
            }
            _ => unreachable!(),
        };
        self.debug.set(field, next);
        match field {
            Field::Monster if self.debug.spawn.is_none() => Ok(None),
            Field::Monster => self.save_spawn(),
            _ => self.save_npc(),
        }
    }

    fn save_npc(&mut self) -> Result<Option<String>> {
        let id = self.debug.npc.context("Pick an NPC")?;
        let (_, old, cell) = self.edit_npc(id).cloned().context("No such NPC")?;
        let d = &self.debug;
        let key = d.value(Field::NpcKey).to_owned();
        ensure!(
            !key.is_empty()
                && key
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
            "A key has only a–z, 0–9 and _"
        );
        ensure!(
            self.online
                .edit_npcs
                .iter()
                .all(|(n, o, _)| *n == id || o.key != key),
            "Another NPC is {key}"
        );
        let name = d.value(Field::NpcName).to_owned();
        ensure!(!name.is_empty(), "Enter a name");
        let look: u32 = d.parse(Field::Look, "look")?;
        ensure!(self.db.npc_looks().contains(&look), "No NPC look {look}");
        let face = match d.value(Field::Face) {
            _ if old.shop => None,
            "" => None,
            face => Some(
                face.parse::<u16>()
                    .ok()
                    .filter(|&f| self.vfs.exists(&face_path(f.into())))
                    .with_context(|| format!("No face {face}"))?,
            ),
        };
        let dir: u8 = d.parse(Field::Dir, "direction")?;
        ensure!(dir < 8, "Direction is 0–7");
        let npc = net::NpcEdit {
            key,
            name,
            look,
            dir,
            face,
            shop: old.shop,
        };
        if npc == old {
            return Ok(None);
        }
        let saved = format!("Saved {}", npc.key);
        self.send_command(net::Command::PlaceNpc {
            id,
            npc,
            cell: cell.to_array(),
        });
        Ok(Some(saved))
    }

    fn spawn_fields(&self, at: IVec2) -> Result<net::SpawnArea> {
        let d = &self.debug;
        let monster = d.value(Field::Monster).to_owned();
        ensure!(
            data::get().monsters.contains_key(&monster),
            "No monster {monster}"
        );
        let spread: i32 = d.parse(Field::Spread, "spread")?;
        ensure!((0..=60).contains(&spread), "Spread is 0–60");
        let amount: u32 = d.parse(Field::Count, "amount")?;
        ensure!(amount <= 100, "Amount is 0–100");
        let respawn_secs: u32 = d.parse(Field::Respawn, "respawn")?;
        ensure!(respawn_secs > 0, "Respawn is at least 1 s");
        Ok(net::SpawnArea {
            monster,
            at: at.to_array(),
            spread,
            amount,
            respawn_secs,
        })
    }

    fn save_spawn(&mut self) -> Result<Option<String>> {
        let id = self.debug.spawn.context("Pick a spawn")?;
        let old = self.edit_spawn(id).cloned().context("No such spawn")?;
        let spawn = self.spawn_fields(IVec2::from_array(old.at))?;
        if spawn == old {
            return Ok(None);
        }
        self.send_command(net::Command::PlaceSpawn {
            id: Some(id),
            spawn,
        });
        Ok(Some("Saved".into()))
    }

    fn save_portal(&mut self) -> Result<Option<String>> {
        let id = self.debug.portal.context("Pick a portal")?;
        let old = *self.edit_portal(id).context("No such portal")?;
        let at = pair(self.debug.value(Field::PortalAt))?;
        ensure!(self.world.tile(at).is_some(), "Cell is outside this map");
        let to: net::MapId = self.debug.parse(Field::PortalTo, "destination map")?;
        let land = pair(self.debug.value(Field::PortalLand))?;
        let portal = net::PortalEdit {
            at: at.to_array(),
            to,
            land: land.to_array(),
        };
        if portal == old {
            return Ok(None);
        }
        self.send_command(net::Command::PlacePortal {
            id: Some(id),
            portal,
        });
        Ok(Some("Saved".into()))
    }

    fn save_revive(&mut self) -> Result<Option<String>> {
        let map_str = self.debug.value(Field::ReviveMap);
        let cell_str = self.debug.value(Field::ReviveCell);
        if map_str.is_empty() && cell_str.is_empty() {
            ensure!(
                self.world.id.key() != "twin_city",
                "Twin City keeps a default spawn point"
            );
            self.send_command(net::Command::SetRevive(None));
            return Ok(Some("Spawn reset to Twin City".into()));
        }
        let map = if map_str.is_empty() {
            self.world.id
        } else {
            self.debug.parse(Field::ReviveMap, "spawn map")?
        };
        let cell = pair(cell_str)?;
        self.send_command(net::Command::SetRevive(Some((map, cell.to_array()))));
        Ok(Some(format!("Spawn set to {map} {},{}", cell.x, cell.y)))
    }

    pub(crate) fn editor_press(&mut self, p: Vec2) -> bool {
        let cell = self.world.world_to_cell(p);
        match self.debug.tab {
            Tab::World if self.debug.paint.is_some() => {
                self.debug.status = None;
                self.debug.picked_monster = None;
                self.debug.stroke = Some(Stroke::default());
                self.paint_to(Some(p));
            }
            Tab::Npcs => {
                let id = self
                    .online
                    .npc_at(p)
                    .map(|i| self.online.npcs[i].id)
                    .or_else(|| {
                        self.online
                            .edit_npcs
                            .iter()
                            .find(|(_, _, c)| *c == cell)
                            .map(|(id, ..)| *id)
                    });
                let Some(&(id, _, at)) = id.and_then(|id| self.edit_npc(id)) else {
                    return false;
                };
                self.select_npc(id);
                self.debug.moving = Some(Moving::Npc(id, at - cell));
            }
            Tab::Spawns => {
                let off = |s: &net::SpawnArea| (IVec2::from_array(s.at) - cell).abs().max_element();
                let Some((id, s)) = self
                    .online
                    .spawns
                    .iter()
                    .filter(|(_, s)| off(s) <= 1)
                    .min_by_key(|(_, s)| off(s))
                else {
                    return false;
                };
                let (id, at) = (*id, IVec2::from_array(s.at));
                self.select_spawn(id);
                self.debug.moving = Some(Moving::Spawn(id, at - cell));
            }
            Tab::Portals => {
                let off = |at: net::Cell| (IVec2::from_array(at) - cell).abs().max_element();
                if let Some((id, p)) = self
                    .online
                    .edit_portals
                    .iter()
                    .filter(|(_, p)| off(p.at) <= 1)
                    .min_by_key(|(_, p)| off(p.at))
                {
                    let (id, at) = (*id, IVec2::from_array(p.at));
                    self.select_portal(id);
                    self.debug.moving = Some(Moving::Portal(id, at - cell));
                } else if self
                    .online
                    .revive
                    .is_some_and(|(m, at)| m == self.world.id && off(at) <= 1)
                {
                    self.debug.moving = Some(Moving::Revive);
                } else if self.online.start.0 == self.world.id && off(self.online.start.1) <= 1 {
                    self.debug.moving = Some(Moving::Start);
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        self.debug.blur();
        true
    }

    fn drop_moving(&mut self, moving: Moving, cell: IVec2) -> Result<Option<String>> {
        let cell = cell + moving.offset();
        ensure!(
            self.world.tile(cell).is_some(),
            "Choose a cell inside the map"
        );
        match moving {
            Moving::Npc(id, _) => {
                let (_, npc, at) = self.edit_npc(id).cloned().context("No such NPC")?;
                if at != cell {
                    self.send_command(net::Command::PlaceNpc {
                        id,
                        npc,
                        cell: cell.to_array(),
                    });
                }
            }
            Moving::NewNpc => {
                self.debug.awaiting = Some(cell);
                self.send_command(net::Command::AddNpc(cell.to_array()));
            }
            Moving::Spawn(id, _) => {
                let mut spawn = self.edit_spawn(id).cloned().context("No such spawn")?;
                if spawn.at != cell.to_array() {
                    spawn.at = cell.to_array();
                    self.send_command(net::Command::PlaceSpawn {
                        id: Some(id),
                        spawn,
                    });
                }
            }
            Moving::NewSpawn => {
                let monster = self.debug.value(Field::Catalog).to_owned();
                let spawn = net::SpawnArea {
                    monster,
                    at: cell.to_array(),
                    spread: 10,
                    amount: 5,
                    respawn_secs: 10,
                };
                self.debug.awaiting = Some(cell);
                self.send_command(net::Command::PlaceSpawn { id: None, spawn });
            }
            Moving::NewMonster => {
                ensure!(self.world.walkable(cell), "Choose a walkable cell");
                let monster = self.debug.value(Field::Catalog).to_owned();
                self.send_command(net::Command::SpawnMonster {
                    monster,
                    cell: cell.to_array(),
                });
            }
            Moving::Portal(id, _) => {
                let mut portal = *self.edit_portal(id).context("No such portal")?;
                if portal.at != cell.to_array() {
                    portal.at = cell.to_array();
                    self.send_command(net::Command::PlacePortal {
                        id: Some(id),
                        portal,
                    });
                }
            }
            Moving::NewPortal => {
                let portal = net::PortalEdit {
                    at: cell.to_array(),
                    to: self.world.id,
                    land: self.hero.cell.to_array(),
                };
                self.debug.awaiting = Some(cell);
                self.send_command(net::Command::PlacePortal { id: None, portal });
            }
            Moving::Revive => {
                ensure!(self.world.walkable(cell), "Choose a walkable cell");
                self.send_command(net::Command::SetRevive(Some((
                    self.world.id,
                    cell.to_array(),
                ))));
            }
            Moving::Start => {
                ensure!(self.world.walkable(cell), "Choose a walkable cell");
                self.send_command(net::Command::SetStart {
                    map: self.world.id,
                    cell: cell.to_array(),
                });
            }
        }
        Ok(None)
    }

    pub(crate) fn draw_debug_scene(
        &mut self,
        gfx: &mut Gfx,
        camera: &Camera,
        screen: Vec2,
        dpi: f32,
        world_mouse: Option<Vec2>,
    ) {
        if !self.debug.open {
            return;
        }
        let zoom = camera.scale / self.ui.scale;
        let to_screen = |pos: Vec2| (pos - camera.origin) * zoom;
        let center = |c| to_screen(self.world.cell_to_world(c));
        let half = Vec2::new(32.0, 16.0) * zoom;
        let f = &mut self.ui_frame;
        let [blocked, height, depth] = self.debug.overlays;
        if blocked || height || depth {
            let span = screen / zoom;
            let world = &self.world;
            let corners = [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE]
                .map(|p| world.world_to_cell(camera.origin + span * p));
            let min = (corners.into_iter().reduce(IVec2::min).unwrap() - 1).max(IVec2::ZERO);
            let max = (corners.into_iter().reduce(IVec2::max).unwrap() + 1)
                .min(IVec2::new(world.width - 1, world.height - 1));
            let stride = if zoom < 0.85 { 2 } else { 1 };
            for y in min.y..=max.y {
                for x in min.x..=max.x {
                    let c = IVec2::new(x, y);
                    let at = center(c);
                    if at.cmplt(-half).any() || at.cmpgt(screen + half).any() {
                        continue;
                    }
                    let tile = world.tile(c).unwrap();
                    if blocked
                        && self
                            .debug
                            .stroke
                            .as_ref()
                            .filter(|s| s.cells.contains(&c))
                            .and(self.debug.paint)
                            .unwrap_or(tile.access != 0)
                    {
                        f.diamond(at, half * 0.96, [0.78, 0.08, 0.07, 0.40]);
                    }
                    if !(height || depth) || x % stride != 0 || y % stride != 0 {
                        continue;
                    }
                    let label = match (height, depth) {
                        (true, true) => format!("H{}  Z{}", tile.altitude, x + y),
                        (true, false) => tile.altitude.to_string(),
                        _ => (x + y).to_string(),
                    };
                    let w = self.ui.font.width(&label, 10.0);
                    let at = (at - Vec2::new(w / 2.0, 6.0)).round();
                    crate::kit::fill(
                        gfx,
                        f,
                        at - Vec2::X * 2.0,
                        Vec2::new(w + 4.0, 13.0),
                        [0.008, 0.018, 0.024, 0.78],
                    );
                    self.ui.font.draw(gfx, f, &label, at, 10.0, TEXT, dpi);
                }
            }
        }
        let on_screen =
            |at: Vec2, half: Vec2| at.cmpge(-half).all() && at.cmple(screen + half).all();
        let mouse_cell = world_mouse.map(|p| {
            self.world.world_to_cell(p) + self.debug.moving.map_or(IVec2::ZERO, Moving::offset)
        });
        let font = &self.ui.font;
        match self.debug.tab {
            Tab::Npcs => {
                for (id, npc, cell) in &self.online.edit_npcs {
                    let at = center(*cell);
                    if !on_screen(at, half * 4.0) {
                        continue;
                    }
                    let picked = self.debug.npc == Some(*id);
                    f.diamond(
                        at,
                        half * 0.86,
                        if picked {
                            [0.11, 0.45, 1.0, 0.6]
                        } else {
                            [1.0, 0.85, 0.2, 0.4]
                        },
                    );
                    tag(
                        gfx,
                        f,
                        font,
                        &npc.key,
                        at + Vec2::Y * (half.y + 8.0),
                        if picked { WHITE } else { TEXT },
                        dpi,
                    );
                }
                if let (Some(Moving::Npc(..) | Moving::NewNpc), Some(cell)) =
                    (self.debug.moving, mouse_cell)
                {
                    f.diamond(center(cell), half * 0.86, [0.11, 0.45, 1.0, 0.8]);
                }
            }
            Tab::Spawns => {
                let area =
                    |f: &mut Frame, at: Vec2, spread: i32, fill: [f32; 4], edge: [f32; 4]| {
                        let size = half * (2 * spread + 1) as f32;
                        f.diamond(at, size, fill);
                        outline(f, at, size, 2.0, edge);
                        f.diamond(at, half * 1.5, edge);
                    };
                for (id, s) in &self.online.spawns {
                    let at = center(IVec2::from_array(s.at));
                    if !on_screen(at, half * (2 * s.spread + 2) as f32) {
                        continue;
                    }
                    let picked = self.debug.spawn == Some(*id);
                    if picked {
                        area(
                            f,
                            at,
                            s.spread,
                            [0.11, 0.45, 1.0, 0.18],
                            [0.11, 0.45, 1.0, 0.9],
                        );
                    } else {
                        area(
                            f,
                            at,
                            s.spread,
                            [1.0, 0.55, 0.15, 0.07],
                            [1.0, 0.55, 0.15, 0.6],
                        );
                    }
                    let name = data::get()
                        .monsters
                        .get(&s.monster)
                        .map_or(s.monster.as_str(), |m| m.name.as_str());
                    tag(
                        gfx,
                        f,
                        font,
                        &format!("{name} ×{}", s.amount),
                        at + Vec2::Y * (half.y * 1.5 + 8.0),
                        if picked { WHITE } else { TEXT },
                        dpi,
                    );
                }
                let spread = match self.debug.moving {
                    Some(Moving::Spawn(id, _)) => self
                        .online
                        .spawns
                        .iter()
                        .find(|(s, _)| *s == id)
                        .map(|(_, s)| s.spread),
                    Some(Moving::NewSpawn) => Some(10),
                    Some(Moving::NewMonster) => Some(0),
                    _ => None,
                };
                if let (Some(spread), Some(cell)) = (spread, mouse_cell) {
                    area(
                        f,
                        center(cell),
                        spread,
                        [0.11, 0.45, 1.0, 0.12],
                        [0.11, 0.45, 1.0, 0.9],
                    );
                }
            }
            Tab::Portals => {
                let marker = |f: &mut Frame, at: Vec2, fill: [f32; 4], edge: [f32; 4]| {
                    f.diamond(at, half * 1.15, fill);
                    outline(f, at, half * 1.15, 2.0, edge);
                };
                for (id, p) in &self.online.edit_portals {
                    let at = center(IVec2::from_array(p.at));
                    if !on_screen(at, half * 4.0) {
                        continue;
                    }
                    let picked = self.debug.portal == Some(*id);
                    if picked {
                        marker(f, at, [0.11, 0.45, 1.0, 0.45], [0.11, 0.45, 1.0, 0.95]);
                    } else {
                        marker(f, at, [0.08, 0.72, 0.85, 0.30], [0.12, 0.82, 0.95, 0.85]);
                    }
                    let label = format!("→ {} ({},{})", p.to.get().name, p.land[0], p.land[1]);
                    tag(
                        gfx,
                        f,
                        font,
                        &label,
                        at + Vec2::Y * (half.y * 1.2 + 8.0),
                        if picked { WHITE } else { TEXT },
                        dpi,
                    );
                }
                let mut draw_point =
                    |cell: net::Cell, label: &str, fill: [f32; 4], edge: [f32; 4]| {
                        let at = center(IVec2::from_array(cell));
                        if on_screen(at, half * 4.0) {
                            marker(f, at, fill, edge);
                            tag(
                                gfx,
                                f,
                                font,
                                label,
                                at + Vec2::Y * (half.y * 1.2 + 8.0),
                                WHITE,
                                dpi,
                            );
                        }
                    };
                if let Some((m, c)) = self.online.revive
                    && m == self.world.id
                {
                    draw_point(
                        c,
                        "Spawn",
                        [0.95, 0.72, 0.14, 0.35],
                        [1.0, 0.82, 0.22, 0.95],
                    );
                }
                if self.online.start.0 == self.world.id {
                    draw_point(
                        self.online.start.1,
                        "Start",
                        [0.70, 0.30, 0.95, 0.35],
                        [0.82, 0.45, 1.0, 0.95],
                    );
                }
                if let Some(cell) = mouse_cell {
                    let preview = match self.debug.moving {
                        Some(Moving::Portal(..) | Moving::NewPortal) => {
                            Some(([0.11, 0.45, 1.0, 0.45], [0.11, 0.45, 1.0, 0.95]))
                        }
                        Some(Moving::Revive) => {
                            Some(([0.95, 0.72, 0.14, 0.45], [1.0, 0.82, 0.22, 0.95]))
                        }
                        Some(Moving::Start) => {
                            Some(([0.70, 0.30, 0.95, 0.45], [0.82, 0.45, 1.0, 0.95]))
                        }
                        _ => None,
                    };
                    if let Some((fill, edge)) = preview {
                        marker(f, center(cell), fill, edge);
                    }
                }
            }
            _ => {}
        }
        let inspecting_tiles = self.debug.tab == Tab::World;
        if inspecting_tiles {
            f.diamond(
                center(self.debug.cell),
                half * 0.86,
                [0.95, 0.72, 0.24, 0.38],
            );
        }
        if (inspecting_tiles || self.debug.inspect_key || self.debug.dragged.is_some())
            && let Some(cell) = world_mouse.map(|p| self.world.world_to_cell(p))
            && let Some(tile) = self.world.tile(cell)
        {
            let color = if tile.access == 0 {
                [0.28, 0.84, 1.0, 0.50]
            } else {
                [1.0, 0.34, 0.20, 0.55]
            };
            f.diamond(center(cell), half * 0.86, color);
        }
        if self.debug.minimap_teleport && self.ui.minimap_point().is_some() {
            let p = self.ui.mouse.round();
            let f = &mut self.hud_frame;
            for (offset, size) in [
                (Vec2::new(6.0, 1.0), Vec2::new(13.0, 2.0)),
                (Vec2::new(1.0, 6.0), Vec2::new(2.0, 13.0)),
            ] {
                crate::kit::fill(gfx, f, p - offset, size, ACCENT);
            }
        }
        if let Some(id) = self.debug.dragged
            && self.ui.mouse.x >= 0.0
        {
            let at = self.ui.mouse + Vec2::new(10.0, 8.0);
            self.ui
                .icon_at(gfx, &mut self.hud_frame, id, at, Vec2::splat(29.0), 29.0);
        }
    }

    pub(crate) fn build_debug(&mut self, gfx: &mut Gfx, size: Vec2, dpi: f32) {
        self.update_search();
        let d = &mut self.debug;
        d.frame.clear();
        d.controls.clear();
        d.search.bounds = None;
        d.list_bounds = None;
        if !d.open || size.x < 1.0 {
            return;
        }
        let tab = d.tab;
        let y = HEADER_HEIGHT - d.scroll_y;
        let mut p = Panel {
            ui: &self.ui,
            gfx,
            debug: d,
            size,
            dpi,
            y,
            mouse: self.ui.mouse * self.ui.scale / dpi + Vec2::X * size.x,
        };
        p.block(Vec2::ZERO, size, BG);
        if size.x < 248.0 || size.y < HEADER_HEIGHT + ROW {
            let width = (size.x - 8.0).clamp(1.0, ROW);
            p.button("×", Action::Toggle, Vec2::splat(4.0), width, Style::Normal);
            return;
        }

        let status = p.debug.status.as_ref().map(|(message, error)| {
            (
                p.ui.font.wrap(message, p.inner() - 22.0, 12.0),
                if *error { ERROR } else { OK },
            )
        });
        p.debug.body_bottom = size.y
            - status.as_ref().map_or(0.0, |(lines, _)| {
                (17.0 * lines.len() as f32 + 18.0 + 2.0 * PAD).min(size.y / 3.0)
            });
        match tab {
            Tab::Hero => {
                let hero = &self.hero;
                let class = p.ui.profession_name(hero.profession);
                p.section(&hero.name, &format!("{class} · Level {}", hero.level));
                p.buttons([
                    ("Restore HP & MP", Action::Refill, Style::Normal),
                    ("Fill XP", Action::FillXp, Style::Normal),
                ]);
                p.field(
                    "Level",
                    Field::Level,
                    "",
                    Some(("Set", Action::SetLevel, Style::Normal)),
                );

                p.section("Class", "");
                let class = p.debug.class;
                let option = |n: usize| {
                    (
                        CLASSES[n].name,
                        Action::Class(n),
                        Style::Selected(class == n),
                    )
                };
                p.buttons(std::array::from_fn::<_, 4, _>(option));
                p.buttons(std::array::from_fn::<_, 3, _>(|n| option(n + 4)));
                p.y += 6.0;
                p.preset(
                    "Starter",
                    "Level 1 · Basic gear · No skills",
                    Preset::Starter,
                );
                p.preset(
                    "Skill testing",
                    "Level 139 · Basic gear · All skills at rank 1",
                    Preset::Skilled,
                );
                p.preset(
                    "Fully geared",
                    "Level 139 · Super gear · Max-rank skills",
                    Preset::Maxed,
                );
                p.buttons([(
                    &format!("Become {}", CLASSES[class].name),
                    Action::ApplyPreset,
                    Style::Primary,
                )]);
            }
            Tab::World => {
                p.section("Travel", "");
                p.field("Map", Field::Map, "Search", None);
                p.field(
                    "Cell",
                    Field::Cell,
                    "X, Y",
                    Some(("Teleport", Action::Teleport, Style::Primary)),
                );
                p.buttons([(
                    "Minimap teleport",
                    Action::MinimapTeleport,
                    Style::Toggle(p.debug.minimap_teleport),
                )]);

                let [blocked, height, depth] = p.debug.overlays;
                p.section("Overlays", "");
                p.buttons([
                    (
                        "Blocked",
                        Action::Overlay(Overlay::Blocked),
                        Style::Toggle(blocked),
                    ),
                    (
                        "Height",
                        Action::Overlay(Overlay::Height),
                        Style::Toggle(height),
                    ),
                    (
                        "Depth",
                        Action::Overlay(Overlay::Depth),
                        Style::Toggle(depth),
                    ),
                ]);

                p.section("Walkability", "");
                p.buttons([
                    (
                        "Block",
                        Action::Paint(true),
                        Style::Toggle(p.debug.paint == Some(true)),
                    ),
                    (
                        "Open",
                        Action::Paint(false),
                        Style::Toggle(p.debug.paint == Some(false)),
                    ),
                ]);
                let c = p.debug.cell;
                if let Some(m) = p.debug.picked_monster.and_then(|i| self.monsters.get(i)) {
                    p.section(&m.kind.name, &format!("{}, {}", m.cell.x, m.cell.y));
                    let life = if m.alive() {
                        format!("HP {} / {}", m.hp, m.kind.life)
                    } else {
                        "Defeated".into()
                    };
                    p.note(&format!("Level {} · {life}", m.kind.level), TEXT);
                } else if let Some(tile) = self.world.tile(c) {
                    p.section("Tile", &format!("{}, {}", c.x, c.y));
                    let access = if tile.access == 0 { "Open" } else { "Blocked" };
                    p.note(
                        &format!(
                            "{access} · Surface {} · Elevation {}",
                            tile.surface, tile.altitude
                        ),
                        TEXT,
                    );
                    if let Some(portal) = self.world.portals.iter().find(|portal| portal.cell == c)
                    {
                        p.note(
                            &format!(
                                "Portal to map {} · {}, {}",
                                portal.dest_map, portal.dest_cell.x, portal.dest_cell.y
                            ),
                            ACCENT,
                        );
                    }
                }
            }
            Tab::Npcs => {
                let npcs = &self.online.edit_npcs;
                p.section("NPCs", &format!("{} on this map", npcs.len()));
                let style = p.place_style(Moving::NewNpc, true);
                p.buttons([("Add NPC", Action::AddNpc, style)]);
                if let Some((_, npc, cell)) = p
                    .debug
                    .npc
                    .and_then(|id| npcs.iter().find(|(n, ..)| *n == id))
                {
                    p.section(&npc.name, &format!("{}, {}", cell.x, cell.y));
                    p.field("Key", Field::NpcKey, "", None);
                    p.field("Name", Field::NpcName, "", None);
                    p.stepper("Look", Field::Look, "Search");
                    if !npc.shop {
                        p.stepper("Face", Field::Face, "None");
                        let face = p.debug.value(Field::Face).to_owned();
                        p.face(&face);
                    }
                    p.stepper("Direction", Field::Dir, "");
                    p.save_remove(Action::SaveNpc, Action::RemoveNpc);
                }
                p.section("On this map", "");
                let picked = p.debug.npc;
                let rows: Vec<_> = npcs
                    .iter()
                    .map(|(id, npc, _)| {
                        (
                            Action::PickNpc(*id),
                            npc.name.clone(),
                            npc.key.clone(),
                            picked == Some(*id),
                        )
                    })
                    .collect();
                p.list(&rows);
            }
            Tab::Spawns => {
                let spawns = &self.online.spawns;
                let name = |key: &str| {
                    data::get()
                        .monsters
                        .get(key)
                        .map_or(key.to_owned(), |m| m.name.clone())
                };
                p.section("Spawns", &format!("{} on this map", spawns.len()));
                p.field("Monster", Field::Catalog, "Search", None);
                let (m_style, s_style) = (
                    p.place_style(Moving::NewMonster, true),
                    p.place_style(Moving::NewSpawn, true),
                );
                p.buttons([
                    ("Place monster", Action::PlaceMonster, m_style),
                    ("Add spawn", Action::AddSpawn, s_style),
                ]);
                if let Some((_, s)) = p
                    .debug
                    .spawn
                    .and_then(|id| spawns.iter().find(|(n, _)| *n == id))
                {
                    p.section(&name(&s.monster), &format!("{}, {}", s.at[0], s.at[1]));
                    p.stepper("Monster", Field::Monster, "Search");
                    p.field("Spread", Field::Spread, "", None);
                    p.field("Amount", Field::Count, "", None);
                    p.field("Respawn (s)", Field::Respawn, "", None);
                    p.save_remove(Action::SaveSpawn, Action::RemoveSpawn);
                }
                p.section("On this map", "");
                let picked = p.debug.spawn;
                let rows: Vec<_> = spawns
                    .iter()
                    .map(|(id, s)| {
                        (
                            Action::PickSpawn(*id),
                            format!("{} ×{}", name(&s.monster), s.amount),
                            format!("{}, {}", s.at[0], s.at[1]),
                            picked == Some(*id),
                        )
                    })
                    .collect();
                p.list(&rows);
            }
            Tab::Portals => {
                let portals = &self.online.edit_portals;
                p.section("Portals", &format!("{} on this map", portals.len()));
                let style = p.place_style(Moving::NewPortal, true);
                p.buttons([("Add portal", Action::AddPortal, style)]);
                if let Some((_, portal)) = p
                    .debug
                    .portal
                    .and_then(|id| portals.iter().find(|(n, _)| *n == id))
                {
                    p.section(
                        &portal.to.get().name,
                        &format!("{}, {}", portal.at[0], portal.at[1]),
                    );
                    p.field("At", Field::PortalAt, "X, Y", None);
                    p.field("To", Field::PortalTo, "Search", None);
                    p.field(
                        "Land",
                        Field::PortalLand,
                        "X, Y",
                        Some(("Visit", Action::VisitPortal, Style::Normal)),
                    );
                    p.save_remove(Action::SavePortal, Action::RemovePortal);
                }
                let revive_note = self.online.revive.map_or_else(
                    || "Twin City".into(),
                    |(m, c)| format!("{} · {}, {}", m.get().name, c[0], c[1]),
                );
                p.section("Spawn point", &revive_note);
                p.field("Map", Field::ReviveMap, "This map", None);
                p.field(
                    "Cell",
                    Field::ReviveCell,
                    "X, Y",
                    Some(("Save", Action::SaveRevive, Style::Primary)),
                );
                let r_style = p.place_style(Moving::Revive, false);
                if self.online.revive.is_some() && self.world.id.key() != "twin_city" {
                    p.buttons([
                        ("Place", Action::PlaceRevive, r_style),
                        ("Here", Action::SetReviveHere, Style::Normal),
                        ("Clear", Action::ClearRevive, Style::Danger(false)),
                    ]);
                } else {
                    p.buttons([
                        ("Place", Action::PlaceRevive, r_style),
                        ("Here", Action::SetReviveHere, Style::Normal),
                    ]);
                }
                let (smap, scell) = self.online.start;
                p.section(
                    "New hero start",
                    &format!("{} · {}, {}", smap.get().name, scell[0], scell[1]),
                );
                let st_style = p.place_style(Moving::Start, false);
                p.buttons([
                    ("Place", Action::PlaceStart, st_style),
                    ("Here", Action::SetStartHere, Style::Normal),
                ]);
                p.section("On this map", "");
                let picked = p.debug.portal;
                let rows: Vec<_> = portals
                    .iter()
                    .map(|(id, portal)| {
                        (
                            Action::PickPortal(*id),
                            format!("→ {}", portal.to.get().name),
                            format!("{}, {}", portal.at[0], portal.at[1]),
                            picked == Some(*id),
                        )
                    })
                    .collect();
                p.list(&rows);
            }
            Tab::Items => {
                let free = (0..crate::ui::BAG)
                    .filter(|&cell| self.ui.inv.at_cell(cell).is_none())
                    .count();
                p.section("Items", &format!("{free} free bag cells"));
                p.field("Item", Field::Item, "Search", None);
                if let Ok(item) = find_item(p.debug.value(Field::Item)) {
                    p.card(Action::GrabItem, item.id, &item.name);
                }
                p.field(
                    "Quantity",
                    Field::Amount,
                    "",
                    Some(("Add to bag", Action::Give, Style::Primary)),
                );
                let confirm = p.debug.confirm_clear_bag;
                p.buttons([(
                    if confirm {
                        "Confirm empty bag"
                    } else {
                        "Empty bag"
                    },
                    Action::ClearBag,
                    Style::Danger(confirm),
                )]);
            }
            Tab::Speed => {
                let h = &mut self.hero;
                let m = &mut h.movement;
                p.section("On foot", "base cells / clip");
                p.slider("Walk", &mut m.walk, Scale::Stride);
                p.slider("Run", &mut m.run, Scale::Stride);
                p.slider("Run bonus", &mut m.run_bonus, Scale::Multiplier(1.5));
                p.section("Mounted", "base cells / clip");
                p.slider("Ride walk", &mut m.ride_walk, Scale::Stride);
                p.slider("Ride run", &mut m.ride_run, Scale::Stride);
                p.section("Mounted run", "multipliers");
                let mut steed = m.steed.unwrap_or(if p.ui.inv.steed().is_some() {
                    h.mount_speed
                } else {
                    1.0 + rules::gear::BASE_STEED_BONUS as f32 / 100.0
                });
                if p.slider("Steed", &mut steed, Scale::Multiplier(2.0)) {
                    m.steed = Some(steed);
                }
                p.slider("Charge", &mut m.charge, Scale::Multiplier(3.0));
                p.section("Timing", "base ms / frame");
                p.slider(
                    "Walk & run",
                    &mut m.frame_ms,
                    Scale::Milliseconds(12.0, 45.0),
                );
                p.slider("Jump", &mut m.jump_ms, Scale::Milliseconds(16.0, 60.0));
                let now = p.gfx.now;
                let gait = match (h.mounted, h.running(now)) {
                    _ if h.charging() => "Charge",
                    (true, true) => "Mounted run",
                    (true, false) => "Mounted walk",
                    (false, true) => "Run",
                    (false, false) => "Walk",
                };
                let speed = h.cells_per_ms(now, &self.vfs, &self.db, &mut self.model) * 1000.0;
                let frame_ms = h.step_frame_ms(now);
                p.section(
                    gait,
                    &format!("{frame_ms:.2} ms / frame · {speed:.2} cells / s"),
                );
                let action = h.step_actions(now, &self.vfs, &self.db, &mut self.model)[0];
                let frames = self.model.frames(&self.vfs, &self.db, action);
                let stride = speed * frame_ms * frames as f32 / 1000.0;
                p.note(&format!("Stride    {stride:.3} cells / clip"), TEXT);
                p.buttons([("Restore defaults", Action::ResetSpeed, Style::Normal)]);
            }
            Tab::Graphics => {
                let mut g = p.debug.graphics;
                let (fps, slowest) = p.debug.frames;
                let adapter = std::mem::take(&mut p.debug.adapter);
                p.section("Performance", &adapter);
                p.debug.adapter = adapter;
                p.note(&format!("{fps} FPS · Slowest frame {slowest:.0} ms"), TEXT);
                p.graph();
                let (draws, triangles) = [&self.frame, &self.ui_frame, &self.hud_frame]
                    .iter()
                    .map(|f| f.counts())
                    .fold((0, 0), |(d, t), (fd, ft)| (d + fd, t + ft));
                let loading = match p.gfx.loading() {
                    0 => String::new(),
                    n => format!(" · {n} loading"),
                };
                p.note(
                    &format!(
                        "{draws} draws · {triangles} triangles · {} textures{loading}",
                        p.gfx.textures()
                    ),
                    TEXT,
                );
                p.buttons([(
                    "VSync",
                    Action::Graphics(Setting::Vsync),
                    Style::Toggle(g.vsync),
                )]);
                p.section("Textures", "");
                p.buttons([
                    (
                        "Upscaled textures",
                        Action::Graphics(Setting::Hd),
                        Style::Toggle(g.hd),
                    ),
                    (
                        "Edge filtering",
                        Action::Graphics(Setting::Filter),
                        Style::Toggle(g.filter),
                    ),
                ]);
                p.slider("Sharpen", &mut g.sharpen, Scale::Percent);
                p.section("Environment", "");
                p.slider("Water", &mut g.water, Scale::Percent);
                p.slider("Clouds", &mut g.clouds, Scale::Percent);
                p.slider("Color grade", &mut g.grade, Scale::Percent);
                p.section("Characters", "");
                p.choice(
                    "Smoothing",
                    [("Off", 0), ("Low", 1), ("High", 2)].map(|(label, n)| {
                        (
                            label,
                            Action::Graphics(Setting::Smoothing(n)),
                            g.smoothing == n,
                        )
                    }),
                );
                p.slider("Light", &mut g.light, Scale::Percent);
                p.slider("Rim light", &mut g.rim, Scale::Percent);
                p.slider("Soft shadows", &mut g.soft_shadows, Scale::Percent);
                p.debug.graphics = g;
                p.buttons([(
                    "Smooth edges",
                    Action::Graphics(Setting::Edges),
                    Style::Toggle(g.smooth_edges),
                )]);
                p.y += GAP;
                p.buttons([(
                    "Restore defaults",
                    Action::Graphics(Setting::Reset),
                    Style::Normal,
                )]);
            }
        }
        p.debug.scroll_max = (p.y + PAD + p.debug.scroll_y - p.debug.body_bottom).max(0.0);
        p.debug.scroll_y = p.debug.scroll_y.min(p.debug.scroll_max);
        if let Some((lines, color)) = status {
            p.status(&lines, color);
        }
        if p.debug.scroll_max > 0.0 && p.debug.body_bottom > HEADER_HEIGHT {
            let view = p.debug.body_bottom - HEADER_HEIGHT;
            let content = view + p.debug.scroll_max;
            let at = HEADER_HEIGHT + view * p.debug.scroll_y / content;
            p.block(
                Vec2::new(size.x - 5.0, at),
                Vec2::new(2.0, view * view / content),
                MUTED,
            );
        }
        p.block(Vec2::new(size.x - 1.0, 0.0), Vec2::new(1.0, size.y), LINE);
        p.header(tab);
        p.search_results();
        if let Some(id) = p.debug.dragged
            && p.ui.mouse.x < 0.0
        {
            let at = p.mouse + Vec2::new(10.0, 8.0);
            p.ui.icon_at(p.gfx, &mut p.debug.frame, id, at, Vec2::splat(25.0), 25.0);
        }
    }
}

const PAD: f32 = 16.0;
const FRAME_HISTORY: usize = 120;
const HEADER_HEIGHT: f32 = 84.0;
const ROW: f32 = 26.0;
const GAP: f32 = 8.0;
const LABEL: f32 = 78.0;
const LIST_ROW: f32 = 24.0;

#[derive(Clone, Copy)]
enum Style {
    Normal,
    Primary,
    Selected(bool),
    Toggle(bool),
    Danger(bool),
}

enum Scale {
    Percent,
    Stride,
    Multiplier(f32),
    Milliseconds(f32, f32),
}

struct Panel<'a> {
    ui: &'a Ui,
    gfx: &'a mut Gfx,
    debug: &'a mut Debug,
    size: Vec2,
    dpi: f32,
    y: f32,
    mouse: Vec2,
}

impl Panel<'_> {
    fn block(&mut self, at: Vec2, size: Vec2, color: [f32; 4]) {
        crate::kit::fill(self.gfx, &mut self.debug.frame, at, size, color);
    }

    fn frame(&mut self, at: Vec2, size: Vec2, border: [f32; 4], fill: [f32; 4]) {
        self.block(at, size, border);
        self.block(at + Vec2::ONE, size - Vec2::splat(2.0), fill);
    }

    fn label(&mut self, s: &str, at: Vec2, px: f32, color: [f32; 4]) {
        self.ui
            .font
            .draw(self.gfx, &mut self.debug.frame, s, at, px, color, self.dpi);
    }

    fn inner(&self) -> f32 {
        self.size.x - 2.0 * PAD
    }

    fn hovered(&self, at: Vec2, size: Vec2) -> bool {
        self.ui.mouse.x < 0.0 && self.mouse.cmpge(at).all() && self.mouse.cmplt(at + size).all()
    }

    fn control(&mut self, action: Action, at: Vec2, size: Vec2) -> bool {
        self.debug.controls.push(Control { action, at, size });
        self.hovered(at, size)
    }

    fn header(&mut self, tab: Tab) {
        self.block(
            Vec2::ZERO,
            Vec2::new(self.size.x - 1.0, HEADER_HEIGHT),
            HEADER,
        );
        self.label("Game master", Vec2::new(PAD, 15.0), 15.0, TEXT);
        let close = Vec2::new(self.size.x - PAD - 26.0, 11.0);
        self.button("×", Action::Toggle, close, 26.0, Style::Normal);
        let tabs = [
            (Tab::Hero, "Hero"),
            (Tab::World, "World"),
            (Tab::Npcs, "NPCs"),
            (Tab::Spawns, "Spawns"),
            (Tab::Portals, "Portals"),
            (Tab::Items, "Items"),
            (Tab::Graphics, "Graphics"),
            (Tab::Speed, "Speed"),
        ];
        let width = self.inner() / tabs.len() as f32;
        for (i, (page, name)) in tabs.into_iter().enumerate() {
            let at = Vec2::new(PAD + width * i as f32, 48.0);
            let size = Vec2::new(width, 36.0);
            let hover = self.control(Action::Page(page), at, size);
            let active = tab == page;
            let px = 13.0 * ((width - 4.0) / self.ui.font.width(name, 13.0)).min(1.0);
            let w = self.ui.font.width(name, px);
            let color = if active || hover { TEXT } else { MUTED };
            self.label(
                name,
                at + Vec2::new((width - w) / 2.0, 10.0 + (13.0 - px) / 2.0),
                px,
                color,
            );
            if active {
                self.block(at + Vec2::new(0.0, 34.0), Vec2::new(width, 2.0), ACCENT);
            }
        }
        self.block(
            Vec2::new(0.0, HEADER_HEIGHT),
            Vec2::new(self.size.x - 1.0, 1.0),
            LINE,
        );
    }

    /// A group heading, with an optional note on the right.
    fn section(&mut self, title: &str, note: &str) {
        self.y += 16.0;
        self.label(title, Vec2::new(PAD, self.y - 2.0), 14.0, TEXT);
        if !note.is_empty() {
            let w = self.ui.font.width(note, 11.0);
            self.label(
                note,
                Vec2::new(self.size.x - PAD - w, self.y + 1.0),
                11.0,
                MUTED,
            );
        }
        self.y += 24.0;
    }

    fn button(&mut self, label: &str, action: Action, at: Vec2, width: f32, style: Style) {
        let size = Vec2::new(width, ROW);
        let hover = self.control(action, at, size);
        let (border, fill, text) = match style {
            Style::Primary => {
                let fill = if hover { PRIMARY_HOVER } else { PRIMARY };
                (fill, fill, WHITE)
            }
            Style::Selected(true) | Style::Toggle(true) => (ACCENT, SELECT, TEXT),
            Style::Danger(true) => (ERROR, DANGER, TEXT),
            Style::Danger(false) => (BUTTON, if hover { HOVER } else { BUTTON }, ERROR),
            _ => (BUTTON, if hover { HOVER } else { BUTTON }, TEXT),
        };
        self.frame(at, size, border, fill);
        let extra = if matches!(style, Style::Toggle(_)) {
            16.0
        } else {
            0.0
        };
        let natural = self.ui.font.width(label, 12.0);
        let px = 12.0 * ((width - extra - 7.0) / natural.max(1.0)).clamp(0.75, 1.0);
        let w = self.ui.font.width(label, px);
        let mut x = ((width - w) / 2.0).max(4.0);
        if let Style::Toggle(on) = style {
            let box_at = at + Vec2::new(((width - w - 16.0) / 2.0).max(3.0), 8.0);
            x = box_at.x - at.x + 16.0;
            if on {
                self.block(box_at, Vec2::splat(10.0), ACCENT);
            } else {
                self.frame(box_at, Vec2::splat(10.0), MUTED, INPUT);
            }
        }
        self.label(label, at + Vec2::new(x, (ROW - px) / 2.0 - 1.0), px, text);
    }

    fn preset(&mut self, name: &str, loadout: &str, preset: Preset) {
        let at = Vec2::new(PAD, self.y);
        let lines = self.ui.font.wrap(loadout, self.inner() - 42.0, 11.0);
        let size = Vec2::new(self.inner(), 30.0 + 14.0 * lines.len() as f32);
        let hover = self.control(Action::Preset(preset), at, size);
        let selected = self.debug.preset == preset;
        let fill = if selected {
            SELECT
        } else if hover {
            HOVER
        } else {
            HEADER
        };
        let border = if selected { ACCENT } else { LINE };
        self.frame(at, size, border, fill);
        self.frame(
            at + Vec2::new(12.0, 17.0),
            Vec2::splat(12.0),
            if selected { ACCENT } else { MUTED },
            INPUT,
        );
        if selected {
            self.block(at + Vec2::new(15.0, 20.0), Vec2::splat(6.0), ACCENT);
        }
        self.label(name, at + Vec2::new(34.0, 6.0), 13.0, TEXT);
        for (i, line) in lines.iter().enumerate() {
            self.label(
                line,
                at + Vec2::new(34.0, 24.0 + 14.0 * i as f32),
                11.0,
                if selected { TEXT } else { MUTED },
            );
        }
        self.y += size.y + GAP;
    }

    /// The thing a search settled on, to be grabbed and dragged into the game.
    fn card(&mut self, action: Action, id: u32, name: &str) {
        let at = Vec2::new(PAD + LABEL, self.y - GAP + 2.0);
        let size = Vec2::new(self.inner() - LABEL, 32.0);
        let hover = self.control(action, at, size);
        self.frame(
            at,
            size,
            if hover { ACCENT } else { LINE },
            if hover { HOVER } else { HEADER },
        );
        self.ui.icon_at(
            self.gfx,
            &mut self.debug.frame,
            id,
            at + Vec2::new(4.0, 2.0),
            Vec2::splat(28.0),
            26.0,
        );
        let name = self.ui.font.wrap(name, size.x - 38.0 - 16.0, 12.0);
        self.label(&name[0], at + Vec2::new(38.0, 9.0), 12.0, TEXT);
        self.y = at.y + size.y + GAP;
    }

    fn slider(&mut self, label: &'static str, setting: &mut f32, scale: Scale) -> bool {
        let (min, max) = match scale {
            Scale::Percent => (0.0, 1.0),
            Scale::Stride => (0.5, 3.0),
            Scale::Multiplier(max) => (1.0, max),
            Scale::Milliseconds(min, max) => (min, max),
        };
        self.label(label, Vec2::new(PAD, self.y + 6.0), 12.0, MUTED);
        let at = Vec2::new(PAD + LABEL, self.y);
        let width = self.inner() - LABEL - 44.0;
        let hover = self.control(Action::Slide(label), at, Vec2::new(width, ROW));
        let dragging = self.debug.sliding == Some(label);
        if dragging {
            let raw = min + ((self.mouse.x - at.x) / width).clamp(0.0, 1.0) * (max - min);
            *setting = match scale {
                Scale::Percent => raw,
                Scale::Milliseconds(..) => raw.round(),
                Scale::Stride if (raw - crate::hero::CELLS_PER_CLIP).abs() < 0.01 => {
                    crate::hero::CELLS_PER_CLIP
                }
                Scale::Stride => (raw * 50.0).round() / 50.0,
                Scale::Multiplier(_) => (raw * 100.0).round() / 100.0,
            };
        }
        let value = (*setting - min) / (max - min);
        let track = at + Vec2::new(0.0, ROW / 2.0 - 2.0);
        self.block(track, Vec2::new(width, 4.0), INPUT_LINE);
        self.block(track, Vec2::new((width * value).round(), 4.0), ACCENT);
        let active = hover || dragging;
        let knob = Vec2::new(at.x + (width * value).round() - 5.0, at.y + 6.0);
        self.frame(
            knob,
            Vec2::new(10.0, 14.0),
            if active { ACCENT } else { INPUT_LINE },
            if active { TEXT } else { MUTED },
        );
        let text = match scale {
            Scale::Percent => format!("{:.0}%", value * 100.0),
            Scale::Stride => format!("{setting:.3}"),
            Scale::Multiplier(_) => format!("{setting:.2}×"),
            Scale::Milliseconds(..) => format!("{setting:.0}"),
        };
        let w = self.ui.font.width(&text, 12.0);
        self.label(
            &text,
            Vec2::new(self.size.x - PAD - w, self.y + 6.0),
            12.0,
            TEXT,
        );
        self.y += ROW + GAP;
        dragging
    }

    fn button_row<const N: usize>(
        &mut self,
        x0: f32,
        avail: f32,
        buttons: [(&str, Action, Style); N],
    ) {
        let width = (avail - GAP * (N - 1) as f32) / N as f32;
        for (i, (label, action, style)) in buttons.into_iter().enumerate() {
            self.button(
                label,
                action,
                Vec2::new(x0 + (width + GAP) * i as f32, self.y),
                width,
                style,
            );
        }
        self.y += ROW + GAP;
    }

    /// A labelled row of options, one of them on.
    fn choice<const N: usize>(&mut self, label: &str, options: [(&str, Action, bool); N]) {
        self.label(label, Vec2::new(PAD, self.y + 6.0), 12.0, MUTED);
        self.button_row(
            PAD + LABEL,
            self.inner() - LABEL,
            options.map(|(t, a, on)| (t, a, Style::Selected(on))),
        );
    }

    /// Buttons sharing one row.
    fn buttons<const N: usize>(&mut self, buttons: [(&str, Action, Style); N]) {
        self.button_row(PAD, self.inner(), buttons);
    }

    fn place_style(&self, moving: Moving, primary: bool) -> Style {
        if self.debug.moving == Some(moving) {
            Style::Selected(true)
        } else if primary {
            Style::Primary
        } else {
            Style::Normal
        }
    }

    fn save_remove(&mut self, save: Action, remove: Action) {
        let confirm = self.debug.confirm_remove;
        self.buttons([
            ("Save", save, Style::Primary),
            (
                if confirm { "Confirm remove" } else { "Remove" },
                remove,
                Style::Danger(confirm),
            ),
        ]);
    }

    /// A labelled input, with the button that acts on it (Enter does the same).
    fn field(
        &mut self,
        label: &str,
        field: Field,
        placeholder: &str,
        button: Option<(&str, Action, Style)>,
    ) {
        self.label(label, Vec2::new(PAD, self.y + 6.0), 12.0, MUTED);
        let mut width = self.inner() - LABEL;
        if let Some((label, action, style)) = button {
            let w = 76.0;
            width -= w + GAP;
            let at = Vec2::new(self.size.x - PAD - w, self.y);
            self.button(label, action, at, w, style);
        }
        self.input(field, Vec2::new(PAD + LABEL, self.y), width, placeholder);
        self.y += ROW + GAP;
    }

    /// A labelled input between buttons for the value before and after it.
    fn stepper(&mut self, label: &str, field: Field, placeholder: &str) {
        self.label(label, Vec2::new(PAD, self.y + 6.0), 12.0, MUTED);
        let (x, width) = (PAD + LABEL, self.inner() - LABEL);
        self.button(
            "<",
            Action::Step(field, -1),
            Vec2::new(x, self.y),
            ROW,
            Style::Normal,
        );
        self.input(
            field,
            Vec2::new(x + ROW + 4.0, self.y),
            width - 2.0 * (ROW + 4.0),
            placeholder,
        );
        self.button(
            ">",
            Action::Step(field, 1),
            Vec2::new(x + width - ROW, self.y),
            ROW,
            Style::Normal,
        );
        self.y += ROW + GAP;
    }

    /// An NPC's portrait, as its dialogs show it.
    fn face(&mut self, face: &str) {
        let path = format!("data/npcface/{face}.dds");
        if face.is_empty() || self.gfx.texture_size(&path).is_none() {
            return;
        }
        let at = Vec2::new(PAD + LABEL + ROW + 4.0, self.y - GAP + 2.0);
        self.frame(at, Vec2::splat(66.0), LINE, INPUT);
        self.debug
            .frame
            .sprite(&path, at + Vec2::ONE, Vec2::splat(64.0));
        self.y = at.y + 66.0 + GAP;
    }

    /// One of a list: a name, and a note on the right.
    fn row(&mut self, action: Action, name: &str, note: &str, selected: bool) {
        let at = Vec2::new(PAD, self.y);
        let size = Vec2::new(self.inner(), LIST_ROW);
        let hover = self.control(action, at, size);
        if selected {
            self.block(at, size, SELECT);
        } else if hover {
            self.block(at, size, HOVER);
        }
        let w = self.ui.font.width(note, 11.0);
        self.label(note, at + Vec2::new(size.x - w - 8.0, 6.0), 11.0, MUTED);
        let name = self.ui.font.wrap(name, size.x - w - 24.0, 12.0);
        self.label(&name[0], at + Vec2::new(8.0, 5.0), 12.0, TEXT);
        self.y += size.y;
    }

    /// Rows in the room left above the status, scrolled on their own so what is above stays.
    fn list(&mut self, rows: &[(Action, String, String, bool)]) {
        let (top, width) = (self.y, self.inner());
        let room = (((self.debug.body_bottom - PAD - top) / LIST_ROW).floor() as usize).max(4);
        let d = &mut *self.debug;
        if std::mem::take(&mut d.reveal)
            && let Some(i) = rows.iter().position(|r| r.3)
        {
            d.list_offset = d.list_offset.clamp((i + 1).saturating_sub(room), i);
        }
        d.list_offset = d.list_offset.min(rows.len().saturating_sub(room));
        let offset = d.list_offset;
        d.list_bounds = Some((
            Vec2::new(PAD, top),
            Vec2::new(PAD + width, top + room as f32 * LIST_ROW),
        ));
        for (action, name, note, selected) in rows.iter().skip(offset).take(room) {
            self.row(*action, name, note, *selected);
        }
        if rows.len() > room {
            let view = room as f32 * LIST_ROW;
            let at = top + view * offset as f32 / rows.len() as f32;
            self.block(
                Vec2::new(self.size.x - PAD + 4.0, at),
                Vec2::new(2.0, view * room as f32 / rows.len() as f32),
                MUTED,
            );
        }
        self.y = top + room as f32 * LIST_ROW;
    }

    fn input(&mut self, field: Field, at: Vec2, width: f32, placeholder: &str) {
        let size = Vec2::new(width, ROW);
        let hover = self.control(Action::Edit(field), at, size);
        let focused = self.debug.focus == Some(field);
        let border = if focused {
            ACCENT
        } else if hover {
            MUTED
        } else {
            INPUT_LINE
        };
        self.frame(at, size, border, INPUT);
        let input = &self.debug.fields[field as usize];
        let limit = width - 16.0;
        let cursor = input.cursor;
        let mut start = 0;
        if focused && !self.debug.select_all {
            while self.ui.font.width(&input.text[start..cursor], 12.0) > limit {
                start += input.text[start..].chars().next().unwrap().len_utf8();
            }
        }
        let value = &input.text[start..];
        let mut end = value.len();
        while self.ui.font.width(&value[..end], 12.0) > limit {
            end = value[..end].char_indices().next_back().unwrap().0;
        }
        let value_at = at + Vec2::new(8.0, 6.0);
        let empty = input.text.is_empty();
        let visible = if empty { placeholder } else { &value[..end] }.to_owned();
        if focused && self.debug.select_all && !empty {
            let value_width = self.ui.font.width(&visible, 12.0);
            self.block(
                value_at - Vec2::new(1.0, 2.0),
                Vec2::new(value_width + 2.0, 17.0),
                SELECT,
            );
        } else if focused {
            let x = if self.debug.select_all {
                0.0
            } else {
                self.ui.font.width(&input.text[start..cursor], 12.0)
            };
            self.block(value_at + Vec2::new(x, -2.0), Vec2::new(1.0, 17.0), ACCENT);
        }
        self.label(&visible, value_at, 12.0, if empty { FAINT } else { TEXT });
    }

    /// The last frames' times as bars, a frame at 60 FPS reaching a quarter up.
    fn graph(&mut self) {
        let (at, size) = (Vec2::new(PAD, self.y), Vec2::new(self.inner(), 48.0));
        self.frame(at, size, LINE, INPUT);
        let steady = 1000.0 / 60.0;
        let bar = (size.x - 2.0) / FRAME_HISTORY as f32;
        let times: Vec<f32> = self.debug.frame_times.iter().copied().collect();
        for (i, ms) in times.into_iter().enumerate() {
            let h = (ms / (4.0 * steady) * (size.y - 2.0)).clamp(1.0, size.y - 2.0);
            let color = if ms > 2.0 * steady {
                ERROR
            } else if ms > 1.2 * steady {
                TEXT
            } else {
                ACCENT
            };
            self.block(
                at + Vec2::new(1.0 + i as f32 * bar, size.y - 1.0 - h),
                Vec2::new(bar, h),
                color,
            );
        }
        self.y += size.y + GAP;
    }

    fn note(&mut self, s: &str, color: [f32; 4]) {
        for line in self.ui.font.wrap(s, self.inner(), 12.0) {
            self.label(&line, Vec2::new(PAD, self.y), 12.0, color);
            self.y += 17.0;
        }
        self.y += GAP;
    }

    fn status(&mut self, lines: &[String], color: [f32; 4]) {
        let y = self.debug.body_bottom;
        self.block(
            Vec2::new(0.0, y),
            Vec2::new(self.size.x, self.size.y - y),
            BG,
        );
        let height = (17.0 * lines.len() as f32 + 18.0).min(self.size.y - y);
        let at = Vec2::new(PAD, y + ((self.size.y - y - height) / 2.0).max(0.0));
        self.frame(at, Vec2::new(self.inner(), height), LINE, HEADER);
        self.block(at, Vec2::new(3.0, height), color);
        for (i, line) in lines.iter().enumerate() {
            self.label(
                line,
                at + Vec2::new(14.0, 9.0 + 17.0 * i as f32),
                12.0,
                TEXT,
            );
        }
    }

    fn search_results(&mut self) {
        let Some(field) = self.debug.focus.filter(|&f| searched(f)) else {
            return;
        };
        let Some((field_at, field_size)) = self.debug.controls.iter().find_map(|c| {
            matches!(c.action, Action::Edit(f) if f == field).then_some((c.at, c.size))
        }) else {
            return;
        };
        let count = self.debug.search.rows.len();
        let offset = self.debug.search.offset;
        let rows = self
            .debug
            .search
            .rows
            .iter()
            .skip(offset)
            .take(SEARCH_ROWS)
            .cloned()
            .collect::<Vec<_>>();
        let width = field_size.x;
        let footer = count == 0 || count > SEARCH_ROWS;
        let height = 28.0 * rows.len() as f32 + if footer { 26.0 } else { 2.0 };
        let below = field_at.y + ROW + 2.0;
        let above = field_at.y - height - 2.0;
        let y = if below + height <= self.size.y - GAP {
            below
        } else if above >= HEADER_HEIGHT + GAP {
            above
        } else {
            (self.size.y - height - GAP).max(HEADER_HEIGHT)
        };
        let at = Vec2::new(field_at.x, y);
        self.debug.search.bounds = Some((at, at + Vec2::new(width, height)));
        self.frame(at, Vec2::new(width, height), ACCENT, HEADER);
        for (i, row) in rows.iter().enumerate() {
            let at = at + Vec2::new(1.0, 1.0 + i as f32 * 28.0);
            let size = Vec2::new(width - 2.0, 28.0);
            let hover = self.control(Action::Result(i + offset), at, size);
            if i + offset == self.debug.search.selected {
                self.block(at, size, SELECT);
            } else if hover {
                self.block(at, size, HOVER);
            }
            let text_x = match row.icon {
                Icon::None => 8.0,
                Icon::Item(id) => {
                    self.ui.icon_at(
                        self.gfx,
                        &mut self.debug.frame,
                        id,
                        at + Vec2::new(4.0, 2.0),
                        Vec2::splat(24.0),
                        22.0,
                    );
                    34.0
                }
                Icon::Face(face) => {
                    let path = face_path(face);
                    if self.gfx.texture_size(&path).is_some() {
                        self.debug
                            .frame
                            .sprite(&path, at + Vec2::new(4.0, 2.0), Vec2::splat(24.0));
                    }
                    34.0
                }
            };
            let note_x = size.x - self.ui.font.width(&row.note, 11.0) - 8.0;
            let name = self.ui.font.wrap(&row.name, note_x - text_x - 8.0, 12.0);
            self.label(&name[0], at + Vec2::new(text_x, 7.0), 12.0, TEXT);
            self.label(&row.note, at + Vec2::new(note_x, 8.0), 11.0, MUTED);
        }
        if footer {
            let footer = if count == 0 {
                "No matches".into()
            } else {
                format!("{}–{} of {count}", offset + 1, offset + rows.len())
            };
            self.label(&footer, at + Vec2::new(8.0, height - 19.0), 11.0, MUTED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_fills_fast_drags_once_and_breaks_at_ui() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.debug.stroke = Some(Stroke::default());
        let from = game.world.cell_to_world(IVec2::new(10, 10)) + Vec2::Y * 4.0;
        let to = from + Vec2::X * 128.0;
        for pos in [
            Some(from),
            Some(to),
            Some(from),
            None,
            Some(from + Vec2::Y * 160.0),
        ] {
            game.paint_to(pos);
        }
        let cells = &game.debug.stroke.unwrap().cells;
        assert_eq!(cells.len(), 6);
        for (x, y) in [(10, 10), (11, 10), (11, 9), (12, 9), (12, 8), (15, 15)] {
            assert!(cells.contains(&IVec2::new(x, y)));
        }
    }

    #[test]
    fn catalog_search_and_drag_do_not_spawn_on_selection_or_cancel() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.debug_action(Action::Edit(Field::Item), 0.0);
        game.debug_key(None, Some("108800"), false, false, false, 0.0);
        assert!(game.update_search());
        let row = game
            .debug
            .search
            .rows
            .iter()
            .position(|r| r.value == "1088001")
            .unwrap();

        let cell = game.hero.cell;
        let pos = game.world.cell_to_world(cell);
        game.debug_action(Action::Edit(Field::Item), 0.0);
        game.update_search();
        game.debug_action(Action::Result(row), 0.0);
        assert!(game.debug_release(None));
        assert!(game.ground.is_empty());
        game.debug_action(Action::Edit(Field::Item), 0.0);
        game.update_search();
        game.debug_action(Action::Result(row), 0.0);
        assert!(game.debug_release(Some(pos)));
        assert!(game.ground.is_empty());
        assert!(!game.debug_release(Some(pos)));
    }

    #[test]
    fn game_master_orders_go_to_the_server() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let cell = game.hero.cell;
        game.toggle_debug();
        assert!(game.debug.minimap_teleport);
        let collapsed_width = Debug::default().width(2560, 2.0);
        assert_eq!(collapsed_width, 0);
        let (dock, viewport) = game.view_size((2560, 1600), 2.0);
        assert!(dock > collapsed_width);
        assert_eq!(dock + viewport.0, 2560);
        let camera = game.camera(viewport);
        game.set_mouse(Vec2::new(dock as f32 - 1.0, 20.0), dock);
        assert!(game.game_mouse(&camera).is_none());
        game.set_mouse(Vec2::new(dock as f32, 20.0), dock);
        assert_eq!(
            game.game_mouse(&camera),
            Some(camera.origin + Vec2::Y * 20.0 / camera.scale)
        );

        game.debug.set(Field::Level, 3);
        game.run_debug_action(Action::SetLevel, 0.0).unwrap();
        assert_eq!(game.hero.level, 3);
        game.debug.set(Field::Level, 0);
        assert!(game.run_debug_action(Action::SetLevel, 0.0).is_err());

        let stack = Stack {
            id: 410009,
            amount: 1,
        };
        game.ui.inv.bag[0] = Some(stack);
        game.debug.set(Field::Item, stack.id);
        game.run_debug_action(Action::ClearBag, 0.0).unwrap();
        assert!(game.ui.inv.bag[0].is_some());
        game.run_debug_action(Action::ClearBag, 0.0).unwrap();
        assert!(game.ui.inv.bag.iter().all(Option::is_none));
        // The server puts what's given in the bag.
        game.run_debug_action(Action::Give, 0.0).unwrap();
        assert!(game.ui.inv.bag.iter().all(Option::is_none));

        game.debug.picked_monster = Some(0);
        game.target = Some(0);
        game.debug
            .set(Field::Cell, format!("{},{}", cell.x, cell.y));
        game.run_debug_action(Action::Teleport, 10.0).unwrap();
        assert!(game.target.is_none());

        // Another map takes the cell if it's on it.
        game.debug.set(Field::Map, "phoenix_castle");
        game.debug.set(Field::Cell, "193,266");
        game.run_debug_action(Action::Teleport, 10.0).unwrap();
        assert_eq!(
            (game.world.id.to_string(), game.hero.cell),
            ("phoenix_castle".into(), IVec2::new(193, 266))
        );
        assert!(game.debug.picked_monster.is_none());
        assert!(game.ground.is_empty());
    }

    #[test]
    fn applying_a_preset_dresses_levels_and_teaches_the_selected_class() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let archer = CLASSES.iter().position(|c| c.name == "Archer").unwrap();
        assert!(
            game.ui
                .inv
                .bag
                .iter()
                .chain(&game.ui.inv.worn)
                .all(Option::is_none)
        );

        let previous = (game.hero.profession.0, game.hero.level);
        game.debug_action(Action::Class(archer), 0.0);
        game.debug_action(Action::Preset(Preset::Starter), 0.0);
        assert_eq!((game.hero.profession.0, game.hero.level), previous);
        assert!(
            game.ui
                .inv
                .bag
                .iter()
                .chain(&game.ui.inv.worn)
                .all(Option::is_none)
        );
        game.debug_action(Action::ApplyPreset, 0.0);
        assert_eq!((game.hero.level, game.hero.profession.0), (1, 40));
        game.toggle_debug();
        assert_eq!(
            game.debug.class, archer,
            "the panel opens on the hero's class"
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

        game.debug_action(Action::Preset(Preset::Skilled), 0.0);
        assert_eq!(game.hero.level, 1);
        game.debug_action(Action::ApplyPreset, 0.0);
        assert_eq!(
            (game.hero.level, game.ui.inv.worn(Gear::Right)),
            (139, Some(bow))
        );
        assert!(
            game.hero.skills.iter().any(|s| s.id == 11620)
                && game.hero.skills.iter().all(|s| s.level == 0)
        );
        // The skill row skips the XP skills (Arrow Rain, Fly).
        assert_eq!(game.ui.quick, [8000, 8001, 9000, 11620, 11670].map(Some));

        game.debug_action(Action::Preset(Preset::Maxed), 0.0);
        assert_eq!(game.ui.inv.worn(Gear::Right), Some(bow));
        game.debug_action(Action::ApplyPreset, 0.0);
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
