//! The Arena Qualifier's windows: the board (window 402, its content 404 for one against one and
//! 530 for teams), the ranking (406, 531), the call (407 with the rivals of 409 or 532 under it),
//! the score (411), leaving (412) and how it ended (408).
use net::{ArenaAct, ArenaMode, ArenaRow, ArenaSide, ArenaState};

use super::*;

/// The gold `CDlgArenaScore` writes its numbers in.
pub(super) const GOLD: [f32; 4] = kit::rgb(0xf8, 0xdb, 0xa7);
/// Fights a page of the combat list shows, and how far apart.
const FIGHTS: usize = 6;
const RANKING_LINE: f32 = 20.0;
/// The board: the client's without the places of the arenas we don't have.
pub(super) const SIZE: Vec2 = Vec2::new(660.0, 485.0);
/// `art/arena_crest.png` stands on a window's top edge.
const CREST: Vec2 = Vec2::new(188.0, 17.0);
const CREST_RISE: f32 = 13.0;
/// The colours of the client's window: the band behind a heading, under the fights, and
/// under every other line of a list.
const BAND: [f32; 3] = [0.012, 0.18, 0.235];
const FIGHTS_GROUND: [f32; 4] = [0.0, 0.014, 0.042, 0.8];
pub(super) const STRIPE: [f32; 4] = [0.005, 0.045, 0.06, 0.55];
pub(super) const CARD: [f32; 4] = [0.0, 0.006, 0.016, 0.7];
pub(super) const CARD_EDGE: [f32; 4] = [0.02, 0.1, 0.2, 1.0];
const TAB: Vec2 = Vec2::new(142.0, 28.0);
const LARGE: Vec2 = Vec2::new(92.0, 30.0);
pub(super) const SMALL: Vec2 = Vec2::new(64.0, kit::PILL_H);
const TURN: Vec2 = Vec2::new(26.0, 19.0);
const TAB_WORD: [f32; 4] = kit::rgb(0x5f, 0xd8, 0xa8);

#[derive(Default)]
pub struct Arena {
    pub(super) open: Option<ArenaMode>,
    board: Option<Box<net::ArenaBoard>>,
    page: usize,
    ranking: Option<Ranking>,
    pub state: ArenaState,
    /// When `state` came, and the time now.
    since: f64,
    pub now: f64,
    score: [u32; 2],
    /// Whether it won, if either did.
    result: Option<(Option<bool>, u32, i32, ArenaMode)>,
    quitting: bool,
    pub acts: Vec<ArenaAct>,
}

struct Ranking {
    mode: ArenaMode,
    page: u32,
    total: u32,
    rows: Vec<ArenaRow>,
}

impl Arena {
    pub fn board(&mut self, board: Box<net::ArenaBoard>) {
        self.page = self.page.min(pages(board.fights.len(), FIGHTS) - 1);
        self.board = Some(board);
    }

    /// A page of the ranking, unless it was closed meanwhile.
    pub fn ranking(&mut self, mode: ArenaMode, page: u32, total: u32, rows: Vec<ArenaRow>) {
        if let Some(r) = &mut self.ranking
            && r.mode == mode
        {
            (r.page, r.total, r.rows) = (page, total, rows);
        }
    }

    pub fn state(&mut self, state: ArenaState, now: f64) {
        if matches!(state, ArenaState::Called { .. }) {
            self.result = None;
        }
        if !matches!(self.state, ArenaState::Fighting { .. }) {
            self.score = [0; 2];
            if matches!(state, ArenaState::Fighting { .. }) {
                // Out of the way of the fight.
                (self.open, self.ranking) = (None, None);
            }
        }
        if !matches!(state, ArenaState::Fighting { .. }) {
            self.quitting = false;
        }
        (self.state, self.since) = (state, now);
        if let Some(mode) = self.open {
            self.acts.push(ArenaAct::Board(mode));
        }
    }

    pub fn score(&mut self, score: [u32; 2]) {
        self.score = score;
    }

    pub fn result(&mut self, won: Option<bool>, points: u32, change: i32) {
        let mode = match self.state {
            ArenaState::Called { mode, .. } | ArenaState::Fighting { mode, .. } => mode,
            _ => return,
        };
        self.result = Some((won, points, change, mode));
    }

    /// In a match, whether hero `id` may be attacked.
    pub fn foe(&self, id: u32) -> Option<bool> {
        match &self.state {
            ArenaState::Fighting { foes, ready_ms, .. } => {
                Some(foes.contains(&id) && self.now - self.since >= f64::from(*ready_ms))
            }
            _ => None,
        }
    }

    /// Whether hero `id` is on the other side of the hero's match, begun or not.
    pub fn opposes(&self, id: u32) -> bool {
        matches!(&self.state, ArenaState::Fighting { foes, .. } if foes.contains(&id))
    }

    /// How long until the fight begins, once the hero stands in the arena.
    pub fn ready_in(&self, now: f64) -> Option<u32> {
        match &self.state {
            ArenaState::Fighting { ready_ms, .. } => Some(self.left(*ready_ms, now)),
            _ => None,
        }
        .filter(|&ms| ms > 0)
    }

