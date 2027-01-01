//! Flowers for women and gifts for men: who was given most (`CDlgFlowerRank`, `CDlgGiftRank`),
//! the heart that says one came (`CDlgGetFlower`), and picking whom to give one.

use super::*;
use data::Present;

const ROWS: usize = 10;
const ROW_H: f32 = 20.0;
const LABEL_PX: f32 = 13.0;
const HEADER: [f32; 4] = kit::rgb(222, 148, 33);
pub(super) const HEART_SIZE: Vec2 = Vec2::new(512.0, 420.0);

/// The ranking window, from its corner: its flowers and gifts reach past the board.
pub(super) const WINDOW: Vec2 = Vec2::new(576.0, 526.0);
const BOARD: [f32; 4] = [44.0, 46.0, 502.0, 462.0];
/// The board's own ground, for the mouse.
const BODY: [f32; 4] = [56.0, 58.0, 478.0, 434.0];
const TITLE: [f32; 4] = [242.0, 64.0, 192.0, 28.0];
/// The corner and width of the four presents' cells, by `Present::index`.
const CELLS: [[f32; 3]; 4] = [
    [132.0, 98.0, 158.0],
    [308.0, 154.0, 196.0],
    [308.0, 98.0, 196.0],
    [132.0, 154.0, 158.0],
];
/// Below a cell's top: today's count, the count of all, and the button.
const LINES: [f32; 3] = [2.0, 16.0, 31.0];
/// Where the list's words start, and how wide they go.
const LIST: (f32, f32) = (104.0, 384.0);
const HEADER_Y: f32 = 211.0;
const ROWS_Y: f32 = 232.0;
const FOOTER_Y: f32 = 451.0;
/// The arrows and the cross.
const SIGN: Vec2 = Vec2::splat(24.0);
const BUTTON: Vec2 = Vec2::new(87.0, 22.0);
/// The ends of a button, kept whole however wide it is.
const BUTTON_CAP: f32 = 4.0;
/// After the last blow, before a heart may cover the middle of the screen.
const CALM_MS: f64 = 8000.0;

struct Open {
    woman: bool,
    page: usize,
    /// The ranking it shows, or today's senders.
    present: Option<Present>,
}

struct Receipt {
    from: String,
    present: Present,
    count: u32,
}

#[derive(Default)]
pub struct Gifts {
    pub mine: net::Gifts,
    pub mark: Option<net::FlowerMark>,
    top: HashMap<Present, Vec<(String, u64)>>,
    open: Option<Open>,
    /// What came and isn't seen yet, the first on show.
    receipts: Vec<Receipt>,
    /// Waiting for a hero to be clicked, to give it this item or today's free one.
    pub picking: Option<Option<u32>>,
    pub acts: Vec<net::Up>,
}

fn present_name(present: Present, many: bool) -> &'static str {
    let many = if many { "presents" } else { "present" };
    data::text(&format!("{many}_{}", present.key()))
}

/// What the client's art calls a flower's effects and marks.
fn art(flower: Present) -> (&'static str, &'static str) {
    match flower.index() {
        0 => ("red", "rr"),
        1 => ("white", "wr"),
        2 => ("NEW", "ly"),
        _ => ("tulip", "tp"),
    }
}

/// The effect that plays once on a woman marked for her flowers as she comes into sight.
pub fn charm(mark: net::FlowerMark) -> &'static str {
    match (mark.flower.index(), mark.today) {
        (0, true) => "red-flower-charm1",
        (0, false) => "red-flower-charm2",
        (1, true) => "white-flower-charm1",
        (1, false) => "white-flower-charm2",
        (2, true) => "NEW-flower-charm1",
        (2, false) => "NEW-flower-charm2",
        (_, true) => "tulip-flower-charm1",
        (_, false) => "tulip-flower-charm2",
    }
}

/// The effect that plays once on a hero putting on a Flower Fairy suit (`CMsgSuitStatus`).
pub fn suit_effect(flower: Present) -> &'static str {
    match flower.index() {
        0 => "TakeOnRoseSuit",
        1 => "TakeOnLilySuit",
        2 => "TakeOnOrchisSuit",
        _ => "TakeOnTulipSuit",
    }
}

