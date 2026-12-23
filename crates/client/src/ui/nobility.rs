use super::*;

#[derive(Default)]
pub struct Nobility {
    top: Vec<net::Donor>,
    rank: usize,
    pub total: u64,
    pub(super) page: Option<usize>,
    pub(super) amount: Option<TextInput>,
    lookup: Option<usize>,
    pub pending: Option<u32>,
}

const TITLES: [(&str, &str, &str); 7] = [
    ("", "", ""),
    ("noble_knight", "noble_lady", "guard"),
    ("noble_baron", "noble_baroness", "nobility"),
    ("noble_earl", "noble_countess", "uncle"),
    ("noble_duke", "noble_duchess", "marquis"),
    ("noble_prince", "noble_princess", "father"),
    ("noble_king", "noble_queen", "infante"),
];

pub(super) fn tier(total: u64, rank: usize) -> usize {
    match (total, rank) {
        (2_000_001.., 1..=3) => 6,
        (2_000_001.., 4..=15) => 5,
        (2_000_001.., 16..=50) => 4,
        (2_000_000.., _) => 3,
        (1_000_000.., _) => 2,
        (300_000.., _) => 1,
        _ => 0,
    }
}

pub(super) fn title(i: usize, woman: bool) -> &'static str {
    if i == 0 {
        return "—";
    }
    data::text(if woman { TITLES[i].1 } else { TITLES[i].0 })
}

pub(super) fn badge(gfx: &mut Gfx, f: &mut Frame, at: Vec2, side: f32, i: usize, woman: bool) {
    if i == 0 {
        return;
    }
    let art = if i == 6 && woman {
        "infanta"
    } else {
        TITLES[i].2
    };
    draw_part(
        gfx,
        f,
        &format!("data/interface/Style01/nobility/nob_{art}32.dds"),
        at,
        Vec2::splat(side),
        (0., 32.),
    );
}

impl Nobility {
    pub(super) fn card(&self, woman: bool) -> &'static str {
        match tier(self.total, self.rank) {
            6 if woman => "knighticon_vw",
            6 => "knighticon_w",
            5 => "knighticon_gj",
            4 => "knighticon_hj",
            3 => "knighticon_bj",
            2 => "knighticon_zj",
            1 => "knighticon_xj",
            _ => "knighticon_pm",
        }
    }

    pub(super) fn tip(&self, woman: bool) -> Vec<String> {
        vec![
            data::text("noble_give").into(),
            self.title(woman).into(),
            format!(
                "{}  {}",
                data::text("noble_total"),
                data::number(self.total)
            ),
            format!("{}  {}", data::text("noble_rank"), self.place()),
        ]
    }

    fn place(&self) -> String {
        if self.rank == 0 {
            "—".into()
        } else {
            data::number(self.rank)
        }
    }

    fn minimum(&self, i: usize, me: &str) -> u64 {
        let cutoff = match i {
            1 => return 300_000,
            2 => return 1_000_000,
            3 => return 2_000_000,
            4 => 50,
            5 => 15,
            _ => 3,
        };
        let rival = self.top.get(cutoff - 1);
        rival
            .map_or(0, |d| d.total + u64::from(me > d.name.as_str()))
            .max(2_000_001)
    }

    /// What is still to give for title `i`: zero once it is reached.
    fn left(&self, i: usize, me: &str) -> u64 {
        match self.minimum(i, me).saturating_sub(self.total) {
            0 => 0,
            left => left.max(u64::from(net::MIN_DONATION)),
        }
    }

    fn pages(&self) -> usize {
        self.top.len().div_ceil(10).max(1)
    }

    pub fn update(&mut self, top: Vec<net::Donor>, rank: usize, total: u64) {
        self.top = top;
        self.rank = rank;
        self.total = total;
    }

    pub(super) fn title(&self, woman: bool) -> &'static str {
        title(tier(self.total, self.rank), woman)
    }
}

