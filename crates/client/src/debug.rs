use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};
use glam::{IVec2, Vec2};
use tq::item::{Item, is_arrow};
use winit::keyboard::KeyCode;

use crate::gfx::{Camera, Frame, Gfx, Graphics};
use crate::hero::Profession;
use crate::monster::{Kind, Monster};
use crate::skill::{Skill, class_skills};
use crate::ui::{GEAR, Gear, Stack, TextInput, Ui};
use crate::{Game, GroundItem, pair};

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

const JEWELS: [(Gear, &[u32]); 3] = [(Gear::Neck, &[120]), (Gear::Ring, &[150, 151]), (Gear::Boots, &[160])];

const CLASSES: [Class; 7] = [
    Class { name: "Trojan", first: 10, top: 15, bag: &[], gear: &[
        (Gear::Head, &[118]), (Gear::Body, &[130]), (Gear::Right, &[410]), (Gear::Left, &[410]), JEWELS[0], JEWELS[1], JEWELS[2],
    ] },
    Class { name: "Warrior", first: 20, top: 25, bag: &[], gear: &[
        (Gear::Head, &[111]), (Gear::Body, &[131]), (Gear::Right, &[410]), (Gear::Left, &[900]), JEWELS[0], JEWELS[1], JEWELS[2],
    ] },
    Class { name: "Archer", first: 40, top: 45, bag: &[613], gear: &[
        (Gear::Head, &[113]), (Gear::Body, &[133]), (Gear::Right, &[500]), (Gear::Left, &[1050]), JEWELS[0], JEWELS[1], JEWELS[2],
    ] },
    Class { name: "Ninja", first: 50, top: 55, bag: &[511], gear: &[
        (Gear::Head, &[112, 123]), (Gear::Body, &[135]), (Gear::Right, &[601]), (Gear::Left, &[601]), JEWELS[0], JEWELS[1], JEWELS[2],
    ] },
    Class { name: "Monk", first: 60, top: 65, bag: &[], gear: &[
        (Gear::Body, &[136]), (Gear::Right, &[610]), (Gear::Left, &[610]), JEWELS[0], JEWELS[1], JEWELS[2],
    ] },
    Class { name: "Pirate", first: 70, top: 75, bag: &[], gear: &[
        (Gear::Body, &[139]), (Gear::Right, &[611]), (Gear::Left, &[612]), JEWELS[0], JEWELS[1], JEWELS[2],
    ] },
    Class { name: "Taoist", first: 100, top: 145, bag: &[], gear: &[
        (Gear::Head, &[114]), (Gear::Body, &[134]), (Gear::Right, &[421]), (Gear::Neck, &[121]), (Gear::Ring, &[152]), JEWELS[2],
    ] },
];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    World,
    #[default]
    Hero,
    Spawn,
    Graphics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Field {
    Map,
    Cell,
    Access,
    Surface,
    Altitude,
    Name,
    Class,
    Level,
    Hp,
    Mp,
    Exp,
    BattlePower,
    Item,
    Amount,
    SpawnCell,
    Monster,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Toggle,
    Page(Tab),
    Details,
    Edit(Field),
    LoadMap,
    Teleport,
    MinimapTeleport,
    Overlay(Overlay),
    UseHeroCell,
    TileBlocked,
    ReadTile,
    ApplyTile,
    ReadHero,
    ApplyHero,
    Refill,
    FillXp,
    ClassResult(u8),
    Preset(Preset),
    Class(usize),
    ApplyPreset,
    ItemResult(u32),
    /// A row of the monster search, by position.
    MonsterResult(usize),
    GrabItem,
    GrabMonster,
    Give,
    ClearBag,
    DropItem,
    SpawnMonster,
    Graphics(Setting),
}

#[derive(Clone, Copy)]
pub(crate) enum Setting {
    Hd,
    Filter,
    Edges,
    Smoothing(u32),
    /// Starts dragging a slider.
    Slide(Slider),
    Reset,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slider {
    Sharpen,
    Light,
    Rim,
    Shadows,
    Water,
    Clouds,
    Grade,
}

impl Slider {
    fn value(self, g: &mut Graphics) -> &mut f32 {
        match self {
            Slider::Sharpen => &mut g.sharpen,
            Slider::Light => &mut g.light,
            Slider::Rim => &mut g.rim,
            Slider::Shadows => &mut g.soft_shadows,
            Slider::Water => &mut g.water,
            Slider::Clouds => &mut g.clouds,
            Slider::Grade => &mut g.grade,
        }
    }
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

enum Drag {
    Item(u32),
    Monster(String),
}

#[derive(Default)]
struct Search {
    query: Option<(Field, String)>,
    rows: Vec<(u32, String)>,
    offset: usize,
    selected: usize,
    bounds: Option<(Vec2, Vec2)>,
}

impl Search {
    fn update(&mut self, field: Field, query: &str, ui: &Ui, kinds: &HashMap<String, Kind>) {
        let query = query.to_lowercase();
        if self
            .query
            .as_ref()
            .is_some_and(|(f, q)| *f == field && *q == query)
        {
            return;
        }
        let mut matches = Vec::new();
        let mut add = |id: u32, name: &str, by_id: bool| {
            if let Some(rank) = search_rank(id, name, &query, by_id) {
                matches.push((rank, name.to_owned(), id));
            }
        };
        match field {
            Field::Item => {
                for item in ui.items.values() {
                    add(item.id, &item.name, true);
                }
            }
            Field::Class => {
                for (id, name) in ui.professions() {
                    add(u32::from(id), name, true);
                }
            }
            // Monsters have no ID: the row keeps the level instead.
            _ => {
                for kind in kinds.values() {
                    add(kind.level, &kind.name, false);
                }
            }
        }
        matches.sort_unstable();
        self.rows = matches
            .into_iter()
            .map(|(_, name, id)| (id, name))
            .collect();
        self.offset = 0;
        self.selected = 0;
        self.query = Some((field, query));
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

fn find_item<'a>(ui: &'a Ui, query: &str) -> Result<&'a Item> {
    ensure!(!query.is_empty(), "Enter an item ID or name");
    if let Ok(id) = query.parse::<u32>() {
        return ui.items.get(&id).context("Unknown item ID");
    }
    let mut matches = ui
        .items
        .values()
        .filter(|i| i.name.eq_ignore_ascii_case(query));
    let item = matches.next().context("Unknown item name")?;
    ensure!(
        matches.next().is_none(),
        "Multiple items share that name. Enter an item ID."
    );
    Ok(item)
}

fn find_kind<'a>(kinds: &'a HashMap<String, Kind>, name: &str) -> Result<&'a Kind> {
    ensure!(!name.is_empty(), "Enter a monster name");
    kinds
        .values()
        .find(|k| k.name.eq_ignore_ascii_case(name))
        .context("Unknown monster name")
}

fn search_rank(id: u32, name: &str, query: &str, by_id: bool) -> Option<u8> {
    if by_id && query.bytes().all(|b| b.is_ascii_digit()) && !query.is_empty() {
        let id = id.to_string();
        return id.starts_with(query).then_some(u8::from(id != query));
    }
    let name = name.to_lowercase();
    query
        .split_whitespace()
        .all(|s| name.contains(s))
        .then(|| u8::from(!name.starts_with(query.split_whitespace().next().unwrap_or_default())))
}

