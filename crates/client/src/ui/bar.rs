//! The item bar, left of the mana orb: six small slots for what the bag holds and for what is
//! used too seldom for the skill row, kept for each hero.

use std::path::{Path, PathBuf};

use super::*;
use crate::skill;

pub const SLOTS: usize = 6;
const COLUMNS: usize = 3;
/// The bar and the steed's button stand on the rows' foot line, as far from the orbs.
const CELL: f32 = 35.0;
/// Between the slots: a bronze line and its shade.
pub(super) const LINE: f32 = 2.0;
const STEP: f32 = CELL + LINE;
pub(super) const STEED: f32 = 45.0;
pub(super) const SIZE: Vec2 = Vec2::new(
    COLUMNS as f32 * STEP - LINE + 2.0 * kit::FRAME,
    2.0 * STEP - LINE + 2.0 * kit::FRAME,
);
pub(super) const ORB_GAP: f32 = 10.0;
/// At least between the rows and the bar.
pub(super) const ROW_GAP: f32 = 4.0;
/// Behind a key's letter.
const GROUND: [f32; 4] = [0.0, 0.001, 0.003, 0.96];
/// An item's picture without the empty edge of its 64 px.
const ITEM_ICON: (f32, f32) = (6.0, 58.0);
/// A spell's, within its copper corners.
const BARE_SPELL: (f32, f32) = (5.0, 44.0);
/// Lifts the engravings off their dark ground.
const SPELL_LIGHT: [f32; 4] = [1.5, 1.5, 1.5, 1.0];
/// The set button's picture, inside its own frame.
const SWAP_ICON: (f32, f32) = (2.0, 30.0);
const CAP: f32 = 12.0;
const CAP_PX: f32 = 11.0;
const COUNT_PX: f32 = 12.0;
pub(super) const COOL: f32 = 16.0;
/// Over what a ghost can't use.
pub(super) const DEAD: [f32; 4] = [0.0, 0.0, 0.0, 0.66];
/// An item the bag has run out of.
const GONE: [f32; 4] = [1.0, 1.0, 1.0, 0.35];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quick {
    Item(u32),
    /// Only those against riders: the rest belong in the skill row.
    Skill(u32),
    SwapGear,
}

impl Quick {
    fn takes(id: u32) -> bool {
        rules::gear::potion(id).is_some()
            || data::get()
                .item(id)
                .is_some_and(|item| item.teleport.is_some())
    }

    /// As controls name it and the hero's file keeps it.
    fn key(self) -> String {
        match self {
            Self::Item(id) => format!("item:{id}"),
            Self::Skill(id) => format!("skill:{id}"),
            Self::SwapGear => "gear".into(),
        }
    }

    fn by_key(key: &str) -> Option<Self> {
        if key == "gear" {
            return Some(Self::SwapGear);
        }
        let (kind, id) = key.split_once(':')?;
        let id = id.parse().ok()?;
        match kind {
            "item" if Self::takes(id) => Some(Self::Item(id)),
            "skill" if skill::DISMOUNTING.contains(&id) => Some(Self::Skill(id)),
            _ => None,
        }
    }
}

pub struct Bar {
    pub slots: [Option<Quick>; SLOTS],
    pub(super) chooser: Option<usize>,
    /// The slot whose content is under the mouse button.
    pub(super) held: Option<usize>,
    /// Where the hero's slots are kept, if they are.
    file: Option<PathBuf>,
}

impl Default for Bar {
    fn default() -> Self {
        let item = |key: &str| data::get().items.get(key).map(|&id| Quick::Item(id));
        Self {
            slots: [
                item("stancher"),
                item("agrypnotic"),
                None,
                Some(Quick::Skill(skill::SPOOK_ID)),
                Some(Quick::Skill(skill::WARCRY_ID)),
                Some(Quick::SwapGear),
            ],
            chooser: None,
            held: None,
            file: None,
        }
    }
}

