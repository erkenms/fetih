//! `CDlgAutoRunBtn` (window 304) and `CDlgAutoRun` (window 303): the Pathfinding button and its
//! menu of where a hero can go, by map. The original lists places by hand
//! (`ini/MapDestination.dat`) and only on the hero's map; ours come from `data/`, on every map
//! portals lead to.

use std::collections::VecDeque;

use data::{Job, MapId};
use glam::Vec2;

use super::{Hit, MINIMAP_MARGIN, RED, Ui, WHITE};
use crate::gfx::{Frame, Gfx};
use crate::kit::BRASS;

/// `path_auto`'s size, and its word's place in it.
const BUTTON: Vec2 = Vec2::new(82.0, 27.0);
/// `path_title`, `path_target` and `path_bottom` are this wide; a row and the title this tall.
const WIDTH: f32 = 189.0;
const ROW: f32 = 32.0;
/// `path_menutitle`, a submenu's top, and `path_bottom`; the bottom goes up over the last row
/// (`ShowMainMenu`).
const LID: f32 = 17.0;
const FOOT: f32 = 15.0;
const FOOT_UP: f32 = 5.0;
/// `info.ini`'s `[AutoRunDlg]`: how far left a submenu opens, and where a row's words start.
const SUBMENU: f32 = 170.0;
const WORDS: (f32, f32) = (31.0, 158.0);
const PX: f32 = 14.0;
const ARROW: f32 = 21.0;

/// A name's colour on the big map: a gate's as the place titles, the others' as over heads.
pub(super) const GATE: [f32; 4] = crate::kit::rgb(0xd8, 0xee, 0xff);
const GROUND: [f32; 4] = crate::kit::rgb(0xff, 0x8a, 0x70);
const SERVICE: [f32; 4] = [1.0, 1.0, 0.0, 1.0];

