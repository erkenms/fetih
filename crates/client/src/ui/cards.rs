//! The status cards in the screen's top left (`CUserAttribMgr`, `ini/StatusTips.ini`), each with
//! its picture and, under the mouse, its name and how long it lasts: a row of the hero's own,
//! where the Lucky Time card prays, and under it a row of the skills and ailments on it.

use glam::Vec2;

use super::{Ui, index};
use crate::gfx::{Blend, Vertex, WHOLE, corners};
use crate::kit::Pen;
use crate::skill;

/// `StatusTips.ini` `[Place]`: cells of 30 px, 5 px apart.
const AT: Vec2 = Vec2::new(30.0, 95.0);
const CELL: f32 = 30.0;
/// Drawn slightly smaller than `CELL` so it visually matches the framed cards' height.
const LUCKY: f32 = 28.0;
const STEP: f32 = 35.0;
/// The time left, over the picture's foot.
const LEFT_PX: f32 = 12.0;
/// How wide the shine on the Lucky Time card's edge is.
const EDGE: f32 = 1.8;
/// The pictures fill 24 px of a 32 px texture.
const PICTURE: f32 = 24.0;

/// The Lucky Time effect (`Lucky` in `ini/3deffect.ini`): a moon, a knot that turns over about its
/// diagonal, and a shine that runs around the edge. Each picture fills the cell.
const MOON: &str = "c3/effect/lucky/1.dds";
const KNOT: &str = "c3/effect/lucky/2.dds";
const SHINE: &str = "c3/effect/lucky/3.dds";
/// Its frames last 33 ms: the knot turns for 80 of its 101.
const FRAME_MS: f64 = 33.0;
const TURN: f64 = 80.0;
const LOOP: f64 = 101.0;

const FLOWERS: &str = "data/interface/flower/girlflower2.dds";
const GIFTS: &str = "data/interface/ManGiftArrange/PresentIco.dds";

pub const PRAY: &str = "card pray";

#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Lucky,
    Nobility,
    Flowers,
    Gifts,
    /// Today's free flower or kiss: whether it's yet to be sent.
    Free(bool),
    /// A section of `ani/effect.ani`.
    Picture(&'static str),
    Skill(u32),
    /// What the passive tree gives, and whether it can work now.
    Gift(data::Gift, bool),
}

impl Face {
    /// Whether it's a skill's or an ailment's, for the second row.
    fn effect(self) -> bool {
        matches!(self, Self::Picture(_) | Self::Skill(_) | Self::Gift(..))
    }

    /// Whether it does its hero harm.
    fn ill(self) -> bool {
        match self {
            Self::Picture(section) => section != "bodycare",
            Self::Skill(id) => matches!(
                id,
                skill::TOXIC_FOG | skill::POISON_STAR | skill::GAPING_WOUNDS | skill::CHALLENGE
            ),
            _ => false,
        }
    }