impl Bar {
    /// Takes the slots kept in `file`, and keeps them there from now on.
    pub fn keep_in(&mut self, file: PathBuf) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            let mut keys = text.split_whitespace();
            self.slots = std::array::from_fn(|_| keys.next().and_then(Quick::by_key));
        }
        self.file = Some(file);
    }

    fn store(&self) {
        let Some(file) = &self.file else { return };
        let text = self
            .slots
            .map(|s| s.map_or("-".into(), Quick::key))
            .join(" ");
        write(file, text);
    }

    /// Puts `quick` in slot `k`, swapping it with the slot it was in.
    fn set(&mut self, k: usize, quick: Quick) {
        match self.slots.iter().position(|s| *s == Some(quick)) {
            Some(j) => self.slots.swap(j, k),
            None => self.slots[k] = Some(quick),
        }
        self.store();
    }
}

pub(super) fn write(file: &Path, text: String) {
    let written = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(file, text));
    if let Err(e) = written {
        eprintln!("keeping {}: {e}", file.display());
    }
}

impl Ui {
    /// Takes the choices for the skill row kept in `file`, and keeps them there from now on.
    pub fn keep_skills_in(&mut self, file: PathBuf) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            let mut ids = text.split_whitespace();
            self.choice = std::array::from_fn(|_| ids.next()?.parse().ok());
        }
        self.quick_file = Some(file);
    }

    pub(crate) fn store_skills(&self) {
        if let Some(file) = &self.quick_file {
            let ids = self
                .choice
                .map(|s| s.map_or("-".into(), |id| id.to_string()));
            write(file, ids.join(" "));
        }
    }
}

/// A line between two wells, as thick as the smaller side of `size`: bronze, then its shade.
pub(super) fn rule(pen: &mut Pen, at: Vec2, size: Vec2) {
    static COLORS: std::sync::OnceLock<[[f32; 4]; 2]> = std::sync::OnceLock::new();
    let [light, dark] = *COLORS.get_or_init(|| {
        [
            kit::on_screen([140.0, 122.0, 82.0]),
            kit::on_screen([22.0, 18.0, 12.0]),
        ]
    });
    let (along, half) = if size.x < size.y {
        (Vec2::X, Vec2::new(size.x / 2.0, size.y))
    } else {
        (Vec2::Y, Vec2::new(size.x, size.y / 2.0))
    };
    pen.fill(at, half, light);
    pen.fill(at + along * half, half, dark);
}

fn slot_of(key: &str) -> Option<usize> {
    key.strip_prefix("bar ")?.parse().ok()
}

impl Ui {
    /// Left of the mana orb.
    pub(super) fn bar_at(&self) -> Vec2 {
        let lift = if self.bar_lifted() {
            2.0 * ROW_STEP + ROW_GAP
        } else {
            0.0
        };
        Vec2::new(self.bar_left(), self.screen.y - ROWS_BOTTOM - SIZE.y - lift)
    }

    fn bar_left(&self) -> f32 {
        self.screen.x - kit::ORB_SHOWN.x - ORB_GAP - SIZE.x
    }

    /// Whether the rows leave it no room between the orbs, so it stands over them.
    pub(super) fn bar_lifted(&self) -> bool {
        self.bar_left() - ROW_GAP - self.size("0-menu").x < kit::ORB_SHOWN.x
    }

    /// A spell's picture with no frame, lit to stand out.
    pub(super) fn bar_spell(&self, pen: &mut Pen, id: u32, at: Vec2, size: Vec2) {
        let Some(path) = self.spell_picture(id) else {
            return;
        };
        let Some(tex) = pen.gfx.texture_size(path) else {
            return;
        };
        let (from, to) = (BARE_SPELL.0 / tex, BARE_SPELL.1 / tex);
        pen.f
            .quad(path, at, size, [from.x, from.y, to.x, to.y], SPELL_LIGHT);
    }

