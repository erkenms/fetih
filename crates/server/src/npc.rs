//! Server-side NPCs and their dialogs.

use data::{Job, MapId};
use glam::IVec2;
use net::{Arg, Cell, DialogInput, DialogOption, Down, Hero, Line, NpcDialog, NpcEdit};

/// Option ID that closes the dialog without another server step (Conquer's `NoOption`).
pub use net::CLOSE_OPTION;
/// Maximum distance in cells from which a hero can start talking to an NPC; once its window is
/// open, it stays open, and usable, as long as the NPC is in view (`world::VIEW`).
pub const TALK_REACH: i32 = 18;

const HOUR_MS: f64 = 3_600_000.0;

/// What the archer master is by night.
const ASSASSIN_LOOK: u32 = 5101;
const ASSASSIN_FACE: u16 = 35;

/// Whether the archer master is an assassin at `epoch_ms`: 21:00 to 06:00 in Istanbul (UTC+3 all
/// year).
pub fn assassin_hours(epoch_ms: f64) -> bool {
    let hour = (epoch_ms / HOUR_MS + 3.0).rem_euclid(24.0);
    !(6.0..21.0).contains(&hour)
}

/// Days since 1970 in Istanbul.
pub fn day(epoch_ms: f64) -> i64 {
    ((epoch_ms / HOUR_MS + 3.0) / 24.0).floor() as i64
}

#[derive(Default)]
pub struct DialogBuilder {
    face: Option<u16>,
    text: Vec<Line>,
    options: Vec<DialogOption>,
    input: Option<DialogInput>,
}

impl DialogBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(test)]
    pub fn face(mut self, face: u16) -> Self {
        self.face = Some(face);
        self
    }

    pub fn text(mut self, line: impl Into<Line>) -> Self {
        self.text.push(line.into());
        self
    }

    pub fn option(mut self, id: u8, text: impl Into<Line>) -> Self {
        self.options.push(DialogOption {
            id,
            text: text.into(),
        });
        self
    }

    pub fn close(self, text: impl Into<Line>) -> Self {
        self.option(CLOSE_OPTION, text)
    }

    #[cfg(test)]
    pub fn input(mut self, id: u8, max_len: u16, prompt: impl Into<Line>) -> Self {
        self.input = Some(DialogInput {
            id,
            max_len,
            prompt: prompt.into(),
        });
        self
    }

    pub fn build(self) -> NpcDialog {
        NpcDialog {
            face: self.face,
            text: self.text,
            options: self.options,
            input: self.input,
        }
    }
}

/// What an NPC handler asks the world to do in response to a hero talking or picking an option.
pub enum Reply {
    Show(NpcDialog),
    Close,
    Teleport {
        map: MapId,
        cell: Cell,
        fare: u32,
    },
    OpenShop,
    OpenBank,
    OpenFace,
    OpenBooth,
    OpenBless,
    ChangeHair(u32),
    Marriage(u8),
    /// Takes the hero on in this subclass, for its study points.
    Join(&'static data::Subclass),
    /// Makes the hero this profession, for one of `item`.
    Promote {
        to: u8,
        item: Option<u32>,
    },
}

type Handler = std::sync::Arc<dyn Fn(&Hero, u8, &str) -> Reply + Send + Sync>;

#[derive(Clone)]
pub struct Npc {
    pub id: u32,
    /// Its key in `data/npcs.toml`.
    pub key: String,
    pub name: String,
    pub look: u32,
    pub dir: u8,
    /// Shown on its dialogs.
    pub face: Option<u16>,
    /// Whether it's the archer master in his assassin form.
    pub assassin: bool,
    pub map: MapId,
    pub cell: IVec2,
    pub shop: Vec<u32>,
    pub bank: bool,
    pub beautician: bool,
    pub barber: bool,
    pub marry: bool,
    pub divorce: bool,
    pub blesses: bool,
    pub booth: Option<u32>,
    handler: Handler,
}

impl Npc {
    /// Close enough to start talking to it.
    pub fn in_reach(&self, map: MapId, cell: IVec2) -> bool {
        self.within(map, cell, TALK_REACH)
    }

    /// Close enough to keep its window open and use it.
    pub fn in_view(&self, map: MapId, cell: IVec2) -> bool {
        self.within(map, cell, crate::world::VIEW)
    }

