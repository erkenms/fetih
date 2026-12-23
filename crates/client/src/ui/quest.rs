//! The Quest button's window: the ranks of the hero's class, what the next one asks, and the
//! way to the master who gives it.

use data::Profession;
use glam::Vec2;

use super::arena::{CARD, CARD_EDGE, GOLD, SMALL, STRIPE};
use super::path::{Goal, Spot};
use super::subclass::GREY;
use super::{MSG_BODY, RED, Ui, WHITE};
use crate::gfx::{Frame, Gfx};
use crate::hero::Hero;
use crate::kit::{self, Look};

const PX: f32 = 13.0;
const TOP: f32 = 34.0;
const EDGE: f32 = 16.0;
const ROW: Vec2 = Vec2::new(408.0, 44.0);
const ICON: f32 = 32.0;
const LEVEL_X: f32 = 206.0;
const ITEM_X: f32 = 284.0;

/// The ranks of `profession`'s class, a taoist's two paths together until it takes one, and
/// which of them it holds.
fn ladder(profession: u8) -> (Vec<Vec<&'static Profession>>, usize) {
    let data = data::get();
    let held = usize::from(profession % 10);
    let mut ranks: Vec<Vec<&Profession>> = (0..=profession % 10)
        .map(|rank| match (profession / 10, rank) {
            (11.., 0 | 1) => 100 + rank,
            _ => profession - profession % 10 + rank,
        })
        .map(|id| data.profession(id).into_iter().collect())
        .collect();
    loop {
        let next: Vec<_> = ranks[ranks.len() - 1]
            .iter()
            .flat_map(|p| rules::hero::Profession(p.id).promotions())
            .collect();
        if next.is_empty() {
            return (ranks, held);
        }
        ranks.push(next);
    }
}

/// Whether the hero's master would raise its rank now.
pub(crate) fn promotion_ready(profession: u8, level: u32, carries: impl Fn(u32) -> bool) -> bool {
    let asks = data::get()
        .promotions
        .ranks
        .get(usize::from(profession % 10));
    asks.is_some_and(|asks| level >= asks.level && asks.item.is_none_or(carries))
}

impl Ui {
    pub(crate) fn carries(&self, item: u32) -> bool {
        self.inv.bag.iter().flatten().any(|s| s.id == item)
    }

    pub(super) fn quest_window(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        let Some(at) = self.at("0-quest").filter(|_| self.quest) else {
            return;
        };
        let size = self.size("0-quest");
        let title = data::text("menu_quest");
        self.titled_panel(gfx, f, "0-quest", (at, size), title, false, dpi);
        self.close_button(gfx, f, "quest-close", at + Vec2::new(size.x - 32.0, 9.0));

        let profession = hero.profession.0;
        let (ranks, held) = ladder(profession);
        let points =
            data::text("quest_points").replace("%s", &data::get().promotions.points.to_string());
        let thin = f.hairline();
        let list = at + Vec2::new(EDGE, TOP);
        kit::fill(gfx, f, list, Vec2::new(ROW.x, ROW.y * 6.0), CARD);
        for (i, rank) in ranks.iter().enumerate() {
            let row = list + Vec2::Y * ROW.y * i as f32;
            if i == held + 1 {
                kit::fill(gfx, f, row, ROW, STRIPE);
            }
            if i > 0 {
                let line = f.snap_point(row);
                kit::fill(gfx, f, line, Vec2::new(ROW.x, thin), CARD_EDGE);
            }
            let (name_color, color) = match i {
                i if i == held => (GOLD, WHITE),
                i if i <= held + 1 => (WHITE, WHITE),
                _ => (GREY, GREY),
            };
            let name: Vec<&str> = rank.iter().map(|p| p.name.as_str()).collect();
            let name = name.join(" / ");
            let px = self.font.fit(&name, LEVEL_X - 18.0, PX);
            let reached = i <= held;
            let y = if reached { 15.0 } else { 6.0 };
            self.font
                .draw(gfx, f, &name, row + Vec2::new(10.0, y), px, name_color, dpi);
            if reached {
                let tick = row + Vec2::new(ROW.x - SMALL.x / 2.0 - 10.0 - 8.0, 14.0);
                Self::art(gfx, f, "tick", tick, Vec2::splat(16.0));
                continue;
            }
            self.font
                .draw(gfx, f, &points, row + Vec2::new(10.0, 23.0), PX, GREY, dpi);
            let asks = data::get().promotions.ranks[i - 1];
            let next = i == held + 1;
            let level = data::text("path_level").replace("%s", &asks.level.to_string());
            let level_color = match next {
                true if hero.level < asks.level => RED,
                true => MSG_BODY,
                false => color,
            };
            let level_at = row + Vec2::new(LEVEL_X, 15.0);
            self.font
                .draw(gfx, f, &level, level_at, PX, level_color, dpi);
            if let Some(item) = asks.item {
                let (icon, size) = (row + Vec2::new(ITEM_X, 6.0), Vec2::splat(ICON));
                kit::fill(gfx, f, icon, size, CARD);
                self.icon_at(gfx, f, item, icon, size, ICON);
                let edge = if next && !self.carries(item) {
                    RED
                } else {
                    CARD_EDGE
                };
                kit::outline(gfx, f, icon, size, edge);
                self.hot
                    .push((format!("quest-item {item}"), icon, size, false));
            }
            if next {
                let go = row + ROW - Vec2::new(SMALL.x + 10.0, (ROW.y + SMALL.y) / 2.0);
                let word = data::text("quest_go");
                self.word_button(gfx, f, "quest-go", (go, SMALL), word, Look::Up, dpi);
            }
        }
    }

    pub(super) fn quest_item_under_mouse(&self) -> Option<u32> {
        let key = self.hit(self.mouse)?.strip_prefix("quest-item ")?;
        key.parse().ok()
    }

    /// The way to the master of the hero's class.
    pub(super) fn quest_goal(&mut self) -> Option<Goal> {
        let data = data::get();
        let class = &data.class(self.profession).key;
        let master = data
            .npcs
            .iter()
            .find(|n| matches!(&n.job, Some(data::Job::Promotes(c)) if c == class))?;
        self.quest = false;
        Some(Goal {
            map: master.place.map,
            spot: Spot::Npc(&master.key),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_class_has_its_whole_ladder() {
        let named = |id| {
            let (ranks, held) = ladder(id);
            let ids: Vec<Vec<u8>> = ranks
                .iter()
                .map(|r| r.iter().map(|p| p.id).collect())
                .collect();
            (ids, held)
        };
        let ones = |ids: [u8; 6]| ids.map(|id| vec![id]).to_vec();
        assert_eq!(named(10), (ones([10, 11, 12, 13, 14, 15]), 0));
        assert_eq!(named(75), (ones([70, 71, 72, 73, 74, 75]), 5));
        assert_eq!(named(133), (ones([100, 101, 132, 133, 134, 135]), 3));
        let (both, held) = named(100);
        assert_eq!((both.len(), held), (6, 0));
        assert_eq!(both[2], [132, 142]);
        assert_eq!(both[5], [135, 145]);
    }

    #[test]
    fn a_promotion_is_ready_with_its_level_and_item() {
        let emerald = data::get().items["emerald"];
        assert!(!promotion_ready(10, 14, |_| false));
        assert!(promotion_ready(10, 15, |_| false));
        assert!(!promotion_ready(12, 70, |_| false));
        assert!(promotion_ready(12, 70, |item| item == emerald));
        assert!(!promotion_ready(15, 140, |_| true));
    }
}