    /// A key's letter in the bottom left corner of a slot at `at`, `height` tall.
    pub(super) fn bar_key(
        &self,
        pen: &mut Pen,
        label: &str,
        at: Vec2,
        height: f32,
        side: f32,
        px: f32,
    ) {
        let at = at + Vec2::Y * (height - side);
        let px = self.title.fit(label, height - 2., px);
        let width = side.max(self.title.width(label, px).ceil() + 2.);
        pen.fill(at, Vec2::new(width, side), GROUND);
        let x = at.x + ((width - self.title.width(label, px)) / 2.0).round();
        let (top, bottom) = self.title.figures(px);
        let at = Vec2::new(x, at.y + ((side - top - bottom) / 2.0).round());
        pen.text(&self.title, label, at, px, kit::CREAM);
    }

    /// What slot `k` acts on and shows: its assigned entry, or for a depleted potion the
    /// strongest potion of the same orb in the bag that no other slot claims.
    pub(super) fn shown_quick(&self, k: usize) -> Option<Quick> {
        let bag = &self.inv.bag;
        let mut claimed = [None; SLOTS];
        for i in 0..=k {
            let Some(quick) = self.bar.slots[i] else {
                continue;
            };
            let Quick::Item(id) = quick else {
                claimed[i] = Some(quick);
                continue;
            };
            let Some((life, _)) = rules::gear::potion(id) else {
                claimed[i] = Some(quick);
                continue;
            };
            if bag.iter().flatten().any(|s| s.id == id) {
                claimed[i] = Some(quick);
                continue;
            }
            let next = bag
                .iter()
                .flatten()
                .filter_map(|s| Some((s.id, rules::gear::potion(s.id)?)))
                .filter(|&(cand, (hp, _))| {
                    (hp > 0) == (life > 0)
                        && !self.bar.slots.contains(&Some(Quick::Item(cand)))
                        && !claimed[..i].contains(&Some(Quick::Item(cand)))
                })
                .max_by_key(|(_, (hp, mp))| hp + mp);
            claimed[i] = Some(Quick::Item(next.map_or(id, |(cand, _)| cand)));
        }
        claimed[k]
    }

    /// What slot `k` does when its key or a right click asks.
    pub fn use_bar(&mut self, k: usize) -> Hit {
        match self.shown_quick(k) {
            Some(Quick::Item(id)) if self.bagged(id) == 0 => {
                self.refuse("none_left");
                Hit::Handled
            }
            Some(Quick::Item(id)) => {
                let free = (0..BAG)
                    .find(|&i| self.inv.bag[i].is_some_and(|s| s.id == id) && !self.reserved(i));
                let Some(slot) = free else {
                    self.refuse("item_reserved");
                    return Hit::Handled;
                };
                self.use_bagged(slot, id).unwrap_or(Hit::Handled)
            }
            Some(Quick::Skill(id)) => Hit::Spell(id),
            Some(Quick::SwapGear) => self.swap_sets(),
            None => Hit::Handled,
        }
    }

    pub(super) fn bar_press(&mut self, key: &str) -> bool {
        let Some(k) = slot_of(key) else { return false };
        self.bar.held = self.bar.slots[k].map(|_| k);
        true
    }

    /// Let go on its own place it's a click, which opens or shuts the slot's chooser; on
    /// another slot they swap.
    pub(super) fn bar_release(&mut self, down: Option<&str>) -> Option<Hit> {
        let held = self.bar.held.take();
        let from = down.and_then(slot_of)?;
        let to = self.hit(self.mouse).and_then(slot_of);
        if to == Some(from) {
            self.bar.chooser = (self.bar.chooser != Some(from)).then_some(from);
            (self.chooser, self.pk_open) = (None, false);
            return Some(Hit::Click);
        }
        if let (Some(from), Some(to)) = (held, to) {
            self.bar.slots.swap(from, to);
            self.bar.store();
        }
        Some(Hit::Handled)
    }

    /// An item dragged out of the bag onto a slot.
    pub(super) fn bar_drop(&mut self, from: Spot) -> bool {
        let Some(k) = self.hit(self.mouse).and_then(slot_of) else {
            return false;
        };
        if let Spot::Bag(_) = from
            && let Some(stack) = self.inv.get(from)
            && Quick::takes(stack.id)
        {
            self.bar.set(k, Quick::Item(stack.id));
        }
        true
    }

