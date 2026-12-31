//! Playing with a controller.
//!
//! In the world the left stick walks the hero, and the pointer goes to the one it is about to
//! deal with, or where the right stick points. In the windows the pointer goes from place to
//! place. The rest is the mouse's and the keyboard's own way: `Game::mouse_press`,
//! `Game::press_binding`.

use std::collections::HashMap;

use glam::Vec2;
use winit::event::MouseButton;
use winit::keyboard::{KeyCode, ModifiersState};

use super::typing::{Keyboard, Typed};
use super::{CLEAR, Family, Input, Key, QUICK_MS, Repeat, draw_pointer, next_place};
use crate::gfx::Gfx;
use crate::kit::{self, Pen};
use crate::online::Npc;
use crate::settings::{Action, Binding, Button};
use crate::ui::Hit;
use crate::ui::places::{HUD, OVER_ALL, Place, SETTINGS, keeps_items};
use crate::{Game, Target, Unit};

/// World pixels ahead of the hero that a stick walks it toward.
const LEAD: f32 = 110.0;
/// How much of the screen's height the right stick points across, to each side.
const REACH: f32 = 0.42;
/// How near the pointer has to come to someone to choose them, in world pixels.
const NEAR: f32 = 85.0;
/// How straight the stick points at someone short of there: the cosine of the angle between.
const CONE: f32 = 0.9;
/// Cells away that something is still at hand.
const FOES: f32 = 12.0;
const OTHERS: f32 = 6.0;
/// The view button shows the whole map once held this long; let go sooner, it goes to the
/// windows.
const HOLD_MS: f64 = 220.0;
/// Someone chosen by hand stays chosen this far off, in cells.
const LEFT_BEHIND: f32 = 22.0;
/// A row of presses that goes on after a window came or went is meant for what was there before:
/// its next press for this long, and all its quick ones.
const CALM_MS: f64 = 350.0;

/// Whom or what the next press deals with.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Monster(u32),
    Peer(u32),
    Npc(u32),
    Item(u32),
}

/// Where the pointer is on the interface.
struct Focus {
    window: &'static str,
    key: String,
    /// The right stick moves it freely, from no place to another.
    free: bool,
    /// When it came into the window, whose places are drawn a frame later.
    since: f64,
    /// Since when its place is gone.
    gone: Option<f64>,
}

#[derive(Default)]
pub(crate) struct Pad {
    on: bool,
    family: Family,
    down: Vec<Key>,
    left: Vec2,
    right: Vec2,
    /// The pointer, in the interface's units.
    point: Vec2,
    pick: Option<Pick>,
    /// The right stick chose them, this many cells off, and they stay chosen.
    by_hand: Option<f32>,
    /// The hero that a press of its own went for: the attack goes on at that one alone.
    struck: Option<u32>,
    /// Another hero that a press was just for, though no blow: chosen anew only once the right stick
    /// was let go.
    spared: Option<u32>,
    /// The other hero chosen, and whether a blow at them was allowed a frame ago.
    fair: Option<(u32, bool)>,
    /// How far the right stick leaned a moment ago, to tell that it springs back.
    leaned: f32,
    /// What the hero was told while the stick pushed that way: it does that first, and since when.
    told: Option<(Vec2, f64)>,
    /// A window came while the sticks were pushed: they count there once let go.
    waits: bool,
    walks: bool,
    charges: bool,
    /// Since when the view button is down, and whether it has shown the map.
    view: Option<(f64, bool)>,
    /// The whole map is open to be pressed.
    map: bool,
    focus: Option<Focus>,
    /// The place each window was left at.
    left_at: HashMap<&'static str, String>,
    windows: Vec<&'static str>,
    repeat: Repeat,
    wheel: f64,
    /// It holds the mouse's left button down.
    presses: bool,
    lifts: bool,
    keyboard: Option<Keyboard>,
    /// When a window last came or went.
    changed: f64,
    last: Option<(Key, f64)>,
    /// The press goes on a row from before that, and whether it is a quick one.
    late: bool,
    mashes: bool,
    /// What waited for a hero to be shown a frame ago.
    asked: [bool; 4],
    /// The question that the window it is in asks: how to say No to it, and what the hero is
    /// asked.
    question: Option<(String, Option<(u8, u32)>)>,
    /// The hero was asked something of the player's own doing a frame ago.
    itself: bool,
    /// The last press went to the keyboard on the screen.
    typed: bool,
    /// An answer was given to who is talked to.
    answered: bool,
    /// How hard the controller is to shake, 0 to 1.
    pub rumble: f32,
    hp: u32,
    then: f64,
}

impl Game {
    /// Does what the controller asks; gives where the pointer is then, in pixels, while the
    /// player's hands are on it.
    pub(crate) fn pad_frame(&mut self, input: &Input, size: (u32, u32), now: f64) -> Option<Vec2> {
        let on = input.on && !self.editing();
        let woke = on && !self.pad.on;
        if on != self.pad.on {
            self.pad_changes_hands(on);
        }
        let pad = &mut self.pad;
        (pad.family, pad.left, pad.right) = (input.family, input.left, input.right);
        let pushed = pad.left != Vec2::ZERO || pad.right != Vec2::ZERO;
        pad.waits &= pad.focus.is_some() && pushed;
        pad.lifts &= self.ui.dragging();
        pad.spared = pad.spared.filter(|_| input.right != Vec2::ZERO);
        if pad.waits {
            (pad.left, pad.right) = (Vec2::ZERO, Vec2::ZERO);
        }
        if woke {
            // The press that takes it up counts too.
            self.ui.aims = true;
            self.pad_aims(size, now);
        }
        self.ui.pad = on.then_some(input.family);
        // Behind the curtain nothing is pressed, but what is let go counts.
        let shut = self.curtain.as_ref().is_some_and(|c| !c.open());
        for &(key, down) in &input.keys {
            if down && (shut || !on) {
                continue;
            }
            if down {
                self.pad.down.push(key);
                self.pad_press(key, size, now);
            } else if self.pad.down.contains(&key) {
                self.pad.down.retain(|&k| k != key);
                self.pad_release(key, size, now);
            }
        }
        let passed = (now - std::mem::replace(&mut self.pad.then, now)).clamp(0.0, 100.0) as f32;
        let hp = std::mem::replace(&mut self.pad.hp, self.hero.hp);
        if !on {
            return None;
        }
        if self.hero.hp < hp {
            let full = self.hero.stats(self.ui.worn_items()).max_hp.max(1);
            let lost = (hp - self.hero.hp) as f32 / full as f32;
            self.pad.rumble = if self.hero.hp == 0 {
                1.0
            } else {
                (0.15 + 2.0 * lost).min(0.8)
            };
        }
        if self.attack_target().is_none() {
            // Who may not be struck any more is not struck by itself once they may be again.
            self.foe = None;
        }
        self.pad_windows(now);
        let typing = self.ui.chat_focused();
        if typing != self.pad.keyboard.is_some() {
            self.pad.keyboard = typing.then(Keyboard::new);
            self.aiming
                .take_if(|(_, key)| matches!(key, Button::Pad(_)));
            self.pad.changed = now;
        }
        if self.pad.focus.is_some() || typing {
            self.pad_point(passed, now);
        } else if !shut {
            self.pad_world(size, passed, now);
        }
        let window = self.pad.focus.as_ref().map(|focus| focus.window);
        self.ui.at_hud = window == Some(HUD) && !self.pad.map;
        Some(self.pad.point * self.ui.scale)
    }

