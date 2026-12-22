//! Flowers for women and gifts for men: who was given most (`CDlgFlowerRank`, `CDlgGiftRank`),
//! the heart that says one came (`CDlgGetFlower`), and picking whom to give one.

use super::*;
use data::Present;

const ROWS: usize = 10;
const ROW_H: f32 = 20.0;
const LABEL_PX: f32 = 13.0;
const HEADER: [f32; 4] = kit::rgb(222, 148, 33);
const HEART: &str = "data/interface/flower/receiveflowerBG.dds";
const HEART_SIZE: Vec2 = Vec2::new(500.0, 420.0);
const FRAME_MS: f64 = 300.0;

/// A ranking window as its background is painted, from that picture's corner.
struct Board {
    size: Vec2,
    /// Where the picture stops being see-through, for the mouse.
    body: [f32; 4],
    /// The title painted on it, the ground under that, and its own colour.
    title: ([f32; 4], [f32; 4]),
    label: [f32; 4],
    /// The corners of the four presents' cells, by `Present::index`.
    cells: [[f32; 2]; 4],
    cell_w: f32,
    /// Below a cell's top: today's count, the count of all, and the button.
    lines: [f32; 3],
    header: f32,
    rows: f32,
    footer: f32,
    close: [f32; 2],
}

const FLOWERS: Board = Board {
    size: Vec2::new(576.0, 512.0),
    body: [56.0, 58.0, 478.0, 434.0],
    title: ([242.0, 69.0, 192.0, 24.0], kit::rgb(24, 14, 0)),
    label: kit::rgb(255, 60, 48),
    cells: [[124.0, 98.0], [316.0, 154.0], [316.0, 98.0], [124.0, 154.0]],
    cell_w: 186.0,
    lines: [2.0, 16.0, 31.0],
    header: 213.0,
    rows: 233.0,
    footer: 440.0,
    close: [484.0, 74.0],
};

const GIFTS: Board = Board {
    size: Vec2::new(640.0, 640.0),
    body: [56.0, 72.0, 490.0, 492.0],
    title: ([229.0, 79.0, 144.0, 23.0], kit::rgb(41, 16, 0)),
    label: kit::rgb(255, 156, 57),
    cells: [
        [112.0, 121.0],
        [309.0, 187.0],
        [309.0, 121.0],
        [112.0, 187.0],
    ],
    cell_w: 186.0,
    lines: [3.0, 18.0, 35.0],
    header: 256.0,
    rows: 299.0,
    footer: 528.0,
    close: [508.0, 88.0],
};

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
    receipt: Option<Receipt>,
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

/// The effect a woman marked for her flowers stands in.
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

impl Gifts {
    /// Closes the top one of its windows, if any is open.
    pub(super) fn close(&mut self) -> bool {
        self.receipt.take().is_some() || self.open.take().is_some()
    }

    pub fn ranks(&mut self, present: Present, top: Vec<(String, u64)>) {
        self.top.insert(present, top);
    }

    /// Whether today's free one can be sent.
    pub fn free(&self, level: u32) -> bool {
        self.mine.free && level >= net::FREE_GIFT_LEVEL
    }
}

