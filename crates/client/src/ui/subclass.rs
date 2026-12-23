//! `CDlgSubProfession` (window 594), laid out anew: every subclass on one page, four to a row.

use glam::Vec2;
use net::{SubclassAct, Subclasses};

use super::arena::{CARD_EDGE, GOLD, SMALL};
use super::path::{Goal, Spot};
use super::{LINE, MSG_BODY, Ui, WHITE};
use crate::gfx::{Frame, Gfx};
use crate::kit::{self, Look};

const PX: f32 = 13.0;
/// The card panel, inside the window's edge.
const PANEL: (Vec2, Vec2) = (Vec2::new(16.0, 34.0), Vec2::new(635.0, 299.0));
const SIZE: Vec2 = Vec2::new(667.0, 372.0);
const SLOT_EDGE: f32 = 2.0;
const PICTURE: f32 = 49.0;
const COLUMNS: usize = 4;
const CARD: Vec2 = Vec2::new(158.0, 149.0);
const MARGIN: f32 = 8.0;
const TEXT_X: f32 = MARGIN + PICTURE + 2.0 * SLOT_EDGE + 8.0;
pub(super) const GREY: [f32; 4] = [0.55, 0.55, 0.55, 1.0];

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
        if self.level < Subclasses::LEVEL {
            let body = line("subclass_too_low", &[&Subclasses::LEVEL.to_string()]);
            self.refuse(body.as_str());
            return;
        }
        self.subclass = !self.subclass;
    }

    fn card_at(&self, i: usize) -> Option<Vec2> {
        let (col, row) = ((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        Some(self.at("0-594")? + PANEL.0 + Vec2::new(col, row) * (CARD + 1.0))
    }

    /// Part `src` of `path` (in its texels) stretched over `size`.
    pub(super) fn part(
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

    pub(super) fn subclass_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if !self.subclass {
            return;
        }
        let Some(at) = self.at("0-594") else { return };
        self.controls.get_mut("0-594").unwrap().size = SIZE;
        let title = data::text("subclass_title");
        self.titled_panel(gfx, f, "0-594", (at, SIZE), title, false, dpi);
        let study = format!(
            "{} {}",
            data::text("subclass_study"),
            data::number(self.subclasses.study)
        );
        let badge = at + Vec2::new(PANEL.0.x + 2.0, SIZE.y - 36.0);
        Self::art(gfx, f, "study", badge, Vec2::splat(24.0));
        let study_at = badge + Vec2::new(30.0, 5.0);
        self.font.draw(gfx, f, &study, study_at, PX, MSG_BODY, dpi);
        let thin = f.hairline();
        for col in 1..COLUMNS {
            let x = PANEL.0.x + col as f32 * (CARD.x + 1.0) - 1.0;
            let line = f.snap_point(at + Vec2::new(x, PANEL.0.y));
            kit::fill(gfx, f, line, Vec2::new(thin, PANEL.1.y), CARD_EDGE);
        }
        let across = f.snap_point(at + PANEL.0 + Vec2::new(0.0, CARD.y));
        kit::fill(gfx, f, across, Vec2::new(PANEL.1.x, thin), CARD_EDGE);
        self.close_button(gfx, f, "594-5087", at + Vec2::new(SIZE.x - 32.0, 9.0));

        for (i, sub) in subclasses().iter().enumerate() {
            let card = self.card_at(i).unwrap_or_default();
            let joined = self.subclasses.get(&sub.key).cloned();
            let tint = if joined.is_some() { WHITE } else { GREY };
            let path = format!("art/subclass_{}.png", sub.key);
            if gfx.texture_size(&path).is_some() {
                let to = card + MARGIN + SLOT_EDGE;
                f.quad(&path, to, Vec2::splat(PICTURE), [0.0, 0.0, 1.0, 1.0], tint);
            }
            let text = card + Vec2::new(TEXT_X, MARGIN + 2.0);
            let effect_at = card + Vec2::new(MARGIN, 2.0 * MARGIN + PICTURE + 2.0 * SLOT_EDGE);
            let px = self.font.fit(&sub.name, CARD.x - TEXT_X - MARGIN, PX);
            let color = if joined.is_some() { MSG_BODY } else { GREY };
            self.font.draw(gfx, f, &sub.name, text, px, color, dpi);
            let level = joined.as_ref().map_or(1, |j| j.level);
            let corner = card + CARD - Vec2::splat(MARGIN);
            let area = corner - effect_at - Vec2::Y * (SMALL.y + 2.0);
            self.wrapped(gfx, f, &sub.about_at(level), effect_at, area, tint, dpi);
            let Some(j) = joined else {
                let (key, at) = (format!("594-join {i}"), corner - SMALL);
                let word = data::text("subclass_join");
                self.word_button(gfx, f, &key, (at, SMALL), word, Look::Up, dpi);
                continue;
            };
            let level = line("subclass_lev", &[&j.level.to_string()]);
            let level_at = text + Vec2::new(0.0, LINE + 2.0);
            self.font.draw(gfx, f, &level, level_at, PX, WHITE, dpi);
            if j.level >= data::SUBCLASS_TOP {
                let word = data::text("subclass_top");
                let word_at = corner - Vec2::new(self.font.width(word, PX), PX + 2.0);
                self.font.draw(gfx, f, word, word_at, PX, GOLD, dpi);
            } else {
                let (key, at) = (format!("594-up {i}"), corner - SMALL);
                let word = data::text("subclass_raise");
                self.word_button(gfx, f, &key, (at, SMALL), word, Look::Up, dpi);
            }
        }

        self.raise_ask(gfx, f, dpi);
    }

    /// `msgbox.ini`'s `Default452` box, centred on the window, asking to spend the points.
    fn raise_ask(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some(sub) = self.subclass_ask.and_then(|i| subclasses().get(i)) else {
            return;
        };
        let Some(cost) = self.raise_cost(sub) else {
            return;
        };
        let ask = line(
            "subclass_raise_ask",
            &[&data::number(self.subclasses.study), &data::number(cost)],
        );
        self.confirm(gfx, f, dpi, "0-594", &ask, ["452-ok", "452-cancel"]);
    }

    /// The study points `sub`'s next level takes; none at the top.
    fn raise_cost(&self, sub: &data::Subclass) -> Option<u64> {
        sub.study_from(self.subclasses.get(&sub.key)?.level)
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
            &[&(level + 1).to_string(), &data::number(cost)],
        ))
    }

    /// The way to the master of the subclass whose Join was clicked.
    pub(super) fn subclass_join(&mut self, key: &str) -> Option<Goal> {
        let i: usize = key.strip_prefix("594-join ")?.parse().ok()?;
        let master = data::get().npc(&subclasses().get(i)?.master)?;
        self.subclass = false;
        Some(Goal {
            map: master.place.map,
            spot: Spot::Npc(&master.key),
        })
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
            _ => {
                let Some(sub) = key
                    .strip_prefix("594-up ")
                    .and_then(|i| subclasses().get(i.parse::<usize>().ok()?))
                else {
                    return false;
                };
                if self.dead {
                    self.refuse("subclass_dead");
                } else if self.subclasses.raise_cost(&sub.key).is_some() {
                    self.subclass_ask = subclasses().iter().position(|s| s.key == sub.key);
                } else if let Some(needs) = self.raise_needs(sub) {
                    self.refuse(needs.as_str());
                }
            }
        }
        true
    }

    /// What the window reads of the hero, kept from the last frame.
    pub(super) fn know_hero(&mut self, level: u32, dead: bool, subclasses: &Subclasses) {
        self.level = level;
        self.set_dead(dead);
        if self.subclasses != *subclasses {
            self.subclasses = subclasses.clone();
        }
    }
}