    fn pad_changes_hands(&mut self, on: bool) {
        self.pad.on = on;
        (self.ui.aims, self.ui.at_hud) = (false, false);
        if on {
            self.held = None;
            // What the mouse held goes back to where it was.
            self.ui.cancel_pointer();
            self.settings_release();
            self.pad.point = self.ui.mouse.max(Vec2::ZERO);
            self.pad.windows = self.pad_windows_open();
            return;
        }
        // Whatever it held is let go where it was.
        self.pad_calls_off();
        if self.pad.view.is_some_and(|view| view.1) || self.pad.map {
            self.ui.show_big_map(false);
        }
        if std::mem::take(&mut self.pad.walks) {
            self.hero.halt();
        }
        self.attack_key.take_if(|key| matches!(key, Button::Pad(_)));
        let pad = &mut self.pad;
        *pad = Pad {
            left_at: std::mem::take(&mut pad.left_at),
            then: pad.then,
            ..Pad::default()
        };
    }

    fn pad_mouse(&mut self, size: (u32, u32)) -> Option<Vec2> {
        self.set_mouse(self.pad.point * self.ui.scale, size);
        self.game_mouse(&self.camera(size))
    }

    fn pad_press(&mut self, key: Key, size: (u32, u32), now: f64) {
        let last = self.pad.last.replace((key, now));
        let last = last.filter(|&(same, _)| same == key).map(|(_, at)| at);
        let pad = &mut self.pad;
        let spans = last.is_some_and(|at| at <= pad.changed) && now - pad.changed < CALM_MS;
        let quick = last.is_some_and(|at| now - at < QUICK_MS);
        pad.mashes = quick && (pad.mashes || spans);
        pad.late = pad.mashes || spans;
        let typed = std::mem::replace(&mut pad.typed, pad.keyboard.is_some());
        if let Some(keyboard) = &mut pad.keyboard {
            if key != Key::South || !pad.mashes {
                let typed = keyboard.press(key, now);
                self.pad_types(typed, now);
            }
            return;
        }
        if typed && quick && key == Key::Start {
            return;
        }
        let mouse = self.pad_mouse(size);
        // The settings wait for the button that is to do something.
        if !matches!(key, Key::Start | Key::Select) && self.capture_binding(Binding::pad(key)) {
            self.pad.down.retain(|&k| k != key);
            return;
        }
        if let Some((_, true)) = self.pad.view {
            // The whole map lies over the world.
            if key == Key::South && self.ui.key_at(self.ui.mouse).is_some() {
                self.mouse_press(MouseButton::Left, ModifiersState::empty(), mouse, now);
                self.mouse_release(MouseButton::Left, mouse, now);
            }
            return;
        }
        match key {
            Key::Start if self.settings.open => _ = self.settings.escape(),
            Key::Start => {
                self.pad_calls_off();
                self.ui.toggle_exit();
            }
            Key::Select => self.pad.view = Some((now, false)),
            _ if self.pad.focus.is_some() => self.pad_press_on(key, mouse, now),
            _ => self.pad_acts(key, mouse, now),
        }
    }

    fn pad_release(&mut self, key: Key, size: (u32, u32), now: f64) {
        let mouse = self.pad_mouse(size);
        if key == Key::Select
            && let Some((_, shown)) = self.pad.view.take()
        {
            if shown {
                self.ui.show_big_map(false);
            } else if self.pad.focus.is_some() {
                self.pad_leaves();
            } else {
                self.pad_goes_in(now);
            }
            if self.pad.focus.is_none() {
                self.ui.aims = true;
                self.pad_aims(size, now);
            }
        }
        if key == Key::South && std::mem::take(&mut self.pad.presses) {
            self.mouse_release(MouseButton::Left, mouse, now);
        }
        let aims = self
            .aiming
            .is_some_and(|(_, held)| held == Button::Pad(key));
        self.cast_aimed(Button::Pad(key), mouse, now);
        if aims {
            self.pad_told(now);
        }
        self.release_button(Button::Pad(key));
    }

    fn pad_types(&mut self, typed: Option<Typed>, now: f64) {
        match typed {
            Some(Typed::Text(text)) => self.ui.chat_text(&text),
            Some(Typed::Key(code)) => {
                if self.ui.chat_key(code, &self.hero.name, now) {
                    self.sound.click(&self.vfs);
                }
                if code == KeyCode::Enter {
                    let found = self.ui.typed();
                    if let (Some(node), Some(focus)) = (found, &mut self.pad.focus) {
                        (focus.key, focus.free, focus.since) = (node, false, now);
                    }
                }
            }
            Some(Typed::Shut) => {
                self.ui.chat_key(KeyCode::Escape, &self.hero.name, now);
            }
            None => {}
        }
    }

    // In the world.

