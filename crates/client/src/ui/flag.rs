//! The flag beside a hero's name (`CPlayer::ShowNationalityAni`), and the window to choose it
//! (`CDlgNationality`, window 591 in `GUI.ini`).
use super::*;

/// A flag fills the upper part of its 32 × 32 picture.
const FLAG: Vec2 = Vec2::new(32.0, 20.0);
const COLUMNS: usize = 3;
const ROWS: usize = (rules::hero::COUNTRIES.len() + 1).div_ceil(COLUMNS);
const CELL: Vec2 = Vec2::new(154.0, 24.0);
const GRID_AT: Vec2 = Vec2::new(14.0, 40.0);
pub(super) const SIZE: Vec2 = Vec2::new(
    COLUMNS as f32 * CELL.x + 2.0 * GRID_AT.x,
    ROWS as f32 * CELL.y + GRID_AT.y + 14.0,
);

fn draw(pen: &mut Pen, country: &str, at: Vec2, size: Vec2) {
    let path = ["data/interface/style01/national/", country, "pic.dds"].concat();
    if pen.gfx.texture_size(&path).is_some() {
        let uv = [0.0, 0.0, 1.0, FLAG.y / FLAG.x];
        pen.f.quad(&path, at, size, uv, WHITE);
    }
}

fn name(country: &str) -> &'static str {
    data::text(&format!("flag_{country}"))
}

impl Ui {
    /// Draws `country`'s flag left of the hero's name, `left` further out, and says how much room
    /// it took.
    pub fn flag_mark(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        text: &str,
        country: &str,
        top: Vec2,
        left: f32,
        px: f32,
        dpi: f32,
    ) -> f32 {
        let pen = &mut Pen::new(gfx, f, dpi);
        let half = pen.snap(self.role_name_width(text, px) / 2.0);
        let size = Vec2::new(pen.snap(FLAG.x * px / PX), pen.snap(FLAG.y * px / PX));
        let out = pen.snap(left + 4.0 * px / PX) + size.x;
        let at = Vec2::new(top.x - half - out, top.y - pen.snap((size.y - px) / 2.0));
        draw(pen, country, at, size);
        out
    }

    /// The character page's line: the flag, and the button to change it.
    pub(super) fn flag_line(&mut self, pen: &mut Pen, hero: &Hero, at: Vec2, right: f32) {
        let button = Vec2::new(62.0, 20.0);
        let button_at = Vec2::new(right - button.x, at.y - 3.0);
        let value_right = button_at.x - 8.0;
        let value = if hero.flag.is_some() { "" } else { "—" };
        kit::line(
            pen,
            &self.font,
            at,
            value_right,
            data::text("role_flag"),
            value,
        );
        if let Some(country) = &hero.flag {
            let at = Vec2::new(value_right - FLAG.x, at.y - 3.0);
            draw(pen, country, at, FLAG);
        }
        let word = data::text("face_change");
        self.word_button(pen, "country-open", (button_at, button), word, Look::Up);
    }

    pub(super) fn flag_click(&mut self, key: &str) {
        self.flags = key == "country-open" && !self.flags;
        if let Some(country) = key.strip_prefix("country-pick ") {
            self.flag_pick = Some((country != "none").then(|| country.to_owned()));
        }
    }

    pub(super) fn flag_window(&mut self, pen: &mut Pen) {
        let Some(origin) = self.at("0-country") else {
            return;
        };
        self.titled_panel(
            pen,
            "0-country",
            (origin, SIZE),
            data::text("flag_title"),
            false,
        );
        self.close_button(pen, "country-close", origin + close_pos(SIZE.x));
        let mut countries = rules::hero::COUNTRIES;
        countries.sort_by_cached_key(|c| crate::gm::fold(name(c)));
        for (i, country) in ["none"].into_iter().chain(countries).enumerate() {
            let cell = Vec2::new((i / ROWS) as f32, (i % ROWS) as f32);
            let at = origin + GRID_AT + cell * CELL;
            draw(pen, country, at + Vec2::new(0.0, 2.0), FLAG);
            let (word, room) = (name(country), CELL.x - FLAG.x - 12.0);
            let px = self.font.fit(word, room, PX);
            let color = if self.over(at, CELL) {
                WHITE
            } else {
                kit::CREAM
            };
            let word_at = at + Vec2::new(FLAG.x + 6.0, (CELL.y - px) / 2.0 - 1.0);
            pen.text(&self.font, word, pen.f.snap_point(word_at), px, color);
            self.touch(format!("country-pick {country}"), at, CELL, true);
        }
    }
}
