//! Where every look is sold (`CDlgWrapShop`, window 502 in `GUI.ini`): gold boxes to choose
//! from, and the hero tries on what is chosen.
use super::*;

const BOX: &str = "art/item_box.png";
/// A box and how far the next one stands, as in `WrapShopBG.dds`.
const BOX_SIZE: f32 = 41.0;
pub(super) const STEP: f32 = 43.0;
/// The box's gold.
const EDGE: f32 = 3.0;
const TOP: f32 = 64.0;
/// The line under the boxes: what is chosen and its price.
const LINE: f32 = 26.0;
/// The buttons, clear of the frame by as much as the boxes are.
const FOOT: f32 = 50.0;
/// What a tab has beside its word.
const TAB_PAD: f32 = 14.0;
const TRY: &str = "mall-try";
const BUY: &str = "mall-buy";

/// The window's size.
pub(super) fn size() -> Vec2 {
    let boxes = Vec2::new(SHOP_COLS as f32, SHOP_ROWS as f32) * STEP;
    Vec2::new(2.0 * GRID_AT.x + boxes.x, TOP + boxes.y + LINE + FOOT)
}

/// Whether `items` are looks to buy with silver. The arena has looks for honor alone.
pub(super) fn sells_looks(items: &[u32]) -> bool {
    let plain = |&id: &u32| data::get().item(id).is_some_and(|i| i.honor == 0);
    items.iter().all(|&id| is_look(id)) && items.iter().any(plain)
}

pub(super) fn category(id: u32) -> ShopTab {
    ShopTab::Kind(match id / 1000 {
        350 => "shop_two",
        360 => "shop_one",
        370 => "mall_bows",
        380 => "mall_shields",
        200 => "mall_mounts",
        _ => "mall_garments",
    })
}

impl Ui {
    fn cut(&self, id: u32) -> bool {
        rules::gear::cut_for(id, self.wearer.2)
    }

    /// Chooses an item; one who tries looks on goes on to this one.
    pub(super) fn mall_choose(&mut self, id: u32) {
        let fits = self.cut(id);
        if let Some(shop) = &mut self.shop {
            shop.chosen = Some(id);
            if shop.trying.is_some() && fits {
                shop.trying = Some(id);
            }
        }
    }