pub(crate) struct Debug {
    pub battle_power: Option<u32>,
    pub open: bool,
    pub graphics: Graphics,
    sliding: Option<Slider>,
    tab: Tab,
    fields: [TextInput; Field::Monster as usize + 1],
    focus: Option<Field>,
    select_all: bool,
    confirm_clear_bag: bool,
    preset: Preset,
    class: Option<usize>,
    tile_tools: bool,
    character_editor: bool,
    scroll_y: f32,
    scroll_max: f32,
    body_bottom: f32,
    controls: Vec<Control>,
    status: Option<(String, bool)>,
    cell: IVec2,
    picked_monster: Option<usize>,
    overlays: [bool; 3],
    minimap_teleport: bool,
    dragged: Option<Drag>,
    search: Search,
    /// Alt is held: a click in the game inspects instead of playing.
    pub inspect_key: bool,
    pub frame: Frame,
}

impl Default for Debug {
    fn default() -> Self {
        let mut debug = Self {
            battle_power: None,
            open: false,
            graphics: Graphics::default(),
            sliding: None,
            tab: Tab::default(),
            fields: std::array::from_fn(|_| TextInput::new(48)),
            focus: None,
            select_all: false,
            confirm_clear_bag: false,
            preset: Preset::default(),
            class: None,
            tile_tools: false,
            character_editor: false,
            scroll_y: 0.0,
            scroll_max: 0.0,
            body_bottom: 0.0,
            controls: Vec::new(),
            status: None,
            cell: IVec2::ZERO,
            picked_monster: None,
            overlays: [false; 3],
            minimap_teleport: true,
            dragged: None,
            search: Search::default(),
            inspect_key: false,
            frame: Frame::default(),
        };
        debug.set(Field::Amount, 1);
        debug
    }
}

impl Debug {
    pub fn width(&self, window: u32, dpi: f32) -> u32 {
        if self.open { ((340.0 * dpi).round() as u32).min(window / 2) } else { 0 }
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
        let in_search = self
            .search
            .bounds
            .is_some_and(|(min, max)| at.cmpge(min).all() && at.cmplt(max).all());
        self.blur();
        self.controls.iter().rev().find_map(|c| {
            let header = matches!(c.action, Action::Toggle | Action::Page(_));
            let result = matches!(
                c.action,
                Action::ClassResult(_) | Action::ItemResult(_) | Action::MonsterResult(_)
            );
            let visible = if header { at.y < HEADER_HEIGHT } else if result { in_search } else { (HEADER_HEIGHT..self.body_bottom).contains(&at.y) };
            (visible && result == in_search && at.cmpge(c.at).all() && at.cmplt(c.at + c.size).all())
                .then_some(c.action)
        })
    }