/// What plays on who gives a present and on who gets it (`CHero::OnSendFlower`,
/// `CHero::OnSendGift`).
pub fn role_effects(present: Present, count: u32) -> [String; 2] {
    if present.for_woman() {
        let flower = art(present).0;
        ["g", "r"].map(|role| format!("{flower}-flower-{role}-{count}"))
    } else {
        let gift = ["kis", "let", "bee", "jad"][present.index()];
        ["sen", "obt"].map(|role| format!("{role}_{count:03}_{gift}"))
    }
}

/// What fills the screen of both.
pub fn screen_effects(present: Present, count: u32) -> Vec<String> {
    let flower = art(present).0;
    let mut effects = Vec::new();
    if count >= 99 {
        effects.push(if present.for_woman() {
            format!("{flower}-flower-full")
        } else {
            "dot_cha_lig".into()
        });
    }
    if count >= 999 {
        effects.push(format!("{flower}-flower-rain"));
    }
    effects
}

fn fill_in(key: &str, words: &[&str]) -> String {
    (words.iter()).fold(data::text(key).to_string(), |s, w| s.replacen("%s", w, 1))
}

fn gift_art(pen: &mut Pen, art: &str, at: Vec2, size: Vec2, tint: [f32; 4]) {
    let path = format!("art/{art}.png");
    if pen.gfx.texture_size(&path).is_some() {
        pen.f.quad(&path, at, size, [0.0, 0.0, 1.0, 1.0], tint);
    }
}

impl Gifts {
    pub fn ranks(&mut self, present: Present, top: Vec<(String, u64)>) {
        self.top.insert(present, top);
    }

    /// Whether today's free one can be sent.
    pub fn free(&self, level: u32) -> bool {
        self.mine.free && level >= net::FREE_GIFT_LEVEL
    }
}

impl Ui {
    /// Whether the heart may show: it waits for the end of a fight.
    fn heart_shows(&self) -> bool {
        !self.gifts.receipts.is_empty()
            && self.clock - self.fought_at > CALM_MS
            && !self.arena.fighting()
    }

    /// Closes the top one of the presents' windows, if any is open.
    pub(super) fn close_gifts(&mut self) -> bool {
        if self.heart_shows() {
            self.gifts.receipts.remove(0);
            return true;
        }
        self.gifts.open.take().is_some()
    }

    /// Hero `from` gave hero `to`, one of whom is ours, a present.
    pub fn gift_given(&mut self, mine: bool, names: [String; 2], present: Present, count: u32) {
        let [from, to] = names;
        if !mine && self.pm.is_blacklisted(&from) {
            return;
        }
        if let Some(open) = &self.gifts.open
            && open.present == Some(present)
        {
            self.gifts.acts.push(net::Up::GiftRanks(present));
        }
        let line = if mine {
            let key = if present.for_woman() {
                "flowers_sent"
            } else {
                "gifts_sent"
            };
            fill_in(key, &[&to])
        } else {
            let receipt = Receipt {
                from,
                present,
                count,
            };
            let line = receipt.line();
            self.gifts.receipts.push(receipt);
            line
        };
        self.log(ChatMessage {
            channel: Channel::System,
            sender: String::new(),
            target: String::new(),
            body: line,
        });
    }

    /// Gives hero `id`, whose body is `body`, what was picked for it.
    pub fn give_picked(&mut self, id: u32, body: u32) {
        let Some(item) = self.gifts.picking.take() else {
            return;
        };
        let woman = rules::hero::Look::is_female(body);
        if woman == rules::hero::Look::is_female(self.me_body) {
            self.refuse("gifts_other_sex");
            return;
        }
        let slot = match item {
            None => None,
            Some(item) => {
                let present = data::get().item(item).and_then(|i| i.present);
                if present.is_some_and(|p| p.kind.for_woman() != woman) {
                    self.refuse(if woman {
                        "gifts_to_men"
                    } else {
                        "flowers_to_women"
                    });
                    return;
                }
                let free =
                    |i: &usize| self.inv.bag[*i].is_some_and(|s| s.id == item) && !self.offered(*i);
                let slot = (0..BAG).find(free);
                if slot.is_none() {
                    self.refuse("none_left");
                    return;
                }
                slot
            }
        };
        self.gifts.acts.push(net::Up::Gift { to: id, slot });
    }