impl Ui {
    /// Draws the nobility badge to the left of the player's name (`CPlayer::ShowInfo`), and
    /// says how much room it took.
    pub fn noble_badge(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        total: u64,
        top: Vec2,
        dpi: f32,
    ) -> f32 {
        let donor = self
            .nobility
            .top
            .iter()
            .enumerate()
            .find(|(_, d)| d.name == name);
        let i = tier(total, donor.map_or(0, |(idx, _)| idx + 1));
        if i > 0 {
            let side = 24.;
            let snap = |v: f32| (v * dpi).round() / dpi;
            let half_w = snap(self.font.width(name, crate::text::PX) / 2.0);
            let at = Vec2::new(
                top.x - half_w - snap(side + 4.0),
                top.y - snap((side - crate::text::PX) / 2.0),
            );
            badge(gfx, f, at, side, i, donor.is_some_and(|(_, d)| d.woman));
            side + 4.
        } else {
            0.
        }
    }

    pub(super) fn noble_click(&mut self, key: &str) {
        let n = &mut self.nobility;
        match key {
            "noble-open" if n.page.is_none() => {
                n.lookup = None;
                n.page = Some(0);
                n.amount = Some(TextInput::new(10));
            }
            "noble-open" | "noble-close" | "noble-x" => {
                n.page = None;
                n.amount = None;
            }
            "noble-top" => n.page = Some(1),
            "noble-titles" => n.page = Some(0),
            "noble-help" => {
                let next = (tier(n.total, n.rank) + 1).min(6);
                n.lookup = (n.lookup != Some(next)).then_some(next);
            }

            "noble-prev" | "noble-next" => {
                let pages = n.pages();
                if let Some(page) = &mut n.page {
                    if key == "noble-next" {
                        *page = (*page + 1).min(pages);
                    } else {
                        *page = page.saturating_sub(1).max(1);
                    }
                }
            }
            "noble-amount" => self.chat_focus = ChatFocus::Donation,
            "noble-give" => {
                let Some(input) = &n.amount else { return };
                self.chat_focus = ChatFocus::None;
                let amount = if input.text.is_empty() {
                    0
                } else {
                    input.text.parse::<u64>().unwrap_or(u64::MAX)
                };
                if amount < u64::from(net::MIN_DONATION) {
                    self.refuse("donation_min");
                } else if amount > u64::from(self.silver) {
                    self.refuse("no_silver");
                } else {
                    n.pending = Some(amount as u32);
                    n.amount = Some(TextInput::new(10));
                }
            }
            _ => {
                n.lookup = key
                    .strip_prefix("noble-tier-")
                    .and_then(|i| i.parse().ok())
                    .filter(|i| (1..=6).contains(i));
                if let Some(i) = n.lookup {
                    let left = n.left(i, &self.me);
                    let mut input = TextInput::new(10);
                    if left > 0 {
                        input.insert(&left.to_string());
                    }
                    n.amount = Some(input);
                }
            }
        }
    }