    /// What a click on it does.
    fn button(self) -> Option<&'static str> {
        match self {
            Self::Lucky => Some(PRAY),
            Self::Nobility => Some("noble-open"),
            Self::Flowers => Some("gift-flowers"),
            Self::Gifts => Some("gift-gifts"),
            Self::Free(true) => Some("gift-free"),
            Self::Free(false) | Self::Picture(_) | Self::Skill(_) | Self::Gift(..) => None,
        }
    }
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
        Card {
            face: Flowers,
            name: data::text("flowers_ranking").into(),
            left: None,
        },
        Card {
            face: Gifts,
            name: data::text("gifts_ranking").into(),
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
    if let Some((_, until)) = st.barrier {
        let name = named(skill::AZURE_SHIELD);
        add(Picture("bodycare"), name, Some(until));
    }
    // `ult` first: a cast shows before the server's word of it.
    let ult = (st.ult.filter(|ult| ult.id != skill::OBLIVION_ID)).map(|ult| (ult.id, ult.until));
    let older = st.lasting.iter().copied();
    let older =
        older.filter(|&(id, _)| id != skill::OBLIVION_ID && ult.is_none_or(|(ult, _)| ult != id));
    let block = st
        .shield_block
        .map(|(_, until)| (skill::SHIELD_BLOCK_ID, until));
    let hides = (skill::INVISIBILITY, st.invisible_until);
    let buffs = st
        .buffs
        .iter()
        .copied()
        .filter(|buff| {
            !matches!(
                buff.0,
                skill::BLOOD_DEBT | skill::OBLIVION_ID | skill::GAPING_WOUNDS | skill::DASH_ID
            )
        })
        .map(|(id, _, until)| (id, until));
    let all = ult.into_iter().chain(older).chain(block).chain([hides]);
    for (id, until) in all.chain(buffs) {
        if now < until {
            add(Skill(id), named(id), Some(until));
        }
    }
    for &(id, lost, until) in &st.buffs {
        if !matches!(id, skill::BLOOD_DEBT | skill::OBLIVION_ID) || now >= until {
            continue;
        }
        let words = match id {
            skill::OBLIVION_ID => "card_struck",
            _ => "card_debt",
        };
        let lost = data::text(words).replace("%s", &data::number(lost));
        add(Skill(id), format!("{}: {lost}", named(id)), Some(until));
    }
    if let Some((.., until)) = st.dared
        && now < until
    {
        let name = data::text("card_challenged").into();
        add(Skill(skill::CHALLENGE), name, Some(until));
    }
    let poisoned = st.poison.map_or(0.0, |p| p.until());
    for (until, face, name) in [
        (poisoned, Skill(skill::TOXIC_FOG), "card_poisoned"),
        (
            st.no_potion_until,
            Skill(skill::POISON_STAR),
            "card_no_potions",
        ),
        (
            st.bleeding_until,
            Skill(skill::GAPING_WOUNDS),
            "card_bleeding",
        ),
        (st.protected_until, Picture("bodycare"), "card_protected"),
        (st.stunned_until, Picture("giddy"), "card_stunned"),
        (st.disarmed_until, Picture("fears"), "card_disarmed"),
        (st.slowed_until, Picture("lowermove"), "card_slowed"),
    ] {
        if now < until {
            add(face, data::text(name).into(), Some(until));
        }
    }
    let broken = |n: u32| data::percent(n * rules::edge::BREAK);
    for ((times, until), picture, word) in [
        (st.sundered, "explosionproof", "card_sundered"),
        (st.unwarded, "magicpenetra", "card_unwarded"),
    ] {
        if now < until {
            let name = data::text(word).replace("%s", &broken(times));
            add(Picture(picture), name, Some(until));
        }
    }
    if now < st.wounded.1 {
        let wounded = data::text("card_wounded").into();
        add(Picture("maximumlife"), wounded, Some(st.wounded.1));
    }
    let shackle = skill::SOUL_SHACKLE;
    if now < st.shackled_until {
        add(Skill(shackle), named(shackle), Some(st.shackled_until));
    }
    cards
}

/// The cards for the tree's Mana Shield and Last Breath, of a hero with so much mana.
pub fn gifts(
    st: &rules::status::Status,
    gifts: &rules::tree::Gifts,
    mp: u32,
    now: f64,
) -> Vec<Card> {
    let back = st.cooldown(skill::LAST_BREATH);
    let shown = [
        (data::Gift::ManaShield, mp > 0, None),
        (
            data::Gift::LastBreath,
            now >= back,
            (now < back).then(|| back - now),
        ),
    ];
    let shown = shown.into_iter().filter(|&(gift, ..)| gifts[gift] > 0);
    let shown = shown.map(|(gift, ready, left)| Card {
        face: Face::Gift(gift, ready),
        name: match (gift, ready) {
            (data::Gift::ManaShield, _) => data::text("card_mana_shield"),
            (_, true) => data::text("card_last_breath"),
            _ => data::text("card_last_breath_spent"),
        }
        .into(),
        left,
    });
    shown.collect()
}

