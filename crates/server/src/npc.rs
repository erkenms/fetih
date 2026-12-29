//! Server-side NPCs and their dialogs.

use std::sync::Arc;

use data::{Job, MapId};
use glam::IVec2;
use net::{Arg, Cell, DialogOption, Down, Hero, Line, NpcDialog, NpcEdit};
use rules::gear::{Inventory, Stack};
use rules::lesson::Lesson;

/// Option ID that closes the dialog without another server step (Conquer's `NoOption`).
pub use net::CLOSE_OPTION;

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
    text: Vec<Line>,
    options: Vec<DialogOption>,
}

impl DialogBuilder {
    pub fn new() -> Self {
        Self::default()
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

    pub fn build(self) -> NpcDialog {
        NpcDialog {
            face: None,
            text: self.text,
            options: self.options,
            input: None,
        }
    }

    /// Nothing to choose, only to hear.
    fn understood(self) -> NpcDialog {
        self.close("understood").build()
    }
}

/// An NPC that says `line` and no more.
pub fn told(line: impl Into<Line>) -> NpcDialog {
    DialogBuilder::new().text(line).understood()
}

pub fn told_all(lines: Vec<Line>) -> NpcDialog {
    let dialog = lines
        .into_iter()
        .fold(DialogBuilder::new(), DialogBuilder::text);
    dialog.understood()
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
    OpenBreed,
    ChangeHair(u32),
    Marriage(u8),
    /// Takes the hero on in this subclass, for its study points.
    Join(&'static data::Subclass),
    Saddles(u8),
    Horses(u8),
    /// Takes the hero to its next floor of the tower.
    Climb,
    /// Tells who is highest in it.
    Highest,
    /// Takes the hero out of it.
    /// Shows the hero's client the way.
    /// Founds a guild of the name typed.
    Found,
    LeaveGuild,
    GuildWeek,
    /// Puts a meteor into what the hero wears there, or raises it to the hero's level.
    Temper(usize),
    Raise(usize),
    /// Makes the hero this profession, for one of `item`.
    Promote {
        to: u8,
        item: Option<u32>,
    },
}

type Handler = Arc<dyn Fn(&Hero, u8, &str) -> Reply + Send + Sync>;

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
    /// How many of these it shows each day, if not all.
    pub daily: Option<usize>,
    pub job: Option<&'static Job>,
    handler: Handler,
}

impl Npc {
    /// Close enough to talk to it, and to keep its window open and use it.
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
            daily: None,
            job: None,
            handler: Arc::new(handler),
        }
    }

    /// What it sells on `day`, for silver or honor.
    pub fn goods(&self, day: i64) -> Vec<u32> {
        match (self.job, self.daily) {
            (Some(Job::Teleports(spec)), _) => spec.honors.clone(),
            (_, Some(daily)) => data::goods_of(&self.shop, daily, day),
            _ => self.shop.clone(),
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

    pub fn portrait(&self) -> Option<u16> {
        self.assassin.then_some(ASSASSIN_FACE).or(self.face)
    }

    pub fn talk(&self, hero: &Hero, option: u8, input: &str) -> Reply {
        if option == CLOSE_OPTION {
            return Reply::Close;
        }
        match (self.handler)(hero, option, input) {
            Reply::Show(mut dialog) => {
                dialog.face = self.portrait().or(dialog.face);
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
            job: npc.job.as_ref(),
            shop: match &npc.job {
                Some(Job::Sells(items)) => items.clone(),
                _ => Vec::new(),
            },
            daily: npc.daily,
            handler: handler(npc),
            ..Npc::new(
                id,
                &npc.name,
                npc.look,
                npc.dir,
                npc.place.map,
                IVec2::from_array(npc.place.at),
                |_, _, _| Reply::Close,
            )
        })
        .collect()
}

fn handler(npc: &'static data::Npc) -> Handler {
    let Some(job) = &npc.job else {
        let sub = data::get().subclasses.iter().find(|s| s.master == npc.key);
        return Arc::new(move |hero, option, _| {
            sub.map_or(Reply::Close, |sub| join(sub, hero, option))
        });
    };
    Arc::new(move |hero, option, _| match job {
        Job::Sells(_) => Reply::OpenShop,
        Job::Bank => Reply::OpenBank,
        Job::Booth(_) => Reply::OpenBooth,
        Job::Beautician => Reply::OpenFace,
        Job::Blesses => Reply::OpenBless,
        Job::Breeds => Reply::OpenBreed,
        Job::Barber => barber(hero, option),
        Job::Marriage { .. } => Reply::Marriage(option),
        Job::Promotes(class) => promote(class, hero, option),
        Job::Saddles => Reply::Saddles(option),
        Job::Horses => Reply::Horses(option),
        Job::Tower => tower(hero, option),
        Job::Forges => forge(hero, option),
        Job::Guilds => guild(hero, option),
        Job::Teleports(spec) => teleport(spec, hero, option),
    })
}

fn teleport(spec: &data::Teleporter, hero: &Hero, option: u8) -> Reply {
    let Some(chosen) = usize::from(option).checked_sub(1) else {
        let mut dialog = DialogBuilder::new();
        for line in &spec.text {
            dialog = dialog.text(line.as_str());
        }
        for (id, (to, _)) in (1..).zip(&spec.destinations) {
            dialog = dialog.option(id, to.as_str());
        }
        if !spec.honors.is_empty() {
            dialog = dialog.option(spec.destinations.len() as u8 + 1, "honors_show");
        }
        return Reply::Show(dialog.close(spec.leave.as_str()).build());
    };
    let Some((_, to)) = spec.destinations.get(chosen) else {
        return match spec.honors.is_empty() {
            true => Reply::Close,
            false => Reply::OpenShop,
        };
    };
    if spec.pk_below.is_some_and(|limit| hero.pk_points >= limit) {
        return Reply::Show(told("pk_too_high"));
    }
    if hero.silver < spec.fare {
        let fare = Arg::Number(spec.fare);
        return Reply::Show(told(Line::new("fare_missing").with(fare)));
    }
    Reply::Teleport {
        map: to.map,
        cell: to.at,
        fare: spec.fare,
    }
}

/// The Twin City Barber: changes hairstyle through `CDlgTask`.
/// Hair color is changed with consumable dye items sold by the Accessories NPCs.
fn barber(hero: &Hero, option: u8) -> Reply {
    use rules::hero::Look;
    const PER_PAGE: usize = 6;
    const PAGE_BASE: u8 = 20;
    const STYLE_BASE: u8 = 100;

    let price = Arg::Number(Look::HAIR_PRICE);
    let current = Look::resolved_hair(hero.hair);

    match option {
        0 | PAGE_BASE..=29 => {
            let last = Look::HAIR_STYLES.len().div_ceil(PER_PAGE) - 1;
            let page = usize::from(option.saturating_sub(PAGE_BASE)).min(last);
            let mut dlg = DialogBuilder::new()
                .text(Line::new("barber_welcome").with(price))
                .text(
                    Line::new("barber_now")
                        .with(Arg::Number(current % 100))
                        .with(Arg::Number(page as u32 + 1))
                        .with(Arg::Number(last as u32 + 1)),
                );
            for &style in Look::HAIR_STYLES.chunks(PER_PAGE).nth(page).unwrap() {
                dlg = dlg.option(
                    STYLE_BASE + style as u8,
                    Line::new("barber_style_n").with(Arg::Number(style)),
                );
            }
            if page > 0 {
                dlg = dlg.option(PAGE_BASE + (page - 1) as u8, "barber_prev");
            }
            if page < last {
                dlg = dlg.option(PAGE_BASE + (page + 1) as u8, "barber_next");
            }
            Reply::Show(dlg.close("barber_leave").build())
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
/// Added to a path's option once the hero is sure of it.
const OPT_SURE: u8 = 100;

fn promote(class: &str, hero: &Hero, option: u8) -> Reply {
    let data = data::get();
    let own = data.class(hero.profession);
    if own.key != class {
        let class = Arg::Class(class.into());
        return Reply::Show(told(Line::new("promote_other").with(class)));
    }
    let dialog = DialogBuilder::new();
    let next = rules::hero::Profession(hero.profession).promotions();
    if next.is_empty() {
        return Reply::Show(dialog.text("promote_top").understood());
    }
    let asks = data.promotions.ranks[usize::from(hero.profession % 10)];
    let carried = |item| hero.bag.iter().flatten().any(|&[id, ..]| id == item);
    let low = hero.level < asks.level;
    let lacks = asks.item.filter(|&item| !carried(item));
    if !low && lacks.is_none() {
        // A path is for good, so it is asked about once more.
        let sure = option.saturating_sub(OPT_SURE);
        if next.len() > 1 && next.iter().any(|p| p.id == option) {
            let path = Line::new("promote_sure").with(Arg::Profession(option));
            let dialog = dialog.text(path).option(option + OPT_SURE, "promote_do");
            return Reply::Show(dialog.close("promote_later").build());
        }
        let to = if next.len() > 1 { sure } else { option };
        if next.iter().any(|p| p.id == to) {
            return Reply::Promote {
                to,
                item: asks.item,
            };
        }
    }
    let mut dialog = dialog.text(match next[..] {
        [only] => Line::new("promote_next").with(Arg::Profession(only.id)),
        _ => Line::new("promote_path"),
    });
    if low {
        dialog = dialog.text(Line::new("promote_level").with(Arg::Number(asks.level)));
    }
    if let Some(item) = lacks {
        dialog = dialog.text(Line::new("promote_item").with(Arg::Item(item)));
    }
    if low || lacks.is_some() {
        return Reply::Show(dialog.understood());
    }
    dialog = dialog.text("promote_ready");
    for p in &next {
        let text = match asks.item {
            _ if next.len() > 1 => Line::new("promote_choose").with(Arg::Profession(p.id)),
            Some(item) => Line::new("promote_for").with(Arg::Item(item)),
            None => Line::new("promote_do"),
        };
        dialog = dialog.option(p.id, text);
    }
    Reply::Show(dialog.close("promote_later").build())
}

fn tower(hero: &Hero, option: u8) -> Reply {
    let low = hero.level < rules::tower::FROM_LEVEL;
    let remaining = (data::get().tower.len() as u32).saturating_sub(hero.tower.won);
    match option {
        1 => return Reply::Climb,
        2 => return Reply::Highest,
        _ => {}
    }
    let mut dialog = DialogBuilder::new();
    dialog = match hero.tower.left {
        _ if low => dialog.text(Line::new("tower_low").with(Arg::Number(rules::tower::FROM_LEVEL))),
        _ if remaining == 0 => dialog.text("tower_top"),
        0 => dialog.text("tower_tomorrow"),
        _ => (dialog.text("tower_story")).option(1, "tower_climb"),
    };
    Reply::Show(dialog.option(2, "tower_highest").close("not_yet").build())
}

fn guild(hero: &Hero, option: u8) -> Reply {
    use rules::guild::{FROM_LEVEL, NAME, PRICE};
    const WEEK: u8 = 4;
    if option == WEEK {
        return Reply::GuildWeek;
    }
    if let Some(guild) = &hero.guild {
        let named = |key| Line::new(key).with(Arg::Name(guild.clone()));
        return match option {
            1 => Reply::Show(
                (DialogBuilder::new().text(named("guild_leave_sure")))
                    .option(2, "guild_leave")
                    .close("not_yet")
                    .build(),
            ),
            2 => Reply::LeaveGuild,
            _ => Reply::Show(
                (DialogBuilder::new().text(named("guild_yours")))
                    .option(WEEK, "guild_week")
                    .option(1, "guild_leave")
                    .close("understood")
                    .build(),
            ),
        };
    }
    let dialog = DialogBuilder::new().text("guild_story");
    if hero.level < FROM_LEVEL {
        let low = Line::new("promote_level").with(Arg::Number(FROM_LEVEL));
        return Reply::Show(dialog.text(low).option(WEEK, "guild_week").understood());
    }
    match option {
        1 => Reply::Show(NpcDialog {
            input: Some(net::DialogInput {
                id: 3,
                max_len: *NAME.end() as u16,
                prompt: "guild_name".into(),
            }),
            ..DialogBuilder::new().text("guild_which").build()
        }),
        3 => Reply::Found,
        _ => Reply::Show(
            (dialog.text(Line::new("guild_price").with(Arg::Number(PRICE))))
                .option(1, "guild_found")
                .option(WEEK, "guild_week")
                .close("not_yet")
                .build(),
        ),
    }
}

/// What the smith does to a piece: options `TEMPER` and `RAISE` ask which, those past them do it.
const TEMPER: u8 = 20;
const RAISE: u8 = 40;

fn forge(hero: &Hero, option: u8) -> Reply {
    match option {
        TEMPER => return Reply::Show(tempers(hero)),
        RAISE => return Reply::Show(raises(hero)),
        TEMPER..RAISE => return Reply::Temper(usize::from(option - TEMPER - 1)),
        RAISE.. => return Reply::Raise(usize::from(option - RAISE - 1)),
        _ => {}
    }
    let low = hero.level < rules::forge::FROM_LEVEL;
    let from = Arg::Number(rules::forge::FROM_LEVEL);
    let mut dialog = DialogBuilder::new();
    dialog = match hero.forge.left {
        _ if low => dialog.text(Line::new("forge_low").with(from)),
        0 => dialog.text("forge_tomorrow"),
        _ => (dialog.text("forge_story")).option(TEMPER, "forge_temper"),
    };
    Reply::Show(dialog.option(RAISE, "forge_raise").close("not_yet").build())
}

/// The pieces the hero wears, each by the option past `first` that picks it.
fn pieces(hero: &Hero, first: u8) -> impl Iterator<Item = (u8, Stack)> + use<> {
    let sets = Inventory::from_stacks(&[], &hero.worn, &hero.alt, hero.alt_on);
    (first + 1..)
        .zip(sets.outfit())
        .filter_map(|(option, worn)| Some((option, worn?)))
}

fn tempers(hero: &Hero) -> NpcDialog {
    let mut dialog = DialogBuilder::new();
    let meteor = data::get().items["meteor"];
    if hero.forge.left == 0 {
        return dialog.text("forge_tomorrow").understood();
    }
    if !hero.bag.iter().flatten().any(|&[id, ..]| id == meteor) {
        return dialog.text("forge_no_meteor").understood();
    }
    dialog = dialog.text("forge_which");
    for (option, piece) in pieces(hero, TEMPER) {
        let Some((next, needed)) = rules::forge::next_grade(piece.id) else {
            continue;
        };
        let line = Line::new(&format!("forge_to_{}", next % 10))
            .with(Arg::Item(piece.id))
            .with(Arg::Number(piece.progress))
            .with(Arg::Number(needed));
        dialog = dialog.option(option, line);
    }
    dialog.close("not_yet").build()
}

fn raises(hero: &Hero) -> NpcDialog {
    let mut dialog = DialogBuilder::new();
    let profession = rules::hero::Profession(hero.profession);
    let mut raised = pieces(hero, RAISE)
        .filter_map(|(option, piece)| {
            let (next, silver) = rules::forge::raise(piece, profession, hero.level)?;
            let level = data::get().item(next.id)?.level;
            let line = Line::new("forge_raise_to")
                .with(Arg::Item(piece.id))
                .with(Arg::Number(level))
                .with(Arg::Number(silver));
            Some((option, line))
        })
        .peekable();
    if raised.peek().is_none() {
        return dialog.text("forge_raised").understood();
    }
    dialog = dialog.text("forge_price");
    for (option, line) in raised {
        dialog = dialog.option(option, line);
    }
    dialog.close("not_yet").build()
}

/// What the smith says over the piece he `made`. The others are a step away, or the second half
/// of a double click would pay for one.
pub fn forged(made: Stack, raised: bool) -> NpcDialog {
    let grade = format!("forge_now_{}", made.id % 10);
    let line = match made.progress {
        0 if !raised => Line::new(&grade),
        _ => Line::new("forge_done"),
    };
    let more = if raised { RAISE } else { TEMPER };
    DialogBuilder::new()
        .text(line.with(Arg::Item(made.id)))
        .option(more, "forge_more")
        .close("understood")
        .build()
}

/// Who is highest in the tower, and on which floor.
pub fn highest(heroes: Vec<(String, u32)>) -> NpcDialog {
    let mut dialog = DialogBuilder::new();
    if heroes.is_empty() {
        dialog = dialog.text("tower_nobody");
    }
    for (place, (name, floor)) in (1..).zip(heroes) {
        let line = Line::new("tower_place").with(Arg::Number(place));
        dialog = dialog.text(line.with(Arg::Name(name)).with(Arg::Number(floor)));
    }
    dialog.understood()
}

/// A subclass master's talk.
fn join(sub: &'static data::Subclass, hero: &Hero, option: u8) -> Reply {
    if let Some(own) = hero.subclasses.get(&sub.key) {
        let line = match own.level < data::SUBCLASS_TOP {
            true => teaches(hero),
            false => Line::new("promote_top"),
        };
        return Reply::Show(told(line));
    }
    let number = |n: u64| Arg::Number(n.try_into().unwrap_or(u32::MAX));
    let (cost, has) = (sub.study_from(0).unwrap_or(0), hero.subclasses.study);
    let low = hero.level < net::Subclasses::LEVEL;
    if option == 1 && !low && has >= cost {
        return Reply::Join(sub);
    }
    let offer = Line::new("join_offer").with(Arg::Subclass(sub.key.clone()));
    let dialog = DialogBuilder::new().text(offer);
    if low {
        let level = Arg::Number(net::Subclasses::LEVEL);
        let dialog = dialog.text(Line::new("promote_level").with(level));
        return Reply::Show(dialog.understood());
    }
    if has < cost {
        let study = Line::new("join_study").with(number(cost));
        let dialog = dialog.text(study).text(teaches(hero));
        return Reply::Show(dialog.understood());
    }
    let dialog = dialog.option(1, "join_do");
    Reply::Show(dialog.close("promote_later").build())
}

/// The day's lesson.
fn teaches(hero: &Hero) -> Line {
    match hero.lessons.left {
        0 => Line::new("teach_over"),
        _ => Line::new(&format!("teach_{}", Lesson::of(hero.lessons.day).key())),
    }
}

/// What a subclass master says to a hero it took on.
pub fn joined(sub: &data::Subclass) -> NpcDialog {
    told(Line::new("join_done").with(Arg::Subclass(sub.key.clone())))
}

/// What a class master says to a hero it made `to`.
pub fn promoted(to: &data::Profession) -> NpcDialog {
    told(Line::new("promote_done").with(Arg::Profession(to.id)))
}

#[cfg(test)]
mod reach_tests {
    use super::*;

    #[test]
    fn an_npc_in_view_is_in_reach() {
        let home = data::get().home();
        let at = IVec2::from_array(home.at);
        let npc = Npc::new(1, "Guide", 28, 0, home.map, at, |_, _, _| Reply::Close);
        let off = |d: i32| at + IVec2::new(d, -d / 2);
        assert!(npc.in_view(home.map, off(crate::world::VIEW)));
        assert!(!npc.in_view(home.map, off(crate::world::VIEW + 1)));
    }
}