impl Ui {
    /// Hero `from` gave hero `to`, one of whom is ours, a present.
    pub fn gift_given(&mut self, mine: bool, names: [String; 2], present: Present, count: u32) {
        let [from, to] = names;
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
            self.gifts.receipt = Some(receipt);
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
        let slot = match item {
            None if woman == (self.me_body <= 2) => {
                self.notice(if woman {
                    "gifts_to_men"
                } else {
                    "flowers_to_women"
                });
                return;
            }
            None => None,
            Some(item) => {
                let present = data::get().item(item).and_then(|i| i.present);
                if present.is_some_and(|p| p.kind.for_woman() != woman) {
                    self.notice(if woman {
                        "gifts_to_men"
                    } else {
                        "flowers_to_women"
                    });
                    return;
                }
                let slot = (self.inv.bag.iter()).position(|s| s.is_some_and(|s| s.id == item));
                if slot.is_none() {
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
            "gift-heart-close" => g.receipt = None,
            "gift-whisper" | "gift-thank" | "gift-kiss" => {
                let Some(r) = g.receipt.take() else { return };
                let i = self.open_whisper(&r.from, None);
                let line = match (key, r.present.for_woman()) {
                    ("gift-thank", true) => "flowers_thanks",
                    ("gift-thank", false) => "gifts_thanks",
                    ("gift-kiss", true) => "flowers_kiss",
                    ("gift-kiss", false) => "gifts_kiss",
                    _ => return,
                };
                self.whisper(i, data::text(line).into());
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
                        }
                    }
                }
            }
        }
    }

    /// Draws a hero's flower mark left of its name, `left` further for its nobility.
    #[allow(clippy::too_many_arguments)]
    pub fn flower_mark(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        mark: net::FlowerMark,
        top: Vec2,
        left: f32,
        dpi: f32,
        now: f64,
    ) {
        let kind = if mark.today {
            "today"
        } else {
            art(mark.flower).1
        };
        // Only the first's glitters, a second a frame.
        let frame = if mark.tier == 1 {
            (now / 1000.0) as u64 % 4 + 1
        } else {
            1
        };
        let side = 32.0;
        let snap = |v: f32| (v * dpi).round() / dpi;
        let half_w = snap(self.font.width(name, PX) / 2.0);
        let at = Vec2::new(
            top.x - half_w - snap(side + left),
            top.y - snap((side - PX) / 2.0),
        );
        draw_part(
            gfx,
            f,
            &format!("data/interface/flower/{kind}{}{frame}.dds", mark.tier),
            at,
            Vec2::splat(side),
            (0.0, side),
        );
    }

    fn gift_text(&self, gfx: &mut Gfx, f: &mut Frame, s: &str, at: Vec2, w: f32, ink: Ink) {
        let px = self.font.fit(s, w, LABEL_PX);
        let x = match ink.align {
            Align::Left => 0.0,
            Align::Center => (w - self.font.width(s, px)) / 2.0,
        };
        let at = f.snap_point(at + Vec2::new(x, 0.0));
        for off in [Vec2::X, Vec2::Y, Vec2::ONE] {
            self.font.draw(gfx, f, s, at + off, px, BLACK, ink.dpi);
        }
        self.font.draw(gfx, f, s, at, px, ink.color, ink.dpi);
    }

    #[allow(clippy::too_many_arguments)]
    fn gift_button(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        key: String,
        label: &str,
        at: Vec2,
        w: f32,
        dpi: f32,
    ) {
        let held = self.down.as_deref() == Some(key.as_str());
        let color = if held {
            kit::rgb(24, 0, 24)
        } else {
            kit::rgb(247, 219, 173)
        };
        let size = self
            .plum
            .draw_colored(gfx, f, &self.font, at, w, label, held, color, dpi);
        self.hot.push((key, at, size, true));
    }

    fn gift_picture(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, art: &str, at: Vec2) {
        let click = if self.down.as_deref() == Some(key) {
            "Click"
        } else {
            ""
        };
        let path = format!("data/interface/Style01/PosyTaxis/{art}{click}.dds");
        draw_part(gfx, f, &path, at, Vec2::splat(32.0), (0.0, 32.0));
        self.hot.push((key.into(), at, Vec2::splat(22.0), true));
    }

    pub(super) fn gift_window(&mut self, gfx: &mut Gfx, f: &mut Frame, woman: bool, dpi: f32) {
        let Some(open) = &self.gifts.open else {
            return;
        };
        let (whose, present) = (open.woman, open.present);
        let look = if whose { &FLOWERS } else { &GIFTS };
        let own = whose == woman;
        self.controls.get_mut("0-gift").unwrap().size = look.size;
        let at = self.at("0-gift").unwrap();
        let pos = |x: f32, y: f32| at + Vec2::new(x, y);
        let [x, y, w, h] = look.body;
        self.hot
            .push(("0-gift".into(), pos(x, y), Vec2::new(w, h), false));

        let mut piece = |path: &str, x, y| {
            if let Some(size) = gfx.texture_size(path) {
                f.quad(path, pos(x, y), size, [0.0, 0.0, 1.0, 1.0], WHITE);
            }
        };
        if whose {
            // The flowers round it are the ranking's.
            let flower =
                ["RedRose", "WhiteRose", "Lily", "Tulip"][present.map_or(0, |p| p.index())];
            for (part, x) in [(1, 0.0), (2, 512.0)] {
                piece(
                    &format!("data/interface/Style01/PosyTaxis/Pos{flower}{part}BG1.dds"),
                    x,
                    0.0,
                );
            }
        } else {
            for (part, x, y) in [(1, 0., 0.), (2, 512., 0.), (3, 0., 512.), (4, 512., 512.)] {
                piece(
                    &format!("data/interface/ManGiftArrange/Arrange{part}BG.dds"),
                    x,
                    y,
                );
            }
        }
        if data::lang() != data::Lang::En {
            let ([x, y, w, h], ground) = look.title;
            kit::fill(gfx, f, pos(x, y), Vec2::new(w, h), ground);
            let s = data::text(if whose {
                "flowers_ranking"
            } else {
                "gifts_ranking"
            });
            let px = self.title.fit(s, w - 4.0, 18.0);
            let middle = pos(x, y) + Vec2::new(w, h) / 2.0;
            let p = f.snap_point(middle - self.title.ink_center(s, px, dpi));
            self.title
                .draw(gfx, f, s, p, px, kit::rgb(255, 150, 82), dpi);
        }

        let ink = |color, align| Ink { color, align, dpi };
        for p in Present::to(whose) {
            let [x, y] = look.cells[p.index()];
            if own {
                let counts = [
                    ("gifts_today", self.gifts.mine.today[p.index()]),
                    ("gifts_all", self.gifts.mine.total[p.index()]),
                ];
                for ((key, count), dy) in counts.into_iter().zip(look.lines) {
                    let label = fill_in(key, &[present_name(p, true)]);
                    let at = pos(x, y + dy);
                    let wide = self.font.width(&label, LABEL_PX);
                    self.gift_text(gfx, f, &label, at, 130.0, ink(look.label, Align::Left));
                    let count = data::number(count);
                    let at = at + Vec2::new(wide.min(130.0) + 6.0, 0.0);
                    self.gift_text(gfx, f, &count, at, 50.0, ink(WHITE, Align::Left));
                }
            }
            let dy = if own { look.lines[2] } else { look.lines[1] };
            self.gift_button(
                gfx,
                f,
                format!("gift-rank {}", p.key()),
                &fill_in("gifts_board", &[present_name(p, false)]),
                pos(x - 4.0, y + dy),
                130.0,
                dpi,
            );
        }

        let (left, wide) = (look.cells[0][0] - 16.0, 2.0 * look.cell_w + 22.0);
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
            let at = pos(left + cx * wide, look.header);
            self.gift_text(gfx, f, head, at, cw * wide, ink(HEADER, Align::Center));
        }
        for (i, row) in rows.iter().skip(page * ROWS).take(ROWS).enumerate() {
            let mine = present.is_some() && row[1] == self.me;
            let color = if mine { HEADER } else { WHITE };
            for (cell, (cx, cw)) in row.iter().zip(&columns) {
                let at = pos(left + cx * wide, look.rows + i as f32 * ROW_H + 3.0);
                self.gift_text(gfx, f, cell, at, cw * wide, ink(color, Align::Center));
            }
        }
        if rows.is_empty() && present.is_none() {
            let s = data::text(if whose { "flowers_none" } else { "gifts_none" });
            let at = pos(left, look.rows + 4.5 * ROW_H);
            self.gift_text(gfx, f, s, at, wide, ink(WHITE, Align::Center));
        }

        self.gift_picture(gfx, f, "gift-prev", "PosTurnL", pos(left, look.footer));
        let label = format!("{}/{pages}", page + 1);
        let at = pos(left + 24.0, look.footer + 4.0);
        self.gift_text(gfx, f, &label, at, 50.0, ink(WHITE, Align::Center));
        self.gift_picture(
            gfx,
            f,
            "gift-next",
            "PosTurnR",
            pos(left + 76.0, look.footer),
        );
        if own {
            let label = data::text("gift_senders");
            let at = pos(left + 130.0, look.footer);
            self.gift_button(gfx, f, "gift-senders".into(), label, at, 130.0, dpi);
        }
        let [x, y] = look.close;
        self.gift_picture(gfx, f, "gift-close", "PosClose", pos(x, y));
    }

    pub(super) fn heart_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some(receipt) = &self.gifts.receipt else {
            return;
        };
        let line = receipt.line();
        let at = self.at("0-heart").unwrap();
        self.hot.push((
            "0-heart".into(),
            at + Vec2::new(80.0, 100.0),
            Vec2::new(330.0, 160.0),
            false,
        ));
        draw_part(gfx, f, HEART, at, Vec2::splat(512.0), (0.0, 512.0));
        let ink = Ink {
            color: WHITE,
            align: Align::Center,
            dpi,
        };
        let text = at + Vec2::new(130.0, 175.0);
        self.gift_text(gfx, f, &line, text, 260.0, ink);
        for (i, key) in ["gift_whisper", "gift_thank", "gift_kiss"]
            .into_iter()
            .enumerate()
        {
            let at = at + Vec2::new(150.0 + 74.0 * i as f32, 223.0);
            let label = data::text(key);
            self.gift_button(gfx, f, key.replace('_', "-"), label, at, 70.0, dpi);
        }
        let close = at + Vec2::new(362.0, 146.0);
        self.gift_picture(gfx, f, "gift-heart-close", "PosClose", close);
    }

    pub(super) fn register_gift_controls(controls: &mut HashMap<String, Control>) {
        for (key, pos, size) in [
            ("0-gift", Vec2::new(240.0, 50.0), FLOWERS.size),
            ("0-heart", Vec2::new(246.0, 107.0), HEART_SIZE),
        ] {
            controls.insert(
                key.into(),
                Control {
                    pos,
                    size,
                    base: 5,
                    ani: None,
                    stacked: false,
                },
            );
        }
    }

    /// `Flower_Boy`'s frame at `now`.
    pub(super) fn free_flower_picture(now: f64) -> String {
        let frame = (now / FRAME_MS) as u64 % 3 + 1;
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
    dpi: f32,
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
            for today in [false, true] {
                let mark = net::FlowerMark {
                    flower,
                    tier: 1,
                    today,
                };
                let period = game.effects.period(&game.vfs, charm(mark));
                assert!(period.is_some(), "{mark:?}");
            }
        }
    }
}
