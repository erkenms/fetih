//! The client's windows as `ini/GUI.ini` lays them out on 1024 × 768: `[0-<window>]` and
//! `[<window>-<control>]` give x, y, w, h and an `AniSection` of `ani/Control.Ani`, drawn
//! whole from the corner (textures are padded to powers of two, transparent past the picture).
//! A window's `Base` keeps it to a side of a bigger screen.

use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;
use tq::item::Item;

use crate::gfx::{Frame, Gfx};
use crate::text::{Font, PX};

pub const BAG: usize = 40;
const CELL: f32 = 43.0;
/// The bag picture's 40 px frames start 2 px right of and 1 px above its grid control.
const FRAME: Vec2 = Vec2::new(2.0, -1.0);
/// The bag's picture, made over once: 12 plain rows under the top border give the grid the
/// margin its sides have, and the three money boxes are filled in for one row of our own.
const GRID_DROP: f32 = 12.0;
const BAG_FILLER: (usize, usize) = (455, 467);
const BAG_BOXES: (usize, usize, usize, usize) = (112, 370, 204, 453);
/// The silver and Close row, from the window's top left.
const BAG_ROW_Y: f32 = 421.0;
/// Item icons are 64 × 64, shown at this size inside a 40 px frame.
const ICON: f32 = 36.0;
const WHITE: [f32; 4] = [1.0; 4];
/// Cn_Res.ini's `STR_PLAYER_*` lines: a gold label, a white value.
const LINE: f32 = 16.0;
const TIP_PX: f32 = 14.0;
const TIP_LINE: f32 = 18.0;
const TIP_TEXT: Vec2 = Vec2::new(165.0, 800.0);
/// Figure's feet on the equipment page, between the slot columns.
const FIGURE_X: f32 = 100.0;
const GOLD: [f32; 4] = [0.969, 0.922, 0.580, 1.0];
/// Windows that move together; the rest stay put.
const GROUPS: [(&str, &[&str]); 2] = [("131", &["131", "132", "135", "451"]), ("153", &["153"])];

#[derive(Clone, Copy, PartialEq)]
pub enum Gear {
    Head,
    Neck,
    Ring,
    Right,
    Left,
    Body,
    Boots,
    RightAccessory,
    LeftAccessory,
}

/// Equipment slots on the character window's equipment page.
const GEAR: [(Gear, &str); 9] = [
    (Gear::Head, "135-1672"),
    (Gear::Neck, "135-1674"),
    (Gear::Ring, "135-1673"),
    (Gear::Right, "135-1677"),
    (Gear::Left, "135-1675"),
    (Gear::Body, "135-1678"),
    (Gear::Boots, "135-1676"),
    (Gear::RightAccessory, "135-1682"),
    (Gear::LeftAccessory, "135-1681"),
];