    pub(super) fn gift_click(&mut self, key: &str) {
        let g = &mut self.gifts;
        match key {
            "gift-flowers" | "gift-gifts" => {
                let woman = key == "gift-flowers";
                if g.open.take().is_none_or(|o| o.woman != woman) {
                    let present = Present::to(woman)[0];
                    g.open = Some(Open {
                        woman,
                        page: 0,
                        present: Some(present),
                    });
                    g.acts.push(net::Up::GiftRanks(present));
                }
            }
            "gift-free" => {
                self.picking_trader = false;
                self.picking_view = false;
                self.picking_team = None;
                g.picking = if g.picking == Some(None) {
                    None
                } else {
                    Some(None)
                };
            }
            "gift-close" => g.open = None,
            "gift-heart-close" | "gift-whisper" | "gift-thank" | "gift-kiss"
                if !g.receipts.is_empty() =>
            {
                let r = g.receipts.remove(0);
                if key == "gift-heart-close" {
                    return;
                }
                let i = self.open_whisper(&r.from, None);
                let line = match (key, r.present.for_woman()) {
                    ("gift-thank", true) => "flowers_thanks",
                    ("gift-thank", false) => "gifts_thanks",
                    ("gift-kiss", true) => "flowers_kiss",
                    ("gift-kiss", false) => "gifts_kiss",
                    _ => return,
                };
                self.pm.sessions[i].input.set(data::text(line));
            }
            _ => {
                let Some(open) = &mut g.open else { return };
                match key {
                    "gift-prev" => open.page = open.page.saturating_sub(1),
                    // Drawing keeps it to the last page.
                    "gift-next" => open.page += 1,
                    "gift-senders" => (open.present, open.page) = (None, 0),
                    _ => {
                        if let Some(present) =
                            key.strip_prefix("gift-rank ").and_then(Present::by_key)
                        {
                            (open.present, open.page) = (Some(present), 0);
                            g.acts.push(net::Up::GiftRanks(present));
                        } else if let Some(present) =
                            key.strip_prefix("gift-suit ").and_then(Present::by_key)
                        {
                            let next = (g.mine.suit != Some(present)).then_some(present);
                            g.acts.push(net::Up::FlowerSuit(next));
                        }
                    }
                }
            }
        }
    }

    /// Draws a hero's flower mark left of its name, `left` further for what is
    /// between them, and clear of the bar, whose half width and foot are `under`.
    pub fn flower_mark(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        mark: net::FlowerMark,
        top: Vec2,
        under: Vec2,
        left: f32,
        px: f32,
        dpi: f32,
        now: f64,
    ) {
        let pen = &mut Pen::new(gfx, f, dpi);
        let kind = art(mark.flower).1;
        // Only the first's glitters, a second a frame.
        let frame = if mark.tier == 1 {
            (now / 1000.0) as u64 % 4 + 1
        } else {
            1
        };
        let snap = |v: f32| pen.snap(v);
        let half_w = snap(self.role_name_width(name, px) / 2.0);
        let side = snap(32.0 * px / PX);
        let gap = snap(6.0 * px / PX);
        let out = (half_w + left).max(snap(under.x)) + gap + side;
        let at = Vec2::new(top.x - out, snap((top.y + under.y - side) / 2.0));
        draw_part(
            pen,
            &format!("data/interface/flower/{kind}{}{frame}.dds", mark.tier),
            at,
            Vec2::splat(side),
            (0.0, 32.0),
        );
    }

    fn gift_text(&self, pen: &mut Pen, s: &str, at: Vec2, w: f32, ink: Ink) {
        let px = self.font.fit(s, w, LABEL_PX);
        let x = match ink.align {
            Align::Left => 0.0,
            Align::Center => (w - self.font.width(s, px)) / 2.0,
        };
        let at = pen.f.snap_point(at + Vec2::new(x, (LABEL_PX - px) / 2.0));
        for off in [Vec2::X, Vec2::Y, Vec2::ONE] {
            pen.text(&self.font, s, at + off, px, BLACK);
        }
        pen.text(&self.font, s, at, px, ink.color);
    }

