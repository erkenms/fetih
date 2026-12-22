//! The Arena Qualifier's windows: the board (window 402, its content 404 for one against one and
//! 530 for teams), the ranking (406, 531), the call (407 with the rivals of 409 or 532 under it),
//! the score (411), leaving (412) and how it ended (408).
use net::{ArenaAct, ArenaMode, ArenaRow, ArenaSide, ArenaState};

use super::*;

/// The gold `CDlgArenaScore` writes its numbers in.
const GOLD: [f32; 4] = kit::rgb(0xf8, 0xdb, 0xa7);
/// Fights a page of the combat list shows, and how far apart.
const FIGHTS: usize = 6;
const RANKING_LINE: f32 = 20.0;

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
    result: Option<(bool, u32, i32, ArenaMode)>,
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

    pub fn result(&mut self, won: bool, points: u32, change: i32) {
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

    fn show(&mut self, mode: ArenaMode) {
        self.open = Some(mode);
        self.page = 0;
        self.acts.push(ArenaAct::Board(mode));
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
            "404-2482" | "530-2482" | "407-2689" => a.acts.push(ArenaAct::Leave),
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
    #[allow(clippy::too_many_arguments)]
    fn arena_centred(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: &str,
        (x, y): (f32, f32),
        w: f32,
        color: [f32; 4],
        dpi: f32,
    ) {
        let px = self.font.fit(s, w, PX);
        let at = Vec2::new(x - self.font.width(s, px) / 2.0, y);
        self.arena_text(gfx, f, s, at, px, color, dpi);
    }

    /// Over the see-through frames, text needs its shadow.
    #[allow(clippy::too_many_arguments)]
    fn arena_text(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: &str,
        at: Vec2,
        px: f32,
        color: [f32; 4],
        dpi: f32,
    ) {
        let at = f.snap_point(at);
        self.font.draw(gfx, f, s, at + Vec2::ONE, px, BLACK, dpi);
        self.font.draw(gfx, f, s, at, px, color, dpi);
    }

    /// A background cut in four.
    fn arena_tiles(&self, gfx: &mut Gfx, f: &mut Frame, section: &str, at: Vec2) {
        let mut corner = Vec2::ZERO;
        for frame in 0..4 {
            let Some(path) = self.picture(section, frame).map(str::to_owned) else {
                return;
            };
            self.pic(gfx, f, &path, at + corner);
            let Some(size) = gfx.texture_size(&path) else {
                return;
            };
            corner = match frame {
                0 => Vec2::new(size.x, 0.0),
                1 => Vec2::new(0.0, size.y),
                _ => Vec2::new(corner.x + size.x, corner.y),
            };
        }
    }

    fn arena_pic(&self, gfx: &mut Gfx, f: &mut Frame, section: &str, at: Vec2) {
        if let Some(path) = self.picture(section, 0).map(str::to_owned) {
            self.pic(gfx, f, &path, at);
        }
    }

    fn arena_face(&self, gfx: &mut Gfx, f: &mut Frame, face: (u32, u16), at: Vec2, size: Vec2) {
        let path = profile::face(face.0, face.1);
        if gfx.texture_size(&path).is_some() {
            f.sprite(&path, at, size);
        }
    }

    /// `n` in the arena's own digits, centred on `x`.
    fn arena_number(&self, gfx: &mut Gfx, f: &mut Frame, n: u32, x: f32, y: f32) {
        const DIGIT: f32 = 16.0;
        let digits = n.to_string();
        let left = x - digits.len() as f32 * DIGIT / 2.0;
        for (i, d) in digits.chars().enumerate() {
            let at = Vec2::new(left + i as f32 * DIGIT, y);
            self.arena_pic(gfx, f, &format!("arena_num{d}"), at);
        }
    }

    /// The board of the open tab.
    pub(super) fn arena_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(mode) = self.arena.open else { return };
        let Some(at) = self.at("0-402") else { return };
        let team = mode == ArenaMode::Team;
        let bg = if team {
            "grouparena_bg"
        } else {
            "arena_arenabg"
        };
        self.arena_tiles(gfx, f, bg, at);
        self.hot
            .push(("0-402".into(), at, self.size("0-402"), false));
        self.button(gfx, f, "402-3262", "public_closesignbtn");
        for (key, section, on) in [
            ("402-2541", "arena_competebtn", !team),
            ("402-3690", "grouparena_groupbtn", team),
        ] {
            let on = on || self.down.as_deref() == Some(key);
            self.control_as(gfx, f, key, Some(section), on);
        }

        let window = if team { "530" } else { "404" };
        let key = |id: u32| format!("{window}-{id}");
        self.button(gfx, f, &key(2562), "arena_taxisbtn");
        self.button(gfx, f, &key(1570), "arena_leftbtn");
        self.button(gfx, f, &key(1571), "arena_rightbtn");
        self.button(gfx, f, &key(1573), "arena_refurebtn");
        if matches!(self.arena.state, ArenaState::Idle) {
            self.button(gfx, f, &key(1572), "arena_joinbtn");
        } else {
            self.button(gfx, f, &key(2482), "arena_leavebtn");
        }
        let place = |id: u32| self.at(&key(id)).unwrap_or_default();
        let size = |id: u32| self.size(&key(id));

        let Some(board) = self.arena.board.as_ref().filter(|b| b.mode == mode) else {
            return;
        };
        let me = &board.me;
        self.arena_pic(gfx, f, "arena_headbigpic", place(2559));
        self.arena_face(gfx, f, (me.body, me.face), place(2544), size(2544));
        let middle = place(2544).x + size(2544).x / 2.0;
        self.arena_centred(gfx, f, &me.name, (middle, place(2547).y), 90.0, WHITE, dpi);
        let info = at + Vec2::new(if team { 114.0 } else { 140.0 }, 40.0 + 96.0);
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
            let at = info + Vec2::new(0.0, i as f32 * 23.0 + 4.0);
            let label = data::text(label);
            let px = self.font.fit(label, 102.0, PX);
            self.arena_text(gfx, f, label, at, px, WHITE, dpi);
            let at = at + Vec2::X * 105.0;
            self.arena_text(gfx, f, &value, at, PX, GOLD, dpi);
        }

        for row in &board.top {
            let i = row.rank - 1;
            self.arena_pic(
                gfx,
                f,
                &format!("arena_rank{}pic", row.rank),
                place(2566 + i),
            );
            let (face, size) = (place(2576 + i), size(2576 + i));
            if i >= 3 {
                self.arena_pic(gfx, f, "arena_headsmallpic", face - Vec2::splat(3.0));
            }
            self.arena_face(gfx, f, (row.body, row.face), face, size);
            let x = face.x + size.x / 2.0;
            if i < 3 {
                self.arena_centred(gfx, f, &row.name, (x, place(2593 + i).y), 90.0, WHITE, dpi);
            }
        }

        let first = self.arena.page * FIGHTS;
        for (i, sides) in board.fights.iter().skip(first).take(FIGHTS).enumerate() {
            let y = |step: f32| i as f32 * step;
            for (side, fighter) in sides.iter().enumerate() {
                if team {
                    let at = place(if side == 0 { 2666 } else { 2673 } + i as u32);
                    self.arena_team(gfx, f, fighter, at, dpi);
                } else {
                    let content = at + Vec2::new(0.0, 40.0 + y(60.0));
                    let (bg, x) = [
                        ("arena_personinfo1pic", 408.0),
                        ("arena_personinfopic", 544.0),
                    ][side];
                    self.arena_pic(gfx, f, bg, content + Vec2::new(x, 20.0));
                    let face = place(2602 + i as u32 * 10 + side as u32);
                    self.arena_face(
                        gfx,
                        f,
                        (fighter.body, fighter.face),
                        face,
                        Vec2::splat(33.0),
                    );
                    let middle = (content.x + x + 49.0, content.y + 60.0);
                    self.arena_centred(gfx, f, &fighter.name, middle, 92.0, WHITE, dpi);
                }
            }
            self.arena_pic(gfx, f, "arena_vspic", place(2604 + i as u32 * 10));
        }
        let at = place(1570);
        let middle = (at.x + place(1571).x + size(1571).x) / 2.0;
        let page = format!(
            "{}/{}",
            self.arena.page + 1,
            pages(board.fights.len(), FIGHTS)
        );
        self.arena_centred(gfx, f, &page, (middle, at.y + 3.0), 40.0, WHITE, dpi);

        let (status, waited) = match self.arena.state {
            ArenaState::Idle => ("arena_not_joined", None),
            ArenaState::Waiting { for_ms, .. } => (
                "arena_in_queue",
                Some(for_ms + (now - self.arena.since).max(0.0) as u32),
            ),
            ArenaState::Called { .. } => ("arena_in_queue", None),
            ArenaState::Fighting { .. } => ("arena_in_fight", None),
        };
        let mut lines = vec![(2681, "arena_waiting", data::number(board.waiting))];
        if let Some(ms) = waited {
            lines.push((2683, "arena_wait_time", clock(ms)));
        }
        lines.push((2685, "arena_status", data::text(status).into()));
        for (id, label, value) in lines {
            let at = place(id);
            let label = data::text(label);
            self.arena_text(gfx, f, label, at, PX, WHITE, dpi);
            let at = at + Vec2::X * (self.font.width(label, PX) + 5.0);
            self.arena_text(gfx, f, &value, at, PX, GOLD, dpi);
        }
    }

    fn arena_team(&self, gfx: &mut Gfx, f: &mut Frame, side: &ArenaSide, at: Vec2, dpi: f32) {
        self.arena_pic(gfx, f, "grouparena_teaminpic", at);
        let middle = at.x + 49.0;
        let leader = data::text("arena_leader");
        self.arena_centred(gfx, f, leader, (middle, at.y + 3.0), 92.0, WHITE, dpi);
        self.arena_centred(gfx, f, &side.name, (middle, at.y + 20.0), 92.0, GOLD, dpi);
        let members = format!("{} {}", data::text("arena_members"), side.fighters);
        self.arena_centred(gfx, f, &members, (middle, at.y + 38.0), 92.0, WHITE, dpi);
    }

    pub(super) fn arena_ranking(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some(r) = &self.arena.ranking else { return };
        let (window, bg) = match r.mode {
            ArenaMode::Solo => ("406", "arena_taxisbg"),
            ArenaMode::Team => ("531", "grouparena_compositorbg"),
        };
        let mode = r.mode;
        let frame = format!("0-{window}");
        let Some(at) = self.at(&frame) else { return };
        self.arena_pic(gfx, f, bg, at);
        self.hot.push((frame.clone(), at, self.size(&frame), false));
        for (id, section) in [
            (1669, "public_closesignbtn"),
            (2600, "arena_firstbtn"),
            (2601, "arena_leftbtn"),
            (2602, "arena_rightbtn"),
            (2603, "arena_lastbtn"),
        ] {
            self.button(gfx, f, &format!("{window}-{id}"), section);
        }
        let Some(r) = &self.arena.ranking else { return };
        // The columns' middles, under the headings painted on the two backgrounds.
        let columns = match mode {
            ArenaMode::Solo => [40.0, 120.0, 208.0, 281.0, 335.0, 422.0],
            ArenaMode::Team => [46.0, 120.0, 204.0, 286.0, 342.0, 419.0],
        };
        let mine = self.arena.board.as_ref().map(|b| &b.me.name);
        for (i, row) in r.rows.iter().enumerate() {
            let y = at.y + 83.0 + i as f32 * RANKING_LINE;
            let honor = rules::arena::honor(mode, row.rank);
            let class = self.profession_name(Profession(row.profession));
            let cells = [
                (rank(row.rank), 40.0),
                (row.name.clone(), 100.0),
                (data::number(row.points), 70.0),
                (class.to_string(), 72.0),
                (row.level.to_string(), 30.0),
                (data::number(honor), 70.0),
            ];
            for ((s, w), x) in cells.iter().zip(columns) {
                let color = if mine == Some(&row.name) { GOLD } else { WHITE };
                self.arena_centred(gfx, f, s, (at.x + x, y), *w, color, dpi);
            }
        }
        let count = pages(r.total as usize, net::ARENA_PAGE);
        let page = format!("{}/{count}", r.page + 1);
        self.arena_centred(
            gfx,
            f,
            &page,
            (at.x + 242.0, at.y + 293.0),
            50.0,
            WHITE,
            dpi,
        );
    }

    /// An opponent is found: answer in time.
    pub(super) fn arena_call(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let ArenaState::Called {
            mode,
            left_ms,
            leads,
            accepted,
            ..
        } = self.arena.state
        else {
            return;
        };
        let Some(at) = self.at("0-407") else { return };
        let size = self.size("0-407");
        self.arena_pic(gfx, f, "arena_timebg", at);
        self.hot.push(("0-407".into(), at, size, false));
        self.arena_pic(gfx, f, "arena_timetitle", at + Vec2::new(57.0, 10.0));
        let secs = self.arena.left(left_ms, now).div_ceil(1000);
        self.arena_number(gfx, f, secs, at.x + 125.0, at.y + 36.0);
        self.arena_pic(gfx, f, "arena_secondpic", at + Vec2::new(145.0, 36.0));
        if accepted {
            let lines = self
                .font
                .wrap(data::text("arena_wait_for"), size.x - 40.0, PX);
            for (i, line) in lines.iter().enumerate() {
                let at = (at.x + size.x / 2.0, at.y + 70.0 + i as f32 * 15.0);
                self.arena_centred(gfx, f, line, at, size.x, WHITE, dpi);
            }
        } else if leads {
            self.button(gfx, f, "407-2688", "arena_fightbtn");
            self.button(gfx, f, "407-2689", "arena_losebtn");
        }

        let ArenaState::Called { rivals, .. } = &self.arena.state else {
            return;
        };
        if mode == ArenaMode::Solo {
            let Some(rival) = rivals.first() else { return };
            let at = at + Vec2::new(0.0, size.y + 4.0);
            self.arena_pic(gfx, f, "arena_infobg", at);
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
                    at + Vec2::new(15.0 + (i % 2) as f32 * 135.0, 34.0 + (i / 2) as f32 * 45.0);
                let label = data::text(label);
                self.arena_text(gfx, f, label, at, PX, WHITE, dpi);
                let at = at + Vec2::X * (self.font.width(label, PX) + 5.0);
                self.arena_text(gfx, f, &value, at, PX, GOLD, dpi);
            }
            self.hot
                .push(("0-407".into(), at, self.size("0-409"), false));
        } else {
            let team = self.size("0-532");
            let at = at + Vec2::new(((size.x - team.x) / 2.0).round(), size.y + 4.0);
            self.arena_pic(gfx, f, "grouparena_rivalinfobg", at);
            for (i, rival) in rivals.iter().enumerate() {
                let y = at.y + 63.0 + i as f32 * RANKING_LINE;
                let class = self.profession_name(Profession(rival.profession));
                for (s, x, w) in [
                    (rival.name.clone(), 73.0, 110.0),
                    (rival.level.to_string(), 145.0, 30.0),
                    (class.to_string(), 192.0, 60.0),
                    (rank(rival.rank), 254.0, 40.0),
                    (data::number(rival.points), 331.0, 80.0),
                ] {
                    self.arena_centred(gfx, f, &s, (at.x + x, y), w, WHITE, dpi);
                }
            }
            self.hot.push(("0-407".into(), at, team, false));
        }
    }

    /// `Arena_TipPic`: a frame in nine, its corners' columns in order.
    fn arena_frame(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
        let paths: Vec<String> = (0..9)
            .filter_map(|i| self.picture("arena_tippic", i).map(str::to_owned))
            .collect();
        let sizes: Vec<Vec2> = paths.iter().filter_map(|p| gfx.texture_size(p)).collect();
        if sizes.len() < 9 {
            return;
        }
        let widths = [sizes[0].x, size.x - sizes[0].x - sizes[6].x, sizes[6].x];
        let heights = [sizes[0].y, size.y - sizes[0].y - sizes[2].y, sizes[2].y];
        let mut x = at.x;
        for (column, w) in widths.into_iter().enumerate() {
            let mut y = at.y;
            for (row, h) in heights.into_iter().enumerate() {
                f.sprite(&paths[column * 3 + row], Vec2::new(x, y), Vec2::new(w, h));
                y += h;
            }
            x += w;
        }
    }

    /// The fight under way: both sides' damage, the time and the way out.
    pub(super) fn arena_score(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let ArenaState::Fighting {
            names,
            ready_ms,
            left_ms,
            ..
        } = &self.arena.state
        else {
            return;
        };
        let Some(at) = self.at("0-411") else { return };
        let size = self.size("0-411");
        self.arena_frame(gfx, f, at, size);
        let middle = at.x + size.x / 2.0;
        self.arena_pic(gfx, f, "arena_vslpic", Vec2::new(middle - 8.0, at.y + 16.0));
        for (i, name) in names.iter().enumerate() {
            let x = at.x + size.x * [0.24, 0.76][i];
            self.arena_centred(gfx, f, name, (x, at.y + 8.0), 125.0, WHITE, dpi);
            let score = data::number(self.arena.score[i]);
            self.arena_centred(gfx, f, &score, (x, at.y + 30.0), 125.0, GOLD, dpi);
        }
        // The fight's time stands still until they're ready.
        let left = self.arena.left(*left_ms, now).min(left_ms - ready_ms);
        let left = clock(left);
        self.arena_centred(gfx, f, &left, (middle, at.y + 46.0), 60.0, WHITE, dpi);
        let ready = self.arena.left(*ready_ms, now).div_ceil(1000);
        if ready > 0 && !self.arena.quitting {
            self.arena_number(gfx, f, ready, middle, at.y + size.y + 14.0);
        }
        self.hot.push(("0-411".into(), at, size, false));
        if self.arena.result.is_none() {
            let button = Vec2::new(at.x + size.x + 4.0, at.y + 2.0);
            let held = self.down.as_deref() == Some("412-2482");
            let hit = self.size("412-2482");
            self.pic_button(gfx, f, "412-2482", "arena_exitdbtn", button, hit, held);
        }
        if self.arena.quitting && self.arena.result.is_none() {
            let at = at + Vec2::new(0.0, size.y + 6.0);
            self.arena_frame(gfx, f, at, size);
            self.hot.push(("0-411".into(), at, size, false));
            let question = data::text("arena_quit_question");
            let place = (middle, at.y + 10.0);
            self.arena_centred(gfx, f, question, place, size.x - 20.0, WHITE, dpi);
            for (key, label, x) in [
                ("arena-quit", "arena_quit", 0.27),
                ("arena-stay", "arena_stay", 0.73),
            ] {
                let down = self.down.as_deref() == Some(key);
                let at = Vec2::new(at.x + size.x * x - 50.0, at.y + 34.0);
                let label = data::text(label);
                let button = self
                    .pill
                    .draw(gfx, f, &self.title, at, 100.0, label, down, dpi);
                self.hot.push((key.into(), at, button, true));
            }
        }
    }

    pub(super) fn arena_result(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some((won, points, change, _)) = self.arena.result else {
            return;
        };
        let Some(at) = self.at("0-408") else { return };
        let size = self.size("0-408");
        let bg = if won {
            "arena_victorybg"
        } else {
            "arena_losebg"
        };
        self.arena_pic(gfx, f, bg, at);
        self.hot.push(("0-408".into(), at, size, false));
        let line = data::text("arena_score").replace("%s", &format!("{points} ({change:+})"));
        let middle = at.x + size.x / 2.0;
        let ink = if won { [0.08, 0.01, 0.0, 1.0] } else { WHITE };
        let px = self.font.fit(&line, 240.0, 17.0);
        let left = middle - self.font.width(&line, px) / 2.0;
        let place = f.snap_point(Vec2::new(left, at.y + 88.0));
        self.font.draw(gfx, f, &line, place, px, ink, dpi);
        // Until they're home, there's no signing up again.
        if !self.arena.fighting() {
            self.button(gfx, f, "408-2439", "arena_continuebtn");
            self.button(gfx, f, "408-2482", "arena_exitbtn");
        }
    }
}

/// 0 is before the first fight.
fn rank(rank: u32) -> String {
    if rank == 0 {
        "—".into()
    } else {
        data::number(rank)
    }
}