    fn pad_world(&mut self, size: (u32, u32), passed: f32, now: f64) {
        self.ui.aims = true;
        if let Some((since, false)) = self.pad.view
            && now - since > HOLD_MS
        {
            self.pad_calls_off();
            self.pad.view = Some((since, true));
            self.ui.show_big_map(true);
            self.pad.point = self.ui.screen / 2.0;
        }
        if let Some((_, true)) = self.pad.view {
            self.ui.aims = false;
            self.pad_slides(self.pad.right, passed);
            self.pad_walks(now);
            return;
        }
        let (at, aimed, mouse) = self.pad_aims(size, now);
        // Held, the attack goes on to the next one, and over to whoever is pointed at. What waits
        // for someone to be shown wants a press of its own, as does a blow at another hero.
        let waits = self.pad_asks_whom() || self.armed.is_some();
        let next = self.pad_next();
        let goes_on = match self.attack_target() {
            None => (self.pad.left == Vec2::ZERO || self.pad.told.is_some()) && !self.hero.busy(),
            Some(target) => self.pad.by_hand.is_some() && next.is_some_and(|foe| foe != target),
        };
        if goes_on
            && !waits
            && self
                .attack_key
                .is_some_and(|key| matches!(key, Button::Pad(_)))
            && next.is_some()
        {
            self.click_world(at, now);
        }
        let jumps = |held| self.ui.prefs.uses(Action::Jump, held);
        let to = if self.held.is_some_and(jumps) {
            Some(self.pad_landing(aimed))
        } else {
            mouse
        };
        self.steer(ModifiersState::empty(), to, now);
        self.pad_walks(now);
    }

    /// Points at the one chosen, or where the right stick does: there, whether it does, and
    /// what the mouse would be on.
    fn pad_aims(&mut self, size: (u32, u32), now: f64) -> (Vec2, Option<Vec2>, Option<Vec2>) {
        let camera = self.camera(size);
        let tall = size.1 as f32 / camera.scale;
        let lean = self.pad.right.length();
        // On its way back to the middle a stick points at nobody.
        let back = lean < self.pad.leaned - 0.12;
        self.pad.leaned +=
            (lean - self.pad.leaned) * if lean > self.pad.leaned { 1.0 } else { 0.12 };
        let aimed = (lean > 0.0).then(|| self.hero.pos + self.pad.right * tall * REACH);
        let view = (
            camera.origin,
            Vec2::new(size.0 as f32, size.1 as f32) / camera.scale,
        );
        self.pad_chooses(aimed, back, view, now);
        let at = aimed
            .or_else(|| self.pad_picked().map(|(_, at)| at))
            .unwrap_or_else(|| self.hero.pos + self.pad_heading() * 225.0);
        self.pad.point = (at - camera.origin) * camera.scale / self.ui.scale;
        (at, aimed, self.pad_mouse(size))
    }

    /// The way the hero is to go or looks, on the screen.
    fn pad_heading(&self) -> Vec2 {
        if self.pad.left != Vec2::ZERO {
            return self.pad.left.normalize();
        }
        // `role::facing` the other way round.
        let angle = -(self.hero.facing() + 270.0).to_radians();
        Vec2::new(angle.cos(), angle.sin() / 2.0).normalize_or(Vec2::Y)
    }

    /// Where a jump goes: where the right stick points, else as far as the left one leans.
    fn pad_landing(&self, aimed: Option<Vec2>) -> Vec2 {
        if let Some(at) = aimed {
            return at;
        }
        let way = self.pad_heading();
        let lean = self.pad.left.length();
        let far = if lean > 0.0 { 0.35 + 0.65 * lean } else { 0.5 };
        // World pixels to a cell this way.
        let cells = Vec2::new(way.x / 32.0, way.y / 16.0).length() / std::f32::consts::SQRT_2;
        self.hero.pos + way * far * (rules::geo::JUMP_RANGE - 1.0) / cells
    }

    fn pad_walks(&mut self, now: f64) {
        let push = self.pad.left;
        if push == Vec2::ZERO {
            (self.pad.told, self.pad.charges) = (None, false);
            if std::mem::take(&mut self.pad.walks) {
                self.hero.halt();
            }
            return;
        }
        if self.held.is_some() || self.ui.booth_active() {
            self.pad.walks = false;
            return;
        }
        if let Some((way, since)) = self.pad.told {
            // An order goes first, unless the stick is pushed another way meanwhile.
            let same = way.dot(push.normalize()) > 0.6;
            let begun = self.next_swing > since && self.next_swing - since < 5000.0;
            let foe = self.attack_target().is_some();
            // A spell goes when its target is in reach, or is dropped.
            let casts = self.spell.is_some() || self.landing_action.is_some();
            let waits = !begun && (foe || self.pickup.is_some()) && now - since < 700.0;
            let strikes = self.attack_key.is_some() && (foe || self.pad_next().is_some());
            if same && (strikes || casts || waits) {
                if self.hero.airborne() {
                    // What it was told begins once it lands.
                    self.pad.told = Some((way, now));
                }
                self.pad.walks = false;
                return;
            }
            self.pad.told = None;
        }
        self.end_trip();
        self.walk_toward(push.normalize() * LEAD, self.pad.charges);
        self.pad.walks = true;
    }

    /// The one chosen, and the middle of its feet.
    fn pad_picked(&self) -> Option<(Pick, Vec2)> {
        let pick = self.pad.pick?;
        let at = match pick {
            Pick::Monster(id) => self.monsters.iter().find(|m| m.id == id && m.alive())?.pos,
            Pick::Peer(id) => self.peer(id)?.hero.pos,
            Pick::Npc(id) => self.online.npcs.iter().find(|n| n.id == id)?.pos,
            Pick::Item(id) => {
                let item = self.ground.iter().find(|item| item.id == id)?;
                self.ground_pos(item.cell)
            }
        };
        Some((pick, at))
    }

    /// The role chosen: what the mouse would be on.
    pub(crate) fn pad_unit(&self) -> Option<Unit> {
        if !self.ui.aims {
            return None;
        }
        Some(match self.pad.pick? {
            Pick::Monster(id) => Unit::Monster(self.monsters.iter().position(|m| m.id == id)?),
            Pick::Peer(id) => Unit::Peer(self.online.peers.iter().position(|p| p.id == id)?),
            Pick::Npc(id) => Unit::Npc(self.online.npcs.iter().position(|n| n.id == id)?),
            Pick::Item(_) => return None,
        })
    }

    /// Whom a held attack goes on to: another hero only in a match, or once struck by a press of
    /// its own.
    fn pad_next(&self) -> Option<Target> {
        let foe = self.hostile(self.pad_unit()?, false)?;
        match foe {
            Target::Peer(id) => {
                (self.ui.arena.foe(id) == Some(true) || self.pad.struck == Some(id)).then_some(foe)
            }
            Target::Monster(_) => Some(foe),
        }
    }