    fn gift_button(
        &mut self,
        pen: &mut Pen,
        key: String,
        label: &str,
        at: Vec2,
        w: f32,
        enabled: bool,
    ) {
        // The list on show, or the Flower Fairy suit worn, keeps its button down.
        let shown = self.gifts.open.as_ref().is_some_and(|o| match o.present {
            Some(p) => key.strip_prefix("gift-rank ") == Some(p.key()),
            None => key == "gift-senders",
        }) || self
            .gifts
            .mine
            .suit
            .is_some_and(|p| key.strip_prefix("gift-suit ") == Some(p.key()));
        let (art, tint, color) = if !enabled {
            (
                "art/ranking_button.png",
                [0.55, 0.55, 0.55, 1.0],
                [0.55, 0.55, 0.55, 1.0],
            )
        } else if shown || self.held(&key) {
            ("art/ranking_button_on.png", WHITE, WHITE)
        } else {
            ("art/ranking_button.png", WHITE, kit::rgb(247, 219, 173))
        };
        if pen.gfx.texture_size(art).is_some() {
            let cap = BUTTON_CAP / BUTTON.x;
            for (x, wide, u0, u1) in [
                (0.0, BUTTON_CAP, 0.0, cap),
                (BUTTON_CAP, w - 2.0 * BUTTON_CAP, cap, 1.0 - cap),
                (w - BUTTON_CAP, BUTTON_CAP, 1.0 - cap, 1.0),
            ] {
                let size = Vec2::new(wide, BUTTON.y);
                pen.f
                    .quad(art, at + Vec2::new(x, 0.0), size, [u0, 0.0, u1, 1.0], tint);
            }
        }
        let size = Vec2::new(w, BUTTON.y);
        let px = self.font.fit(label, w - 12.0, LABEL_PX);
        let words = Vec2::new(self.font.width(label, px), px + 2.0);
        let p = pen.f.snap_point(at + (size - words) / 2.0);
        pen.text(&self.font, label, p, px, color);
        if enabled {
            self.touch(key, at, size, true);
        }
    }

    fn gift_sign(&mut self, pen: &mut Pen, key: &str, art: &str, at: Vec2) {
        let held = self.held(key);
        let tint = if held { MENU_HELD } else { WHITE };
        gift_art(pen, art, at, SIGN, tint);
        self.touch_icon(key, at, SIGN);
    }

    fn gift_close(&mut self, pen: &mut Pen, key: &str, center: Vec2) {
        // The cross occupies the first 20×20 of the 24×24 sign.
        let tint = if self.held(key) { MENU_HELD } else { WHITE };
        gift_art(pen, "ranking_close", center - 10.0, SIGN, tint);
        let (at, size) = close_target(center - SIGN / 2.0, SIGN);
        self.touch(key, at, size, true);
    }

