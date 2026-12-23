//! The item bar, left of the mana orb: six small slots for what the bag holds and for what is
//! used too seldom for the skill row, kept for each hero.

use std::path::{Path, PathBuf};

use super::*;
use crate::skill;

pub const SLOTS: usize = 6;
const COLUMNS: usize = 3;
/// The mana orb's hole, the bar's height and the steed button's width go down by the golden
/// ratio: 119, 73 and 45. Both stand on the rows' foot line, as far from the orbs.
const CELL: f32 = 35.0;
/// The brass round the slots and between them.
pub(super) const LINE: f32 = 1.0;
const STEP: f32 = CELL + LINE;
pub(super) const STEED: f32 = 39.0;
pub(super) const SIZE: Vec2 = Vec2::new(COLUMNS as f32 * STEP + LINE, 2.0 * STEP + LINE);
pub(super) const ORB_GAP: f32 = 10.0;
/// At least between the rows and the bar.
pub(super) const ROW_GAP: f32 = 4.0;
/// Outside the brass, so it stands out on any ground, and under what is drawn in it.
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
const COOL: f32 = 16.0;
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
    /// Takes the skill row kept in `file`, of the skills `known`, and keeps it there from now on.
    pub fn keep_skills_in(&mut self, file: PathBuf, known: &[skill::Skill]) {
        if let Ok(text) = std::fs::read_to_string(&file) {
            let mut ids = text.split_whitespace();
            self.quick = std::array::from_fn(|_| {
                let id = ids.next()?.parse().ok()?;
                let known = known.iter().any(|s| s.id == id);
                (known && self.slottable(id)).then_some(id)
            });
        }
        self.quick_file = Some(file);
    }

    pub(crate) fn store_skills(&self) {
        if let Some(file) = &self.quick_file {
            let ids = self
                .quick
                .map(|s| s.map_or("-".into(), |id| id.to_string()));
            write(file, ids.join(" "));
        }
    }
}

/// A dark plate with a black line outside it.
pub(super) fn plate(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
    kit::outline(gfx, f, at - 1.0, size + 2.0, GROUND);
    kit::fill(gfx, f, at, size, GROUND);
}

/// The brass over a plate: round it, and down and across it this far in.
pub(super) fn brass(
    gfx: &mut Gfx,
    f: &mut Frame,
    (at, size): (Vec2, Vec2),
    down: &[f32],
    across: &[f32],
    color: [f32; 4],
) {
    let width = f.hairline();
    let (start, span) = f.snap_rect(at, size);
    for x in down {
        let x = f.snap_point(at + Vec2::X * *x).x;
        let line = Vec2::new(width, span.y);
        kit::fill(gfx, f, Vec2::new(x, start.y), line, color);
    }
    for y in across {
        let y = f.snap_point(at + Vec2::Y * *y).y;
        let line = Vec2::new(span.x, width);
        kit::fill(gfx, f, Vec2::new(start.x, y), line, color);
    }
    kit::outline(gfx, f, at, size, color);
}

fn slot_of(key: &str) -> Option<usize> {
    key.strip_prefix("bar ")?.parse().ok()
}

impl Ui {
    /// Left of the mana orb.
    pub(super) fn bar_at(&self) -> Vec2 {
        Vec2::new(
            self.screen.x - kit::ORB_SHOWN.x - ORB_GAP - SIZE.x,
            self.screen.y - ROWS_BOTTOM - SIZE.y,
        )
    }

    /// A spell's picture with no frame, lit to stand out.
    pub(super) fn bar_spell(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, size: Vec2) {
        let Some(path) = self.spell_picture(id) else {
            return;
        };
        let Some(tex) = gfx.texture_size(path) else {
            return;
        };
        let (from, to) = (BARE_SPELL.0 / tex, BARE_SPELL.1 / tex);
        f.quad(path, at, size, [from.x, from.y, to.x, to.y], SPELL_LIGHT);
    }