    fn within(&self, map: MapId, cell: IVec2, reach: i32) -> bool {
        self.map == map
            && cell
                .x
                .abs_diff(self.cell.x)
                .max(cell.y.abs_diff(self.cell.y))
                <= reach as u32
    }
    pub fn new(
        id: u32,
        name: impl Into<String>,
        look: u32,
        dir: u8,
        map: MapId,
        cell: IVec2,
        handler: impl Fn(&Hero, u8, &str) -> Reply + Send + Sync + 'static,
    ) -> Self {
        Self {
            id,
            key: String::new(),
            name: name.into(),
            look,
            dir: dir % 8,
            face: None,
            assassin: false,
            map,
            cell,
            shop: Vec::new(),
            bank: false,
            beautician: false,
            barber: false,
            marry: false,
            divorce: false,
            blesses: false,
            booth: None,
            handler: std::sync::Arc::new(handler),
        }
    }

    pub fn is_archer_master(&self) -> bool {
        self.key == "archer_god"
    }

    pub fn shown_look(&self) -> u32 {
        if self.assassin {
            ASSASSIN_LOOK
        } else {
            self.look
        }
    }

    pub fn appearance(&self) -> Down {
        let known = data::get().npc(&self.key).map(|n| &n.name) == Some(&self.name);
        Down::NpcAppear {
            id: self.id,
            key: self.key.clone(),
            name: (!known).then(|| self.name.clone()),
            look: self.shown_look(),
            dir: self.dir,
            cell: self.cell.to_array(),
        }
    }

    /// What a game master may change.
    pub fn edit(&self) -> NpcEdit {
        NpcEdit {
            key: self.key.clone(),
            name: self.name.clone(),
            look: self.look,
            dir: self.dir,
            face: self.face,
            shop: !self.shop.is_empty(),
        }
    }

    pub fn talk(&self, hero: &Hero, option: u8, input: &str) -> Reply {
        if option == CLOSE_OPTION {
            return Reply::Close;
        }
        match (self.handler)(hero, option, input) {
            Reply::Show(mut dialog) => {
                dialog.face = self
                    .assassin
                    .then_some(ASSASSIN_FACE)
                    .or(self.face)
                    .or(dialog.face);
                Reply::Show(dialog)
            }
            reply => reply,
        }
    }
}

/// Every NPC in `data/npcs.toml`, numbered in its order.
pub fn from_data() -> Vec<Npc> {
    (1..)
        .zip(&data::get().npcs)
        .map(|(id, npc)| Npc {
            key: npc.key.clone(),
            face: npc.face,
            bank: matches!(npc.job, Some(Job::Bank)),
            beautician: matches!(npc.job, Some(Job::Beautician)),
            barber: matches!(npc.job, Some(Job::Barber)),
            marry: matches!(npc.job, Some(Job::Marriage { .. })),
            divorce: matches!(npc.job, Some(Job::Marriage { divorce: true })),
            blesses: matches!(npc.job, Some(Job::Blesses)),
            booth: match npc.job {
                Some(Job::Booth(n)) => Some(n),
                _ => None,
            },
            ..from(id, npc)
        })
        .collect()
}

fn from(id: u32, npc: &'static data::Npc) -> Npc {
    let (map, cell) = (npc.place.map, IVec2::from_array(npc.place.at));
    let spec = match &npc.job {
        Some(Job::Sells(items)) => {
            return Npc {
                shop: items.clone(),
                ..Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, |_, _, _| {
                    Reply::OpenShop
                })
            };
        }
        Some(Job::Bank) => {
            return Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, |_, _, _| {
                Reply::OpenBank
            });
        }
        Some(Job::Booth(_)) => {
            return Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, |_, _, _| {
                Reply::OpenBooth
            });
        }
        Some(Job::Beautician) => {
            return Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, |_, _, _| {
                Reply::OpenFace
            });
        }
        Some(Job::Blesses) => {
            return Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, |_, _, _| {
                Reply::OpenBless
            });
        }
        Some(Job::Barber) => {
            return Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, barber);
        }
        Some(Job::Marriage { .. }) => {
            return Npc::new(
                id,
                &npc.name,
                npc.look,
                npc.dir,
                map,
                cell,
                |_, option, _| Reply::Marriage(option),
            );
        }
        Some(Job::Promotes(class)) => {
            return Npc::new(
                id,
                &npc.name,
                npc.look,
                npc.dir,
                map,
                cell,
                move |hero, option, _| promote(class, hero, option),
            );
        }
        Some(Job::Teleports(spec)) => spec,
        None => {
            let sub = data::get().subclasses.iter().find(|s| s.master == npc.key);
            return Npc::new(
                id,
                &npc.name,
                npc.look,
                npc.dir,
                map,
                cell,
                move |hero, option, _| sub.map_or(Reply::Close, |sub| join(sub, hero, option)),
            );
        }
    };
    Npc::new(
        id,
        &npc.name,
        npc.look,
        npc.dir,
        map,
        cell,
        move |hero, opt, _input| {
            if opt == 0 {
                let mut dlg = DialogBuilder::new();
                for line in &spec.text {
                    dlg = dlg.text(line.as_str());
                }
                for (i, (to, _)) in spec.destinations.iter().enumerate() {
                    dlg = dlg.option((i + 1) as u8, to.as_str());
                }
                return Reply::Show(dlg.close(spec.leave.as_str()).build());
            }
            let Some((_, to)) = usize::from(opt)
                .checked_sub(1)
                .and_then(|i| spec.destinations.get(i))
            else {
                return Reply::Close;
            };
            if let Some(limit) = spec.pk_below.filter(|&limit| hero.pk_points >= limit) {
                return Reply::Show(
                    DialogBuilder::new()
                        .text(Line::new("pk_too_high").with(Arg::Number(limit)))
                        .close(Line::new("understood"))
                        .build(),
                );
            }
            if hero.silver < spec.fare {
                return Reply::Show(
                    DialogBuilder::new()
                        .text(Line::new("fare_missing").with(Arg::Number(spec.fare)))
                        .close(Line::new("understood"))
                        .build(),
                );
            }
            Reply::Teleport {
                map: to.map,
                cell: to.at,
                fare: spec.fare,
            }
        },
    )
}