    /// A choice in the open chooser; the slot's own empties it.
    pub(super) fn bar_choose(&mut self, key: &str) -> bool {
        let (Some(k), Some(quick)) = (
            self.bar.chooser,
            key.strip_prefix("take ").and_then(Quick::by_key),
        ) else {
            return false;
        };
        if self.bar.slots[k] == Some(quick) {
            self.bar.slots[k] = None;
            self.bar.store();
        } else {
            self.bar.set(k, quick);
        }
        self.bar.chooser = None;
        true
    }

    pub(super) fn bar_under_mouse(&self) -> Option<Quick> {
        let key = self.hit(self.mouse)?;
        match slot_of(key) {
            Some(k) => self.shown_quick(k),
            None => Quick::by_key(key.strip_prefix("take ")?),
        }
    }

    pub(super) fn quick_art(&self, pen: &mut Pen, quick: Quick, at: Vec2, size: f32) {
        let count = match quick {
            Quick::Item(id) => self.bagged(id),
            _ => 0,
        };
        self.quick_art_counted(pen, quick, count, at, size);
    }

    fn quick_art_counted(&self, pen: &mut Pen, quick: Quick, count: u32, at: Vec2, size: f32) {
        let size = Vec2::splat(size);
        match quick {
            Quick::Skill(id) => self.bar_spell(pen, id, at, size),
            Quick::Item(id) => {
                let gone = count == 0;
                if let Some(path) = self.icon(id)
                    && let Some(tex) = pen.gfx.texture_size(path)
                {
                    let tint = if gone { GONE } else { WHITE };
                    let (from, to) = (ITEM_ICON.0 / tex, ITEM_ICON.1 / tex);
                    pen.f
                        .quad(path, at, size, [from.x, from.y, to.x, to.y], tint);
                    self.scroll_label(pen, id, at, size, true);
                }
            }
            Quick::SwapGear => {
                let section = if self.inv.alt_on {
                    "swapuse_swapmainsbtn"
                } else {
                    "swapuse_usemainsbtn"
                };
                if let Some(path) = self.picture(section, 0) {
                    draw_part(pen, path, at, size, SWAP_ICON);
                }
            }
        }
    }

    pub(super) fn item_bar(&mut self, pen: &mut Pen) {
        let Some(bar) = self.at("0-items") else {
            return;
        };
        pen.shadow(|pen| pen.button_frame(bar, SIZE, WHITE));
        pen.button_frame(bar, SIZE, WHITE);
        self.touch("0-items", bar, SIZE, false);
        for k in 0..SLOTS {
            let cell = Vec2::new((k % COLUMNS) as f32, (k / COLUMNS) as f32);
            let at = bar + kit::FRAME + cell * STEP;
            let size = Vec2::splat(CELL);
            pen.fill(at, size, kit::WELL);
            if let Some(quick) = self.shown_quick(k) {
                let count = match quick {
                    Quick::Item(id) => self.bagged(id),
                    _ => 0,
                };
                self.quick_art_counted(pen, quick, count, at, CELL);
                if self.dead && !matches!(quick, Quick::Skill(_)) {
                    pen.fill(at, size, DEAD);
                }
                match quick {
                    Quick::Skill(id) => self.cast_look(pen, id, (at, size), COOL),
                    Quick::Item(id) => {
                        if rules::gear::potion(id).is_some() {
                            let wait = rules::gear::potion_cooldown(id);
                            self.cast_look(pen, wait, (at, size), COOL);
                        }
                        if count == 0 {
                            pen.fill(at, size, [0.0, 0.0, 0.0, 0.6]);
                        }
                        self.bar_count(pen, id, count, at + Vec2::X * CELL);
                    }
                    Quick::SwapGear => {}
                }
            }
            let item = crate::settings::Action::Item(k);
            if !self.pad_cap(pen, item, at + Vec2::Y * CELL) {
                self.bar_key(pen, &self.prefs.cap(item), at, CELL, CAP, CAP_PX);
            }
            const BAR_KEYS: [&str; SLOTS] = ["bar 0", "bar 1", "bar 2", "bar 3", "bar 4", "bar 5"];
            self.touch(BAR_KEYS[k], at, size, false);
        }
        let inner = SIZE - 2.0 * kit::FRAME;
        for x in 1..COLUMNS {
            let at = bar + kit::FRAME + Vec2::X * (x as f32 * STEP - LINE);
            rule(pen, at, Vec2::new(LINE, inner.y));
        }
        let at = bar + kit::FRAME + Vec2::Y * (STEP - LINE);
        rule(pen, at, Vec2::new(inner.x, LINE));
    }

