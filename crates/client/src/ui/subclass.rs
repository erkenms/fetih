//! `CDlgSubProfession` (window 594) on its own picture, its card panel laid out anew from the
//! picture's own parts: every subclass on one page, four to a row, and an empty card.

use glam::Vec2;
use net::{SubclassAct, Subclasses};

use super::{LINE, MSG_BODY, Ui, WHITE};
use crate::gfx::{Frame, Gfx};
use crate::kit::{PILL, Pill};

const PX: f32 = 13.0;
/// `CDlgQuery::OnBtnSubProfession`: below this the window doesn't open.
const LEVEL: u32 = 70;
/// `FitPro1BG`'s parts, in its texels: the card panel inside the frame, a plain stretch of
/// a card, the lines between cards, a picture's frame (2 texels thick) and a plain stretch of
/// the bottom band.
const PANEL: (Vec2, Vec2) = (Vec2::new(13.0, 33.0), Vec2::new(635.0, 299.0));
const PLAIN: (Vec2, Vec2) = (Vec2::new(95.0, 34.0), Vec2::new(130.0, 148.0));
const UPRIGHT: (Vec2, Vec2) = (Vec2::new(227.0, 34.0), Vec2::new(1.0, 148.0));
const ACROSS: (Vec2, Vec2) = (Vec2::new(13.0, 183.0), Vec2::new(213.0, 1.0));
const SLOT: (Vec2, Vec2) = (Vec2::new(26.0, 46.0), Vec2::new(64.0, 64.0));
const SLOT_EDGE: f32 = 2.0;
const BAND: (Vec2, Vec2) = (Vec2::new(150.0, 333.0), Vec2::new(120.0, 32.0));
/// The band's study label, after its icon, covered by ours.
const LABEL: Vec2 = Vec2::new(40.0, 333.0);
/// The pictures' art takes 49 of their 64 texels.
const PICTURE: f32 = 49.0;
const COLUMNS: usize = 4;
const CARD: Vec2 = Vec2::new(158.0, 149.0);
const MARGIN: f32 = 8.0;
const TEXT_X: f32 = MARGIN + PICTURE + 2.0 * SLOT_EDGE + 8.0;
/// `msgbox.ini`'s `Default452`: its box size, text rect (from, width), 14 px text, and the
/// middles of its OK and Cancel rects.
const ASK: (Vec2, Vec2) = (Vec2::ZERO, Vec2::new(290.0, 108.0));
const ASK_TEXT: (Vec2, f32) = (Vec2::new(10.0, 10.0), 265.0);
const ASK_PX: f32 = 14.0;
const ASK_OK: Vec2 = Vec2::new(133.5, 89.5);
const ASK_CANCEL: Vec2 = Vec2::new(233.5, 89.5);
const GREY: [f32; 4] = [0.55, 0.55, 0.55, 1.0];

fn subclasses() -> &'static [data::Subclass] {
    &data::get().subclasses
}

/// A line with `%s` filled in order.
fn line(key: &str, args: &[&str]) -> String {
    args.iter()
        .fold(data::text(key).to_string(), |s, a| s.replacen("%s", a, 1))
}

impl Ui {
    pub(super) fn toggle_subclass(&mut self) {
        if self.level < LEVEL {
            let body = line("subclass_too_low", &[&LEVEL.to_string()]);
            self.notice(&body, "");
            return;
        }
        self.subclass = !self.subclass;
    }

    fn card_at(&self, i: usize) -> Option<Vec2> {
        let (col, row) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        Some(self.at("0-594")? + PANEL.0 + Vec2::new(col, row) * (CARD + 1.0))
    }

    /// Part `src` of `path` (in its texels) stretched over `size`.
    fn part(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        path: &str,
        src: (Vec2, Vec2),
        at: Vec2,
        size: Vec2,
        tint: [f32; 4],
    ) {
        let Some(tex) = gfx.texture_size(path) else {
            return;
        };
        let (from, to) = (src.0 / tex, (src.0 + src.1) / tex);
        f.quad(path, at, size, [from.x, from.y, to.x, to.y], tint);
    }

    /// A picture's frame around `inner`, its corners and edges kept and its middle stretched.
    fn slot(&self, gfx: &mut Gfx, f: &mut Frame, bg: &str, at: Vec2, inner: f32) {
        let e = SLOT_EDGE;
        let (src, n) = (SLOT.0, SLOT.1.x - 2.0 * e);
        let cuts = [(0.0, e, 0.0, e), (e, n, e, inner), (e + n, e, e + inner, e)];
        for &(sx, sw, dx, dw) in &cuts {
            for &(sy, sh, dy, dh) in &cuts {
                let from = (src + Vec2::new(sx, sy), Vec2::new(sw, sh));
                let to = at + Vec2::new(dx, dy);
                self.part(gfx, f, bg, from, to, Vec2::new(dw, dh), WHITE);
            }
        }
    }