/// The Twin City Barber: changes hairstyle through `CDlgTask`.
/// Hair color is changed with consumable dye items sold by the Accessories NPCs.
fn barber(hero: &Hero, option: u8, _input: &str) -> Reply {
    use rules::hero::Look;
    const PER_PAGE: usize = 6;
    const PAGE_BASE: u8 = 20;
    const STYLE_BASE: u8 = 100;

    let price = Arg::Number(Look::HAIR_PRICE);
    let current = Look::resolved_hair(hero.hair);

    match option {
        0 | PAGE_BASE..=29 => {
            let pages = Look::HAIR_STYLES.len().div_ceil(PER_PAGE);
            let page = if option == 0 {
                0
            } else {
                usize::from(option - PAGE_BASE).min(pages - 1)
            };
            let start = page * PER_PAGE;
            let end = (start + PER_PAGE).min(Look::HAIR_STYLES.len());
            let mut dlg = DialogBuilder::new().text(Line::new("barber_welcome").with(price));
            for &style in &Look::HAIR_STYLES[start..end] {
                dlg = dlg.option(
                    STYLE_BASE + style as u8,
                    Line::new("barber_style_n").with(Arg::Number(style)),
                );
            }
            if page > 0 {
                dlg = dlg.option(PAGE_BASE + (page - 1) as u8, Line::new("barber_prev"));
            }
            if page + 1 < pages {
                dlg = dlg.option(PAGE_BASE + (page + 1) as u8, Line::new("barber_next"));
            }
            Reply::Show(dlg.close(Line::new("barber_leave")).build())
        }
        STYLE_BASE..=199 => {
            let style = u32::from(option - STYLE_BASE);
            let hair = (current / 100) * 100 + style;
            if Look::valid_hair(hair) {
                Reply::ChangeHair(hair)
            } else {
                Reply::Close
            }
        }
        _ => Reply::Close,
    }
}