/// What a card says of the time left.
fn short(left: f64) -> String {
    let secs = (left / 1000.0).ceil() as u64;
    if secs < 100 {
        secs.to_string()
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

impl Ui {
    pub(crate) fn show_cards(&mut self, pen: &mut Pen, cards: Vec<Card>, woman: bool, now: f64) {
        let size = Vec2::splat(CELL);
        let mut across = [0.0, 0.0];
        for (i, card) in cards.iter().enumerate() {
            let row = usize::from(card.face.effect());
            let at = AT + STEP * Vec2::new(across[row], row as f32);
            across[row] += 1.0;
            let path = match card.face {
                Face::Lucky => Some(MOON.into()),
                Face::Flowers => Some(FLOWERS.into()),
                Face::Gifts => Some(GIFTS.into()),
                Face::Free(_) if woman => self.effect_picture("flykiss"),
                Face::Free(ready) => Some(Self::free_flower_picture(ready)),
                Face::Nobility => self.effect_picture(self.nobility.card(woman)),
                Face::Picture(section) => self.effect_picture(section),
                Face::Skill(id) => self.spell_picture(id).map(str::to_owned),
                Face::Gift(gift, _) => Some(super::tree::ball(gift)),
            };
            let (draw_at, draw_size) = if card.face == Face::Lucky {
                (at + Vec2::splat((CELL - LUCKY) / 2.0), Vec2::splat(LUCKY))
            } else {
                (at, size)
            };
            let part = match card.face {
                Face::Skill(_) => (0.0, super::SPELL_CELL),
                // The moon has a clear rim.
                Face::Lucky => (0.5, 31.5),
                _ => (0.0, PICTURE),
            };
            pen.shadow(|pen| match &path {
                _ if card.face.effect() => pen.fill(at - 1.0, size + 2.0, super::WHITE),
                Some(path) => _ = super::draw_part(pen, path, draw_at, draw_size, part),
                None => {}
            });
            if let (Some(path), Face::Gift(_, ready)) = (&path, card.face) {
                if pen.gfx.texture_size(path).is_some() {
                    let shade = if ready { 1.0 } else { 0.35 };
                    let color = [shade, shade, shade, 1.0];
                    pen.f.quad(path, at, size, [0.0, 0.0, 1.0, 1.0], color);
                }
            } else if let Some(path) = path {
                super::draw_part(pen, &path, draw_at, draw_size, part);
            }
            if card.face == Face::Lucky {
                self.lucky(pen, draw_at, card.left.is_some(), now);
            }
            if card.face.effect() {
                let edge = if card.face.ill() {
                    super::WORSE
                } else {
                    super::BETTER
                };
                pen.outline(at - 1.0, size + 2.0, edge);
                if let Some(left) = card.left {
                    let word = short(left);
                    let x = (CELL - self.title.width(&word, LEFT_PX)) / 2.0;
                    let word_at = (at + Vec2::new(x, CELL - LEFT_PX - 1.0)).round();
                    pen.edged(
                        &self.title,
                        &word,
                        word_at,
                        LEFT_PX,
                        super::kit::CREAM,
                        true,
                    );
                }
            }
            let key = card.face.button();
            let button = key.is_some();
            let key = key.map_or_else(|| format!("card {i}"), str::to_owned);
            self.touch(key, at, size, button);
        }
        self.cards = cards;
    }

    /// The Lucky Time card's knot and shine, which move while it lasts and then end their turn.
    fn lucky(&mut self, pen: &mut Pen, at: Vec2, lasts: bool, now: f64) {
        let frame = now / FRAME_MS;
        if lasts {
            self.lucky_rest = (frame / LOOP).ceil() * LOOP * FRAME_MS;
        }
        let moves = now < self.lucky_rest;
        let size = Vec2::splat(LUCKY);
        let cell = corners(at, size);
        if pen.gfx.texture_size(KNOT).is_some() {
            let turn = if moves { frame % LOOP / TURN } else { 0.0 };
            let half = size / 2.0 * (turn.min(1.0) * std::f64::consts::TAU).cos() as f32;
            let center = at + size / 2.0;
            let points = [center - half, cell[1], center + half, cell[3]];
            // Its outline, without which the moon hides it.
            for off in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
                let points = points.map(|p| p + off);
                pen.f
                    .quad_points(KNOT, points, WHOLE, [0.35, 0.0, 0.0, 0.4]);
            }
            pen.f.quad_points(KNOT, points, WHOLE, super::WHITE);
        }
        if moves && pen.gfx.texture_size(SHINE).is_some() {
            let inner = corners(at + EDGE, size - 2.0 * EDGE);
            let pts = [
                cell[0], cell[1], cell[2], cell[3], inner[0], inner[1], inner[2], inner[3],
            ];
            let scroll = (0.007 * frame % 1.0) as f32;
            let verts = pts.map(|p| {
                let uv = Vec2::new(0.21, 0.09) + 0.11 * (p - at) / LUCKY;
                Vertex {
                    pos: p.extend(0.0).into(),
                    uv: [uv.x - scroll, uv.y],
                    // `D3DBLEND_SRCALPHA` and `D3DBLEND_ONE`.
                    color: [5.0, 2.0, 1.0, 1.0],
                }
            });
            const EDGES: [u32; 24] = [
                0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
            ];
            pen.f.effect(SHINE, Blend::Raw, false, None, &verts, &EDGES);
        }
    }

    /// The lines of the tip of the card under the mouse.
    pub(super) fn card_tip(&self) -> Option<Vec<String>> {
        let key = self.hit(self.mouse)?;
        let card = match index::<usize>(key, "card ") {
            Some(i) => self.cards.get(i)?,
            None => self.cards.iter().find(|c| c.face.button() == Some(key))?,
        };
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
            lasting: vec![(skill::FLY, 1000.0), (skill::SUPERMAN, 900.0)],
            shield_block: on,
            invisible_until: 1000.0,
            poison: Some(rules::status::Poison {
                share: 2,
                every: 500.0,
                next: 500.0,
                left: 2,
            }),
            bleeding_until: 1000.0,
            no_potion_until: 1000.0,
            ult: Some(rules::status::Ult {
                id: skill::SUPERMAN,
                start: 0.0,
                until: 1000.0,
            }),
            stunned_until: 1000.0,
            disarmed_until: 1000.0,
            slowed_until: 1000.0,
            ..Default::default()
        };
        let cards = of(&st, 0.0);
        assert_eq!(cards.len(), 18);
        for card in cards {
            assert!(card.left.is_none_or(|left| left == 1000.0), "{}", card.name);
            let path = match card.face {
                Face::Lucky | Face::Free(_) => continue,
                Face::Flowers => Some(FLOWERS.into()),
                Face::Gifts => Some(GIFTS.into()),
                Face::Nobility => game.ui.effect_picture(game.ui.nobility.card(false)),
                Face::Picture(section) => game.ui.effect_picture(section),
                Face::Skill(id) => game.ui.spell_picture(id).map(str::to_owned),
                Face::Gift(gift, _) => Some(super::super::tree::ball(gift)),
            };
            assert!(path.is_some_and(|p| game.vfs.exists(&p)), "{}", card.name);
        }
    }

    #[test]
    fn effects_keep_to_the_second_row() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (mut gfx, _) = crate::offscreen(&game.vfs).unwrap();
        let mut frame = crate::gfx::Frame::default();
        let st = rules::status::Status {
            stunned_until: 1000.0,
            slowed_until: 1000.0,
            ..Default::default()
        };
        for own in [0, 4, 9] {
            let mut cards = of(&st, 0.0);
            let effects = cards.split_off(4);
            cards.resize_with(own, || Card {
                face: Face::Free(true),
                name: String::new(),
                left: None,
            });
            cards.extend(effects);
            game.ui.hot.clear();
            let pen = &mut Pen::new(&mut gfx, &mut frame, 1.0);
            game.ui.show_cards(pen, cards, false, 0.0);
            let at: Vec<Vec2> = game.ui.hot.iter().map(|hot| hot.1).collect();
            let row = |n: usize, y: f32| (0..n).map(move |i| AT + STEP * Vec2::new(i as f32, y));
            assert_eq!(at, row(own, 0.0).chain(row(2, 1.0)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn a_card_shows_while_its_status_lasts_and_lucky_time_always() {
        let mut st = rules::status::Status {
            barrier: Some((500, 2000.0)),
            stunned_until: 1000.0,
            ..Default::default()
        };
        let faces = |st: &_, now| of(st, now).iter().map(|c| c.face).collect::<Vec<_>>();
        assert_eq!(faces(&st, 0.0).len(), 6);
        assert_eq!(faces(&st, 1000.0).len(), 5);
        assert_eq!(of(&st, 500.0)[4].left, Some(1500.0));
        assert!(faces(&st, 2000.0) == [Face::Lucky, Face::Nobility, Face::Flowers, Face::Gifts]);
        assert_eq!(of(&st, 2000.0)[0].left, None);
        st.luck = rules::status::Luck::new(5000.0, 2000.0);
        assert_eq!(of(&st, 3000.0)[0].left, Some(4000.0));
    }
}