    /// The thing on the ground chosen.
    pub(crate) fn pad_item(&self) -> Option<usize> {
        match self.pad.pick? {
            Pick::Item(id) if self.ui.aims => self.ground.iter().position(|item| item.id == id),
            _ => None,
        }
    }

    /// What waits for a hero or a guard to be shown.
    fn pad_asks(&self) -> [bool; 4] {
        [
            self.ui.picking_view,
            self.ui.picking_trader,
            self.ui.picking_team.is_some(),
            self.ui.gifts.picking.is_some(),
        ]
    }

    fn pad_asks_whom(&self) -> bool {
        self.pad_asks().contains(&true)
    }

    /// All in `view` that a press does something with, and where: the other heroes only if they
    /// are `pointed` at or asked for, or foes of a match, as elsewhere a blow at one is a crime.
    fn pad_choices(&self, (from, span): (Vec2, Vec2), pointed: bool) -> Vec<(Pick, Vec2, bool)> {
        let mut found = Vec::new();
        let seen = |at: Vec2| at.cmpge(from).all() && at.cmple(from + span).all();
        let whom = self.pad_asks_whom();
        for (i, m) in self.monsters.iter().enumerate() {
            if m.alive() && seen(m.pos) {
                let foe = self.hostile(Unit::Monster(i), false).is_some();
                if foe && !whom || whom && self.ui.picking_view && m.kind.guard {
                    found.push((Pick::Monster(m.id), m.pos, foe));
                }
            }
        }
        for (i, p) in self.online.peers.iter().enumerate() {
            if seen(p.hero.pos) {
                let foe = self.hostile(Unit::Peer(i), false).is_some();
                let spared = self.pad.spared == Some(p.id) && !whom && self.armed.is_none();
                if pointed && !spared || whom || foe && self.ui.arena.foe(p.id) == Some(true) {
                    found.push((Pick::Peer(p.id), p.hero.pos, foe));
                }
            }
        }
        if !whom {
            // An empty stall is for who wants one.
            let stall = |n: &Npc| n.booth.is_some() && n.booth_sign.is_none();
            let npcs = self.online.npcs.iter();
            let npcs = npcs.filter(|n| seen(n.pos) && (pointed || !stall(n)));
            found.extend(npcs.map(|n| (Pick::Npc(n.id), n.pos, false)));
            let items = self.ground.iter().map(|g| (g.id, self.ground_pos(g.cell)));
            let items = items.filter(|&(_, at)| seen(at));
            found.extend(items.map(|(id, at)| (Pick::Item(id), at, false)));
        }
        found
    }

