//! The Quest button's window: what waits today, then the ranks of the hero's class,
//! what the next one asks, and the way to the master who gives it.

use data::Profession;
use glam::Vec2;

use super::arena::{CARD, CARD_EDGE, GOLD, SMALL, STRIPE};
use super::path::{Goal, Spot};
use super::subclass::GREY;
use super::{MSG_BODY, RED, Ui, WHITE};
use crate::hero::Hero;
use crate::kit::{Look, Pen};

const PX: f32 = 13.0;
const TOP: f32 = 34.0;
const EDGE: f32 = 16.0;
/// A heading's line, a thing of the day's row, and where the ranks' heading is.
const HEAD: f32 = 22.0;
const DAY: f32 = 38.0;
const DAYS: f32 = 6.0;
const RANKS: f32 = TOP + HEAD + DAY * DAYS + 8.0;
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

enum Count {
    /// It waits, once.
    Open,
    Left(u32),
    /// Nothing is left, ever.
    Done,
    /// Alone, and in a team.
    Won([u32; 2]),
}

/// What the day's lesson asks, and how many of its kills `hero` has made.
pub(super) fn lesson(hero: &Hero) -> Option<String> {
    use rules::lesson::Lesson;
    let lesson = Lesson::of(hero.lessons.day);
    let asks = data::text(&format!("lesson_{}", lesson.key()));
    (hero.lessons.left > 0).then(|| match hero.learning {
        // What a burst has made runs out by itself.
        kills if kills == 0 || lesson == Lesson::Burst => asks.to_owned(),
        kills => format!("{asks} ({kills} / {})", lesson.kills()),
    })
}

/// The monster of `jar`, and where it lives.
fn prey(jar: net::Jar) -> Option<(data::MapId, &'static data::Monster)> {
    let kinds = data::get().hunts();
    kinds.into_iter().find(|(_, m)| m.level == jar.prey)
}

/// Whose souls are in `jar`, and how many of how many.
pub(super) fn jar(jar: net::Jar) -> Option<String> {
    let (_, kind) = prey(jar)?;
    Some(format!("{}: {} / {}", kind.name, jar.souls, jar.holds))
}

impl Ui {
    pub(crate) fn carries(&self, item: u32) -> bool {
        self.inv.bag.iter().flatten().any(|s| s.id == item)
    }

