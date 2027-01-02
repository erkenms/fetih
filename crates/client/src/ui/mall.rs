//! Where every look is sold: each worn by the hero, those that differ by colour together, and the
//! chosen one large (the client's Garment Shop, window 502 in `GUI.ini`, sells icons). The
//! wardrobe is the same window the other way round, with what the hero wears beside it.
use super::*;
use rules::looks::Part;

use super::subclass::GREY;

const SIZE: Vec2 = Vec2::new(700.0, 450.0);
const COLS: usize = 5;
const ROWS: usize = 3;
/// Where the cards and the stage begin: on the left and the right, or in the wardrobe the
/// other way round.
const CARDS_LEFT: [f32; 2] = [18.0, 281.0];
const STAGE_LEFT: [f32; 2] = [433.0, 18.0];
const CARDS_TOP: f32 = 66.0;
const CARD: Vec2 = Vec2::new(77.0, 102.0);
const CARD_STEP: Vec2 = Vec2::new(81.0, 107.0);
/// The strip under a card's figure, with its price.
const STRIP: f32 = 19.0;
const STAGE_TOP: f32 = 37.0;
const STAGE: Vec2 = Vec2::new(249.0, 225.0);
/// The colours under the stage's name, which make it lower where they are many.
const COLOUR: f32 = 33.0;
const COLOUR_STEP: f32 = 36.0;
const COLOUR_COLS: usize = 7;
/// From the stage's foot to the colours, and the room there is for both.
const NAMED: f32 = 25.0;
const STAGE_ROOM: f32 = 303.0;
const WAYS: f32 = 347.0;
const WAY: Vec2 = Vec2::new(122.0, 46.0);
const FOOT: f32 = 407.0;
const ARROW: Vec2 = Vec2::new(30.0, 22.0);
/// What a tab has beside its word.
const TAB_PAD: f32 = 14.0;
const PRICE: f32 = 15.0;
/// The boxes of what the hero wears, down both sides of the wardrobe's stage.
const WEARS: f32 = 38.0;
/// How long a look is tried on, as in the original.
const TRY_MS: f64 = 60_000.0;
/// What is left of the window meanwhile, over the menu, for the hero to be seen.
const BAR: Vec2 = Vec2::new(480.0, 66.0);
const BAR_FOOT: f32 = 110.0;
const DIM: [f32; 4] = [0.03, 0.07, 0.1, 0.72];
const WEAR: &str = "mall-wear";
const TRY: &str = "mall-try";
const BUY: &str = "mall-buy";
const EDGE: [[f32; 4]; 3] = [
    kit::rgb(70, 48, 20),
    kit::rgb(232, 204, 120),
    kit::rgb(150, 112, 48),
];

/// A figure that wears a look, in a box of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Worn {
    pub id: u32,
    pub at: Vec2,
    pub size: Vec2,
    /// The chosen one, which moves.
    pub large: bool,
    /// Not in the wardrobe.
    pub dim: bool,
    /// With its weapons, rather than what it wears alone.
    pub armed: bool,
}