    pub(super) fn mall_click(&mut self, key: &str) -> bool {
        let Some(shop) = self.shop.as_mut().filter(|s| s.mall) else {
            return false;
        };
        match key {
            TRY => {
                let chosen = shop.chosen;
                let on = shop.trying.take().is_some();
                let fits = chosen.filter(|&id| !on && self.cut(id));
                if let Some(shop) = &mut self.shop {
                    shop.trying = fits;
                }
            }
            BUY => {
                let (npc, chosen) = (shop.npc, shop.chosen);
                match chosen {
                    Some(item) if self.affords(item) => self.buying = Some((item, npc)),
                    Some(item) => self.shop_acts.push(ShopAct::Buy { npc, item }),
                    None => {}
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn mall_window(&mut self, pen: &mut Pen) {
        let (Some(shop), Some(at)) = (&self.shop, self.at("0-152")) else {
            return;
        };
        let size = self.size("0-152");
        let (page, count) = (shop.page, shop.pages.len());
        let (tabs, tab) = (shop.tabs.clone(), shop.tab);
        let (chosen, trying) = (shop.chosen, shop.trying);
        let goods: Vec<_> = shop.pages[page]
            .iter()
            .map(|&(cell, idx)| (cell, idx, shop.items[idx]))
            .collect();
        self.titled_panel(pen, "0-152", (at, size), data::text("mall_title"), false);

        let left = at.x + GRID_AT.x;
        let wide = SHOP_COLS as f32 * STEP;
        // Each as wide as its word needs, for all words to be of one size.
        let words: Vec<f32> = (tabs.iter())
            .map(|kind| self.font.width(kind.label(), PX) + TAB_PAD)
            .collect();
        let share = wide / words.iter().sum::<f32>();
        let mut x = left;
        for (i, (kind, word)) in tabs.into_iter().zip(words).enumerate() {
            let key = format!("shop_tab {i}");
            let look = if kind == tab { Look::On } else { Look::Up };
            let end = x + word * share;
            let place = Vec2::new(x.round(), at.y + 34.0);
            let size = Vec2::new(end.round() - place.x - 2.0, kit::PILL_H);
            self.word_button(pen, &key, (place, size), kind.label(), look);
            x = end;
        }

        let grid = Vec2::new(left + (STEP - BOX_SIZE) / 2.0, at.y + TOP);
        let side = Vec2::splat(BOX_SIZE);
        for cell in 0..SHOP_COLS * SHOP_ROWS {
            pen.picture(BOX, grid + cell_pos(cell, SHOP_COLS) * STEP, side);
        }
        for (cell, idx, id) in goods {
            let pos = grid + cell_pos(cell, SHOP_COLS) * STEP;
            self.touch(format!("shop {idx}"), pos, side, false);
            let (inner, room) = (pos + EDGE, side - 2.0 * EDGE);
            if chosen == Some(id) || self.over(pos, side) {
                pen.fill(inner, room, [1.0, 0.74, 0.32, 0.2]);
            }
            self.item_cell(pen, Stack::new(id, 1), inner, room);
            if !self.cut(id) {
                pen.fill(inner, room, UNFIT);
            }
            if chosen == Some(id) {
                pen.outline(pos, side, WHITE);
                pen.outline(pos + 1.0, side - 2.0, WHITE);
            }
        }

        let line = at.y + TOP + SHOP_ROWS as f32 * STEP + 7.0;
        if let Some(item) = chosen.and_then(|id| data::get().item(id)) {
            let price = data::number(item.price);
            let room = self.font.width(&price, PX);
            let end = left + wide - 2.0;
            let color = if self.silver >= item.price {
                WHITE
            } else {
                RED
            };
            pen.text(&self.font, &price, Vec2::new(end - room, line), PX, color);
            let coins = Vec2::new(26.0, 13.0);
            let beside = Vec2::new(end - room - coins.x - 5.0, line + 1.0);
            pen.picture("art/silver.png", beside, coins);
            let name = beside.x - left - 8.0;
            self.fitted(
                pen,
                &item.name,
                Vec2::new(left + 2.0, line),
                name,
                PX,
                WHITE,
            );
        }

        let foot = at.y + size.y - FOOT + 10.0;
        if count > 1 {
            let label = format!("{} / {count}", page + 1);
            let middle = Vec2::new(left + 48.0, foot + kit::PILL_H / 2.0);
            let ink = self.font.ink_center(&label, PX, pen.dpi);
            let place = pen.f.snap_point(middle - ink);
            pen.text(&self.font, &label, place, PX, WHITE);
        }
        for (key, section, x, shown) in [
            ("152-1550", "button203", 0.0, page > 0),
            ("152-1551", "button204", 80.0, page + 1 < count),
        ] {
            if shown {
                let size = self.size(key);
                let place = Vec2::new(left + x, foot + ((kit::PILL_H - size.y) / 2.0).round());
                self.picture_icon(pen, key, section, place, size);
            }
        }
        let fits = chosen.is_some_and(|id| self.cut(id));
        let right = left + wide;
        for (key, word, x, look) in [
            (
                TRY,
                "mall_try",
                226.0,
                match trying {
                    Some(_) => Look::On,
                    None if fits => Look::Up,
                    None => Look::Off,
                },
            ),
            (
                BUY,
                "mall_buy",
                136.0,
                match chosen {
                    Some(_) => Look::Up,
                    None => Look::Off,
                },
            ),
            ("152-1104", "shop_close", 64.0, Look::Up),
        ] {
            let wide = if key == TRY { 82.0 } else { arena::SMALL.x };
            let place = (Vec2::new(right - x, foot), Vec2::new(wide, kit::PILL_H));
            self.word_button(pen, key, place, data::text(word), look);
        }
    }
}