/// Where pathfinding takes a hero.
#[derive(Clone, Debug, PartialEq)]
pub enum Spot {
    /// To an NPC, by key, to talk to it.
    Npc(&'static str),
    /// To the nearest pack of a monster, by key.
    Ground(&'static str),
    /// Onto the map.
    Map,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Goal {
    pub map: MapId,
    pub spot: Spot,
}

struct Row {
    name: String,
    /// What the row ends with, and the hero level it's for.
    detail: String,
    level: u32,
    goal: Goal,
}

struct Group {
    name: &'static str,
    rows: Vec<Row>,
}

struct Menu {
    /// The hero's map, then the others portals lead to, nearest first; and which is shown.
    maps: Vec<MapId>,
    shown: usize,
    groups: Vec<Group>,
    /// The group whose submenu is open.
    open: Option<usize>,
}

#[derive(Default)]
pub(crate) struct PathUi {
    menu: Option<Menu>,
    /// Where the hero is being taken.
    goal: Option<Goal>,
    /// The button's place, the hero's map, and whether there's anywhere to go from it.
    at: Vec2,
    here: Option<MapId>,
    anywhere: bool,
}

/// The maps portals lead to from `from`, nearest first, and the map each way goes to first.
pub(crate) fn reachable(from: MapId) -> Vec<(MapId, MapId)> {
    let mut found: Vec<(MapId, MapId)> = Vec::new();
    let mut open = VecDeque::from([(from, None)]);
    while let Some((map, first)) = open.pop_front() {
        for exit in &map.get().exits {
            if exit.to != from && !found.iter().any(|f| f.0 == exit.to) {
                let first = first.unwrap_or(exit.to);
                found.push((exit.to, first));
                open.push_back((exit.to, Some(first)));
            }
        }
    }
    found
}

fn groups(map: MapId) -> Vec<Group> {
    let data = data::get();
    let row = |name: &str, spot| Row {
        name: name.into(),
        detail: String::new(),
        level: 0,
        goal: Goal { map, spot },
    };
    let (mut shops, mut services, mut masters) = (Vec::new(), Vec::new(), Vec::new());
    for npc in data.npcs.iter().filter(|n| n.place.map == map) {
        let spot = Spot::Npc(&npc.key);
        let leads = data.subclasses.iter().find(|s| s.master == npc.key);
        match (&npc.job, leads) {
            (Some(Job::Sells(items)), _) => {
                // Two shops of a name differ by the levels they sell for.
                let twin =
                    |n: &data::Npc| n.place.map == map && n.key != npc.key && n.name == npc.name;
                let levels = items.iter().filter_map(|&i| data.item(i)).map(|i| i.level);
                let mut row = row(&npc.name, spot);
                if data.npcs.iter().any(twin)
                    && let (Some(lo), Some(hi)) = (levels.clone().min(), levels.max())
                {
                    row.detail = format!("{lo}-{hi}");
                }
                shops.push(row);
            }
            (Some(Job::Booth(_)), _) => {}
            (Some(Job::Promotes(class)), _) => masters.push(row(data.class_name(class), spot)),
            (_, Some(subclass)) => masters.push(row(&subclass.name, spot)),
            (Some(_), _) => services.push(row(&npc.name, spot)),
            (None, None) => {}
        }
    }

    let mut kinds: Vec<&data::Monster> = Vec::new();
    for spawn in data.spawns.iter().filter(|s| s.map == map) {
        let m = &data.monsters[&spawn.monster];
        let plain = !(m.guard || m.passive || m.boss || m.messenger || m.king.is_some());
        if plain && !kinds.iter().any(|k| k.key == m.key) {
            kinds.push(m);
        }
    }
    kinds.sort_by_key(|m| m.level);
    // An elite is a level above its kind and lives among it.
    let levels: Vec<u32> = kinds.iter().map(|m| m.level).collect();
    kinds.retain(|m| !levels.contains(&(m.level - 1)));
    let hunting = kinds
        .iter()
        .map(|m| Row {
            detail: data::text("path_level").replace("%s", &m.level.to_string()),
            level: m.level,
            ..row(&m.name, Spot::Ground(&m.key))
        })
        .collect();

    let mut places: Vec<MapId> = map.get().exits.iter().map(|e| e.to).collect();
    places.dedup();
    let places = places
        .into_iter()
        .map(|to| {
            let goal = Goal {
                map: to,
                spot: Spot::Map,
            };
            Row {
                goal,
                ..row(&to.get().name, Spot::Map)
            }
        })
        .collect();

    [
        ("path_shops", shops),
        ("path_services", services),
        ("path_masters", masters),
        ("path_hunting", hunting),
        ("path_places", places),
    ]
    .into_iter()
    .filter(|(_, rows): &(_, Vec<Row>)| !rows.is_empty())
    .map(|(name, rows)| Group {
        name: data::text(name),
        rows,
    })
    .collect()
}

/// What the big map names, the most wanted first: gates, monsters' grounds, then who is of use.
pub(super) fn landmarks(map: MapId) -> Vec<(String, [f32; 4], data::Cell)> {
    let data = data::get();
    let mut marks: Vec<(u8, String, [f32; 4], data::Cell)> = groups(map)
        .into_iter()
        .flat_map(|g| g.rows)
        .filter_map(|row| match row.goal.spot {
            Spot::Map => {
                let exit = map.get().exits.iter().find(|e| e.to == row.goal.map)?;
                Some((0, row.name, GATE, exit.at))
            }
            Spot::Ground(key) => {
                let camps = data.spawns.iter();
                let camps = camps.filter(|s| s.map == map && s.monster == key);
                let camp = camps.max_by_key(|s| s.amount)?;
                Some((1, format!("{} {}", row.name, row.level), GROUND, camp.at))
            }
            Spot::Npc(key) => {
                let npc = data.npcs.iter().find(|n| n.key == key)?;
                Some((2, npc.name.clone(), SERVICE, npc.place.at))
            }
        })
        .collect();
    marks.sort_by_key(|m| m.0);
    marks.into_iter().map(|(_, n, c, at)| (n, c, at)).collect()
}

#[cfg(test)]
pub(crate) fn places(map: MapId) -> Vec<Goal> {
    let rows = groups(map).into_iter().flat_map(|g| g.rows);
    rows.map(|r| r.goal).collect()
}

impl Menu {
    /// The menu for a hero on `here`, showing `shown` if a way leads there; none where there's
    /// nowhere to go.
    fn new(here: MapId, shown: MapId) -> Option<Self> {
        let maps: Vec<MapId> = std::iter::once(here)
            .chain(reachable(here).into_iter().map(|(map, _)| map))
            .collect();
        let shown = maps.iter().position(|&m| m == shown).unwrap_or(0);
        let groups = groups(maps[shown]);
        (!groups.is_empty()).then_some(Self {
            maps,
            shown,
            groups,
            open: None,
        })
    }

    fn turn(&mut self, by: usize) {
        self.shown = (self.shown + by) % self.maps.len();
        self.groups = groups(self.maps[self.shown]);
        self.open = None;
    }
}

fn over(p: Vec2, at: Vec2, size: Vec2) -> bool {
    p.cmpge(at).all() && p.cmplt(at + size).all()
}

/// How long a place's or a king's title shows.
pub(crate) const TITLE_MS: f64 = 2400.0;

impl Ui {
    /// Under the Walk/Run button at `right`; the menu hangs from it.
    pub(super) fn path_button(&mut self, gfx: &mut Gfx, f: &mut Frame, right: f32, dpi: f32) {
        self.path.at = Vec2::new(right - BUTTON.x, MINIMAP_MARGIN + 43.0);
        if !self.path.anywhere {
            return;
        }
        let on = self.path.menu.is_some() || self.down.as_deref() == Some("path-button");
        let at = self.path.at;
        self.pic_button(gfx, f, "path-button", "path_auto", at, BUTTON, on);
        let (middle, room) = (at + Vec2::new(40.5, 13.0), (BUTTON.x - 14.0, 14.0));
        self.title_word(gfx, f, data::text("bind_path"), middle, room, BRASS, dpi);
    }

    pub(super) fn path_menu(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some(mut menu) = self.path.menu.take() else {
            return;
        };
        let at = Vec2::new(
            self.path.at.x + BUTTON.x - WIDTH,
            self.path.at.y + BUTTON.y + 2.0,
        );
        let screen = self.screen;
        let foot = |rows: usize| ROW * rows as f32 - FOOT_UP + FOOT;
        let rows_at = at + Vec2::Y * ROW;
        let size = Vec2::new(WIDTH, ROW + foot(menu.groups.len()));

        // A submenu's rows start beside its group's, or as low as the screen has room.
        let submenu = |i: usize, menu: &Menu| {
            let rows = menu.groups[i].rows.len();
            let y = (rows_at.y + i as f32 * ROW)
                .min(screen.y - foot(rows))
                .max(LID);
            let at = Vec2::new(at.x - SUBMENU, y - LID);
            (at, Vec2::new(WIDTH, LID + foot(rows)))
        };
        let in_submenu = menu.open.is_some_and(|i| {
            let (at, size) = submenu(i, &menu);
            over(self.mouse, at, size)
        });
        // The mouse on a group opens it (`ShowAutoRunEntry`); one with one place is that place.
        if !in_submenu {
            for (i, group) in menu.groups.iter().enumerate() {
                let row = rows_at + Vec2::Y * ROW * i as f32;
                if over(self.mouse, row, Vec2::new(WIDTH, ROW)) {
                    menu.open = (group.rows.len() > 1).then_some(i);
                }
            }
        }

        self.hot.push(("path-menu".into(), at, size, false));
        self.path_picture(gfx, f, "path_title", 0, at);
        let name = &menu.maps[menu.shown].get().name;
        let (left, room) = (12.0 + ARROW, WIDTH - 2.0 * (12.0 + ARROW + 2.0));
        let px = self.title.fit(name, room, 15.0);
        let x = left + 2.0 + (room - self.title.width(name, px)) / 2.0;
        let name_at = at + Vec2::new(x.round(), 9.0);
        self.title.draw(gfx, f, name, name_at, px, BRASS, dpi);
        if menu.maps.len() > 1 {
            for (key, section, x) in [
                ("path-prev", "checont_leftarrow", 12.0),
                ("path-next", "checont_rightarrow", WIDTH - 12.0 - ARROW),
            ] {
                let held = self.down.as_deref() == Some(key);
                let (at, size) = (at + Vec2::new(x, 7.0), Vec2::splat(ARROW));
                self.pic_button(gfx, f, key, section, at, size, held);
            }
        }
        for (i, group) in menu.groups.iter().enumerate() {
            let at = rows_at + Vec2::Y * ROW * i as f32;
            if let [row] = &group.rows[..] {
                self.path_place(gfx, f, format!("path-go {i} 0"), row, at, !in_submenu, dpi);
                continue;
            }
            let going = group
                .rows
                .iter()
                .any(|r| Some(&r.goal) == self.path.goal.as_ref());
            let lit = going || menu.open == Some(i);
            self.path_picture(gfx, f, "path_target", lit as usize, at);
            self.path_words(gfx, f, at, group.name, "", WHITE, dpi);
            let size = Vec2::new(WIDTH, ROW);
            self.hot.push((format!("path-group {i}"), at, size, true));
        }
        let end = rows_at + Vec2::Y * (ROW * menu.groups.len() as f32 - FOOT_UP);
        self.path_picture(gfx, f, "path_bottom", 0, end);

        if let Some(i) = menu.open {
            let (at, size) = submenu(i, &menu);
            self.hot.push(("path-menu".into(), at, size, false));
            self.path_picture(gfx, f, "path_menutitle", 0, at);
            let rows = &menu.groups[i].rows;
            for (k, row) in rows.iter().enumerate() {
                let at = at + Vec2::Y * (LID + ROW * k as f32);
                self.path_place(gfx, f, format!("path-go {i} {k}"), row, at, true, dpi);
            }
            let end = at + Vec2::Y * (LID + ROW * rows.len() as f32 - FOOT_UP);
            self.path_picture(gfx, f, "path_bottom", 0, end);
        }
        self.path.menu = Some(menu);
    }

    fn path_picture(&self, gfx: &mut Gfx, f: &mut Frame, section: &str, frame: usize, at: Vec2) {
        if let Some(path) = self.picture(section, frame) {
            self.pic(gfx, f, path, at);
        }
    }

    /// A place to go: lit under the mouse, if that's `live`, and while the hero goes there.
    #[allow(clippy::too_many_arguments)]
    fn path_place(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        key: String,
        row: &Row,
        at: Vec2,
        live: bool,
        dpi: f32,
    ) {
        let size = Vec2::new(WIDTH, ROW);
        let lit = live && over(self.mouse, at, size) || self.path.goal.as_ref() == Some(&row.goal);
        self.path_picture(gfx, f, "path_target", lit as usize, at);
        let color = if self.level < row.level { RED } else { WHITE };
        self.path_words(gfx, f, at, &row.name, &row.detail, color, dpi);
        self.hot.push((key, at, size, true));
    }

    #[allow(clippy::too_many_arguments)]
    fn path_words(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        at: Vec2,
        name: &str,
        detail: &str,
        color: [f32; 4],
        dpi: f32,
    ) {
        let (left, mut right) = WORDS;
        if !detail.is_empty() {
            let x = right - self.font.width(detail, PX);
            let at = at + Vec2::new(x, 6.0);
            self.font.draw(gfx, f, detail, at, PX, color, dpi);
            right = x - 6.0;
        }
        let px = self.font.fit(name, right - left, PX);
        let at = at + Vec2::new(left, 6.0 + (PX - px) / 2.0);
        self.font.draw(gfx, f, name, at, px, WHITE, dpi);
    }

    /// The words over a hero underway or arrived, where the client's art says them in English:
    /// as big, in its gold, their middle over `head`.
    pub(crate) fn path_banner(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        words: &str,
        head: Vec2,
        dpi: f32,
    ) {
        const PX: f32 = 24.0;
        let at = head - Vec2::new(self.font.width(words, PX) / 2.0, 62.0);
        for (off, color) in [(1.0, [0.0, 0.0, 0.0, 1.0]), (0.0, [1.0, 0.72, 0.13, 1.0])] {
            self.font.draw(gfx, f, words, at + off, PX, color, dpi);
        }
    }

    /// The name of the place come to: as the client's painted ones, it drops in from three
    /// times its size, stands in a blue glow and fades. A king's, come for its aides, glows red.
    pub(crate) fn place_title(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        age: f64,
        king: bool,
        dpi: f32,
    ) {
        const PX: f32 = 56.0;
        const DROP_MS: f64 = 160.0;
        const FADE_MS: f64 = 500.0;
        const STAND_MS: f64 = TITLE_MS - FADE_MS;
        if !(0.0..TITLE_MS).contains(&age) {
            return;
        }
        let drop = 1.0 - (age / DROP_MS).min(1.0) as f32;
        let shown = (1.0 - drop) * (1.0 - ((age - STAND_MS) / FADE_MS).max(0.0) as f32);
        // Drawn from the glyphs of its full size, however large it stands.
        let scale = 1.0 + 2.0 * drop * drop;
        let (px, dpi) = (PX * scale, dpi / scale);
        let middle = Vec2::new(self.screen.x / 2.0, self.screen.y * 0.2);
        let at = middle - self.title.ink_center(name, px, dpi);
        let mut ring = |radius: f32, [r, g, b, a]: [f32; 4]| {
            for i in 0..12 {
                let off = Vec2::from_angle(i as f32 * std::f32::consts::TAU / 12.0);
                let at = at + off * radius * scale;
                self.title
                    .draw(gfx, f, name, at, px, [r, g, b, a * shown], dpi);
            }
        };
        if king {
            ring(5.0, [0.15, 0.0, 0.0, 0.09]);
            ring(3.0, [0.6, 0.02, 0.0, 0.13]);
            ring(1.2, [1.0, 0.12, 0.02, 0.22]);
        } else {
            ring(5.0, [0.0, 0.06, 0.2, 0.07]);
            ring(3.0, [0.02, 0.25, 0.8, 0.12]);
            ring(1.2, [0.1, 0.5, 1.0, 0.2]);
        }
        self.title
            .draw(gfx, f, name, at, px, [1.0, 1.0, 1.0, shown], dpi);
    }

    pub(crate) fn toggle_path(&mut self) -> Hit {
        self.path.menu = match (&self.path.menu, self.path.here) {
            (None, Some(here)) => Menu::new(here, here),
            _ => None,
        };
        Hit::Click
    }

    /// The hero stands on `here`, on its way to `goal`.
    pub(crate) fn know_way(&mut self, here: MapId, goal: Option<&Goal>) {
        if self.path.goal.as_ref() != goal {
            self.path.goal = goal.cloned();
        }
        if self.path.here != Some(here) {
            self.path.here = Some(here);
            self.path.anywhere = !groups(here).is_empty();
            if let Some(menu) = &self.path.menu {
                self.path.menu = Menu::new(here, menu.maps[menu.shown]);
            }
        }
    }

    /// Shuts the menu; false if it wasn't open.
    pub(super) fn close_path(&mut self) -> bool {
        self.path.menu.take().is_some()
    }

    pub(super) fn path_click(&mut self, key: &str) -> Hit {
        if key == "path-button" {
            return self.toggle_path();
        }
        let Some(menu) = &mut self.path.menu else {
            return Hit::Handled;
        };
        match key {
            "path-next" => menu.turn(1),
            "path-prev" => menu.turn(menu.maps.len() - 1),
            _ => {
                let mut parts = key.split(' ');
                let what = parts.next();
                let mut index = || parts.next().and_then(|i| i.parse::<usize>().ok());
                match (what, index(), index()) {
                    (Some("path-group"), Some(i), _) => menu.open = Some(i),
                    (Some("path-go"), Some(i), Some(k)) => {
                        let row = menu.groups.get(i).and_then(|g| g.rows.get(k));
                        if let Some(goal) = row.map(|r| r.goal.clone()) {
                            self.path.menu = None;
                            return Hit::Travel(goal);
                        }
                    }
                    _ => return Hit::Handled,
                }
            }
        }
        Hit::Click
    }
}

#[test]
fn every_city_leads_to_every_other_and_its_market_only_to_itself() {
    let map = |key| MapId::by_key(key).unwrap();
    let from_ape = reachable(map("ape_city"));
    assert_eq!(from_ape[0], (map("twin_city"), map("twin_city")));
    assert!(from_ape.contains(&(map("mystic_castle"), map("twin_city"))));
    assert!(!from_ape.iter().any(|f| f.0 == map("ape_city")));
    assert!(reachable(map("market")).is_empty());
}

#[test]
fn the_menu_lists_a_maps_shops_grounds_and_doors() {
    let map = |key| MapId::by_key(key).unwrap();
    let twin = groups(map("twin_city"));
    let of = |groups: &[Group], name: &str| -> Vec<Goal> {
        let group = groups.iter().find(|g| g.name == data::text(name)).unwrap();
        group.rows.iter().map(|r| r.goal.clone()).collect()
    };
    let hunting = of(&twin, "path_hunting");
    assert_eq!(hunting.len(), 5, "{hunting:?}");
    assert_eq!(hunting[0].spot, Spot::Ground("pheasant"));
    assert_eq!(of(&twin, "path_shops").len(), 5);
    assert_eq!(of(&twin, "path_places").len(), 7);
    assert_eq!(of(&groups(map("job_center")), "path_masters").len(), 7);
    assert_eq!(of(&groups(map("subclass_center")), "path_masters").len(), 7);
    // No booths among the market's, and nothing on a map that has nothing.
    let market = places(map("market"));
    assert!(!market.is_empty());
    assert!(!market.iter().any(|goal| {
        matches!(goal.spot, Spot::Npc(key)
            if matches!(data::get().npc(key).unwrap().job, Some(Job::Booth(_))))
    }));
    assert!(Menu::new(map("star_land"), map("star_land")).is_none());
    // The desert's twin shops say which levels they sell for.
    for g in groups(map("desert_city"))
        .iter()
        .filter(|g| g.name == data::text("path_shops"))
    {
        for (i, a) in g.rows.iter().enumerate() {
            for b in &g.rows[i + 1..] {
                assert!((&a.name, &a.detail) != (&b.name, &b.detail), "{}", a.name);
            }
        }
    }
}
