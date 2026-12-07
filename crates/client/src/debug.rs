use anyhow::{Context, Result, bail, ensure};
use glam::{IVec2, Vec2};
use tq::item::is_arrow;
use winit::keyboard::KeyCode;

use crate::gfx::{Camera, Frame, Gfx};
use crate::hero::Profession;
use crate::monster::Monster;
use crate::ui::{GEAR, Stack, TextInput, Ui};
use crate::{Game, GroundItem, UI_SCALE, pair};

const BG: [f32; 4] = [0.067, 0.08, 0.097, 1.0];
const LINE: [f32; 4] = [0.20, 0.25, 0.30, 1.0];
const CONTROL: [f32; 4] = [0.12, 0.16, 0.20, 1.0];
const ACTIVE: [f32; 4] = [0.15, 0.27, 0.32, 1.0];
const TEXT: [f32; 4] = [0.91, 0.94, 0.97, 1.0];
const MUTED: [f32; 4] = [0.66, 0.73, 0.79, 1.0];
const ACCENT: [f32; 4] = [0.54, 0.85, 0.89, 1.0];
const ERROR: [f32; 4] = [1.0, 0.63, 0.53, 1.0];
const SEARCH_ROWS: usize = 5;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Tab {
    #[default]
    World,
    Hero,
    Spawn,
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
    Item,
    Amount,
    Monster,
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Toggle,
    Page(Tab),
    Edit(Field),
    LoadMap,
    Teleport,
    MinimapTeleport,
    Overlay(Overlay),
    Pick,
    UseHeroCell,
    ReadTile,
    ApplyTile,
    ReadHero,
    ApplyHero,
    Refill,
    ClassResult(u8),
    ItemResult(u32),
    Give,
    ClearBag,
    DropItem,
    SpawnMonster,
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

#[derive(Default)]
struct Search {
    query: Option<(Field, String)>,
    rows: Vec<(u32, String)>,
    offset: usize,
    selected: usize,
    bounds: Option<(Vec2, Vec2)>,
}

impl Search {
    fn update(&mut self, field: Field, query: &str, ui: &Ui) {
        let query = query.to_lowercase();
        if self
            .query
            .as_ref()
            .is_some_and(|(f, q)| *f == field && *q == query)
        {
            return;
        }
        let mut matches = Vec::new();
        let mut add = |id: u32, name: &str| {
            if let Some(rank) = search_rank(id, name, &query) {
                matches.push((rank, name.to_owned(), id));
            }
        };
        if field == Field::Item {
            for item in ui.items.values() {
                add(item.id, &item.name);
            }
        } else {
            for (id, name) in ui.professions() {
                add(u32::from(id), name);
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

fn search_rank(id: u32, name: &str, query: &str) -> Option<u8> {
    if query.bytes().all(|b| b.is_ascii_digit()) && !query.is_empty() {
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
    open: bool,
    tab: Tab,
    fields: [TextInput; Field::Monster as usize + 1],
    focus: Option<Field>,
    select_all: bool,
    confirm_clear_bag: bool,
    controls: Vec<Control>,
    status: Option<(String, bool)>,
    cell: IVec2,
    picked_monster: Option<usize>,
    overlays: [bool; 3],
    minimap_teleport: bool,
    dragged_item: Option<u32>,
    search: Search,
    pub picking: bool,
    pub frame: Frame,
}

impl Default for Debug {
    fn default() -> Self {
        let mut debug = Self {
            open: false,
            tab: Tab::World,
            fields: std::array::from_fn(|_| TextInput::new(48)),
            focus: None,
            select_all: false,
            confirm_clear_bag: false,
            controls: Vec::new(),
            status: None,
            cell: IVec2::ZERO,
            picked_monster: None,
            overlays: [false; 3],
            minimap_teleport: false,
            dragged_item: None,
            search: Search::default(),
            picking: false,
            frame: Frame::default(),
        };
        debug.set(Field::Amount, 1);
        debug
    }
}

impl Debug {
    pub fn width(&self, window: u32, dpi: f32) -> u32 {
        let logical = if self.open { 288.0 } else { 38.0 };
        ((logical * dpi).round() as u32).min(window / 2)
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
            let result = matches!(c.action, Action::ClassResult(_) | Action::ItemResult(_));
            (result == in_search && at.cmpge(c.at).all() && at.cmplt(c.at + c.size).all())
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
        }
    }

    fn update_search(&mut self, ui: &Ui) -> Option<Field> {
        let field @ (Field::Class | Field::Item) = self.focus? else {
            return None;
        };
        let query = if self.select_all {
            String::new()
        } else {
            self.value(field).to_owned()
        };
        self.search.update(field, &query, ui);
        Some(field)
    }

    pub(crate) fn cancel_drag(&mut self) {
        self.dragged_item = None;
    }

    fn cancel_pointer_mode(&mut self) -> bool {
        let canceled = self.picking || self.minimap_teleport || self.dragged_item.is_some();
        self.picking = false;
        self.minimap_teleport = false;
        self.dragged_item = None;
        canceled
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
                    Action::Edit(field) => Some(field),
                    _ => None,
                })
                .collect();
            if shift {
                fields.reverse();
            }
            if let Some(i) = fields.iter().position(|&f| f == field) {
                field = fields[(i + 1) % fields.len()];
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
        self.set_cell(cell, tile);
        self.picked_monster = None;
        self.cancel_pointer_mode();
    }

    fn set_cell(&mut self, cell: IVec2, tile: Option<tq::map::Cell>) {
        self.cell = cell;
        self.set(Field::Cell, format!("{},{}", cell.x, cell.y));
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
        self.debug.cancel_pointer_mode();
        self.debug.confirm_clear_bag = false;
        self.debug.controls.clear();
        self.ui.cancel_pointer();
        self.ui.blur_chat();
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
    }

    pub(crate) fn debug_pick(&mut self, pos: Vec2) {
        self.debug.picking = false;
        let monster = (self.debug.tab == Tab::Spawn)
            .then(|| self.monster_at(pos))
            .flatten();
        let cell = monster.map_or_else(|| self.world.world_to_cell(pos), |i| self.monsters[i].cell);
        if let Some(tile) = self.world.tile(cell) {
            self.debug.picked_monster = monster;
            self.debug.set_cell(cell, Some(tile));
            self.debug.status = None;
        } else {
            self.debug.status = Some(("Cell is outside this map".into(), true));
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
            Err(error) => Some((format!("{error:#}"), true)),
        };
    }

    fn run_debug_action(&mut self, action: Action, now: f64) -> Result<Option<String>> {
        let cell = || pair(self.debug.value(Field::Cell));
        match action {
            Action::Toggle => self.toggle_debug(),
            Action::Page(tab) => {
                self.debug.tab = tab;
                self.debug.cancel_pointer_mode();
            }
            Action::Edit(_) => unreachable!(),
            Action::Pick => {
                self.debug.minimap_teleport = false;
                self.debug.picking = !self.debug.picking;
            }
            Action::UseHeroCell => self
                .debug
                .set_cell(self.hero.cell, self.world.tile(self.hero.cell)),
            Action::ReadTile => {
                let cell = cell()?;
                let tile = self.world.tile(cell).context("Cell is outside this map")?;
                self.debug.set_cell(cell, Some(tile));
            }
            Action::LoadMap => {
                let map = self.debug.parse(Field::Map, "map ID")?;
                let c = if self.debug.value(Field::Cell).is_empty() {
                    None
                } else {
                    Some(cell()?)
                };
                self.change_map(map, c, now)?;
                return Ok(Some(format!("Loaded map {map}")));
            }
            Action::Teleport => return self.debug_teleport(cell()?, now),
            Action::MinimapTeleport => {
                self.debug.picking = false;
                self.debug.minimap_teleport = !self.debug.minimap_teleport;
                if self.debug.minimap_teleport {
                    self.ui.open_minimap();
                }
            }
            Action::Overlay(overlay) => {
                self.debug.overlays[overlay as usize] ^= true;
            }
            Action::ApplyTile => {
                let c = cell()?;
                ensure!(self.debug.cell == c, "Read this tile before editing it");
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
                self.debug.set(Field::Hp, stats.max_hp);
                self.debug.set(Field::Mp, stats.max_mp);
                return Ok(Some("HP and MP restored".into()));
            }
            Action::ApplyHero => {
                self.apply_debug_hero()?;
                return Ok(Some("Character updated".into()));
            }
            Action::ClassResult(id) => self.debug.set(Field::Class, id),
            Action::ItemResult(id) => {
                self.debug.set(Field::Item, id);
                self.debug.dragged_item = Some(id);
            }
            Action::Give | Action::DropItem => return self.debug_item(action),
            Action::ClearBag => {
                if !std::mem::take(&mut self.debug.confirm_clear_bag) {
                    self.debug.confirm_clear_bag = true;
                    return Ok(Some(
                        "Click Confirm clear to remove all items in the bag.".into(),
                    ));
                }
                self.ui.inv.bag.fill(None);
                return Ok(Some("Bag emptied".into()));
            }
            Action::SpawnMonster => {
                let c = cell()?;
                ensure!(self.world.walkable(c), "Choose a walkable spawn cell");
                ensure!(
                    !self.monsters.iter().any(|m| m.alive() && m.cell == c),
                    "A monster already occupies this cell"
                );
                let name = self.debug.value(Field::Monster);
                ensure!(!name.is_empty(), "Enter a monster name");
                let kind = self
                    .kinds
                    .values()
                    .find(|k| k.name.eq_ignore_ascii_case(name))
                    .context("Unknown monster name")?;
                let monster = Monster::new(&self.vfs, &self.db, &self.world, kind, c)?;
                self.debug.picked_monster = Some(self.monsters.len());
                self.monsters.push(monster);
                return Ok(Some(format!("Spawned {}", kind.name)));
            }
        }
        Ok(None)
    }

    pub(crate) fn debug_minimap_press(&mut self, now: f64) -> bool {
        if !self.debug.minimap_teleport {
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
        if result.is_ok() {
            self.debug.minimap_teleport = false;
        }
        self.debug_result(result);
        true
    }

    pub(crate) fn debug_search_key(&mut self, code: Option<KeyCode>) -> bool {
        let step = match code {
            Some(KeyCode::ArrowUp) => -1,
            Some(KeyCode::ArrowDown) => 1,
            Some(KeyCode::Enter | KeyCode::NumpadEnter) => 0,
            _ => return false,
        };
        let Some(field) = self.debug.update_search(&self.ui) else {
            return false;
        };
        if step != 0 {
            self.debug.search.select(step);
        } else if let Some(&(id, _)) = self.debug.search.rows.get(self.debug.search.selected) {
            self.debug.set(field, id);
            self.debug.blur();
        }
        true
    }

    fn debug_teleport(&mut self, cell: IVec2, now: f64) -> Result<Option<String>> {
        ensure!(self.world.walkable(cell), "Choose a walkable cell");
        self.debug_reposition(cell, now);
        self.debug.set_cell(cell, self.world.tile(cell));
        Ok(Some(format!("Teleported to {},{}", cell.x, cell.y)))
    }

    pub(crate) fn debug_release(&mut self, world_mouse: Option<Vec2>) -> bool {
        let Some(id) = self.debug.dragged_item.take() else {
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
        self.strike = None;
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
        self.hero.profession = profession;
        self.hero.level = level;
        self.hero.hp = hp;
        self.hero.mp = mp;
        self.hero.exp = exp;
        self.hero
            .clamp_vitals(&self.hero.stats(self.ui.worn_items()));
        self.read_debug_hero();
        Ok(())
    }

    fn debug_item(&mut self, action: Action) -> Result<Option<String>> {
        let query = self.debug.value(Field::Item);
        ensure!(!query.is_empty(), "Enter an item ID or name");
        let item = if let Ok(id) = query.parse::<u32>() {
            self.ui.items.get(&id).context("Unknown item ID")?
        } else {
            let mut matches = self
                .ui
                .items
                .values()
                .filter(|i| i.name.eq_ignore_ascii_case(query));
            let item = matches.next().context("Unknown item name")?;
            if matches.next().is_some() {
                bail!("Multiple items share that name. Enter an item ID.");
            }
            item
        };
        let name = item.name.clone();
        let amount: u32 = self.debug.parse(Field::Amount, "quantity")?;
        ensure!(amount > 0, "Quantity must be positive");
        let arrows = is_arrow(item.id);
        let stack = Stack {
            id: item.id,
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
                        .find(|s| s.id == item.id)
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
                let cell = pair(self.debug.value(Field::Cell))?;
                self.debug_drop(stack, cell)?;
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
        if self.debug.tab == Tab::World {
            f.diamond(
                center(self.debug.cell),
                half * 0.86,
                [0.95, 0.72, 0.24, 0.38],
            );
        }
        if (self.debug.tab == Tab::World || self.debug.dragged_item.is_some())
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
        if let Some(id) = self.debug.dragged_item
            && self.ui.mouse.x >= 0.0
        {
            self.ui.icon_at(
                gfx,
                &mut self.hud_frame,
                id,
                self.ui.mouse + Vec2::new(10.0, 8.0),
                Vec2::splat(29.0),
                29.0,
            );
        }
    }

    pub(crate) fn build_debug(
        &mut self,
        gfx: &mut Gfx,
        size: Vec2,
        dpi: f32,
        world_mouse: Option<Vec2>,
    ) {
        let inspected_monster = if self.debug.open && self.debug.tab == Tab::Spawn {
            self.debug
                .picked_monster
                .or_else(|| world_mouse.and_then(|pos| self.monster_at(pos)))
        } else {
            None
        };
        let d = &mut self.debug;
        d.frame.clear();
        d.controls.clear();
        d.search.bounds = None;
        let open = d.open;
        let tab = d.tab;
        let picking = d.picking;
        let mut p = Panel {
            ui: &self.ui,
            gfx,
            debug: d,
            size,
            dpi,
            y: 14.0,
        };
        p.block(Vec2::ZERO, size, BG);
        p.block(Vec2::new(size.x - 1.0, 0.0), Vec2::new(1.0, size.y), LINE);
        if !open || size.x < 170.0 {
            p.button(
                if open { "‹" } else { "›" },
                Action::Toggle,
                5.0,
                (size.x - 10.0).max(1.0),
                false,
            );
            p.y += 36.0;
            p.text("Dev", Vec2::new((size.x - 20.0) / 2.0, p.y), MUTED);
            return;
        }

        p.title("Developer", 16.0, TEXT);
        p.y -= 24.0;
        p.button("Hide  F12", Action::Toggle, size.x - 84.0, 70.0, false);
        p.y += 44.0;
        let width = (size.x - 36.0) / 3.0;
        for (i, (page, label)) in [
            (Tab::World, "World"),
            (Tab::Hero, "Character"),
            (Tab::Spawn, "Spawn"),
        ]
        .into_iter()
        .enumerate()
        {
            p.button(
                label,
                Action::Page(page),
                14.0 + (width + 4.0) * i as f32,
                width,
                tab == page,
            );
        }
        p.y += 42.0;
        match tab {
            Tab::World => {
                p.title("MAP & TRAVEL", 11.0, ACCENT);
                p.line(&format!(
                    "Map {}  ·  {} × {} cells",
                    self.world.id, self.world.width, self.world.height
                ));
                p.field("Map ID", Field::Map, "");
                p.field("Cell X,Y", Field::Cell, "Auto when loading a map");
                p.buttons([
                    ("Load map", Action::LoadMap),
                    ("Teleport", Action::Teleport),
                ]);
                p.buttons([("Teleport via minimap", Action::MinimapTeleport)]);
                p.buttons([
                    ("Blocked", Action::Overlay(Overlay::Blocked)),
                    ("Height", Action::Overlay(Overlay::Height)),
                    ("Depth (X+Y)", Action::Overlay(Overlay::Depth)),
                ]);
                p.y += 6.0;
                p.title("TILE INSPECTOR", 11.0, ACCENT);
                p.buttons([
                    (
                        if picking {
                            "Cancel pick"
                        } else {
                            "Pick in game"
                        },
                        Action::Pick,
                    ),
                    ("Use hero cell", Action::UseHeroCell),
                ]);
                let hover = world_mouse
                    .map(|pos| self.world.world_to_cell(pos))
                    .filter(|&c| self.world.tile(c).is_some());
                let c = hover.unwrap_or(p.debug.cell);
                if let Some(tile) = self.world.tile(c) {
                    let stacked = self.world.stacked(c);
                    p.line(&format!(
                        "{} {},{}  ·  {}  ·  Depth {}",
                        if hover.is_some() { "Hover" } else { "Cell" },
                        c.x,
                        c.y,
                        if tile.access == 0 { "Open" } else { "Blocked" },
                        c.x + c.y
                    ));
                    p.line(&format!(
                        "Surface {}  ·  Height {}  ·  Ground {}  ·  Lift {stacked}",
                        tile.surface,
                        tile.altitude,
                        i32::from(tile.altitude) - stacked
                    ));
                }
                let edit = p.debug.cell;
                let portal = self.world.portals.iter().find(|portal| portal.cell == c);
                p.line(&if let Some(portal) = portal {
                    format!(
                        "Editing {},{}  ·  Portal → {} at {},{}",
                        edit.x, edit.y, portal.dest_map, portal.dest_cell.x, portal.dest_cell.y
                    )
                } else {
                    format!(
                        "Editing {},{}  ·  Changes last until reload",
                        edit.x, edit.y
                    )
                });
                p.field("Access 0/1", Field::Access, "");
                p.field("Surface", Field::Surface, "");
                p.field("Elevation", Field::Altitude, "");
                p.buttons([
                    ("Read cell", Action::ReadTile),
                    ("Apply tile", Action::ApplyTile),
                ]);
            }
            Tab::Hero => {
                let h = &self.hero;
                let stats = h.stats(self.ui.worn_items());
                p.title("LIVE CHARACTER", 11.0, ACCENT);
                p.line(&format!(
                    "{}  ·  Lv. {}  ·  Class {}",
                    h.name, h.level, h.profession.0
                ));
                p.line(&format!(
                    "Cell {},{}  ·  HP {}/{}  ·  MP {}/{}",
                    h.cell.x, h.cell.y, h.hp, stats.max_hp, h.mp, stats.max_mp
                ));
                p.line(&format!(
                    "XP {}/{}  ·  Attack {}–{}",
                    h.exp,
                    h.next_exp(),
                    stats.min_attack,
                    stats.max_attack
                ));
                p.line(&format!(
                    "Defense {}  ·  Dodge {}",
                    stats.defense, stats.dodge
                ));
                p.line(&format!(
                    "Magic attack {}  ·  Magic defense {}",
                    stats.magic_attack, stats.magic_defense
                ));
                p.y += 14.0;
                p.title("EDIT CHARACTER", 11.0, ACCENT);
                p.field("Name", Field::Name, "");
                p.field("Class", Field::Class, "Name or ID");
                p.field("Level", Field::Level, "");
                p.field("HP", Field::Hp, "");
                p.field("MP", Field::Mp, "");
                p.field("XP", Field::Exp, "");
                p.buttons([
                    ("Read current", Action::ReadHero),
                    ("Apply", Action::ApplyHero),
                ]);
                p.buttons([("Restore HP / MP", Action::Refill)]);
            }
            Tab::Spawn => {
                p.title("ITEM", 11.0, ACCENT);
                p.field("Item", Field::Item, "Search by name or ID");
                p.field("Quantity", Field::Amount, "");
                p.buttons([
                    ("Add to bag", Action::Give),
                    ("Drop on map", Action::DropItem),
                ]);
                let free = self.ui.inv.bag.iter().filter(|s| s.is_none()).count();
                p.text(
                    &format!("Bag slots free {free}/{}", self.ui.inv.bag.len()),
                    Vec2::new(14.0, p.y + 4.0),
                    MUTED,
                );
                let confirm = p.debug.confirm_clear_bag;
                p.button(
                    if confirm {
                        "Confirm clear"
                    } else {
                        "Clear bag"
                    },
                    Action::ClearBag,
                    size.x - 116.0,
                    102.0,
                    confirm,
                );
                p.y += 31.0;
                p.y += 15.0;
                p.title("MONSTER", 11.0, ACCENT);
                p.field("Species", Field::Monster, "e.g. Pheasant");
                p.field("Cell X,Y", Field::Cell, "");
                p.buttons([
                    ("Spawn monster", Action::SpawnMonster),
                    ("Use hero cell", Action::UseHeroCell),
                ]);
                p.y += 15.0;
                p.title("MONSTER INSPECTOR", 11.0, ACCENT);
                p.buttons([(
                    if picking {
                        "Cancel pick"
                    } else {
                        "Pick in game"
                    },
                    Action::Pick,
                )]);
                if let Some(m) = inspected_monster.and_then(|i| self.monsters.get(i)) {
                    p.line(&format!(
                        "{}  ·  Lv. {}  ·  Look {}",
                        m.kind.name,
                        m.kind.level,
                        m.look()
                    ));
                    p.line(&format!(
                        "Cell {},{}  ·  HP {}/{}",
                        m.cell.x, m.cell.y, m.hp, m.kind.life
                    ));
                    p.line(&format!(
                        "Scale {}%  ·  Lift {:.0}  ·  {}",
                        m.kind.zoom,
                        m.lift,
                        if m.alive() { "Alive" } else { "Dead" }
                    ));
                } else {
                    p.line("Hover over or pick a monster.");
                }
                p.line(&format!(
                    "{} alive  ·  {} total",
                    self.monsters.iter().filter(|m| m.alive()).count(),
                    self.monsters.len()
                ));
            }
        }
        if let Some((message, true)) = p.debug.status.clone() {
            p.status(&message, ERROR);
        } else if picking {
            p.status("Click a cell or monster in the game. Esc cancels.", ACCENT);
        } else if p.debug.minimap_teleport {
            p.status("Click a destination on the minimap. Esc cancels.", ACCENT);
        } else if let Some((message, error)) = p.debug.status.clone() {
            p.status(&message, if error { ERROR } else { ACCENT });
        }
        p.search_results();
        if let Some(id) = p.debug.dragged_item
            && p.ui.mouse.x < 0.0
        {
            let at = p.ui.mouse * UI_SCALE + Vec2::new(size.x + 10.0, 8.0);
            p.ui.icon_at(p.gfx, &mut p.debug.frame, id, at, Vec2::splat(25.0), 25.0);
        }
    }
}

struct Panel<'a> {
    ui: &'a Ui,
    gfx: &'a mut Gfx,
    debug: &'a mut Debug,
    size: Vec2,
    dpi: f32,
    y: f32,
}

impl Panel<'_> {
    fn block(&mut self, at: Vec2, size: Vec2, color: [f32; 4]) {
        self.ui
            .block(self.gfx, &mut self.debug.frame, at, size, color);
    }

    fn label(&mut self, s: &str, at: Vec2, px: f32, color: [f32; 4]) {
        self.ui
            .font
            .draw(self.gfx, &mut self.debug.frame, s, at, px, color, self.dpi);
    }

    fn text(&mut self, s: &str, at: Vec2, color: [f32; 4]) {
        self.label(s, at, 12.0, color);
    }

    fn title(&mut self, title: &str, px: f32, color: [f32; 4]) {
        self.label(title, Vec2::new(14.0, self.y), px, color);
        self.y += 24.0;
    }

    fn line(&mut self, s: &str) {
        self.text(s, Vec2::new(14.0, self.y), MUTED);
        self.y += 19.0;
    }

    fn control(&mut self, action: Action, at: Vec2, width: f32, active: bool) {
        let size = Vec2::new(width, 24.0);
        self.block(at, size, if active { ACCENT } else { LINE });
        self.block(
            at + Vec2::ONE,
            size - Vec2::splat(2.0),
            if active { ACTIVE } else { CONTROL },
        );
        self.debug.controls.push(Control { action, at, size });
    }

    fn button(&mut self, label: &str, action: Action, x: f32, width: f32, active: bool) {
        let at = Vec2::new(x, self.y);
        self.control(action, at, width, active);
        let dx = ((width - self.ui.font.width(label, 12.0)) / 2.0).max(3.0);
        self.text(label, at + Vec2::new(dx, 4.0), TEXT);
    }

    fn buttons<const N: usize>(&mut self, buttons: [(&str, Action); N]) {
        let width = (self.size.x - 28.0 - 6.0 * (N - 1) as f32) / N as f32;
        for (i, (label, action)) in buttons.into_iter().enumerate() {
            let active = match action {
                Action::MinimapTeleport => self.debug.minimap_teleport,
                Action::Pick => self.debug.picking,
                Action::Overlay(overlay) => self.debug.overlays[overlay as usize],
                _ => false,
            };
            self.button(
                label,
                action,
                14.0 + (width + 6.0) * i as f32,
                width,
                active,
            );
        }
        self.y += 31.0;
    }

    fn search_results(&mut self) {
        let Some(field) = self.debug.update_search(self.ui) else {
            return;
        };
        let Some(field_at) = self
            .debug
            .controls
            .iter()
            .find_map(|c| matches!(c.action, Action::Edit(f) if f == field).then_some(c.at))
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
        let width = self.size.x - 28.0;
        let height = 24.0 * rows.len() as f32 + 26.0;
        let at = Vec2::new(14.0, (field_at.y + 25.0).min(self.size.y - height - 8.0));
        self.debug.search.bounds = Some((at, at + Vec2::new(width, height)));
        self.block(at - Vec2::ONE, Vec2::new(width + 2.0, height + 2.0), ACCENT);
        self.block(at, Vec2::new(width, height), BG);
        let show_icons = field == Field::Item;
        for (row, (id, name)) in rows.iter().enumerate() {
            let at = at + Vec2::Y * (row as f32 * 24.0);
            let action = if show_icons {
                Action::ItemResult(*id)
            } else {
                Action::ClassResult(*id as u8)
            };
            self.control(
                action,
                at,
                width,
                row + offset == self.debug.search.selected,
            );
            if show_icons {
                self.ui.icon_at(
                    self.gfx,
                    &mut self.debug.frame,
                    *id,
                    at + Vec2::X * 4.0,
                    Vec2::splat(24.0),
                    20.0,
                );
            }
            let id = id.to_string();
            let id_x = width - self.ui.font.width(&id, 11.0) - 8.0;
            let name_x = if show_icons { 33.0 } else { 8.0 };
            let name = self.ui.font.wrap(name, id_x - name_x - 8.0, 12.0);
            self.text(&name[0], at + Vec2::new(name_x, 4.0), TEXT);
            self.label(&id, at + Vec2::new(id_x, 5.0), 11.0, MUTED);
        }
        let hint = if count == 0 {
            "No matches".into()
        } else if count > SEARCH_ROWS {
            let hint = if show_icons {
                "Scroll or drag an item"
            } else {
                "Scroll for more"
            };
            format!(
                "{}–{} of {count}  ·  {hint}",
                offset + 1,
                offset + rows.len()
            )
        } else if show_icons {
            "Drag a result to the ground or an open bag slot".into()
        } else {
            "Click a class to select it".into()
        };
        self.label(&hint, at + Vec2::new(8.0, height - 19.0), 11.0, MUTED);
    }

    fn field(&mut self, label: &str, field: Field, placeholder: &str) {
        let at = Vec2::new(94.0, self.y);
        let width = self.size.x - at.x - 14.0;
        let focused = self.debug.focus == Some(field);
        self.text(label, Vec2::new(14.0, self.y + 4.0), MUTED);
        self.control(Action::Edit(field), at, width, focused);
        let input = &self.debug.fields[field as usize];
        let limit = width - 14.0;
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
        let value_at = at + Vec2::new(7.0, 4.0);
        let empty = input.text.is_empty();
        let visible = if empty { placeholder } else { &value[..end] }.to_owned();
        let value_width = self.ui.font.width(&visible, 12.0);
        let caret_x = self.ui.font.width(&input.text[start..cursor], 12.0);
        if focused && self.debug.select_all {
            self.block(
                value_at - Vec2::X,
                Vec2::new(if empty { 2.0 } else { value_width + 2.0 }, 16.0),
                [0.23, 0.42, 0.50, 1.0],
            );
        } else if focused {
            self.block(value_at + Vec2::X * caret_x, Vec2::new(1.0, 16.0), ACCENT);
        }
        self.text(&visible, value_at, if empty { MUTED } else { TEXT });
        self.y += 31.0;
    }

    fn status(&mut self, message: &str, color: [f32; 4]) {
        let lines = self.ui.font.wrap(message, self.size.x - 28.0, 12.0);
        self.y = (self.size.y - 17.0 * lines.len() as f32 - 12.0).max(self.y + 8.0);
        self.block(
            Vec2::new(14.0, self.y - 8.0),
            Vec2::new(self.size.x - 28.0, 1.0),
            LINE,
        );
        for line in lines {
            self.text(&line, Vec2::new(14.0, self.y), color);
            self.y += 17.0;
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
        game.debug_key(None, Some("ARCH"), false, false, false);
        assert!(game.debug_search_key(Some(KeyCode::Enter)));
        let class = game.debug.value(Field::Class).parse::<u8>().unwrap();
        assert_eq!(game.ui.profession_name(Profession(class)), "Archer");

        game.debug_action(Action::Edit(Field::Item), 0.0);
        game.debug_key(None, Some("108800"), false, false, false);
        assert_eq!(game.debug.update_search(&game.ui), Some(Field::Item));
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
        let collapsed_width = Debug::default().width(2560, 2.0);
        let (dock, viewport) = game.view_size((2560, 1600), 2.0);
        assert!(dock > collapsed_width);
        assert_eq!(dock + viewport.0, 2560);
        let camera = game.camera(viewport, 2.0);
        game.set_mouse(Vec2::new(dock as f32 - 1.0, 20.0), dock, 2.0);
        assert!(game.game_mouse(&camera, 2.0).is_none());
        game.set_mouse(Vec2::new(dock as f32, 20.0), dock, 2.0);
        assert_eq!(
            game.game_mouse(&camera, 2.0),
            Some(camera.origin + Vec2::Y * 10.0)
        );

        game.debug.set(Field::Name, "Debug Hero");
        game.debug.set(Field::Level, 3);
        game.run_debug_action(Action::ApplyHero, 0.0).unwrap();
        assert_eq!(game.hero.level, 3);
        assert_eq!(game.hero.name, "Debug Hero");

        let stack = game
            .ui
            .inv
            .bag
            .iter()
            .flatten()
            .find(|s| !is_arrow(s.id))
            .copied()
            .unwrap();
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
}
