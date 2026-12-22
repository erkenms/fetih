//! Avatar picker (`CDlgNpcFace`, window 212 in `GUI.ini`).
use super::*;

const SIZE: Vec2 = Vec2::new(256.0, 256.0);
const PER_PAGE: usize = 6;

// The client's six frames.
const SLOTS: [(Vec2, Vec2); PER_PAGE] = [
    (Vec2::new(22.0, 41.0), Vec2::splat(64.0)),
    (Vec2::new(97.0, 41.0), Vec2::splat(64.0)),
    (Vec2::new(171.0, 41.0), Vec2::splat(64.0)),
    (Vec2::new(22.0, 112.0), Vec2::splat(64.0)),
    (Vec2::new(97.0, 112.0), Vec2::splat(64.0)),
    (Vec2::new(171.0, 112.0), Vec2::splat(64.0)),
];

pub(super) struct FaceUi {
    pub list: Vec<u16>,
    pub page: usize,
    pub selected: Option<u16>,
}

impl Ui {
    pub fn open_face(&mut self, body: u32, current: u16, vfs: &tq::Vfs) {
        self.close_npc_dialog();
        let range = if rules::hero::Look::is_female(body) {
            201..=363
        } else {
            1..=163
        };
        let list: Vec<u16> = range
            .filter(|&id| {
                rules::hero::Look::valid_face(body, id)
                    && vfs.exists(&format!("data/playerface/{id}.dds"))
            })
            .collect();
        let current = rules::hero::Look::resolved_face(body, current);
        let idx = list.iter().position(|&id| id == current).unwrap_or(0);
        self.face = Some(FaceUi {
            page: idx / PER_PAGE,
            selected: list.get(idx).copied(),
            list,
        });
        self.open_lower("212");
    }

    pub fn close_face(&mut self) {
        self.face = None;
    }

    pub(super) fn face_open(&self) -> bool {
        self.face.is_some()
    }

    pub(super) fn face_click(&mut self, key: &str) {
        let Some(f) = &mut self.face else { return };
        if let Some(slot) = key
            .strip_prefix("face-slot ")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if let Some(&id) = f.list.get(f.page * PER_PAGE + slot) {
                f.selected = Some(id);
            }
            return;
        }
        match key {
            "face-close" => self.face = None,
            "face-up" => f.page = f.page.saturating_sub(1),
            "face-down" => {
                let pages = f.list.len().div_ceil(PER_PAGE).max(1);
                if f.page + 1 < pages {
                    f.page += 1;
                }
            }
            "face-agree" => {
                if let Some(id) = f.selected {
                    self.face_pick = Some(id);
                }
                self.face = None;
            }
            _ => {}
        }
    }

    pub(super) fn face_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if self.face.is_none() {
            return;
        }
        let origin = self.at("0-212").unwrap_or(Vec2::new(0.0, 65.0));
        self.titled_panel(
            gfx,
            f,
            "0-212",
            (origin, SIZE),
            data::text("face_title"),
            false,
            dpi,
        );
        for (i, &(pos, size)) in SLOTS.iter().enumerate() {
            let at = origin + pos;
            Self::art(gfx, f, "portrait_small", at - 2.0, size + 4.0);
            let Some(ui) = &self.face else { return };
            let Some(&id) = ui.list.get(ui.page * PER_PAGE + i) else {
                continue;
            };
            let path = format!("data/playerface/{id}.dds");
            if let Some(tex) = gfx.texture_size(&path) {
                f.sprite(&path, at, tex);
            }
            if ui.selected == Some(id) {
                kit::outline(gfx, f, at, size, MSG_BODY);
            }
            self.hot.push((format!("face-slot {i}"), at, size, true));
        }

        self.close_button(gfx, f, "face-close", origin + Vec2::new(227.0, 9.0));
        for (key, art, x) in [
            ("face-up", "ranking_back", 40.0),
            ("face-down", "ranking_next", 192.0),
        ] {
            let at = origin + Vec2::new(x, 186.0);
            self.art_icon(gfx, f, key, art, (at, Vec2::splat(24.0)), dpi);
        }
        let agree = (origin + Vec2::new(96.0, 187.0), arena::SMALL);
        let word = (data::text("face_change"), arena::GOLD);
        self.art_button(gfx, f, "face-agree", "button_small", agree, word, dpi);

        let cost =
            data::text("face_cost").replace("%s", &data::number(rules::hero::Look::FACE_PRICE));
        let lines = self.font.wrap(&cost, SIZE.x - 24.0, PX);
        let drop = Vec2::splat(dpi.round().max(1.0) / dpi);
        let line_h = PX + 2.0;
        let top_y = origin.y + 214.0;
        for (i, line) in lines.iter().enumerate() {
            let half = (self.font.width(line, PX) * dpi * 0.5).round() / dpi;
            let at = Vec2::new(origin.x + SIZE.x * 0.5 - half, top_y + i as f32 * line_h);
            self.font.draw(gfx, f, line, at + drop, PX, BLACK, dpi);
            self.font.draw(gfx, f, line, at, PX, MSG_BODY, dpi);
        }
    }
}