    pub fn fighting(&self) -> bool {
        matches!(self.state, ArenaState::Fighting { .. })
    }

    /// Closes the topmost of its windows.
    pub(super) fn escape(&mut self) -> bool {
        std::mem::take(&mut self.quitting)
            || self.result.take().is_some()
            || self.ranking.take().is_some()
            || self.open.take().is_some()
    }

    pub(super) fn show(&mut self, mode: ArenaMode) {
        self.open = Some(mode);
        self.page = 0;
        self.acts.push(ArenaAct::Board(mode));
    }

    pub(super) fn has_ranking(&self) -> bool {
        self.ranking.is_some()
    }

    pub(super) fn has_result(&self) -> bool {
        self.result.is_some()
    }

    fn turn_ranking(&mut self, page: u32) {
        if let Some(r) = &self.ranking {
            self.acts.push(ArenaAct::Ranking(r.mode, page));
        }
    }

    /// `ms` counted down since the state came.
    fn left(&self, ms: u32, now: f64) -> u32 {
        (f64::from(ms) - (now - self.since)).max(0.0) as u32
    }
}

fn pages(count: usize, per_page: usize) -> usize {
    count.div_ceil(per_page).max(1)
}

fn clock(ms: u32) -> String {
    let secs = ms.div_ceil(1000);
    format!("{}:{:02}", secs / 60, secs % 60)
}

impl Ui {
    pub(super) fn arena_click(&mut self, key: &str) -> bool {
        let a = &mut self.arena;
        match key {
            "403-2542" if a.open.is_some() => a.open = None,
            "403-2542" => a.show(ArenaMode::Solo),
            "402-2541" => a.show(ArenaMode::Solo),
            "402-3690" => a.show(ArenaMode::Team),
            "402-3262" => a.open = None,
            "404-2562" | "530-2562" => {
                let mode = a.open.unwrap_or_default();
                a.ranking = Some(Ranking {
                    mode,
                    page: 0,
                    total: 0,
                    rows: Vec::new(),
                });
                a.turn_ranking(0);
            }
            "404-1570" | "530-1570" => a.page = a.page.saturating_sub(1),
            "404-1571" | "530-1571" => {
                let fights = a.board.as_ref().map_or(0, |b| b.fights.len());
                a.page = (a.page + 1).min(pages(fights, FIGHTS) - 1);
            }
            "404-1573" | "530-1573" => a.acts.push(ArenaAct::Board(a.open.unwrap_or_default())),
            "404-1572" | "530-1572" => a.acts.push(ArenaAct::SignUp(a.open.unwrap_or_default())),
            "404-2482" | "530-2482" => a.acts.push(ArenaAct::Withdraw),
            "407-2689" => a.acts.push(ArenaAct::Leave),
            "406-1669" | "531-1669" => a.ranking = None,
            "406-2600" | "531-2600" => a.turn_ranking(0),
            "406-2601" | "531-2601" => {
                a.turn_ranking(a.ranking.as_ref().map_or(0, |r| r.page.saturating_sub(1)))
            }
            // The server stops at the last page.
            "406-2602" | "531-2602" => a.turn_ranking(a.ranking.as_ref().map_or(0, |r| r.page + 1)),
            "406-2603" | "531-2603" => a.turn_ranking(u32::MAX),
            "407-2688" => a.acts.push(ArenaAct::Accept),
            "408-2439" => {
                if let Some((.., mode)) = a.result.take() {
                    a.acts.push(ArenaAct::SignUp(mode));
                }
            }
            "408-2482" => a.result = None,
            "412-2482" => a.quitting = !a.quitting,
            "arena-quit" => {
                a.quitting = false;
                a.acts.push(ArenaAct::Leave);
            }
            "arena-stay" => a.quitting = false,
            _ => return false,
        }
        true
    }

    /// `s` centred on `x`, no wider than `w`.
    fn arena_centred(&self, pen: &mut Pen, s: &str, (x, y): (f32, f32), w: f32, color: [f32; 4]) {
        let px = self.font.fit(s, w, PX);
        let at = Vec2::new(x - self.font.width(s, px) / 2.0, y);
        self.arena_text(pen, s, at, px, color);
    }

    /// Over the see-through frames, text needs its shadow.
    fn arena_text(&self, pen: &mut Pen, s: &str, at: Vec2, px: f32, color: [f32; 4]) {
        let at = pen.f.snap_point(at);
        pen.shaded(&self.font, s, at, 1.0, px, color);
    }

    /// `art/{name}.png`, all of it.
    pub(super) fn art(pen: &mut Pen, name: &str, at: Vec2, size: Vec2) {
        let path = format!("art/{name}.png");
        if pen.gfx.texture_size(&path).is_some() {
            pen.f.quad(&path, at, size, [0.0, 0.0, 1.0, 1.0], WHITE);
        }
    }

