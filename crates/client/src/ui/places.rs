//! Where a controller can go on the interface: the places the mouse can press, one after another.

use glam::Vec2;

use super::{
    COLUMNS, ChatFocus, Font, GRID, Hit, Pill, ROWS_BAG, Stack, Ui, cell_pos, footprint, index,
};

/// A place to go to: its control, and the window it is on.
pub(crate) struct Place {
    pub window: &'static str,
    pub key: String,
    pub at: Vec2,
    pub size: Vec2,
    /// Where the pointer goes on it.
    pub on: Vec2,
}

impl Place {
    /// Whether it is the button that closes its window.
    pub(crate) fn closes(&self) -> bool {
        self.key.len() >= 5
            && self.key.as_bytes()[self.key.len() - 5..].eq_ignore_ascii_case(b"close")
    }

    /// Whether it is the answer to a question that changes nothing.
    pub(crate) fn declines(&self) -> bool {
        let key = self.key.as_str();
        // Those with something to type begin there.
        let types = ["booth-price-cancel", "booth-hawk-cancel"].contains(&key);
        ["456-1664", "454-1671", "Cancel"].contains(&key)
            || !types && (key.ends_with("-cancel") || key.ends_with("-no"))
    }
}

/// All that lies on the screen whether or not a window is open counts as one.
pub(crate) const HUD: &str = "hud";
/// The settings lie over all and keep their own controls.
pub(crate) const SETTINGS: &str = "settings";

/// These take the mouse over all else while they are open.
pub(crate) const OVER_ALL: [&str; 3] = ["exit", "chooser", "bar chooser"];

/// Places for items, which light up no pointer; fields to type in, and the like.
const PLACES: [&str; 15] = [
    "bag ",
    "gear ",
    "shop ",
    "bank-item ",
    "booth-item ",
    "quick ",
    "bar ",
    "quest-item ",
    "137-1570",
    "145-",
    "173-1093",
    "2002-name",
    "239-1700",
    "2232-2007",
    "minimap",
];
const FIELDS: [&str; 5] = [
    "bank-name",
    "bank-silver",
    "booth-price",
    "booth-hawk-input",
    "noble-amount",
];

/// Grids that are one control: their items stand in cells.
const GRIDS: [&str; 3] = ["137-1141", "bank-grid", "booth-grid"];

/// Where what is lifted can be put: an item, or else what a slot of the item bar holds.
fn takes_items(key: &str, item: bool) -> bool {
    let places = [
        "bag ",
        "gear",
        "bank-grid",
        "booth-grid",
        "137-1141",
        "shop ",
    ];
    key.starts_with("bar ") || item && places.iter().any(|kind| key.starts_with(kind))
}

/// What an item is kept in, where a right click is what one does with it most.
pub(crate) fn keeps_items(key: &str) -> bool {
    ["bag ", "gear ", "bank-item ", "137-1141"]
        .iter()
        .any(|kind| key.starts_with(kind))
}

