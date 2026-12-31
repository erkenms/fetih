//! Blessing equipment for Super Tortoise Gems (`CDlgReduceDmg`, window 426 in `GUI.ini`).
use super::*;

const WINDOW: &str = "0-426";
const PUT_ALL: &str = "426-2745";
const UPGRADE: &str = "426-2747";
const CANCEL: &str = "426-2748";
const ITEM: &str = "426-2749";
const PREVIEW: &str = "426-2750";
const GEMS: &str = "426-2757";
/// The five gem boxes `GodblessBG.dds` has drawn in it.
const GEM_AT: Vec2 = Vec2::new(116.0, 183.0);
const GEM_STEP: f32 = 45.0;
const GEM_BOX: f32 = 40.0;
/// `ItemCoverReduceDmg`, over the boxes that take no gem.
const COVER: &str = "data/interface/compose/CoverPic.dds";
/// The words on the empty boxes.
const FAINT: [f32; 4] = kit::rgb(0x5c, 0x84, 0x98);
/// The brass of the other windows, round the painting.
const RIM: f32 = 6.0;
const PUT_ALL_WIDER: f32 = 24.0;
const WON: &str = "upequipwin";

#[derive(Default)]
pub(super) struct BlessUi {
    /// The bag slot put in, and its item.
    item: Option<(usize, u32)>,
    gems: u32,
    won_at: Option<f64>,
}

fn gem() -> u32 {
    data::get().items["super_tortoise_gem"]
}

/// Whether the window has a place for item `id`.
pub(super) fn goes_in(id: u32) -> bool {
    id == gem() || rules::gear::can_bless(id)
}

impl Ui {
    pub fn open_bless(&mut self) {
        let opened = self.npc_opens_bag();
        self.close_shop();
        self.bless = Some(BlessUi::default());
        self.bag = true;
        self.shop_bag = opened;
    }

    /// The blessing asked for was given: its gems are spent, and the item stays for the next.
    pub fn blessed(&mut self, now: f64) {
        self.sounds.push("sound/AddPoint.wav");
        if let Some(b) = &mut self.bless {
            b.gems = 0;
            b.won_at = Some(now);
        }
    }

    /// What is put in, if the bag still has it there.
    fn bless_item(&self) -> Option<(usize, Stack)> {
        let (slot, id) = self.bless.as_ref()?.item?;
        let stack = self.inv.bag[slot].filter(|s| s.id == id)?;
        Some((slot, stack))
    }

    /// The blessing the item put in would get, and the gems that takes.
    fn bless_next(&self) -> Option<(u32, u32)> {
        rules::gear::next_bless(self.bless_item()?.1.bless)
    }

    /// Whether bag slot `slot` is put in.
    pub(super) fn blessing(&self, slot: usize) -> bool {
        self.bless_item().is_some_and(|(i, _)| i == slot)
    }

    pub(super) fn over_bless(&self) -> bool {
        self.hit(self.mouse)
            .is_some_and(|k| k == WINDOW || k.starts_with("426-"))
    }

    /// Puts bag slot `slot` in: the equipment to bless, or gems for it.
    pub(super) fn bless_put(&mut self, slot: usize) {
        let Some(stack) = self.inv.bag[slot].filter(|_| self.bless.is_some()) else {
            return;
        };
        if self.reserved(slot) {
            return;
        }
        if stack.id == gem() {
            self.put_gems(stack.amount);
        } else if !rules::gear::can_bless(stack.id) {
            self.refuse("bless_wrong_item");
        } else if rules::gear::next_bless(stack.bless).is_none() {
            self.refuse("bless_top");
        } else if let Some(b) = &mut self.bless {
            (b.item, b.gems) = (Some((slot, stack.id)), 0);
        }
    }

    pub(super) fn bless_empty(&mut self) {
        if let Some(b) = &mut self.bless {
            (b.item, b.gems) = (None, 0);
        }
    }

    /// Puts in up to `count` more gems, as many as the item takes and the bag has.
    fn put_gems(&mut self, count: u32) {
        let Some((_, needed)) = self.bless_next() else {
            self.refuse("bless_no_item");
            return;
        };
        let most = needed.min(self.inv.count(gem()));
        if let Some(b) = &mut self.bless {
            b.gems = b.gems.saturating_add(count).min(most);
        }
    }

    pub(super) fn bless_click(&mut self, key: &str) {
        match key {
            PUT_ALL => self.put_gems(u32::MAX),
            CANCEL => self.close_shop(),
            ITEM => self.bless_empty(),
            GEMS => {
                if let Some(b) = &mut self.bless {
                    b.gems = b.gems.saturating_sub(1);
                }
            }
            UPGRADE => {
                let (Some(asked), Some((_, needed))) = (self.bless_item(), self.bless_next())
                else {
                    return;
                };
                if self.inv.count(gem()) < needed {
                    self.refuse("bless_no_gems");
                } else if self.bless.as_ref().is_some_and(|b| b.gems < needed) {
                    let needed = net::Arg::Number(needed);
                    self.refuse(net::Line::new("bless_gems_first").with(needed));
                } else {
                    self.bless_ask = Some(asked);
                }
            }
            _ => {}
        }
    }