    fn pad_chooses(&mut self, aimed: Option<Vec2>, back: bool, view: (Vec2, Vec2), now: f64) {
        // Who was chosen while no blow was allowed is no foe once one is.
        let fair = match self.pad.pick {
            Some(Pick::Peer(id)) => self
                .pad_unit()
                .map(|unit| (id, self.hostile(unit, false).is_some())),
            _ => None,
        };
        let was = std::mem::replace(&mut self.pad.fair, fair);
        if let (Some((id, true)), Some((same, false))) = (fair, was)
            && id == same
            && self.ui.arena.foe(id).is_none()
        {
            self.pad_spares();
        }
        let hero = self.world.cell_at(self.hero.pos);
        let away = |game: &Self, at: Vec2| game.world.cell_at(at).distance(hero);
        if self
            .pad_picked()
            .is_none_or(|(_, at)| away(self, at) > LEFT_BEHIND)
        {
            (self.pad.pick, self.pad.by_hand) = (None, None);
        }
        if let Some(at) = aimed {
            if back {
                return;
            }
            // A figure stands over its feet.
            let far = |feet: Vec2| {
                let head = feet - Vec2::Y * 60.0;
                at.distance(at.clamp(head.min(feet), feet.max(head)))
            };
            let choices = self.pad_choices(view, true);
            let mut near = choices
                .iter()
                .map(|&(pick, feet, _)| {
                    let kept = if self.pad.pick == Some(pick) {
                        22.0
                    } else {
                        0.0
                    };
                    (pick, far(feet) - kept)
                })
                .filter(|&(_, far)| far < NEAR)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            if near.is_none() {
                // Nobody there: whoever stands that way, foes first.
                let way = (at - self.hero.pos).normalize_or_zero();
                let along = |foes: bool| {
                    let there = choices.iter().filter(move |choice| choice.2 == foes);
                    let rated = there.filter_map(|&(pick, feet, _)| {
                        let off = feet - Vec2::Y * 30.0 - self.hero.pos;
                        let (cells, straight) =
                            (away(self, feet), off.normalize_or_zero().dot(way));
                        let kept = if self.pad.pick == Some(pick) {
                            2.0
                        } else {
                            0.0
                        };
                        // Close by, a small step turns the way a lot.
                        let enough = if cells < 3.0 { CONE - 0.4 } else { CONE };
                        (straight > enough && cells <= FOES)
                            .then_some((pick, cells + 40.0 * (1.0 - straight) - kept))
                    });
                    rated.min_by(|a, b| a.1.total_cmp(&b.1))
                };
                near = along(true).or_else(|| along(false));
            }
            self.pad.pick = near.map(|(pick, _)| pick);
            self.pad.by_hand = self.pad_picked().map(|(_, at)| away(self, at));
            return;
        }
        let ahead = self.pad_heading();
        if let Some((from, (pick, at))) = self.pad.by_hand.zip(self.pad_picked()) {
            let cells = away(self, at);
            let least = if matches!(pick, Pick::Peer(_)) {
                OTHERS
            } else {
                FOES
            };
            // Another hero stays chosen as one backs off to help them.
            let back = self.pad.left.dot((at - self.hero.pos).normalize_or_zero()) < -0.5;
            let walks_off = back && !matches!(pick, Pick::Peer(_)) && cells > (from + 2.0).max(4.0);
            let foe = self
                .pad_unit()
                .is_some_and(|unit| self.hostile(unit, false).is_some());
            if now - self.ui.fought_at < 6000.0 && foe || cells <= from.max(least) && !walks_off {
                return;
            }
        }
        self.pad.by_hand = None;
        // Whoever the hero is fighting stays the one.
        let fought = match self.attack_target() {
            Some(crate::Target::Monster(i)) => Some(Pick::Monster(self.monsters[i].id)),
            Some(crate::Target::Peer(id)) => Some(Pick::Peer(id)),
            None => None,
        };
        if fought.is_some() {
            self.pad.pick = fought;
            return;
        }
        let fights = now - self.ui.fought_at < 3500.0;
        let whom = self.pad_asks_whom();
        let choices = self.pad_choices(view, false);
        let rated = |foes: bool| {
            choices
                .iter()
                .filter(move |choice| choice.2 == foes)
                .filter_map(|&(pick, at, _)| {
                    let cells = away(self, at);
                    let most = if foes || whom { FOES } else { OTHERS };
                    let way = (at - self.hero.pos).normalize_or_zero();
                    let kept = if self.pad.pick == Some(pick) {
                        2.0
                    } else {
                        0.0
                    };
                    let rate = cells - 2.0 * way.dot(ahead) - kept;
                    (cells <= most).then_some((pick, rate, cells))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
        };
        let (foe, other) = (rated(true), rated(false));
        // In a fight, or with a foe at arm's length, nothing else is meant but what lies at the
        // hero's feet.
        let near = foe.is_some_and(|foe| foe.2 < 3.0);
        let feet = other.is_some_and(|other| matches!(other.0, Pick::Item(_)) && other.2 < 2.5);
        let foe_first = foe.is_some() && (near || fights && !feet || other.is_none());
        let best = if foe_first { foe } else { other.or(foe) };
        self.pad.pick = best.map(|(pick, ..)| pick);
    }

    /// A button pressed in the world.
    fn pad_acts(&mut self, key: Key, mouse: Option<Vec2>, now: f64) {
        if self.ui.shortcuts_blocked() {
            // Taken up while a question lies over all.
            self.pad_goes_in(now);
            return;
        }
        if self.aiming.is_some() && key == Key::East {
            self.aiming = None;
            return;
        }
        if key == Key::East && (self.pad_asks_whom() || self.armed.is_some()) {
            self.armed = None;
            let ui = &mut self.ui;
            (ui.picking_view, ui.picking_trader) = (false, false);
            (ui.picking_team, ui.gifts.picking) = (None, None);
            self.pad_spares();
            return;
        }
        let binding = Binding::pad(key);
        let Some(action) = self.ui.prefs.action(binding) else {
            return;
        };
        let aims = self.pad.right != Vec2::ZERO;
        // The attack that is held goes on after it.
        let strikes = self.attack_key;
        match action {
            Action::Move => {
                if !self.pad.late {
                    self.pad_meets(key, mouse, now);
                }
            }
            Action::Jump => {
                if !self.pad.late {
                    let to = self.pad_landing(mouse.filter(|_| aims));
                    self.press_binding(binding, Some(to), now);
                    self.attack_key = strikes;
                }
                return;
            }
            Action::Charge => {
                self.pad.charges = !self.pad.charges;
                return;
            }
            _ => {
                self.press_binding(binding, mouse, now);
                self.attack_key = strikes;
            }
        }
        self.pad_told(now);
    }

    /// The hero was told something: it does that before it runs on.
    fn pad_told(&mut self, now: f64) {
        if self.pad.left != Vec2::ZERO {
            self.pad.told = Some((self.pad.left.normalize(), now));
        }
    }

    /// The next press is no blow at the hero chosen, if there is one.
    fn pad_spares(&mut self) {
        if let Some(Pick::Peer(id)) = self.pad.pick {
            self.pad.spared = Some(id);
            (self.pad.pick, self.pad.by_hand) = (None, None);
        }
    }

    /// Deals with the one chosen: strikes, talks, takes.
    fn pad_meets(&mut self, key: Key, mouse: Option<Vec2>, now: f64) {
        let button = Button::Pad(key);
        if self.hero.dead() && self.armed.is_none() {
            // A second after it may, so that no blow meant for a foe takes it away from a Pray.
            let left = self.hero.revive_ms(self.world.id, now - 1000.0);
            let ready = left == Some(0) && now >= self.status.shackled_until;
            if ready && !self.ui.arena.fighting() {
                self.hit(Hit::Revive, Vec2::ZERO, now);
            }
            return;
        }
        if let Some(i) = self.pad_item() {
            if self.hero.flying(now) {
                self.ui.refuse("flying_pick_up");
                return;
            }
            self.end_trip();
            self.leave_be();
            (self.spell, self.landing_action) = (None, None);
            self.go_pick_up(i, now);
            self.pad.by_hand = None;
            return;
        }
        let Some((unit, at)) = self.pad_unit().zip(self.pad_picked().map(|(_, at)| at)) else {
            if self.pad_asks_whom() {
                self.ui.refuse("need_target");
            } else if let Some(at) = mouse {
                self.click_world(at, now);
            }
            return;
        };
        if self.ui.booth_active() {
            self.run_action(Action::Move, button, Some(at), now);
            return;
        }
        if matches!(unit, Unit::Peer(_)) && !self.clickable(unit, false) && self.armed.is_none() {
            // As the mouse with Shift: a word with another hero.
            self.run_action(Action::Turn, button, Some(at), now);
            self.ui.write_whisper();
            return;
        }
        self.end_trip();
        self.pad.answered = false;
        // A trade, a look or a spell is meant for them, and no blow after it, not by the next
        // press either.
        let asks = self.pad_asks_whom() || self.armed.is_some();
        let foe = self.hostile(unit, false);
        self.click_world(at, now);
        if asks {
            if matches!(unit, Unit::Peer(_)) {
                self.pad_spares();
                self.pad.changed = now;
            }
        } else if let Some(foe) = foe {
            self.pad.struck = match foe {
                Target::Peer(id) => Some(id),
                Target::Monster(_) => None,
            };
            self.attack_key = Some(button);
        }
    }

    // On the interface.

    fn pad_windows_open(&self) -> Vec<&'static str> {
        let settings = self.settings.open.then_some(SETTINGS);
        self.ui.open_windows().into_iter().chain(settings).collect()
    }

    /// Goes into a window that the player opened, and out of one that closed.
    fn pad_windows(&mut self, now: f64) {
        let open = self.pad_windows_open();
        let new = |name: &&&str| !self.pad.windows.contains(name);
        // A shop opens the bag beside it.
        let opened = open.iter().filter(new).filter(|name| self.pad_called(name));
        let opened = opened.max_by_key(|&&name| name != "0-153").copied();
        // A question may join another hero's in the window that is open already.
        let itself = self.ui.asks_itself();
        let asks = itself && !self.pad.itself;
        let answered = std::mem::replace(&mut self.pad.itself, itself) && !itself;
        let opened = opened.or((asks && open.contains(&"0-141")).then_some("0-141"));
        self.pad.windows = open;
        // The hero asked for is in the world.
        let asks = self.pad_asks();
        let asked = std::mem::replace(&mut self.pad.asked, asks);
        if asks != asked && asks.contains(&true) {
            // The newest alone.
            let ui = &mut self.ui;
            ui.picking_view &= !asked[0];
            ui.picking_trader &= !asked[1];
            ui.picking_team.take_if(|_| asked[2]);
            ui.gifts.picking.take_if(|_| asked[3]);
            self.pad.asked = self.pad_asks();
            self.pad.changed = now;
            if !matches!(self.pad.pick, Some(Pick::Peer(_))) {
                (self.pad.pick, self.pad.by_hand) = (None, None);
            }
            if self.pad.focus.is_some() {
                self.pad_leaves();
                return;
            }
        }
        if let Some(name) = opened {
            self.pad.changed = now;
            // One trades out of the bag, and fills an empty bank from it.
            let from_bag = name == "0-137" || name == "0-bank" && !self.ui.has("bank-item ");
            let bag = from_bag && self.pad.windows.contains(&"0-153");
            self.pad_enters(if bag { "0-153" } else { name }, now);
            return;
        }
        let Some(focus) = &self.pad.focus else { return };
        let window = focus.window;
        // Another hero's question may be left where one's own was.
        let left = answered && window == "0-141" && !self.ui.asks_back();
        if window == HUD || self.pad.map || self.pad.windows.contains(&window) && !left {
            return;
        }
        // The one next under it, but the player turned to nothing on the bare screen.
        self.pad.changed = now;
        let mut under = self.pad.windows.iter().rev();
        match under.find(|name| self.pad_called(name)) {
            // Back to the slot that was filled.
            _ if window.ends_with("chooser") => self.pad_enters(HUD, now),
            Some(&next) => self.pad_enters(next, now),
            None => self.pad_leaves(),
        }
    }

    /// Whether a window is of the player's own doing: what others bring up waits to be gone to.
    fn pad_called(&self, window: &str) -> bool {
        match window {
            "0-141" => self.ui.asks_back(),
            "0-heart" | "arena call" | "arena result" | "arena score" => false,
            _ => true,
        }
    }

    fn pad_enters(&mut self, window: &'static str, now: f64) {
        self.pad_calls_off();
        if self.pad.focus.is_none() {
            self.pad.waits = true;
            (self.pad.left, self.pad.right) = (Vec2::ZERO, Vec2::ZERO);
        }
        if std::mem::take(&mut self.pad.map) {
            self.ui.show_big_map(false);
        }
        self.ui.bring_up(window);
        self.pad.question = None;
        self.pad.focus = Some(Focus {
            window,
            key: self.pad.left_at.get(window).cloned().unwrap_or_default(),
            free: false,
            since: now,
            gone: None,
        });
        self.ui.aims = false;
        if std::mem::take(&mut self.pad.walks) {
            self.hero.halt();
        }
    }

    /// The view button goes to the topmost window, or to the buttons on the screen.
    fn pad_goes_in(&mut self, now: f64) {
        let window = self.pad.windows.last().copied();
        self.pad_enters(window.unwrap_or(HUD), now);
        if let (None, Some(whisper), Some(focus)) =
            (window, self.ui.unread_icon(), &mut self.pad.focus)
        {
            focus.key = whisper;
        }
        self.sound.click(&self.vfs);
    }

    fn pad_leaves(&mut self) {
        self.pad_calls_off();
        self.settings.cancel();
        self.pad.focus = None;
        if std::mem::take(&mut self.pad.map) {
            self.ui.show_big_map(false);
        }
        self.ui.blur_chat();
    }

    /// Nothing stays pressed or lifted.
    fn pad_calls_off(&mut self) {
        let presses = std::mem::take(&mut self.pad.presses);
        if std::mem::take(&mut self.pad.lifts) || presses {
            self.ui.cancel_pointer();
            self.settings_release();
        }
        if presses {
            self.release_button(Button::Mouse(MouseButton::Left));
        }
        self.held.take_if(|key| matches!(key, Button::Pad(_)));
        self.aiming
            .take_if(|(_, key)| matches!(key, Button::Pad(_)));
        self.drag_mark = None;
    }

    /// Another program is in front: the map that was open to be pressed is no more.
    pub(crate) fn pad_away(&mut self) {
        if self.pad.map {
            self.pad_leaves();
        }
    }

    /// The places to go to now; the settings', while they are open, alone.
    fn pad_places(&self) -> Vec<Place> {
        if self.settings.open {
            return self.settings_places();
        }
        self.ui.places()
    }

    /// The place in a window to begin at: what it is about, not what closes it.
    fn pad_first(&self, places: &[Place], window: &str) -> Option<usize> {
        let of = || (places.iter().enumerate()).filter(|(_, place)| place.window == window);
        // A question begins at the answer that changes nothing. Who is talked to asks one with a
        // single choice, and with what follows an answer.
        let options = || of().filter(|(_, place)| place.key.starts_with("npc option "));
        let leaves = options().find(|(_, place)| place.key == "npc option 255");
        let safe = of()
            .find(|(_, place)| place.declines() || place.key == "130-1007")
            .or(leaves.filter(|_| self.pad.answered || options().count() == 2));
        let first = |least: f32| {
            of().filter(move |(_, place)| !place.closes() && place.size.min_element() >= least)
                .min_by(|(_, a), (_, b)| {
                    (a.at.y + a.at.x * 0.02).total_cmp(&(b.at.y + b.at.x * 0.02))
                })
        };
        let main = of().find(|(_, place)| {
            let key = place.key.as_str();
            self.ui.holds_item(key)
                || [
                    "shop 0",
                    "bank-item ",
                    "booth-item ",
                    "npc option ",
                    "404-1572",
                ]
                .iter()
                .any(|main| key.starts_with(main))
        });
        let middle = self.ui.screen / 2.0;
        let node = of()
            .filter(|(_, place)| place.key.starts_with("tree-node "))
            .min_by(|(_, a), (_, b)| {
                let far = |place: &Place| place.on.distance_squared(middle);
                far(a).total_cmp(&far(b))
            });
        let page = self.settings.page();
        let page = of().find(|(_, place)| place.key == page);
        safe.or(main)
            .or(node)
            .or(page)
            .or_else(|| first(19.0))
            .or_else(|| first(0.0))
            .or_else(|| of().next())
            .map(|(i, _)| i)
    }

    /// Moves the pointer on the interface.
    fn pad_point(&mut self, passed: f32, now: f64) {
        self.ui.aims = false;
        let down = self.pad.down.clone();
        let stick = self.pad.left;
        if let Some(mut keyboard) = self.pad.keyboard.take() {
            if keyboard.steer(&down, stick, now) {
                self.sound.click(&self.vfs);
            }
            let typed = keyboard.again(&down, now);
            self.pad.keyboard = Some(keyboard);
            self.pad_types(typed, now);
            return;
        }
        self.pad_wheel(&down, now);
        let places = self.pad_places();
        let step = self.pad.repeat.step(&down, stick, now);
        let Some(mut focus) = self.pad.focus.take() else {
            return;
        };
        if self.pad.map {
            // Whatever moves, moves the pointer over it.
            let cross: Vec2 = down.iter().filter_map(|key| key.way()).sum();
            let push = self.pad.right + stick + cross * 0.7;
            self.pad_slides(push.clamp_length_max(1.0), passed);
            self.pad.focus = Some(focus);
            return;
        }
        if focus.since == now {
            self.pad.focus = Some(focus);
            return;
        }
        focus.free |= self.pad.right != Vec2::ZERO;
        self.pad_slides(self.pad.right, passed);
        let no = |place: &&Place| place.window == focus.window && place.declines();
        let no = places.iter().find(no).map(|place| place.key.clone());
        let asked = self.ui.asking().filter(|_| focus.window == "0-141");
        let question = no.map(|no| (no, asked));
        if question != self.pad.question {
            // To the answer that changes nothing, and once answered back to where it was.
            let key = match &question {
                Some((no, _)) => Some(no),
                None => self.pad.left_at.get(focus.window),
            };
            if let Some(key) = key {
                (focus.key, focus.free) = (key.clone(), false);
            }
            self.pad.question = question;
            self.pad.changed = now;
        }
        let point = self.pad.point;
        let mut at = if focus.free {
            places
                .iter()
                .position(|place| kit::inside(point, place.at, place.size))
        } else {
            let here = |place: &Place| place.window == focus.window && place.key == focus.key;
            let there = places.iter().position(here);
            // What was put somewhere shows there once the server says so.
            let moved = keeps_items(&focus.key) || focus.key.starts_with("bank-grid");
            focus.gone = match there {
                None if moved => focus.gone.or(Some(now)),
                _ => None,
            };
            let waits = focus.gone.is_some_and(|gone| now - gone < 500.0);
            there.or_else(|| {
                if waits {
                    return None;
                }
                // It went, or the window turned a page: the nearest to where it was.
                let known = !focus.key.is_empty();
                let near = places.iter().enumerate();
                let near = near.filter(|(_, place)| place.window == focus.window && known);
                let near = near.min_by(|(_, a), (_, b)| {
                    let far = |place: &Place| place.on.distance_squared(point);
                    far(a).total_cmp(&far(b))
                });
                if known {
                    // Another place under the same press.
                    self.pad.changed = now;
                }
                near.map(|(i, _)| i)
                    .or_else(|| self.pad_first(&places, focus.window))
            })
        };
        if let Some(way) = step
            && !(way.y == 0.0 && at.is_some() && self.settings_nudge(point, way.x))
        {
            let from = match at {
                Some(i) => (places[i].at, places[i].size),
                None => (point, Vec2::ZERO),
            };
            let window = focus.window;
            // Over to another window by a push of its own, and to the screen's buttons or away
            // from them only with something in hand.
            let (again, lifts) = (self.pad.repeat.again, self.pad.lifts);
            let open = |place: &Place| {
                // Beside the tree's buttons stand buttons, not what lies over them.
                let row = way.y == 0.0 && focus.key.starts_with("tree-");
                let node = |key: &str| key.starts_with("tree-node ");
                if row && !node(&focus.key) && (node(&place.key) || place.closes()) {
                    return false;
                }
                place.window == window || !again && (lifts || window != HUD && place.window != HUD)
            };
            let others = places.iter().enumerate();
            let others = others.filter(|&(i, place)| Some(i) != at && open(place));
            let next = |inside: bool, cone: f32| {
                let there = others.clone().filter(|(_, place)| {
                    (place.window == window) == inside && (cone == CLEAR || !place.closes())
                });
                let boxes = there.map(|(i, place)| (i, (place.at, place.size)));
                next_place(from, way, cone, boxes)
            };
            // Out of a window only where it ends, and where nothing lies that way far aside.
            let next = next(true, CLEAR)
                .or_else(|| if again { None } else { next(true, 0.1) })
                .or_else(|| next(false, CLEAR));
            if next.is_some() || focus.free {
                (at, focus.free) = (next.or(at), false);
            }
        }
        if let Some(i) = at {
            let place = &places[i];
            if !focus.free {
                self.pad.point = place.on;
            }
            if focus.window != place.window {
                self.pad.question = None;
            }
            focus.window = place.window;
            focus.key.clone_from(&place.key);
            // An answer is not begun at again, nor what makes, leaves or joins a team by turns.
            let turns = ["141-164", "npc option "];
            if self.pad.question.is_none() && !turns.iter().any(|key| focus.key.starts_with(key)) {
                self.pad.left_at.insert(focus.window, focus.key.clone());
            }
            if place.key.starts_with("tree-node ") && !focus.free {
                self.ui.follow_tree(place.on, passed);
            }
        }
        self.pad.focus = Some(focus);
        if self.pad.presses {
            self.ui.mouse = self.pad.point;
            self.settings_move();
        }
    }

    /// A stick moves the pointer freely.
    fn pad_slides(&mut self, push: Vec2, passed: f32) {
        let by = push * push.length() * self.ui.screen.y * 0.85 / 1000.0 * passed;
        self.pad.point = (self.pad.point + by).clamp(Vec2::ZERO, self.ui.screen - 1.0);
    }

    /// The triggers are the wheel.
    fn pad_wheel(&mut self, down: &[Key], now: f64) {
        let by = match (down.contains(&Key::L2), down.contains(&Key::R2)) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => {
                self.pad.wheel = 0.0;
                return;
            }
        };
        if now < self.pad.wheel || self.settings.open {
            return;
        }
        let first = self.pad.wheel == 0.0;
        self.pad.wheel = now + if first { 300.0 } else { 90.0 };
        if !self.ui.scroll_shop(by) && !self.ui.scroll_tree(by) && !self.ui.scroll_chat(by as i32) {
            self.zoom_by(by * 0.06);
        }
    }

