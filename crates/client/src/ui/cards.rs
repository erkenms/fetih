//! The status cards in the screen's top left (`CUserAttribMgr`, `ini/StatusTips.ini`): what is
//! on the hero, each with its picture and, under the mouse, its name and how long it lasts. The
//! Lucky Time card prays.

use glam::Vec2;

use super::{Frame, Gfx, Ui};
use crate::skill::{self, Magic};

/// `StatusTips.ini` `[Place]`: 5 × 5 cells of 30 px, 5 px apart.
const AT: Vec2 = Vec2::new(30.0, 95.0);
const CELL: f32 = 30.0;
const STEP: f32 = 35.0;
const ACROSS: usize = 5;
/// How far the Lucky Time effect draws its card from where it plays.
const LUCKY_OFF: Vec2 = Vec2::new(14.0, -3.0);
/// The pictures fill 25 px of a 32 px texture.
const PICTURE: f32 = 25.0;

pub const PRAY: &str = "card pray";

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    /// Drawn by the game: its picture is an effect.
    Lucky,
    Nobility,
    /// A section of `ani/effect.ani`.
    Picture(&'static str),
    Skill(u32),
}

pub struct Card {
    pub face: Face,
    pub name: String,
    /// Milliseconds it lasts yet, if it ends.
    pub left: Option<f64>,
}

/// The cards for `st`, Lucky Time's first.
pub fn of(st: &rules::status::Status, now: f64) -> Vec<Card> {
    use Face::*;
    let named = |id: u32| data::get().skill_of(id).map_or("", |s| &s.name).to_string();
    let mut cards = vec![
        Card {
            face: Lucky,
            name: data::text("lucky_time").into(),
            left: Some(st.luck.left(now)).filter(|&left| left > 0.0),
        },
        Card {
            face: Nobility,
            name: data::text("nobility").into(),
            left: None,
        },
    ];
    let mut add = |face, name: String, until: Option<f64>| {
        if until.is_none_or(|until| now < until) {
            cards.push(Card {
                face,
                name,
                left: until.map(|until| until - now),
            });
        }
    };
    for (timed, id, face) in [
        (st.barrier, skill::AZURE_SHIELD, Picture("bodycare")),
        (st.reflect, skill::REFLECT_ID, Skill(skill::REFLECT_ID)),
        (st.stigma, skill::STIGMA, Skill(skill::STIGMA)),
        (
            st.defense_buff,
            skill::MAGIC_SHIELD,
            Skill(skill::MAGIC_SHIELD),
        ),
        (
            st.accuracy_buff,
            skill::STAR_ACCURACY,
            Skill(skill::STAR_ACCURACY),
        ),
        (
            st.defensive_stance,
            skill::DEFENSIVE_STANCE,
            Picture("reshipment"),
        ),
    ] {
        if let Some((_, until)) = timed {
            add(face, named(id), Some(until));
        }
    }
    if st.counter_kill {
        add(
            Picture("scapegoat_skill"),
            named(skill::COUNTER_KILL_ID),
            None,
        );
    }
    if let Some(id) = st.spark {
        add(Picture("meteorflash"), named(id), None);
    }
    if st.shadow {
        add(Picture("killer"), named(skill::SHADOW_SKILL), None);
    }
    for (until, face, name) in [
        (st.stunned_until, "giddy", "card_stunned"),
        (st.disarmed_until, "fears", "card_disarmed"),
        (st.slowed_until, "lowermove", "card_slowed"),
    ] {
        add(Picture(face), data::text(name).into(), Some(until));
    }
    cards
}

impl Ui {
    /// Draws `cards`, and says where the Lucky Time card's effect plays.
    pub(crate) fn show_cards(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        cards: Vec<Card>,
        woman: bool,
    ) -> Vec2 {
        let size = Vec2::splat(CELL);
        for (i, card) in cards.iter().enumerate() {
            let at = AT + STEP * Vec2::new((i % ACROSS) as f32, (i / ACROSS) as f32);
            let path = match card.face {
                Face::Lucky => None,
                Face::Nobility => self.card_pictures.get(self.nobility.card(woman)).cloned(),
                Face::Picture(section) => self.card_pictures.get(section).cloned(),
                Face::Skill(id) => self.picture(&Magic::icon(id), 0).map(str::to_owned),
            };
            if let Some(path) = path {
                let part = match card.face {
                    Face::Skill(_) => (0.0, super::SPELL_CELL),
                    _ => (0.0, PICTURE),
                };
                super::draw_part(gfx, f, &path, at, size, part);
            }
            let key = if card.face == Face::Nobility {
                "noble-open".into()
            } else if card.face == Face::Lucky {
                PRAY.into()
            } else {
                format!("card {i}")
            };
            self.hot.push((
                key,
                at,
                size,
                matches!(card.face, Face::Nobility | Face::Lucky),
            ));
        }
        self.cards = cards;
        AT + size / 2.0 - LUCKY_OFF
    }

    /// The lines of the tip of the card under the mouse.
    pub(super) fn card_tip(&self) -> Option<Vec<String>> {
        let key = self.hit(self.mouse)?.strip_prefix("card ")?;
        let card = self.cards.get(key.parse().unwrap_or(0))?;
        let mut lines = vec![card.name.clone()];
        if let Some(left) = card.left {
            let secs = (left / 1000.0).ceil() as u64;
            let clock = format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
            lines.push(data::text("card_left").replace("%s", &clock));
        }
        if card.face == Face::Lucky {
            lines.extend(data::get().skill_of(skill::BLESS).map(|s| s.about.clone()));
        }
        Some(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_has_its_picture() {
        let Some(game) = crate::test_game() else {
            return;
        };
        let on = Some((1, 1000.0));
        let st = rules::status::Status {
            barrier: Some((1, 1000.0)),
            reflect: on,
            stigma: on,
            defense_buff: on,
            accuracy_buff: on,
            defensive_stance: on,
            counter_kill: true,
            spark: Some(0),
            shadow: true,
            stunned_until: 1000.0,
            disarmed_until: 1000.0,
            slowed_until: 1000.0,
            ..Default::default()
        };
        let cards = of(&st, 0.0);
        assert_eq!(cards.len(), 14);
        for card in cards {
            let path = match card.face {
                Face::Lucky => continue,
                Face::Nobility => game
                    .ui
                    .card_pictures
                    .get(game.ui.nobility.card(false))
                    .cloned(),
                Face::Picture(section) => game.ui.card_pictures.get(section).cloned(),
                Face::Skill(id) => game.ui.picture(&Magic::icon(id), 0).map(str::to_owned),
            };
            assert!(
                path.is_some_and(|p| game.vfs.read(&p).is_some()),
                "{}",
                card.name
            );
        }
    }

    #[test]
    fn a_card_shows_while_its_status_lasts_and_lucky_time_always() {
        let mut st = rules::status::Status {
            barrier: Some((500, 2000.0)),
            stunned_until: 1000.0,
            counter_kill: true,
            ..Default::default()
        };
        let faces = |st: &_, now| of(st, now).iter().map(|c| c.face).collect::<Vec<_>>();
        assert_eq!(faces(&st, 0.0).len(), 5);
        assert_eq!(faces(&st, 1000.0).len(), 4);
        assert_eq!(of(&st, 500.0)[2].left, Some(1500.0));
        st.counter_kill = false;
        assert!(faces(&st, 2000.0) == [Face::Lucky, Face::Nobility]);
        assert_eq!(of(&st, 2000.0)[0].left, None);
        st.luck = rules::status::Luck::new(5000.0, 2000.0);
        assert_eq!(of(&st, 3000.0)[0].left, Some(4000.0));
    }
}