impl Ui {
    /// The windows open, the last touched last.
    pub(crate) fn open_windows(&self) -> Vec<&'static str> {
        // The stack forgets no window that is not drawn at all, and the whispers' icons at the
        // screen's foot are none.
        let all = self.stack.iter().copied().chain(OVER_ALL);
        all.filter(|&name| self.shows(name) && (name != "pm" || self.writes()))
            .collect()
    }

    fn shows(&self, window: &str) -> bool {
        let layer = self.layers.iter().find(|l| l.name == window);
        layer.is_some_and(|l| !l.hot.is_empty())
    }

    /// Whether the player's own hand brought about what the hero is asked, not another hero's.
    pub(crate) fn asks_itself(&self) -> bool {
        self.losing.is_some() || self.dyeing.is_some() || self.buying.is_some()
    }

    /// Whether what the team's window shows is of the player's own doing.
    pub(crate) fn asks_back(&self) -> bool {
        self.team_open || self.asks_itself()
    }

    /// How far left a window is.
    pub(crate) fn left_of(&self, window: &str) -> f32 {
        let layer = self.layers.iter().find(|l| l.name == window);
        let hot = layer.map_or(&[][..], |l| &self.hot[l.hot.clone()]);
        hot.iter().map(|h| h.1.x).fold(f32::INFINITY, f32::min)
    }

    /// Whether `key` is the bag's place of an item, not an empty one.
    pub(crate) fn holds_item(&self, key: &str) -> bool {
        index::<usize>(key, "bag ")
            .is_some_and(|i| self.inv.bag.get(i).is_some_and(Option::is_some))
    }

    /// Whether a place of this kind is on the screen.
    pub(crate) fn has(&self, kind: &str) -> bool {
        self.hot.iter().any(|(key, ..)| key.starts_with(kind))
    }

    /// Brings a window over the others.
    pub(crate) fn bring_up(&mut self, window: &str) {
        if let Some(i) = self.stack.iter().position(|&name| name == window) {
            self.stack[i..].rotate_left(1);
        }
    }

    pub(crate) fn key_at(&self, p: Vec2) -> Option<&str> {
        self.hot_at(p).map(|i| self.hot[i].0.as_str())
    }

    /// Every place the mouse could press now that nothing lies over.
    pub(crate) fn places(&self) -> Vec<Place> {
        let windows = self.open_windows();
        let over = windows.last().filter(|name| OVER_ALL.contains(name));
        let window_of = |i: usize| {
            let layer = self.layers.iter().find(|l| l.hot.contains(&i));
            let name = layer.map_or(HUD, |l| l.name);
            if windows.contains(&name) { name } else { HUD }
        };
        let lifted = self.dragged();
        let mut places = Vec::new();
        for (i, (key, at, size, button)) in self.hot.iter().enumerate() {
            let window = window_of(i);
            if over.is_some_and(|&over| over != window) {
                continue;
            }
            let mut add = |key: &str, at: Vec2, size: Vec2| {
                let spot = Place {
                    window,
                    key: key.into(),
                    at,
                    size,
                    on: at + size / 2.0,
                };
                let there = self.hot_at(spot.on);
                let ours = there.is_some_and(|there| {
                    let over = self.hot[there].0.as_str();
                    // An item covers its own grid.
                    window_of(there) == window
                        && (there == i || keeps_items(over) || over.starts_with("booth-item "))
                });
                if ours {
                    places.push(spot);
                }
            };
            if self.dragging() && !takes_items(key, lifted.is_some()) {
                continue;
            }
            if key == "137-1140" || key == "137-1141" && lifted.is_none() {
                for (cell, stack) in self.trade_items(key) {
                    let from = cell_pos(cell, net::TRADE_COLUMNS) * GRID;
                    add(&format!("{key} {cell}"), *at + from, footprint(stack.id));
                }
                continue;
            }
            if GRIDS.contains(&key.as_str()) {
                if lifted.is_some() {
                    self.cells(*at, *size, lifted, |i, at, size| {
                        add(&format!("{key} {i}"), at, size);
                    });
                }
                continue;
            }
            if let Some(cell) = index::<usize>(key, "bag ") {
                if let Some(stack) = lifted {
                    if cell == 0 {
                        let size = Vec2::new(COLUMNS as f32, ROWS_BAG as f32) * GRID;
                        self.cells(*at, size, Some(stack), |i, at, size| {
                            add(&format!("bag {i}"), at, size);
                        });
                    }
                    continue;
                }
                // An item is one place, however many cells it takes.
                match self.inv.at_cell(cell) {
                    Some(first) if first != cell => {}
                    Some(_) => {
                        let id = self.inv.bag[cell].map_or(0, |s| s.id);
                        add(key, *at, footprint(id));
                    }
                    None => add(key, *at, *size),
                }
                continue;
            }
            let known = |list: &[&str]| list.iter().any(|kind| key.starts_with(kind));
            let place = known(&PLACES) && key != "minimap-frame" || known(&FIELDS);
            let empty = lifted.is_some() && key.starts_with("gear-slot ");
            if (*button && key != "tree-sums-panel") || place || empty {
                add(key, *at, *size);
            }
        }
        places
    }

    /// The cells of a grid where `lifted` fits, or all.
    fn cells(
        &self,
        at: Vec2,
        size: Vec2,
        lifted: Option<Stack>,
        mut add: impl FnMut(usize, Vec2, Vec2),
    ) {
        let columns = (size.x / GRID).round() as usize;
        let rows = (size.y / GRID).round() as usize;
        let span = lifted.map_or(Vec2::splat(GRID), |stack| footprint(stack.id));
        for i in 0..columns * rows {
            let from = cell_pos(i, columns) * GRID;
            if (from + span).cmple(size + 1.0).all() {
                add(i, at + from, span);
            }
        }
    }

    /// Escape for a controller in the window `on`: closes one thing, but never asks whether to
    /// leave the game, nor says No to another hero from elsewhere. Whether there was anything.
    pub(crate) fn step_back(&mut self, on: &str) -> bool {
        let exit = self.exit;
        self.close_one(on == "0-141" || self.asks_itself());
        let asks = !exit && std::mem::take(&mut self.exit);
        !asks
    }

    /// The menu that Escape ends at.
    pub(crate) fn toggle_exit(&mut self) {
        self.exit = !self.exit;
    }

    /// Lets go of what is lifted out of the bag, onto the ground.
    pub(crate) fn let_fall(&mut self) -> Hit {
        let from = self.drag;
        self.cancel_pointer();
        match from {
            Some(rules::gear::Spot::Bag(slot)) if !self.offered(slot) => {
                match self.ask_losing(slot, None) {
                    true => Hit::DropAsked,
                    false => Hit::Drop(slot),
                }
            }
            _ => Hit::Handled,
        }
    }

    /// Offers the bag's item under the pointer in a trade; false if there is none.
    pub(crate) fn offer_pointed(&mut self) -> bool {
        let agreed = self.trade.as_ref().map(|t| t.agreed);
        let (Some(agreed), Some(rules::gear::Spot::Bag(slot))) = (agreed, self.spot_at(self.mouse))
        else {
            return false;
        };
        let Some(stack) = self.inv.bag[slot] else {
            return false;
        };
        if stack.bound {
            self.refuse("bound_trade");
        } else if !agreed && !self.offered(slot) {
            self.offer_first(slot);
        }
        true
    }

    /// Sells the bag's item under the pointer to the shop that is open; false if there is none.
    pub(crate) fn sell_pointed(&mut self) -> bool {
        let npc = self.shop.as_ref().map(|shop| shop.npc);
        let (Some(npc), Some(rules::gear::Spot::Bag(slot))) = (npc, self.spot_at(self.mouse))
        else {
            return false;
        };
        if self.inv.bag[slot].is_none() || self.reserved(slot) {
            return false;
        }
        self.sell(slot, npc);
        true
    }

    /// What was typed is done with, but in the chat; gives the tree's node that was found.
    pub(crate) fn typed(&mut self) -> Option<String> {
        let found = self.tree.as_ref().and_then(|tree| tree.found);
        let found = found.filter(|_| self.chat_focus == ChatFocus::TreeSearch);
        if !matches!(self.chat_focus, ChatFocus::Message | ChatFocus::Whisper(_)) {
            self.blur_chat();
        }
        found.map(|i| format!("tree-node {i}"))
    }

    pub(crate) fn fonts(&self) -> (&Font, &Pill) {
        (&self.font, &self.pill)
    }
}