    pub(super) fn gift_window(&mut self, pen: &mut Pen, woman: bool) {
        let Some(open) = &self.gifts.open else {
            return;
        };
        let (whose, present) = (open.woman, open.present);
        let own = whose == woman;
        let at = self.at("0-gift").unwrap();
        let pos = |x: f32, y: f32| at + Vec2::new(x, y);
        let [x, y, w, h] = BODY;
        self.touch("0-gift", pos(x, y), Vec2::new(w, h), false);
        // The gold border is 8 px wide inside the board.
        let close = pos(x + w - 8.0, y + 8.0) + Vec2::new(-16.0, 16.0);

        let mut piece = |art: &str, [x, y, w, h]: [f32; 4]| {
            gift_art(pen, art, pos(x, y), Vec2::new(w, h), WHITE);
        };
        piece("ranking_board", BOARD);
        if whose {
            // The flowers round it are the ranking's.
            let flower = ["rose", "lily", "orchid", "tulip"][present.map_or(0, |p| p.index())];
            piece(&format!("flowers_{flower}_top"), [0.0, 0.0, 352.0, 400.0]);
            piece(
                &format!("flowers_{flower}_bottom"),
                [318.0, 158.0, 258.0, 354.0],
            );
        } else {
            piece("gifts_top", [0.0, -12.0, 285.0, 470.0]);
            piece("gifts_bottom", [396.0, 212.0, 180.0, 320.0]);
        }
        let (title, label_color) = if whose {
            ("flowers_ranking", kit::rgb(255, 60, 48))
        } else {
            ("gifts_ranking", kit::rgb(255, 156, 57))
        };
        let title = data::text(title);
        let [x, y, w, h] = TITLE;
        let px = self.title.fit(title, w - 4.0, 18.0);
        let middle = pos(x, y) + Vec2::new(w, h) / 2.0;
        let p = pen
            .f
            .snap_point(middle - self.title.ink_center(title, px, pen.dpi));
        pen.text(&self.title, title, p, px, kit::rgb(255, 150, 82));

        let ink = |color, align| Ink { color, align };
        for p in Present::to(whose) {
            let [x, y, w] = CELLS[p.index()];
            if own {
                let counts = [
                    ("gifts_today", self.gifts.mine.today[p.index()]),
                    ("gifts_all", self.gifts.mine.total[p.index()]),
                ];
                for ((key, count), dy) in counts.into_iter().zip(LINES) {
                    let label = fill_in(key, &[present_name(p, true)]);
                    let at = pos(x, y + dy);
                    let wide = self.font.width(&label, LABEL_PX).min(w - 52.0);
                    self.gift_text(pen, &label, at, wide, ink(label_color, Align::Left));
                    let count = data::number(count);
                    let x = wide + 6.0;
                    let at = at + Vec2::new(x, 0.0);
                    self.gift_text(pen, &count, at, w - x, ink(WHITE, Align::Left));
                }
            }
            let dy = LINES[if own { 2 } else { 1 }];
            self.gift_button(
                pen,
                format!("gift-rank {}", p.key()),
                &fill_in("gifts_board", &[present_name(p, false)]),
                pos(x - 4.0, y + dy),
                130.0,
                true,
            );
        }

        let (left, wide) = LIST;
        let rows: Vec<Vec<String>>;
        let (heads, columns): (Vec<&str>, Vec<(f32, f32)>);
        if let Some(present) = present {
            let top = self.gifts.top.get(&present).map_or(&[][..], Vec::as_slice);
            heads = ["gift_rank", "gift_name", "gift_quantity"]
                .map(data::text)
                .into();
            columns = vec![(0.0, 0.18), (0.18, 0.5), (0.68, 0.32)];
            rows = (top.iter().enumerate())
                .map(|(i, (name, n))| vec![(i + 1).to_string(), name.clone(), data::number(*n)])
                .collect();
        } else {
            heads = std::iter::once(data::text("gift_name"))
                .chain(Present::to(whose).map(|p| present_name(p, false)))
                .collect();
            columns = vec![
                (0.0, 0.32),
                (0.32, 0.17),
                (0.49, 0.17),
                (0.66, 0.17),
                (0.83, 0.17),
            ];
            rows = (self.gifts.mine.senders.iter())
                .map(|(name, n)| {
                    std::iter::once(name.clone())
                        .chain(n.map(data::number))
                        .collect()
                })
                .collect();
        }
        let pages = rows.len().div_ceil(ROWS).max(1);
        let page = {
            let open = self.gifts.open.as_mut().unwrap();
            open.page = open.page.min(pages - 1);
            open.page
        };
        for (head, (cx, cw)) in heads.iter().zip(&columns) {
            let at = pos(left + cx * wide, HEADER_Y);
            self.gift_text(pen, head, at, cw * wide, ink(HEADER, Align::Center));
        }
        for (i, row) in rows.iter().skip(page * ROWS).take(ROWS).enumerate() {
            let mine = present.is_some() && row[1] == self.me;
            let color = if mine { HEADER } else { WHITE };
            for (cell, (cx, cw)) in row.iter().zip(&columns) {
                let at = pos(left + cx * wide, ROWS_Y + i as f32 * ROW_H + 3.0);
                self.gift_text(pen, cell, at, cw * wide, ink(color, Align::Center));
            }
        }
        if rows.is_empty() && present.is_none() {
            let s = data::text(if whose { "flowers_none" } else { "gifts_none" });
            let at = pos(left, ROWS_Y + 4.5 * ROW_H);
            self.gift_text(pen, s, at, wide, ink(WHITE, Align::Center));
        }

        let suit = (whose && own)
            .then(|| present.or(self.gifts.mine.suit))
            .flatten();
        let pager_x = if suit.is_some() { 76.0 } else { left };
        let pager_w = if suit.is_some() { 34.0 } else { 50.0 };
        self.gift_sign(pen, "gift-prev", "ranking_back", pos(pager_x, FOOTER_Y - 1.0));
        let label = format!("{}/{pages}", page + 1);
        let at = pos(pager_x + 24.0, FOOTER_Y + 3.0);
        self.gift_text(pen, &label, at, pager_w, ink(WHITE, Align::Center));
        self.gift_sign(
            pen,
            "gift-next",
            "ranking_next",
            pos(pager_x + 24.0 + pager_w + 2.0, FOOTER_Y - 1.0),
        );
        if own {
            let label = data::text("gift_senders");
            let (sx, sw) = if suit.is_some() {
                (172.0, 122.0)
            } else {
                (left + 130.0, 130.0)
            };
            self.gift_button(pen, "gift-senders".into(), label, pos(sx, FOOTER_Y), sw, true);
        }
        if let Some(flower) = suit {
            self.gift_button(
                pen,
                format!("gift-suit {}", flower.key()),
                &fill_in("flowers_fairy", &[present_name(flower, false)]),
                pos(306.0, FOOTER_Y),
                108.0,
                self.gifts.mine.suits[flower.index()],
            );
        }
        self.gift_close(pen, "gift-close", close);
    }