    /// A button pressed on the interface.
    fn pad_press_on(&mut self, key: Key, mouse: Option<Vec2>, now: f64) {
        if matches!(key, Key::South | Key::West | Key::North) && self.pad.mashes {
            return;
        }
        let on = self.ui.key_at(self.ui.mouse).unwrap_or_default().to_owned();
        let none = ModifiersState::empty();
        match key {
            Key::South | Key::West if self.pad.lifts => {
                self.pad.lifts = false;
                self.mouse_release(MouseButton::Left, mouse, now);
            }
            // On the bare world a press would send the hero there.
            Key::South | Key::West | Key::North
                if on.is_empty() && !self.pad.lifts && !self.settings.over(self.ui.mouse) => {}
            Key::South if self.pad.map => {
                self.mouse_press(MouseButton::Left, none, mouse, now);
                self.mouse_release(MouseButton::Left, mouse, now);
                self.pad_leaves();
            }
            Key::South if on == "minimap" && !self.settings.open => {
                self.pad.map = true;
                self.ui.show_big_map(true);
                self.pad.point = self.ui.screen / 2.0;
                if let Some(focus) = &mut self.pad.focus {
                    focus.free = true;
                }
            }
            Key::South
                if !self.settings.open && (self.ui.offer_pointed() || self.ui.sell_pointed()) => {}
            Key::South if keeps_items(&on) && !self.settings.open => {
                self.mouse_press(MouseButton::Right, none, mouse, now);
                self.mouse_release(MouseButton::Right, mouse, now);
            }
            Key::South => {
                self.pad.answered = on.starts_with("npc option ");
                self.pad.presses = true;
                self.mouse_press(MouseButton::Left, none, mouse, now);
            }
            Key::West if !self.settings.open => {
                let kept =
                    keeps_items(&on) || on.starts_with("bar ") || on.starts_with("booth-item ");
                self.mouse_press(MouseButton::Left, none, mouse, now);
                self.pad.lifts = kept && self.ui.dragging();
                if !self.pad.lifts {
                    self.mouse_release(MouseButton::Left, mouse, now);
                }
            }
            Key::North if self.pad.lifts => {
                self.pad.lifts = false;
                let hit = self.ui.let_fall();
                let at = self.hero.pos;
                self.hit(hit, at, now);
            }
            Key::North if !self.settings.open => {
                self.mouse_press(MouseButton::Right, none, mouse, now);
                self.mouse_release(MouseButton::Right, mouse, now);
            }
            // Nor is the next question answered by closing one window too many.
            Key::East if self.pad.mashes && self.pad.question.is_some() => {}
            Key::East => self.pad_goes_back(now),
            Key::L1 | Key::R1 => self.pad_turns_to(key == Key::R1, now),
            _ => {}
        }
    }