    /// How many of `id` the bag holds.
    pub(super) fn bagged(&self, id: u32) -> u32 {
        let bag = self.inv.bag.iter().flatten();
        bag.filter(|s| s.id == id).map(|s| s.amount).sum()
    }

    /// How many of the potion `id` the bag holds, under the top right `corner`; one goes
    /// without saying, and of a scroll it only matters that there is one.
    fn bar_count(&self, pen: &mut Pen, id: u32, count: u32, corner: Vec2) {
        if count == 1 || rules::gear::potion(id).is_none() {
            return;
        }
        let color = if count > 0 { kit::CREAM } else { NONE_LEFT };
        let mut buf = [0u8; 10];
        let mut i = buf.len();
        let mut n = count;
        loop {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        let text = std::str::from_utf8(&buf[i..]).unwrap();
        let (top, _) = self.font.figures(COUNT_PX);
        let off = Vec2::new(-self.font.width(text, COUNT_PX) - 2.0, 2.0 - top);
        pen.edged(
            &self.font,
            text,
            corner + off.round(),
            COUNT_PX,
            color,
            true,
        );
    }

    /// What the open slot can take: the bag's potions and scrolls, the skills against riders
    /// the hero knows, and the other set of gear.
    pub(super) fn bar_chooser(&mut self, pen: &mut Pen, skills: &[Skill]) {
        let Some(k) = self.bar.chooser else { return };
        let mut listed: Vec<Quick> = Vec::new();
        for stack in self.inv.bag.iter().flatten() {
            let quick = Quick::Item(stack.id);
            if Quick::takes(stack.id) && !listed.contains(&quick) {
                listed.push(quick);
            }
        }
        if let Some(current @ Quick::Item(_)) = self.bar.slots[k]
            && !listed.contains(&current)
        {
            listed.insert(0, current);
        }
        listed.extend(
            skill::DISMOUNTING
                .into_iter()
                .filter(|id| skills.iter().any(|s| s.id == *id))
                .map(Quick::Skill),
        );
        listed.push(Quick::SwapGear);
        let Some(bar) = self.at("0-items") else {
            return;
        };
        let slot = Vec2::new(bar.x + kit::FRAME + (k % COLUMNS) as f32 * STEP, bar.y);
        let cells = self.popup(pen, (slot, Vec2::new(CELL, SIZE.y)), listed.len());
        for (quick, at) in listed.into_iter().zip(cells) {
            self.quick_art(pen, quick, at, SKILL_ICON);
            let size = Vec2::splat(SKILL_ICON);
            match quick {
                Quick::Skill(id) => self.cast_look(pen, id, (at, size), COOL),
                Quick::Item(id) => {
                    if rules::gear::potion(id).is_some() {
                        self.cast_look(pen, rules::gear::potion_cooldown(id), (at, size), COOL);
                    }
                    if self.bagged(id) == 0 {
                        pen.fill(at, size, [0.0, 0.0, 0.0, 0.6]);
                        self.bar_count(pen, id, 0, at + Vec2::X * SKILL_ICON);
                    }
                }
                Quick::SwapGear => {}
            }
            if self.bar.slots[k] == Some(quick) {
                pen.outline(at, size, kit::BRASS);
            }
            self.touch(format!("take {}", quick.key()), at, size, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str) -> u32 {
        data::get().items[key]
    }

    fn stack(key: &str) -> Option<Stack> {
        Some([item(key), 1, 0].into())
    }

    #[test]
    fn a_potion_run_out_gives_way_to_the_strongest_of_its_kind() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.inv = Inventory::default();
        ui.bar.slots[0] = Some(Quick::Item(item("stancher")));
        ui.inv.bag[0] = stack("life_potion");
        ui.inv.bag[1] = stack("stancher");
        ui.inv.bag[2] = stack("soul_pill");
        ui.inv.bag[3] = stack("amrita");
        // Its own is drunk while there is one, however weak.
        assert!(ui.use_bar(0) == Hit::Potion(1));
        ui.inv.bag[1] = None;
        assert!(ui.use_bar(0) == Hit::Potion(0));
        assert_eq!(ui.shown_quick(0), Some(Quick::Item(item("life_potion"))));
        assert_eq!(ui.bar.slots[0], Some(Quick::Item(item("stancher"))));
        // Restocking restores the chosen potion; another slot's reserve is skipped.
        ui.bar.slots[2] = Some(Quick::Item(item("life_potion")));
        assert_eq!(ui.shown_quick(0), Some(Quick::Item(item("amrita"))));
        ui.inv.bag[1] = stack("stancher");
        assert_eq!(ui.shown_quick(0), Some(Quick::Item(item("stancher"))));
        (ui.inv.bag[0], ui.inv.bag[1], ui.inv.bag[3]) = (None, None, None);
        // Never mana for life; the slot waits for the next one.
        assert!(ui.use_bar(0) == Hit::Handled);
        assert_eq!(ui.shown_quick(0), Some(Quick::Item(item("stancher"))));
    }

    #[test]
    fn slots_take_consumables_and_riders_skills_but_no_others() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &game.hero);
        let cell = Vec2::splat(40.0);
        ui.inv = Inventory::default();
        ui.hot = vec![
            ("bag 0".into(), Vec2::ZERO, cell, false),
            ("bar 2".into(), Vec2::splat(100.0), cell, false),
            ("bar 5".into(), Vec2::splat(200.0), cell, false),
        ];
        let drag = |ui: &mut Ui, from: f32, to: f32| {
            ui.mouse = Vec2::splat(from);
            ui.press();
            ui.mouse = Vec2::splat(to);
            ui.release(hero);
        };
        let gate = Some(Quick::Item(item("twin_city_gate")));
        ui.inv.bag[0] = stack("twin_city_gate");
        drag(ui, 1.0, 101.0);
        assert_eq!(ui.bar.slots[2], gate);
        assert_eq!(ui.inv.bag[0], stack("twin_city_gate"));
        // A steed is worn, not used up.
        ui.inv.bag[0] = stack("maroon_steed");
        drag(ui, 1.0, 101.0);
        assert_eq!(ui.bar.slots[2], gate);
        // Slots swap, and let go elsewhere keep what they have.
        drag(ui, 101.0, 201.0);
        assert_eq!(ui.bar.slots[2], Some(Quick::SwapGear));
        assert_eq!(ui.bar.slots[5], gate);
        drag(ui, 201.0, 900.0);
        assert_eq!(ui.bar.slots[5], gate);

        drag(ui, 201.0, 201.0);
        assert_eq!(ui.bar.chooser, Some(5));
        ui.activate("take skill:1000");
        assert_eq!(ui.bar.slots[5], gate);
        ui.activate("take skill:7003");
        assert_eq!(ui.bar.slots[5], Some(Quick::Skill(skill::WARCRY_ID)));
        ui.bar.chooser = Some(5);
        ui.activate("take skill:7003");
        assert_eq!((ui.bar.slots[5], ui.bar.chooser), (None, None));
    }

    #[test]
    fn a_heros_slots_are_kept() {
        let file = std::env::temp_dir().join(format!("fetih-bar-{}", std::process::id()));
        let mut bar = Bar::default();
        bar.keep_in(file.clone());
        bar.set(2, Quick::Item(item("twin_city_gate")));
        bar.slots[4] = None;
        bar.store();
        let mut next = Bar::default();
        next.keep_in(file.clone());
        std::fs::remove_file(file).unwrap();
        assert_eq!(next.slots, bar.slots);
    }
}