    pub(super) fn heart_window(&mut self, pen: &mut Pen) {
        if !self.heart_shows() {
            return;
        }
        let receipt = &self.gifts.receipts[0];
        let line = receipt.line();
        let at = self.at("0-heart").unwrap();
        self.touch(
            "0-heart",
            at + Vec2::new(80.0, 100.0),
            Vec2::new(330.0, 160.0),
            false,
        );
        gift_art(pen, "heart", at, HEART_SIZE, WHITE);
        let ink = Ink {
            color: WHITE,
            align: Align::Center,
        };
        let text = at + Vec2::new(130.0, 175.0);
        self.gift_text(pen, &line, text, 260.0, ink);
        for (i, key) in ["gift_whisper", "gift_thank", "gift_kiss"]
            .into_iter()
            .enumerate()
        {
            let at = at + Vec2::new(150.0 + 74.0 * i as f32, 223.0);
            let label = data::text(key);
            self.gift_button(pen, key.replace('_', "-"), label, at, 70.0, true);
        }
        self.gift_close(pen, "gift-heart-close", text + Vec2::new(260.0, -28.0));
    }

    /// `Flower_Boy`'s bright frame while the flower is yet to be sent, its dim one after.
    pub(super) fn free_flower_picture(ready: bool) -> String {
        let frame = if ready { 3 } else { 1 };
        format!("data/interface/flower/boyflower{frame}.dds")
    }
}

impl Receipt {
    fn line(&self) -> String {
        fill_in(
            "gift_got",
            &[
                &self.from,
                &data::number(self.count),
                present_name(self.present, self.count > 1),
            ],
        )
    }
}

#[derive(Clone, Copy)]
enum Align {
    Left,
    Center,
}

#[derive(Clone, Copy)]
struct Ink {
    color: [f32; 4],
    align: Align,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_present_has_its_effects_and_words() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let presents: Vec<_> = (data::get().all_items())
            .filter_map(|i| i.present)
            .collect();
        assert_eq!(presents.len(), 32);
        for data::PresentStack { kind, count } in presents {
            assert!(!present_name(kind, count > 1).is_empty());
            for name in role_effects(kind, count)
                .into_iter()
                .chain(screen_effects(kind, count))
            {
                let period = game.effects.period(&game.vfs, &name);
                assert!(period.is_some(), "{name}");
                println!("{name} {period:?}");
            }
        }
        for flower in Present::to(true) {
            let period = game.effects.period(&game.vfs, suit_effect(flower));
            assert_eq!(
                period,
                Some(crate::hit_fx_ms(suit_effect(flower))),
                "{flower:?}"
            );
            for today in [false, true] {
                let mark = net::FlowerMark {
                    flower,
                    tier: 1,
                    today,
                };
                let period = game.effects.period(&game.vfs, charm(mark));
                assert_eq!(period, Some(crate::hit_fx_ms(charm(mark))), "{mark:?}");
            }
        }
    }
}