    fn pad_goes_back(&mut self, now: f64) {
        if self.pad.lifts {
            self.pad_calls_off();
            return;
        }
        if self.pad.map {
            self.pad_leaves();
            return;
        }
        // What is planned in the tree is not lost by one press.
        if self.pad_to_confirm() {
            return;
        }
        let on = self.pad.focus.as_ref().map_or(HUD, |focus| focus.window);
        if self.settings.escape() || self.ui.step_back(on) {
            return;
        }
        self.pad.changed = now;
        self.pad_leaves();
    }

    /// From the tree's nodes to the button that confirms what is planned; false if there is none.
    fn pad_to_confirm(&mut self) -> bool {
        let Some(focus) = &mut self.pad.focus else {
            return false;
        };
        let there = focus.key.starts_with("tree-node ") && self.ui.has("tree-confirm");
        if there {
            (focus.key, focus.free) = ("tree-confirm".into(), false);
        }
        there
    }

    /// To the next window from left to right, the screen's own buttons after the last; in the
    /// settings, the next page.
    fn pad_turns_to(&mut self, on: bool, now: f64) {
        if self.settings.open {
            let key = self.settings_turn(on);
            if let Some(focus) = &mut self.pad.focus {
                (focus.key, focus.free) = (key, false);
            }
            return;
        }
        if self.pad_to_confirm() {
            return;
        }
        let Some(focus) = &self.pad.focus else { return };
        if OVER_ALL.contains(&focus.window) {
            return;
        }
        let mut windows = self.pad.windows.clone();
        windows.sort_by(|a, b| self.ui.left_of(a).total_cmp(&self.ui.left_of(b)));
        windows.push(HUD);
        let at = windows
            .iter()
            .position(|&name| name == focus.window)
            .unwrap_or(0);
        let step = if on { 1 } else { windows.len() - 1 };
        let next = windows[(at + step) % windows.len()];
        let lifts = std::mem::take(&mut self.pad.lifts);
        self.pad_enters(next, now);
        self.pad.lifts = lifts;
        self.sound.click(&self.vfs);
    }