    pub(super) fn bless_item_under_mouse(&self) -> Option<Stack> {
        let (_, stack) = self.bless_item()?;
        match self.hit(self.mouse)? {
            ITEM => Some(stack),
            PREVIEW => Some(Stack {
                bless: self.bless_next()?.0,
                ..stack
            }),
            _ => None,
        }
    }

    pub(super) fn bless_window(
        &mut self,
        pen: &mut Pen,
        effects: &mut crate::effect::EffectDb,
        vfs: &Vfs,
    ) {
        if self.bless.is_none() {
            return;
        }
        let now = self.clock;
        let (item, next, owned) = (self.bless_item(), self.bless_next(), self.inv.count(gem()));
        let Some(b) = &mut self.bless else { return };
        if item.is_none() {
            b.item = None;
        }
        b.gems = b.gems.min(owned).min(next.map_or(0, |(_, needed)| needed));
        let (gems, won_at) = (b.gems, b.won_at);

        let Some(at) = self.at(WINDOW) else { return };
        self.window(pen, at - RIM, self.size(WINDOW) + 2.0 * RIM);
        self.control(pen, WINDOW, false);
        let title = data::text("bless_title");
        let middle = at + Vec2::new(221.5, 21.0);
        self.heading(pen, title, middle, (300.0, 17.0), arena::GOLD);
        let box_size = Vec2::splat(64.0);
        for (key, shown) in [(ITEM, item.is_some()), (PREVIEW, next.is_some())] {
            let Some(pos) = self.at(key) else { continue };
            if shown && let Some((_, stack)) = item {
                self.icon_at(pen, stack.id, pos, box_size, 64.0);
            } else {
                let word = data::text(if key == ITEM {
                    "bless_equipment"
                } else {
                    "bless_preview"
                });
                self.heading(pen, word, pos + 32.5, (58.0, 14.0), FAINT);
            }
            self.touch(key, pos, self.size(key), true);
        }
        for i in 0..5 {
            let pos = at + GEM_AT + Vec2::X * (GEM_STEP * i as f32);
            let size = Vec2::splat(GEM_BOX);
            if i < gems {
                self.icon_at(pen, gem(), pos, size, GEM_BOX);
            } else if next.is_some_and(|(_, needed)| i >= needed)
                && pen.gfx.texture_size(COVER).is_some()
            {
                pen.f.sprite(COVER, pos, size);
            } else {
                let word = data::text("bless_gem");
                self.heading(pen, word, pos + size / 2.0, (34.0, 13.0), FAINT);
            }
        }
        if let Some(pos) = self.at(GEMS) {
            self.touch(GEMS, pos, self.size(GEMS), true);
        }
        for (key, word, on) in [
            (PUT_ALL, "bless_put_all", true),
            (UPGRADE, "bless_upgrade", next.is_some()),
            (CANCEL, "create_cancel", true),
        ] {
            let Some(at) = self.at(key) else { continue };
            let look = if on { Look::Up } else { Look::Off };
            let wider = Vec2::X * if key == PUT_ALL { PUT_ALL_WIDER } else { 0.0 };
            let place = (at - wider, arena::SMALL + wider);
            self.word_button(pen, key, place, data::text(word), look);
        }

        let lines = match (item, next) {
            (Some((_, stack)), Some((to, needed))) => {
                let values = [data::percent(stack.bless), data::percent(to)];
                let text = values
                    .iter()
                    .fold(data::text("bless_next").to_owned(), |line, v| {
                        line.replacen("%s", v, 1)
                    })
                    .replacen("%s", &needed.to_string(), 1);
                let have = data::text("bless_gems").replace("%s", &data::number(owned));
                vec![
                    ("426-2753", data::text("bless_put_gems").to_owned()),
                    ("426-2751", text),
                    ("426-2752", have),
                ]
            }
            (Some(_), None) => vec![("426-5229", data::text("bless_top").to_owned())],
            _ => vec![("426-5229", data::text("bless_put_item").to_owned())],
        };
        for (key, text) in lines {
            let Some(pos) = self.at(key) else { continue };
            for (i, line) in self
                .font
                .wrap(&text, self.size(key).x, PX)
                .iter()
                .enumerate()
            {
                let pos = pos + Vec2::Y * (i as f32 * (PX + 3.0));
                pen.text(&self.font, line, pos, PX, WHITE);
            }
        }
        if let (Some(since), Some(pos)) = (won_at, self.at(ITEM)) {
            let age = now - since;
            if effects.period(vfs, WON).is_some_and(|p| age < p) {
                effects.draw_screen(vfs, pen.gfx, pen.f, WON, pos, 1.0, age, false);
            } else if let Some(b) = &mut self.bless {
                b.won_at = None;
            }
        }
    }
}
