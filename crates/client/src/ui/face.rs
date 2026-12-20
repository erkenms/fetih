//! Avatar picker (`CDlgNpcFace`, window 212 in `GUI.ini`).
use super::*;

const BG: &str = "data/main/DialogNpcFace.dds";
const SIZE: Vec2 = Vec2::new(256.0, 240.0);
const PER_PAGE: usize = 6;

// Exact inner bounds of the 6 recessed frames measured from DialogNpcFace.dds (256x256).
const SLOTS: [(Vec2, Vec2); PER_PAGE] = [
    (Vec2::new(22.0, 41.0), Vec2::splat(64.0)),
    (Vec2::new(97.0, 41.0), Vec2::splat(64.0)),
    (Vec2::new(171.0, 41.0), Vec2::splat(64.0)),
    (Vec2::new(22.0, 112.0), Vec2::splat(64.0)),
    (Vec2::new(97.0, 112.0), Vec2::splat(64.0)),
    (Vec2::new(171.0, 112.0), Vec2::splat(64.0)),
];

const CLOSE_TOP: (&str, Vec2, Vec2, &str, &str) = (
    "face-close",
    Vec2::new(230.0, 22.0),
    Vec2::splat(14.0),
    "data/main/CloseBtnS.dds",
    "data/main/CloseBtnSClick.dds",
);
const UP: (&str, Vec2, Vec2, &str, &str) = (
    "face-up",
    Vec2::new(20.0, 187.0),
    Vec2::new(62.0, 22.0),
    "data/main/NpcFaceBtnUp.dds",
    "data/main/NpcFaceBtnUpClick.dds",
);
const AGREE: (&str, Vec2, Vec2, &str, &str) = (
    "face-agree",
    Vec2::new(97.0, 187.0),
    Vec2::new(62.0, 22.0),
    "data/main/HotkeyChange.dds",
    "data/main/HotkeyChangeClick.dds",
);
const DOWN: (&str, Vec2, Vec2, &str, &str) = (
    "face-down",
    Vec2::new(173.0, 187.0),
    Vec2::new(62.0, 22.0),
    "data/main/NpcFaceBtnDown.dds",
    "data/main/NpcFaceBtnDownClick.dds",
);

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
        let Some(ui) = &self.face else { return };
        let origin = self.at("0-212").unwrap_or(Vec2::new(0.0, 65.0));
        // DDS textures are padded to powers of two (256x256 bg, 64x32 buttons, 16x16 close);
        // draw at native texture size rather than stretching into the GUI.ini hitbox.
        if let Some(tex) = gfx.texture_size(BG) {
            f.sprite(BG, origin, tex);
        }
        self.hot.push(("0-212".into(), origin, SIZE, false));

        for (i, &(pos, size)) in SLOTS.iter().enumerate() {
            let Some(&id) = ui.list.get(ui.page * PER_PAGE + i) else {
                continue;
            };
            let at = origin + pos;
            let path = format!("data/playerface/{id}.dds");
            if let Some(tex) = gfx.texture_size(&path) {
                f.sprite(&path, at, tex);
            }
            if ui.selected == Some(id) {
                kit::outline(gfx, f, at, size, MSG_BODY);
            }
            self.hot.push((format!("face-slot {i}"), at, size, true));
        }

        for (key, pos, hit, normal, pressed) in [CLOSE_TOP, UP, AGREE, DOWN] {
            let at = origin + pos;
            let path = if self.down.as_deref() == Some(key) {
                pressed
            } else {
                normal
            };
            if let Some(tex) = gfx.texture_size(path) {
                f.sprite(path, at, tex);
            }
            self.hot.push((key.into(), at, hit, true));
        }

        let cost = data::text("face_cost")
            .replace("%s", &data::number(rules::hero::Look::FACE_PRICE));
        let lines = self.font.wrap(&cost, SIZE.x - 24.0, PX);
        let drop = Vec2::splat(dpi.round().max(1.0) / dpi);
        let line_h = PX + 2.0;
        let top_y = origin.y + 210.0;
        for (i, line) in lines.iter().enumerate() {
            let half = (self.font.width(line, PX) * dpi * 0.5).round() / dpi;
            let at = Vec2::new(origin.x + SIZE.x * 0.5 - half, top_y + i as f32 * line_h);
            self.font.draw(gfx, f, line, at + drop, PX, BLACK, dpi);
            self.font.draw(gfx, f, line, at, PX, MSG_BODY, dpi);
        }
    }
}