    /// The pointer and the keyboard, over all else.
    pub(crate) fn draw_pad(&mut self, gfx: &mut Gfx, screen: Vec2, dpi: f32) {
        if !self.pad.on {
            return;
        }
        let pen = &mut Pen::new(gfx, &mut self.hud_frame, dpi);
        if let Some(keyboard) = &self.pad.keyboard {
            let size = Keyboard::size();
            let mut at = Vec2::new((screen.x - size.x) / 2.0, screen.y - size.y - 150.0).round();
            // What is typed stays in sight.
            if self.pad.point.y > screen.y * 0.45
                && self.pad.point.y < at.y + size.y + 20.0
                && self.pad.focus.is_some()
                && self.pad.point.x > at.x - 160.0
            {
                at.y = 20.0;
            }
            keyboard.draw(pen, self.ui.fonts(), self.pad.family, at);
            return;
        }
        let map = self.pad.view.is_some_and(|view| view.1);
        let shown = map || self.pad.focus.is_some() || self.pad.right != Vec2::ZERO;
        if !shown || self.curtain.is_some() {
            return;
        }
        let kind = self.pointer.0 as usize;
        if let Some(art) = &self.cursors[kind] {
            let frame = art.frame_at(self.pad.then - self.pointer.1);
            draw_pointer(pen, &self.cursors, (kind, frame), self.pad.point);
        }
    }
}