    /// A button of ours from `x` (its left, or its right if `right`) along the card's bottom;
    /// pressed while held or `on`.
    #[allow(clippy::too_many_arguments)]
    fn card_button(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        key: String,
        label: &str,
        card: Vec2,
        right: bool,
        on: bool,
        dpi: f32,
    ) {
        let down = on || self.down.as_deref() == Some(key.as_str());
        let width = Pill::width(&self.title, label);
        let x = if right {
            CARD.x - MARGIN - width
        } else {
            MARGIN
        };
        let at = card + Vec2::new(x, CARD.y - MARGIN - PILL.1 as f32);
        let size = self
            .pill
            .draw(gfx, f, &self.title, at, 0.0, label, down, dpi);
        self.hot.push((key, at, size, true));
    }

    pub(super) fn subclass_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if !self.subclass {
            return;
        }
        let Some(at) = self.at("0-594") else { return };
        let (Some(bg), Some(bg2)) = (
            self.picture("fitwork_fitworkbg", 0).cloned(),
            self.picture("fitwork_fitworkbg", 1).cloned(),
        ) else {
            return;
        };
        self.pic(gfx, f, &bg, at);
        let left = gfx.texture_size(&bg).map_or(512.0, |s| s.x);
        self.pic(gfx, f, &bg2, at + Vec2::new(left, 0.0));
        self.hot
            .push(("0-594".into(), at, self.size("0-594"), false));
        if let Some(plate) = &self.subclass_plate {
            plate.draw(gfx, f, &self.title, at, data::text("subclass_title"), dpi);
        }
        self.part(gfx, f, &bg, BAND, at + LABEL, BAND.1, WHITE);
        let study = format!("{} {}", data::text("subclass_study"), self.subclasses.study);
        let study_at = at + LABEL + Vec2::new(2.0, 9.0);
        self.font.draw(gfx, f, &study, study_at, PX, MSG_BODY, dpi);
        for i in 0..8 {
            let card = self.card_at(i).unwrap_or_default();
            self.part(gfx, f, &bg, PLAIN, card, CARD, WHITE);
        }
        // A line at least a pixel wide, wherever it falls.
        let thin = if f.snap > 0.0 {
            1.0 / f.snap.min(1.0)
        } else {
            1.0
        };
        for col in 1..COLUMNS {
            let x = PANEL.0.x + col as f32 * (CARD.x + 1.0) - 1.0;
            let size = Vec2::new(thin, PANEL.1.y);
            self.part(
                gfx,
                f,
                &bg,
                UPRIGHT,
                at + Vec2::new(x, PANEL.0.y),
                size,
                WHITE,
            );
        }
        let y = PANEL.0.y + CARD.y;
        let size = Vec2::new(PANEL.1.x, thin);
        self.part(
            gfx,
            f,
            &bg,
            ACROSS,
            at + Vec2::new(PANEL.0.x, y),
            size,
            WHITE,
        );
        self.held_control(gfx, f, "594-5087");

        for (i, sub) in subclasses().iter().enumerate() {
            let card = self.card_at(i).unwrap_or_default();
            self.slot(gfx, f, &bg, card + MARGIN, PICTURE);
            let joined = self.subclasses.get(&sub.key).cloned();
            let tint = if joined.is_some() { WHITE } else { GREY };
            if let Some(path) = self.picture(&sub.picture, 0).cloned() {
                let picture = (Vec2::ZERO, Vec2::splat(PICTURE));
                let to = card + MARGIN + SLOT_EDGE;
                self.part(gfx, f, &path, picture, to, picture.1, tint);
            }
            let text = card + Vec2::new(TEXT_X, MARGIN + 2.0);
            let effect_at = card + Vec2::new(MARGIN, 2.0 * MARGIN + PICTURE + 2.0 * SLOT_EDGE);
            let Some(j) = joined else {
                self.font.draw(gfx, f, &sub.name, text, PX, GREY, dpi);
                self.wrapped(gfx, f, &sub.about_at(1), effect_at, GREY, dpi);
                continue;
            };
            self.font.draw(gfx, f, &sub.name, text, PX, MSG_BODY, dpi);
            let level = line("subclass_lev", &[&j.level.to_string()]);
            let level_at = text + Vec2::new(0.0, LINE + 2.0);
            self.font.draw(gfx, f, &level, level_at, PX, WHITE, dpi);
            self.wrapped(gfx, f, &sub.about_at(j.level), effect_at, WHITE, dpi);
            let corner = card + CARD - Vec2::new(MARGIN, MARGIN);
            if j.level >= data::SUBCLASS_TOP {
                if let Some(path) = self.picture("fitwork_fulllevelpic", 0).cloned()
                    && let Some(size) = gfx.texture_size(&path)
                {
                    f.sprite(&path, corner - size, size);
                }
            } else {
                let (key, label) = (format!("594-up {i}"), data::text("subclass_raise"));
                self.card_button(gfx, f, key, label, card, true, false, dpi);
            }
            if sub.suit.is_some() {
                let (label, on) = (data::text("subclass_suit"), self.subclasses.suit);
                self.card_button(gfx, f, "594-suit".into(), label, card, false, on, dpi);
            }
        }

