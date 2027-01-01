//! The world editor: a camera free of the hero, and everything on the map there to pick, drag
//! and change, near or far. Edits show at once; the server makes them and writes `data/`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use anyhow::{Context, Result, ensure};
use glam::{IVec2, Vec2};
use tq::Vfs;
use winit::keyboard::KeyCode;

use crate::gfx::{Camera, Frame, Gfx, Levels};
use crate::gm::Action;
use crate::kit::{self, CREAM};
use crate::monster::Monster;
use crate::online::Npc;
use crate::panel::mark;
use crate::text::PX;
use crate::ui::world_rect;
use crate::world::World;
use crate::{Game, WORLD_HEIGHT};

/// Under this zoom the map is drawn as one picture and what is on it as marks.
const FAR: f32 = 0.3;
const CLOSEST: f32 = 3.0;
/// The id of the NPC in hand, not on the map yet.
const IN_HAND: u32 = u32::MAX;
/// Figures a spawn shows at most.
const CROWD: u32 = 30;
pub(crate) const BRUSHES: i32 = 10;
pub(crate) const SPREADS: i32 = 60;
pub(crate) const AMOUNTS: u32 = 100;

const NPC: [f32; 4] = [1.0, 0.85, 0.12, 1.0];
const MONSTER: [f32; 4] = [1.0, 0.36, 0.1, 1.0];
const PORTAL: [f32; 4] = [0.1, 0.72, 0.95, 1.0];
const REVIVE: [f32; 4] = [0.3, 0.9, 0.35, 1.0];
const WHITE: [f32; 4] = [1.0; 4];
const BLOCKED: [f32; 4] = [0.78, 0.05, 0.04, 0.42];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Thing {
    Npc(u32),
    Spawn(u32),
    /// The camp of this spawn, its first.
    Camp(u32),
    Portal(u32),
    Revive,
    Hero,
}

impl Thing {
    pub fn color(self) -> [f32; 4] {
        match self {
            Thing::Npc(_) => NPC,
            Thing::Spawn(_) | Thing::Camp(_) => MONSTER,
            Thing::Portal(_) => PORTAL,
            Thing::Revive => REVIVE,
            Thing::Hero => WHITE,
        }
    }
}

/// Something in hand to put on the map.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum New {
    Npc(net::NpcEdit),
    Spawn(net::SpawnArea),
    Portal(net::MapId),
    /// One monster, which doesn't come back.
    Monster(String),
    Revive,
    /// Where a portal on another map lands.
    Landing,
}