    pub(super) fn quest_window(&mut self, pen: &mut Pen, hero: &Hero) {
        let Some(at) = self.at("0-quest").filter(|_| self.quest) else {
            return;
        };
        let size = self.size("0-quest");
        let title = data::text("quest_window");
        self.titled_panel(pen, "0-quest", (at, size), title, false);
        self.close_button(pen, "quest-close", at + Vec2::new(size.x - 32.0, 9.0));

        let profession = hero.profession.0;
        let (ranks, held) = ladder(profession);
        let points =
            data::text("quest_points").replace("%s", &data::get().promotions.points.to_string());
        let thin = pen.f.hairline();
        self.day_rows(pen, hero, at + Vec2::new(EDGE, TOP));
        let head = at + Vec2::new(EDGE, RANKS);
        pen.text(&self.font, data::text("quest_title"), head, PX, GOLD);
        let list = head + Vec2::Y * HEAD;
        pen.fill(list, Vec2::new(ROW.x, ROW.y * 6.0), CARD);
        for (i, rank) in ranks.iter().enumerate() {
            let row = list + Vec2::Y * ROW.y * i as f32;
            if i == held + 1 {
                pen.fill(row, ROW, STRIPE);
            }
            if i > 0 {
                let line = pen.f.snap_point(row);
                pen.fill(line, Vec2::new(ROW.x, thin), CARD_EDGE);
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
            pen.text(&self.font, &name, row + Vec2::new(10.0, y), px, name_color);
            if reached {
                let tick = row + Vec2::new(ROW.x - SMALL.x / 2.0 - 10.0 - 8.0, 14.0);
                Self::art(pen, "tick", tick, Vec2::splat(16.0));
                continue;
            }
            pen.text(&self.font, &points, row + Vec2::new(10.0, 23.0), PX, GREY);
            let asks = data::get().promotions.ranks[i - 1];
            let next = i == held + 1;
            let level = data::text("path_level").replace("%s", &asks.level.to_string());
            let level_color = match next {
                true if hero.level < asks.level => RED,
                true => MSG_BODY,
                false => color,
            };
            let level_at = row + Vec2::new(LEVEL_X, 15.0);
            pen.text(&self.font, &level, level_at, PX, level_color);
            if let Some(item) = asks.item {
                let (icon, size) = (row + Vec2::new(ITEM_X, 6.0), Vec2::splat(ICON));
                pen.fill(icon, size, CARD);
                self.icon_at(pen, item, icon, size, ICON);
                let edge = if next && !self.carries(item) {
                    RED
                } else {
                    CARD_EDGE
                };
                pen.outline(icon, size, edge);
                self.touch(format!("quest-item {item}"), icon, size, false);
            }
            if next {
                let go = row + ROW - Vec2::new(SMALL.x + 10.0, (ROW.y + SMALL.y) / 2.0);
                let word = data::text("quest_go");
                if promotion_ready(profession, hero.level, |item| self.carries(item)) {
                    self.word_button(pen, "quest-go", (go, SMALL), word, Look::Up);
                } else {
                    self.pill.draw_in(pen, (go, SMALL), word, Look::Off);
                }
            }
        }
    }

    /// What waits today, and the way to each.
    fn day_rows(&mut self, pen: &mut Pen, hero: &Hero, at: Vec2) {
        use rules::{arena, tower};
        pen.text(&self.font, data::text("quest_today"), at, PX, GOLD);
        let list = at + Vec2::Y * HEAD;
        let size = Vec2::new(ROW.x, DAY);
        pen.fill(list, Vec2::new(ROW.x, DAY * DAYS), CARD);
        let thin = pen.f.hairline();
        let souls = jar(self.jar).unwrap_or_default();
        let built = data::get().tower.len() as u32;
        let floor = super::floor_name((hero.tower.won + 1).min(built));
        let floors = built.saturating_sub(hero.tower.won);
        let keeper = self.keeper();
        let first = keeper.map(|npc| data::text("errand_waits").replace("%s", &npc.name));
        let jars = match keeper.is_some() || self.day_jar || self.jar.prey > 0 {
            true => Count::Open,
            false => Count::Done,
        };
        let climbs = match floors {
            0 => Count::Done,
            _ => Count::Left(hero.tower.left.min(floors)),
        };
        let thieves = Count::Left(self.thieves);
        let lessons = Count::Left(hero.lessons.left);
        let lesson = lesson(hero).unwrap_or_default();
        let wins = Count::Won(self.arena_wins);
        for (i, (thing, about, count, level)) in [
            ("hunt", souls.as_str(), jars, 0),
            ("tower", &floor, climbs, tower::FROM_LEVEL),
            ("thieves", "", thieves, 0),
            ("lesson", &lesson, lessons, rules::lesson::FROM_LEVEL),
            ("arena", "", wins, arena::LEVEL),
        ]
        .into_iter()
        .enumerate()
        {
            let row = list + Vec2::Y * DAY * i as f32;
            if i > 0 {
                pen.fill(pen.f.snap_point(row), Vec2::new(ROW.x, thin), CARD_EDGE);
            }
            let open = hero.level >= level;
            let y = if about.is_empty() || !open { 12.0 } else { 3.0 };
            let color = if open { WHITE } else { GREY };
            let word = data::text(&format!("quest_{thing}"));
            let word = first.as_deref().filter(|_| i == 0).unwrap_or(word);
            pen.text(&self.font, word, row + Vec2::new(10.0, y), PX, color);
            let middle = row + Vec2::new(LEVEL_X, 12.0);
            if !open {
                let level = data::text("path_level").replace("%s", &level.to_string());
                pen.text(&self.font, &level, middle, PX, GREY);
                continue;
            }
            let px = self.font.fit(about, LEVEL_X - 18.0, PX);
            pen.text(&self.font, about, row + Vec2::new(10.0, 19.0), px, GREY);
            let (count, y, over) = match count {
                Count::Open => (String::new(), 0.0, false),
                Count::Done => (String::new(), 0.0, true),
                Count::Left(now) => (now.to_string(), 12.0, now == 0),
                Count::Won(wins) => {
                    let most = arena::HONOR_WINS;
                    let [alone, team] = wins.map(|wins| format!("{} / {most}", wins.min(most)));
                    let line = format!("{}: {team}", data::text("arena_team"));
                    pen.text(&self.font, &line, row + Vec2::new(LEVEL_X, 19.0), PX, GREY);
                    let line = format!("{}: {alone}", data::text("arena_solo"));
                    (line, 3.0, wins.iter().all(|&wins| wins >= most))
                }
            };
            let count_at = row + Vec2::new(LEVEL_X, y);
            pen.text(&self.font, &count, count_at, PX, MSG_BODY);
            if over {
                let tick = row + Vec2::new(ROW.x - SMALL.x / 2.0 - 10.0 - 8.0, 11.0);
                Self::art(pen, "tick", tick, Vec2::splat(16.0));
            } else if thing != "thieves" || !self.among_thieves() {
                let go = row + size - Vec2::new(SMALL.x + 10.0, (DAY + SMALL.y) / 2.0);
                let key = format!("quest-{thing}");
                self.word_button(pen, &key, (go, SMALL), data::text("quest_go"), Look::Up);
            }
        }
    }

    /// Who waits for the hero on its first errands.
    fn keeper(&self) -> Option<&'static data::Npc> {
        rules::errand::at(self.errand)?.keeper(self.profession)
    }