impl Gear {
    /// Where an item goes, by the thousands of its id.
    pub fn of(id: u32) -> Option<Self> {
        Some(match id / 1000 {
            111..=119 | 123 => Gear::Head,
            120..=121 => Gear::Neck,
            150..=152 => Gear::Ring,
            130..=139 => Gear::Body,
            160 => Gear::Boots,
            900 => Gear::Left,
            350..=370 => Gear::RightAccessory,
            380 => Gear::LeftAccessory,
            400..=699 => Gear::Right,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Bag(usize),
    Worn(Gear),
}

pub struct Inventory {
    pub bag: [Option<u32>; BAG],
    pub worn: [Option<u32>; GEAR.len()],
}

impl Inventory {
    pub fn worn(&self, g: Gear) -> Option<u32> {
        self.worn[g as usize]
    }

    fn get(&self, s: Spot) -> Option<u32> {
        match s {
            Spot::Bag(i) => self.bag[i],
            Spot::Worn(g) => self.worn[g as usize],
        }
    }

    fn set(&mut self, s: Spot, id: Option<u32>) {
        match s {
            Spot::Bag(i) => self.bag[i] = id,
            Spot::Worn(g) => self.worn[g as usize] = id,
        }
    }

    /// Swaps two places if what lands in a worn slot belongs there.
    fn swap(&mut self, a: Spot, b: Spot) -> bool {
        let fits = |s: Spot, id: Option<u32>| match (s, id) {
            (Spot::Worn(g), Some(id)) => Gear::of(id) == Some(g),
            _ => true,
        };
        let (x, y) = (self.get(a), self.get(b));
        if a == b || !fits(a, y) || !fits(b, x) {
            return false;
        }
        self.set(a, y);
        self.set(b, x);
        true
    }
}

/// What a click on the interface did.
#[derive(PartialEq)]
pub enum Hit {
    Missed,
    Handled,
    ToggleRun,
    Gear,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Role,
    Equipment,
}

struct Control {
    pos: Vec2,
    size: Vec2,
    base: u32,
    ani: Option<String>,
    /// `BGShowType=2`: the picture's frames stack top to bottom.
    stacked: bool,
}

pub struct Ui {
    controls: HashMap<String, Control>,
    pictures: HashMap<String, Vec<String>>,
    icons: HashMap<String, Vec<String>>,
    pub items: HashMap<u32, Item>,
    pub inv: Inventory,
    font: Font,
    screen: Vec2,
    pub mouse: Vec2,
    bag: bool,
    sheet: Option<Page>,
    offsets: HashMap<&'static str, Vec2>,
    moving: Option<(&'static str, Vec2)>,
    down: Option<String>,
    drag: Option<Spot>,
    hot: Vec<(String, Vec2, Vec2)>,
    bag_picture: Option<tq::tex::Rgba>,
}

impl Ui {
    pub fn new(vfs: &Vfs) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        let controls = tq::ini(&read("ini/GUI.ini")?)
            .into_iter()
            .map(|(name, kv)| {
                let n = |k: &str| kv.get(k).and_then(|v| v.parse().ok()).unwrap_or(0.0);
                let control = Control {
                    pos: Vec2::new(n("x"), n("y")),
                    size: Vec2::new(n("w"), n("h")),
                    base: n("base") as u32,
                    ani: kv.get("anisection").map(|s| s.to_ascii_lowercase()),
                    stacked: kv.get("bgshowtype").is_some_and(|v| v == "2"),
                };
                (name, control)
            })
            .collect();
        let items = tq::item::items(&read("ini/itemtype.dat")?)
            .into_iter()
            .map(|i| (i.id, i))
            .collect();
        let pictures = tq::map::ani(&read("ani/Control.Ani")?);
        let bag_picture = pictures
            .get("dialog12")
            .and_then(|f| vfs.read(f.first()?))
            .and_then(|d| tq::tex::decode(&d).ok())
            .map(remake_bag);
        Ok(Self {
            controls,
            pictures,
            icons: tq::map::ani(&read("ani/ItemMinIcon.Ani")?),
            items,
            inv: Inventory {
                bag: [None; BAG],
                worn: [None; GEAR.len()],
            },
            font: Font::load()?,
            screen: Vec2::new(1024.0, 768.0),
            mouse: Vec2::ZERO,
            bag: false,
            sheet: None,
            offsets: HashMap::new(),
            moving: None,
            down: None,
            drag: None,
            hot: Vec::new(),
            bag_picture,
        })
    }

    /// A window's or control's corner on screen.
    fn at(&self, key: &str) -> Option<Vec2> {
        let (window, id) = key.split_once('-')?;
        let c = self.controls.get(key)?;
        if window != "0" {
            return Some(self.at(&format!("0-{window}"))? + c.pos);
        }
        let extra = self.screen - Vec2::new(1024.0, 768.0);
        // The bar's left end is cut for small screens, so it sits bottom left, not centred.
        let x = match c.base {
            2 | 5 => (extra.x / 2.0).floor(),
            3 | 6 | 9 => extra.x,
            _ => 0.0,
        };
        let y = match c.base {
            5 => (extra.y / 2.0).floor(),
            7..=9 => extra.y,
            _ => 0.0,
        };
        Some(c.pos + Vec2::new(x, y) + self.group(id).map_or(Vec2::ZERO, |g| self.offsets.get(g).copied().unwrap_or_default()))
    }

    fn group(&self, window: &str) -> Option<&'static str> {
        GROUPS.iter().find(|(_, members)| members.contains(&window)).map(|(g, _)| *g)
    }

    fn size(&self, key: &str) -> Vec2 {
        self.controls.get(key).map_or(Vec2::ZERO, |c| c.size)
    }

    fn picture(&self, section: &str, frame: usize) -> Option<&String> {
        let frames = self.pictures.get(&section.to_ascii_lowercase())?;
        frames.get(frame).or(frames.first())
    }

    /// Worn items have an icon per body: 3 in front for this one.
    fn icon(&self, id: u32) -> Option<&String> {
        self.icons
            .get(&format!("item{id}"))
            .or_else(|| self.icons.get(&format!("item{}", 3_000_000 + id)))
            .or_else(|| self.icons.get("itemdefault"))?
            .first()
    }

    /// Draws a picture; nothing while it loads.
    fn pic(&self, gfx: &mut Gfx, f: &mut Frame, path: &str, at: Vec2) {
        if let Some(size) = gfx.texture_size(path) {
            f.sprite(path, at, size);
        }
    }

    fn icon_at(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, box_size: Vec2, size: f32) {
        if let Some(path) = self.icon(id) {
            let at = at + ((box_size - size) / 2.0).floor();
            if gfx.texture_size(path).is_some() {
                f.sprite(path, at, Vec2::splat(size));
            }
        }
    }

    /// Draws a control's own picture, frame 1 while `on`, and makes it clickable.
    fn control(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, on: bool) {
        let section = self.controls.get(key).and_then(|c| c.ani.clone());
        self.control_as(gfx, f, key, section.as_deref(), on);
    }

    /// The same with a picture GUI.ini doesn't name.
    fn control_as(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, section: Option<&str>, on: bool) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        if self.controls.get(key).is_some_and(|c| c.stacked) {
            let frames = section.and_then(|a| self.pictures.get(a)).cloned().unwrap_or_default();
            let mut y = 0.0;
            for path in frames {
                self.pic(gfx, f, &path, at + Vec2::new(0.0, y));
                y += gfx.texture_size(&path).map_or(0.0, |s| s.y);
            }
        } else if let Some(path) = section.and_then(|a| self.picture(a, on as usize)).cloned() {
            self.pic(gfx, f, &path, at);
        }
        self.hot.push((key.to_string(), at, size));
    }

    fn bag_picture(&mut self, gfx: &mut Gfx, f: &mut Frame) {
        let Some(at) = self.at("0-153") else { return };
        if !gfx.has("bag") {
            let Some(img) = &self.bag_picture else { return };
            gfx.upload("bag", img);
        }
        let size = self.bag_picture.as_ref().map_or(Vec2::ZERO, |i| Vec2::new(i.width as f32, i.height as f32));
        f.sprite("bag", at, size);
        let height = self.size("0-153").y.min(size.y) + GRID_DROP;
        self.hot.push(("0-153".into(), at, Vec2::new(self.size("0-153").x, height)));
    }

    /// A button GUI.ini leaves bare, in the picture other windows give theirs; frame 1 held.
    fn button(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, section: &str) {
        let held = self.down.as_deref() == Some(key);
        self.control_as(gfx, f, key, Some(section), held);
    }

    fn text(&self, gfx: &mut Gfx, f: &mut Frame, key: &str, s: &str, dpi: f32) {
        if let Some(at) = self.at(key) {
            self.font.draw(gfx, f, s, at, PX, WHITE, dpi);
        }
    }

    /// Where the equipment page stands its figure, when it's open.
    pub fn figure(&self) -> Option<Vec2> {
        (self.sheet == Some(Page::Equipment))
            .then(|| self.at("0-135"))
            .flatten()
            .map(|p| p + Vec2::new(FIGURE_X, 225.0))
    }

    /// The windows, under the figure and the tip.
    pub fn build(&mut self, gfx: &mut Gfx, f: &mut Frame, screen: Vec2, dpi: f32, run: bool) {
        self.screen = screen;
        self.hot.clear();
        f.clear();
        if let Some((group, grab)) = self.moving {
            self.offsets.insert(group, Vec2::ZERO);
            let members = GROUPS.iter().find(|(g, _)| *g == group).map_or(&[][..], |(_, m)| *m);
            let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
            for w in members {
                let key = format!("0-{w}");
                if let Some(at) = self.at(&key) {
                    lo = lo.min(at);
                    hi = hi.max(at + self.size(&key));
                }
            }
            let offset = (self.mouse - grab).clamp(-lo, (screen - hi).max(-lo));
            self.offsets.insert(group, offset);
        }

        // Bar: the orbs show through the picture above them.
        for (key, section) in [("130-1501", "progress40"), ("130-1502", "progress41")] {
            if let (Some(at), Some(path)) = (self.at(key), self.picture(section, 0).cloned()) {
                self.pic(gfx, f, &path, at);
            }
        }
        self.control(gfx, f, "0-130", false);
        for key in ["130-1009", "130-1010", "130-1011", "130-5228", "130-1006", "130-1024"] {
            self.control(gfx, f, key, false);
        }
        let sheet = self.sheet.is_some();
        self.control(gfx, f, "130-1503", sheet);
        self.control(gfx, f, "130-1007", self.bag);
        // 5939 moved the walk/run box to the strip over the minimap; frame 1 runs, both say "Walk".
        self.control(gfx, f, "579-4167", run);

        if let Some(page) = self.sheet {
            self.control(gfx, f, "0-131", false);
            self.control_as(gfx, f, "131-1504", Some("check61"), page == Page::Role);
            self.control_as(gfx, f, "131-1506", Some("check64"), page == Page::Equipment);
            self.button(gfx, f, "131-1027", "public_closesignbtn");
            self.attributes(gfx, f, dpi);
            match page {
                Page::Role => {
                    self.control(gfx, f, "0-132", false);
                    self.text(gfx, f, "132-1130", "Hero", dpi);
                    self.text(gfx, f, "132-1131", "1", dpi);
                }
                Page::Equipment => {
                    self.control(gfx, f, "0-135", false);
                    // The empty left hand and its accessory, framed for the classes that use them.
                    if let (Some(at), Some(path)) = (self.at("135-1675"), self.picture("image160", 0).cloned()) {
                        self.pic(gfx, f, &path, at - 1.0);
                    }
                    for (g, key) in GEAR {
                        let id = self.inv.worn(g);
                        self.slot(gfx, f, key, Spot::Worn(g), id);
                    }
                }
            }
        }

        if self.bag {
            self.bag_picture(gfx, f);
            let window = self.at("0-153").unwrap_or_default();
            // Silver on the left, under the first column; Close on the right, under the last.
            if let Some(path) = self.picture("button120", 0).cloned() {
                self.pic(gfx, f, &path, window + Vec2::new(28.0, BAG_ROW_Y));
            }
            self.font.draw(gfx, f, "0", window + Vec2::new(76.0, BAG_ROW_Y + 3.0), PX, WHITE, dpi);
            if let Some(path) = self.picture("public_closebtn", (self.down.as_deref() == Some("153-1128")) as usize).cloned() {
                let size = self.size("153-1128");
                let at = window + Vec2::new(240.0 - size.x, BAG_ROW_Y);
                self.pic(gfx, f, &path, at);
                self.hot.push(("153-1128".into(), at, size));
            }
            let grid = self.at("153-1126").unwrap_or_default() + Vec2::new(0.0, GRID_DROP);
            for i in 0..BAG {
                let at = grid + CELL * Vec2::new((i % 5) as f32, (i / 5) as f32);
                let key = format!("bag {i}");
                self.hot.push((key, at, Vec2::splat(CELL)));
                if self.drag != Some(Spot::Bag(i))
                    && let Some(id) = self.inv.bag[i]
                {
                    self.icon_at(gfx, f, id, at + FRAME, Vec2::splat(40.0), ICON);
                }
            }
        }
    }

    /// The attribute panel that opens beside the character window.
    fn attributes(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        self.control(gfx, f, "0-451", false);
        self.button(gfx, f, "451-1180", "public_closesignbtn");
        let worn: Vec<&Item> = self.inv.worn.iter().flatten().filter_map(|id| self.items.get(id)).collect();
        let sum = |stat: fn(&Item) -> u32| worn.iter().map(|i| stat(i)).sum::<u32>();
        let n = |v: u32| v.to_string();
        let sections: [(&str, Vec<(&str, String)>); 3] = [
            ("451-3038", vec![("HP:", n(sum(|i| i.hp))), ("Magic:", n(sum(|i| i.mp)))]),
            (
                "451-3039",
                vec![
                    ("Attack:", format!("{}---{}", sum(|i| i.min_attack), sum(|i| i.max_attack))),
                    ("Defense:", n(sum(|i| i.defense))),
                    ("M-Attack:", n(sum(|i| i.magic_attack))),
                    ("M-Defense:", n(sum(|i| i.magic_defense))),
                    ("Dodge:", n(sum(|i| i.dodge))),
                    ("Agility:", n(0)),
                    ("Accuracy:", n(0)),
                    ("Critical Strike:", "0.00%".into()),
                    ("S-Critical Strike:", "0.00%".into()),
                    ("Immunity:", "0.00%".into()),
                    ("Penetration:", "0.00%".into()),
                    ("Block:", "0.00%".into()),
                    ("Breakthrough:", "0.0%".into()),
                    ("Counteraction:", "0.0%".into()),
                ],
            ),
            (
                "451-3040",
                vec![
                    ("Final +Atk:", n(0)),
                    ("Final +M-Atk:", n(0)),
                    ("Final -Dmg:", n(0)),
                    ("Final -Magic Dmg:", n(0)),
                ],
            ),
        ];
        for (key, lines) in sections {
            let Some(at) = self.at(key) else { continue };
            for (i, (label, value)) in lines.iter().enumerate() {
                let p = at + Vec2::new(0.0, i as f32 * LINE);
                self.font.draw(gfx, f, label, p, PX, GOLD, dpi);
                let x = self.font.width(label, PX) + self.font.width(" ", PX);
                self.font.draw(gfx, f, value, p + Vec2::new(x, 0.0), PX, WHITE, dpi);
            }
        }
    }

    fn slot(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, spot: Spot, id: Option<u32>) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        self.hot.push((key.to_string(), at, size));
        if self.drag == Some(spot) {
            return;
        }
        if let Some(id) = id {
            self.icon_at(gfx, f, id, at, size, ICON);
        }
    }