    pub fn scroll(&mut self, at: Vec2, lines: i32) {
        if self.focus.is_some()
            && let Some((min, max)) = self.search.bounds
            && at.cmpge(min).all()
            && at.cmplt(max).all()
        {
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

    fn search_field(&self) -> Option<Field> {
        self.focus
            .filter(|f| matches!(f, Field::Class | Field::Item | Field::Monster))
    }

    fn update_search(&mut self, ui: &Ui, kinds: &HashMap<String, Kind>) -> Option<Field> {
        let field = self.search_field()?;
        let query = if self.select_all {
            String::new()
        } else {
            self.value(field).to_owned()
        };
        self.search.update(field, &query, ui, kinds);
        Some(field)
    }

    pub(crate) fn cancel_drag(&mut self) {
        self.dragged = None;
        self.sliding = None;
    }

    fn cancel_pointer_mode(&mut self) -> bool {
        self.dragged.take().is_some()
    }

    pub fn key(
        &mut self,
        code: Option<KeyCode>,
        text: Option<&str>,
        select: bool,
        shift: bool,
    ) -> bool {
        if code == Some(KeyCode::Escape) && self.cancel_pointer_mode() {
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
                let delta = if y < HEADER_HEIGHT { y - HEADER_HEIGHT } else { (y + ROW - self.body_bottom).max(0.0) };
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
            Some(KeyCode::KeyA) if select => self.select_all = true,
            Some(KeyCode::Backspace | KeyCode::Delete) if self.select_all => {
                input.clear();
                self.select_all = false;
            }
            Some(KeyCode::Backspace) => input.backspace(),
            Some(KeyCode::Delete) => input.delete(),
            Some(KeyCode::Home | KeyCode::ArrowLeft) if self.select_all => input.home(),
            Some(KeyCode::End | KeyCode::ArrowRight) if self.select_all => input.end(),
            Some(KeyCode::ArrowLeft) => input.left(),
            Some(KeyCode::ArrowRight) => input.right(),
            Some(KeyCode::Home) => input.home(),
            Some(KeyCode::End) => input.end(),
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
        if !(code == Some(KeyCode::KeyA) && select) {
            self.select_all = false;
        }
        true
    }

    pub fn reset_map(&mut self, map: u32, cell: IVec2, tile: Option<tq::map::Cell>) {
        self.set(Field::Map, map);
        self.set(Field::Cell, format!("{},{}", cell.x, cell.y));
        self.set(Field::SpawnCell, format!("{},{}", cell.x, cell.y));
        self.set_cell(cell, tile);
        self.picked_monster = None;
        self.cancel_pointer_mode();
    }

    fn set_cell(&mut self, cell: IVec2, tile: Option<tq::map::Cell>) {
        self.cell = cell;
        if let Some(tile) = tile {
            self.set(Field::Access, tile.access);
            self.set(Field::Surface, tile.surface);
            self.set(Field::Altitude, tile.altitude);
        }
    }
}

impl Game {
    pub(crate) fn toggle_debug(&mut self) {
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
        let h = &self.hero;
        self.debug.set(Field::Name, &h.name);
        self.debug
            .set(Field::Class, self.ui.profession_name(h.profession));
        self.debug.set(Field::Level, h.level);
        self.debug.set(Field::Hp, h.hp);
        self.debug.set(Field::Mp, h.mp);
        self.debug.set(Field::Exp, h.exp);
        self.debug.set(Field::BattlePower, self.debug.battle_power.map_or_else(String::new, |power| power.to_string()));
    }

    /// Alt-click: shows the monster or tile under the cursor in its tab, ready to edit.
    pub(crate) fn debug_inspect(&mut self, pos: Vec2) {
        let monster = self.monster_at(pos);
        let cell = monster.map_or_else(|| self.world.world_to_cell(pos), |i| self.monsters[i].cell);
        let Some(tile) = self.world.tile(cell) else {
            self.debug.status = Some(("Cell is outside this map".into(), true));
            return;
        };
        self.debug.picked_monster = monster;
        self.debug.blur();
        self.debug.set_cell(cell, Some(tile));
        self.debug.status = None;
        self.debug.scroll_y = 0.0;
        if let Some(i) = monster {
            self.debug.tab = Tab::Spawn;
            self.debug.set(Field::Monster, &self.monsters[i].kind.name);
            self.debug.set(Field::SpawnCell, format!("{},{}", cell.x, cell.y));
        } else {
            self.debug.tab = Tab::World;
            self.debug.tile_tools = true;
        }
    }

    pub(crate) fn debug_action(&mut self, action: Action, now: f64) {
        if !matches!(action, Action::ClearBag) {
            self.debug.confirm_clear_bag = false;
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
            Action::Details => match self.debug.tab {
                Tab::World => self.debug.tile_tools ^= true,
                Tab::Hero => {
                    self.debug.character_editor ^= true;
                    if self.debug.character_editor {
                        self.read_debug_hero();
                    }
                }
                _ => unreachable!(),
            },
            Action::Edit(_) => unreachable!(),
            Action::UseHeroCell => {
                let cell = self.hero.cell;
                if self.debug.tab == Tab::Spawn {
                    self.debug.set(Field::SpawnCell, format!("{},{}", cell.x, cell.y));
                } else {
                    self.debug.set_cell(cell, self.world.tile(cell));
                }
            }
            Action::ReadTile => {
                let cell = self.debug.cell;
                self.debug.set_cell(cell, self.world.tile(cell));
            }
            Action::TileBlocked => {
                let blocked = self.debug.value(Field::Access) != "0";
                self.debug.set(Field::Access, u8::from(!blocked));
            }
            Action::LoadMap => {
                let map = self.debug.parse(Field::Map, "map ID")?;
                let c = (map == self.world.id).then_some(self.hero.cell);
                self.change_map(map, c, now)?;
                self.send_teleport();
                return Ok(Some(format!("Loaded map {map}")));
            }
            Action::Teleport => return self.debug_teleport(pair(self.debug.value(Field::Cell))?, now),
            Action::MinimapTeleport => {
                self.debug.minimap_teleport = !self.debug.minimap_teleport;
                if self.debug.minimap_teleport {
                    self.ui.open_minimap();
                }
            }
            Action::Overlay(overlay) => {
                self.debug.overlays[overlay as usize] ^= true;
            }
            Action::ApplyTile => {
                let c = self.debug.cell;
                let tile = tq::map::Cell {
                    access: self.debug.parse(Field::Access, "access")?,
                    surface: self.debug.parse(Field::Surface, "surface")?,
                    altitude: self.debug.parse(Field::Altitude, "elevation")?,
                };
                ensure!(tile.access <= 1, "Access must be 0 (open) or 1 (blocked)");
                ensure!(self.world.set_tile(c, tile), "Cell is outside this map");
                self.debug_reposition(self.hero.cell, now);
                for monster in &mut self.monsters {
                    monster.stop_walking(&self.world);
                }
                return Ok(Some("Tile updated for this map load".into()));
            }
            Action::ReadHero => self.read_debug_hero(),
            Action::Refill => {
                let stats = self.hero.stats(self.ui.worn_items());
                self.hero.hp = stats.max_hp;
                self.hero.mp = stats.max_mp;
                self.hero.stamina = crate::hero::MAX_STAMINA;
                self.debug.set(Field::Hp, stats.max_hp);
                self.debug.set(Field::Mp, stats.max_mp);
                return Ok(Some("Vitals restored".into()));
            }
            Action::FillXp => {
                self.hero.consume_xp(now);
                self.hero.add_xp(crate::skill::XP_MAX, now);
            }
            Action::ApplyHero => {
                self.apply_debug_hero()?;
                return Ok(Some("Character updated".into()));
            }
            Action::ClassResult(id) => self.debug.set(Field::Class, id),
            Action::Preset(preset) => self.debug.preset = preset,
            Action::Class(n) => self.debug.class = Some(n),
            Action::ApplyPreset => {
                let class = self.debug.class.context("Choose a class")?;
                return Ok(Some(self.become_class(class, self.debug.preset)));
            }
            Action::ItemResult(id) => {
                self.debug.set(Field::Item, id);
                self.debug.dragged = Some(Drag::Item(id));
            }
            Action::MonsterResult(row) => {
                if let Some((_, name)) = self.debug.search.rows.get(row).cloned() {
                    self.debug.set(Field::Monster, &name);
                    self.debug.dragged = Some(Drag::Monster(name));
                }
            }
            Action::GrabItem => {
                let id = find_item(&self.ui, self.debug.value(Field::Item))?.id;
                self.debug.dragged = Some(Drag::Item(id));
            }
            Action::GrabMonster => {
                let name = find_kind(&self.kinds, self.debug.value(Field::Monster))?.name.clone();
                self.debug.dragged = Some(Drag::Monster(name));
            }
            Action::Give | Action::DropItem => return self.debug_item(action),
            Action::ClearBag => {
                if !std::mem::take(&mut self.debug.confirm_clear_bag) {
                    self.debug.confirm_clear_bag = true;
                    return Ok(None);
                }
                self.ui.inv.bag.fill(None);
                return Ok(Some("Bag emptied".into()));
            }
            Action::SpawnMonster => {
                let name = self.debug.value(Field::Monster).to_owned();
                return self.spawn_monster(&name, pair(self.debug.value(Field::SpawnCell))?);
            }
            Action::Graphics(setting) => {
                let g = &mut self.debug.graphics;
                match setting {
                    Setting::Hd => g.hd = !g.hd,
                    Setting::Filter => g.filter = !g.filter,
                    Setting::Edges => g.smooth_edges = !g.smooth_edges,
                    Setting::Smoothing(n) => g.smoothing = n,
                    Setting::Slide(slider) => self.debug.sliding = Some(slider),
                    Setting::Reset => *g = Graphics::default(),
                }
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
        let items = &self.ui.items;
        let pick = |families: &[u32]| {
            let kin = items.values().filter(|i| families.contains(&(i.id / 1000)) && profession.meets(i.profession));
            match preset {
                Preset::Maxed => kin
                    .filter(|i| i.level <= level)
                    .max_by_key(|i| (i.id % 10 == 9, i.level, i.id))
                    .map(|i| i.id),
                _ => kin.filter(|i| i.id % 10 <= 5).min_by_key(|i| (i.level, i.id)).map(|i| i.id),
            }
        };
        let stack = |id: u32| Stack { id, amount: if is_arrow(id) { 500 } else { 1 } };
        let worn = class.gear.iter().map(|&(gear, families)| (gear, pick(families))).collect::<Vec<_>>();
        let bag: Vec<_> = class.bag.iter().filter_map(|&family| pick(&[family])).collect();
        self.ui.inv.worn.fill(None);
        for (gear, id) in worn {
            self.ui.inv.worn[gear as usize] = id.map(stack);
        }
        self.ui.inv.bag.fill(None);
        for (slot, id) in self.ui.inv.bag.iter_mut().zip(bag) {
            *slot = Some(stack(id));
        }
        let skills = class_skills(profession.0)
            .iter()
            .filter_map(|&id| {
                let top = self.ui.magics.get(&id)?.ranks.len().checked_sub(1)?;
                Some(Skill { id, level: if preset == Preset::Maxed { top } else { 0 } })
            })
            .collect();
        let skills = if preset == Preset::Starter { Vec::new() } else { skills };
        crate::teach(&mut self.hero, &mut self.ui, skills);
        self.hero.profession = profession;
        self.hero.level = level;
        self.hero.exp = 0;
        self.debug.battle_power = None;
        self.reset_combat();
        self.hit(crate::ui::Hit::Gear, Vec2::ZERO, 0.0);
        let stats = self.hero.stats(self.ui.worn_items());
        self.hero.hp = stats.max_hp;
        self.hero.mp = stats.max_mp;
        self.hero.stamina = crate::hero::MAX_STAMINA;
        self.read_debug_hero();
        format!("{} at level {level}", self.ui.profession_name(profession))
    }

    fn spawn_monster(&mut self, name: &str, c: IVec2) -> Result<Option<String>> {
        ensure!(self.world.walkable(c), "Choose a walkable spawn cell");
        ensure!(
            !self.monsters.iter().any(|m| m.alive() && m.cell == c),
            "A monster already occupies this cell"
        );
        let kind = find_kind(&self.kinds, name)?;
        let monster = Monster::new(&self.vfs, &self.db, &self.world, kind, c)?;
        self.debug.picked_monster = Some(self.monsters.len());
        self.monsters.push(monster);
        Ok(Some(format!("Spawned {}", kind.name)))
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
        let Some(field) = self.debug.update_search(&self.ui, &self.kinds) else {
            let Some(focus) = self.debug.focus.filter(|_| step == 0) else {
                return false;
            };
            self.debug.blur();
            let action = match focus {
                Field::Map => Action::LoadMap,
                Field::Cell => Action::Teleport,
                Field::SpawnCell | Field::Monster => Action::SpawnMonster,
                Field::Access | Field::Surface | Field::Altitude => Action::ApplyTile,
                Field::Item | Field::Amount => Action::Give,
                _ => Action::ApplyHero,
            };
            self.debug_action(action, now);
            return true;
        };
        if step != 0 {
            self.debug.search.select(step);
        } else if let Some((id, name)) = self.debug.search.rows.get(self.debug.search.selected).cloned() {
            if field == Field::Monster {
                self.debug.set(field, name);
            } else {
                self.debug.set(field, id);
            }
            self.debug.blur();
        }
        true
    }

    fn debug_teleport(&mut self, cell: IVec2, now: f64) -> Result<Option<String>> {
        ensure!(self.world.walkable(cell), "Choose a walkable cell");
        self.debug_reposition(cell, now);
        self.send_teleport();
        self.debug.set(Field::Cell, format!("{},{}", cell.x, cell.y));
        self.debug.set_cell(cell, self.world.tile(cell));
        Ok(Some(format!("Teleported to {},{}", cell.x, cell.y)))
    }

    pub(crate) fn debug_release(&mut self, world_mouse: Option<Vec2>) -> bool {
        if self.debug.sliding.take().is_some() {
            return true;
        }
        let Some(drag) = self.debug.dragged.take() else {
            return false;
        };
        self.ui.cancel_pointer();
        if let Some(pos) = world_mouse {
            let result = match drag {
                Drag::Item(id) => self.drop_catalog_item(id, pos),
                Drag::Monster(name) => {
                    if self.ui.over_ui() {
                        Err(anyhow::anyhow!("Drop the monster on the ground"))
                    } else {
                        self.spawn_monster(&name, self.world.world_to_cell(pos))
                    }
                }
            };
            self.debug_result(result);
        }
        true
    }

    fn drop_catalog_item(&mut self, id: u32, pos: Vec2) -> Result<Option<String>> {
        let stack = Stack { id, amount: 1 };
        if let Some(i) = self.ui.bag_slot_under_cursor() {
            let slot = &mut self.ui.inv.bag[i];
            match slot {
                None => *slot = Some(stack),
                Some(other) if other.id == id && is_arrow(id) => {
                    other.amount = other.amount.checked_add(1).context("Arrow stack is full")?;
                }
                Some(_) => bail!("Choose an empty bag slot"),
            }
        } else {
            ensure!(!self.ui.over_ui(), "Drop on the ground or into the bag");
            self.debug_drop(stack, self.world.world_to_cell(pos))?;
        }
        Ok(Some(format!("Spawned {}", self.ui.items[&id].name)))
    }

    fn debug_drop(&mut self, stack: Stack, cell: IVec2) -> Result<()> {
        ensure!(self.world.walkable(cell), "Choose a walkable drop cell");
        ensure!(
            !self.ground.iter().any(|item| item.cell == cell),
            "A ground item already occupies this cell"
        );
        self.ground.push(GroundItem { item: stack, cell });
        Ok(())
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

    fn apply_debug_hero(&mut self) -> Result<()> {
        let name = self.debug.value(Field::Name).to_owned();
        ensure!(
            !name.is_empty() && name.chars().count() <= 24,
            "Name must have 1–24 characters"
        );
        let class = self.debug.value(Field::Class);
        let profession = self
            .ui
            .profession(class)
            .or_else(|| {
                class
                    .parse::<u8>()
                    .ok()
                    .map(Profession)
                    .filter(|&p| !self.ui.profession_name(p).is_empty())
            })
            .context("Unknown class name or ID")?;
        let level: u8 = self.debug.parse(Field::Level, "level (1–255)")?;
        ensure!(level > 0, "Level must be at least 1");
        let level = u32::from(level);
        let hp = self.debug.parse(Field::Hp, "HP")?;
        let mp = self.debug.parse(Field::Mp, "MP")?;
        let exp = self.debug.parse::<u64>(Field::Exp, "XP")?;
        let power = self.debug.value(Field::BattlePower);
        let power = if power.is_empty() { None } else { Some(self.debug.parse(Field::BattlePower, "Battle Power")?) };
        ensure!(
            exp < crate::hero::Hero::level_exp(level),
            "XP must be below the next level threshold"
        );
        for (gear, _) in GEAR {
            if let Some(id) = self.ui.inv.worn(gear) {
                ensure!(
                    self.ui.can_equip_as(profession, level, id, gear),
                    "Unequip incompatible gear first"
                );
            }
        }
        self.hero.name = name;
        if self.hero.profession != profession {
            self.hero.profession = profession;
            self.reset_combat();
            let skills = crate::skill::starter(profession.0).iter().map(|&id| crate::skill::Skill { id, level: 0 }).collect();
            crate::teach(&mut self.hero, &mut self.ui, skills);
        }
        self.hero.level = level;
        self.hero.hp = hp;
        self.hero.mp = mp;
        self.hero.exp = exp;
        self.debug.battle_power = power;
        self.refresh_shadow();
        self.hero
            .clamp_vitals(&self.hero.stats(self.ui.worn_items()));
        self.read_debug_hero();
        Ok(())
    }

    fn debug_item(&mut self, action: Action) -> Result<Option<String>> {
        let item = find_item(&self.ui, self.debug.value(Field::Item))?;
        let (id, name) = (item.id, item.name.clone());
        let amount: u32 = self.debug.parse(Field::Amount, "quantity")?;
        ensure!(amount > 0, "Quantity must be positive");
        let arrows = is_arrow(id);
        let stack = Stack {
            id,
            amount: if arrows { amount } else { 1 },
        };
        match action {
            Action::Give => {
                if arrows
                    && let Some(existing) = self
                        .ui
                        .inv
                        .bag
                        .iter_mut()
                        .flatten()
                        .find(|s| s.id == id)
                {
                    existing.amount = existing
                        .amount
                        .checked_add(amount)
                        .context("Arrow quantity is too large")?;
                } else {
                    let count = if arrows { 1 } else { amount as usize };
                    let free = self.ui.inv.bag.iter().filter(|slot| slot.is_none()).count();
                    ensure!(free >= count, "Not enough free slots in the bag");
                    for slot in self
                        .ui
                        .inv
                        .bag
                        .iter_mut()
                        .filter(|slot| slot.is_none())
                        .take(count)
                    {
                        *slot = Some(stack);
                    }
                }
            }
            _ => {
                ensure!(
                    arrows || amount == 1,
                    "Drop one item per cell. Arrows can stack."
                );
                self.debug_drop(stack, self.hero.cell)?;
            }
        }
        Ok(Some(format!("Spawned {amount} × {name}")))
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
        let to_screen = |pos: Vec2| (pos - camera.origin) * camera.scale / dpi;
        let center = |c| to_screen(self.world.cell_to_world(c));
        let zoom = camera.scale / dpi;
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
                    if blocked && tile.access != 0 {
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
                    self.ui.block(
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
        let inspecting_tiles = self.debug.tab == Tab::World && self.debug.tile_tools;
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
                self.ui.block(gfx, f, p - offset, size, ACCENT);
            }
        }
        if let Some(drag) = &self.debug.dragged
            && self.ui.mouse.x >= 0.0
        {
            let at = self.ui.mouse + Vec2::new(10.0, 8.0);
            draw_drag(&self.ui, gfx, &mut self.hud_frame, drag, at, 29.0, self.ui.scale);
        }
    }

    pub(crate) fn build_debug(
        &mut self,
        gfx: &mut Gfx,
        size: Vec2,
        dpi: f32,
    ) {
        let d = &mut self.debug;
        d.frame.clear();
        d.controls.clear();
        d.search.bounds = None;
        if !d.open || size.x < 1.0 {
            return;
        }
        d.update_search(&self.ui, &self.kinds);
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
            (p.ui.font.wrap(message, p.inner() - 22.0, 12.0), if *error { ERROR } else { OK })
        });
        p.debug.body_bottom = size.y - status.as_ref().map_or(0.0, |(lines, _)| {
            (17.0 * lines.len() as f32 + 18.0 + 2.0 * PAD).min(size.y / 3.0)
        });
        match tab {
            Tab::Hero => {
                p.section("Character preset", "");
                p.label("Class", Vec2::new(PAD, p.y), 12.0, MUTED);
                p.y += 20.0;
                let class = p.debug.class;
                let option = |n: usize| (CLASSES[n].name, Action::Class(n), Style::Selected(class == Some(n)));
                p.buttons(std::array::from_fn::<_, 4, _>(option));
                p.buttons(std::array::from_fn::<_, 3, _>(|n| option(n + 4)));
                p.y += 6.0;

                p.label("Loadout", Vec2::new(PAD, p.y), 12.0, MUTED);
                p.y += 20.0;
                p.preset("Starter", "Level 1 · Basic gear · No skills", Preset::Starter);
                p.preset("Skill testing", "Level 139 · Basic gear · All skills at rank 1", Preset::Skilled);
                p.preset("Fully geared", "Level 139 · Super gear · Max-rank skills", Preset::Maxed);
                p.buttons([("Apply preset", Action::ApplyPreset, if class.is_some() { Style::Primary } else { Style::Disabled })]);

                let hero = &self.hero;
                let class = p.ui.profession_name(hero.profession);
                p.section("Current character", "");
                p.note(&format!("{} · {class} · Level {}", hero.name, hero.level), TEXT);
                p.buttons([("Restore HP, MP & stamina", Action::Refill, Style::Normal)]);
                p.buttons([("Fill XP bar", Action::FillXp, Style::Normal)]);
                if p.details("Edit character", p.debug.character_editor) {
                    p.field("Name", Field::Name, "", None);
                    p.field("Class", Field::Class, "", None);
                    p.fields([
                        ("Level", Field::Level),
                        ("HP", Field::Hp),
                        ("MP", Field::Mp),
                        ("XP", Field::Exp),
                    ]);
                    p.field("Battle power", Field::BattlePower, "", None);
                    p.buttons([
                        ("Reset fields", Action::ReadHero, Style::Normal),
                        ("Save character", Action::ApplyHero, Style::Primary),
                    ]);
                }
            }
            Tab::World => {
                p.section("Travel", &format!("Map {}", self.world.id));
                p.field("Map ID", Field::Map, "", Some(("Load map", Action::LoadMap, Style::Normal)));
                p.field("Cell", Field::Cell, "X, Y", Some(("Teleport", Action::Teleport, Style::Primary)));
                p.buttons([("Minimap teleport", Action::MinimapTeleport, Style::Toggle(p.debug.minimap_teleport))]);

                if p.details("Tile tools", p.debug.tile_tools) {
                    let [blocked, height, depth] = p.debug.overlays;
                    p.section("Map overlays", "");
                    p.buttons([
                        ("Blocked", Action::Overlay(Overlay::Blocked), Style::Toggle(blocked)),
                        ("Height", Action::Overlay(Overlay::Height), Style::Toggle(height)),
                        ("Depth", Action::Overlay(Overlay::Depth), Style::Toggle(depth)),
                    ]);

                    let c = p.debug.cell;
                    p.section("Selected tile", &format!("{}, {}", c.x, c.y));
                    p.buttons([("Select character’s tile", Action::UseHeroCell, Style::Normal)]);
                    if let Some(portal) = self.world.portals.iter().find(|portal| portal.cell == c) {
                        p.note(&format!("Portal to map {} · {}, {}", portal.dest_map, portal.dest_cell.x, portal.dest_cell.y), ACCENT);
                    }
                    p.buttons([("Blocked", Action::TileBlocked, Style::Toggle(p.debug.value(Field::Access) != "0"))]);
                    p.fields([("Surface", Field::Surface), ("Elevation", Field::Altitude)]);
                    p.buttons([
                        ("Reset fields", Action::ReadTile, Style::Normal),
                        ("Save tile", Action::ApplyTile, Style::Primary),
                    ]);
                }
            }
            Tab::Spawn => {
                let free = self.ui.inv.bag.iter().filter(|s| s.is_none()).count();
                p.section("Items", &format!("{free} free bag slots"));
                p.field("Item", Field::Item, "Name or ID", None);
                if let Ok(item) = find_item(p.ui, p.debug.value(Field::Item)) {
                    p.card(Action::GrabItem, Some(item.id), &item.name, "");
                }
                p.field("Quantity", Field::Amount, "", None);
                p.buttons([
                    ("Drop at character", Action::DropItem, Style::Normal),
                    ("Add to bag", Action::Give, Style::Primary),
                ]);
                let confirm = p.debug.confirm_clear_bag;
                p.buttons([(
                    if confirm { "Confirm empty bag" } else { "Empty bag" },
                    Action::ClearBag,
                    Style::Danger(confirm),
                )]);

                p.section("Monsters", "");
                p.field("Monster", Field::Monster, "Name", None);
                if let Ok(kind) = find_kind(&self.kinds, p.debug.value(Field::Monster)) {
                    p.card(Action::GrabMonster, None, &kind.name, &format!("Level {}", kind.level));
                }
                p.field("Cell", Field::SpawnCell, "X, Y", Some(("Use yours", Action::UseHeroCell, Style::Normal)));
                p.buttons([("Spawn monster", Action::SpawnMonster, Style::Primary)]);

                if let Some(m) = p.debug.picked_monster.and_then(|i| self.monsters.get(i)) {
                    p.section("Selected monster", &format!("{}, {}", m.cell.x, m.cell.y));
                    p.note(&format!("{} · Level {}", m.kind.name, m.kind.level), TEXT);
                    if m.alive() {
                        p.note(&format!("HP {} / {}", m.hp, m.kind.life), MUTED);
                    } else {
                        p.note("Defeated", MUTED);
                    }
                }
            }
            Tab::Graphics => {
                let g = p.debug.graphics;
                p.section("Textures", "");
                p.buttons([
                    ("Upscaled textures", Action::Graphics(Setting::Hd), Style::Toggle(g.hd)),
                    ("Edge filtering", Action::Graphics(Setting::Filter), Style::Toggle(g.filter)),
                ]);
                p.slider("Sharpen", Slider::Sharpen);
                p.section("Environment", "");
                p.slider("Water", Slider::Water);
                p.slider("Clouds", Slider::Clouds);
                p.slider("Color grade", Slider::Grade);
                p.section("Characters", "");
                p.choice("Smoothing", [("Off", 0), ("Low", 1), ("High", 2)].map(|(label, n)| {
                    (label, Action::Graphics(Setting::Smoothing(n)), g.smoothing == n)
                }));
                p.slider("Light", Slider::Light);
                p.slider("Rim light", Slider::Rim);
                p.slider("Soft shadows", Slider::Shadows);
                p.buttons([("Smooth edges", Action::Graphics(Setting::Edges), Style::Toggle(g.smooth_edges))]);
                p.y += GAP;
                p.buttons([("Restore defaults", Action::Graphics(Setting::Reset), Style::Normal)]);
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
            p.block(Vec2::new(size.x - 5.0, at), Vec2::new(2.0, view * view / content), MUTED);
        }
        p.block(Vec2::new(size.x - 1.0, 0.0), Vec2::new(1.0, size.y), LINE);
        p.header(tab);
        p.search_results();
        if let Some(drag) = &p.debug.dragged
            && p.ui.mouse.x < 0.0
        {
            let at = p.mouse + Vec2::new(10.0, 8.0);
            draw_drag(p.ui, p.gfx, &mut p.debug.frame, drag, at, 25.0, dpi);
        }
    }
}

/// What follows the cursor while dragging from the panel: the item's icon or the monster's name.
fn draw_drag(ui: &Ui, gfx: &mut Gfx, f: &mut Frame, drag: &Drag, at: Vec2, size: f32, dpi: f32) {
    match drag {
        Drag::Item(id) => ui.icon_at(gfx, f, *id, at, Vec2::splat(size), size),
        Drag::Monster(name) => {
            let w = ui.font.width(name, 12.0) + 16.0;
            ui.block(gfx, f, at, Vec2::new(w, 22.0), ACCENT);
            ui.block(gfx, f, at + Vec2::ONE, Vec2::new(w - 2.0, 20.0), HEADER);
            ui.font.draw(gfx, f, name, at + Vec2::new(8.0, 4.0), 12.0, TEXT, dpi);
        }
    }
}

const PAD: f32 = 16.0;
const HEADER_HEIGHT: f32 = 84.0;
const ROW: f32 = 26.0;
const GAP: f32 = 8.0;
const LABEL: f32 = 78.0;

#[derive(Clone, Copy)]
enum Style {
    Normal,
    Primary,
    Selected(bool),
    Toggle(bool),
    Danger(bool),
    Disabled,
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
        self.ui
            .block(self.gfx, &mut self.debug.frame, at, size, color);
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
        self.block(Vec2::ZERO, Vec2::new(self.size.x - 1.0, HEADER_HEIGHT), HEADER);
        self.label("Developer", Vec2::new(PAD, 15.0), 15.0, TEXT);
        let close = Vec2::new(self.size.x - PAD - 26.0, 11.0);
        self.button("×", Action::Toggle, close, 26.0, Style::Normal);
        let tabs = [
            (Tab::Hero, "Character"),
            (Tab::World, "World"),
            (Tab::Spawn, "Spawn"),
            (Tab::Graphics, "Graphics"),
        ];
        let width = self.inner() / tabs.len() as f32;
        for (i, (page, name)) in tabs.into_iter().enumerate() {
            let at = Vec2::new(PAD + width * i as f32, 48.0);
            let size = Vec2::new(width, 36.0);
            let hover = self.control(Action::Page(page), at, size);
            let active = tab == page;
            let w = self.ui.font.width(name, 13.0);
            let color = if active || hover { TEXT } else { MUTED };
            self.label(name, at + Vec2::new((width - w) / 2.0, 10.0), 13.0, color);
            if active {
                self.block(at + Vec2::new(0.0, 34.0), Vec2::new(width, 2.0), ACCENT);
            }
        }
        self.block(Vec2::new(0.0, HEADER_HEIGHT), Vec2::new(self.size.x - 1.0, 1.0), LINE);
    }

    /// A group heading, with an optional note on the right.
    fn section(&mut self, title: &str, note: &str) {
        self.y += 16.0;
        self.label(title, Vec2::new(PAD, self.y - 2.0), 14.0, TEXT);
        if !note.is_empty() {
            let w = self.ui.font.width(note, 11.0);
            self.label(note, Vec2::new(self.size.x - PAD - w, self.y + 1.0), 11.0, MUTED);
        }
        self.y += 24.0;
    }

    fn button(&mut self, label: &str, action: Action, at: Vec2, width: f32, style: Style) {
        let size = Vec2::new(width, ROW);
        let hover = !matches!(style, Style::Disabled) && self.control(action, at, size);
        let (border, fill, text) = match style {
            Style::Primary => {
                let fill = if hover { PRIMARY_HOVER } else { PRIMARY };
                (fill, fill, WHITE)
            }
            Style::Selected(true) | Style::Toggle(true) => (ACCENT, SELECT, TEXT),
            Style::Danger(true) => (ERROR, DANGER, TEXT),
            Style::Danger(false) => (BUTTON, if hover { HOVER } else { BUTTON }, ERROR),
            Style::Disabled => (LINE, HEADER, MUTED),
            _ => (BUTTON, if hover { HOVER } else { BUTTON }, TEXT),
        };
        self.frame(at, size, border, fill);
        let extra = if matches!(style, Style::Toggle(_)) { 16.0 } else { 0.0 };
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
        let fill = if selected { SELECT } else if hover { HOVER } else { HEADER };
        let border = if selected { ACCENT } else { LINE };
        self.frame(at, size, border, fill);
        self.frame(at + Vec2::new(12.0, 17.0), Vec2::splat(12.0), if selected { ACCENT } else { MUTED }, INPUT);
        if selected {
            self.block(at + Vec2::new(15.0, 20.0), Vec2::splat(6.0), ACCENT);
        }
        self.label(name, at + Vec2::new(34.0, 6.0), 13.0, TEXT);
        for (i, line) in lines.iter().enumerate() {
            self.label(line, at + Vec2::new(34.0, 24.0 + 14.0 * i as f32), 11.0, if selected { TEXT } else { MUTED });
        }
        self.y += size.y + GAP;
    }

    fn details(&mut self, label: &str, open: bool) -> bool {
        self.y += GAP;
        let at = Vec2::new(PAD, self.y);
        let size = Vec2::new(self.inner(), 32.0);
        let hover = self.control(Action::Details, at, size);
        self.frame(at, size, LINE, if hover { HOVER } else { HEADER });
        self.label(label, at + Vec2::new(10.0, 8.0), 13.0, TEXT);
        self.label(if open { "−" } else { "+" }, at + Vec2::new(size.x - 22.0, 6.0), 15.0, MUTED);
        self.y += size.y + GAP;
        open
    }

    /// The thing a search settled on, to be grabbed and dragged into the game.
    fn card(&mut self, action: Action, icon: Option<u32>, name: &str, detail: &str) {
        let at = Vec2::new(PAD + LABEL, self.y - GAP + 2.0);
        let size = Vec2::new(self.inner() - LABEL, 32.0);
        let hover = self.control(action, at, size);
        self.frame(at, size, if hover { ACCENT } else { LINE }, if hover { HOVER } else { HEADER });
        let mut x = 8.0;
        if let Some(id) = icon {
            self.ui.icon_at(self.gfx, &mut self.debug.frame, id, at + Vec2::new(4.0, 2.0), Vec2::splat(28.0), 26.0);
            x = 38.0;
        }
        let w = self.ui.font.width(detail, 11.0);
        self.label(detail, at + Vec2::new(size.x - w - 8.0, 10.0), 11.0, MUTED);
        let name = self.ui.font.wrap(name, size.x - x - w - 16.0, 12.0);
        self.label(&name[0], at + Vec2::new(x, 9.0), 12.0, TEXT);
        self.y = at.y + size.y + GAP;
    }

    /// A labelled track from 0 to 1; dragging anywhere on it sets the value under the mouse.
    fn slider(&mut self, label: &str, slider: Slider) {
        self.label(label, Vec2::new(PAD, self.y + 6.0), 12.0, MUTED);
        let at = Vec2::new(PAD + LABEL, self.y);
        let width = self.inner() - LABEL - 44.0;
        let hover = self.control(Action::Graphics(Setting::Slide(slider)), at, Vec2::new(width, ROW));
        let value = slider.value(&mut self.debug.graphics);
        if self.debug.sliding == Some(slider) {
            *value = ((self.mouse.x - at.x) / width).clamp(0.0, 1.0);
        }
        let value = *value;
        let track = at + Vec2::new(0.0, ROW / 2.0 - 2.0);
        self.block(track, Vec2::new(width, 4.0), INPUT_LINE);
        self.block(track, Vec2::new((width * value).round(), 4.0), ACCENT);
        let active = hover || self.debug.sliding == Some(slider);
        let knob = Vec2::new(at.x + (width * value).round() - 5.0, at.y + 6.0);
        self.frame(knob, Vec2::new(10.0, 14.0), if active { ACCENT } else { INPUT_LINE }, if active { TEXT } else { MUTED });
        let text = format!("{:.0}%", value * 100.0);
        let w = self.ui.font.width(&text, 12.0);
        self.label(&text, Vec2::new(self.size.x - PAD - w, self.y + 6.0), 12.0, TEXT);
        self.y += ROW + GAP;
    }

    /// A labelled row of options, one of them on.
    fn choice<const N: usize>(&mut self, label: &str, options: [(&str, Action, bool); N]) {
        self.label(label, Vec2::new(PAD, self.y + 6.0), 12.0, MUTED);
        let width = (self.inner() - LABEL - GAP * (N - 1) as f32) / N as f32;
        for (i, (text, action, on)) in options.into_iter().enumerate() {
            let at = Vec2::new(PAD + LABEL + (width + GAP) * i as f32, self.y);
            let hover = self.control(action, at, Vec2::new(width, ROW));
            let fill = if on { SELECT } else if hover { HOVER } else { BUTTON };
            self.frame(at, Vec2::new(width, ROW), if on { ACCENT } else { BUTTON }, fill);
            let w = self.ui.font.width(text, 12.0);
            self.label(text, at + Vec2::new((width - w) / 2.0, 6.0), 12.0, TEXT);
        }
        self.y += ROW + GAP;
    }

    /// Buttons sharing one row.
    fn buttons<const N: usize>(&mut self, buttons: [(&str, Action, Style); N]) {
        let width = (self.inner() - GAP * (N - 1) as f32) / N as f32;
        for (i, (label, action, style)) in buttons.into_iter().enumerate() {
            let at = Vec2::new(PAD + (width + GAP) * i as f32, self.y);
            self.button(label, action, at, width, style);
        }
        self.y += ROW + GAP;
    }

    /// A labelled input, with the button that acts on it (Enter does the same).
    fn field(&mut self, label: &str, field: Field, placeholder: &str, button: Option<(&str, Action, Style)>) {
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

    /// Inputs side by side, labels above.
    fn fields<const N: usize>(&mut self, fields: [(&str, Field); N]) {
        let width = (self.inner() - GAP * (N - 1) as f32) / N as f32;
        for (i, (label, field)) in fields.into_iter().enumerate() {
            let x = PAD + (width + GAP) * i as f32;
            self.label(label, Vec2::new(x, self.y), 11.0, MUTED);
            self.input(field, Vec2::new(x, self.y + 16.0), width, "");
        }
        self.y += 16.0 + ROW + GAP;
    }

    fn input(&mut self, field: Field, at: Vec2, width: f32, placeholder: &str) {
        let size = Vec2::new(width, ROW);
        let hover = self.control(Action::Edit(field), at, size);
        let focused = self.debug.focus == Some(field);
        let border = if focused { ACCENT } else if hover { MUTED } else { INPUT_LINE };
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
        let value_width = self.ui.font.width(&visible, 12.0);
        let caret_x = self.ui.font.width(&input.text[start..cursor], 12.0);
        if focused && self.debug.select_all && !empty {
            self.block(value_at - Vec2::new(1.0, 2.0), Vec2::new(value_width + 2.0, 17.0), SELECT);
        } else if focused {
            let x = if self.debug.select_all { 0.0 } else { caret_x };
            self.block(value_at + Vec2::new(x, -2.0), Vec2::new(1.0, 17.0), ACCENT);
        }
        self.label(&visible, value_at, 12.0, if empty { FAINT } else { TEXT });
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
        self.block(Vec2::new(0.0, y), Vec2::new(self.size.x, self.size.y - y), BG);
        let height = (17.0 * lines.len() as f32 + 18.0).min(self.size.y - y);
        let at = Vec2::new(PAD, y + ((self.size.y - y - height) / 2.0).max(0.0));
        self.frame(at, Vec2::new(self.inner(), height), LINE, HEADER);
        self.block(at, Vec2::new(3.0, height), color);
        for (i, line) in lines.iter().enumerate() {
            self.label(line, at + Vec2::new(14.0, 9.0 + 17.0 * i as f32), 12.0, TEXT);
        }
    }

    fn search_results(&mut self) {
        let Some(field) = self.debug.search_field() else {
            return;
        };
        let Some((field_at, field_size)) = self
            .debug
            .controls
            .iter()
            .find_map(|c| matches!(c.action, Action::Edit(f) if f == field).then_some((c.at, c.size)))
        else {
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
        let show_icons = field == Field::Item;
        for (row, (id, name)) in rows.iter().enumerate() {
            let at = at + Vec2::new(1.0, 1.0 + row as f32 * 28.0);
            let size = Vec2::new(width - 2.0, 28.0);
            let action = match field {
                Field::Item => Action::ItemResult(*id),
                Field::Class => Action::ClassResult(*id as u8),
                _ => Action::MonsterResult(offset + row),
            };
            let hover = self.control(action, at, size);
            if row + offset == self.debug.search.selected {
                self.block(at, size, SELECT);
            } else if hover {
                self.block(at, size, HOVER);
            }
            if show_icons {
                self.ui.icon_at(
                    self.gfx,
                    &mut self.debug.frame,
                    *id,
                    at + Vec2::new(4.0, 2.0),
                    Vec2::splat(24.0),
                    22.0,
                );
            }
            let id = if field == Field::Monster {
                format!("Lv {id}")
            } else {
                id.to_string()
            };
            let id_x = size.x - self.ui.font.width(&id, 11.0) - 8.0;
            let name_x = if show_icons { 34.0 } else { 8.0 };
            let name = self.ui.font.wrap(name, id_x - name_x - 8.0, 12.0);
            self.label(&name[0], at + Vec2::new(name_x, 7.0), 12.0, TEXT);
            self.label(&id, at + Vec2::new(id_x, 8.0), 11.0, MUTED);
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
    fn catalog_search_and_drag_do_not_spawn_on_selection_or_cancel() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.debug_action(Action::Edit(Field::Class), 0.0);
        game.debug_key(None, Some("ARCH"), false, false, false, 0.0);
        assert!(game.debug_field_key(Some(KeyCode::Enter), 0.0));
        let class = game.debug.value(Field::Class).parse::<u8>().unwrap();
        assert_eq!(game.ui.profession_name(Profession(class)), "Archer");

        game.debug_action(Action::Edit(Field::Item), 0.0);
        game.debug_key(None, Some("108800"), false, false, false, 0.0);
        assert_eq!(game.debug.update_search(&game.ui, &game.kinds), Some(Field::Item));
        assert!(game.debug.search.rows.iter().any(|(id, _)| *id == 1088001));

        let cell = game.hero.cell;
        let pos = game.world.cell_to_world(cell);
        game.debug_action(Action::ItemResult(1088001), 0.0);
        assert!(game.debug_release(None));
        assert!(game.ground.is_empty());
        game.debug_action(Action::ItemResult(1088001), 0.0);
        assert!(game.debug_release(Some(pos)));
        assert_eq!(game.ground[0].cell, cell);
        assert_eq!(
            game.ground[0].item,
            Stack {
                id: 1088001,
                amount: 1
            }
        );
        assert!(!game.debug_release(Some(pos)));

        game.debug_action(Action::Edit(Field::Monster), 0.0);
        game.debug_key(None, Some("pheas"), false, false, false, 0.0);
        assert!(game.debug_field_key(Some(KeyCode::Enter), 0.0));
        assert_eq!(game.debug.value(Field::Monster), "Pheasant");
        let count = game.monsters.len();
        game.debug_action(Action::GrabMonster, 0.0);
        assert!(game.debug_release(Some(pos)));
        assert_eq!(game.monsters.len(), count + 1);
        assert_eq!(game.monsters[count].cell, cell);
    }

    #[test]
    fn dev_commands_keep_edits_scoped_to_the_loaded_map() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let cell = game.hero.cell;
        let tile = game.world.tile(cell).unwrap();

        game.debug.set(Field::Access, 1);
        game.run_debug_action(Action::ApplyTile, 0.0).unwrap();
        assert!(!game.world.walkable(cell));
        assert!(game.run_debug_action(Action::Teleport, 0.0).is_err());
        game.debug.set(Field::Access, tile.access);
        game.run_debug_action(Action::ApplyTile, 0.0).unwrap();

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

        game.debug.set(Field::Name, "Debug Hero");
        game.debug.set(Field::Level, 3);
        game.run_debug_action(Action::ApplyHero, 0.0).unwrap();
        assert_eq!(game.hero.level, 3);
        assert_eq!(game.hero.name, "Debug Hero");

        let stack = Stack { id: 410009, amount: 1 };
        game.ui.inv.bag[0] = Some(stack);
        game.debug.set(Field::Item, stack.id);
        game.run_debug_action(Action::DropItem, 0.0).unwrap();
        assert_eq!(game.ground[0].item, stack);
        game.run_debug_action(Action::ClearBag, 0.0).unwrap();
        assert!(game.ui.inv.bag[0].is_some());
        game.run_debug_action(Action::ClearBag, 0.0).unwrap();
        assert!(game.ui.inv.bag.iter().all(Option::is_none));
        game.run_debug_action(Action::Give, 0.0).unwrap();
        assert_eq!(game.ui.inv.bag[0], Some(stack));

        game.debug.set(Field::Monster, "Pheasant");
        game.run_debug_action(Action::SpawnMonster, 0.0).unwrap();
        let picked = game.debug.picked_monster.unwrap();
        assert_eq!(game.monsters[picked].cell, cell);
        game.target = Some(picked);
        game.run_debug_action(Action::Teleport, 10.0).unwrap();
        assert!(game.target.is_none());

        game.debug.set(Field::Access, 1);
        game.run_debug_action(Action::ApplyTile, 10.0).unwrap();
        game.run_debug_action(Action::LoadMap, 10.0).unwrap();
        assert_eq!(game.world.tile(cell).unwrap().access, tile.access);
        assert!(game.debug.picked_monster.is_none());
        assert!(game.ground.is_empty());
    }

    #[test]
    fn applying_a_preset_dresses_levels_and_teaches_the_selected_class() {
        let Some(mut game) = crate::test_game() else { return };
        let archer = CLASSES.iter().position(|c| c.name == "Archer").unwrap();
        assert!(game.ui.inv.bag.iter().chain(&game.ui.inv.worn).all(Option::is_none));

        let previous = (game.hero.profession.0, game.hero.level);
        game.debug_action(Action::Class(archer), 0.0);
        game.debug_action(Action::Preset(Preset::Starter), 0.0);
        assert_eq!((game.hero.profession.0, game.hero.level), previous);
        assert!(game.ui.inv.bag.iter().chain(&game.ui.inv.worn).all(Option::is_none));
        game.debug_action(Action::ApplyPreset, 0.0);
        assert_eq!((game.hero.level, game.hero.profession.0), (1, 40));
        assert!(game.hero.skills.is_empty());
        let bow = game.ui.inv.worn(Gear::Right).unwrap();
        assert_eq!(game.ui.items[&bow].level, 1);
        assert!(game.ui.inv.arrows().is_some_and(|s| s.amount == 500));
        assert!(game.ui.inv.bag[0].is_some_and(|s| s.id / 1000 == 613));

        game.debug_action(Action::Preset(Preset::Skilled), 0.0);
        assert_eq!(game.hero.level, 1);
        game.debug_action(Action::ApplyPreset, 0.0);
        assert_eq!((game.hero.level, game.ui.inv.worn(Gear::Right)), (139, Some(bow)));
        assert!(game.hero.skills.iter().any(|s| s.id == 11620) && game.hero.skills.iter().all(|s| s.level == 0));
        // The skill row skips the XP skills (Arrow Rain, Fly).
        assert_eq!(game.ui.quick, [8001, 8000, 9000, 11620, 11660].map(Some));

        game.debug_action(Action::Preset(Preset::Maxed), 0.0);
        assert_eq!(game.ui.inv.worn(Gear::Right), Some(bow));
        game.debug_action(Action::ApplyPreset, 0.0);
        let bow = game.ui.inv.worn(Gear::Right).unwrap();
        assert_eq!((bow % 10, game.ui.items[&bow].level <= 139), (9, true));
        let rapid = game.hero.skills.iter().find(|s| s.id == 8000).unwrap();
        assert_eq!(rapid.level, game.ui.magics[&8000].ranks.len() - 1);
        assert_eq!(game.hero.hp, game.hero.stats(game.ui.worn_items()).max_hp);
    }
}