    /// Whether the hero is in a cave where a thief hides from it.
    fn among_thieves(&self) -> bool {
        let data = data::get();
        let thief = |key: &str| data.monsters.get(key).is_some_and(|m| m.thief);
        (data.spawns.iter()).any(|s| Some(s.map) == self.path.here() && thief(&s.monster))
    }

    /// The way to a thing of the day.
    pub(super) fn day_goal(&mut self, key: &str) -> Option<Goal> {
        let to = |job: fn(&data::Job) -> bool| {
            let npc = (data::get().npcs.iter()).find(|n| n.job.as_ref().is_some_and(job))?;
            Some((npc.place.map, Spot::Npc(&npc.key)))
        };
        let (map, spot) = match key {
            "quest-hunt" if self.jar.prey == 0 || self.jar.full() => {
                if let Some(npc) = self.keeper() {
                    self.quest = false;
                    return Some(Goal {
                        map: npc.place.map,
                        spot: Spot::Npc(&npc.key),
                    });
                }
                let captains = data::get().npcs.iter();
                let mut captains: Vec<_> = captains
                    .filter(|n| matches!(n.job, Some(data::Job::Jars)))
                    .collect();
                captains.sort_by_key(|n| Some(n.place.map) != self.path.here());
                (captains.first()).map(|n| (n.place.map, Spot::Npc(&n.key)))
            }
            "quest-hunt" => prey(self.jar).map(|(map, m)| (map, Spot::Ground(&m.key))),
            "quest-lesson" => {
                let kinds = data::get().hunts();
                let near = kinds.iter().rev().find(|(_, m)| m.level <= self.level);
                near.map(|(map, m)| (*map, Spot::Ground(&m.key)))
            }
            "quest-tower" => to(|j| matches!(j, data::Job::Tower)),
            _ => to(|j| matches!(j, data::Job::Saddles)),
        }?;
        self.quest = false;
        Some(Goal { map, spot })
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