    /// A line of text in the top left corner.
    pub fn note(&self, gfx: &mut Gfx, f: &mut Frame, s: &str, dpi: f32) {
        self.font.draw(gfx, f, s, Vec2::new(4.0, 4.0), PX, WHITE, dpi);
    }

    /// What's dragged, and the tip of the item under the mouse.
    pub fn overlay(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if let Some(spot) = self.drag {
            if let Some(id) = self.inv.get(spot) {
                self.icon_at(gfx, f, id, self.mouse - ICON / 2.0, Vec2::splat(ICON), ICON);
            }
            return;
        }
        let Some(item) = self.spot_at(self.mouse).and_then(|s| self.inv.get(s)).and_then(|id| self.items.get(&id)) else {
            return;
        };
        // StrRes.ini's labels, in `[DlgItemTip]`'s order.
        let mut lines = vec![item.name.clone()];
        if !item.kind.is_empty() {
            lines.push(item.kind.clone());
        }
        let mut add = |v: u32, line: String| {
            if v > 0 {
                lines.push(line);
            }
        };
        add(item.level, format!("Level: {}", item.level));
        add(item.max_attack, format!("Attack: {}-{}", item.min_attack, item.max_attack));
        add(item.defense, format!("Defense: +{}", item.defense));
        add(item.magic_attack, format!("Magic Attack:+{}", item.magic_attack));
        add(item.magic_defense, format!("Magic Defense:+{}", item.magic_defense));
        add(item.dodge, format!("Dodge: +{}", item.dodge));
        add(item.hp, format!("HP: +{}", item.hp));
        add(item.mp, format!("MP: +{}", item.mp));
        if !item.description.is_empty() {
            lines.extend(self.font.wrap(&item.description, TIP_TEXT.x, TIP_PX));
        }
        let id = item.id;
        self.tip(gfx, f, id, &lines, dpi);
    }