impl New {
    /// Its marks' colour, and what its name says.
    fn shown(&self) -> ([f32; 4], String) {
        match self {
            New::Npc(npc) => (NPC, npc.name.clone()),
            New::Spawn(s) => (MONSTER, spawn_name(s)),
            New::Monster(key) => (MONSTER, monster_name(key).to_owned()),
            New::Portal(to) => (PORTAL, format!("→ {}", to.get().name)),
            New::Revive => (REVIVE, "Revive".into()),
            New::Landing => (PORTAL, "Portal lands here".into()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Tool {
    #[default]
    Select,
    Block,
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layer {
    Npcs,
    Monsters,
    Portals,
    Blocked,
    Heights,
}

enum Held {
    /// The ground, from where the mouse is.
    Ground { from: Vec2, moved: bool },
    Thing {
        thing: Thing,
        from: Vec2,
        /// From the mouse's cell to the thing's.
        off: IVec2,
        to: Option<IVec2>,
    },
}

#[derive(Default)]
struct Stroke {
    last: Option<Vec2>,
    cells: HashSet<IVec2>,
}

/// A portal whose landing is being picked, and where to come back to.
struct Landing {
    id: u32,
    portal: net::PortalEdit,
    home: net::MapId,
    look: Vec2,
    zoom: f32,
}

#[derive(Default)]
pub(crate) struct Editor {
    pub on: bool,
    /// The world point in the middle of the view.
    look: Vec2,
    pub zoom: f32,
    /// Where the camera flies to.
    goal: Option<(Vec2, f32)>,
    ticked: f64,
    pub tool: Tool,
    /// Cells across.
    pub brush: i32,
    layers: [bool; 5],
    pub picked: Option<Thing>,
    hover: Option<Thing>,
    held: Option<Held>,
    pub adding: Option<New>,
    /// Where something new went, to pick it once the server has it.
    awaiting: Option<(Thing, IVec2)>,
    landing: Option<Landing>,
    stroke: Option<Stroke>,
    /// Keys that move the view, while down.
    keys: HashSet<KeyCode>,
    /// The server's list of what is on the map came.
    pub arrived: bool,
    pub cells_changed: bool,
    /// NPCs the editor put up, as it has them.
    shown: HashMap<u32, (net::NpcEdit, IVec2)>,
    pub figures: HashMap<(String, u8), Monster>,
    /// The spawns' figures in view, and where each stands.
    spots: Vec<(u32, Vec2)>,
    overview: Option<Baking>,
    /// More figures are in view than one frame may load.
    loading: bool,
    /// The view in pixels.
    pub view: Vec2,
}

impl Editor {
    pub fn new() -> Self {
        Self {
            zoom: 1.0,
            brush: 1,
            layers: [true, true, true, false, false],
            cells_changed: true,
            ..Default::default()
        }
    }

    pub fn layer(&self, layer: Layer) -> bool {
        self.layers[layer as usize]
            || (layer == Layer::Blocked && self.tool != Tool::Select)
            || match self.adding {
                Some(New::Npc(_)) => layer == Layer::Npcs,
                Some(New::Spawn(_) | New::Monster(_)) => layer == Layer::Monsters,
                Some(New::Portal(_) | New::Landing) => layer == Layer::Portals,
                _ => false,
            }
    }

    pub fn toggle_layer(&mut self, layer: Layer) {
        self.layers[layer as usize] ^= true;
    }

    fn scale(&self) -> f32 {
        self.zoom * self.view.y / WORLD_HEIGHT
    }

    pub fn far(&self) -> bool {
        self.on && self.zoom < FAR
    }

    pub fn picking_landing(&self) -> bool {
        self.landing.is_some()
    }

    /// Lets go of what the mouse holds.
    pub fn let_go(&mut self) {
        self.held = None;
        self.stroke = None;
        self.keys.clear();
    }

    /// The hero is on another map.
    pub fn enter_map(&mut self, at: Vec2) {
        self.let_go();
        (self.look, self.goal) = (at, None);
        (self.picked, self.hover, self.awaiting) = (None, None, None);
        self.adding = None;
        self.landing = None;
        self.overview = None;
        self.cells_changed = true;
        self.shown.clear();
    }

    /// The far view's picture or the figures in view are still being made.
    pub fn baking(&self) -> bool {
        self.overview.is_some() || self.loading
    }

    pub fn key_up(&mut self, key: KeyCode) {
        self.keys.remove(&key);
    }
}

/// The `k`th of a spawn's figures: where it stands and which way it looks, always the same.
fn figure_at(world: &World, s: &net::SpawnArea, k: u32) -> Option<(IVec2, u8)> {
    if s.spread == 0 {
        return Some((IVec2::from_array(s.at), s.dir));
    }
    let side = (2 * s.spread + 1) as u32;
    let mut h = k.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    for _ in 0..8 {
        h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        let off = IVec2::new((h % side) as i32, ((h >> 12) % side) as i32) - s.spread;
        let cell = IVec2::from_array(s.at) + off;
        if world.walkable(cell) {
            return Some((cell, [1, 4, 7][(h >> 24) as usize % 3]));
        }
    }
    None
}

fn monster_name(key: &str) -> &str {
    data::get().monsters.get(key).map_or(key, |m| &m.name)
}

fn spawn_name(s: &net::SpawnArea) -> String {
    format!("{} ×{}", monster_name(&s.monster), s.amount)
}

impl Game {
    pub(crate) fn editing(&self) -> bool {
        self.gm.open && self.gm.editor.on
    }

    /// Starts or stops editing the world.
    pub(crate) fn edit_world(&mut self, on: bool) {
        let e = &mut self.gm.editor;
        if e.on == on {
            return;
        }
        if on {
            (e.look, e.zoom) = (self.hero.pos, self.zoom.clamp(FAR, CLOSEST));
            e.goal = None;
            self.hero.halt();
            self.ui.cancel_pointer();
        } else {
            e.let_go();
            (e.adding, e.landing, e.hover) = (None, None, None);
            (e.tool, e.overview) = (Tool::Select, None);
            e.shown.clear();
            e.figures.clear();
            self.online.npcs.retain(|n| !n.editor);
        }
        self.gm.editor.on = on;
        self.gm.board.focus = None;
        self.gm.picker = None;
        self.tell_editing();
    }

    /// Tells the server whether the hero stands idle while its game master edits.
    pub(crate) fn tell_editing(&mut self) {
        self.send_command(net::Command::Editing(self.editing()));
    }

    pub(crate) fn editor_camera(&self, size: (u32, u32)) -> Camera {
        let scale = self.gm.editor.zoom * size.1 as f32 / WORLD_HEIGHT;
        let view = Vec2::new(size.0 as f32, size.1 as f32);
        let origin = (self.gm.editor.look * scale - view / 2.0).round() / scale;
        Camera { origin, scale }
    }

    /// The part of the view no panel covers: its middle and size, in pixels.
    fn open_view(&self) -> (Vec2, Vec2) {
        let ui = self.ui.scale;
        let lo = Vec2::new(crate::gm::OUTLINE + 8.0, crate::gm::BAR) * ui;
        let hi = self.gm.editor.view - Vec2::new(0.0, crate::gm::BAR) * ui;
        ((lo + hi) / 2.0, (hi - lo).max(Vec2::splat(64.0)))
    }

    /// The world point in the middle of the open view.
    pub(crate) fn editor_middle(&self) -> Vec2 {
        let e = &self.gm.editor;
        e.look + (self.open_view().0 - e.view / 2.0) / e.scale()
    }

    /// The zoom that shows the whole map.
    fn farthest(&self) -> f32 {
        let (_, size) = world_rect(&self.world);
        let fit = (self.open_view().1 / size).min_element() * 0.95;
        (fit * WORLD_HEIGHT / self.gm.editor.view.y.max(1.0)).min(1.0)
    }

    /// Flies so `at` is in the middle of the open view.
    fn fly(&mut self, at: Vec2, zoom: f32) {
        let off = self.open_view().0 - self.gm.editor.view / 2.0;
        let scale = zoom * self.gm.editor.view.y.max(1.0) / WORLD_HEIGHT;
        self.gm.editor.goal = Some((at - off / scale, zoom));
    }

    pub(crate) fn whole_map(&mut self) {
        let (at, size) = world_rect(&self.world);
        self.fly(at + size / 2.0, self.farthest());
    }

    /// Picks `thing` and goes to see it.
    pub(crate) fn visit(&mut self, thing: Thing) {
        self.pick(Some(thing));
        if let Some(cell) = self.cell_of(thing) {
            let zoom = self.gm.editor.zoom;
            let zoom = if zoom < 0.6 { 1.0 } else { zoom };
            self.fly(self.world.cell_to_world(cell), zoom);
        }
    }

    pub(crate) fn focus_picked(&mut self) {
        self.visit(self.gm.editor.picked.unwrap_or(Thing::Hero));
    }

    pub(crate) fn pick(&mut self, thing: Option<Thing>) {
        if self.gm.editor.picked != thing {
            self.gm.editor.picked = thing;
            self.gm.close_side_picker();
            self.gm.reveal = true;
        }
    }

    /// Zooms `by` times, keeping what is under the mouse (or the middle) there.
    pub(crate) fn editor_zoom(&mut self, by: f32, at_mouse: bool) {
        let mouse = self.ui.mouse * self.ui.scale;
        let at = if at_mouse && self.ui.mouse.x >= 0.0 {
            mouse
        } else {
            self.open_view().0
        };
        let least = self.farthest() * 0.9;
        let e = &mut self.gm.editor;
        let off = at - e.view / 2.0;
        let under = e.look + off / e.scale();
        e.zoom = (e.zoom * by).clamp(least, CLOSEST);
        e.look = under - off / e.scale();
        e.goal = None;
    }

    /// How far the zoom is between the whole map and the closest look.
    pub(crate) fn zoom_at(&self) -> f32 {
        let least = self.farthest().ln();
        (self.gm.editor.zoom.ln() - least) / (CLOSEST.ln() - least)
    }

    pub(crate) fn set_zoom_at(&mut self, at: f32) {
        let least = self.farthest().ln();
        let zoom = (least + at * (CLOSEST.ln() - least)).exp();
        self.editor_zoom(zoom / self.gm.editor.zoom, false);
    }

    /// Moves the view by `by` pixels.
    pub(crate) fn editor_pan(&mut self, by: Vec2) {
        let e = &mut self.gm.editor;
        e.look += by / e.scale();
        e.goal = None;
    }

    /// Moves the camera and keeps up with the server, once a frame.
    pub(crate) fn editor_tick(&mut self, now: f64) {
        if std::mem::take(&mut self.gm.editor.arrived) {
            self.editor_news();
        }
        let dt = ((now - self.gm.editor.ticked) as f32 / 1000.0).clamp(0.0, 0.1);
        self.gm.editor.ticked = now;
        if !self.editing() || self.gm.editor.view.y < 1.0 {
            return;
        }
        let e = &mut self.gm.editor;
        if let Some((look, zoom)) = e.goal {
            let k = 1.0 - (-12.0 * dt).exp();
            // The far end of the flight stays put on screen as the zoom changes.
            let from = e.zoom;
            e.zoom = (from.ln() + (zoom.ln() - from.ln()) * k).exp();
            e.look = e.look.lerp(look, k);
            if (e.look - look).length() * e.scale() < 0.5 && (e.zoom / zoom - 1.0).abs() < 0.002 {
                (e.look, e.zoom, e.goal) = (look, zoom, None);
            }
        }
        let mut way = Vec2::ZERO;
        for key in &e.keys {
            way += match key {
                KeyCode::KeyW | KeyCode::ArrowUp => Vec2::NEG_Y,
                KeyCode::KeyS | KeyCode::ArrowDown => Vec2::Y,
                KeyCode::KeyA | KeyCode::ArrowLeft => Vec2::NEG_X,
                _ => Vec2::X,
            };
        }
        // What is dragged to the edge pulls the view along.
        let dragging = matches!(e.held, Some(Held::Thing { to: Some(_), .. }));
        if dragging && self.ui.mouse.x >= 0.0 {
            let (p, end) = (self.ui.mouse * self.ui.scale, e.view);
            let edge = 28.0 * self.ui.scale;
            let pull = |p: f32, end: f32| {
                ((p - end + edge) / edge).clamp(0.0, 1.0) - ((edge - p) / edge).clamp(0.0, 1.0)
            };
            way += Vec2::new(pull(p.x, end.x), pull(p.y, end.y));
        }
        if way != Vec2::ZERO {
            let speed = self.gm.editor.view.y * 0.9;
            self.editor_pan(way.clamp_length_max(1.0) * speed * dt);
            self.editor_move();
        }
        // Cells go on past the ground's picture, and things stand there.
        let w = &self.world;
        let (lo, size) = world_rect(w);
        let cells = Vec2::new(64.0 * w.width as f32, 32.0 * w.height as f32);
        let look = &mut self.gm.editor.look;
        *look = look.clamp(lo.min(Vec2::ZERO), (lo + size).max(cells));
    }

    /// The server's word on what is on the map came.
    fn editor_news(&mut self) {
        if let Some(thing) = self.gm.editor.picked
            && self.cell_of(thing).is_none()
            && thing != Thing::Revive
        {
            self.gm.editor.picked = None;
        }
        let Some((kind, cell)) = self.gm.editor.awaiting else {
            return;
        };
        let o = &self.online;
        let at = cell.to_array();
        let npcs = o.edit_npcs.iter().filter(|n| n.2 == cell).map(|n| n.0);
        let spawns = o.spawns.iter().filter(|s| s.1.at == at).map(|s| s.0);
        let portals = o.edit_portals.iter().filter(|p| p.1.at == at).map(|p| p.0);
        let found = match kind {
            Thing::Npc(_) => npcs.max().map(Thing::Npc),
            Thing::Spawn(_) => spawns.max().map(Thing::Spawn),
            _ => portals.max().map(Thing::Portal),
        };
        if found.is_some() {
            self.gm.editor.awaiting = None;
            self.pick(found);
        }
    }

    /// Where `thing` is, or is dragged to; none if it's on another map.
    pub(crate) fn cell_of(&self, thing: Thing) -> Option<IVec2> {
        if let Some(Held::Thing {
            thing: held,
            to: Some(to),
            ..
        }) = self.gm.editor.held
            && held == thing
        {
            return Some(to);
        }
        let here = |(map, at): (net::MapId, net::Cell)| {
            (map == self.world.id).then_some(IVec2::from_array(at))
        };
        match thing {
            Thing::Npc(id) => self.edit_npc(id).map(|n| n.2),
            Thing::Spawn(id) => self.edit_spawn(id).map(|s| IVec2::from_array(s.at)),
            Thing::Camp(id) => self.camp_ground(id).map(|(at, _)| at),
            Thing::Portal(id) => self.edit_portal(id).map(|p| IVec2::from_array(p.at)),
            Thing::Revive => self.online.revive.and_then(here),
            Thing::Hero => Some(self.hero.cell),
        }
    }

    pub(crate) fn edit_npc(&self, id: u32) -> Option<&(u32, net::NpcEdit, IVec2)> {
        self.online.edit_npcs.iter().find(|n| n.0 == id)
    }

    pub(crate) fn edit_spawn(&self, id: u32) -> Option<&net::SpawnArea> {
        let mut spawns = self.online.spawns.iter();
        spawns.find(|s| s.0 == id).map(|s| &s.1)
    }

    /// The camps' first spawns.
    pub(crate) fn camps(&self) -> Vec<u32> {
        let mut seen = std::collections::HashSet::new();
        let camps = self.online.spawns.iter().filter(|s| !s.1.camp.is_empty());
        camps
            .filter(|s| seen.insert(&s.1.camp))
            .map(|s| s.0)
            .collect()
    }

    /// The middle of the camp of spawn `id`, and how far its rim is.
    pub(crate) fn camp_ground(&self, id: u32) -> Option<(IVec2, i32)> {
        let camp = &self.edit_spawn(id)?.camp;
        let its = self.online.spawns.iter().filter(|s| s.1.camp == *camp);
        let ends = its.map(|(_, s)| {
            let at = IVec2::from_array(s.at);
            (at - s.spread, at + s.spread)
        });
        let (min, max) = ends.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
        Some(((min + max) / 2, (max - min + 1).max_element() / 2))
    }

    pub(crate) fn edit_portal(&self, id: u32) -> Option<&net::PortalEdit> {
        let mut portals = self.online.edit_portals.iter();
        portals.find(|p| p.0 == id).map(|p| &p.1)
    }

    /// Changes an NPC here and on the server.
    pub(crate) fn change_npc(&mut self, id: u32, npc: net::NpcEdit, at: IVec2) {
        let Some(old) = self.online.edit_npcs.iter_mut().find(|n| n.0 == id) else {
            return;
        };
        if old.1 == npc && old.2 == at {
            return;
        }
        (old.1, old.2) = (npc.clone(), at);
        self.send_command(net::Command::PlaceNpc {
            id,
            npc,
            cell: at.to_array(),
        });
    }

    /// Changes a spawn here, and on the server if `send`.
    pub(crate) fn change_spawn(&mut self, id: u32, spawn: net::SpawnArea, send: bool) {
        if let Some(old) = self.online.spawns.iter_mut().find(|s| s.0 == id) {
            old.1 = spawn.clone();
        }
        if send {
            let id = Some(id);
            self.send_command(net::Command::PlaceSpawn { id, spawn });
        }
    }

    pub(crate) fn change_portal(&mut self, id: u32, portal: net::PortalEdit) {
        if let Some(old) = self.online.edit_portals.iter_mut().find(|p| p.0 == id) {
            old.1 = portal;
        }
        let id = Some(id);
        self.send_command(net::Command::PlacePortal { id, portal });
    }

    pub(crate) fn change_revive(&mut self, at: Option<(net::MapId, net::Cell)>) {
        self.online.revive = at;
        self.send_command(net::Command::SetRevive(at));
    }

    /// Puts `thing` on `cell`.
    pub(crate) fn move_thing(&mut self, thing: Thing, cell: IVec2, now: f64) -> Result<()> {
        ensure!(self.world.tile(cell).is_some(), "Outside the map");
        if matches!(thing, Thing::Revive | Thing::Hero) {
            ensure!(self.world.walkable(cell), "That cell is blocked");
        }
        let at = cell.to_array();
        match thing {
            Thing::Npc(id) => {
                let (_, npc, _) = self.edit_npc(id).cloned().context("The NPC is gone")?;
                self.change_npc(id, npc, cell);
            }
            Thing::Spawn(id) => {
                let mut spawn = self.edit_spawn(id).cloned().context("They are gone")?;
                if spawn.at != at {
                    spawn.at = at;
                    self.change_spawn(id, spawn, true);
                }
            }
            Thing::Camp(id) => {
                let (from, _) = self.camp_ground(id).context("They are gone")?;
                let camp = self.edit_spawn(id).unwrap().camp.clone();
                if cell != from {
                    let (name, by) = (camp.clone(), (cell - from).to_array());
                    self.send_command(net::Command::ChangeCamp { camp, name, by });
                }
            }
            Thing::Portal(id) => {
                let mut portal = *self.edit_portal(id).context("The portal is gone")?;
                if portal.at != at {
                    portal.at = at;
                    self.change_portal(id, portal);
                }
            }
            Thing::Revive => self.change_revive(Some((self.world.id, at))),
            Thing::Hero => self.gm_teleport(cell, now),
        }
        Ok(())
    }

    pub(crate) fn duplicate(&mut self) {
        let new = match self.gm.editor.picked {
            Some(Thing::Npc(id)) => self.edit_npc(id).map(|(_, npc, _)| {
                let (key, shop) = (String::new(), false);
                New::Npc(net::NpcEdit {
                    key,
                    shop,
                    ..npc.clone()
                })
            }),
            Some(Thing::Spawn(id)) => self.edit_spawn(id).cloned().map(New::Spawn),
            Some(Thing::Portal(id)) => self.edit_portal(id).map(|p| New::Portal(p.to)),
            _ => None,
        };
        if new.is_some() {
            self.take_up(new);
        }
    }

    /// Takes something new in hand.
    pub(crate) fn take_up(&mut self, new: Option<New>) {
        self.drop_new();
        self.gm.editor.tool = Tool::Select;
        self.gm.editor.adding = new;
    }

    fn drop_new(&mut self) {
        self.gm.editor.adding = None;
        self.online.npcs.retain(|n| n.id != IN_HAND);
    }

    pub(crate) fn delete_picked(&mut self) {
        let Some(thing) = self.gm.editor.picked else {
            return;
        };
        match thing {
            Thing::Npc(id) => {
                self.online.edit_npcs.retain(|n| n.0 != id);
                self.send_command(net::Command::RemoveNpc(id));
            }
            Thing::Spawn(id) => {
                self.online.spawns.retain(|s| s.0 != id);
                self.send_command(net::Command::RemoveSpawn(id));
            }
            // A portal's id is its place in the list, so the rest stay till the server's word.
            Thing::Portal(id) => self.send_command(net::Command::RemovePortal(id)),
            Thing::Revive => self.change_revive(None),
            Thing::Camp(_) | Thing::Hero => return,
        }
        self.pick(None);
    }

    pub(crate) fn edit_history(&mut self, redo: bool) {
        if self.gm.editor.stroke.take().is_none() {
            use net::Command::{Redo, Undo};
            self.send_command(if redo { Redo } else { Undo });
        }
    }

    /// Goes to the portal's other map to pick where it lands.
    pub(crate) fn pick_landing(&mut self, id: u32, now: f64) -> Result<()> {
        let portal = *self.edit_portal(id).context("The portal is gone")?;
        let e = &self.gm.editor;
        let landing = Landing {
            id,
            portal,
            home: self.world.id,
            look: e.look,
            zoom: e.zoom,
        };
        if portal.to != self.world.id {
            self.travel(portal.to, Some(IVec2::from_array(portal.land)), now)?;
        }
        let at = self.world.cell_to_world(IVec2::from_array(portal.land));
        self.take_up(Some(New::Landing));
        self.gm.editor.landing = Some(landing);
        self.fly(at, self.gm.editor.zoom.max(0.7));
        Ok(())
    }

    /// Comes back from picking a landing, with the portal's new one if `at`.
    fn end_landing(&mut self, at: Option<IVec2>, now: f64) -> Result<()> {
        let Some(l) = self.gm.editor.landing.take() else {
            return Ok(());
        };
        self.drop_new();
        if l.home != self.world.id {
            self.travel(l.home, None, now)?;
        }
        if let Some(at) = at {
            let land = at.to_array();
            self.change_portal(l.id, net::PortalEdit { land, ..l.portal });
        }
        let e = &mut self.gm.editor;
        (e.look, e.zoom, e.goal) = (l.look, l.zoom, None);
        e.picked = Some(Thing::Portal(l.id));
        Ok(())
    }

    /// Puts what the mouse drags back where it was; whether it held anything.
    pub(crate) fn put_back(&mut self) -> bool {
        let e = &mut self.gm.editor;
        let stroke = e.stroke.take().is_some();
        let Some(held) = e.held.take() else {
            return stroke;
        };
        if let Held::Thing { thing, .. } = held {
            self.stand(thing);
        }
        true
    }

    /// Stands an NPC where its record has it, or where it is dragged to.
    fn stand(&mut self, thing: Thing) {
        if let Thing::Npc(id) = thing
            && let Some(cell) = self.cell_of(thing)
            && let Some(npc) = self.online.npcs.iter_mut().find(|n| n.id == id)
        {
            npc.put(&self.world, cell);
        }
    }

    /// Lets go of what is in hand, else of the tool, else of what is picked, else plays on.
    pub(crate) fn editor_escape(&mut self, now: f64) {
        if self.put_back() {
            return;
        }
        let e = &mut self.gm.editor;
        if e.landing.is_some() {
            let result = self.end_landing(None, now);
            self.gm.report(result);
        } else if e.adding.is_some() {
            self.drop_new();
        } else if e.tool != Tool::Select {
            e.tool = Tool::Select;
        } else if e.picked.is_some() {
            self.pick(None);
        } else {
            self.gm_action(Action::EditWorld(false), now);
        }
    }

    /// A key for the editor; it has them all while it's open.
    pub(crate) fn editor_key(&mut self, key: KeyCode, select: bool, shift: bool, now: f64) {
        match key {
            KeyCode::KeyD if select => self.duplicate(),
            _ if select => {}
            KeyCode::Escape => self.editor_escape(now),
            KeyCode::Enter | KeyCode::NumpadEnter => self.gm_action(Action::PlayHere, now),
            KeyCode::KeyV => self.gm.editor.tool = Tool::Select,
            KeyCode::KeyB | KeyCode::KeyO => {
                self.take_up(None);
                let block = key == KeyCode::KeyB;
                self.gm.editor.tool = if block { Tool::Block } else { Tool::Open };
            }
            KeyCode::BracketLeft | KeyCode::BracketRight => {
                let by = if key == KeyCode::BracketLeft { -1 } else { 1 };
                let brush = &mut self.gm.editor.brush;
                *brush = (*brush + by).clamp(1, BRUSHES);
            }
            KeyCode::Delete | KeyCode::Backspace => self.delete_picked(),
            KeyCode::Home | KeyCode::KeyM => self.whole_map(),
            KeyCode::KeyF => self.focus_picked(),
            KeyCode::Equal | KeyCode::NumpadAdd => self.editor_zoom(1.25, false),
            KeyCode::Minus | KeyCode::NumpadSubtract => self.editor_zoom(0.8, false),
            KeyCode::Comma => self.turn(-1),
            KeyCode::Period => self.turn(1),
            KeyCode::KeyW
            | KeyCode::KeyA
            | KeyCode::KeyS
            | KeyCode::ArrowUp
            | KeyCode::ArrowDown
            | KeyCode::ArrowLeft
            | KeyCode::ArrowRight
            | KeyCode::KeyD => {
                if shift && let Some(thing) = self.gm.editor.picked {
                    // One cell along the way the key points on screen.
                    let step = match key {
                        KeyCode::KeyW | KeyCode::ArrowUp => IVec2::new(-1, -1),
                        KeyCode::KeyS | KeyCode::ArrowDown => IVec2::new(1, 1),
                        KeyCode::KeyA | KeyCode::ArrowLeft => IVec2::new(-1, 1),
                        _ => IVec2::new(1, -1),
                    };
                    if let Some(cell) = self.cell_of(thing) {
                        let result = self.move_thing(thing, cell + step, now);
                        self.gm.report(result);
                    }
                } else {
                    self.gm.editor.keys.insert(key);
                }
            }
            _ => {}
        }
    }

    /// Turns the picked NPC, or guard at its post.
    pub(crate) fn turn(&mut self, by: i32) {
        let turned = |dir: u8| (i32::from(dir) + by).rem_euclid(8) as u8;
        if let Some(New::Npc(npc)) = &mut self.gm.editor.adding {
            npc.dir = turned(npc.dir);
            return;
        }
        match self.gm.editor.picked {
            Some(Thing::Npc(id)) => {
                if let Some((_, mut npc, at)) = self.edit_npc(id).cloned() {
                    npc.dir = turned(npc.dir);
                    self.change_npc(id, npc, at);
                }
            }
            Some(Thing::Spawn(id)) => {
                if let Some(mut s) = self.edit_spawn(id).cloned() {
                    s.dir = turned(s.dir);
                    self.change_spawn(id, s, true);
                }
            }
            _ => {}
        }
    }

    fn world_mouse(&self) -> Option<Vec2> {
        let e = &self.gm.editor;
        (self.ui.mouse.x >= 0.0).then(|| {
            let size = (e.view.x as u32, e.view.y as u32);
            let camera = self.camera(size);
            camera.origin + self.ui.mouse * self.ui.scale / camera.scale
        })
    }

    /// What is under the mouse: figures up close, marks from afar.
    fn thing_at(&self, p: Vec2) -> Option<Thing> {
        let e = &self.gm.editor;
        let reach = 11.0 * self.ui.scale / e.scale();
        if !e.far() {
            if e.layer(Layer::Npcs) {
                let on = |n: &Npc| n.id != IN_HAND && self.edit_npc(n.id).is_some() && n.covers(p);
                let npc = crate::online::nearest_at(&self.online.npcs, p, on, |n| n.pos);
                if let Some(i) = npc {
                    return Some(Thing::Npc(self.online.npcs[i].id));
                }
            }
            let hero = p - self.hero.pos;
            if hero.x.abs() < 22.0 && (-110.0..8.0).contains(&hero.y) {
                return Some(Thing::Hero);
            }
        }
        let wide = reach.max(if e.far() { 0.0 } else { 30.0 });
        let mut found: Option<(f32, Thing)> = None;
        let mut try_one = |thing: Thing, reach: f32| {
            let cell = self.cell_of(thing);
            let far = cell.map(|c| (self.world.cell_to_world(c) - p).length());
            if let Some(d) = far.filter(|&d| d < found.map_or(reach, |f| f.0.min(reach))) {
                found = Some((d, thing));
            }
        };
        if e.layer(Layer::Portals) {
            try_one(Thing::Revive, wide);
            for (id, _) in &self.online.edit_portals {
                try_one(Thing::Portal(*id), wide);
            }
        }
        if e.far() {
            try_one(Thing::Hero, reach);
            if e.layer(Layer::Npcs) {
                for (id, ..) in &self.online.edit_npcs {
                    try_one(Thing::Npc(*id), reach);
                }
            }
        }
        if e.layer(Layer::Monsters) {
            for (id, _) in &self.online.spawns {
                try_one(Thing::Spawn(*id), wide);
            }
            for id in self.camps() {
                try_one(Thing::Camp(id), wide);
            }
        }
        found.map(|f| f.1).or_else(|| {
            let hit = |at: Vec2| (p.x - at.x).abs() < 20.0 && (-60.0..10.0).contains(&(p.y - at.y));
            let mut spots = e.spots.iter().filter(|s| !e.far() && hit(s.1));
            spots.find(|s| s.0 != IN_HAND).map(|s| Thing::Spawn(s.0))
        })
    }

    /// A press on the map.
    pub(crate) fn editor_press(&mut self, more: bool, now: f64) {
        let Some(p) = self.world_mouse() else { return };
        let cell = self.world.world_to_cell(p);
        if self.gm.editor.tool != Tool::Select {
            self.gm.editor.stroke = Some(Stroke::default());
            self.paint_to(Some(p));
            return;
        }
        if self.gm.editor.adding.is_some() {
            let result = self.put_down(cell, more, now);
            self.gm.report(result);
            return;
        }
        let from = self.ui.mouse;
        let thing = self.thing_at(p);
        self.gm.editor.held = Some(match thing {
            Some(thing) => {
                let off = self.cell_of(thing).unwrap_or(cell) - cell;
                self.pick(Some(thing));
                let to = None;
                Held::Thing {
                    thing,
                    from,
                    off,
                    to,
                }
            }
            None => Held::Ground { from, moved: false },
        });
    }

    /// Starts moving the view with another button.
    pub(crate) fn editor_grab(&mut self) {
        let (from, moved) = (self.ui.mouse, true);
        self.gm.editor.held = Some(Held::Ground { from, moved });
    }

    /// Puts what is in hand on `cell`, keeping it in hand for `more`.
    pub(crate) fn put_down(&mut self, cell: IVec2, more: bool, now: f64) -> Result<()> {
        let Some(new) = self.gm.editor.adding.clone() else {
            return Ok(());
        };
        ensure!(self.world.tile(cell).is_some(), "Outside the map");
        if matches!(new, New::Monster(_) | New::Revive | New::Landing) {
            ensure!(self.world.walkable(cell), "That cell is blocked");
        }
        let at = cell.to_array();
        let mut kind = None;
        match new {
            New::Npc(npc) => {
                kind = Some(Thing::Npc(0));
                self.send_command(net::Command::AddNpc { npc, cell: at });
            }
            New::Spawn(spawn) => {
                kind = Some(Thing::Spawn(0));
                let spawn = net::SpawnArea { at, ..spawn };
                self.send_command(net::Command::PlaceSpawn { id: None, spawn });
            }
            New::Portal(to) => {
                kind = Some(Thing::Portal(0));
                // On its own map it lands beside itself till told where.
                let land = match to.get().revive {
                    Some(r) if r.map == to => r.at,
                    _ if to == self.world.id => self.world.nearest_walkable(cell).to_array(),
                    _ => World::load(&self.vfs, to)?
                        .entry_cell()
                        .context("That map has no open cell")?
                        .to_array(),
                };
                let portal = net::PortalEdit { at, to, land };
                self.send_command(net::Command::PlacePortal { id: None, portal });
            }
            New::Monster(monster) => {
                self.send_command(net::Command::SpawnMonster { monster, cell: at });
                return Ok(());
            }
            New::Revive => self.change_revive(Some((self.world.id, at))),
            New::Landing => return self.end_landing(Some(cell), now),
        }
        if let Some(kind) = kind {
            self.gm.editor.awaiting = Some((kind, cell));
        }
        if !more {
            self.drop_new();
            self.gm.picker = None;
        }
        Ok(())
    }

    /// The mouse moved.
    pub(crate) fn editor_move(&mut self) {
        let p = self.world_mouse();
        if self.gm.editor.stroke.is_some() {
            self.paint_to(p);
            return;
        }
        let mouse = self.ui.mouse;
        let cell = p.map(|p| self.world.world_to_cell(p));
        let free = !self.gm.board.over(mouse);
        let scale = self.ui.scale;
        match &mut self.gm.editor.held {
            Some(Held::Ground { from, moved }) if mouse.x >= 0.0 => {
                let by = *from - mouse;
                if *moved || by.length() > 4.0 {
                    (*from, *moved) = (mouse, true);
                    self.editor_pan(by * scale);
                }
            }
            Some(Held::Thing {
                from,
                off,
                to,
                thing,
            }) => {
                if let Some(cell) = cell
                    && (to.is_some() || (*from - mouse).length() > 4.0)
                {
                    *to = Some(cell + *off);
                    let thing = *thing;
                    self.stand(thing);
                }
            }
            _ => {
                self.gm.editor.hover = p
                    .filter(|_| free && self.gm.editor.adding.is_none())
                    .filter(|_| self.gm.editor.tool == Tool::Select)
                    .and_then(|p| self.thing_at(p));
            }
        }
    }

    pub(crate) fn editor_release(&mut self, now: f64) {
        if let Some(stroke) = self.gm.editor.stroke.take() {
            self.send_stroke(stroke.cells);
            return;
        }
        match self.gm.editor.held.take() {
            Some(Held::Ground { moved: false, .. }) => self.pick(None),
            Some(Held::Thing {
                thing,
                to: Some(to),
                ..
            }) => {
                let to = match thing {
                    Thing::Hero | Thing::Revive => self.world.nearest_walkable(to),
                    _ => to,
                };
                let result = self.move_thing(thing, to, now);
                self.gm.report(result);
                // It goes back if it can't be there.
                self.stand(thing);
            }
            _ => {}
        }
    }

    fn send_stroke(&mut self, cells: HashSet<IVec2>) {
        let blocked = self.gm.editor.tool == Tool::Block;
        let mut cells = Vec::from_iter(cells);
        cells.retain(|&c| self.world.walkable(c) == blocked);
        if !cells.is_empty() {
            let cells = cells.into_iter().map(|c| c.to_array()).collect();
            let map = self.world.id;
            self.send_command(net::Command::SetBlocked {
                map,
                cells,
                blocked,
            });
        }
    }

    /// The cells the brush covers round `at`.
    fn brushed(&self, at: IVec2) -> impl Iterator<Item = IVec2> + use<> {
        let n = self.gm.editor.brush;
        let lo = at - (n - 1) / 2;
        (0..n * n).map(move |i| lo + IVec2::new(i % n, i / n))
    }

    fn paint_to(&mut self, mouse: Option<Vec2>) {
        let world = &self.world;
        let mouse = mouse.filter(|&p| {
            !self.gm.board.over(self.ui.mouse) && world.tile(world.world_to_cell(p)).is_some()
        });
        let Some(mut stroke) = self.gm.editor.stroke.take() else {
            return;
        };
        let last = std::mem::replace(&mut stroke.last, mouse);
        if let Some(to) = mouse {
            let mut way = vec![world.world_to_cell(to)];
            if let Some(from) = last {
                world.trace(from, to, |_, next, _| {
                    way.push(next);
                    true
                });
            }
            for at in way {
                let on_map = self.brushed(at).filter(|&c| world.tile(c).is_some());
                stroke.cells.extend(on_map);
            }
        }
        // The server takes so many at once; a longer stroke goes in parts.
        if stroke.cells.len() > net::MAX_STROKE - (BRUSHES * BRUSHES) as usize {
            self.send_stroke(std::mem::take(&mut stroke.cells));
        }
        self.gm.editor.stroke = Some(stroke);
    }

    /// Puts up the NPCs in view that the hero is too far from for the server to show.
    fn show_npcs(&mut self, min: Vec2, max: Vec2) {
        let e = &mut self.gm.editor;
        let o = &mut self.online;
        let dragged = match e.held {
            Some(Held::Thing {
                thing: Thing::Npc(id),
                to: Some(_),
                ..
            }) => Some(id),
            _ => None,
        };
        o.npcs.retain(|n| {
            !n.editor || n.id == IN_HAND || o.edit_npcs.iter().any(|(id, ..)| *id == n.id)
        });
        let mut wanted = Vec::new();
        if let (Some(New::Npc(npc)), true) = (&e.adding, self.ui.mouse.x >= 0.0) {
            let p = min + self.ui.mouse * self.ui.scale / e.scale();
            let cell = self.world.world_to_cell(p);
            if let Some(n) = o.npcs.iter_mut().find(|n| n.id == IN_HAND) {
                n.put(&self.world, cell);
            }
            wanted.push((IN_HAND, npc.clone(), cell));
        }
        wanted.extend(o.edit_npcs.iter().cloned());
        let mut loads = 0;
        for (id, npc, cell) in wanted {
            let at = self.world.cell_to_world(cell);
            let up = o.npcs.iter().position(|n| n.id == id);
            let same = match e.shown.get(&id) {
                Some((was, at)) => *was == npc && (*at == cell || id == IN_HAND),
                None => true,
            };
            let seen = at.cmpge(min - 200.0).all() && at.cmple(max + 200.0).all();
            if (up.is_some() && same) || !seen || dragged == Some(id) {
                continue;
            }
            if loads == 2 {
                e.loading = true;
                break;
            }
            loads += 1;
            let (name, look, dir) = (npc.name.clone(), npc.look, npc.dir);
            let new = Npc::load(&self.db, &self.world, id, name, look, dir, cell);
            e.shown.insert(id, (npc, cell));
            if let Some(mut new) = new {
                new.editor = up.is_none_or(|i| o.npcs[i].editor);
                if let Some(i) = up {
                    o.npcs.remove(i);
                }
                o.npcs.push(new);
            }
        }
    }

    /// The figures in view of the spawns, and of what is in hand: which each is, and its cell.
    pub(crate) fn editor_figures(&mut self, camera: &Camera) -> Vec<((String, u8), IVec2)> {
        let e = &mut self.gm.editor;
        let (min, max) = (camera.origin, camera.origin + e.view / camera.scale);
        e.spots.clear();
        e.loading = false;
        if !self.gm.open {
            return Vec::new();
        }
        if self.editing() {
            self.show_npcs(min, max);
        }
        let mut spawns = Vec::new();
        if self.editing() && self.gm.editor.layer(Layer::Monsters) {
            for (id, s) in &self.online.spawns {
                let at = self.cell_of(Thing::Spawn(*id));
                let at = at.map_or(s.at, |c| c.to_array());
                spawns.push((*id, net::SpawnArea { at, ..s.clone() }));
            }
        }
        if let Some(p) = self.world_mouse() {
            let at = self.world.world_to_cell(p).to_array();
            match &self.gm.editor.adding {
                Some(New::Spawn(s)) => {
                    spawns.push((IN_HAND, net::SpawnArea { at, ..s.clone() }));
                }
                Some(New::Monster(monster)) => {
                    let one = net::SpawnArea {
                        monster: monster.clone(),
                        at,
                        dir: 0,
                        spread: 0,
                        amount: 1,
                        respawn_secs: 1,
                        camp: String::new(),
                    };
                    spawns.push((IN_HAND, one));
                }
                _ => {}
            }
        }
        let e = &mut self.gm.editor;
        let mut out = Vec::new();
        let mut loads = 0;
        for (id, s) in spawns {
            let reach = Vec2::new(64.0, 32.0) * (s.spread + 2) as f32;
            let at = self.world.cell_to_world(IVec2::from_array(s.at));
            if (at + reach).cmplt(min).any() || (at - reach).cmpgt(max).any() {
                continue;
            }
            for k in 0..s.amount.min(CROWD) {
                let Some((cell, dir)) = figure_at(&self.world, &s, k) else {
                    continue;
                };
                let pos = self.world.cell_to_world(cell);
                let kind = (s.monster.clone(), dir);
                if !e.figures.contains_key(&kind) {
                    let Some(m) = data::get().monsters.get(&s.monster) else {
                        continue;
                    };
                    if loads == 2 {
                        e.loading = true;
                        continue;
                    }
                    loads += 1;
                    let Ok(mut m) = Monster::new(&self.vfs, &self.db, &self.world, m, cell) else {
                        continue;
                    };
                    let (hp, facing) = (m.hp, f32::from(dir) * 45.0);
                    m.appear(&self.world, cell, cell, hp, facing, 0.0);
                    e.figures.insert(kind.clone(), m);
                }
                let pos = pos - Vec2::Y * self.world.stacked(cell) as f32;
                e.spots.push((id, pos));
                out.push((kind, cell));
            }
        }
        out
    }

    /// The map from afar, as one picture.
    pub(crate) fn draw_overview(&mut self, gfx: &mut Gfx, camera: &Camera) {
        let e = &mut self.gm.editor;
        let key = format!("overview {}", self.world.id);
        if e.overview.is_none() && !gfx.has(&key) {
            gfx.remove(&self.gm.overview_key);
            self.gm.overview_key.clone_from(&key);
            e.overview = Some(bake(self.vfs.clone(), &self.world));
        }
        let made = e.overview.as_ref().and_then(|rx| rx.try_recv().ok());
        #[cfg(target_arch = "wasm32")]
        let made = made.and_then(|help| Some(Levels::rgba(&help.picture()?)));
        if let Some(levels) = made {
            gfx.upload_levels(&key, &levels);
            e.overview = None;
        }
        let (at, size) = world_rect(&self.world);
        let f = &mut self.frame;
        f.clear();
        f.depth_origin = crate::gfx::ground_depth(camera.origin, 0.0);
        let key = if gfx.has(&key) { &key } else { "minimap" };
        f.quad(key, at, size, kit::WHOLE, WHITE);
        f.end_ground();
    }

    /// What the editor draws over the map, under its panels.
    pub(crate) fn draw_editor(&mut self, gfx: &mut Gfx, camera: &Camera, screen: Vec2, dpi: f32) {
        let zoom = camera.scale / self.ui.scale;
        let far = self.gm.editor.far();
        let placing = self.gm.open && self.gm.editor.adding.is_some();
        if !self.editing() && !placing {
            return;
        }
        let free = !self.ui.over_ui() && !self.gm.board.over(self.ui.mouse);
        let mouse = self.world_mouse().filter(|_| free);
        let mouse = mouse.map(|p| self.world.world_to_cell(p));
        let half = Vec2::new(32.0, 16.0) * zoom;
        if self.editing() && self.gm.editor.layer(Layer::Blocked) {
            self.draw_blocked(gfx, camera, screen, half, far);
        }
        let to_screen = |p: Vec2| crate::world_to_ui(p, camera, dpi);
        let center = |c| to_screen(self.world.cell_to_world(c));
        let on_screen = |at: Vec2, r: Vec2| at.cmpge(-r).all() && at.cmple(screen + r).all();
        let e = &self.gm.editor;
        // Marks first, then their names in the room left.
        let mut names: Vec<(u8, Vec2, String, [f32; 4])> = Vec::new();
        let mut f = std::mem::take(&mut self.ui_frame);
        if self.editing() && e.layer(Layer::Heights) && !far && zoom > 0.45 {
            let stride = if zoom < 0.9 { 2 } else { 1 };
            for c in cells_in(&self.world, camera.origin, screen / zoom) {
                let at = center(c);
                if c.x % stride == 0 && c.y % stride == 0 && on_screen(at, half) {
                    let height = self.world.tile(c).unwrap().altitude.to_string();
                    let at = at - Vec2::Y * 7.0;
                    tag(gfx, &mut f, &self.ui, &height, at, CREAM, dpi);
                }
            }
        }
        let area = |f: &mut Frame, at: Vec2, spread: i32, strong: bool| {
            let size = half * (2 * spread + 1) as f32;
            let k = if strong { 1.0 } else { 0.55 };
            let fill = if far { 0.16 } else { 0.07 };
            f.diamond(at, size, tint(MONSTER, fill * k));
            outline(f, at, size, 1.5, tint(MONSTER, 0.9 * k));
        };
        let ring = |f: &mut Frame, at: Vec2, color: [f32; 4], strong: bool| {
            f.diamond(at, half, tint(color, if strong { 0.55 } else { 0.28 }));
            outline(f, at, half, 1.5, tint(color, 1.0));
        };
        if self.editing() {
            let mut things: Vec<(Thing, String)> = Vec::new();
            if e.layer(Layer::Monsters) {
                for (id, s) in &self.online.spawns {
                    things.push((Thing::Spawn(*id), spawn_name(s)));
                }
                for id in self.camps() {
                    let camp = self.edit_spawn(id).unwrap().camp.clone();
                    things.push((Thing::Camp(id), camp));
                }
            }
            if e.layer(Layer::Npcs) {
                for (id, npc, at) in &self.online.edit_npcs {
                    let stall = crate::gm::stall(self.world.id, at.to_array());
                    things.push((Thing::Npc(*id), stall.unwrap_or_else(|| npc.name.clone())));
                }
            }
            if e.layer(Layer::Portals) {
                for (id, p) in &self.online.edit_portals {
                    things.push((Thing::Portal(*id), format!("→ {}", p.to.get().name)));
                }
                things.push((Thing::Revive, "Revive".into()));
            }
            things.push((Thing::Hero, self.hero.name.clone()));
            for (thing, name) in things {
                let Some(at) = self.cell_of(thing).map(center) else {
                    continue;
                };
                let strong = e.picked == Some(thing) || e.hover == Some(thing);
                let (color, dot) = (thing.color(), if strong { 7.0 } else { 5.0 });
                let mut reach = half + 40.0;
                if let Thing::Spawn(id) = thing {
                    let spread = self.edit_spawn(id).map_or(0, |s| s.spread);
                    reach += half * (2 * spread) as f32;
                    if on_screen(at, reach) {
                        area(&mut f, at, spread, strong);
                    }
                }
                if let Thing::Camp(id) = thing {
                    let rim = self.camp_ground(id).map_or(0, |(_, rim)| rim);
                    let size = half * (2 * rim + 1) as f32;
                    reach += size;
                    let k = if strong { 1.0 } else { 0.7 };
                    outline(&mut f, at, size, 2.5, tint(CREAM, k));
                }
                if !on_screen(at, reach) {
                    continue;
                }
                let mut under = at + Vec2::Y * (half.y + 3.0);
                if far {
                    under = at + Vec2::Y * 8.0;
                    match &self.ui.hero_icon {
                        Some(icon) if thing == Thing::Hero => {
                            if let Some(size) = gfx.texture_size(icon) {
                                f.sprite(icon, f.snap_point(at - size / 2.0), size);
                            }
                        }
                        _ => mark(&mut f, at, dot, color),
                    }
                } else {
                    match thing {
                        Thing::Npc(_) | Thing::Hero if !strong => {}
                        Thing::Spawn(_) => mark(&mut f, at, dot, color),
                        _ => ring(&mut f, at, color, strong),
                    }
                }
                if thing == Thing::Hero && !strong {
                    continue;
                }
                let rank = match thing {
                    _ if strong => 0,
                    Thing::Revive | Thing::Camp(_) => 1,
                    Thing::Portal(_) => 2,
                    Thing::Npc(_) => 3,
                    _ => 4,
                };
                let color = if strong { CREAM } else { light(color) };
                names.push((rank, under, name, color));
            }
        }
        if let (Some(new), Some(cell)) = (&e.adding, mouse) {
            let at = center(cell);
            let (color, name) = new.shown();
            match new {
                New::Spawn(s) => area(&mut f, at, s.spread, true),
                _ => ring(&mut f, at, color, true),
            }
            if far {
                mark(&mut f, at, 7.0, color);
            }
            names.push((0, at + Vec2::Y * (half.y.max(8.0) + 3.0), name, CREAM));
        }
        if let (true, Some(cell)) = (self.editing() && e.tool != Tool::Select, mouse) {
            let n = e.brush as f32;
            let middle = cell.as_vec2() + (n - 1.0) / 2.0 - ((e.brush - 1) / 2) as f32;
            let at = to_screen(self.world.cell_to_world(IVec2::ZERO) + rules::geo::screen(middle));
            let block = e.tool == Tool::Block;
            let color = if block { MONSTER } else { REVIVE };
            outline(&mut f, at, (half * n).max(Vec2::new(8.0, 4.0)), 2.0, color);
        }
        names.sort_by_key(|n| n.0);
        let mut taken: Vec<(Vec2, Vec2)> = Vec::new();
        for (rank, at, name, color) in names {
            let size = Vec2::new(self.ui.font.width(&name, PX) + 4.0, 15.0);
            let lo = at - Vec2::X * size.x / 2.0;
            let clear =
                |&(a, s): &(Vec2, Vec2)| (lo + size).cmple(a).any() || (a + s).cmple(lo).any();
            if rank == 0 || taken.iter().all(clear) {
                taken.push((lo, size));
                tag(gfx, &mut f, &self.ui, &name, at, color, dpi);
            }
        }
        self.ui_frame = f;
    }

    fn draw_blocked(
        &mut self,
        gfx: &mut Gfx,
        camera: &Camera,
        screen: Vec2,
        half: Vec2,
        far: bool,
    ) {
        let w = &self.world;
        let zoom = camera.scale / self.ui.scale;
        let center = |c| (w.cell_to_world(c) - camera.origin) * zoom;
        let f = &mut self.ui_frame;
        let e = &mut self.gm.editor;
        if far {
            if std::mem::take(&mut e.cells_changed) || !gfx.has("blocked") {
                let cells = (0..w.width * w.height).flat_map(|i| {
                    let open = w.walkable(IVec2::new(i % w.width, i / w.width));
                    [255, 255, 255, if open { 0 } else { 255 }]
                });
                let img = tq::tex::Rgba {
                    width: w.width as u32,
                    height: w.height as u32,
                    pixels: cells.collect(),
                };
                gfx.upload("blocked", &img);
            }
            let end = IVec2::new(w.width - 1, w.height - 1);
            let corners = [
                center(IVec2::ZERO) - Vec2::Y * half.y,
                center(IVec2::new(end.x, 0)) + Vec2::X * half.x,
                center(end) + Vec2::Y * half.y,
                center(IVec2::new(0, end.y)) - Vec2::X * half.x,
            ];
            f.quad_points("blocked", corners, kit::WHOLE, BLOCKED);
        } else {
            for c in cells_in(w, camera.origin, screen / zoom) {
                let at = center(c);
                let stroked = e.stroke.as_ref().is_some_and(|s| s.cells.contains(&c));
                if !stroked
                    && !w.walkable(c)
                    && at.cmpge(-half).all()
                    && at.cmple(screen + half).all()
                {
                    f.diamond(at, half * 0.95, BLOCKED);
                }
            }
        }
        if let Some(stroke) = &e.stroke {
            let color = if e.tool == Tool::Block {
                [0.95, 0.1, 0.05, 0.6]
            } else {
                [0.25, 0.9, 0.35, 0.45]
            };
            for &c in &stroke.cells {
                f.diamond(center(c), half, color);
            }
        }
    }

    /// The cell and what is in it, for the bar along the bottom.
    pub(crate) fn cell_line(&self) -> Option<String> {
        let covered = self.gm.board.over(self.ui.mouse);
        let p = self.world_mouse().filter(|_| !covered)?;
        let cell = self.world.world_to_cell(p);
        let tile = self.world.tile(cell)?;
        let state = if tile.access == 0 { "open" } else { "blocked" };
        let (x, y, height) = (cell.x, cell.y, tile.altitude);
        Some(format!("{x}, {y}   {state}   height {height}"))
    }

    /// Where the mouse shows a hand.
    pub(crate) fn editor_over(&self) -> bool {
        self.gm.editor.hover.is_some()
    }
}

/// The cells a view of `size` from `origin` may show.
fn cells_in(w: &World, origin: Vec2, size: Vec2) -> impl Iterator<Item = IVec2> + use<> {
    let corners =
        [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE].map(|p| w.world_to_cell(origin + size * p));
    let min = (corners.into_iter().reduce(IVec2::min).unwrap() - 1).max(IVec2::ZERO);
    let max = (corners.into_iter().reduce(IVec2::max).unwrap() + 1)
        .min(IVec2::new(w.width - 1, w.height - 1));
    (min.y..=max.y).flat_map(move |y| (min.x..=max.x).map(move |x| IVec2::new(x, y)))
}

fn tint(c: [f32; 4], alpha: f32) -> [f32; 4] {
    [c[0], c[1], c[2], alpha]
}

/// A mark's colour as its name's.
fn light(c: [f32; 4]) -> [f32; 4] {
    let up = |v: f32| v + (1.0 - v) * 0.45;
    [up(c[0]), up(c[1]), up(c[2]), 1.0]
}

/// A name centred under `at`, on a dim strip.
fn tag(
    gfx: &mut Gfx,
    f: &mut Frame,
    ui: &crate::ui::Ui,
    s: &str,
    at: Vec2,
    color: [f32; 4],
    dpi: f32,
) {
    let w = ui.font.width(s, PX);
    let half = (w * dpi / 2.0).round() / dpi;
    let at = Vec2::new(at.x - half, (at.y * dpi).round() / dpi);
    let strip = Vec2::new(w + 6.0, 16.0);
    kit::fill(f, at - Vec2::X * 3.0, strip, [0.0, 0.0, 0.0, 0.6]);
    ui.font.draw(gfx, f, s, at, PX, color, dpi);
}

/// A diamond's edge, `width` thick, inside it.
fn outline(f: &mut Frame, center: Vec2, half: Vec2, width: f32, color: [f32; 4]) {
    let k = (1.0 - width / half.y.max(width)).max(0.0);
    let corners = [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|p| half * p);
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let side = [center + a, center + b, center + b * k, center + a * k];
        f.quad_points("white", side, kit::WHOLE, color);
    }
}

/// The whole map as one picture, made beside the game.
#[cfg(not(target_arch = "wasm32"))]
type Baking = Receiver<Levels>;
#[cfg(target_arch = "wasm32")]
type Baking = Receiver<crate::browser::Help>;

#[cfg(target_arch = "wasm32")]
fn bake(_: Arc<Vfs>, world: &World) -> Baking {
    crate::browser::map_picture("whole", world.id)
}

#[cfg(not(target_arch = "wasm32"))]
fn bake(vfs: Arc<Vfs>, world: &World) -> Baking {
    let (tx, rx) = std::sync::mpsc::channel();
    let map = crate::world::Overview::of(world);
    std::thread::spawn(move || {
        let _ = tx.send(Levels::rgba(&map.bake(&vfs)));
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (u32, u32) = (1600, 1000);

    /// A game master editing the world, with an NPC on the map.
    fn editing() -> Option<Game> {
        let mut game = crate::test_game()?;
        game.set_mouse(Vec2::new(800.0, 500.0), SIZE);
        game.toggle_gm();
        game.edit_world(true);
        let npc = net::NpcEdit {
            key: "smith".into(),
            name: "Demirci".into(),
            look: 5,
            dir: 0,
            face: None,
            shop: false,
        };
        let cell = game.hero.cell + IVec2::new(6, -6);
        game.online.edit_npcs = vec![(7, npc, cell)];
        Some(game)
    }

    fn point(game: &mut Game, cell: IVec2) {
        let camera = game.camera(SIZE);
        let at = (game.world.cell_to_world(cell) - camera.origin) * camera.scale;
        game.set_mouse(at, SIZE);
        game.gm_move();
    }

    #[test]
    fn brush_fills_fast_drags_once_and_breaks_at_ui() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.gm.editor.stroke = Some(Stroke::default());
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
        let cells = &game.gm.editor.stroke.unwrap().cells;
        assert_eq!(cells.len(), 6);
        for (x, y) in [(10, 10), (11, 10), (11, 9), (12, 9), (12, 8), (15, 15)] {
            assert!(cells.contains(&IVec2::new(x, y)));
        }
    }

    #[test]
    fn the_view_zooms_at_the_mouse_and_out_to_the_whole_map() {
        let Some(mut game) = editing() else { return };
        game.set_mouse(Vec2::new(1200.0, 300.0), SIZE);
        let under = game.world_mouse().unwrap();
        game.editor_zoom(1.7, true);
        assert!(game.world_mouse().unwrap().distance(under) < 2.0);

        game.whole_map();
        for i in 1..200 {
            game.editor_tick(f64::from(i) * 16.0);
        }
        assert!(game.gm.editor.far());
        let camera = game.camera(SIZE);
        let (lo, size) = world_rect(&game.world);
        let (middle, open) = game.open_view();
        let corner = (lo - camera.origin) * camera.scale;
        assert!(corner.cmpge(middle - open / 2.0).all());
        let corner = (lo + size - camera.origin) * camera.scale;
        assert!(corner.cmple(middle + open / 2.0).all());
    }

    #[test]
    fn an_npc_drags_across_the_whole_map_at_once() {
        let Some(mut game) = editing() else { return };
        game.gm.editor.zoom = 0.15;
        let from = game.edit_npc(7).unwrap().2;
        let to = from + IVec2::new(60, 90);
        point(&mut game, from);
        assert!(game.gm_press(false, 0.0));
        assert_eq!(game.gm.editor.picked, Some(Thing::Npc(7)));
        point(&mut game, to);
        assert_eq!(game.edit_npc(7).unwrap().2, from);
        assert!(game.gm_release(None, 0.0));
        // A pixel is a few cells from so far.
        assert!((game.edit_npc(7).unwrap().2 - to).abs().max_element() <= 1);

        // Escape in the middle of a drag leaves it.
        let at = game.edit_npc(7).unwrap().2;
        point(&mut game, at);
        game.gm_press(false, 0.0);
        point(&mut game, from);
        game.gm_key(Some(KeyCode::Escape), None, false, false, false, 0.0);
        game.gm_release(None, 0.0);
        assert_eq!(game.edit_npc(7).unwrap().2, at);
    }

    #[test]
    fn dragging_the_ground_moves_the_view_and_a_click_on_it_lets_go() {
        let Some(mut game) = editing() else { return };
        game.gm.editor.picked = Some(Thing::Npc(7));
        game.online.revive = None;
        let look = game.gm.editor.look;
        let empty = game.hero.cell + IVec2::new(8, 2);
        point(&mut game, empty);
        game.gm_press(false, 0.0);
        game.set_mouse(game.ui.mouse * game.ui.scale - Vec2::new(90.0, 0.0), SIZE);
        game.gm_move();
        game.gm_release(None, 0.0);
        assert!(game.gm.editor.look.x > look.x + 50.0);
        assert_eq!(game.gm.editor.picked, Some(Thing::Npc(7)));
        point(&mut game, empty);
        game.gm_press(false, 0.0);
        game.gm_release(None, 0.0);
        assert_eq!(game.gm.editor.picked, None);
        assert!(
            !game.hero.busy(),
            "the hero stays while the world is edited"
        );
    }
}