    /// A key's letter in the bottom left corner of a slot at `at`, `height` tall.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn bar_key(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        label: &str,
        at: Vec2,
        height: f32,
        side: f32,
        px: f32,
        dpi: f32,
    ) {
        let at = at + Vec2::Y * (height - side);
        let px = self.title.fit(label, height - 2., px);
        let width = side.max(self.title.width(label, px).ceil() + 2.);
        kit::fill(gfx, f, at, Vec2::new(width, side), GROUND);
        let x = at.x + ((width - self.title.width(label, px)) / 2.0).round();
        let (top, bottom) = self.title.figures(px);
        let at = Vec2::new(x, at.y + ((side - top - bottom) / 2.0).round());
        self.title.draw(gfx, f, label, at, px, kit::CREAM, dpi);
    }

    /// A potion run out gives its slot to the strongest one left that fills the same orb.
    fn restock_bar(&mut self) {
        let bag = &self.inv.bag;
        for slot in &mut self.bar.slots {
            let Some(Quick::Item(id)) = *slot else {
                continue;
            };
            let Some((life, _)) = rules::gear::potion(id) else {
                continue;
            };
            if bag.iter().flatten().any(|s| s.id == id) {
                continue;
            }
            let next = bag
                .iter()
                .flatten()
                .filter_map(|s| Some((s.id, rules::gear::potion(s.id)?)))
                .filter(|(_, (hp, _))| (*hp > 0) == (life > 0))
                .max_by_key(|(_, (hp, mp))| hp + mp);
            if let Some((id, _)) = next {
                *slot = Some(Quick::Item(id));
            }
        }
    }

    /// What slot `k` does when its key or a right click asks.
    pub fn use_bar(&mut self, k: usize) -> Hit {
        self.restock_bar();
        match self.bar.slots[k] {
            Some(Quick::Item(id)) => (0..BAG)
                .find(|&i| self.inv.bag[i].is_some_and(|s| s.id == id) && !self.offered(i))
                .and_then(|i| self.use_bagged(i, id))
                .unwrap_or(Hit::Handled),
            Some(Quick::Skill(id)) => Hit::XpSpell(id),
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
            Some(k) => self.bar.slots[k],
            None => Quick::by_key(key.strip_prefix("take ")?),
        }
    }

    pub(super) fn quick_art(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        quick: Quick,
        at: Vec2,
        size: f32,
    ) {
        let size = Vec2::splat(size);
        match quick {
            Quick::Skill(id) => self.bar_spell(gfx, f, id, at, size),
            Quick::Item(id) => {
                let gone = !self.inv.bag.iter().flatten().any(|s| s.id == id);
                if let Some(path) = self.icon(id)
                    && let Some(tex) = gfx.texture_size(path)
                {
                    let tint = if gone { GONE } else { WHITE };
                    let (from, to) = (ITEM_ICON.0 / tex, ITEM_ICON.1 / tex);
                    f.quad(path, at, size, [from.x, from.y, to.x, to.y], tint);
                }
            }
            Quick::SwapGear => {
                let section = if self.inv.alt_on {
                    "swapuse_swapmainsbtn"
                } else {
                    "swapuse_usemainsbtn"
                };
                if let Some(path) = self.picture(section, 0) {
                    draw_part(gfx, f, path, at, size, SWAP_ICON);
                }
            }
        }
    }

    pub(super) fn item_bar(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        self.restock_bar();
        let Some(bar) = self.at("0-items") else {
            return;
        };
        plate(gfx, f, bar, SIZE);
        self.hot.push(("0-items".into(), bar, SIZE, false));
        for k in 0..SLOTS {
            let cell = Vec2::new((k % COLUMNS) as f32, (k / COLUMNS) as f32);
            let at = bar + LINE + cell * STEP;
            let size = Vec2::splat(CELL);
            kit::fill(gfx, f, at, size, kit::WELL);
            if let Some(quick) = self.bar.slots[k] {
                self.quick_art(gfx, f, quick, at, CELL);
                match quick {
                    Quick::Skill(id) => self.cast_look(gfx, f, id, (at, size), COOL, dpi, now),
                    Quick::Item(id) => {
                        if rules::gear::potion(id).is_some() {
                            let wait = rules::gear::potion_cooldown(id);
                            self.cast_look(gfx, f, wait, (at, size), COOL, dpi, now);
                        }
                        self.bar_count(gfx, f, id, at + size, dpi);
                    }
                    Quick::SwapGear => {}
                }
            }
            self.bar_key(
                gfx,
                f,
                &self.prefs.cap(crate::settings::Action::Item(k)),
                at,
                CELL,
                CAP,
                CAP_PX,
                dpi,
            );
            self.hot.push((format!("bar {k}"), at, size, false));
        }
        brass(
            gfx,
            f,
            (bar, SIZE),
            &[STEP, 2.0 * STEP],
            &[STEP],
            kit::BRASS,
        );
    }

    /// How many of `id` the bag holds, ending at `corner`.
    fn bar_count(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, corner: Vec2, dpi: f32) {
        let bag = self.inv.bag.iter().flatten();
        let count: u32 = bag.filter(|s| s.id == id).map(|s| s.amount).sum();
        if count < 2 {
            return;
        }
        let text = count.to_string();
        let at = corner - Vec2::new(self.font.width(&text, COUNT_PX) + 2.0, COUNT_PX + 3.0);
        self.font
            .draw(gfx, f, &text, at + Vec2::ONE, COUNT_PX, BLACK, dpi);
        self.font.draw(gfx, f, &text, at, COUNT_PX, kit::CREAM, dpi);
    }

    /// What the open slot can take: the bag's potions and scrolls, the skills against riders
    /// the hero knows, and the other set of gear.
    pub(super) fn bar_chooser(&mut self, gfx: &mut Gfx, f: &mut Frame, skills: &[Skill]) {
        let Some(k) = self.bar.chooser else { return };
        let mut listed: Vec<Quick> = Vec::new();
        for stack in self.inv.bag.iter().flatten() {
            let quick = Quick::Item(stack.id);
            if Quick::takes(stack.id) && !listed.contains(&quick) {
                listed.push(quick);
            }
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
        let slot = Vec2::new(bar.x + LINE + (k % COLUMNS) as f32 * STEP, bar.y);
        let cells = self.popup(gfx, f, (slot, Vec2::new(CELL, SIZE.y)), listed.len());
        for (quick, at) in listed.into_iter().zip(cells) {
            self.quick_art(gfx, f, quick, at, SKILL_ICON);
            let size = Vec2::splat(SKILL_ICON);
            if self.bar.slots[k] == Some(quick) {
                kit::outline(gfx, f, at, size, kit::BRASS);
            }
            self.hot
                .push((format!("take {}", quick.key()), at, size, true));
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
        Some(Stack {
            id: item(key),
            amount: 1,
            bless: 0,
            bound: false,
        })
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
        assert_eq!(ui.bar.slots[0], Some(Quick::Item(item("life_potion"))));
        (ui.inv.bag[0], ui.inv.bag[3]) = (None, None);
        // Never mana for life; the slot waits for the next one.
        assert!(ui.use_bar(0) == Hit::Handled);
        assert_eq!(ui.bar.slots[0], Some(Quick::Item(item("life_potion"))));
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
    fn the_skill_row_keeps_its_order_as_skills_come_and_go() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let skills = |ids: &[u32]| {
            let skill = |&id| skill::Skill { id, level: 0 };
            ids.iter().map(skill).collect::<Vec<_>>()
        };
        (ui.quick, hero.skills) = (Default::default(), Vec::new());
        crate::teach(hero, ui, skills(&[1000, 1001]));
        let file = std::env::temp_dir().join(format!("fetih-skills-{}", std::process::id()));
        ui.keep_skills_in(file.clone(), &hero.skills);
        ui.set_slot(3, 1000);
        ui.set_slot(0, 1001);
        crate::teach(hero, ui, skills(&[1000, 1001, 1002]));
        let row = [Some(1001), Some(1002), None, Some(1000), None];
        assert_eq!(ui.quick, row);
        // The next time the hero comes in.
        ui.quick = Default::default();
        ui.keep_skills_in(file.clone(), &skills(&[1000, 1002]));
        assert_eq!(ui.quick, [None, Some(1002), None, Some(1000), None]);
        std::fs::remove_file(file).unwrap();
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