    pub(super) fn noble_window(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        woman: bool,
        dpi: f32,
        now: f64,
    ) {
        let n = &self.nobility;
        if n.page.is_none() && self.down.as_deref() != Some("noble-open") {
            return;
        }
        const MAIN: &str = "art/nobility_main.png";
        const SIDE: &str = "art/nobility_right.png";
        const BUTTON: &str = "art/nobility_button.png";
        let ready = [MAIN, SIDE, BUTTON].map(|path| gfx.texture_size(path).is_some());
        let Some(page) = n.page else { return };
        let board = page > 0;
        let origin = self.at("0-noble").unwrap();
        let size = Vec2::new(if board { 460. } else { 684. }, 512.);
        let at = origin.min((self.screen - size).max(Vec2::ZERO));
        if at != origin {
            *self.offsets.entry("noble").or_default() += at - origin;
        }
        f.set_snap_origin(at);
        let pos = |x, y| at + Vec2::new(x, y);
        self.controls.get_mut("0-noble").unwrap().size = size;
        self.hot
            .push(("0-noble".into(), at, Vec2::new(460., 512.), false));
        if !board {
            self.hot.push((
                "0-noble".into(),
                pos(457., 170.),
                Vec2::new(227., 225.),
                false,
            ));
        }

        if ready.contains(&false) {
            return;
        }
        // UVs trim the transparent margins of the three source PNGs.
        if !board {
            f.quad(
                SIDE,
                pos(437., 170.),
                Vec2::new(247., 225.),
                [0.051, 0.039, 0.967, 0.959],
                WHITE,
            );
        }
        f.quad(
            MAIN,
            at,
            Vec2::new(460., 512.),
            [0.023, 0.025, 0.977, 0.991],
            WHITE,
        );
        let ink = [0.024, 0.005, 0.001, 1.];
        let red = [0.15, 0.014, 0.003, 1.];
        let gold = [1., 0.70, 0.24, 1.];
        let text = |gfx: &mut Gfx, f: &mut Frame, x, y, w: f32, s: &str, color| {
            let px = self.font.fit(s, w.abs(), 17.);
            let x = if w < 0. {
                x - self.font.width(s, px)
            } else {
                x
            };
            let p = f.snap_point(pos(x, y - 2.));
            self.font.draw(gfx, f, s, p, px, color, dpi);
            self.font
                .draw(gfx, f, s, p + Vec2::X * (0.32 / dpi), px, color, dpi);
        };
        let heading = |gfx: &mut Gfx, f: &mut Frame, x, y, w, s: &str, px: f32, color| {
            let px = self.title.fit(s, w, px);
            let p = pos(x - self.title.width(s, px) / 2., y);
            if color == gold {
                self.title.draw(gfx, f, s, p + Vec2::Y, px, BLACK, dpi);
            }
            self.title.draw(gfx, f, s, p, px, color, dpi);
        };
        let rule = |gfx: &mut Gfx, f: &mut Frame, y| {
            kit::fill(
                gfx,
                f,
                pos(63., y),
                Vec2::new(334., 1.),
                [0.25, 0.08, 0.01, 0.48],
            );
        };
        let mut button = |gfx: &mut Gfx, f: &mut Frame, key: &str, label: &str, x, y, w, h| {
            let held = self.down.as_deref() == Some(key);
            let (p, size) = f.snap_rect(pos(x, y), Vec2::new(w, h));
            let tint = if held {
                [1.0, 1.0, 1.0, 1.]
            } else {
                [1.52, 1.94, 1.58, 1.]
            };
            f.quad(BUTTON, p, size, [0.141, 0.099, 0.859, 0.902], tint);
            let px = self.title.fit(label, w - 8., (h - 5.).min(18.));
            let origin = f.snap_point(p + size * 0.5 - self.title.ink_center(label, px, dpi));
            let step = Vec2::Y / dpi;
            let origin = if held { origin + step } else { origin };
            self.title.draw(
                gfx,
                f,
                label,
                origin + step,
                px,
                [1., 0.58, 0.18, 0.73],
                dpi,
            );
            self.title
                .draw(gfx, f, label, origin, px, [0.027, 0.004, 0., 1.], dpi);
            self.hot.push((key.into(), p, size, true));
        };
        let mine = tier(n.total, n.rank);
        heading(
            gfx,
            f,
            230.,
            19.,
            161.,
            data::text(if board { "noble_board" } else { "nobility" }),
            21.,
            gold,
        );
        if board {
            for (x, w, key) in [
                (82., 38., "noble_place"),
                (147., 76., "role_title"),
                (243., 94., "role_name"),
                (350., 90., "noble_total"),
            ] {
                heading(gfx, f, x, 65., w, data::text(key), 16., red);
            }
            rule(gfx, f, 84.);
            let row = |gfx: &mut Gfx,
                       f: &mut Frame,
                       y,
                       place: &str,
                       i,
                       woman,
                       name: &str,
                       total,
                       color| {
                text(gfx, f, 90., y, -26., place, color);
                badge(gfx, f, pos(102., y - 3.), 21., i, woman);
                text(gfx, f, 126., y, 67., title(i, woman), color);
                text(gfx, f, 199., y, 99., name, color);
                text(gfx, f, 394., y, -94., &data::number(total), color);
            };
            row(gfx, f, 89., &n.place(), mine, woman, &self.me, n.total, red);
            rule(gfx, f, 109.);
            let start = (page - 1) * 10;
            for (j, d) in n.top.iter().skip(start).take(10).enumerate() {
                let rank = start + j + 1;
                row(
                    gfx,
                    f,
                    114. + j as f32 * 22.,
                    &rank.to_string(),
                    tier(d.total, rank),
                    d.woman,
                    &d.name,
                    d.total,
                    ink,
                );
            }
            rule(gfx, f, 333.);
            heading(
                gfx,
                f,
                230.,
                337.,
                70.,
                &format!("{page} / {}", n.pages()),
                15.,
                ink,
            );
        } else {
            badge(gfx, f, pos(65., 65.), 28., mine, woman);
            text(gfx, f, 96., 71., 142., &self.me, ink);
            text(gfx, f, 391., 71., -145., n.title(woman), red);
            rule(gfx, f, 94.);
            for (j, (label, value)) in [
                ("noble_total", data::number(n.total)),
                ("noble_rank", n.place()),
                ("noble_silver", data::number(self.silver)),
            ]
            .iter()
            .enumerate()
            {
                let y = 98. + j as f32 * 19.;
                text(gfx, f, 70., y, 150., data::text(label), ink);
                text(gfx, f, 390., y, -160., value, ink);
            }
            rule(gfx, f, 238.);
            heading(
                gfx,
                f,
                230.,
                244.,
                290.,
                data::text("noble_titles"),
                18.,
                red,
            );
            for (x, key) in [
                (124., "role_title"),
                (222., "noble_place"),
                (338., "noble_required"),
            ] {
                heading(gfx, f, x, 268., 111., data::text(key), 16., red);
            }
            rule(gfx, f, 287.);
            for j in 0..6 {
                let i = 6 - j;
                let y = 294. + j as f32 * 24.;
                badge(gfx, f, pos(70., y - 4.), 24., i, woman);
                text(gfx, f, 100., y, 85., title(i, woman), ink);
                let places = ["1–3", "4–15", "16–50", "—", "—", "—"][j];
                let x = 222. - self.font.width(places, 17.) / 2.;
                text(gfx, f, x, y, 70., places, ink);
                text(
                    gfx,
                    f,
                    388.,
                    y,
                    -121.,
                    &data::number(n.minimum(i, &self.me)),
                    red,
                );
            }
            heading(
                gfx,
                f,
                564.,
                200.,
                190.,
                data::text("noble_board"),
                18.,
                red,
            );
            for (j, d) in n.top.iter().take(4).enumerate() {
                let y = 231. + j as f32 * 26.;
                let i = tier(d.total, j + 1);
                text(gfx, f, 472., y, 16., &(j + 1).to_string(), red);
                badge(gfx, f, pos(488., y - 3.), 22., i, d.woman);
                text(gfx, f, 513., y, 59., title(i, d.woman), red);
                text(gfx, f, 576., y, 86., &d.name, ink);
            }
            button(
                gfx,
                f,
                "noble-top",
                data::text("noble_more"),
                519.,
                337.,
                90.,
                31.,
            );
        }
        let y = if board { 360. } else { 157. };
        let field = Vec2::new(111., y + 4.);
        self.controls.get_mut("noble-amount").unwrap().pos = field;
        // Only the recessed wood from the original ranking sheet.
        let wood = "data/interface/Style01/checontribute/exploitbeadrollBG.dds";
        if gfx.texture_size(wood).is_some() {
            f.quad(
                wood,
                pos(110., y + 3.),
                Vec2::new(107., 22.),
                [98. / 512., 379. / 512., 205. / 512., 401. / 512.],
                WHITE,
            );
        }
        button(
            gfx,
            f,
            "noble-give",
            data::text("noble_give"),
            222.,
            y,
            80.,
            29.,
        );
        text(gfx, f, 394., y + 6., -87., data::text("noble_minimum"), ink);
        let widths = [6, 5, 4, 3, 2, 1].map(|i| self.title.width(title(i, woman), 17.));
        let scale = (276. / widths.iter().sum::<f32>()).min(1.);
        let padding = (324. - widths.iter().sum::<f32>() * scale) / 6.;
        let mut left = 63.;
        for (j, width) in widths.into_iter().enumerate() {
            let i = 6 - j;
            let w = width * scale + padding;
            button(
                gfx,
                f,
                &format!("noble-tier-{i}"),
                title(i, woman),
                left,
                y + 34.,
                w,
                22.,
            );
            left += w + 2.;
        }
        if let Some(i) = n.lookup {
            let amount = n.left(i, &self.me);
            let value = if amount == 0 {
                data::text("noble_reached").to_owned()
            } else {
                format!("{}  {}", data::text("noble_left"), data::number(amount))
            };
            text(gfx, f, 70., y + 59., 90., title(i, woman), red);
            text(gfx, f, 390., y + 59., -222., &value, ink);
        }
        button(
            gfx,
            f,
            if board { "noble-titles" } else { "noble-close" },
            data::text(if board { "noble_back" } else { "noble_close" }),
            189.,
            450.,
            82.,
            30.,
        );
        if let Some(ingot) = self.picture("button120", 0) {
            self.pic(gfx, f, ingot, pos(66., y + 5.));
        }
        let field_at = at + field;
        let size = self.size("noble-amount");
        self.hot
            .push(("noble-amount".into(), field_at, size, false));
        if let Some(input) = &n.amount {
            let digits = data::number(&input.text);
            let px = self.title.fit(&digits, size.x - 10., 17.);
            let (top, bottom) = self.title.figures(px * dpi);
            let start =
                f.snap_point(field_at + Vec2::new(5., size.y / 2. - (top + bottom) / (2. * dpi)));
            self.title.draw(gfx, f, &digits, start, px, gold, dpi);
            if self.chat_focus == ChatFocus::Donation && ((now as u64) / 500).is_multiple_of(2) {
                let cursor = digits
                    .char_indices()
                    .filter(|(_, c)| c.is_ascii_digit())
                    .nth(input.cursor)
                    .map_or(digits.len(), |(i, _)| i);
                let x = start.x + self.title.width(&digits[..cursor], px);
                kit::fill(
                    gfx,
                    f,
                    f.snap_point(Vec2::new(x, field_at.y + 3.)),
                    Vec2::new(f.hairline(), size.y - 6.),
                    gold,
                );
            }
        }
        let pages = n.pages();
        for (key, section, x, y, side, shown) in [
            ("noble-help", "checont_help", 393., 25., 29., true),
            ("noble-x", "checont_close", 422., 25., 29., true),
            ("noble-prev", "checont_leftarrow", 174., 335., 21., page > 1),
            (
                "noble-next",
                "checont_rightarrow",
                265.,
                335.,
                21.,
                board && page < pages,
            ),
        ] {
            if shown {
                self.pic_button(
                    gfx,
                    f,
                    key,
                    section,
                    pos(x, y),
                    Vec2::splat(side),
                    self.down.as_deref() == Some(key),
                );
            }
        }
    }
}