/// Whether `items` are looks to buy with silver. The arena has looks for honor alone.
pub(super) fn sells_looks(items: &[u32]) -> bool {
    let plain = |&id: &u32| data::get().item(id).is_some_and(|i| i.honor == 0);
    items.iter().all(|&id| rules::gear::is_look(id)) && items.iter().any(plain)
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

/// Worn whole, rather than held.
fn dresses(id: u32) -> bool {
    matches!(Part::of(id), Some(Part::Garment | Part::Mount))
}

/// What an empty box of the wardrobe shows, darkened.
fn plain(part: Part) -> u32 {
    data::get().items[match part {
        Part::Garment => "dress",
        Part::Mount => "maroon_steed",
        Part::OneHanded => "steel_blade",
        Part::TwoHanded => "wood_glaive",
        Part::Bow => "bamboo_bow",
        Part::Shield => "soft_shield",
    }]
}

fn alike(a: u32, b: u32) -> bool {
    let family = |id| data::get().item(id).and_then(|i| i.family.as_ref());
    a == b || family(a).is_some() && family(a) == family(b) && category(a) == category(b)
}

/// The cards of `tab`, by page: one of each family, those `owned` first, then those that `body`
/// can wear, and the dearest of them first.
pub(super) fn pages(
    items: &[u32],
    tab: ShopTab,
    body: u32,
    owned: &[u32],
) -> Vec<Vec<(usize, usize)>> {
    let tier = |id: u32| data::get().item(id).map_or(0, |i| i.tier);
    let mut all: Vec<_> = (items.iter().copied().enumerate())
        .filter(|&(_, id)| category(id) == tab)
        .collect();
    all.sort_by_key(|&(_, id)| {
        let unfit = !rules::gear::cut_for(id, body);
        (!owned.contains(&id), unfit, 4 - tier(id), id)
    });
    let mut first: Vec<(usize, u32)> = Vec::new();
    for one in all {
        if first.iter().all(|&(_, id)| !alike(id, one.1)) {
            first.push(one);
        }
    }
    let pages = first.chunks(COLS * ROWS);
    let pages = pages.map(|page| page.iter().enumerate().map(|(i, one)| (i, one.0)));
    pages.map(Iterator::collect).collect()
}

fn frame(pen: &mut Pen, at: Vec2, size: Vec2, chosen: bool) {
    for (i, color) in EDGE.into_iter().enumerate() {
        let inset = i as f32 * 0.5;
        let color = if chosen { WHITE } else { color };
        pen.outline(at + inset, size - 2.0 * inset, color);
    }
}

fn ground(pen: &mut Pen, tier: u32, at: Vec2, size: Vec2) {
    pen.picture(&format!("art/look_ground_{}.png", tier.max(1)), at, size);
}

impl ShopUi {
    fn family(&self, of: u32) -> impl Iterator<Item = (usize, u32)> {
        let all = self.items.iter().copied().enumerate();
        all.filter(move |&(_, id)| alike(id, of))
    }

    /// The looks whose icons or models the open page shows.
    pub(super) fn mall_goods(&self) -> Vec<u32> {
        let chosen = self.chosen.filter(|_| self.mall);
        let all = chosen.map(|id| self.family(id).map(|(_, id)| id).collect());
        let mut all: Vec<u32> = all.unwrap_or_default();
        if self.closet {
            all.extend(Part::ALL.map(plain));
        }
        all
    }

    /// The tab, page and choice stay as they were where they can.
    fn refill(&mut self, wardrobe: &looks::Wardrobe) {
        self.owned = wardrobe.0.iter().map(|look| look.0).collect();
        let on_sale = data::get().all_items().filter(|item| item.tier > 0);
        self.items = on_sale.map(|item| item.id).collect();
        self.items.retain(|&id| rules::gear::is_look(id));
        self.items.extend(&self.owned);
        self.items.sort_unstable();
        self.items.dedup();
        self.pages = pages(&self.items, self.tab, self.body, &self.owned);
        self.page = self.page.min(self.pages.len().saturating_sub(1));
    }

    fn cards_at(&self) -> Vec2 {
        Vec2::new(CARDS_LEFT[usize::from(self.closet)], CARDS_TOP)
    }

    /// As wide as `STAGE`, and as high as the chosen look's colours leave it.
    fn stage(&self) -> Vec2 {
        let colours = self.chosen.map_or(0, |id| self.family(id).count());
        let rows = if colours > 1 {
            colours.div_ceil(COLOUR_COLS)
        } else {
            0
        };
        let high = STAGE_ROOM - NAMED - rows as f32 * COLOUR_STEP;
        Vec2::new(STAGE.x, high.min(STAGE.y))
    }

    /// The tab's look `by` cards on from the one tried that fits its visitor.
    fn beside(&self, by: isize) -> Option<u32> {
        let trying = self.trying?;
        let all = self.pages.iter().flatten().map(|&(_, idx)| self.items[idx]);
        let fits = |&id: &u32| alike(id, trying) || rules::gear::cut_for(id, self.body);
        let all: Vec<u32> = all.filter(fits).collect();
        let now = all.iter().position(|&id| alike(id, trying))?;
        let next = (now as isize + by).rem_euclid(all.len() as isize);
        Some(all[next as usize])
    }

    fn stage_at(&self) -> Vec2 {
        Vec2::new(STAGE_LEFT[usize::from(self.closet)], STAGE_TOP)
    }
}

impl Ui {
    fn cut(&self, id: u32) -> bool {
        rules::gear::cut_for(id, self.wearer.2)
    }

    /// Asks before the look in bag slot `slot` goes into the wardrobe for good.
    pub(super) fn keep_look(&mut self, slot: usize) {
        let Some(stack) = self.inv.bag[slot] else {
            return;
        };
        if self.wardrobe.get(stack.id) == Some(None) {
            self.refuse("look_owned");
        } else if self.spot_reserved(Spot::Bag(slot)) {
            self.refuse("item_reserved");
        } else {
            self.dyeing = Some((slot, stack));
        }
    }

    pub fn know_wardrobe(&mut self, wardrobe: looks::Wardrobe) {
        self.wardrobe = wardrobe;
        if let Some(shop) = self.shop.as_mut().filter(|s| s.closet) {
            shop.refill(&self.wardrobe);
        }
    }

    pub(super) fn toggle_wardrobe(&mut self) {
        let open = self.shop.as_ref().is_some_and(|s| s.closet);
        self.close_shop();
        if open {
            return;
        }
        let mut shop = ShopUi::new(0, Vec::new(), self.wearer.0, self.wearer.2);
        (shop.mall, shop.closet) = (true, true);
        shop.refill(&self.wardrobe);
        for &id in &shop.items {
            let tab = category(id);
            if !shop.tabs.contains(&tab) {
                shop.tabs.push(tab);
            }
        }
        self.shop = Some(shop);
        self.closet_part(Part::Garment);
        if let Some(window) = self.controls.get_mut("0-152") {
            window.size = SIZE;
        }
    }

    /// Opens the wardrobe at `part`, at what the hero wears there.
    fn closet_part(&mut self, part: Part) {
        let worn = self.inv.looks[part as usize];
        let Some(shop) = &mut self.shop else { return };
        let kind = |&&id: &&u32| Part::of(id) == Some(part);
        let Some(&first) = shop.items.iter().find(kind) else {
            return;
        };
        shop.filter(category(first));
        let Some(worn) = worn else { return };
        let holds = |page: &Vec<(usize, usize)>| {
            (page.iter()).any(|&(_, idx)| alike(shop.items[idx], worn))
        };
        shop.page = shop.pages.iter().position(holds).unwrap_or(0);
        shop.chosen = Some(worn);
    }

    fn bagged_look(&self, id: u32) -> Option<usize> {
        let of = |slot: &Option<Stack>| slot.is_some_and(|s| s.id == id);
        self.inv.bag.iter().position(of)
    }

    /// Chooses an item; one who tries looks on goes on to this one.
    pub(super) fn mall_choose(&mut self, id: u32) {
        let fits = self.cut(id);
        if let Some(shop) = &mut self.shop {
            shop.chosen = Some(id);
            shop.lent &= dresses(id);
            if shop.trying.is_some() && fits {
                (shop.trying, shop.tried_at) = (Some(id), self.clock);
            }
        }
    }

    pub(super) fn mall_click(&mut self, key: &str) -> bool {
        let Some(shop) = self.shop.as_mut().filter(|s| s.mall) else {
            return false;
        };
        if let Some(i) = index::<usize>(key, "mall-part ") {
            self.closet_part(Part::ALL[i]);
            return true;
        }
        match key {
            WEAR => {
                let Some((id, part)) = shop.chosen.and_then(|id| Some((id, Part::of(id)?))) else {
                    return true;
                };
                let worn = &mut self.inv.looks[part as usize];
                *worn = Some(id).filter(|_| *worn != Some(id));
                let (to, sound) = match *worn {
                    Some(_) => (*worn, "sound/Equip.wav"),
                    None => (None, "sound/Unequip.wav"),
                };
                self.shop_acts.push(ShopAct::Wear(part, to));
                self.sounds.push(sound);
            }
            "mall-keep" => {
                if let Some(slot) = shop.chosen.and_then(|id| self.bagged_look(id)) {
                    self.keep_look(slot);
                }
            }
            "mall-back" => self.end_trial(),
            "mall-last" | "mall-next" => self.try_beside(if key == "mall-next" { 1 } else { -1 }),
            TRY => {
                let fits = |&id: &u32| rules::gear::cut_for(id, shop.body);
                shop.trying = shop.chosen.filter(fits);
                shop.tried_at = self.clock;
            }
            BUY => {
                let (npc, lent) = (shop.npc, shop.lent);
                let Some(item) = shop.chosen else { return true };
                if self.affords(item) {
                    self.buying = Some((item, npc, lent));
                } else {
                    self.shop_acts.push(ShopAct::Look { item, lent });
                }
            }
            "mall-kept" => shop.lent = false,
            "mall-lent" => shop.lent = true,
            _ => return false,
        }
        true
    }

    pub fn trying(&self) -> bool {
        self.shop.as_ref().is_some_and(|s| s.trying.is_some())
    }

    /// The window comes back, at the page of the look last tried.
    pub(super) fn end_trial(&mut self) {
        let Some(shop) = &mut self.shop else { return };
        let Some(tried) = shop.trying.take() else {
            return;
        };
        let holds = |page: &Vec<(usize, usize)>| {
            (page.iter()).any(|&(_, idx)| alike(shop.items[idx], tried))
        };
        shop.page = shop.pages.iter().position(holds).unwrap_or(shop.page);
    }

    pub(super) fn try_beside(&mut self, by: isize) {
        if let Some(id) = self.shop.as_ref().and_then(|s| s.beside(by)) {
            self.mall_choose(id);
        }
    }

    /// The figures of the open page, the chosen look's first.
    pub fn mall_figures(&self) -> Vec<Worn> {
        let open = |s: &&ShopUi| s.mall && s.trying.is_none();
        let (Some(shop), Some(at)) = (self.shop.as_ref().filter(open), self.at("0-152")) else {
            return Vec::new();
        };
        let side = if shop.closet { WEARS } else { 0.0 };
        let large = shop.chosen.map(|id| Worn {
            id,
            at: at + shop.stage_at() + Vec2::new(8.0 + side, 8.0),
            size: shop.stage() - Vec2::new(16.0 + 2.0 * side, 16.0),
            large: true,
            dim: false,
            armed: shop.closet,
        });
        let cards = self
            .mall_cards()
            .into_iter()
            .filter(|&(_, id, _)| dresses(id));
        let cards = cards.map(|(_, id, at)| Worn {
            id,
            at: at + 3.0,
            size: CARD - Vec2::new(6.0, 6.0 + STRIP),
            large: false,
            dim: shop.closet && !self.wardrobe.has(id),
            armed: false,
        });
        large.into_iter().chain(cards).collect()
    }

    /// What the figures of the open page and the next wear.
    #[cfg(target_arch = "wasm32")]
    pub fn mall_ahead(&self) -> Vec<u32> {
        let Some(shop) = self.shop.as_ref().filter(|s| s.mall) else {
            return Vec::new();
        };
        let cards = shop.pages.iter().skip(shop.page).take(2).flatten();
        let ids = cards.map(|&(_, idx)| shop.items[idx]);
        ids.filter(|&id| dresses(id)).collect()
    }

    /// Where the page's cards stand, each with the colour of its family that is chosen.
    fn mall_cards(&self) -> Vec<(usize, u32, Vec2)> {
        let (Some(shop), Some(at)) = (&self.shop, self.at("0-152")) else {
            return Vec::new();
        };
        let page = shop.pages.get(shop.page).into_iter().flatten();
        page.map(|&(cell, idx)| {
            let at = at + shop.cards_at() + cell_pos(cell, COLS) * CARD_STEP;
            let chosen = shop.chosen.filter(|&id| alike(id, shop.items[idx]));
            let own = chosen.and_then(|id| shop.items.iter().position(|&i| i == id));
            let idx = own.unwrap_or(idx);
            (idx, shop.items[idx], at)
        })
        .collect()
    }

    /// The colours of a look beside each other, the chosen one marked.
    fn colours(&mut self, pen: &mut Pen, at: Vec2, cols: usize, colours: Vec<(usize, u32)>) {
        let chosen = self.shop.as_ref().and_then(|s| s.chosen);
        for (i, (idx, id)) in colours.into_iter().enumerate() {
            let pos = at + cell_pos(i, cols) * COLOUR_STEP;
            let side = Vec2::splat(COLOUR);
            self.touch(format!("shop {idx}"), pos, side, false);
            pen.picture("art/item_box.png", pos, side);
            self.item_picture(pen, id, pos + 2.0, side - 4.0, 0.0);
            if chosen == Some(id) {
                pen.outline(pos, side, WHITE);
                pen.outline(pos + 0.5, side - 1.0, WHITE);
            }
        }
    }

    fn mall_arrow(&mut self, pen: &mut Pen, key: &str, at: Vec2, shown: bool, on: bool) {
        let tint = match (shown, self.held(key)) {
            (false, _) => [1.0, 1.0, 1.0, 0.35],
            (true, true) => MENU_HELD,
            (true, false) => WHITE,
        };
        let (u0, u1) = if on { (1.0, 0.0) } else { (0.0, 1.0) };
        let path = "art/button_back.png";
        if pen.gfx.texture_size(path).is_some() {
            pen.f.quad(path, at, ARROW, [u0, 0.0, u1, 1.0], tint);
        }
        if shown {
            self.touch_icon(key, at, ARROW);
        }
    }

    /// While a look is tried on: its name and price, its colours, and the looks beside it.
    fn trial(&mut self, pen: &mut Pen, id: u32, left: f64) {
        let Some(shop) = &self.shop else { return };
        let (lent, colours) = (shop.lent, shop.family(id).collect::<Vec<_>>());
        let Some(item) = data::get().item(id) else {
            return;
        };
        let (mut size, row) = (BAR, colours.len() as f32 * COLOUR_STEP);
        if colours.len() > 1 {
            size = Vec2::new(size.x.max(row + 28.0), size.y + COLOUR_STEP + 2.0);
        }
        let screen = self.screen;
        let at = Vec2::new((screen.x - size.x) / 2.0, screen.y - BAR_FOOT - size.y).floor();
        self.window(pen, at, size);
        self.touch("mall-bar", at, size, false);
        let mid = at.x + size.x / 2.0;
        if colours.len() > 1 {
            let at = Vec2::new((mid - (row - 3.0) / 2.0).round(), at.y + 12.0);
            self.colours(pen, at, usize::MAX, colours);
        }
        let top = at.y + size.y - BAR.y;
        let left_edge = mid - BAR.x / 2.0;
        let middle = top + BAR.y / 2.0;
        let arrow = middle - ARROW.y / 2.0;
        let (first, last) = (left_edge + 14.0, left_edge + 250.0);
        self.mall_arrow(pen, "mall-last", Vec2::new(first, arrow), true, false);
        self.mall_arrow(pen, "mall-next", Vec2::new(last, arrow), true, true);
        let center = (first + last + ARROW.x) / 2.0;
        let room = last - first - ARROW.x - 12.0;
        let head = Vec2::new(center, middle - 9.0);
        self.heading(pen, &item.name, head, (room, 15.0), arena::GOLD);
        let price = looks::cost(item, lent).map_or(String::new(), looks::Price::shown);
        let seconds = (left / 1000.0).ceil();
        let line = format!("{price}   {seconds} {}", data::text("mall_seconds"));
        let x = center - self.font.width(&line, PX) / 2.0;
        pen.text(&self.font, &line, Vec2::new(x, middle + 4.0), PX, WHITE);
        for (key, word, x) in [(BUY, "mall_buy", 292.0), ("mall-back", "mall_back", 382.0)] {
            let place = Vec2::new(left_edge + x, middle - kit::PILL_H / 2.0);
            let size = Vec2::new(84.0, kit::PILL_H);
            self.word_button(pen, key, (place, size), data::text(word), Look::Up);
        }
    }

    pub(super) fn mall_window(&mut self, pen: &mut Pen) {
        let tried = self
            .shop
            .as_ref()
            .and_then(|s| Some((s.trying?, s.tried_at)));
        if let Some((id, since)) = tried {
            let left = TRY_MS - (self.clock - since);
            if left > 0.0 {
                return self.trial(pen, id, left);
            }
            self.end_trial();
        }
        let (Some(shop), Some(at)) = (&self.shop, self.at("0-152")) else {
            return;
        };
        let (page, count) = (shop.page, shop.pages.len());
        let (tabs, tab) = (shop.tabs.clone(), shop.tab);
        let (chosen, lent, size) = (shop.chosen, shop.lent, shop.stage());
        let (closet, cards_at, stage_at) = (shop.closet, shop.cards_at(), shop.stage_at());
        let cards: Vec<_> = (self.mall_cards().into_iter())
            .map(|(idx, id, at)| (idx, id, at, shop.family(id).count()))
            .collect();
        let colours: Vec<_> = chosen.map_or(Vec::new(), |id| shop.family(id).collect());
        let title = if closet { "wardrobe" } else { "mall_title" };
        self.titled_panel(pen, "0-152", (at, SIZE), data::text(title), false);

        let left = at.x + cards_at.x;
        let wide = (COLS - 1) as f32 * CARD_STEP.x + CARD.x;
        // Each as wide as its word needs, for all words to be of one size.
        let words: Vec<f32> = (tabs.iter())
            .map(|kind| self.font.width(kind.label(), PX) + TAB_PAD)
            .collect();
        let share = (wide + 2.0) / words.iter().sum::<f32>();
        let mut x = left;
        for (i, (kind, word)) in tabs.into_iter().zip(words).enumerate() {
            let key = format!("shop_tab {i}");
            let look = if kind == tab { Look::On } else { Look::Up };
            let end = x + word * share;
            let place = Vec2::new(x.round(), at.y + STAGE_TOP);
            let size = Vec2::new(end.round() - place.x - 2.0, kit::PILL_H);
            self.word_button(pen, &key, (place, size), kind.label(), look);
            x = end;
        }

        for (idx, id, pos, colours) in cards {
            let tier = data::get().item(id).map_or(1, |i| i.tier);
            self.touch(format!("shop {idx}"), pos, CARD, false);
            ground(pen, tier, pos, CARD);
            if self.over(pos, CARD) {
                pen.fill(pos, CARD, [1.0, 0.74, 0.32, 0.12]);
            }
            let strip = pos + Vec2::new(0.0, CARD.y - STRIP);
            pen.fill(strip, Vec2::new(CARD.x, STRIP), [0.0, 0.0, 0.0, 0.45]);
            if !dresses(id) {
                let room = Vec2::new(CARD.x, CARD.y - STRIP) - 12.0;
                self.item_picture(pen, id, pos + 6.0, room, 0.0);
            }
            let owned = self.wardrobe.get(id);
            if closet && owned.is_none() {
                pen.fill(pos, CARD, DIM);
            }
            let worn = Part::of(id).is_some_and(|part| self.inv.looks[part as usize] == Some(id));
            let (word, color) = match owned {
                Some(Some(lease)) => (lease_left(lease), RED),
                _ if closet && worn => (data::text("wardrobe_worn").into(), arena::GOLD),
                Some(None) if closet => (String::new(), WHITE),
                Some(None) => (data::text("mall_owned").into(), arena::GOLD),
                None => {
                    let price = (data::get().item(id)).and_then(|i| looks::cost(i, false));
                    let shown = price.map_or(String::new(), looks::Price::shown);
                    (shown, if closet { GREY } else { WHITE })
                }
            };
            let end = pos.x + CARD.x - 6.0 - self.font.width(&word, PX);
            pen.text(&self.font, &word, Vec2::new(end, strip.y + 3.0), PX, color);
            if closet && worn {
                pen.outline(pos + 2.0, CARD - 4.0, arena::GOLD);
            }
            if colours > 1 {
                if !pen.gfx.has(tree::DISC) {
                    pen.gfx.upload(tree::DISC, &tree::disc_picture());
                }
                let dots = [
                    kit::rgb(214, 30, 30),
                    kit::rgb(40, 110, 230),
                    kit::rgb(245, 200, 40),
                ];
                for (i, color) in dots.into_iter().enumerate() {
                    let at = pos + Vec2::new(4.0 + i as f32 * 8.0, 4.0);
                    pen.tinted(tree::DISC, at, Vec2::splat(14.0), BLACK);
                    pen.tinted(tree::DISC, at + 2.0, Vec2::splat(10.0), color);
                }
            }
            frame(pen, pos, CARD, chosen == Some(id));
        }

        let foot = at.y + FOOT;
        if count > 1 {
            let label = format!("{} / {count}", page + 1);
            let middle = Vec2::new(left + 60.0, foot + kit::PILL_H / 2.0);
            let ink = self.font.ink_center(&label, PX, pen.dpi);
            pen.text(
                &self.font,
                &label,
                pen.f.snap_point(middle - ink),
                PX,
                WHITE,
            );
            for (key, x, shown, on) in [
                ("152-1550", 0.0, page > 0, false),
                ("152-1551", 90.0, page + 1 < count, true),
            ] {
                let place = Vec2::new(left + x, foot + (kit::PILL_H - ARROW.y) / 2.0);
                self.mall_arrow(pen, key, place, shown, on);
            }
        }

        let stage = at + stage_at;
        let item = chosen.and_then(|id| data::get().item(id));
        ground(pen, item.map_or(1, |i| i.tier), stage, size);
        frame(pen, stage, size, false);
        if closet {
            for (i, part) in Part::ALL.into_iter().enumerate() {
                let side = Vec2::splat(WEARS);
                let x = [6.0, STAGE.x - WEARS - 6.0][i / 3];
                let pos =
                    stage + Vec2::new(x, 6.0 + (i % 3) as f32 * (size.y - WEARS - 12.0) / 2.0);
                self.touch(format!("mall-part {i}"), pos, side, false);
                pen.picture("art/item_box.png", pos, side);
                let worn = self.inv.looks[i];
                self.item_picture(pen, worn.unwrap_or(plain(part)), pos + 3.0, side - 6.0, 0.0);
                if worn.is_none() {
                    pen.fill(pos + 2.0, side - 4.0, DIM);
                }
                if self.over(pos, side) {
                    pen.outline(pos, side, WHITE);
                }
            }
        }
        // In the wardrobe for good, or in the bag to be put there.
        let put = chosen.is_some_and(|id| {
            self.wardrobe.get(id) == Some(None) || self.bagged_look(id).is_some()
        });
        if let Some(item) = item {
            let px = self.title.fit(&item.name, STAGE.x, 15.0);
            let name = Vec2::new(stage.x, stage.y + size.y + 5.0);
            pen.shaded(&self.title, &item.name, name, 1.0, px, arena::GOLD);
            if colours.len() > 1 {
                let at = stage + Vec2::new(0.0, size.y + NAMED);
                self.colours(pen, at, COLOUR_COLS, colours);
            }
            let days = data::text("lease_days").replace("%s", &looks::DAYS.to_string());
            for (i, (key, word, way)) in [
                ("mall-kept", data::text("mall_kept"), false),
                ("mall-lent", days.as_str(), true),
            ]
            .into_iter()
            .enumerate()
            {
                let Some(price) = looks::cost(item, way).filter(|_| !closet || !put) else {
                    continue;
                };
                let pos = Vec2::new(stage.x + i as f32 * (STAGE.x - WAY.x), at.y + WAYS);
                self.touch(key, pos, WAY, true);
                Self::well(pen, pos, WAY);
                if lent == way {
                    pen.fill(pos, WAY, [0.2, 0.75, 0.85, 0.28]);
                }
                frame(pen, pos, WAY, false);
                let middle = pos.x + WAY.x / 2.0;
                let head = Vec2::new(middle, pos.y + 14.0);
                self.heading(pen, word, head, (WAY.x - 12.0, 13.0), arena::GOLD);
                let price = price.shown();
                let x = middle - self.font.width(&price, PRICE) / 2.0;
                pen.text(&self.font, &price, Vec2::new(x, pos.y + 24.0), PRICE, WHITE);
            }
        }

        let fits = chosen.is_some_and(|id| self.cut(id));
        let try_on = if fits { Look::Up } else { Look::Off };
        let buy = if chosen.is_some() {
            Look::Up
        } else {
            Look::Off
        };
        let close = ("152-1104", "shop_close", 170.0, 79.0, Look::Up);
        let mut buttons = vec![
            (TRY, "mall_try", 0.0, 79.0, try_on),
            (BUY, "mall_buy", 85.0, 79.0, buy),
            close,
        ];
        if closet {
            let owned = chosen.is_some_and(|id| self.wardrobe.has(id));
            let bagged = chosen.is_some_and(|id| self.bagged_look(id).is_some());
            let worn = owned && self.inv.looks.contains(&chosen);
            let wear = match worn {
                true => "wardrobe_off",
                false => "wardrobe_wear",
            };
            let fits = if fits { Look::Up } else { Look::Off };
            buttons = match (owned, bagged, put) {
                (true, _, true) => vec![(WEAR, wear, 0.0, 164.0, fits), close],
                (true, ..) => vec![
                    (WEAR, wear, 0.0, 79.0, fits),
                    (BUY, "mall_buy", 85.0, 79.0, buy),
                    close,
                ],
                (_, true, _) => vec![("mall-keep", "wardrobe_put", 0.0, 164.0, Look::Up), close],
                _ => buttons,
            };
        }
        for (key, word, x, wide, look) in buttons {
            let place = (Vec2::new(stage.x + x, foot), Vec2::new(wide, kit::PILL_H));
            self.word_button(pen, key, place, data::text(word), look);
        }
    }

    /// How long a lent look lasts, on its picture: brass before it begins, then red.
    pub(super) fn lease_label(&self, pen: &mut Pen, stack: Stack, at: Vec2, size: Vec2) {
        let Some(lease) = stack.lease else { return };
        let color = match lease {
            looks::Lease::Days(_) => kit::rgb(0xf0, 0xc0, 0x40),
            looks::Lease::Until(_) => kit::rgb(0xff, 0x50, 0x40),
        };
        let words = lease_left(lease);
        let px = self.font.fit(&words, size.x - 2.0, 11.0);
        let x = at.x + size.x - self.font.width(&words, px) - 1.0;
        let at = Vec2::new(x, at.y + size.y - px - 2.0);
        pen.edged(&self.font, &words, at, px, color, true);
    }
}

pub(super) fn size() -> Vec2 {
    SIZE
}

/// Unix milliseconds.
pub(super) fn wall_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    use std::time::{SystemTime, UNIX_EPOCH};
    #[cfg(target_arch = "wasm32")]
    use web_time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0.0, |now| now.as_secs_f64() * 1000.0)
}

/// In days, and at the end in hours or minutes.
pub(super) fn lease_left(lease: looks::Lease) -> String {
    let minutes = lease.left(wall_ms());
    let (key, one) = match minutes {
        1440.. => ("lease_days", 1440),
        60.. => ("lease_hours", 60),
        _ => ("lease_minutes", 1),
    };
    data::text(key).replace("%s", &minutes.div_ceil(one).to_string())
}