    /// `CDlgItemTip`, window 447: the icon at (10, 10), text at (75, 2) in 14 px; half-black in
    /// a white frame, 30 px right of and below the mouse (`[MouseTip]`).
    fn tip(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, lines: &[String], dpi: f32) {
        if !gfx.has("white") {
            gfx.upload("white", &tq::tex::Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        let text_w = lines.iter().map(|l| self.font.width(l, TIP_PX)).fold(0.0, f32::max);
        let size = Vec2::new(
            (75.0 + text_w.min(TIP_TEXT.x) + 8.0).ceil(),
            (lines.len() as f32 * TIP_LINE + 6.0).max(84.0),
        );
        let mut at = self.mouse + 30.0;
        if at.x + size.x > self.screen.x {
            at.x = (self.mouse.x - size.x - 12.0).max(0.0);
        }
        at.y = at.y.min(self.screen.y - size.y).max(0.0);
        let full = [0.0, 0.0, 1.0, 1.0];
        f.quad("white", at, size, full, [0.0, 0.0, 0.0, 0.5]);
        for (p, s) in [
            (at, Vec2::new(size.x, 1.0)),
            (at + Vec2::new(0.0, size.y - 1.0), Vec2::new(size.x, 1.0)),
            (at, Vec2::new(1.0, size.y)),
            (at + Vec2::new(size.x - 1.0, 0.0), Vec2::new(1.0, size.y)),
        ] {
            f.quad("white", p, s, full, WHITE);
        }
        self.icon_at(gfx, f, id, at + 10.0, Vec2::splat(64.0), 64.0);
        for (i, line) in lines.iter().enumerate() {
            let color = if i == 0 { [1.0, 1.0, 0.0, 1.0] } else { WHITE };
            let p = at + Vec2::new(75.0, 4.0 + i as f32 * TIP_LINE);
            self.font.draw(gfx, f, line, p, TIP_PX, color, dpi);
        }
    }

    fn hit(&self, p: Vec2) -> Option<&str> {
        self.hot
            .iter()
            .rev()
            .find(|(_, at, size)| p.cmpge(*at).all() && p.cmplt(*at + *size).all())
            .map(|(k, ..)| k.as_str())
    }

    fn spot_at(&self, p: Vec2) -> Option<Spot> {
        let key = self.hit(p)?;
        if let Some(i) = key.strip_prefix("bag ") {
            return i.parse().ok().map(Spot::Bag);
        }
        GEAR.iter().find(|(_, k)| *k == key).map(|(g, _)| Spot::Worn(*g))
    }

    pub fn press(&mut self) -> Hit {
        let Some(key) = self.hit(self.mouse).map(str::to_string) else {
            return Hit::Missed;
        };
        if let Some(spot) = self.spot_at(self.mouse) {
            if self.inv.get(spot).is_some() {
                self.drag = Some(spot);
            }
            return Hit::Handled;
        }
        self.down = Some(key.clone());
        if let Some(window) = key.strip_prefix("0-")
            && let Some(group) = self.group(window)
        {
            let offset = self.offsets.get(group).copied().unwrap_or_default();
            self.moving = Some((group, self.mouse - offset));
            return Hit::Handled;
        }
        self.activate(&key)
    }

    pub fn release(&mut self) -> Hit {
        self.down = None;
        self.moving = None;
        let Some(from) = self.drag.take() else {
            return Hit::Handled;
        };
        match self.spot_at(self.mouse) {
            Some(to) if self.inv.swap(from, to) && (matches!(from, Spot::Worn(_)) || matches!(to, Spot::Worn(_))) => Hit::Gear,
            _ => Hit::Handled,
        }
    }

    /// A right click wears a bagged item or puts a worn one back in the bag.
    pub fn use_item(&mut self) -> Hit {
        let Some(spot) = self.spot_at(self.mouse) else {
            return if self.hit(self.mouse).is_some() { Hit::Handled } else { Hit::Missed };
        };
        let Some(id) = self.inv.get(spot) else { return Hit::Handled };
        let to = match spot {
            Spot::Bag(_) => Gear::of(id).map(Spot::Worn),
            Spot::Worn(_) => self.inv.bag.iter().position(Option::is_none).map(Spot::Bag),
        };
        match to {
            Some(to) if self.inv.swap(spot, to) => Hit::Gear,
            _ => Hit::Handled,
        }
    }

    /// What clicking a control does; scripts call it by the control's GUI.ini name.
    pub fn activate(&mut self, key: &str) -> Hit {
        match key {
            "130-1503" => self.sheet = if self.sheet.is_some() { None } else { Some(Page::Role) },
            "130-1007" => self.bag = !self.bag,
            "579-4167" => return Hit::ToggleRun,
            "131-1504" => self.sheet = Some(Page::Role),
            "131-1506" => self.sheet = Some(Page::Equipment),
            "131-1027" | "451-1180" => self.sheet = None,
            "153-1128" => self.bag = false,
            _ => {}
        }
        Hit::Handled
    }
}

/// Inserts the filler rows under the top border and fills the money boxes from their edges.
fn remake_bag(img: tq::tex::Rgba) -> tq::tex::Rgba {
    let (w, drop) = (img.width as usize, GRID_DROP as usize);
    let row = |y: usize| &img.pixels[y * w * 4..(y + 1) * w * 4];
    let mut pixels = Vec::with_capacity(img.pixels.len() + drop * w * 4);
    for y in 0..27 {
        pixels.extend_from_slice(row(y));
    }
    for y in (BAG_FILLER.0..BAG_FILLER.1).take(drop) {
        pixels.extend_from_slice(row(y));
    }
    for y in 27..img.height as usize {
        pixels.extend_from_slice(row(y));
    }
    // Each inner pixel settles to the average of its neighbours: a smooth patch, no seams.
    let (x0, y0, x1, y1) = (BAG_BOXES.0, BAG_BOXES.1 + drop, BAG_BOXES.2, BAG_BOXES.3 + drop);
    let mut fill: Vec<[f32; 3]> = Vec::new();
    let at = |x: usize, y: usize| (y * w + x) * 4;
    for _ in 0..600 {
        fill.clear();
        for y in y0 + 1..y1 {
            for x in x0 + 1..x1 {
                let mut c = [0.0; 3];
                for (nx, ny) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                    for (k, v) in c.iter_mut().enumerate() {
                        *v += pixels[at(nx, ny) + k] as f32 / 4.0;
                    }
                }
                fill.push(c);
            }
        }
        let mut i = 0;
        for y in y0 + 1..y1 {
            for x in x0 + 1..x1 {
                for k in 0..3 {
                    pixels[at(x, y) + k] = fill[i][k].round() as u8;
                }
                i += 1;
            }
        }
    }
    tq::tex::Rgba { width: img.width, height: img.height + drop as u32, pixels }
}