    /// A blue window with `title` on its upper edge, under the crest if it's a large one.
    pub(super) fn titled_panel(
        &mut self,
        pen: &mut Pen,
        key: &str,
        (at, size): (Vec2, Vec2),
        title: &str,
        crest: bool,
    ) {
        let rise = if crest { CREST_RISE } else { 0.0 };
        let top = at + Vec2::Y * rise;
        self.window(pen, top, size - Vec2::Y * rise);
        let middle = at.x + (size.x / 2.0).round();
        if crest {
            let at = Vec2::new(middle - CREST.x / 2.0, at.y);
            Self::art(pen, "arena_crest", at, CREST);
        }
        self.heading(
            pen,
            title,
            Vec2::new(middle, top.y + 15.5),
            (size.x - 60.0, 16.0),
            GOLD,
        );
        self.touch(key, at, size, false);
    }

    /// A word on a button or a window's edge, its ink centred on `middle`.
    pub(super) fn heading(
        &self,
        pen: &mut Pen,
        s: &str,
        middle: Vec2,
        (w, px): (f32, f32),
        color: [f32; 4],
    ) {
        let px = self.title.fit(s, w, px);
        let at = pen
            .f
            .snap_point(middle - self.title.ink_center(s, px, pen.dpi));
        for step in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            pen.text(&self.title, s, at + step, px, BLACK);
        }
        pen.text(&self.title, s, at, px, color);
    }

    /// `word` on a band that fades out to both sides.
    fn arena_heading(&self, pen: &mut Pen, word: &str, (at, w): (Vec2, f32)) {
        const STEPS: u32 = 64;
        let step = w / STEPS as f32;
        for i in 0..STEPS {
            let edge = (i.min(STEPS - 1 - i) as f32 / 20.0).min(1.0);
            let [r, g, b] = BAND;
            let from = pen.f.snap_point(at + Vec2::X * (i as f32 * step));
            let to = pen
                .f
                .snap_point(at + Vec2::new((i + 1) as f32 * step, 17.0));
            pen.fill(from, to - from, [r, g, b, edge * edge]);
        }
        let middle = at + Vec2::new(w / 2.0, 8.5);
        self.heading(pen, word, middle, (w - 20.0, 13.0), kit::CREAM);
    }

    /// A button of `art`, darker while held.
    pub(super) fn art_button(
        &mut self,
        pen: &mut Pen,
        key: &str,
        art: &str,
        (at, size): (Vec2, Vec2),
        (word, color): (&str, [f32; 4]),
    ) {
        let tint = if self.held(key) { MENU_HELD } else { WHITE };
        let path = format!("art/{art}.png");
        if pen.gfx.texture_size(&path).is_some() {
            pen.f.quad(&path, at, size, [0.0, 0.0, 1.0, 1.0], tint);
        }
        let color = std::array::from_fn(|i| color[i] * tint[i]);
        let px = if size.y <= SMALL.y { 12.0 } else { 15.0 };
        self.heading(pen, word, at + size / 2.0, (size.x - 12.0, px), color);
        if word.is_empty() {
            self.touch_icon(key, at, size);
        } else {
            self.touch(key, at, size, true);
        }
    }

    /// The client's button with `word` on it; darker while held.
    pub(super) fn word_button(
        &mut self,
        pen: &mut Pen,
        key: &str,
        place: (Vec2, Vec2),
        word: &str,
        look: Look,
    ) {
        let look = if look != Look::Off && self.held(key) {
            Look::Held
        } else {
            look
        };
        self.pill.draw_in(pen, place, word, look);
        self.touch(key, place.0, place.1, true);
    }

    /// A button that is only its picture.
    pub(super) fn art_icon(
        &mut self,
        pen: &mut Pen,
        key: &str,
        art: &str,
        (at, size): (Vec2, Vec2),
    ) {
        self.art_button(pen, key, art, (at, size), ("", WHITE));
    }

    /// A dark field in a window, for what is listed or written in it.
    pub(super) fn well(pen: &mut Pen, at: Vec2, size: Vec2) {
        pen.fill(at, size, CARD);
        pen.outline(at, size, kit::BRASS_DARK);
    }

    /// An arrow button, or one to the end of the list; `on` for those to the right.
    fn arena_turn(&mut self, pen: &mut Pen, key: &str, end: bool, on: bool, at: Vec2) {
        let path = if end {
            "art/button_start.png"
        } else {
            "art/button_back.png"
        };
        let tint = if self.held(key) { MENU_HELD } else { WHITE };
        if pen.gfx.texture_size(path).is_some() {
            let (u0, u1) = if on { (1.0, 0.0) } else { (0.0, 1.0) };
            pen.f.quad(path, at, TURN, [u0, 0.0, u1, 1.0], tint);
        }
        self.touch_icon(key, at, TURN);
    }

    fn arena_face(&self, pen: &mut Pen, face: (u32, u16), at: Vec2, size: Vec2) {
        let path = profile::face(face.0, face.1);
        pen.picture(&path, at, size);
    }

    /// A face in a wreath: cut round, in lines, for the ring to hide the steps.
    fn arena_round_face(pen: &mut Pen, face: (u32, u16), middle: Vec2, side: f32) {
        const LINES: u32 = 32;
        let path = profile::face(face.0, face.1);
        if pen.gfx.texture_size(&path).is_none() {
            return;
        }
        for i in 0..LINES {
            let (v0, v1) = (i as f32 / LINES as f32, (i + 1) as f32 / LINES as f32);
            let half = (0.25 - ((v0 + v1) / 2.0 - 0.5).powi(2)).sqrt();
            let from = middle + Vec2::new(-half, v0 - 0.5) * side;
            let size = Vec2::new(2.0 * half, v1 - v0) * side;
            pen.f
                .quad(&path, from, size, [0.5 - half, v0, 0.5 + half, v1], WHITE);
        }
    }

    /// `n` in the arena's own digits, centred on `x`.
    fn arena_number(&self, pen: &mut Pen, n: u32, x: f32, y: f32) {
        const DIGIT: f32 = 16.0;
        let digits = n.to_string();
        let left = x - digits.len() as f32 * DIGIT / 2.0;
        for (i, d) in digits.chars().enumerate() {
            let at = Vec2::new(left + i as f32 * DIGIT, y);
            self.pic_of(pen, &format!("arena_num{d}"), 0, at);
        }
    }

    /// What the hero is still to have before it may sign up.
    fn arena_lack(&self, mode: ArenaMode) -> Option<String> {
        let level = self.arena.board.as_ref().map(|b| b.me.level);
        if level.is_some_and(|level| level < rules::arena::LEVEL) {
            let least = rules::arena::LEVEL.to_string();
            return Some(data::text("arena_lack_level").replace("%s", &least));
        }
        let key = match mode {
            ArenaMode::Team if self.team.len() < 2 => "arena_lack_team",
            ArenaMode::Team if !self.team_is_leader() => "arena_lack_leader",
            _ => return None,
        };
        Some(data::text(key).into())
    }

    /// The board of the open tab.
    pub(super) fn arena_window(&mut self, pen: &mut Pen) {
        let now = self.clock;
        let Some(mode) = self.arena.open else { return };
        let Some(at) = self.at("0-402") else { return };
        let team = mode == ArenaMode::Team;
        let title = data::text("arena_title");
        self.titled_panel(pen, "0-402", (at, SIZE), title, true);
        self.close_button(
            pen,
            "402-3262",
            at + Vec2::Y * CREST_RISE + close_pos(SIZE.x),
        );

        let window = if team { "530" } else { "404" };
        let key = |id: u32| format!("{window}-{id}");
        let ground = Vec2::new(296.0, 396.0);
        let (fights, _) = pen.f.snap_rect(at + Vec2::new(353.0, 39.0), ground);
        pen.fill(fights, ground, FIGHTS_GROUND);
        for (word, x, y, w) in [
            ("arena_personal", 12.0, 40.0, 340.0),
            ("arena_top", 12.0, 203.0, 340.0),
            ("arena_fights", 354.0, 40.0, 294.0),
        ] {
            let place = (at + Vec2::new(x, y), w);
            self.arena_heading(pen, data::text(word), place);
        }
        for (key, word, x, on) in [
            ("402-2541", "arena_solo", 16.0, !team),
            ("402-3690", "arena_team", 166.0, team),
        ] {
            let (art, color) = if on {
                ("arena_tab_on", GOLD)
            } else {
                ("arena_tab", TAB_WORD)
            };
            let place = (at + Vec2::new(x, 440.0), TAB);
            self.art_button(pen, key, art, place, (data::text(word), color));
        }
        // Signed up under the other tab.
        let elsewhere = match self.arena.state {
            ArenaState::Waiting { mode: queue, .. } if queue != mode => {
                Some(data::text(match queue {
                    ArenaMode::Solo => "arena_in_solo",
                    ArenaMode::Team => "arena_in_team",
                }))
            }
            _ => None,
        };
        let idle = matches!(self.arena.state, ArenaState::Idle);
        let (id, word) = if idle || elsewhere.is_some() {
            (1572, "arena_sign_up")
        } else {
            (2482, "arena_sign_off")
        };
        // Whoever was called answers in the call.
        let called = !matches!(
            self.arena.state,
            ArenaState::Idle | ArenaState::Waiting { .. }
        );
        for (id, word, x, y, size) in [
            (id, word, 552.0, 439.0, LARGE),
            (1573, "arena_renew", 361.0, 407.0, SMALL),
            (2562, "arena_ranking", 577.0, 407.0, SMALL),
        ] {
            if called && id == 2482 {
                continue;
            }
            let place = (at + Vec2::new(x, y), size);
            let lack = (id == 1572).then(|| self.arena_lack(mode)).flatten();
            let (word, look) = match &lack {
                Some(lack) => (lack.as_str(), Look::Off),
                None if id == 1572 && elsewhere.is_some() => (data::text(word), Look::Off),
                None => (data::text(word), Look::Up),
            };
            self.word_button(pen, &key(id), place, word, look);
        }
        self.arena_turn(pen, &key(1570), false, false, at + Vec2::new(449.0, 408.0));
        self.arena_turn(pen, &key(1571), false, true, at + Vec2::new(527.0, 408.0));

        let Some(board) = self.arena.board.as_ref().filter(|b| b.mode == mode) else {
            return;
        };
        let me = &board.me;
        let frame = at + Vec2::new(40.0, 77.0);
        Self::art(pen, "portrait", frame, Vec2::splat(77.0));
        self.arena_face(pen, (me.body, me.face), frame + 6.0, Vec2::splat(65.0));
        let name = (frame.x + 38.5, frame.y + 82.0);
        self.arena_centred(pen, &me.name, name, 110.0, WHITE);
        let today = &board.today;
        for (i, (label, value)) in [
            ("arena_rank", rank(me.rank)),
            ("arena_points", data::number(me.points)),
            (
                "arena_wins_today",
                format!("{}/{}", today.wins, today.fights),
            ),
            (
                "arena_total_wins",
                format!("{}/{}", me.wins, me.wins + me.losses),
            ),
            ("arena_total_honor", data::number(today.honor)),
        ]
        .into_iter()
        .enumerate()
        {
            let at = at + Vec2::new(150.0, 70.0 + i as f32 * 23.0);
            let label = data::text(label);
            let px = self.font.fit(label, 115.0, PX);
            self.arena_text(pen, label, at, px, WHITE);
            let at = at + Vec2::X * 120.0;
            self.arena_text(pen, &value, at, PX, GOLD);
        }

        for row in &board.top {
            let i = row.rank - 1;
            let place = row.rank.to_string();
            let face = (row.body, row.face);
            if let Some((art, wreath, size, side)) = [
                (
                    "arena_first",
                    Vec2::new(132.0, 221.0),
                    Vec2::new(100.0, 106.0),
                    55.0,
                ),
                (
                    "arena_second",
                    Vec2::new(34.0, 225.0),
                    Vec2::new(87.0, 104.0),
                    45.0,
                ),
                (
                    "arena_third",
                    Vec2::new(243.0, 225.0),
                    Vec2::new(87.0, 104.0),
                    45.0,
                ),
            ]
            .get(i as usize)
            .copied()
            {
                let wreath = at + wreath;
                // The rings' middles.
                let middle = wreath
                    + if i == 0 {
                        Vec2::new(50.0, 59.5)
                    } else {
                        Vec2::new(43.0, 61.0)
                    };
                Self::arena_round_face(pen, face, middle, side);
                Self::art(pen, art, wreath, size);
                let x = middle.x;
                self.heading(
                    pen,
                    &place,
                    Vec2::new(x, wreath.y + if i == 0 { 13.0 } else { 23.0 }),
                    (40.0, 15.0),
                    GOLD,
                );
                self.arena_centred(pen, &row.name, (x, at.y + 322.0), 100.0, WHITE);
            } else {
                let frame = at + Vec2::new(22.0 + (i - 3) as f32 * 46.5, 357.0);
                Self::art(pen, "portrait_small", frame, Vec2::splat(37.0));
                self.arena_face(pen, face, frame + 2.0, Vec2::splat(33.0));
                let at = (frame.x + 18.5, frame.y - 16.0);
                self.arena_centred(pen, &place, at, 37.0, GOLD);
            }
        }

        let first = self.arena.page * FIGHTS;
        for (i, sides) in board.fights.iter().skip(first).take(FIGHTS).enumerate() {
            let y = at.y + 61.0 + i as f32 * 57.0;
            for (side, fighter) in sides.iter().enumerate() {
                let at = Vec2::new(at.x + [373.0, 512.0][side], y);
                let (card, size) = pen.f.snap_rect(at - Vec2::Y * 1.0, Vec2::new(116.0, 54.0));
                pen.fill(card, size, CARD);
                pen.outline(card, size, CARD_EDGE);
                if team {
                    self.arena_team(pen, fighter, at);
                    continue;
                }
                let frame = at + Vec2::new([75.0, 5.0][side], 0.0);
                Self::art(pen, "portrait_small", frame, Vec2::splat(37.0));
                let face = (fighter.body, fighter.face);
                self.arena_face(pen, face, frame + 2.0, Vec2::splat(33.0));
                let name = (at.x + [66.0, 51.0][side], y + 36.0);
                self.arena_centred(pen, &fighter.name, name, 112.0, WHITE);
            }
            let versus = Vec2::new(at.x + 485.5, y + 10.0);
            Self::art(pen, "arena_versus", versus, Vec2::new(31.0, 20.0));
        }
        let page = format!(
            "{}/{}",
            self.arena.page + 1,
            pages(board.fights.len(), FIGHTS)
        );
        let middle = (at.x + 501.0, at.y + 410.0);
        self.arena_centred(pen, &page, middle, 46.0, WHITE);

        let (status, waited) = match self.arena.state {
            ArenaState::Idle => ("arena_not_joined", None),
            ArenaState::Waiting { for_ms, .. } => (
                "arena_in_queue",
                Some(for_ms + (now - self.arena.since).max(0.0) as u32),
            ),
            ArenaState::Called { .. } => ("arena_in_queue", None),
            ArenaState::Fighting { .. } => ("arena_in_fight", None),
        };
        let waited = waited.filter(|_| elsewhere.is_none());
        let status = elsewhere.unwrap_or_else(|| data::text(status));
        let mut lines = vec![("arena_status", status.into())];
        if let Some(ms) = waited {
            lines.push(("arena_wait_time", clock(ms)));
        }
        lines.push(("arena_waiting", data::number(board.waiting)));
        let mut at = at + Vec2::new(17.0, 411.0);
        for (label, value) in lines {
            let label = data::text(label);
            self.arena_text(pen, label, at, PX, WHITE);
            at.x += self.font.width(label, PX) + 5.0;
            self.arena_text(pen, &value, at, PX, GOLD);
            at.x += self.font.width(&value, PX) + 10.0;
        }
    }

    fn arena_team(&self, pen: &mut Pen, side: &ArenaSide, at: Vec2) {
        let middle = at.x + 58.0;
        let leader = data::text("arena_leader");
        self.arena_centred(pen, leader, (middle, at.y + 1.0), 100.0, WHITE);
        self.arena_centred(pen, &side.name, (middle, at.y + 17.0), 100.0, GOLD);
        let members = format!("{} {}", data::text("arena_members"), side.fighters);
        self.arena_centred(pen, &members, (middle, at.y + 33.0), 100.0, WHITE);
    }

    /// The lines of a list from `at`, every other one darker.
    fn arena_stripes(pen: &mut Pen, at: Vec2, w: f32, lines: usize) {
        for i in (1..lines).step_by(2) {
            let at = at + Vec2::Y * (i as f32 * RANKING_LINE);
            let (at, size) = pen.f.snap_rect(at, Vec2::new(w, RANKING_LINE));
            pen.fill(at, size, STRIPE);
        }
    }

    /// The columns of a list, each heading centred over its middle.
    fn arena_columns(&self, pen: &mut Pen, (at, w): (Vec2, f32), columns: &[(&str, f32, f32)]) {
        self.arena_heading(pen, "", (at, w));
        for &(word, x, w) in columns {
            let word = data::text(word).trim_end_matches(':');
            let at = (at.x + x, at.y + 2.0);
            self.arena_centred(pen, word, at, w, kit::CREAM);
        }
    }

    pub(super) fn arena_ranking(&mut self, pen: &mut Pen) {
        let Some(r) = &self.arena.ranking else { return };
        let window = match r.mode {
            ArenaMode::Solo => "406",
            ArenaMode::Team => "531",
        };
        let mode = r.mode;
        let frame = format!("0-{window}");
        let Some(at) = self.at(&frame) else { return };
        let at = pen.f.snap_point(at);
        let size = Vec2::new(490.0, 326.0);
        let title = data::text(match mode {
            ArenaMode::Solo => "arena_solo_ranking",
            ArenaMode::Team => "arena_team_ranking",
        });
        self.titled_panel(pen, &frame, (at, size), title, true);
        self.close_button(
            pen,
            &format!("{window}-1669"),
            at + Vec2::Y * CREST_RISE + close_pos(size.x),
        );
        for (id, end, on, x) in [
            (2600, true, false, 160.0),
            (2601, false, false, 190.0),
            (2602, false, true, 274.0),
            (2603, true, true, 304.0),
        ] {
            let at = at + Vec2::new(x, 286.0);
            self.arena_turn(pen, &format!("{window}-{id}"), end, on, at);
        }
        let Some(r) = &self.arena.ranking else { return };
        let columns = [
            ("arena_rank", 40.0, 56.0),
            ("arena_name", 118.0, 96.0),
            ("arena_points", 212.0, 80.0),
            ("arena_class", 298.0, 86.0),
            ("arena_level", 370.0, 50.0),
            ("arena_honor", 430.0, 64.0),
        ];
        let list = at + Vec2::new(12.0, 40.0);
        self.arena_columns(pen, (list, 466.0), &columns);
        let lines = list + Vec2::Y * 24.0;
        Self::arena_stripes(pen, lines, 466.0, net::ARENA_PAGE);
        let mine = self.arena.board.as_ref().map(|b| &b.me.name);
        for (i, row) in r.rows.iter().enumerate() {
            let y = lines.y + 4.0 + i as f32 * RANKING_LINE;
            let honor = rules::arena::honor(mode, row.points);
            let class = self.profession_name(Profession(row.profession));
            let cells = [
                rank(row.rank),
                row.name.clone(),
                data::number(row.points),
                class.to_string(),
                row.level.to_string(),
                data::number(honor),
            ];
            for (s, (_, x, w)) in cells.iter().zip(columns) {
                let color = if mine == Some(&row.name) { GOLD } else { WHITE };
                self.arena_centred(pen, s, (list.x + x, y), w, color);
            }
        }
        let count = pages(r.total as usize, net::ARENA_PAGE);
        let page = format!("{}/{count}", r.page + 1);
        let middle = (at.x + 245.0, at.y + 288.0);
        self.arena_centred(pen, &page, middle, 54.0, WHITE);
    }

    /// An opponent is found: answer in time.
    pub(super) fn arena_call(&mut self, pen: &mut Pen) {
        let now = self.clock;
        let ArenaState::Called {
            mode,
            left_ms,
            leads,
            accepted,
            loss,
            ..
        } = self.arena.state
        else {
            return;
        };
        let Some(at) = self.at("0-407") else { return };
        let at = pen.f.snap_point(at);
        let size = self.size("0-407");
        let title = data::text("arena_countdown");
        self.titled_panel(pen, "0-407", (at, size), title, false);
        let secs = self.arena.left(left_ms, now).div_ceil(1000);
        self.arena_number(pen, secs, at.x + size.x / 2.0, at.y + 32.0);
        if accepted || !leads {
            let words = data::text(if accepted {
                "arena_wait_for"
            } else {
                "arena_leader_answers"
            });
            let lines = self.font.wrap(words, size.x - 40.0, PX);
            for (i, line) in lines.iter().enumerate() {
                let at = (at.x + size.x / 2.0, at.y + 62.0 + i as f32 * 15.0);
                self.arena_centred(pen, line, at, size.x, WHITE);
            }
        } else {
            let (accept, quit) = (data::text("arena_accept"), give_up(loss));
            for (key, word, x, w) in [
                ("407-2688", accept, 53.0, SMALL.x),
                ("407-2689", &quit, 127.0, 110.0),
            ] {
                let place = (at + Vec2::new(x, 68.0), Vec2::new(w, SMALL.y));
                self.word_button(pen, key, place, word, Look::Up);
            }
        }

        let ArenaState::Called { rivals, .. } = &self.arena.state else {
            return;
        };
        let rivals = rivals.clone();
        let title = data::text("arena_opponent");
        if mode == ArenaMode::Solo {
            let Some(rival) = rivals.first() else { return };
            let at = at + Vec2::new(0.0, size.y + 4.0);
            let size = Vec2::new(size.x, 90.0);
            self.titled_panel(pen, "0-407", (at, size), title, false);
            for (i, (label, value)) in [
                ("arena_name", rival.name.clone()),
                ("arena_rank", rank(rival.rank)),
                ("arena_level", rival.level.to_string()),
                ("arena_points", data::number(rival.points)),
            ]
            .into_iter()
            .enumerate()
            {
                let at =
                    at + Vec2::new(20.0 + (i % 2) as f32 * 135.0, 35.0 + (i / 2) as f32 * 22.0);
                let label = data::text(label);
                self.arena_text(pen, label, at, PX, WHITE);
                let at = at + Vec2::X * (self.font.width(label, PX) + 5.0);
                self.arena_text(pen, &value, at, PX, GOLD);
            }
        } else {
            let team = Vec2::new(420.0, 54.0 + rivals.len() as f32 * RANKING_LINE + 14.0);
            let at = at + Vec2::new(((size.x - team.x) / 2.0).round(), size.y + 4.0);
            self.titled_panel(pen, "0-407", (at, team), title, false);
            let columns = [
                ("arena_name", 65.0, 110.0),
                ("arena_level", 148.0, 50.0),
                ("arena_class", 220.0, 86.0),
                ("arena_rank", 292.0, 56.0),
                ("arena_points", 358.0, 72.0),
            ];
            let list = at + Vec2::new(12.0, 28.0);
            self.arena_columns(pen, (list, 396.0), &columns);
            let lines = list + Vec2::Y * 24.0;
            Self::arena_stripes(pen, lines, 396.0, rivals.len());
            for (i, rival) in rivals.iter().enumerate() {
                let y = lines.y + 4.0 + i as f32 * RANKING_LINE;
                let class = self.profession_name(Profession(rival.profession));
                let cells = [
                    rival.name.clone(),
                    rival.level.to_string(),
                    class.to_string(),
                    rank(rival.rank),
                    data::number(rival.points),
                ];
                for (s, (_, x, w)) in cells.iter().zip(columns) {
                    self.arena_centred(pen, s, (list.x + x, y), w, WHITE);
                }
            }
        }
    }

    /// `Arena_TipPic`: a frame in nine, its corners' columns in order.
    fn arena_frame(&self, pen: &mut Pen, at: Vec2, size: Vec2) {
        let paths: Vec<String> = (0..9)
            .filter_map(|i| self.picture("arena_tippic", i).map(str::to_owned))
            .collect();
        let sizes: Vec<Vec2> = paths
            .iter()
            .filter_map(|p| pen.gfx.texture_size(p))
            .collect();
        if sizes.len() < 9 {
            return;
        }
        let widths = [sizes[0].x, size.x - sizes[0].x - sizes[6].x, sizes[6].x];
        let heights = [sizes[0].y, size.y - sizes[0].y - sizes[2].y, sizes[2].y];
        let mut x = at.x;
        for (column, w) in widths.into_iter().enumerate() {
            let mut y = at.y;
            for (row, h) in heights.into_iter().enumerate() {
                pen.f
                    .sprite(&paths[column * 3 + row], Vec2::new(x, y), Vec2::new(w, h));
                y += h;
            }
            x += w;
        }
    }

    /// The fight under way: both sides' damage, the time and the way out.
    pub(super) fn arena_score(&mut self, pen: &mut Pen) {
        let now = self.clock;
        let ArenaState::Fighting {
            names,
            loss,
            ready_ms,
            left_ms,
            ..
        } = &self.arena.state
        else {
            return;
        };
        let quit = give_up(*loss);
        let Some(mut at) = self.at("0-411") else {
            return;
        };
        let size = self.size("0-411");
        // Under the team's faces.
        if self.team_open
            && let Some(team) = self.at("0-141")
        {
            let faces = self.size("0-141");
            if at.x < team.x + faces.x && team.x < at.x + size.x && at.y < team.y + faces.y {
                at.y = team.y + faces.y + 4.0;
            }
        }
        self.arena_frame(pen, at, size);
        let middle = at.x + size.x / 2.0;
        self.pic_of(pen, "arena_vslpic", 0, Vec2::new(middle - 8.0, at.y + 16.0));
        for (i, name) in names.iter().enumerate() {
            let x = at.x + size.x * [0.24, 0.76][i];
            self.arena_centred(pen, name, (x, at.y + 8.0), 125.0, WHITE);
            let score = data::number(self.arena.score[i]);
            let place = Vec2::new(x, at.y + 37.0);
            self.heading(pen, &score, place, (110.0, 21.0), GOLD);
        }
        // The fight's time stands still until they're ready.
        let left = self.arena.left(*left_ms, now).min(left_ms - ready_ms);
        let left = clock(left);
        let place = Vec2::new(middle, at.y + 43.0);
        self.heading(pen, &left, place, (60.0, 15.0), WHITE);
        self.touch("0-411", at, size, false);
        if self.arena.result.is_none() {
            let place = (Vec2::new(at.x + size.x + 4.0, at.y + 2.0), SMALL);
            let word = data::text("arena_quit");
            self.word_button(pen, "412-2482", place, word, Look::Up);
        }
        if self.arena.quitting && self.arena.result.is_none() {
            let at = at + Vec2::new(0.0, size.y + 6.0);
            self.arena_frame(pen, at, size);
            self.touch("0-411", at, size, false);
            let question = data::text("arena_quit_question");
            let place = (middle, at.y + 10.0);
            self.arena_centred(pen, question, place, size.x - 20.0, WHITE);
            for (key, label, x) in [
                ("arena-quit", quit.as_str(), 0.27),
                ("arena-stay", data::text("arena_stay"), 0.73),
            ] {
                let down = self.held(key);
                let at = Vec2::new(at.x + size.x * x - 50.0, at.y + 34.0);
                let button = self.pill.show(pen, at, 100.0, label, Look::held(down));
                self.touch(key, at, button, true);
            }
        }
    }

    pub(super) fn arena_result(&mut self, pen: &mut Pen) {
        let Some((won, points, change, _)) = self.arena.result else {
            return;
        };
        let Some(at) = self.at("0-408") else { return };
        let size = self.size("0-408");
        let lost = [0.36, 0.33, 0.24, 1.0];
        let (art, word, color) = match won {
            Some(true) => ("arena_victory", "arena_won", [0.86, 0.16, 0.04, 1.0]),
            Some(false) => ("arena_defeat", "arena_lost", lost),
            None => ("arena_defeat", "arena_drawn", lost),
        };
        Self::art(pen, art, at, Vec2::new(305.0, 155.0));
        self.touch("0-408", at, size, false);
        let word = data::text(word);
        let middle = at + Vec2::new(152.5, 58.0);
        self.heading(pen, word, middle, (230.0, 34.0), color);
        let points = data::number(points);
        let line = data::text("arena_score").replace("%s", &format!("{points} ({change:+})"));
        let middle = at.x + 152.5;
        let ink = if won == Some(true) {
            [0.08, 0.01, 0.0, 1.0]
        } else {
            WHITE
        };
        let px = self.font.fit(&line, 240.0, 17.0);
        let left = middle - self.font.width(&line, px) / 2.0;
        let place = pen.f.snap_point(Vec2::new(left, at.y + 88.0));
        pen.text(&self.font, &line, place, px, ink);
        // Until they're home, there's no signing up again.
        if !self.arena.fighting() {
            for (key, word, x, w) in [
                ("408-2439", "arena_again", 64.0, 104.0),
                ("408-2482", "arena_exit", 176.0, SMALL.x),
            ] {
                let place = (at + Vec2::new(x, 119.0), Vec2::new(w, SMALL.y));
                self.word_button(pen, key, place, data::text(word), Look::Up);
            }
        }
    }
}

/// Giving up a match, and what it moves the hero's points by.
fn give_up(loss: i32) -> String {
    format!("{} ({loss:+})", data::text("arena_quit"))
}

/// 0 is before the first fight.
fn rank(rank: u32) -> String {
    if rank == 0 {
        "—".into()
    } else {
        data::number(rank)
    }
}