        let card = self.card_at(subclasses().len()).unwrap_or_default();
        self.slot(gfx, f, &bg, card + MARGIN, PICTURE);
        self.raise_ask(gfx, f, dpi);
    }

    /// `msgbox.ini`'s `Default452` box, centred on the window, asking to spend the points.
    fn raise_ask(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some(sub) = self.subclass_ask.and_then(|i| subclasses().get(i)) else {
            return;
        };
        let (Some(window), Some(cost)) = (self.at("0-594"), self.raise_cost(sub)) else {
            return;
        };
        let Some(bg) = self.picture("dialog15", 0).cloned() else {
            return;
        };
        let at = (window + (self.size("0-594") - ASK.1) / 2.0).round();
        self.part(gfx, f, &bg, (Vec2::ZERO, ASK.1), at, ASK.1, WHITE);
        self.hot.push(("0-452".into(), at, ASK.1, false));
        let ask = line(
            "subclass_raise_ask",
            &[&self.subclasses.study.to_string(), &cost.to_string()],
        );
        for (i, row) in self.font.wrap(&ask, ASK_TEXT.1, ASK_PX).iter().enumerate() {
            let row_at = at + ASK_TEXT.0 + Vec2::new(0.0, i as f32 * LINE);
            self.font.draw(gfx, f, row, row_at, ASK_PX, MSG_BODY, dpi);
        }
        for (key, label, centre) in [
            ("452-ok", "subclass_yes", ASK_OK),
            ("452-cancel", "subclass_no", ASK_CANCEL),
        ] {
            let label = data::text(label);
            let down = self.down.as_deref() == Some(key);
            let width = Pill::width(&self.title, label);
            let at = at + centre - Vec2::new(width, PILL.1 as f32) / 2.0;
            let size = self
                .pill
                .draw(gfx, f, &self.title, at, 0.0, label, down, dpi);
            self.hot.push((key.into(), at, size, true));
        }
    }

    /// The study points `sub`'s next level takes; none at the top.
    fn raise_cost(&self, sub: &data::Subclass) -> Option<u64> {
        sub.study_from(self.subclasses.get(&sub.key)?.level)
    }

    fn wrapped(&self, gfx: &mut Gfx, f: &mut Frame, s: &str, at: Vec2, color: [f32; 4], dpi: f32) {
        let width = CARD.x - 2.0 * MARGIN;
        let rows = s.lines().flat_map(|l| self.font.wrap(l, width, PX));
        for (i, row) in rows.enumerate() {
            let at = at + Vec2::new(0.0, i as f32 * LINE);
            self.font.draw(gfx, f, &row, at, PX, color, dpi);
        }
    }

    /// The tip over an Upgrade button: what the next level takes.
    pub(super) fn subclass_tip(&self) -> Option<String> {
        let i: usize = self
            .hit(self.mouse)?
            .strip_prefix("594-up ")?
            .parse()
            .ok()?;
        self.raise_needs(subclasses().get(i)?)
    }

    fn raise_needs(&self, sub: &data::Subclass) -> Option<String> {
        let level = self.subclasses.get(&sub.key)?.level;
        let cost = self.raise_cost(sub)?;
        Some(line(
            "subclass_raise_needs",
            &[&(level + 1).to_string(), &cost.to_string()],
        ))
    }

    fn held_control(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str) {
        let held = self.down.as_deref() == Some(key);
        self.control(gfx, f, key, held);
    }

    /// A click in the window; false if it wasn't the window's.
    pub(super) fn subclass_click(&mut self, key: &str) -> bool {
        if !self.subclass {
            return false;
        }
        match key {
            "594-5087" => {
                self.subclass = false;
                self.subclass_ask = None;
            }
            "452-ok" => {
                let key = self.subclass_ask.take().and_then(|i| subclasses().get(i));
                if let Some(sub) = key {
                    self.subclass_acts.push(SubclassAct::Raise(sub.key.clone()));
                }
            }
            "452-cancel" => self.subclass_ask = None,
            "594-suit" => {
                let act = SubclassAct::Suit(!self.subclasses.suit);
                self.subclass_acts.push(act);
            }
            _ => {
                let Some(sub) = key
                    .strip_prefix("594-up ")
                    .and_then(|i| subclasses().get(i.parse::<usize>().ok()?))
                else {
                    return false;
                };
                if self.dead {
                    self.notice("subclass_dead", "");
                } else if self.subclasses.raise_cost(&sub.key).is_some() {
                    self.subclass_ask = subclasses().iter().position(|s| s.key == sub.key);
                } else if let Some(needs) = self.raise_needs(sub) {
                    self.notice(&needs, "");
                }
            }
        }
        true
    }

    /// What the window reads of the hero, kept from the last frame.
    pub(super) fn know_hero(&mut self, level: u32, dead: bool, subclasses: &Subclasses) {
        self.level = level;
        self.dead = dead;
        if self.subclasses != *subclasses {
            self.subclasses = subclasses.clone();
        }
    }
}