#[test]
fn donation_titles_use_totals_and_server_places() {
    for (total, expected) in [
        (29_999, 0),
        (30_000, 0),
        (299_999, 0),
        (300_000, 1),
        (999_999, 1),
        (1_000_000, 2),
        (1_999_999, 2),
        (2_000_000, 3),
    ] {
        assert_eq!(tier(total, 1), expected);
    }
    for (rank, expected) in [(1, 6), (3, 6), (4, 5), (15, 5), (16, 4), (50, 4), (51, 3)] {
        assert_eq!(tier(2_000_001, rank), expected);
    }
}

#[test]
fn minimum_tracks_the_last_qualifying_donor_and_name_ties() {
    let mut n = Nobility::default();
    assert_eq!(n.card(false), "knighticon_pm");
    assert_eq!(n.minimum(6, "Hero"), 2_000_001);
    let top = (1..=50)
        .map(|rank| net::Donor {
            name: format!("Player{rank}"),
            total: 5_000_000 - rank * 10_000,
            woman: false,
        })
        .collect();
    n.update(top, 1, 4_990_000);
    assert_eq!(n.minimum(6, "Hero"), 4_970_000);
    assert_eq!(n.minimum(5, "Zed"), 4_850_001);
    assert_eq!(n.minimum(4, "Player50"), 4_500_000);
    assert_eq!(n.card(false), "knighticon_w");
    assert_eq!(n.card(true), "knighticon_vw");
}