/// A class master's talk. An option is the profession it leads to, so one pressed twice can't
/// promote twice.
fn promote(class: &str, hero: &Hero, option: u8) -> Reply {
    let data = data::get();
    let own = data.class(hero.profession);
    let understood =
        |dialog: DialogBuilder| Reply::Show(dialog.close(Line::new("understood")).build());
    if own.key != class {
        let class = Arg::Class(class.into());
        return understood(DialogBuilder::new().text(Line::new("promote_other").with(class)));
    }
    let rank = Arg::Profession(hero.profession);
    let dialog = DialogBuilder::new().text(Line::new("promote_rank").with(rank));
    let next = rules::hero::Profession(hero.profession).promotions();
    if next.is_empty() {
        return understood(dialog.text(Line::new("promote_top")));
    }
    let asks = data.promotions.ranks[usize::from(hero.profession % 10)];
    let carried = |item| hero.bag.iter().flatten().any(|&[id, ..]| id == item);
    let low = hero.level < asks.level;
    let lacks = asks.item.filter(|&item| !carried(item));
    if !low && lacks.is_none() && next.iter().any(|p| p.id == option) {
        return Reply::Promote {
            to: option,
            item: asks.item,
        };
    }
    let mut dialog = if let [only] = next[..] {
        dialog.text(Line::new("promote_next").with(Arg::Profession(only.id)))
    } else {
        dialog.text(Line::new("promote_path"))
    };
    if low {
        dialog = dialog.text(Line::new("promote_level").with(Arg::Number(asks.level)));
    }
    if let Some(item) = lacks {
        dialog = dialog.text(Line::new("promote_item").with(Arg::Item(item)));
    }
    if low || lacks.is_some() {
        return understood(dialog);
    }
    dialog = dialog.text(Line::new("promote_ready"));
    for p in &next {
        let text = if next.len() == 1 {
            Line::new("promote_do")
        } else {
            Line::new("promote_choose").with(Arg::Profession(p.id))
        };
        dialog = dialog.option(p.id, text);
    }
    Reply::Show(dialog.close(Line::new("promote_later")).build())
}

/// A subclass master's talk.
fn join(sub: &'static data::Subclass, hero: &Hero, option: u8) -> Reply {
    let name = || Arg::Subclass(sub.key.clone());
    let understood =
        |dialog: DialogBuilder| Reply::Show(dialog.close(Line::new("understood")).build());
    if let Some(own) = hero.subclasses.get(&sub.key) {
        let line = Line::new("join_already").with(name());
        let line = line.with(Arg::Number(own.level.into()));
        let mut dialog = DialogBuilder::new().text(line);
        if own.level < data::SUBCLASS_TOP {
            dialog = dialog.text("join_raise");
        }
        return understood(dialog);
    }
    let number = |n: u64| Arg::Number(n.try_into().unwrap_or(u32::MAX));
    let (cost, has) = (sub.study_from(0).unwrap_or(0), hero.subclasses.study);
    let low = hero.level < net::Subclasses::LEVEL;
    if option == 1 && !low && has >= cost {
        return Reply::Join(sub);
    }
    let mut dialog = DialogBuilder::new()
        .text(Line::new("join_offer").with(name()))
        .text(Line::new("join_gives").with(Arg::Gift(sub.key.clone())));
    if low {
        let level = Arg::Number(net::Subclasses::LEVEL);
        return understood(dialog.text(Line::new("promote_level").with(level)));
    }
    let study = Line::new("join_study").with(number(cost));
    dialog = dialog.text(study.with(number(has)));
    if has < cost {
        return understood(dialog);
    }
    let dialog = dialog.option(1, "join_do");
    Reply::Show(dialog.close("promote_later").build())
}

/// What a subclass master says to a hero it took on.
pub fn joined(sub: &data::Subclass) -> NpcDialog {
    DialogBuilder::new()
        .text(Line::new("join_done").with(Arg::Subclass(sub.key.clone())))
        .close("understood")
        .build()
}

/// What a class master says to a hero it made `to`.
pub fn promoted(to: &data::Profession) -> NpcDialog {
    let points = Arg::Number(data::get().promotions.points);
    DialogBuilder::new()
        .text(Line::new("promote_done").with(Arg::Profession(to.id)))
        .text(Line::new("promote_points").with(points))
        .close(Line::new("understood"))
        .build()
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    #[test]
    fn a_window_opens_near_and_stays_open_in_view() {
        let home = data::get().home();
        let at = IVec2::from_array(home.at);
        let npc = Npc::new(1, "Guide", 28, 0, home.map, at, |_, _, _| Reply::Close);
        let off = |d: i32| at + IVec2::new(d, -d / 2);
        assert!(npc.in_reach(home.map, off(TALK_REACH)));
        assert!(!npc.in_reach(home.map, off(TALK_REACH + 1)));
        assert!(npc.in_view(home.map, off(TALK_REACH + 1)));
        assert!(npc.in_view(home.map, off(crate::world::VIEW)));
        assert!(!npc.in_view(home.map, off(crate::world::VIEW + 1)));
    }
}
