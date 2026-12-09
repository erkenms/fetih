//! The client's windows as `ini/GUI.ini` lays them out on 1024 × 768: `[0-<window>]` and
//! `[<window>-<control>]` give x, y, w, h and an `AniSection` of `ani/Control.Ani`, drawn
//! whole from the corner (textures are padded to powers of two, transparent past the picture).
//! A window's `Base` keeps it to a side of a bigger screen.

use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;
use tq::item::{Item, is_arrow, is_bow};
use winit::keyboard::KeyCode;

use crate::gfx::{Frame, Gfx};
use crate::hero::{Hero, Profession, Stats};
use crate::kit::{self, Grip, Orbs, Pill, Plate};
use crate::skill::{Magic, Skill, Tab};
use crate::text::{Font, PX};
use crate::world::World;

pub const BAG: usize = net::BAG_SLOTS;
pub const QUICK: usize = 5;
/// The skill row (window `0-skills`), with a grip of its own: five slots in the buttons' frame,
/// 50 px apart as they are. A spell's icon is drawn `SKILL_ICON` a side where it's dragged.
const SKILL_ICON: (Vec2, f32) = (Vec2::new(6.0, 5.0), 39.0);
/// A slot's well, inside the button frame's 4 px: a spell's framed icon fills it, its copper
/// corners against the frame.
const SKILL_WELL: (Vec2, Vec2) = (Vec2::new(4.0, 4.0), Vec2::new(43.0, 41.0));
/// A spell's picture is its 49 px icon, framed, in the corner of a 64 px texture.
const SPELL_ICON: (f32, f32) = (0.0, 49.0);
/// Each slot's key, on a cap in its well's bottom left corner; the letter's own top bearing
/// sits it `KEY_RAISE` low.
const SKILL_KEYS: [&str; QUICK] = ["Q", "W", "E", "R", "T"];
const KEY_CAP: f32 = 14.0;
const KEY_PX: f32 = 12.0;
const KEY_RAISE: f32 = -1.0;
/// A spell gone off darkens its slots' wells, the dark draining down from the top until it can
/// go again; a wait of `COOL_COUNT_MS` or more counts down its seconds over it.
const COOL_COUNT_MS: f64 = 3000.0;
const COOL_SHADE: [f32; 4] = [0.0, 0.0, 0.0, 0.65];
const COOL_PX: f32 = 18.0;
/// A spell's picture, 50 px a side.
const SPELL_CELL: f32 = 50.0;
/// The spells a clicked slot can take, rising from it edge to edge, at most `CHOOSER_COLUMNS`
/// a row, the first nearest the slot.
const CHOOSER_COLUMNS: usize = 6;
const CHOOSER_PAD: f32 = 3.0;
/// `Dialog9`'s boxes under `163-1160` to `163-1165` are 33 px inside, 2 px right of the control.
const PAGE_ICON: (Vec2, f32) = (Vec2::new(2.0, 0.0), 33.0);
/// `CDlgQuery_Skill::Show`: the top box's lines, 30 px in, 5 down, 23 apart.
const SKILL_INFO: Vec2 = Vec2::new(30.0, 5.0);
const SKILL_INFO_LINE: f32 = 23.0;
const CELL: f32 = 43.0;
/// The bag picture's 40 px frames start 2 px right of and 1 px above its grid control.
const FRAME: Vec2 = Vec2::new(2.0, -1.0);
/// Item icons are 64 × 64, shown at this size inside a 40 px frame.
const ICON: f32 = 36.0;
const WHITE: [f32; 4] = [1.0; 4];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
/// The attribute panel's lines.
const LINE: f32 = 16.0;
const TIP_PX: f32 = 14.0;
const TIP_LINE: f32 = 16.0;
const TIP_TEXT: Vec2 = Vec2::new(165.0, 800.0);
/// `CMyShellDlg::ShowMagicTip` as `ShowMsgDlg` calls it: 12 px white text wrapped at 30 half-
/// width characters (180 px), 5 px in from a `0xffcccccc` frame whose bottom is 42 px over
/// the mouse.
const MAGIC_TIP_PX: f32 = 12.0;
const MAGIC_TIP_LINE: f32 = 14.0;
const MAGIC_TIP_WRAP: f32 = 180.0;
const MAGIC_TIP_PAD: f32 = 5.0;
const MAGIC_TIP_FRAME: [f32; 4] = [0.8, 0.8, 0.8, 1.0];
/// Figure's feet on the equipment page, between the slot columns.
const FIGURE_X: f32 = 100.0;
/// `Main3_RoleBG` (204 × 507) has room for far more lines than we have, so the attribute panel
/// shows these bands of it, top to bottom: the header and first block, the first gold rule
/// (row 122), the second block's top, the second rule (row 414), and the third block with the
/// bottom edge. GUI.ini's blocks move up to match (see `Ui::new`), and the panel is 402 tall.
const ATTR_BANDS: [(f32, f32); 5] = [(0.0, 70.0), (118.0, 126.0), (126.0, 353.0), (410.0, 418.0), (418.0, 507.0)];
/// Windows that move together; the rest stay put.
/// The bar's buttons, out of it: a row the grip on its left moves (window `0-menu`). The buttons
/// are 50 px apart as on the bar; their pictures are 51 × 49 whatever their controls' sizes.
const MENU: [&str; 7] = ["130-1503", "130-1007", "130-1009", "130-1010", "130-1011", "130-1006", "130-1024"];
const MENU_STEP: f32 = 50.0;
const MENU_H: f32 = 49.0;
/// The button row and the skill row start docked at the bottom centre, `ROWS_BOTTOM` above the
/// edge, the buttons on the skills with the grips one over the other and the brass edge between
/// them shared, as along a row. Dragged, a row keeps off the other; within `ROW_SNAP` of where
/// it docks (over or under the other, or at the bottom centre) it's pulled there, and let go it
/// springs in. Dragged with the right button, the rows go together. Pushed against the other,
/// a row stays on the side it came from until the mouse is clear across.
const ROWS: [&str; 2] = ["menu", "skills"];
const ROW_STEP: f32 = MENU_H - 1.0;
const ROWS_BOTTOM: f32 = XP_BAR_HEIGHT + 4.0;
const ROW_SNAP: f32 = 32.0;
/// A row that has to jump (to the other side of the other row, say) glides there instead,
/// easing out without overshoot; this fast, per second.
const ROW_GLIDE: f32 = 16.0;
const GROUPS: [(&str, &[&str]); 6] = [
    ("131", &["131", "132", "135", "163", "451"]),
    ("153", &["153"]),
    ("137", &["137"]),
    ("2232", &["2232"]),
    ("menu", &["menu"]),
    ("skills", &["skills"]),
];
/// `CDlgXp::SetReborn`: Revive and Revive Here, 50 px each, 18 px in from a 118 px window
/// 118 px from the right and 223 px from the bottom.
const REVIVE: [(&str, &str, f32); 2] = [("xpskilltype0", "revive", 18.0), ("xpskilltype5", "revive here", 68.0)];
const REVIVE_AT: Vec2 = Vec2::new(118.0, 223.0);
/// `CDlgTrade`'s grids: 4 × 5 cells.
const TRADE_COLUMNS: usize = 4;
pub const TRADE_SLOTS: usize = 20;
/// A new whisper window opens this far down and right of the last.
const WHISPER_STEP: Vec2 = Vec2::new(24.0, 24.0);
const WHISPER_LINES: usize = 100;
/// `StrRes.ini`: "[System]", "Select a player to trade."
const SYSTEM_TAG: u32 = 100006;
pub const PICK_TRADER: u32 = 10065;
/// "wants to trade with you."
pub const TRADE_ASKED: u32 = 10000;
/// Minimap framed by SmallwindowBG.dds (399 × 246 content, 8 px edge, 15 px corner).
const MINIMAP_MAX: f32 = 160.0;
const MINIMAP_MARGIN: f32 = 4.0;
const MINIMAP_MAX_ZOOM: u8 = 3;
const MINIMAP_MAX_SCALE: f32 = 4.0;
const FRAME_CONTENT: Vec2 = Vec2::new(399.0, 246.0);
const FRAME_EDGE: f32 = 8.0;
const FRAME_CORNER: f32 = 15.0;
/// The chat floats over the life orb, `CHAT_ORB_GAP` above it: its bar (window `0-145`),
/// `CHAT_BAR` in size, opens on Enter and stays open, sending line after line, until Escape or a
/// click elsewhere; the messages, `CHAT_X` in and `CHAT_W` wide at most, stand on it, as many
/// as the slider beside them asks for, or at least `CHAT_LINES_OPEN` while the bar is open,
/// and a wheel over them goes back through the rest. In the bar: the channel
/// (`145-1094`, its list `174` rising from it), the line typed (`145-1542`) and the emotes
/// (`145-1096`, their panel over the bar's right end). A line starting `@name` is whispered to
/// them; after `@`, the names last whispered to are offered, and Tab takes the first, as it
/// otherwise takes the next channel.
const CHAT_X: f32 = 2.0;
/// The orbs a little over their pictures' size, as big beside the rows as when they were made.
const ORB_SCALE: f32 = 1.18;
const XP_BAR_HEIGHT: f32 = 10.0;
const CHAT_W: f32 = 420.0;
const CHAT_BAR: Vec2 = Vec2::new(360.0, 24.0);
const CHAT_ORB_GAP: f32 = 6.0;
const CHAT_LINE: f32 = PX + 2.0;
const CHAT_LINES_OPEN: usize = 16;
/// `CDlgGameMsgPrefix` (window 357), standing on the bar: its `Slider0` handle runs 300 px down
/// from the window's top, and the messages show `(300 - handle) / (font size + 2) + 1` lines;
/// it starts 5 lines and 10 px above the bottom.
const CHAT_SLIDER: f32 = 300.0;
const CHAT_SLIDER_START: f32 = CHAT_SLIDER - 5.0 * PX - 10.0;
const CHANNEL_STEP: f32 = 22.0;
const WHISPER_OFFERED: usize = 5;
const WHISPER_KEPT: usize = 16;
/// `CDlgTalkAct` (window 274) under `CDlgEmotionAndAct`'s tabs (window 367): `ani/
/// emotionico.ani` icons, 20 px, 8 to a row and 20 px down, 48 to a page, each frame
/// `TimeGet() / 300`. A row spreads over the dialog's width, `(width / 8 - 20) / 2` px either
/// side of each icon.
const EMOTION: f32 = 20.0;
const EMOTION_PAGE: usize = 48;
/// `Action_DialogActBG`'s picture (227 × 152 of its texture) sits 20 px under the tabs,
/// stretched 30 px wider (`CDlgEmotionAndAct::ShowBg`) to take all four. GUI.ini's 226 px
/// window 274 would bunch the icons and pager to its left, so they spread over this instead.
const EMOTION_BG: Vec2 = Vec2::new(227.0, 152.0);
const EMOTION_W: f32 = EMOTION_BG.x + 30.0;
// CDlgAct::OnActBtn1 through OnActBtn10, in Action_Act0Btn through Action_Act9Btn order.
const ACTIONS: [(&str, u32); 10] = [
    ("140-1536", 230),
    ("140-1537", 210),
    ("140-1538", 170),
    ("140-1539", 150),
    ("140-1540", 160),
    ("140-1541", 270),
    ("140-1088", 1),
    ("140-1726", 190),
    ("140-1090", 200),
    ("140-1091", crate::hero::SIT),
];
const CHAT_MAX_MESSAGES: usize = 200;
/// Emote `n` in a line is the character `EMOTE + n`, from Unicode's private use area.
const EMOTE: u32 = 0xE000;
/// `CDlgTalk::OnInitDialog`'s limit for `145-1542`: `0x58`.
const CHAT_MSG_LIMIT: usize = 88;
/// `CSayHello::ShowWords`: shown 6000 ms (`0x176f`), wrapped at 130 px (`0x82`); the picture
/// 100 px over the zoomed head, `DialogL` at x or `DialogR` 170 px left of it, the lines 12 px
/// in and 8 px down, one font size apart.
const BUBBLE_MS: f64 = 6000.0;
const BUBBLE_WRAP_W: f32 = 130.0;
const BUBBLE_Y: f32 = -100.0;
const BUBBLE_LEFT_X: f32 = -170.0;
const BUBBLE_TEXT_PAD: Vec2 = Vec2::new(12.0, 8.0);
/// `CGameMsgUnit::Show` segment colours (`0xb8`, `0xc0`, `0xc4`, `0xffff00ff`, `CGameMsg` default `0xffffff00`).
const MSG_TAG: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const MSG_SELF: [f32; 4] = [1.0, 0.0, 1.0, 1.0];
const MSG_LINK: [f32; 4] = [0xAA as f32 / 255.0, 1.0, 0xAA as f32 / 255.0, 1.0];
const MSG_BODY: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// `CDlgExitGameConfirm` (window 454): its buttons' `CMyButton::Init` pictures, and the
/// `454-3012` line, StrRes.ini's 11000 in GUI.ini's 14 px `0xffffff00`.
const EXIT_BUTTONS: [(&str, &str); 4] = [
    ("454-1669", "retent_exityxbtn"),
    ("454-1672", "retent_retbtn"),
    ("454-3013", "retent_huabaolgbtn"),
    ("454-1671", "retent_contbtn"),
];
const EXIT_TEXT: &str = "What would you like to do now?";

/// Quality name, tip colour (`CItem::GetTipNameColor`), and slot animation (`CItem::GetActType`).
fn quality(id: u32) -> Option<(&'static str, [f32; 4], &'static str)> {
    if id >= 1_000_000 || (700_000..=800_000).contains(&id) || (350..=389).contains(&(id / 1000)) {
        return None;
    }
    Some(match id % 10 {
        6 => ("Refined", [0.369, 0.529, 0.792, 1.0], "royalbluelight"),
        7 => ("Unique", [0.0, 1.0, 0.0, 1.0], "bluelight"),
        8 => ("Elite", [0.910, 0.016, 0.992, 1.0], "redlight"),
        9 => ("Super", [0.922, 0.898, 0.498, 1.0], "firelight"),
        _ => return None,
    })
}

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
pub(crate) const GEAR: [(Gear, &str); net::WORN_SLOTS] = [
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
            111..=119 | 123 | 141..=145 => Gear::Head,
            120..=121 => Gear::Neck,
            150..=152 => Gear::Ring,
            130..=139 => Gear::Body,
            160 => Gear::Boots,
            900 | 1050..=1059 => Gear::Left,
            350..=370 => Gear::RightAccessory,
            380 => Gear::LeftAccessory,
            400..=699 => Gear::Right,
            _ => return None,
        })
    }

    // C3DRole::GetWeaponActionData keys ordinary pairs by the two weapon families.
    pub fn dual_stance(right: u32, left: u32) -> Option<u32> {
        Some(match (right / 1000, left / 1000) {
            (right @ 410..=499, left @ 410..=499) => 600 + right / 10 % 10 * 10 + left / 10 % 10,
            (601, 601) => 672,
            (610, 610) => 673,
            (611, 612) => 674,
            (613, 613) => 676,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Bag(usize),
    Worn(Gear),
}

#[derive(Clone, Copy)]
pub struct Inventory {
    pub bag: [Option<Stack>; BAG],
    pub worn: [Option<Stack>; GEAR.len()],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stack {
    pub id: u32,
    pub amount: u32,
}

impl Inventory {
    /// Bag and worn slots as the server keeps them.
    pub fn stacks(&self) -> (Vec<Option<net::Stack>>, Vec<Option<net::Stack>>) {
        let out = |slots: &[Option<Stack>]| slots.iter().map(|s| s.map(|s| [s.id, s.amount])).collect();
        (out(&self.bag), out(&self.worn))
    }

    /// Takes the slots the server kept, if it kept any.
    pub fn restore(&mut self, bag: &[Option<net::Stack>], worn: &[Option<net::Stack>]) {
        if bag.is_empty() && worn.is_empty() {
            return;
        }
        let stack = |s: &Option<net::Stack>| s.map(|[id, amount]| Stack { id, amount });
        self.bag = std::array::from_fn(|i| bag.get(i).and_then(stack));
        self.worn = std::array::from_fn(|i| worn.get(i).and_then(stack));
    }

    pub fn worn(&self, g: Gear) -> Option<u32> {
        self.worn[g as usize].map(|s| s.id)
    }

    fn get(&self, s: Spot) -> Option<Stack> {
        match s {
            Spot::Bag(i) => self.bag[i],
            Spot::Worn(g) => self.worn[g as usize],
        }
    }

    fn set(&mut self, s: Spot, stack: Option<Stack>) {
        match s {
            Spot::Bag(i) => self.bag[i] = stack,
            Spot::Worn(g) => self.worn[g as usize] = stack,
        }
    }

    pub fn arrows(&self) -> Option<Stack> {
        self.worn[Gear::Left as usize].filter(|s| is_arrow(s.id))
    }

    pub fn spend_arrow(&mut self) {
        let slot = &mut self.worn[Gear::Left as usize];
        if let Some(stack) = slot.as_mut().filter(|s| is_arrow(s.id)) {
            stack.amount -= 1;
            if stack.amount == 0 {
                *slot = None;
            }
        }
    }

    /// Swaps two places, returning an incompatible offhand to the bag when the main hand changes.
    fn swap(&mut self, a: Spot, b: Spot) -> bool {
        let fits = |s: Spot, stack: Option<Stack>| match (s, stack.map(|stack| stack.id)) {
            (Spot::Worn(Gear::Left), Some(id)) => matches!(Gear::of(id), Some(Gear::Left | Gear::Right)),
            (Spot::Worn(Gear::Right), Some(id)) if id / 1000 == 612 => false,
            (Spot::Worn(g), Some(id)) => Gear::of(id) == Some(g),
            _ => true,
        };
        let (x, y) = (self.get(a), self.get(b));
        if a == b || !fits(a, y) || !fits(b, x) {
            return false;
        }
        let mut next = *self;
        next.set(a, y);
        next.set(b, x);
        if let Some(left) = next.get(Spot::Worn(Gear::Left)) {
            let right = next.worn(Gear::Right);
            let moving_left = matches!(a, Spot::Worn(Gear::Left)) || matches!(b, Spot::Worn(Gear::Left));
            let incompatible = if is_arrow(left.id) || right.is_some_and(is_bow) {
                is_arrow(left.id) != right.is_some_and(is_bow)
            } else {
                Gear::of(left.id) == Some(Gear::Right)
                    && !right.is_some_and(|r| Gear::dual_stance(r, left.id).is_some())
                    && (moving_left || right.is_some() || left.id / 1000 == 612)
            };
            if incompatible {
                if moving_left {
                    return false;
                }
                let Some(free) = next.bag.iter_mut().find(|slot| slot.is_none()) else {
                    return false;
                };
                *free = Some(left);
                next.set(Spot::Worn(Gear::Left), None);
            }
        }
        *self = next;
        true
    }
}

#[cfg(test)]
mod inventory_tests {
    use super::*;

    fn stack(id: u32) -> Option<Stack> {
        Some(Stack { id, amount: 1 })
    }

    #[test]
    fn replacing_a_dual_wield_pair_respects_bag_capacity() {
        let mut inv = Inventory { bag: [stack(500209); BAG], worn: [None; GEAR.len()] };
        let right = Spot::Worn(Gear::Right);
        let left = Spot::Worn(Gear::Left);
        inv.set(right, stack(420309));
        inv.set(Spot::Bag(0), stack(410209));

        assert!(inv.swap(Spot::Bag(0), left));
        assert!(!inv.swap(Spot::Bag(1), left));
        assert_eq!(inv.get(left), stack(410209));
        assert_eq!(inv.bag[1], stack(500209));

        inv.bag[0] = stack(1000000);
        let full_bag = inv.bag;
        assert!(!inv.swap(Spot::Bag(1), right));
        assert_eq!(inv.bag, full_bag);
        assert_eq!(inv.get(right), stack(420309));
        assert_eq!(inv.get(left), stack(410209));

        inv.bag[0] = None;
        assert!(inv.swap(Spot::Bag(1), right));
        assert_eq!(inv.get(right), stack(500209));
        assert_eq!(inv.get(left), None);
        assert_eq!(inv.bag[0], stack(410209));
        assert_eq!(inv.bag[1], stack(420309));
    }

    #[test]
    fn arrows_require_a_bow_and_keep_their_count_when_moved() {
        let ammo = Spot::Bag(0);
        let bow = Spot::Bag(1);
        let sword = Spot::Bag(2);
        let left = Spot::Worn(Gear::Left);
        let right = Spot::Worn(Gear::Right);
        let mut inv = Inventory { bag: [None; BAG], worn: [None; GEAR.len()] };
        inv.set(ammo, Some(Stack { id: 1050000, amount: 2 }));
        inv.set(bow, stack(500209));
        inv.set(sword, stack(420309));
        assert!(!inv.swap(ammo, left));
        assert!(inv.swap(bow, right));
        assert!(inv.swap(ammo, left));
        inv.spend_arrow();
        assert!(inv.swap(sword, right));
        assert_eq!(inv.get(left), None);
        assert_eq!(inv.get(ammo), stack(1050000));
        assert!(inv.swap(sword, right));
        assert!(inv.swap(ammo, left));
        inv.spend_arrow();
        assert_eq!(inv.arrows(), None);
    }

    #[test]
    fn rows_keep_apart_and_spring_onto_each_other() {
        let Some(mut game) = crate::test_game() else { return };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        let (menu, skills) = (ui.row_home("menu"), ui.row_home("skills"));
        assert_eq!(skills.y - menu.y, ROW_STEP);

        // Pushed up into the buttons, the skills stay under them.
        assert!(ui.row_offset("skills", Vec2::new(0.0, -30.0), Vec2::ZERO).y >= 0.0);

        // Let go near the skills, wherever they are, the buttons seat on them.
        let away = Vec2::new(200.0, -300.0);
        ui.offsets.insert("skills", away);
        let near = ui.row_offset("menu", away + Vec2::new(12.0, -9.0), Vec2::ZERO);
        ui.offsets.insert("menu", near);
        ui.settle = ui.row_dock("menu", near).map(|dock| ("menu", dock, Vec2::ZERO));
        assert!(ui.settle.is_some());
        let mut frames = 0;
        while ui.settle.is_some() && frames < 200 {
            frames += 1;
            ui.settle_row(0.016);
        }
        assert_eq!(ui.offsets["menu"], away);
    }

    #[test]
    fn a_row_never_lands_on_the_other_even_against_the_edge() {
        let Some(mut game) = crate::test_game() else { return };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        // The buttons down at the very bottom, the skills dragged all round them.
        ui.offsets.insert("skills", Vec2::new(0.0, -400.0));
        ui.offsets.insert("menu", ui.on_screen("menu", Vec2::new(0.0, 500.0)));
        for x in (-300..=300).step_by(7) {
            for y in (-120..=60).step_by(5) {
                let want = ui.offsets["menu"] + Vec2::new(x as f32, y as f32 - 100.0);
                let skills = ui.row_offset("skills", want - ui.row_home("skills") + ui.row_home("menu"), ui.offsets["skills"]);
                assert!(!ui.rows_overlap("skills", skills), "{x},{y}");
                ui.offsets.insert("skills", skills);
            }
        }
    }

    #[test]
    fn a_row_held_on_the_other_stays_put_and_glides_when_it_crosses() {
        let Some(mut game) = crate::test_game() else { return };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        ui.offsets.insert("menu", Vec2::new(0.0, -300.0));
        ui.offsets.insert("skills", Vec2::ZERO);
        let grip = ui.at("0-skills").unwrap() + Vec2::splat(5.0);
        ui.hot = vec![("0-skills".into(), grip - 5.0, Vec2::new(Grip::STEP, MENU_H), false)];
        ui.mouse = grip;
        assert!(ui.press() == Hit::Handled);

        // Wobbling about the buttons' middle from below, the skills stay under them.
        let middle = ui.at("0-menu").unwrap().y + MENU_H / 2.0 - ui.row_home("skills").y + grip.y;
        for wobble in [-6.0, 6.0, -10.0, 10.0, -3.0, 3.0] {
            ui.mouse = Vec2::new(grip.x, middle + wobble);
            ui.follow_mouse(0.016);
            assert!(ui.at("0-skills").unwrap().y > ui.at("0-menu").unwrap().y, "{wobble}");
        }
        // Clear across, they glide over, not jump.
        ui.mouse.y -= 150.0;
        ui.follow_mouse(0.016);
        let target = ui.row_target;
        assert_ne!(ui.offsets["skills"], target);
        for _ in 0..100 {
            ui.follow_mouse(0.016);
        }
        assert_eq!(ui.offsets["skills"], target);
        assert!(ui.at("0-skills").unwrap().y < ui.at("0-menu").unwrap().y);
    }

    #[test]
    fn an_emote_code_is_one_character_and_the_chat_stays_open_after_sending() {
        let mut line = TextInput::new(CHAT_MSG_LIMIT);
        line.insert("a\u{E005}b");
        line.left();
        line.left();
        assert_eq!(line.cursor, 1);
        line.right();
        assert_eq!(line.cursor, 4);
        line.end();
        line.backspace();
        line.backspace();
        assert_eq!(line.text, "a");

        let Some(mut game) = crate::test_game() else { return };
        let ui = &mut game.ui;
        ui.focus_chat();
        ui.chat_text("selam");
        assert!(ui.chat_key(KeyCode::Enter, "Hero", 0.0));
        assert!(ui.chat_focused());
        assert!(!ui.chat_key(KeyCode::Enter, "Hero", 0.0));
        assert!(!ui.chat_focused());
    }

    #[test]
    fn a_spell_going_off_flashes_its_slots() {
        let Some(mut game) = crate::test_game() else { return };
        let ui = &mut game.ui;
        let id = ui.quick[2].unwrap();
        ui.cast(id, 500.0, 4000.0);
        ui.quick.swap(0, 2);
        assert_eq!(ui.casts.get(&ui.quick[0].unwrap()), Some(&(500.0, 4000.0)));
        assert!(!ui.casts.contains_key(&ui.quick[2].unwrap()));
    }

    #[test]
    fn rows_dock_either_way_round_and_move_together_by_the_right_button() {
        let Some(mut game) = crate::test_game() else { return };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        let away = Vec2::new(-200.0, -300.0);
        ui.offsets.insert("menu", away);
        // The skills over the buttons, their grips lined up.
        let over = away - Vec2::new(0.0, 2.0 * ROW_STEP);
        assert_eq!(ui.row_dock("skills", over + Vec2::new(9.0, -7.0)), Some(over));
        ui.offsets.insert("skills", over);

        let grip = ui.at("0-skills").unwrap() + Vec2::splat(5.0);
        ui.hot = vec![("0-skills".into(), grip - 5.0, Vec2::new(Grip::STEP, MENU_H), false)];
        ui.mouse = grip;
        assert!(ui.press_rows());
        ui.mouse += Vec2::new(150.0, 60.0);
        ui.follow_mouse(0.016);
        ui.release_rows();
        assert_eq!(ui.offsets["menu"], away + Vec2::new(150.0, 60.0));
        assert_eq!(ui.offsets["skills"], over + Vec2::new(150.0, 60.0));
    }

    #[test]
    fn spells_go_in_slots_from_the_skill_page_and_the_chooser() {
        let Some(mut game) = crate::test_game() else { return };
        let (ui, hero) = (&mut game.ui, &game.hero);
        let (first, last) = (ui.quick[0].unwrap(), hero.skills.last().unwrap().id);
        assert!(!ui.quick.contains(&Some(last)));
        let cell = Vec2::splat(40.0);
        ui.hot = vec![
            (format!("spell {last}"), Vec2::ZERO, cell, false),
            ("quick 0".into(), Vec2::splat(100.0), cell, false),
        ];

        // Dragged off the page onto a slot.
        ui.mouse = Vec2::splat(1.0);
        assert!(ui.press() == Hit::Handled);
        ui.mouse = Vec2::splat(101.0);
        assert!(ui.release(hero) == Hit::Handled);
        assert_eq!(ui.quick[0], Some(last));

        // A click on the slot opens its chooser; a spell there takes the slot.
        assert!(ui.press() == Hit::Handled);
        assert!(ui.release(hero) == Hit::Click);
        assert_eq!(ui.chooser, Some(0));
        ui.hot.push((format!("choose {first}"), Vec2::splat(200.0), cell, true));
        ui.mouse = Vec2::splat(201.0);
        assert!(ui.press() == Hit::Click);
        assert_eq!((ui.quick[0], ui.chooser), (Some(first), None));

        // Open, the chooser stays open through a click elsewhere.
        ui.chooser = Some(0);
        ui.mouse = Vec2::splat(900.0);
        assert!(ui.press() == Hit::Missed);
        assert_eq!(ui.chooser, Some(0));
        ui.release(hero);
        ui.chooser = None;

        // Let go off every window, a slot keeps its spell.
        ui.hot.truncate(2);
        ui.mouse = Vec2::splat(101.0);
        assert!(ui.press() == Hit::Handled);
        ui.mouse = Vec2::splat(500.0);
        ui.release(hero);
        assert_eq!(ui.quick[0], Some(first));

        // An empty slot opens its chooser as a full one does.
        ui.quick[0] = None;
        ui.mouse = Vec2::splat(101.0);
        assert!(ui.press() == Hit::Handled);
        assert!(ui.release(hero) == Hit::Click);
        assert_eq!(ui.chooser, Some(0));
    }

    #[test]
    fn equipment_moves_require_the_class_rank_and_level() {
        let Some(mut game) = crate::test_game() else { return };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let bag = Spot::Bag(0);
        let body = Spot::Worn(Gear::Body);
        let armor = stack(131159);
        let coat = ui.inv.get(body);
        ui.inv.set(bag, armor);
        ui.hot = vec![
            ("bag 0".into(), Vec2::ZERO, Vec2::splat(40.0), false),
            ("135-1678".into(), Vec2::splat(50.0), Vec2::splat(40.0), false),
        ];

        hero.level = 125;
        assert!(ui.use_item(hero) == Hit::Handled);
        hero.profession = ui.profession("Gold Warrior").unwrap();
        assert!(ui.use_item(hero) == Hit::Handled);
        hero.profession = ui.profession("Warrior Master").unwrap();
        hero.level = 124;
        assert!(ui.press() == Hit::Handled);
        ui.mouse = Vec2::splat(51.0);
        assert!(ui.release(hero) == Hit::Handled);
        assert_eq!(ui.inv.get(bag), armor);
        assert_eq!(ui.inv.get(body), coat);

        hero.level = 125;
        ui.mouse = Vec2::ZERO;
        assert!(ui.press() == Hit::Handled);
        ui.mouse = Vec2::splat(51.0);
        assert!(ui.release(hero) == Hit::Gear);
        assert_eq!(ui.inv.get(body), armor);
        assert_eq!(ui.inv.get(bag), coat);
        assert_eq!(ui.profession_name(hero.profession), "WarriorMaster");
    }

    #[test]
    fn taoist_branches_share_general_gear_and_keep_branch_requirements() {
        assert!(Profession(100).meets(190));
        assert!(Profession(135).meets(190));
        assert!(Profession(143).meets(143));
        assert!(!Profession(142).meets(143));
        assert!(!Profession(135).meets(143));
        assert!(!Profession(75).meets(190));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    System,
    Talk,
    Whisper,
    Team,
    Guild,
    Clan,
    Broadcast,
    World,
}

/// `CMenuTalk` (window `174`) buttons, their labels, and `StrRes.ini` channel tags.
const CHANNELS: [(Channel, &str, &str, &str); 7] = [
    (Channel::Talk, "174-1182", "Konuş", "[Talk]"),
    (Channel::Whisper, "174-1183", "Fısılda", "[Whisper]"),
    (Channel::Team, "174-1184", "Takım", "[Team]"),
    (Channel::Guild, "174-1546", "Lonca", "[Guild]"),
    (Channel::Clan, "174-1550", "Klan", "[Clan]"),
    (Channel::Broadcast, "174-1549", "Duyuru", "[Broadcast]"),
    (Channel::World, "174-2444", "Dünya", "[World]"),
];

impl Channel {
    fn label(self) -> &'static str {
        CHANNELS.iter().find(|(c, ..)| *c == self).map_or("", |(_, _, l, _)| *l)
    }

    fn tag(self) -> &'static str {
        CHANNELS.iter().find(|(c, ..)| *c == self).map_or("[Talk]", |(_, _, _, t)| *t)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum ChatFocus {
    None,
    Message,
    /// A whisper window's line.
    Whisper(usize),
    TradeSilver,
    NpcInput,
}

struct NpcDialogUi {
    dialog: net::NpcDialog,
    input: TextInput,
}

pub enum ShopAct {
    Buy { npc: u32, item: u32 },
    Sell { npc: u32, slot: usize },
}

/// `CDlgNpcBuy` (window 152): 4 × 5 grid, 20 items per page.
const SHOP_COLS: usize = 5;
const SHOP_SLOTS: usize = 20;

struct ShopUi {
    npc: u32,
    items: Vec<u32>,
    page: usize,
    selling: bool,
}

/// `CDlgTrade` (window 137).
pub struct Trade {
    name: String,
    level: u32,
    /// The bag slots put in, and what the other put in.
    pub offered: Vec<usize>,
    theirs: Vec<Stack>,
    agreed: bool,
    they_agreed: bool,
    silver: u32,
    their_silver: u32,
    silver_input: TextInput,
    pending_silver: bool,
    revision: u64,
}

/// What the trade window asks of the server.
pub enum TradeAct {
    Offer(usize),
    Silver(u32),
    Agree(u64),
    Cancel,
}

struct TeamRequest {
    id: u32,
    name: String,
    invite: bool,
}

/// A `Chat.dll` whisper window (`CHATGUI.ini` window 2232) with one hero.
struct Whisper {
    name: String,
    level: Option<u32>,
    /// Who said what, oldest first.
    lines: Vec<(String, String)>,
    input: TextInput,
    offset: Vec2,
}

#[derive(Clone)]
pub(crate) struct TextInput {
    pub(crate) text: String,
    pub(crate) cursor: usize,
    limit: usize,
}

impl TextInput {
    pub(crate) fn new(limit: usize) -> Self {
        Self { text: String::new(), cursor: 0, limit }
    }

    pub(crate) fn insert(&mut self, s: &str) {
        let mut count = self.text.chars().count();
        for ch in s.chars() {
            if ch.is_control() || count >= self.limit {
                continue;
            }
            self.text.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
            count += 1;
        }
    }

    /// Where the character at `i` ends.
    fn next(text: &str, i: usize) -> usize {
        text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
    }

    /// Where the character ending at `i` starts.
    fn prev(text: &str, i: usize) -> usize {
        text[..i].char_indices().next_back().map_or(0, |(j, _)| j)
    }

    pub(crate) fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = Self::prev(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
    }

    pub(crate) fn delete(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = Self::next(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
    }

    pub(crate) fn left(&mut self) {
        if self.cursor > 0 {
            self.cursor = Self::prev(&self.text, self.cursor);
        }
    }

    pub(crate) fn right(&mut self) {
        if self.cursor < self.text.len() {
            self.cursor = Self::next(&self.text, self.cursor);
        }
    }

    pub(crate) fn home(&mut self) {
        self.cursor = 0;
    }

    pub(crate) fn end(&mut self) {
        self.cursor = self.text.len();
    }

    pub(crate) fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }
}

struct ChatMessage {
    channel: Channel,
    sender: String,
    target: String,
    body: String,
}

/// A run of chat text in one colour, or an emotion icon.
enum Piece {
    Text([f32; 4], String),
    Emotion(usize),
}

/// What a click on the interface did.
#[derive(PartialEq)]
pub enum Hit {
    Missed,
    Handled,
    Click,
    ToggleRun,
    Gear,
    Potion(usize),
    Gesture(u32),
    /// Clicking an XP skill icon on `CDlgXp` (`0-189`).
    XpSpell(u32),
    /// A revive button: Revive Here if true.
    Revive(bool),
    /// A minimap point to go to; `true` to jump there (Ctrl).
    Walk(Vec2, bool),
    Drop(usize),
    Quit,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Role,
    Equipment,
    Skill(SkillPage),
}

/// `CDlgQuery_Skill` (window 163): the tab, the first of its spells in the six rows, and
/// which of them the top box tells of.
#[derive(Clone, Copy, PartialEq)]
struct SkillPage {
    tab: Tab,
    top: usize,
    chosen: Option<usize>,
}

/// `CDlgQuery_Skill`'s tabs: kung fu (`Button200`), magic (`Button201`), XP skills (`Button202`).
const SKILL_TABS: [(&str, &str, Tab); 3] =
    [("163-1172", "button200", Tab::KungFu), ("163-1173", "button201", Tab::Magic), ("163-1174", "button202", Tab::Xp)];
const SKILL_ROWS: usize = 6;

#[derive(Clone, Copy)]
enum ActionPanel {
    Actions,
    Emoticons(usize),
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
    pub magics: HashMap<u32, Magic>,
    /// The spells in the skill row.
    pub quick: [Option<u32>; QUICK],
    /// The slot whose spell chooser is open.
    chooser: Option<usize>,
    /// A spell under the mouse button, and the slot it was taken from.
    held: Option<(u32, Option<usize>)>,
    controls: HashMap<String, Control>,
    pictures: HashMap<String, Vec<String>>,
    icons: HashMap<String, Vec<String>>,
    slot_fx: HashMap<String, Vec<String>>,
    hero_icon: Option<String>,
    dialog_bubble: Vec<String>,
    arrow_icon: Option<String>,
    arrow_offset: Vec2,
    emotions: Vec<Vec<String>>,
    professions: HashMap<Profession, String>,
    /// `StrRes.ini`'s lines by number, in the pack's Turkish where it has them.
    strings: HashMap<u32, String>,
    pub items: HashMap<u32, Item>,
    pub inv: Inventory,
    pub silver: u32,
    pub(crate) font: Font,
    title: Font,
    pill: Pill,
    /// The character window's title plate (`OpenHole_EquipOutBG`).
    sheet_plate: Plate,
    orbs: Orbs,
    xp_well: tq::tex::Rgba,
    menu_grip: Grip,
    skill_slot: tq::tex::Rgba,
    screen: Vec2,
    pub mouse: Vec2,
    /// Pixels to a unit: see `crate::ui_scale`.
    pub scale: f32,
    minimap_open: bool,
    minimap_zoom: u8,
    minimap_inner: Vec2,
    minimap_origin: Vec2,
    minimap_scale: f32,
    bag: bool,
    sheet: Option<Page>,
    offsets: HashMap<&'static str, Vec2>,
    moving: Option<(&'static str, Vec2)>,
    /// The rows are moving together, by the right button.
    together: bool,
    /// Where the dragged row is headed, and whether it's gliding there.
    row_target: Vec2,
    gliding: bool,
    /// When each slot's spell last went off, and when it can go again.
    pub(crate) casts: HashMap<u32, (f64, f64)>,
    /// A row springing to where it docks: its group, where, and its speed.
    settle: Option<(&'static str, Vec2, Vec2)>,
    last_draw: f64,
    down: Option<String>,
    drag: Option<Spot>,
    hot: Vec<(String, Vec2, Vec2, bool)>,
    chat_channel: Channel,
    chat_menu: bool,
    chat_input: TextInput,
    /// The names last whispered to, latest first.
    whispered: Vec<String>,
    chat_focus: ChatFocus,
    chat_messages: Vec<ChatMessage>,
    pub chat_bubble: Option<(String, f64)>,
    /// Lines sent and not yet handed to the server: channel, whom to, what.
    pub said: Vec<(u8, String, String)>,
    chat_scroll: usize,
    chat_log_rect: Option<(Vec2, Vec2)>,
    chat_slider: f32,
    slider_grab: f32,
    action_panel: Option<ActionPanel>,
    exit: bool,
    /// Dead long enough to rise: the revive buttons show.
    pub revive: bool,
    pub trade: Option<Trade>,
    pub trade_acts: Vec<TradeAct>,
    /// The Trade button is waiting for a hero to be clicked.
    pub picking_trader: bool,
    pub picking_team: Option<bool>,
    pub team_acts: Vec<net::TeamAction>,
    team_open: bool,
    team_self: u32,
    team: Vec<net::TeamMember>,
    team_selected: Option<u32>,
    team_settings: bool,
    team_rules: net::TeamRules,
    team_requests: Vec<TeamRequest>,
    whispers: Vec<Whisper>,
    /// The hero's name, for its own whispers.
    pub me: String,
    /// The whisper window being dragged.
    whisper_moving: Option<usize>,
    npc_dialog: Option<NpcDialogUi>,
    pub npc_replies: Vec<(u8, String)>,
    shop: Option<ShopUi>,
    pub shop_acts: Vec<ShopAct>,
}

impl Ui {
    pub fn new(vfs: &Vfs) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        let mut controls: HashMap<String, Control> = tq::ini(&read("ini/GUI.ini")?)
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
        // `Chat.dll`'s windows: its own GUI file, whose window numbers GUI.ini doesn't use.
        if let Some(data) = vfs.read("ini/CHATGUI.ini") {
            for (name, kv) in tq::ini(&data) {
                let n = |k: &str| kv.get(k).and_then(|v| v.parse().ok()).unwrap_or(0.0);
                let ani = kv.get("anisection").map(|s| s.to_ascii_lowercase());
                controls.entry(name).or_insert(Control { pos: Vec2::new(n("x"), n("y")), size: Vec2::new(n("w"), n("h")), base: 0, ani, stacked: false });
            }
        }
        let menu_w = Grip::STEP + (MENU.len() - 1) as f32 * MENU_STEP + 51.0;
        controls.insert("0-menu".into(), Control { pos: Vec2::ZERO, size: Vec2::new(menu_w, MENU_H), base: 0, ani: None, stacked: false });
        let skills_w = Grip::STEP + (QUICK - 1) as f32 * MENU_STEP + 51.0;
        controls.insert("0-skills".into(), Control { pos: Vec2::ZERO, size: Vec2::new(skills_w, MENU_H), base: 0, ani: None, stacked: false });
        // The chat's windows, bottom-left anchored (Base 8), placed in GUI.ini's 1024 × 768.
        let bar = Vec2::new(CHAT_X, 768.0 - kit::ORB_SIZE.y * ORB_SCALE - CHAT_ORB_GAP - CHAT_BAR.y);
        let slider = controls.get("0-357").map_or(0.0, |c| c.size.y);
        controls.entry("0-456".into()).and_modify(|c| {
            c.pos = Vec2::new(371.0, 198.0);
            c.base = 2;
        });
        let mut place = |key: &str, pos: Vec2, size: Option<Vec2>| {
            controls.entry(key.into()).and_modify(|c| {
                c.pos = pos;
                c.size = size.unwrap_or(c.size);
            });
        };
        // Leave room for the longer Turkish invitation button.
        place("141-1641", Vec2::new(80.0, 60.0), None);
        place("456-3023", Vec2::new(24.0, 19.0), None);
        place("456-1458", Vec2::new(24.0, 41.0), None);
        place("0-145", bar, Some(CHAT_BAR));
        place("145-1094", Vec2::new(1.0, 1.0), None);
        place("0-357", Vec2::new(0.0, bar.y - slider - 2.0), None);
        place("145-1096", Vec2::new(CHAT_BAR.x - 22.0, 3.0), None);
        place("0-174", bar + Vec2::new(2.0, 1.0 - CHANNELS.len() as f32 * CHANNEL_STEP), None);
        for (i, (_, key, ..)) in CHANNELS.iter().enumerate() {
            place(key, Vec2::new(0.0, (CHANNELS.len() - 1 - i) as f32 * CHANNEL_STEP), None);
        }
        // The emote panel's three windows, moved together so their bottom right is over the
        // bar's: tabs (`367`) at 574, 520, the panel 30 px under them, 152 px tall.
        let shift = bar + Vec2::new(CHAT_BAR.x - 4.0, -4.0) - Vec2::new(574.0 + EMOTION_W, 550.0 + EMOTION_BG.y);
        for key in ["0-367", "0-274", "0-140"] {
            controls.entry(key.into()).and_modify(|c| c.pos += shift);
        }
        for (key, y) in [("451-3039", 77.0), ("451-3040", 315.0)] {
            controls.entry(key.into()).and_modify(|c| c.pos.y = y);
        }
        // The pager centred on the widened emotion panel, as it is on the window.
        for key in ["274-1721", "274-1722"] {
            controls.entry(key.into()).and_modify(|c| c.pos.x += ((EMOTION_W - 226.0) / 2.0).floor());
        }
        if let Some(panel) = controls.get_mut("0-451") {
            panel.size.y = ATTR_BANDS.iter().map(|(a, b)| b - a).sum();
        }
        let items = tq::item::items(&read("ini/itemtype.dat")?)
            .into_iter()
            .map(|i| (i.id, i))
            .collect();
        let profession_data = read("ini/ProfessionalName.ini")?;
        let professions = String::from_utf8_lossy(&profession_data)
            .lines()
            .filter_map(|line| {
                let (id, names) = line.trim().split_once(',')?;
                let (name, _) = names.split_once(',')?;
                Some((Profession(id.parse().ok()?), name.to_owned()))
            })
            .collect();
        let mut pictures = tq::map::ani(&read("ani/Control.Ani")?);
        pictures.extend(tq::map::ani(&read("ani/Magic.Ani")?));
        // The trade window's picture is only in `Control1.Ani`; the whisper window's in `chat.ANI`.
        for extra in ["ani/Control1.Ani", "ani/chat.ANI"] {
            for (section, frames) in vfs.read(extra).map(|d| tq::map::ani(&d)).unwrap_or_default() {
                pictures.entry(section).or_insert(frames);
            }
        }
        // The plate's inside is 57..112 × 27..41, its words in the middle.
        let sheet_plate = pictures
            .get("openhole_equipoutbg")
            .and_then(|f| f.first())
            .and_then(|p| tq::tex::decode(&vfs.read(p)?).ok())
            .map(|img| Plate::new(&img, (57, 112), (27, 41), 4))
            .context("no character window picture")?;
        let bar = controls
            .get("0-130")
            .and_then(|c| c.ani.as_ref())
            .and_then(|a| pictures.get(a)?.first())
            .and_then(|p| tq::tex::decode(&vfs.read(p)?).ok())
            .context("no main bar picture")?;
        let orbs = Orbs::new(&bar);
        // Thin the small well in MainDialogBG while keeping both rows of brass trim.
        let xp_well = tq::tex::Rgba {
            width: 107,
            height: XP_BAR_HEIGHT as u32,
            pixels: [37, 38, 39, 41, 44, 48, 52, 55, 56, 57]
                .into_iter()
                .flat_map(|y| {
                    let start = (y * bar.width as usize + 113) * 4;
                    bar.pixels[start..start + 107 * 4].iter().copied()
                })
                .collect(),
        };
        let button = controls
            .get(MENU[0])
            .and_then(|c| c.ani.as_ref())
            .and_then(|a| pictures.get(a)?.first())
            .and_then(|p| tq::tex::decode(&vfs.read(p)?).ok())
            .context("no menu button picture")?;
        let (menu_grip, skill_slot) = (Grip::new(&button), kit::well(&button, 51));
        let slot_fx = vfs
            .read("ani/effect.ani")
            .map(|d| tq::map::ani(&d))
            .unwrap_or_default();
        let hero_icon = vfs
            .read("ani/MiniMap.Ani")
            .and_then(|d| tq::map::ani(&d).remove("hero"))
            .and_then(|mut f| f.drain(..).next());
        let mut common = vfs.read("ani/common.ani").map(|d| tq::map::ani(&d)).unwrap_or_default();
        let dialog_bubble = common.remove("dialog").unwrap_or_default();
        let arrow_icon = common.remove("noarrow").and_then(|frames| frames.into_iter().next());
        let info = vfs.read("ini/Info.ini").map(|d| tq::ini(&d)).unwrap_or_default();
        let strings = vfs.read("ini/StrRes.ini").map(|d| match String::from_utf8(d) {
            Ok(text) => tq::ini_text(&text),
            Err(e) => tq::ini(e.as_bytes()),
        }).unwrap_or_default().remove("").unwrap_or_default().into_iter()
            .filter_map(|(k, v)| Some((k.parse().ok()?, v)))
            .collect();
        let offset = |key, default| {
            info.get("ArrowShowOffset").and_then(|s| s.get(key)).and_then(|v| v.parse().ok()).unwrap_or(default)
        };
        let arrow_offset = Vec2::new(offset("offsetx", 100.0), offset("offsety", 126.0));
        let emotion_ani = vfs.read("ani/emotionico.ani").map(|d| tq::map::ani(&d)).unwrap_or_default();
        let emotions = (0..).map_while(|i| emotion_ani.get(&format!("icon{i}")).cloned()).collect();
        Ok(Self {
            magics: crate::skill::load(vfs)?,
            quick: [None; QUICK],
            chooser: None,
            held: None,
            controls,
            pictures,
            icons: tq::map::ani(&read("ani/ItemMinIcon.Ani")?),
            slot_fx,
            hero_icon,
            dialog_bubble,
            arrow_icon,
            arrow_offset,
            emotions,
            professions,
            strings,
            items,
            silver: 0,
            inv: Inventory {
                bag: [None; BAG],
                worn: [None; GEAR.len()],
            },
            font: Font::text(vfs)?,
            title: Font::title(vfs)?,
            pill: Pill::new(vfs).context("no chat buttons in data/main")?,
            sheet_plate,
            orbs,
            xp_well,
            menu_grip,
            skill_slot,
            screen: Vec2::new(1024.0, 768.0),
            mouse: Vec2::ZERO,
            scale: 1.0,
            minimap_open: true,
            minimap_zoom: 0,
            minimap_inner: Vec2::splat(MINIMAP_MAX),
            minimap_origin: Vec2::ZERO,
            minimap_scale: 1.0,
            bag: false,
            sheet: None,
            offsets: HashMap::new(),
            moving: None,
            together: false,
            row_target: Vec2::ZERO,
            gliding: false,
            casts: HashMap::new(),
            settle: None,
            last_draw: 0.0,
            down: None,
            drag: None,
            hot: Vec::new(),
            chat_channel: Channel::Talk,
            chat_menu: false,
            chat_input: TextInput::new(CHAT_MSG_LIMIT),
            whispered: Vec::new(),
            chat_focus: ChatFocus::None,
            chat_messages: Vec::new(),
            chat_bubble: None,
            said: Vec::new(),
            chat_scroll: 0,
            chat_log_rect: None,
            chat_slider: CHAT_SLIDER_START,
            slider_grab: 0.0,
            action_panel: None,
            exit: false,
            revive: false,
            trade: None,
            trade_acts: Vec::new(),
            picking_trader: false,
            picking_team: None,
            team_acts: Vec::new(),
            team_open: false,
            team_self: 0,
            team: Vec::new(),
            team_selected: None,
            team_settings: false,
            team_rules: net::TeamRules::default(),
            team_requests: Vec::new(),
            whispers: Vec::new(),
            me: String::new(),
            whisper_moving: None,
            npc_dialog: None,
            npc_replies: Vec::new(),
            shop: None,
            shop_acts: Vec::new(),
        })
    }

    /// A window's or control's corner on screen.
    fn at(&self, key: &str) -> Option<Vec2> {
        let (window, id) = key.split_once('-')?;
        let c = self.controls.get(key)?;
        if let Some(i) = MENU.iter().position(|k| *k == key) {
            return Some(self.at("0-menu")? + Vec2::new(Grip::STEP + i as f32 * MENU_STEP, 0.0));
        }
        if let Some(group) = ROWS.iter().find(|g| key.strip_prefix("0-") == Some(**g)) {
            return Some(self.row_home(group) + self.offsets.get(group).copied().unwrap_or_default());
        }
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

    pub(crate) fn icon_at(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, box_size: Vec2, size: f32) {
        if let Some(path) = self.icon(id) {
            let at = at + ((box_size - size) / 2.0).floor();
            if gfx.texture_size(path).is_some() {
                f.sprite(path, at, Vec2::splat(size));
            }
        }
    }

    /// Quality background animation (`ani/effect.ani`, 100 ms per frame) behind a slot's icon.
    fn slot_light(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, size: Vec2, now: f64) {
        let Some((_, _, ani)) = quality(id) else { return };
        let Some(frames) = self.slot_fx.get(ani) else { return };
        if frames.is_empty() {
            return;
        }
        let path = &frames[(now as u64 / 100) as usize % frames.len()];
        if gfx.texture_size(path).is_some() {
            f.sprite(path, at, size);
        }
        for other in frames {
            gfx.texture_size(other);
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
        self.hot.push((key.to_string(), at, size, !key.starts_with("0-")));
    }

    /// A button GUI.ini leaves bare, in the picture other windows give theirs; frame 1 held.
    fn button(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, section: &str) {
        let held = self.down.as_deref() == Some(key);
        self.control_as(gfx, f, key, Some(section), held);
    }

    /// A button of ours where GUI.ini puts one, as wide as its label needs; pressed while held.
    fn pill(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, label: &str, dpi: f32) {
        let Some(at) = self.at(key) else { return };
        let down = self.down.as_deref() == Some(key);
        // The channel buttons are one column, as wide as its longest label.
        let min = CHANNELS.iter().map(|(.., l, _)| Pill::width(&self.title, l)).fold(self.size(key).x, f32::max);
        let size = self.pill.draw(gfx, f, &self.title, at, min, label, down, dpi);
        self.hot.push((key.to_string(), at, size, true));
    }

    fn text(&self, gfx: &mut Gfx, f: &mut Frame, key: &str, s: &str, dpi: f32) {
        if let Some(at) = self.at(key) {
            self.font.draw(gfx, f, s, at, PX, WHITE, dpi);
        }
    }

    pub fn worn_items(&self) -> impl Iterator<Item = &Item> {
        self.inv.worn.iter().flatten().filter_map(|stack| self.items.get(&stack.id))
    }

    pub fn profession(&self, name: &str) -> Option<Profession> {
        let name = name.replace(' ', "");
        self.professions.iter()
            .filter(|(_, title)| title.eq_ignore_ascii_case(&name))
            .map(|(&profession, _)| profession)
            .min_by_key(|profession| profession.0)
    }

    pub(crate) fn profession_name(&self, profession: Profession) -> &str {
        self.professions.get(&profession).map_or("", String::as_str)
    }

    pub(crate) fn professions(&self) -> impl Iterator<Item = (u8, &str)> {
        self.professions.iter().map(|(id, name)| (id.0, name.as_str()))
    }

    pub(crate) fn can_equip(&self, hero: &Hero, id: u32, slot: Gear) -> bool {
        self.can_equip_as(hero.profession, hero.level, id, slot)
    }

    pub(crate) fn can_equip_as(&self, profession: Profession, level: u32, id: u32, slot: Gear) -> bool {
        self.items.get(&id).is_some_and(|item| profession.meets(item.profession) && level >= item.level)
            && match slot {
                Gear::Left if Gear::of(id) == Some(Gear::Right) => profession.dual_wields(),
                Gear::Left | Gear::LeftAccessory => profession.offhand_open(),
                _ => true,
            }
    }

    fn swap(&mut self, hero: &Hero, from: Spot, to: Spot) -> bool {
        for (source, destination) in [(from, to), (to, from)] {
            if let (Some(stack), Spot::Worn(slot)) = (self.inv.get(source), destination)
                && !self.can_equip(hero, stack.id, slot)
            {
                return false;
            }
        }
        self.inv.swap(from, to)
    }

    fn arrow_slot(&self, hero: &Hero) -> Option<usize> {
        if self.inv.worn(Gear::Left).is_some() {
            return None;
        }
        self.inv.bag.iter().enumerate().filter_map(|(i, slot)| {
            let stack = slot.filter(|s| is_arrow(s.id))?;
            let item = self.items.get(&stack.id)?;
            self.can_equip(hero, stack.id, Gear::Left).then_some((i, (item.level, stack.amount)))
        }).max_by_key(|&(_, priority)| priority).map(|(slot, _)| slot)
    }

    pub fn available_arrows(&self, hero: &Hero) -> Option<Stack> {
        self.inv.arrows().or_else(|| self.arrow_slot(hero).and_then(|slot| self.inv.bag[slot]))
    }

    pub fn ready_arrows(&mut self, hero: &Hero) -> Option<Stack> {
        if let Some(slot) = self.arrow_slot(hero) {
            self.swap(hero, Spot::Bag(slot), Spot::Worn(Gear::Left));
        }
        self.inv.arrows()
    }

    pub fn arrow_count(&self, gfx: &mut Gfx, f: &mut Frame, screen: Vec2, dpi: f32) {
        let Some(icon) = &self.arrow_icon else { return };
        // CHero::ShowArrow uses the bottom-centred anchor on the standard client viewport.
        let width = if screen.x >= 1024.0 && screen.y >= 768.0 { 1024.0 } else { 800.0 };
        let at = Vec2::new(
            self.arrow_offset.x + ((screen.x - width) / 2.0).floor(),
            screen.y - self.arrow_offset.y - 36.0,
        );
        self.pic(gfx, f, icon, at);
        let amount = self.inv.arrows().map_or(0, |s| s.amount).to_string();
        self.font.draw(gfx, f, &amount, at - Vec2::ONE, PX, BLACK, dpi);
        self.font.draw(gfx, f, &amount, at, PX, WHITE, dpi);
    }

    /// Where the equipment page stands its figure, when it's open.
    pub fn figure(&self) -> Option<Vec2> {
        (self.sheet == Some(Page::Equipment))
            .then(|| self.at("0-135"))
            .flatten()
            .map(|p| p + Vec2::new(FIGURE_X, 225.0))
    }

    /// The windows, under the figure and the tip.
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        screen: Vec2,
        dpi: f32,
        now: f64,
        world: &World,
        hero: &Hero,
        active_xp: Option<(f64, f64)>,
        xp_skills: &[u32],
    ) {
        self.screen = screen;
        self.scale = dpi;
        self.hot.clear();
        f.clear();
        f.snap = dpi;
        let dt = ((now - self.last_draw) / 1000.0).clamp(0.0, 0.05) as f32;
        self.last_draw = now;
        self.follow_mouse(dt);
        self.settle_row(dt);
        if self.down.as_deref() == Some("357-1198")
            && let Some(top) = self.at("0-357")
        {
            self.chat_slider = (self.mouse.y - self.slider_grab - top.y).clamp(0.0, CHAT_SLIDER);
        }

        let stats = hero.stats(self.worn_items());

        self.chat(gfx, f, dpi, now);
        if let Some(at) = self.at("0-menu") {
            self.menu_grip.draw(gfx, f, at);
            self.hot.push(("0-menu".into(), at, Vec2::new(Grip::STEP, MENU_H), false));
        }
        let sheet = self.sheet.is_some();
        for key in MENU {
            let on = match key {
                "130-1503" => sheet,
                "130-1007" => self.bag,
                _ => false,
            };
            self.control(gfx, f, key, on);
        }
        self.skill_row(gfx, f, dpi, now);
        self.xp_hud(gfx, f, hero, active_xp, xp_skills, now);
        // Over the rows.
        let orb_scale = ORB_SCALE;
        let orb_size = kit::ORB_SIZE * orb_scale;
        self.orbs.update(hero.hp as f32 / stats.max_hp.max(1) as f32, hero.mp as f32 / stats.max_mp.max(1) as f32, now);
        let left = Vec2::new(0.0, self.screen.y - orb_size.y);
        let right = Vec2::new(self.screen.x - orb_size.x, self.screen.y - orb_size.y);
        self.orbs.draw(gfx, f, left, orb_scale, false, false, now);
        self.orbs.draw(gfx, f, right, orb_scale, true, true, now);
        self.hot.push(("0-orb".into(), left, orb_size, false));
        self.hot.push(("0-orb".into(), right, orb_size, false));
        self.minimap(gfx, f, hero.run, world, hero.pos, &hero.trail(world));

        if let Some(page) = self.sheet {
            self.control(gfx, f, "0-131", false);
            if let Some(at) = self.at("0-131") {
                let title = match page {
                    Page::Role => "Statü",
                    Page::Equipment => "Ekipman",
                    Page::Skill(_) => "Yetenek",
                };
                self.sheet_plate.draw(gfx, f, &self.title, at, title, dpi);
            }
            self.control_as(gfx, f, "131-1504", Some("check61"), page == Page::Role);
            self.control_as(gfx, f, "131-1506", Some("check64"), page == Page::Equipment);
            self.control_as(gfx, f, "131-1028", Some("check65"), matches!(page, Page::Skill(_)));
            self.button(gfx, f, "131-1027", "public_closesignbtn");
            self.attributes(gfx, f, &stats, dpi);
            match page {
                Page::Role => self.role(gfx, f, hero, dpi),
                Page::Equipment => {
                    self.control(gfx, f, "0-135", false);
                    // The empty left hand and its accessory, framed for the classes that use them.
                    if hero.profession.offhand_open()
                        && let (Some(at), Some(path)) = (self.at("135-1675"), self.picture("image160", 0).cloned())
                    {
                        self.pic(gfx, f, &path, at - 1.0);
                    }
                    for (g, key) in GEAR {
                        self.slot(gfx, f, key, Spot::Worn(g), now);
                    }
                }
                Page::Skill(page) => self.skill_page(gfx, f, &hero.skills, page, dpi),
            }
        }

        if self.bag {
            self.control(gfx, f, "0-153", false);
            // Silver in the first box; the CP boxes below it stay empty.
            self.control_as(gfx, f, "153-1561", Some("button120"), false);
            self.text(gfx, f, "153-1127", &self.silver.to_string(), dpi);
            // Close takes Help's place on the left, clear of the boxes; we have no help.
            if let Some(c) = self.controls.get("153-1667").map(|c| c.pos) {
                self.controls.entry("153-1128".into()).and_modify(|close| close.pos = c);
            }
            self.button(gfx, f, "153-1128", "public_closebtn");
            let grid = self.at("153-1126").unwrap_or_default();
            for i in 0..BAG {
                let at = grid + CELL * Vec2::new((i % 5) as f32, (i / 5) as f32);
                let key = format!("bag {i}");
                self.hot.push((key, at, Vec2::splat(CELL), false));
                if self.drag != Some(Spot::Bag(i))
                    && !self.offered(i)
                    && let Some(stack) = self.inv.bag[i]
                {
                    let box_at = at + FRAME;
                    let box_size = Vec2::splat(40.0);
                    self.slot_light(gfx, f, stack.id, box_at, box_size, now);
                    self.icon_at(gfx, f, stack.id, box_at, box_size, ICON);
                    self.stack_count(gfx, f, stack, box_at + box_size);
                }
            }
        }

        self.team_window(gfx, f, dpi);
        self.trade_window(gfx, f, dpi, now);
        self.shop_window(gfx, f, now);
        self.npc_dialog_window(gfx, f, dpi, now);
        self.whisper_windows(gfx, f, dpi, now);
        self.revive_buttons(gfx, f);

        if self.exit {
            self.control(gfx, f, "0-454", false);
            if let Some(at) = self.at("454-3012") {
                self.font.draw(gfx, f, EXIT_TEXT, at, TIP_PX, MSG_BODY, dpi);
            }
            for (key, section) in EXIT_BUTTONS {
                self.button(gfx, f, key, section);
            }
        }
        self.chooser(gfx, f, &hero.skills);
    }

    /// Moves what's being dragged to the mouse: a row (`row_offset`), both rows, or a window.
    fn follow_mouse(&mut self, dt: f32) {
        if let Some((group, grab)) = self.moving
            && self.together
        {
            let mut shift = self.mouse - grab - self.offsets.get(group).copied().unwrap_or_default();
            for g in ROWS {
                let (at, size) = (self.at(&format!("0-{g}")).unwrap_or_default(), self.size(&format!("0-{g}")));
                shift = shift.clamp(-at, (self.screen - at - size - Vec2::Y * XP_BAR_HEIGHT).max(-at));
            }
            for g in ROWS {
                *self.offsets.entry(g).or_default() += shift;
            }
        } else if let Some((group, grab)) = self.moving
            && ROWS.contains(&group)
        {
            let target = self.row_offset(group, self.mouse - grab, self.row_target);
            self.row_target = target;
            let mut shown = self.offsets.get(group).copied().unwrap_or_default();
            self.gliding |= shown.distance(target) > ROW_SNAP / 2.0;
            shown = if self.gliding { shown + (target - shown) * (1.0 - (-ROW_GLIDE * dt).exp()) } else { target };
            if shown.distance(target) < 0.5 {
                (shown, self.gliding) = (target, false);
            }
            self.offsets.insert(group, shown);
        } else if let (Some((_, grab)), Some(w)) = (self.moving, self.whisper_moving) {
            let size = self.size("0-2232");
            let home = self.controls.get("0-2232").map_or(Vec2::ZERO, |c| c.pos);
            if let Some(w) = self.whispers.get_mut(w) {
                w.offset = (self.mouse - grab).clamp(-home, (self.screen - home - size).max(-home));
            }
        } else if let Some((group, grab)) = self.moving {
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
            let offset = (self.mouse - grab).clamp(-lo, (self.screen - hi).max(-lo));
            self.offsets.insert(group, offset);
        }
    }

    /// Where a row sits undragged: see `ROWS`.
    fn row_home(&self, group: &str) -> Vec2 {
        let lift = if group == "menu" { ROW_STEP } else { 0.0 };
        let x = ((self.screen.x - self.size("0-menu").x) / 2.0).floor();
        Vec2::new(x, self.screen.y - ROWS_BOTTOM - MENU_H - lift)
    }

    /// Whether a row at `offset` would overlap the other, the brass edge they share aside.
    fn rows_overlap(&self, group: &str, offset: Vec2) -> bool {
        let other = if group == "menu" { "skills" } else { "menu" };
        let at = self.row_home(group) + offset;
        let size = self.size(&format!("0-{group}"));
        let lo = self.row_home(other) + self.offsets.get(other).copied().unwrap_or_default() + 1.0;
        let hi = lo + self.size(&format!("0-{other}")) - 2.0;
        at.x < hi.x && lo.x < at.x + size.x && at.y < hi.y && lo.y < at.y + size.y
    }

    /// A row at `offset`, kept on the screen.
    fn on_screen(&self, group: &str, offset: Vec2) -> Vec2 {
        let (home, size) = (self.row_home(group), self.size(&format!("0-{group}")));
        offset.clamp(-home, (self.screen - home - size - Vec2::Y * XP_BAR_HEIGHT).max(-home))
    }

    /// Where a row (`group`, one of `ROWS`) at `offset` docks, if it's that near: over or under
    /// the other with their grips lined up, or at the bottom centre, over or under; never
    /// off the screen or on the other.
    fn row_dock(&self, group: &str, offset: Vec2) -> Option<Vec2> {
        let other = if group == "menu" { "skills" } else { "menu" };
        let theirs = self.offsets.get(other).copied().unwrap_or_default();
        // Offsets are from where each starts, the buttons a row over the skills.
        let (up, down) = (Vec2::new(0.0, -ROW_STEP), Vec2::new(0.0, ROW_STEP));
        let (over, under) = if group == "menu" { (theirs, theirs + 2.0 * down) } else { (theirs + 2.0 * up, theirs) };
        let bottom = if group == "menu" { [Vec2::ZERO, down] } else { [Vec2::ZERO, up] };
        [over, under, bottom[0], bottom[1]]
            .into_iter()
            .filter(|dock| self.on_screen(group, *dock) == *dock && !self.rows_overlap(group, *dock))
            .filter(|dock| dock.distance(offset) < ROW_SNAP)
            .min_by(|a, b| a.distance(offset).total_cmp(&b.distance(offset)))
    }

    /// Where a row dragged to `want` goes from `from`: pulled towards where it docks, kept on the
    /// screen, and out of the other row on the side `from` is on, else the shortest way that
    /// stays on the screen, else at `from`.
    fn row_offset(&self, group: &'static str, want: Vec2, from: Vec2) -> Vec2 {
        let mut offset = want;
        if let Some(dock) = self.row_dock(group, want) {
            let d = dock.distance(want) / ROW_SNAP;
            offset = dock + (want - dock) * d * d;
        }
        let offset = self.on_screen(group, offset);
        if !self.rows_overlap(group, offset) {
            return offset;
        }
        let other = if group == "menu" { "skills" } else { "menu" };
        let at = self.row_home(group) + offset;
        let size = self.size(&format!("0-{group}"));
        let lo = self.row_home(other) + self.offsets.get(other).copied().unwrap_or_default() + 1.0;
        let hi = lo + self.size(&format!("0-{other}")) - 2.0;
        let was = self.row_home(group) + from;
        // Left, right, over, under; and which of them `from` is clear on.
        let pushes = [
            (Vec2::new(lo.x - (at.x + size.x), 0.0), was.x + size.x <= lo.x),
            (Vec2::new(hi.x - at.x, 0.0), was.x >= hi.x),
            (Vec2::new(0.0, lo.y - (at.y + size.y)), was.y + size.y <= lo.y),
            (Vec2::new(0.0, hi.y - at.y), was.y >= hi.y),
        ];
        let outs: Vec<(Vec2, bool)> = pushes
            .into_iter()
            .map(|(push, side)| (self.on_screen(group, offset + push), side))
            .filter(|(out, _)| !self.rows_overlap(group, *out))
            .collect();
        outs.iter()
            .find(|(_, side)| *side)
            .or_else(|| outs.iter().min_by(|a, b| a.0.distance(offset).total_cmp(&b.0.distance(offset))))
            .map_or(from, |(out, _)| *out)
    }

    /// A row let go near where it docks springs in, critically damped: no overshoot.
    fn settle_row(&mut self, dt: f32) {
        let Some((group, dock, mut speed)) = self.settle else { return };
        let mut offset = self.offsets.get(group).copied().unwrap_or_default();
        speed += ((dock - offset) * 900.0 - speed * 60.0) * dt;
        offset += speed * dt;
        self.settle = Some((group, dock, speed));
        if dock.distance(offset) < 0.25 && speed.length() < 5.0 {
            offset = dock;
            self.settle = None;
        }
        self.offsets.insert(group, offset);
    }

    /// The spells slot `chooser` can take: see `CHOOSER_COLUMNS`.
    fn chooser(&mut self, gfx: &mut Gfx, f: &mut Frame, skills: &[Skill]) {
        let (Some(k), Some(row)) = (self.chooser, self.at("0-skills")) else { return };
        let mut listed = self.tab_skills(skills, Tab::KungFu);
        listed.extend(self.tab_skills(skills, Tab::Magic));
        if listed.is_empty() {
            return;
        }
        let cols = listed.len().min(CHOOSER_COLUMNS);
        let rows = listed.len().div_ceil(cols);
        let cell = SKILL_ICON.1;
        let size = Vec2::new(cols as f32, rows as f32) * cell + 2.0 * CHOOSER_PAD;
        let slot = row + Vec2::new(Grip::STEP + k as f32 * MENU_STEP, 0.0);
        let x = (slot.x + (self.skill_slot.width as f32 - size.x) / 2.0).floor().clamp(0.0, (self.screen.x - size.x).max(0.0));
        let up = slot.y >= size.y;
        let at = Vec2::new(x, if up { slot.y - size.y + 1.0 } else { slot.y + MENU_H - 1.0 });
        kit::fill(gfx, f, at, size, kit::WELL);
        kit::outline(gfx, f, at, size, kit::BRASS_DARK);
        self.hot.push(("chooser".into(), at, size, false));
        for (i, skill) in listed.iter().enumerate() {
            let line = if up { rows - 1 - i / cols } else { i / cols };
            let cell_at = at + CHOOSER_PAD + cell * Vec2::new((i % cols) as f32, line as f32);
            self.spell_art(gfx, f, skill.id, cell_at, Vec2::splat(cell), SPELL_ICON);
            if self.quick[k] == Some(skill.id) {
                kit::outline(gfx, f, cell_at, Vec2::splat(cell), kit::BRASS);
            }
            self.hot.push((format!("choose {}", skill.id), cell_at, Vec2::splat(cell), true));
        }
    }

    /// Puts spell `id` in slot `k`, swapping it with the slot it was in.
    fn set_slot(&mut self, k: usize, id: u32) {
        match self.quick.iter().position(|s| *s == Some(id)) {
            Some(j) => self.quick.swap(j, k),
            None => self.quick[k] = Some(id),
        }
    }

    /// `CXpCounterDown::ShowBlock` (green -> yellow -> red countdown bar) and `CDlgXp` (`0-189`)
    /// floating 50 × 50 XP skill icons when `XPFULL` is active.
    fn xp_hud(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        hero: &Hero,
        active_xp: Option<(f64, f64)>,
        xp_skills: &[u32],
        now: f64,
    ) {
        let ready = hero.xp_ready(now);
        let countdown = if ready {
            Some(((hero.xp_ready_until - now).max(0.0), crate::skill::XP_WINDOW_MS))
        } else {
            active_xp
        };
        let ratio = countdown
            .map_or(hero.xp as f32 / crate::skill::XP_MAX as f32, |(rem, total)| (rem / total.max(1.0)) as f32)
            .clamp(0.0, 1.0);
        // Tuck the ends under the scrollwork on both orbs.
        let x = (99.0 * ORB_SCALE).round();
        let at = Vec2::new(x, self.screen.y - XP_BAR_HEIGHT);
        let size = Vec2::new(self.screen.x - 2.0 * x, XP_BAR_HEIGHT);
        let cap = 10.0;
        if size.x > 2.0 * cap {
            let texture = "xp well";
            if !gfx.has(texture) {
                gfx.upload(texture, &self.xp_well);
            }
            let u = cap / self.xp_well.width as f32;
            let mid = size.x - 2.0 * cap;
            f.quad(texture, at, Vec2::new(cap, size.y), [0.0, 0.0, u, 1.0], [1.0; 4]);
            f.quad(texture, at + Vec2::X * cap, Vec2::new(mid, size.y), [u, 0.0, 1.0 - u, 1.0], [1.0; 4]);
            f.quad(texture, at + Vec2::X * (size.x - cap), Vec2::new(cap, size.y), [1.0 - u, 0.0, 1.0, 1.0], [1.0; 4]);
            if ratio > 0.0 {
                let time = ((now / 1000.0) % 3600.0) as f32;
                f.xp_liquid(at + Vec2::new(cap, 2.0), Vec2::new(mid, size.y - 4.0), ratio, countdown.is_some(), time);
            }
            self.hot.push(("0-xp".into(), at, size, false));
        }
        // CDlgXp (0-189): XpSkillType icons above the docked rows (full XP or active continued XP).
        if !xp_skills.is_empty() {
            let count = xp_skills.len().min(10);
            let cell = SPELL_CELL.min(self.screen.x / count as f32);
            let row_w = count as f32 * cell;
            let start_x = ((self.screen.x - row_w) * 0.5).floor();
            let y = (self.row_home("menu").y - cell - 8.0).max(0.0);
            for (i, &id) in xp_skills.iter().take(count).enumerate() {
                let at = Vec2::new(start_x + i as f32 * cell, y);
                let size = Vec2::splat(cell);
                kit::fill(gfx, f, at, size, kit::WELL);
                self.xp_spell_icon(gfx, f, id, at, size);
                kit::outline(gfx, f, at, size, kit::BRASS);
                self.hot.push((format!("xp {id}"), at, size, true));
            }
        }
    }

    /// A spell's 50 px picture fit to `size`, as `CMyImage` and `CMyGrid` stretch it.
    fn spell_icon(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, size: Vec2) {
        let Some(path) = self.picture(&Magic::icon(id), 0).or_else(|| self.picture(&Magic::xp_icon(id), 0)) else { return };
        let Some(tex) = gfx.texture_size(path) else { return };
        f.quad(path, at, size, [0.0, 0.0, SPELL_CELL / tex.x, SPELL_CELL / tex.y], WHITE);
    }

    /// `CDlgXp` prefers `XpSkillType<id>`, falling back to `MagicSkillType<id>`.
    fn xp_spell_icon(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, size: Vec2) {
        let Some(path) = self.picture(&Magic::xp_icon(id), 0).or_else(|| self.picture(&Magic::icon(id), 0)) else { return };
        let Some(tex) = gfx.texture_size(path) else { return };
        f.quad(path, at, size, [0.0, 0.0, SPELL_CELL / tex.x, SPELL_CELL / tex.y], WHITE);
    }

    /// Part of a spell's picture, from `part.0` to `part.1` texels each way, stretched over `size`.
    fn spell_art(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, size: Vec2, part: (f32, f32)) {
        let Some(path) = self.picture(&Magic::icon(id), 0).or_else(|| self.picture(&Magic::xp_icon(id), 0)) else { return };
        let Some(tex) = gfx.texture_size(path) else { return };
        f.quad(path, at, size, [part.0 / tex.x, part.0 / tex.y, part.1 / tex.x, part.1 / tex.y], WHITE);
    }

    /// Spell `id` has gone off, and can go again at `ready`.
    pub fn cast(&mut self, id: u32, now: f64, ready: f64) {
        self.casts.retain(|_, &mut (_, ready)| now < ready);
        self.casts.insert(id, (now, ready));
    }

    /// Slot `k` at `at` after its spell went off: see `COOL_COUNT_MS`.
    fn cast_look(&mut self, gfx: &mut Gfx, f: &mut Frame, k: usize, at: Vec2, dpi: f32, now: f64) {
        let Some(id) = self.quick[k] else { return };
        let Some(&(since, ready)) = self.casts.get(&id) else { return };
        if now >= ready {
            self.casts.remove(&id);
            return;
        }
        let (top, size) = SKILL_WELL;
        let drained = (size.y * ((now - since) / (ready - since)) as f32).round();
        kit::fill(gfx, f, at + top + Vec2::new(0.0, drained), Vec2::new(size.x, size.y - drained), COOL_SHADE);
        if ready - since >= COOL_COUNT_MS {
            let secs = ((ready - now) / 1000.0).ceil().to_string();
            let middle = at + top + size / 2.0;
            let x = (middle.x - self.title.width(&secs, COOL_PX) / 2.0).round();
            let y = (middle.y - COOL_PX * 0.55).round();
            self.title.draw(gfx, f, &secs, Vec2::new(x + 1.0, y + 1.0), COOL_PX, BLACK, dpi);
            self.title.draw(gfx, f, &secs, Vec2::new(x, y), COOL_PX, kit::CREAM, dpi);
        }
    }

    /// The skill row: see `SKILL_ICON`.
    fn skill_row(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(row) = self.at("0-skills") else { return };
        self.menu_grip.draw(gfx, f, row);
        self.hot.push(("0-skills".into(), row, Vec2::new(Grip::STEP, MENU_H), false));
        if !gfx.has("skill slot") {
            gfx.upload("skill slot", &self.skill_slot);
        }
        let slot = Vec2::new(self.skill_slot.width as f32, self.skill_slot.height as f32);
        for k in 0..QUICK {
            let at = row + Vec2::new(Grip::STEP + k as f32 * MENU_STEP, 0.0);
            f.quad("skill slot", at, slot, [0.0, 0.0, 1.0, 1.0], WHITE);
            if let Some(id) = self.quick[k] {
                self.spell_art(gfx, f, id, at + SKILL_WELL.0, SKILL_WELL.1, SPELL_ICON);
            }
            self.cast_look(gfx, f, k, at, dpi, now);
            let cap = at + SKILL_WELL.0 + Vec2::new(0.0, SKILL_WELL.1.y - KEY_CAP);
            kit::fill(gfx, f, cap, Vec2::splat(KEY_CAP), kit::KEY_CAP);
            kit::outline(gfx, f, cap, Vec2::splat(KEY_CAP), kit::BRASS_DARK);
            let label = SKILL_KEYS[k];
            let x = cap.x + ((KEY_CAP - self.title.width(label, KEY_PX)) / 2.0).round();
            self.title.draw(gfx, f, label, Vec2::new(x, cap.y + KEY_RAISE), KEY_PX, kit::BRASS, dpi);
            let key = format!("quick {k}");
            self.hot.push((key, at, slot, false));
        }
    }

    /// The hero's spells a tab lists, in the order learned.
    fn tab_skills<'a>(&self, skills: &'a [Skill], tab: Tab) -> Vec<&'a Skill> {
        skills.iter().filter(|s| self.magics.get(&s.id).is_some_and(|m| m.tab == tab)).collect()
    }

    /// `CDlgQuery_Skill::Show`: the tabs, six rows of a 35 px icon (its level's marks to the
    /// right, once spells have levels) with the pager while there are more, and the top box
    /// naming the clicked row's spell and its description.
    fn skill_page(&mut self, gfx: &mut Gfx, f: &mut Frame, skills: &[Skill], page: SkillPage, dpi: f32) {
        self.control(gfx, f, "0-163", false);
        for (key, section, tab) in SKILL_TABS {
            self.control_as(gfx, f, key, Some(section), tab == page.tab);
        }
        let listed = self.tab_skills(skills, page.tab);
        let page = SkillPage { top: page.top.min(listed.len().saturating_sub(SKILL_ROWS)), ..page };
        self.sheet = Some(Page::Skill(page));
        if listed.len() > SKILL_ROWS {
            self.button(gfx, f, "163-1058", "button173");
            self.button(gfx, f, "163-1059", "button174");
        }
        for (i, skill) in listed.iter().skip(page.top).take(SKILL_ROWS).enumerate() {
            let (icon, marks) = (format!("163-{}", 1160 + i), format!("163-{}", 1166 + i));
            let (Some(icon_at), Some(marks_at)) = (self.at(&icon), self.at(&marks)) else { continue };
            let (icon_size, marks_size) = (self.size(&icon), self.size(&marks));
            self.spell_icon(gfx, f, skill.id, icon_at + PAGE_ICON.0, Vec2::splat(PAGE_ICON.1));
            self.hot.push((format!("spell {}", skill.id), icon_at, icon_size, false));
            self.hot.push((marks, marks_at, marks_size, false));
        }
        let Some(skill) = page.chosen.and_then(|i| listed.get(i)) else { return };
        let (Some(magic), Some(top)) = (self.magics.get(&skill.id), self.at("0-163")) else { return };
        let Some(rank) = magic.ranks.get(skill.level) else { return };
        let mut lines = vec![magic.name.clone()];
        lines.push(rank.desc.clone());
        for (n, line) in lines.iter().enumerate() {
            let at = top + SKILL_INFO + Vec2::new(0.0, n as f32 * SKILL_INFO_LINE);
            self.font.draw(gfx, f, line, at, PX, WHITE, dpi);
        }
    }

    /// Escape opens `CDlgExitGameConfirm`, or closes it again.
    pub fn toggle_exit(&mut self) {
        if self.chooser.take().is_some() || std::mem::take(&mut self.chat_menu) {
            return;
        }
        self.exit = !self.exit;
    }

    pub fn shortcuts_blocked(&self) -> bool {
        self.exit || self.dragging() || self.chat_focused()
    }

    pub fn toggle_status(&mut self) -> Hit {
        self.sheet = if self.sheet == Some(Page::Role) { None } else { Some(Page::Role) };
        Hit::Click
    }

    /// Chat panel (`CDlgTalk`, window 145), channel menu (`CMenuTalk`, window 174), and
    /// floating normal messages (`CGameMsg::ShowNormalMsg` + `CGameMsgUnit::Show`).
    fn chat(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let (Some(bar), size) = (self.at("0-145"), self.size("0-145")) else { return };
        let open = self.chat_focused() || self.chat_menu || self.action_panel.is_some();

        let max_w = CHAT_W.min(self.screen.x - 12.0);
        let mut lines: Vec<Vec<Piece>> = Vec::new();
        let system = self.strings.get(&SYSTEM_TAG).map_or("[System]", String::as_str);
        for msg in &self.chat_messages {
            let target = if msg.target.is_empty() { "All" } else { &msg.target };
            let spans: Vec<([f32; 4], &str)> = if msg.channel == Channel::System {
                vec![(MSG_TAG, system), (MSG_BODY, &msg.body)]
            } else {
                vec![
                    (MSG_TAG, msg.channel.tag()),
                    (MSG_SELF, &msg.sender),
                    (MSG_LINK, " speaks to "),
                    (WHITE, target),
                    (MSG_LINK, ": "),
                    (MSG_BODY, &msg.body),
                ]
            };
            let mut cur: Vec<Piece> = Vec::new();
            let mut x = 0.0f32;
            for (color, text) in spans {
                for piece in self.pieces(text, color) {
                    let w = self.piece_width(&piece);
                    if x + w > max_w && x > 0.0 {
                        lines.push(std::mem::take(&mut cur));
                        x = 0.0;
                    }
                    match (cur.last_mut(), piece) {
                        (Some(Piece::Text(c, buf)), Piece::Text(pc, ps)) if *c == pc => buf.push_str(&ps),
                        (_, piece) => cur.push(piece),
                    }
                    x += w;
                }
            }
            if !cur.is_empty() {
                lines.push(cur);
            }
        }
        let mut shown = ((CHAT_SLIDER - self.chat_slider) / CHAT_LINE) as usize + 1;
        if open {
            shown = shown.max(CHAT_LINES_OPEN);
        }
        if !lines.is_empty() {
            let max_scroll = lines.len().saturating_sub(shown);
            self.chat_scroll = self.chat_scroll.min(max_scroll);
            let end = lines.len() - self.chat_scroll;
            let start = end.saturating_sub(shown);
            let visible = &lines[start..end];

            let total_h = visible.len() as f32 * CHAT_LINE;
            let top_y = (bar.y - 4.0 - total_h).max(4.0);
            self.chat_log_rect = Some((Vec2::new(CHAT_X, top_y), Vec2::new(max_w, total_h)));

            for (i, row) in visible.iter().enumerate() {
                let y = top_y + i as f32 * CHAT_LINE;
                self.rich(gfx, f, row, Vec2::new(CHAT_X, y), dpi, now);
            }
        } else {
            self.chat_scroll = 0;
            self.chat_log_rect = None;
        }

        if let Some(at) = self.at("357-1198") {
            let at = at + Vec2::new(0.0, self.chat_slider);
            if let Some(path) = self.picture("slider0", 0).cloned() {
                self.pic(gfx, f, &path, at);
            }
            self.hot.push(("357-1198".into(), at, self.size("357-1198"), false));
        }
        if open {
            kit::inset(gfx, f, bar, size);
            self.hot.push(("0-145".into(), bar, size, false));
            let label = if self.chat_input.text.starts_with('@') { Channel::Whisper.label() } else { self.chat_channel.label() };
            self.pill(gfx, f, "145-1094", label, dpi);
            let pill = self.hot.last().map_or(Vec2::ZERO, |(_, _, size, _)| *size);
            let x = 2.0 + pill.x + 4.0;
            if let Some(line) = self.controls.get_mut("145-1542") {
                (line.pos, line.size) = (Vec2::new(x, 0.0), Vec2::new(size.x - x - 26.0, size.y));
            }
            self.draw_input(gfx, f, "145-1542", self.chat_focused(), dpi, now);
            self.button(gfx, f, "145-1096", "button513");
            self.offer_whispers(gfx, f, bar + Vec2::new(x, 0.0), dpi);
        }
        if let Some(panel) = self.action_panel {
            self.action_panel(gfx, f, panel, now);
        }

        if self.chat_menu && open {
            for (_, key, label, _) in CHANNELS {
                self.pill(gfx, f, key, label, dpi);
            }
        }
    }

    /// The names whispered to that the `@name` being typed could be, over the line at `at`.
    fn offer_whispers(&mut self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, dpi: f32) {
        let names = self.whisper_names();
        if names.is_empty() {
            return;
        }
        let size = Vec2::new(160.0, names.len() as f32 * CHAT_LINE + 4.0);
        let at = at - Vec2::new(0.0, size.y + 2.0);
        kit::fill(gfx, f, at, size, kit::WELL);
        kit::outline(gfx, f, at, size, kit::BRASS_DARK);
        for (i, name) in names.iter().enumerate() {
            let row = at + Vec2::new(0.0, 2.0 + i as f32 * CHAT_LINE);
            self.font.draw(gfx, f, name, row + Vec2::new(6.0, 0.0), PX, if i == 0 { kit::CREAM } else { kit::BRASS }, dpi);
            self.hot.push((format!("whisper {name}"), row, Vec2::new(size.x, CHAT_LINE), true));
        }
    }

    /// The names whispered to that start as the `@name` being typed does, while it's typed.
    fn whisper_names(&self) -> Vec<String> {
        let Some(typed) = self.chat_input.text.strip_prefix('@').filter(|t| !t.contains(' ')) else { return Vec::new() };
        let typed = typed.to_lowercase();
        self.whispered.iter().filter(|n| n.to_lowercase().starts_with(&typed) && n.len() > typed.len()).take(WHISPER_OFFERED).cloned().collect()
    }

    /// The line becomes `@name `, to whisper to them.
    fn whisper_to(&mut self, name: &str) {
        let rest = self.chat_input.text.split_once(' ').map(|(_, r)| r.to_string()).unwrap_or_default();
        self.chat_input.clear();
        self.chat_input.insert(&format!("@{name} {rest}"));
        self.chat_focus = ChatFocus::Message;
    }

    fn draw_input(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, focused: bool, dpi: f32, now: f64) {
        self.draw_field(gfx, f, key, None, focused, dpi, now);
    }

    fn draw_field(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, input: Option<&TextInput>, focused: bool, dpi: f32, now: f64) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        self.hot.push((key.to_string(), at, size, false));

        let input = input.unwrap_or(&self.chat_input);
        let pad_x = 4.0;
        let inner_w = (size.x - pad_x * 2.0).max(1.0);

        let (text, cursor) = (input.text.clone(), input.cursor);
        let width = |s: &str| self.pieces(s, WHITE).iter().map(|p| self.piece_width(p)).sum::<f32>();
        let mut start = 0;
        while start < cursor && width(&text[start..cursor]) > inner_w {
            start = TextInput::next(&text, start);
        }
        let mut end = start;
        while end < text.len() {
            let next = TextInput::next(&text, end);
            if width(&text[start..next]) > inner_w {
                break;
            }
            end = next;
        }

        let text_y = at.y + ((size.y - PX) / 2.0).floor();
        if start < end {
            let pieces = self.pieces(&text[start..end], WHITE);
            self.rich(gfx, f, &pieces, Vec2::new(at.x + pad_x, text_y), dpi, now);
        }
        if focused && ((now as u64) / 500).is_multiple_of(2) {
            let cx = at.x + pad_x + width(&text[start..cursor]).round();
            kit::fill(gfx, f, Vec2::new(cx, at.y + 3.0), Vec2::new(1.0, (size.y - 6.0).max(1.0)), WHITE);
        }
    }

    pub fn chat_focused(&self) -> bool {
        self.chat_focus != ChatFocus::None
    }

    pub fn focus_chat(&mut self) {
        self.chat_focus = ChatFocus::Message;
    }

    fn active_input(&mut self) -> Option<&mut TextInput> {
        match self.chat_focus {
            ChatFocus::Message => Some(&mut self.chat_input),
            ChatFocus::Whisper(i) => self.whispers.get_mut(i).map(|w| &mut w.input),
            ChatFocus::TradeSilver => self.trade.as_mut().map(|t| &mut t.silver_input),
            ChatFocus::NpcInput => self.npc_dialog.as_mut().map(|d| &mut d.input),
            ChatFocus::None => None,
        }
    }

    pub fn chat_text(&mut self, s: &str) {
        if self.chat_focus == ChatFocus::TradeSilver {
            if let Some(input) = self.active_input() {
                input.insert(&s.chars().filter(char::is_ascii_digit).collect::<String>());
            }
            return;
        }
        if let Some(input) = self.active_input() {
            input.insert(s);
        }
    }

    pub fn chat_key(&mut self, key: KeyCode, sender: &str, now: f64) -> bool {
        match key {
            KeyCode::Escape => {
                if !std::mem::take(&mut self.chat_menu) {
                    self.chat_focus = ChatFocus::None;
                }
                false
            }
            KeyCode::Enter | KeyCode::NumpadEnter => match self.chat_focus {
                ChatFocus::Whisper(i) => {
                    self.send_whisper(i);
                    true
                }
                ChatFocus::Message => {
                    if self.submit_chat(sender, now) {
                        true
                    } else {
                        self.chat_focus = ChatFocus::None;
                        false
                    }
                }
                ChatFocus::TradeSilver => {
                    self.submit_trade_silver();
                    self.chat_focus = ChatFocus::None;
                    true
                }
                ChatFocus::NpcInput => {
                    self.submit_npc_input();
                    true
                }
                ChatFocus::None => false,
            },
            KeyCode::Tab if self.chat_focus == ChatFocus::Message => {
                match self.whisper_names().first().cloned() {
                    Some(name) => self.whisper_to(&name),
                    None => {
                        // Whispers go by `@name`, not by the channel.
                        let at = CHANNELS.iter().position(|(c, ..)| *c == self.chat_channel).unwrap_or(0);
                        let next = (1..CHANNELS.len()).map(|i| CHANNELS[(at + i) % CHANNELS.len()].0).find(|c| *c != Channel::Whisper);
                        self.chat_channel = next.unwrap_or(Channel::Talk);
                    }
                }
                false
            }
            KeyCode::Backspace => {
                if let Some(input) = self.active_input() {
                    input.backspace();
                }
                false
            }
            KeyCode::Delete => {
                if let Some(input) = self.active_input() {
                    input.delete();
                }
                false
            }
            KeyCode::ArrowLeft => {
                if let Some(input) = self.active_input() {
                    input.left();
                }
                false
            }
            KeyCode::ArrowRight => {
                if let Some(input) = self.active_input() {
                    input.right();
                }
                false
            }
            KeyCode::Home => {
                if let Some(input) = self.active_input() {
                    input.home();
                }
                false
            }
            KeyCode::End => {
                if let Some(input) = self.active_input() {
                    input.end();
                }
                false
            }
            _ => false,
        }
    }

    pub fn submit_chat(&mut self, sender: &str, now: f64) -> bool {
        let body = self.chat_input.text.trim();
        if body.is_empty() {
            return false;
        }
        let (channel, target, body) = match body.strip_prefix('@') {
            Some(rest) => {
                let (name, said) = rest.split_once(' ').unwrap_or((rest, ""));
                if name.is_empty() || said.trim().is_empty() {
                    return false;
                }
                self.whispered.retain(|n| n != name);
                self.whispered.insert(0, name.to_string());
                self.whispered.truncate(WHISPER_KEPT);
                if let Some(w) = self.whispers.iter_mut().find(|w| w.name.eq_ignore_ascii_case(name)) {
                    w.lines.push((sender.to_string(), said.trim().to_string()));
                }
                (Channel::Whisper, name.to_string(), said.trim().to_string())
            }
            None => (self.chat_channel, String::new(), body.to_string()),
        };
        if channel != Channel::Whisper {
            self.chat_bubble = Some((body.clone(), now));
        }
        let index = CHANNELS.iter().position(|(c, ..)| *c == channel).unwrap_or(0) as u8;
        self.said.push((index, target.clone(), body.clone()));
        self.log(ChatMessage { channel, sender: sender.to_string(), target, body });
        self.chat_input.clear();
        true
    }

    /// What someone else said; false for a channel there's no such of.
    pub fn hear(&mut self, channel: u8, sender: &str, target: &str, body: &str) -> bool {
        let Some(&(channel, ..)) = CHANNELS.get(channel as usize) else { return false };
        self.log(ChatMessage { channel, sender: sender.into(), target: target.into(), body: body.into() });
        if channel == Channel::Whisper {
            // A whisper opens its window, which takes nothing from what's focused.
            let i = self.open_whisper(sender, None);
            self.whispers[i].lines.push((sender.into(), body.into()));
        }
        channel == Channel::Talk
    }

    /// A line of `StrRes.ini` from the system, `%s` filled with `name`.
    pub fn notice(&mut self, text: u32, name: &str) {
        let Some(line) = self.strings.get(&text) else { return };
        let body = line.replacen("%s", name, 1);
        self.log(ChatMessage { channel: Channel::System, sender: String::new(), target: String::new(), body });
    }

    /// The same, after a hero's name: "Ali wants to trade with you."
    pub fn notice_of(&mut self, name: &str, text: u32) {
        let Some(line) = self.strings.get(&text) else { return };
        let body = format!("{name} {line}");
        self.log(ChatMessage { channel: Channel::System, sender: String::new(), target: String::new(), body });
    }

    /// `name`'s whisper window, opened if it isn't; `level` when known.
    pub fn open_whisper(&mut self, name: &str, level: Option<u32>) -> usize {
        if let Some(i) = self.whispers.iter().position(|w| w.name.eq_ignore_ascii_case(name)) {
            if level.is_some() {
                self.whispers[i].level = level;
            }
            return i;
        }
        let offset = self.whispers.last().map_or(Vec2::ZERO, |w| w.offset + WHISPER_STEP);
        self.whispers.push(Whisper { name: name.into(), level, lines: Vec::new(), input: TextInput::new(CHAT_MSG_LIMIT), offset });
        self.whispers.len() - 1
    }

    /// Sends what's typed in whisper window `i`.
    fn send_whisper(&mut self, i: usize) {
        let Some(w) = self.whispers.get_mut(i) else { return };
        let body = w.input.text.trim().to_string();
        if body.is_empty() {
            return;
        }
        w.input.clear();
        let name = w.name.clone();
        let me = self.me.clone();
        w.lines.push((me.clone(), body.clone()));
        let index = CHANNELS.iter().position(|(c, ..)| *c == Channel::Whisper).unwrap_or(1) as u8;
        self.said.push((index, name.clone(), body.clone()));
        self.whispered.retain(|n| *n != name);
        self.whispered.insert(0, name.clone());
        self.whispered.truncate(WHISPER_KEPT);
        self.log(ChatMessage { channel: Channel::Whisper, sender: me, target: name, body });
    }

    /// A whisper window's key: which window, and the `CHATGUI.ini` control.
    fn whisper_key(key: &str) -> Option<(usize, &str)> {
        let (control, i) = key.split_once('#')?;
        Some((i.parse().ok()?, control))
    }

    /// The whisper windows, the last on top; each control's key ends `#` and its window.
    fn whisper_windows(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        for i in 0..self.whispers.len() {
            let first = self.hot.len();
            self.offsets.insert("2232", self.whispers[i].offset);
            self.control_as(gfx, f, "0-2232", Some("csbottombg"), false);
            for (key, section) in [("2232-2234", "cssend"), ("2232-2336", "csclose"), ("2232-2334", "cscloseico")] {
                let held = self.down.as_deref() == Some(&format!("{key}#{i}"));
                self.control_as(gfx, f, key, Some(section), held);
            }
            let w = &self.whispers[i];
            let (name, level) = (w.name.clone(), w.level);
            self.text(gfx, f, "2232-2008", &name, dpi);
            if let Some(level) = level {
                self.control_as(gfx, f, "2232-2012", Some("cschatgrade"), false);
                self.text(gfx, f, "2232-2013", &level.to_string(), dpi);
            }
            // The log, newest at the bottom, as many lines as fit.
            if let Some(at) = self.at("2232-2005") {
                let size = self.size("2232-2005");
                let rows = (size.y / CHAT_LINE) as usize;
                let mut lines: Vec<Vec<Piece>> = Vec::new();
                for (who, body) in &self.whispers[i].lines {
                    let mut row = self.pieces(who, MSG_SELF);
                    row.extend(self.pieces(": ", MSG_LINK));
                    row.extend(self.pieces(body, MSG_BODY));
                    lines.push(row);
                }
                for (r, row) in lines.iter().rev().take(rows).rev().enumerate() {
                    self.rich(gfx, f, row, at + Vec2::new(4.0, r as f32 * CHAT_LINE), dpi, now);
                }
            }
            let focused = self.chat_focus == ChatFocus::Whisper(i);
            std::mem::swap(&mut self.chat_input, &mut self.whispers[i].input);
            self.draw_input(gfx, f, "2232-2007", focused, dpi, now);
            std::mem::swap(&mut self.chat_input, &mut self.whispers[i].input);
            let lines = &mut self.whispers[i].lines;
            lines.drain(..lines.len().saturating_sub(WHISPER_LINES));
            for (key, ..) in &mut self.hot[first..] {
                key.push_str(&format!("#{i}"));
            }
        }
        self.offsets.remove("2232");
    }

    /// `CDlgXp::SetReborn`'s buttons, while the dead may rise.
    fn revive_buttons(&mut self, gfx: &mut Gfx, f: &mut Frame) {
        if !self.revive {
            return;
        }
        let at = self.screen - REVIVE_AT;
        for (section, key, x) in REVIVE {
            let Some(path) = self.picture(section, 0).cloned() else { continue };
            let Some(tex) = gfx.texture_size(&path) else { continue };
            let at = at + Vec2::X * x;
            let size = Vec2::splat(SPELL_CELL);
            f.quad(&path, at, size, [0.0, 0.0, SPELL_CELL / tex.x, SPELL_CELL / tex.y], WHITE);
            self.hot.push((key.into(), at, size, true));
        }
    }

    fn offered(&self, slot: usize) -> bool {
        self.trade.as_ref().is_some_and(|t| t.offered.contains(&slot))
    }

    pub fn open_trade(&mut self, name: String, level: u32, revision: u64) {
        self.picking_trader = false;
        let mut silver_input = TextInput::new(10);
        silver_input.insert("0");
        self.trade = Some(Trade {
            name, level, revision, silver_input, offered: Vec::new(), theirs: Vec::new(),
            agreed: false, they_agreed: false, silver: 0, their_silver: 0, pending_silver: false,
        });
    }

    pub fn close_trade(&mut self) {
        self.trade = None;
        if self.chat_focus == ChatFocus::TradeSilver {
            self.chat_focus = ChatFocus::None;
        }
    }

    pub fn trade_silver(&mut self, mine: bool, amount: u32, revision: u64) {
        let Some(t) = &mut self.trade else { return };
        if mine {
            t.silver = amount;
            t.pending_silver = false;
            if self.chat_focus != ChatFocus::TradeSilver {
                t.silver_input.clear();
                t.silver_input.insert(&amount.to_string());
            }
        } else {
            t.their_silver = amount;
        }
        if revision != t.revision {
            (t.agreed, t.they_agreed, t.revision) = (false, false, revision);
        }
    }

    fn submit_trade_silver(&mut self) -> bool {
        let Some(t) = &mut self.trade else { return false };
        if t.pending_silver {
            return true;
        }
        let text = &t.silver_input.text;
        let Ok(amount) = (if text.is_empty() { Ok(0) } else { text.parse::<u32>() }) else {
            self.notice(100075, "");
            return true;
        };
        if amount == t.silver {
            return false;
        }
        t.pending_silver = true;
        self.trade_acts.push(TradeAct::Silver(amount));
        true
    }

    pub fn trade_offered(&mut self, slot: Option<usize>, stack: net::Stack, revision: u64) {
        let [id, amount] = stack;
        let Some(t) = &mut self.trade else { return };
        if let Some(slot) = slot {
            t.offered.push(slot);
        } else {
            t.theirs.push(Stack { id, amount });
        }
        (t.agreed, t.they_agreed, t.revision) = (false, false, revision);
    }

    pub fn trade_agreed(&mut self, mine: bool) {
        if let Some(t) = &mut self.trade {
            if mine {
                t.agreed = true;
            } else {
                t.they_agreed = true;
            }
        }
    }

    /// `CDlgTrade`: the other's stacks on the left, the hero's on the right.
    fn trade_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(t) = &self.trade else { return };
        let (name, level, agreed, they_agreed) = (t.name.clone(), t.level, t.agreed, t.they_agreed);
        let their_silver = t.their_silver.to_string();
        let silver_input = t.silver_input.clone();
        let theirs = t.theirs.clone();
        let mine: Vec<Stack> = t.offered.iter().filter_map(|&i| self.inv.bag[i]).collect();
        self.control(gfx, f, "0-137", false);
        self.text(gfx, f, "137-1146", &name, dpi);
        if let Some(at) = self.at("137-1149") {
            self.font.draw(gfx, f, &level.to_string(), at, PX, MSG_BODY, dpi);
        }
        for (key, stacks) in [("137-1140", &theirs), ("137-1141", &mine)] {
            let Some(grid) = self.at(key) else { continue };
            self.hot.push((key.into(), grid, self.size(key), false));
            for (i, &stack) in stacks.iter().enumerate().take(TRADE_SLOTS) {
                let at = grid + CELL * Vec2::new((i % TRADE_COLUMNS) as f32, (i / TRADE_COLUMNS) as f32) + FRAME;
                let size = Vec2::splat(40.0);
                self.slot_light(gfx, f, stack.id, at, size, now);
                self.icon_at(gfx, f, stack.id, at, size, ICON);
                self.stack_count(gfx, f, stack, at + size);
            }
        }
        self.text(gfx, f, "137-1142", &their_silver, dpi);
        self.draw_field(gfx, f, "137-1570", Some(&silver_input), self.chat_focus == ChatFocus::TradeSilver, dpi, now);
        self.control(gfx, f, "137-1181", they_agreed);
        self.button(gfx, f, "137-1145", "faction_confirm_sbtn");
        // `CDlgTrade::OnInitDialog` gives Agree `Button8` and the corner X `Button5`.
        self.control_as(gfx, f, "137-1139", Some("button8"), agreed || self.down.as_deref() == Some("137-1139"));
        self.button(gfx, f, "137-1138", "button5");
        self.control(gfx, f, "137-1571", self.down.as_deref() == Some("137-1571"));
    }

    pub fn open_shop(&mut self, npc: u32, items: Vec<u32>) {
        self.shop = Some(ShopUi { npc, items, page: 0, selling: false });
        self.bag = true;
    }

    pub fn close_shop(&mut self) {
        self.shop = None;
    }

    pub fn shop_open(&self) -> bool {
        self.shop.is_some()
    }

    /// `CDlgNpcBuy` (window 152, `Dialog11`): 4 × 5 grid of shop wares, page arrows, Sell toggle,
    /// and Close (in Help's slot, matching the bag window).
    fn shop_window(&mut self, gfx: &mut Gfx, f: &mut Frame, now: f64) {
        let Some(shop) = &self.shop else { return };
        let (page, selling) = (shop.page, shop.selling);
        let start = page * SHOP_SLOTS;
        let has_prev = page > 0;
        let has_next = start + SHOP_SLOTS < shop.items.len();
        let page_items: Vec<(usize, u32)> = shop
            .items
            .iter()
            .copied()
            .enumerate()
            .skip(start)
            .take(SHOP_SLOTS)
            .collect();
        self.control_as(gfx, f, "0-152", Some("dialog11"), false);
        if let Some(grid) = self.at("152-1552") {
            self.hot.push(("152-1552".into(), grid, self.size("152-1552"), false));
            for (slot, (idx, id)) in page_items.into_iter().enumerate() {
                let at = grid + CELL * Vec2::new((slot % SHOP_COLS) as f32, (slot / SHOP_COLS) as f32);
                self.hot.push((format!("shop {idx}"), at, Vec2::splat(CELL), false));
                let box_at = at + FRAME;
                let box_size = Vec2::splat(40.0);
                self.slot_light(gfx, f, id, box_at, box_size, now);
                self.icon_at(gfx, f, id, box_at, box_size, ICON);
                if is_arrow(id) {
                    self.stack_count(gfx, f, Stack { id, amount: 500 }, box_at + box_size);
                }
            }
        }
        if has_prev {
            self.button(gfx, f, "152-1550", "button203");
        }
        if has_next {
            self.button(gfx, f, "152-1551", "button204");
        }
        self.control_as(gfx, f, "152-1553", Some("sellbtn"), selling || self.down.as_deref() == Some("152-1553"));
        if let Some(help) = self.controls.get("152-1667").map(|c| (c.pos, c.size)) {
            self.controls.entry("152-1104".into()).and_modify(|close| {
                close.pos = help.0;
                close.size = help.1;
            });
        }
        self.button(gfx, f, "152-1104", "public_closebtn");
    }

    pub fn open_npc_dialog(&mut self, dialog: net::NpcDialog) {
        let limit = dialog.input.as_ref().map_or(0, |i| usize::from(i.max_len.max(1)));
        self.npc_dialog = Some(NpcDialogUi { dialog, input: TextInput::new(limit) });
    }

    pub fn close_npc_dialog(&mut self) {
        self.npc_dialog = None;
        if self.chat_focus == ChatFocus::NpcInput {
            self.chat_focus = ChatFocus::None;
        }
    }

    pub fn npc_dialog_open(&self) -> bool {
        self.npc_dialog.is_some()
    }

    fn submit_npc_input(&mut self) {
        let Some(dlg) = self.npc_dialog.take() else { return };
        if self.chat_focus == ChatFocus::NpcInput {
            self.chat_focus = ChatFocus::None;
        }
        if let Some(input) = dlg.dialog.input {
            self.npc_replies.push((input.id, dlg.input.text));
        }
    }

    /// `CDlgTask` (window 173, `Dialog23`): 544 px wide, top-centered, portrait at (10, 30) 64×64,
    /// yellow text at x=84 (or 22 without face), 2-column white/red-hover links at x=22 and x=282.
    fn npc_dialog_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(dlg) = self.npc_dialog.as_ref() else { return };
        const W: f32 = 544.0;
        const FACE_POS: Vec2 = Vec2::new(10.0, 30.0);
        const FACE_SIZE: Vec2 = Vec2::splat(64.0);
        const TEXT_Y: f32 = 30.0;
        const LINKS_MIN_Y: f32 = 104.0;
        const LINK_X: [f32; 2] = [22.0, 282.0];
        const LINK_W: f32 = 210.0;
        const CLOSE_POS: Vec2 = Vec2::new(512.0, 8.0);
        const CLOSE_SIZE: Vec2 = Vec2::splat(20.0);
        const YELLOW: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
        const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

        let line_h = PX + 4.0;
        let face = dlg.dialog.face;
        let text_x = if face.is_some() { 84.0 } else { 22.0 };
        let text_w = W - text_x - 24.0;

        let mut text_lines = Vec::new();
        for line in &dlg.dialog.text {
            text_lines.extend(self.font.wrap(line, text_w, PX));
        }
        let mut y = TEXT_Y + text_lines.len() as f32 * line_h;
        if face.is_some() {
            y = y.max(LINKS_MIN_Y);
        }

        struct LinkLayout {
            id: u8,
            pos: Vec2,
            size: Vec2,
            lines: Vec<String>,
        }
        let mut links = Vec::with_capacity(dlg.dialog.options.len());
        for pair in dlg.dialog.options.chunks(2) {
            let mut row_h = 0.0f32;
            for (col, opt) in pair.iter().enumerate() {
                let wrapped = self.font.wrap(&opt.text, LINK_W, PX);
                let w = wrapped
                    .iter()
                    .map(|l| self.font.width(l, PX))
                    .fold(0.0f32, f32::max)
                    .min(LINK_W)
                    .max(24.0);
                let h = (wrapped.len().max(1) as f32) * line_h;
                row_h = row_h.max(h);
                links.push(LinkLayout {
                    id: opt.id,
                    pos: Vec2::new(LINK_X[col], y),
                    size: Vec2::new(w, h),
                    lines: wrapped,
                });
            }
            y += row_h;
        }

        let input_meta = dlg.dialog.input.as_ref().map(|i| (i.prompt.clone(), dlg.input.clone()));
        let input_y = y + 4.0;
        if input_meta.is_some() {
            y += 28.0;
        }
        let h = (y + 22.0).max(140.0);
        let origin = Vec2::new(((self.screen.x - W) * 0.5).round(), 0.0);

        if let Some(path) = self.picture("dialog23", 0).cloned()
            && let Some(tex) = gfx.texture_size(&path)
        {
            // `CDlgTask::ShowBg` blits the 544×200 source rect from the power-of-two `DialogTask.dds`.
            let uv = [0.0, 0.0, (W / tex.x).min(1.0), (200.0 / tex.y).min(1.0)];
            f.quad(&path, origin, Vec2::new(W, h), uv, [1.0; 4]);
        }
        self.hot.push(("0-173".into(), origin, Vec2::new(W, h), false));

        if let Some(face) = face {
            let path = format!("data/npcface/{face}.dds");
            if gfx.texture_size(&path).is_some() {
                f.sprite(&path, origin + FACE_POS, FACE_SIZE);
            }
        }

        let close_at = origin + CLOSE_POS;
        let close_down = self.down.as_deref() == Some("173-1180");
        if let Some(path) = self.picture("button5", close_down as usize).cloned() {
            self.pic(gfx, f, &path, close_at);
        }
        self.hot.push(("173-1180".into(), close_at, CLOSE_SIZE, true));

        for (i, line) in text_lines.iter().enumerate() {
            let pos = origin + Vec2::new(text_x, TEXT_Y + i as f32 * line_h);
            self.font.draw(gfx, f, line, pos, PX, YELLOW, dpi);
        }

        for link in links {
            let at = origin + link.pos;
            let hovered = self.mouse.cmpge(at).all() && self.mouse.cmplt(at + link.size).all();
            let color = if hovered { RED } else { WHITE };
            for (i, line) in link.lines.iter().enumerate() {
                self.font.draw(gfx, f, line, at + Vec2::new(0.0, i as f32 * line_h), PX, color, dpi);
            }
            self.hot.push((format!("npc option {}", link.id), at, link.size, true));
        }

        if let Some((prompt, input)) = input_meta {
            let mut field_x = LINK_X[0];
            if !prompt.is_empty() {
                self.font.draw(gfx, f, &prompt, origin + Vec2::new(field_x, input_y + 2.0), PX, WHITE, dpi);
                field_x += self.font.width(&prompt, PX) + 8.0;
            }
            let field_at = origin + Vec2::new(field_x, input_y);
            let field_size = Vec2::new(150.0, 20.0);
            kit::fill(gfx, f, field_at, field_size, [0.0, 0.0, 0.0, 0.65]);
            kit::outline(gfx, f, field_at, field_size, [0.7, 0.6, 0.4, 0.9]);
            self.hot.push(("173-1093".into(), field_at, field_size, false));
            let text_at = field_at + Vec2::new(4.0, 3.0);
            self.font.draw(gfx, f, &input.text, text_at, PX, WHITE, dpi);
            if self.chat_focus == ChatFocus::NpcInput && ((now / 500.0) as u64).is_multiple_of(2) {
                let cx = self.font.width(&input.text[..input.cursor], PX);
                kit::fill(gfx, f, text_at + Vec2::new(cx, 0.0), Vec2::new(1.0, PX), WHITE);
            }
            let btn_at = field_at + Vec2::new(field_size.x + 6.0, 0.0);
            let btn_size = Vec2::splat(20.0);
            let btn_down = self.down.as_deref() == Some("173-1549");
            if let Some(path) = self.picture("button230", btn_down as usize).cloned() {
                self.pic(gfx, f, &path, btn_at);
            }
            self.hot.push(("173-1549".into(), btn_at, btn_size, true));
        }
    }

    pub fn team_roster(&mut self, roster: Vec<net::TeamMember>, rules: net::TeamRules, me: u32) {
        self.team_self = me;
        self.team_rules = rules;
        self.team_settings &= roster.first().is_some_and(|p| p.id == me);
        self.team_selected = self.team_selected.filter(|id| roster.iter().any(|member| member.id == *id));
        self.team = roster;
    }

    pub fn team_request(&mut self, id: u32, name: String, invite: bool) {
        self.team_request_gone(id);
        self.team_requests.push(TeamRequest { id, name, invite });
    }

    pub fn team_request_gone(&mut self, id: u32) {
        self.team_requests.retain(|request| request.id != id);
    }

    pub(crate) fn on_team(&self, id: u32) -> bool {
        self.team.iter().any(|member| member.id == id)
    }

    fn team_is_leader(&self) -> bool {
        self.team.first().is_some_and(|p| p.id == self.team_self)
    }

    fn team_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if self.team_open {
            self.control(gfx, f, "0-141", false);
            let members = self.team.clone();
            let leader = self.team_is_leader();
            for (i, member) in members.iter().enumerate() {
                let key = format!("141-{}", 1643 + i);
                let Some(at) = self.at(&key) else { continue };
                let size = self.size(&key);
                let path = if matches!(member.body, 1 | 2 | 99) { "data/playerface/201.dds" } else { "data/playerface/1.dds" };
                if gfx.texture_size(path).is_some() {
                    f.sprite(path, at, size);
                }
                if i == 0 && let Some(path) = self.picture("teamleaderflag", 0) {
                    self.pic(gfx, f, path, at);
                }
                if self.team_selected == Some(member.id) {
                    kit::outline(gfx, f, at, size, MSG_BODY);
                }
                self.hot.push((key, at, size, true));
                if self.mouse.cmpge(at).all() && self.mouse.cmplt(at + size).all() {
                    self.font.draw(gfx, f, &member.name, at + Vec2::new(0.0, size.y), PX, WHITE, dpi);
                }
            }
            let first = if members.is_empty() { "button190" } else if leader { "button192" } else { "button193" };
            self.control_as(gfx, f, "141-1640", Some(first), self.picking_team == Some(true) || self.down.as_deref() == Some("141-1640"));
            if members.is_empty() || leader {
                let picked = self.picking_team == Some(false) || self.down.as_deref() == Some("141-1641");
                self.control_as(gfx, f, "141-1641", Some(if leader { "button194" } else { "button191" }), picked);
            }
            if leader {
                self.control_as(gfx, f, "141-1648", Some("button197"), self.team_settings);
                if self.team_settings {
                    self.control_as(gfx, f, "268-1650", Some("check190"), !self.team_rules.recruiting);
                    self.control_as(gfx, f, "268-1651", Some("check191"), self.team_rules.silver);
                    self.control_as(gfx, f, "268-1652", Some("check192"), self.team_rules.items);
                }
            }
            if leader && self.team_selected.is_some_and(|id| id != members[0].id) {
                self.button(gfx, f, "141-1649", "button195");
            }
            self.button(gfx, f, "141-1642", "button5");
        }
        if let Some(request) = self.team_requests.first() {
            let line = self.strings.get(&(if request.invite { 10003 } else { 10002 })).cloned().unwrap_or_default();
            let name = request.name.clone();
            self.control_as(gfx, f, "0-456", Some("dialog15"), false);
            self.text(gfx, f, "456-3023", &name, dpi);
            self.text(gfx, f, "456-1458", &line, dpi);
            self.button(gfx, f, "456-1665", "button8");
            self.button(gfx, f, "456-1664", "button7");
        }
    }

    fn log(&mut self, message: ChatMessage) {
        self.chat_messages.push(message);
        if self.chat_messages.len() > CHAT_MAX_MESSAGES {
            let drop = self.chat_messages.len() - CHAT_MAX_MESSAGES;
            self.chat_messages.drain(..drop);
        }
        self.chat_scroll = 0;
    }

    /// Overhead speech bubble (`CSayHello::ShowWords`, `ani/common.ani` `[Dialog]`), `head` on
    /// screen. Within 100 px of a screen side it opens away from it, else the way the hero faces.
    #[allow(clippy::too_many_arguments)]
    pub fn speech_bubble(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        bubble: Option<&(String, f64)>,
        head: Vec2,
        dir: u8,
        screen: Vec2,
        dpi: f32,
        now: f64,
    ) {
        let Some((text, since)) = bubble else {
            return;
        };
        if now - *since > BUBBLE_MS || self.dialog_bubble.len() < 2 {
            return;
        }
        // `CSayHello::ShowWords` opens `DialogL` (to the right) for directions 1 to 4.
        let right_side = head.x < 100.0 || (head.x <= screen.x - 100.0 && (dir + 7) % 8 <= 3);
        let (frame, dx) = if right_side { (0, 0.0) } else { (1, BUBBLE_LEFT_X) };
        let at = Vec2::new(head.x + dx, head.y + BUBBLE_Y);
        self.pic(gfx, f, &self.dialog_bubble[frame], at);
        let text_at = at + BUBBLE_TEXT_PAD;
        for (i, line) in self.font.wrap(text, BUBBLE_WRAP_W, PX).into_iter().enumerate() {
            let pieces = self.pieces(&line, MSG_BODY);
            self.rich(gfx, f, &pieces, text_at + Vec2::new(0.0, i as f32 * PX), dpi, now);
        }
    }

    /// Text split into runs and `#NN` emotions (`CMyBitmap::ShowEmotionStringEx`).
    fn pieces(&self, text: &str, color: [f32; 4]) -> Vec<Piece> {
        let mut out: Vec<Piece> = Vec::new();
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            if let Some(n) = (c as u32).checked_sub(EMOTE).map(|n| n as usize).filter(|&n| n < self.emotions.len()) {
                out.push(Piece::Emotion(n));
                rest = &rest[c.len_utf8()..];
                continue;
            }
            match out.last_mut() {
                Some(Piece::Text(_, s)) => s.push(c),
                _ => out.push(Piece::Text(color, c.to_string())),
            }
            rest = &rest[c.len_utf8()..];
        }
        // One piece per character, so a line can break anywhere.
        out.into_iter()
            .flat_map(|p| match p {
                Piece::Text(c, s) => s.chars().map(|ch| Piece::Text(c, ch.to_string())).collect(),
                e => vec![e],
            })
            .collect()
    }

    fn piece_width(&self, p: &Piece) -> f32 {
        match p {
            Piece::Text(_, s) => self.font.width(s, PX),
            Piece::Emotion(_) => EMOTION,
        }
    }

    /// A line of pieces, black-shadowed, emotions centred on the text.
    fn rich(&self, gfx: &mut Gfx, f: &mut Frame, pieces: &[Piece], at: Vec2, dpi: f32, now: f64) {
        let mut x = at.x;
        for p in pieces {
            match p {
                Piece::Text(color, text) => {
                    let p = Vec2::new(x, at.y);
                    self.font.draw(gfx, f, text, p + Vec2::ONE, PX, BLACK, dpi);
                    self.font.draw(gfx, f, text, p, PX, *color, dpi);
                }
                Piece::Emotion(n) => {
                    let p = Vec2::new(x, at.y + ((PX - EMOTION) / 2.0).floor());
                    self.emotion(gfx, f, *n, p, now);
                }
            }
            x += self.piece_width(p);
        }
    }

    fn emotion(&self, gfx: &mut Gfx, f: &mut Frame, n: usize, at: Vec2, now: f64) {
        let Some(frames) = self.emotions.get(n).filter(|fs| !fs.is_empty()) else { return };
        let path = &frames[(now as u64 / 300) as usize % frames.len()];
        if gfx.texture_size(path).is_some() {
            f.quad(path, at, Vec2::splat(EMOTION), [0.0, 0.0, EMOTION / 32.0, EMOTION / 32.0], WHITE);
        }
        for other in frames {
            gfx.texture_size(other);
        }
    }

    fn action_panel(&mut self, gfx: &mut Gfx, f: &mut Frame, panel: ActionPanel, now: f64) {
        if let (Some(at), Some(path)) = (self.at("0-367"), self.picture("action_dialogactbg", 0).cloned())
            && let Some(tex) = gfx.texture_size(&path)
        {
            let at = at + Vec2::new(0.0, 20.0);
            let size = Vec2::new(EMOTION_W, EMOTION_BG.y);
            f.quad(&path, at, size, [0.0, 0.0, EMOTION_BG.x / tex.x, EMOTION_BG.y / tex.y], WHITE);
            self.hot.push(("0-367".into(), at, size, false));
        }
        let actions = matches!(panel, ActionPanel::Actions);
        for (key, section, selected) in [
            ("367-2475", "action_actbtn", actions),
            ("367-2476", "action_phizbtn", !actions),
            ("367-2477", "action_mutbtn", false),
            ("367-2718", "action_dancebtn", false),
        ] {
            self.control_as(gfx, f, key, Some(section), selected);
        }
        let ActionPanel::Emoticons(page) = panel else {
            for (i, (key, _)) in ACTIONS.iter().enumerate() {
                self.button(gfx, f, key, &format!("action_act{i}btn"));
            }
            return;
        };
        let Some(at) = self.at("0-274") else { return };
        let first = page * EMOTION_PAGE;
        let gap = ((EMOTION_W / 8.0 - EMOTION) / 2.0).trunc();
        let step = Vec2::new(2.0 * gap + EMOTION, EMOTION);
        for i in 0..EMOTION_PAGE.min(self.emotions.len().saturating_sub(first)) {
            let cell = at + step * Vec2::new((i % 8) as f32, (i / 8) as f32);
            self.emotion(gfx, f, first + i, cell + Vec2::new(gap, 0.0), now);
            self.hot.push((format!("emotion {}", first + i), cell, step, true));
        }
        self.button(gfx, f, "274-1721", "button500");
        self.button(gfx, f, "274-1722", "button501");
    }

    pub fn scroll_chat(&mut self, delta: i32) -> bool {
        let Some((at, size)) = self.chat_log_rect else {
            return false;
        };
        if !(self.mouse.cmpge(at).all() && self.mouse.cmplt(at + size).all()) {
            return false;
        }
        if delta > 0 {
            self.chat_scroll = self.chat_scroll.saturating_add(delta as usize);
        } else {
            self.chat_scroll = self.chat_scroll.saturating_sub(delta.unsigned_abs() as usize);
        }
        true
    }

    fn minimap_rect(&self, inner_size: Vec2) -> (Vec2, Vec2, Vec2) {
        let outer_size = inner_size + Vec2::splat(2.0 * FRAME_EDGE);
        let outer_pos = Vec2::new(self.screen.x - outer_size.x - MINIMAP_MARGIN, MINIMAP_MARGIN);
        let inner_pos = outer_pos + Vec2::splat(FRAME_EDGE);
        (outer_pos, outer_size, inner_pos)
    }

    pub(crate) fn open_minimap(&mut self) {
        self.minimap_open = true;
    }

    pub(crate) fn minimap_point(&self) -> Option<Vec2> {
        if self.hit(self.mouse) != Some("minimap") {
            return None;
        }
        let (_, _, inner_pos) = self.minimap_rect(self.minimap_inner);
        Some(self.minimap_origin + (self.mouse - inner_pos) / self.minimap_scale)
    }

    fn minimap_button(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, section: &str, at: Vec2, size: Vec2, on: bool) {
        if let Some(path) = self.picture(section, on as usize).cloned() {
            self.pic(gfx, f, &path, at);
        }
        self.hot.push((key.to_string(), at, size, true));
    }

    fn minimap(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        run: bool,
        world: &World,
        hero_pos: Vec2,
        hero_route: &[Vec2],
    ) {
        let bg_size = Vec2::new(world.tiles_w.max(1) as f32, world.tiles_h.max(1) as f32) * world.tile_px;
        let inner_size = (bg_size * (MINIMAP_MAX / bg_size.max_element()))
            .round()
            .clamp(Vec2::splat(64.0), Vec2::splat(MINIMAP_MAX));
        self.minimap_inner = inner_size;
        let (outer_pos, outer_size, inner_pos) = self.minimap_rect(inner_size);

        // Walk/Run (Check40, 38 × 37) and Map Close/Open (Check43, 36 × 36) sit tightly beside
        // the minimap when open, and together at the top-right corner when closed.
        let right = if self.minimap_open {
            outer_pos.x - 6.0
        } else {
            self.screen.x - MINIMAP_MARGIN
        };
        let top = MINIMAP_MARGIN + 2.0;
        self.minimap_button(
            gfx,
            f,
            "579-4167",
            "check40",
            Vec2::new(right - 80.0, top),
            Vec2::new(38.0, 37.0),
            run,
        );
        self.minimap_button(
            gfx,
            f,
            "579-4166",
            "check43",
            Vec2::new(right - 36.0, top + if self.minimap_open { 4.0 } else { 0.0 }),
            Vec2::new(36.0, if self.minimap_open { 26.0 } else { 36.0 }),
            self.minimap_open,
        );
        if !self.minimap_open {
            return;
        }

        let inner_max = inner_pos + inner_size;
        self.hot.push(("minimap-frame".into(), outer_pos, outer_size, false));
        self.hot.push(("minimap".into(), inner_pos, inner_size, false));

        let bg_min = world.tile_origin;
        let bg_max = bg_min + bg_size;
        // Cover the inner rect with no gaps; inner_size already matches bg_size's aspect ratio.
        let base_scale = (inner_size.x / bg_size.x).max(inner_size.y / bg_size.y);
        let zoom = MINIMAP_MAX_SCALE.powf(self.minimap_zoom as f32 / MINIMAP_MAX_ZOOM as f32);
        let scale = base_scale * zoom;
        let view = inner_size / scale;
        let desired = hero_pos - view / 2.0;
        let clamp_axis = |d: f32, lo: f32, hi: f32, span: f32, v: f32| {
            if span <= v { lo - (v - span) / 2.0 } else { d.clamp(lo, hi - v) }
        };
        let origin = Vec2::new(
            clamp_axis(desired.x, bg_min.x, bg_max.x, bg_size.x, view.x),
            clamp_axis(desired.y, bg_min.y, bg_max.y, bg_size.y, view.y),
        );
        self.minimap_origin = origin;
        self.minimap_scale = scale;

        if !gfx.has("white") {
            gfx.upload("white", &tq::tex::Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        let full = [0.0, 0.0, 1.0, 1.0];
        f.quad("white", inner_pos, inner_size, full, [0.04, 0.06, 0.09, 0.85]);

        if gfx.has("minimap") {
            let p0 = inner_pos + (bg_min - origin) * scale;
            let p1 = p0 + bg_size * scale;
            let c0 = p0.max(inner_pos);
            let c1 = p1.min(inner_max);
            if c0.x < c1.x && c0.y < c1.y {
                let span = p1 - p0;
                let uv = [
                    (c0.x - p0.x) / span.x,
                    (c0.y - p0.y) / span.y,
                    (c1.x - p0.x) / span.x,
                    (c1.y - p0.y) / span.y,
                ];
                f.quad("minimap", c0, c1 - c0, uv, WHITE);
            }
        }

        if let Some(&goal) = hero_route.last() {
            let to_map = |p: Vec2| inner_pos + (p - origin) * scale;
            // A dot every 4 px back from the goal, so they stay put as the hero walks.
            let corners: Vec<Vec2> =
                hero_route.iter().rev().copied().chain([hero_pos]).map(to_map).collect();
            let mut gap = 0.0;
            for pair in corners.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let len = a.distance(b);
                while gap <= len {
                    let p = a.lerp(b, gap / len.max(1e-3));
                    if p.cmpge(inner_pos + 1.0).all() && p.cmple(inner_max - 1.0).all() {
                        let q = p.round();
                        f.quad("white", q - 2.0, Vec2::splat(4.0), full, [0.0, 0.0, 0.0, 0.5]);
                        f.quad("white", q - 1.0, Vec2::splat(2.0), full, [1.0, 0.88, 0.25, 0.95]);
                    }
                    gap += 4.0;
                }
                gap -= len;
            }
            let p = to_map(goal);
            if p.cmpge(inner_pos + 2.0).all() && p.cmple(inner_max - 2.0).all() {
                let q = p.round();
                f.quad("white", q - 3.0, Vec2::splat(6.0), full, [0.0, 0.0, 0.0, 0.8]);
                f.quad("white", q - 2.0, Vec2::splat(4.0), full, [1.0, 0.35, 0.15, 1.0]);
            }
        }

        if let Some(path) = self.hero_icon.as_deref()
            && let Some(size) = gfx.texture_size(path)
        {
            let p0 = (inner_pos + (hero_pos - origin) * scale - size / 2.0).round();
            let p1 = p0 + size;
            let c0 = p0.max(inner_pos);
            let c1 = p1.min(inner_max);
            if c0.x < c1.x && c0.y < c1.y {
                let uv = [
                    (c0.x - p0.x) / size.x,
                    (c0.y - p0.y) / size.y,
                    (c1.x - p0.x) / size.x,
                    (c1.y - p0.y) / size.y,
                ];
                f.quad(path, c0, c1 - c0, uv, WHITE);
            }
        }

        if let Some(path) = self.picture("smallwindow_smallwindowbg", 0).cloned()
            && let Some(tex) = gfx.texture_size(&path)
        {
            let (cw, ch) = (FRAME_CONTENT.x, FRAME_CONTENT.y);
            let (c, e) = (FRAME_CORNER, FRAME_EDGE);
            let (ew, eh) = (outer_size.x - 2.0 * c, outer_size.y - 2.0 * c);
            let slice = |f: &mut Frame, pos: Vec2, size: Vec2, x0: f32, y0: f32, x1: f32, y1: f32| {
                f.quad(&path, pos, size, [x0 / tex.x, y0 / tex.y, x1 / tex.x, y1 / tex.y], WHITE);
            };
            slice(f, outer_pos, Vec2::splat(c), 0.0, 0.0, c, c);
            slice(f, outer_pos + Vec2::new(outer_size.x - c, 0.0), Vec2::splat(c), cw - c, 0.0, cw, c);
            slice(f, outer_pos + Vec2::new(0.0, outer_size.y - c), Vec2::splat(c), 0.0, ch - c, c, ch);
            slice(f, outer_pos + outer_size - Vec2::splat(c), Vec2::splat(c), cw - c, ch - c, cw, ch);
            slice(f, outer_pos + Vec2::new(c, 0.0), Vec2::new(ew, e), c, 0.0, c + ew, e);
            slice(f, outer_pos + Vec2::new(c, outer_size.y - e), Vec2::new(ew, e), c, ch - e, c + ew, ch);
            slice(f, outer_pos + Vec2::new(0.0, c), Vec2::new(e, eh), 0.0, c, e, c + eh);
            slice(f, outer_pos + Vec2::new(outer_size.x - e, c), Vec2::new(e, eh), cw - e, c, cw, c + eh);
        }

        // Original client overlays the magnifying-glass buttons (0-1199 / 0-1200) inside the top-right.
        for (key, section, dx) in [("minimap-in", "button00", -42.0), ("minimap-out", "button01", -22.0)] {
            let held = self.down.as_deref() == Some(key);
            self.minimap_button(
                gfx,
                f,
                key,
                section,
                Vec2::new(inner_max.x + dx, inner_pos.y + 4.0),
                Vec2::new(18.0, 20.0),
                held,
            );
        }
    }

    /// The attribute panel that opens beside the character window.
    /// The character page: `Dialog7`'s lines, 26 px apart, and its box of attributes, as text.
    fn role(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        let Some(at) = self.at("0-132") else { return };
        let right = at.x + self.size("0-132").x - 12.0;
        let level = hero.level.to_string();
        let exp = format!("%{:.1}", hero.exp_ratio() * 100.0).replace('.', ",");
        let lines = [
            ("İsim", hero.name.as_str()),
            ("Seviye", level.as_str()),
            ("Tecrübe", exp.as_str()),
            ("Sınıf", self.profession_name(hero.profession)),
            ("PK Puanı", "0"),
            ("Eş", ""),
            ("Lonca", ""),
            ("Pozisyon", ""),
            ("Unvan", ""),
        ];
        for (i, (label, value)) in lines.iter().enumerate() {
            kit::line(gfx, f, &self.font, at + Vec2::new(12.0, 12.0 + i as f32 * 23.0), right, label, value, dpi);
        }
        let (box_at, box_size) = (at + Vec2::new(8.0, 222.0), Vec2::new(self.size("0-132").x - 16.0, 118.0));
        kit::inset(gfx, f, box_at, box_size);
        let half = box_size.x / 2.0;
        let cells = [
            [("Kuvvet", ""), ("Çeviklik", "")],
            [("Hayatiyet", ""), ("Maneviyat", "")],
        ];
        for (row, pair) in cells.iter().enumerate() {
            for (col, (label, value)) in pair.iter().enumerate() {
                let p = box_at + Vec2::new(10.0 + col as f32 * half, 12.0 + row as f32 * 30.0);
                kit::line(gfx, f, &self.font, p, p.x + half - 20.0, label, value, dpi);
            }
        }
        let p = box_at + Vec2::new(10.0, 72.0);
        kit::line(gfx, f, &self.font, p, box_at.x + box_size.x - 10.0, "Öznitelik Puanı", "0", dpi);
    }

    fn attributes(&mut self, gfx: &mut Gfx, f: &mut Frame, stats: &Stats, dpi: f32) {
        if let (Some(at), Some(path)) = (self.at("0-451"), self.picture("main3_rolebg", 0).cloned())
            && let Some(tex) = gfx.texture_size(&path)
        {
            let mut y = 0.0;
            for (top, bottom) in ATTR_BANDS {
                let w = 204.0;
                let uv = [0.0, top / tex.y, w / tex.x, bottom / tex.y];
                f.quad(&path, at + Vec2::new(0.0, y), Vec2::new(w, bottom - top), uv, WHITE);
                y += bottom - top;
            }
        }
        self.hot.push(("0-451".into(), self.at("0-451").unwrap_or_default(), self.size("0-451"), false));
        self.button(gfx, f, "451-1180", "public_closesignbtn");
        let n = |v: u32| v.to_string();
        let sections: [(&str, Vec<(&str, String)>); 3] = [
            ("451-3038", vec![("Can", n(stats.max_hp)), ("Mana", n(stats.max_mp))]),
            (
                "451-3039",
                vec![
                    ("Saldırı", format!("{}–{}", stats.min_attack, stats.max_attack)),
                    ("Savunma", n(stats.defense)),
                    ("Büyü Saldırısı", n(stats.magic_attack)),
                    ("Büyü Savunması", n(stats.magic_defense)),
                    ("Kaçınma", n(stats.dodge)),
                    ("Çeviklik", n(0)),
                    ("İsabet", n(0)),
                    ("Kritik Vuruş", "0.00%".into()),
                    ("Büyü Kritiği", "0.00%".into()),
                    ("Bağışıklık", "0.00%".into()),
                    ("Delme", "0.00%".into()),
                    ("Blok", "0.00%".into()),
                    ("Kırılma", "0.0%".into()),
                    ("Karşı Koyma", "0.0%".into()),
                ],
            ),
            (
                "451-3040",
                vec![
                    ("Son Saldırı", n(0)),
                    ("Son Büyü Saldırısı", n(0)),
                    ("Son Hasar Azaltma", n(0)),
                    ("Son Büyü Hasarı Azaltma", n(0)),
                ],
            ),
        ];
        let right = self.at("0-451").map_or(0.0, |a| a.x + 204.0 - 14.0);
        for (key, lines) in sections {
            let Some(at) = self.at(key) else { continue };
            for (i, (label, value)) in lines.iter().enumerate() {
                kit::line(gfx, f, &self.font, at + Vec2::new(0.0, i as f32 * LINE), right, label, value, dpi);
            }
        }
    }

    fn slot(&mut self, gfx: &mut Gfx, f: &mut Frame, key: &str, spot: Spot, now: f64) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        self.hot.push((key.to_string(), at, size, false));
        if self.drag == Some(spot) {
            return;
        }
        // The equipment picture frames each slot round a 38 px hole 1 px below its control and
        // centred 1 px right of it, whether GUI.ini makes the control 38 or 40 px.
        let hole = Vec2::new(at.x + ((size.x - 38.0) / 2.0).floor() + 1.0, at.y + 1.0);
        if let Some(stack) = self.inv.get(spot) {
            self.slot_light(gfx, f, stack.id, hole, Vec2::splat(38.0), now);
            if let Some(path) = self.icon(stack.id)
                && gfx.texture_size(path).is_some()
            {
                f.sprite(path, hole, Vec2::splat(38.0));
            }
            self.stack_count(gfx, f, stack, hole + Vec2::splat(38.0));
        }
    }

    fn stack_count(&self, gfx: &mut Gfx, f: &mut Frame, stack: Stack, bottom_right: Vec2) {
        if !is_arrow(stack.id) || stack.amount < 2 {
            return;
        }
        // GridNum and ImageNum use 16 px digit sprites, spaced 8 px at the bottom right.
        let mut at = bottom_right - Vec2::new(10.0, 16.0);
        for digit in stack.amount.to_string().chars().rev() {
            if let Some(path) = self.picture(&format!("main3_num{digit}pic"), 0) {
                self.pic(gfx, f, path, at);
            }
            at.x -= 8.0;
        }
    }

    /// A line of text in the top left corner.
    pub fn note(&self, gfx: &mut Gfx, f: &mut Frame, s: &str, dpi: f32) {
        self.font.draw(gfx, f, s, Vec2::new(4.0, 4.0), PX, WHITE, dpi);
    }

    /// A role's name (`CPlayer::ShowName`): its top centred on `top`, shadowed 1 px down right.
    #[allow(clippy::too_many_arguments)]
    pub fn role_name(&self, gfx: &mut Gfx, f: &mut Frame, text: &str, color: [f32; 4], shadow: [f32; 4], top: Vec2, dpi: f32) {
        let at = Vec2::new(top.x - (self.font.width(text, PX) / 2.0).trunc(), top.y);
        self.font.draw(gfx, f, text, at + Vec2::ONE, PX, shadow, dpi);
        self.font.draw(gfx, f, text, at, PX, color, dpi);
    }

    /// A solid rectangle (`CMyBitmap::ShowBlock`).
    pub fn block(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
        if !gfx.has("white") {
            gfx.upload("white", &tq::tex::Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        f.quad("white", at, size, [0.0, 0.0, 1.0, 1.0], color);
    }

    /// `C2DMapItem::Show` for the item under the mouse: its name in `0xffff00`, centred on `top`.
    pub fn ground_label(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, top: Vec2, dpi: f32) {
        let Some(item) = self.items.get(&id) else { return };
        let at = Vec2::new(top.x - (self.font.width(&item.name, PX) / 2.0).trunc(), top.y);
        self.font.draw(gfx, f, &item.name, at, PX, [1.0, 1.0, 0.0, 1.0], dpi);
    }

    pub fn over_ui(&self) -> bool {
        self.hit(self.mouse).is_some()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some() || self.held.is_some()
    }

    /// What's dragged, and the tip of the item under the mouse.
    /// The spell under the mouse: on the skill row, the skill page or a slot's chooser.
    fn spell_under_mouse(&self, hero: &Hero) -> Option<Skill> {
        let key = self.hit(self.mouse)?;
        let id = match key.split_once(' ')? {
            ("quick", k) => self.quick[k.parse::<usize>().ok()?]?,
            ("spell" | "choose" | "xp", id) => id.parse().ok()?,
            _ => return None,
        };
        hero.skills.iter().find(|s| s.id == id).copied()
    }

    /// `CMyShellDlg::ShowMagicTip`: its name, `StrRes.ini`'s level line, what it does, and
    /// what it takes to raise: fixed, `Desc` while the hero is under its level, else its
    /// experience.
    fn magic_tip(&self, gfx: &mut Gfx, f: &mut Frame, skill: Skill, hero: &Hero, dpi: f32) {
        let Some((magic, rank)) = self.magics.get(&skill.id).and_then(|m| Some((m, m.ranks.get(skill.level)?))) else {
            return;
        };
        if !gfx.has("white") {
            gfx.upload("white", &tq::tex::Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        let s = |id: u32| self.strings.get(&id).cloned().unwrap_or_default();
        let level = match skill.level {
            0 => s(11038),
            n => s(11039).replace("%u", &n.to_string()),
        };
        let raise = if rank.need_exp == 0 {
            s(11040)
        } else if rank.need_level > hero.level {
            rank.desc.clone()
        } else {
            s(10019).replace("%0.3f%%", &format!("{:.3}%", 0.0)).trim_end().to_string()
        };
        let lines: Vec<String> = [magic.name.clone(), level, rank.desc_ex.clone(), raise]
            .iter()
            .filter(|line| !line.is_empty())
            .flat_map(|line| self.font.wrap(line, MAGIC_TIP_WRAP, MAGIC_TIP_PX))
            .collect();
        let text_w = lines.iter().map(|line| self.font.width(line, MAGIC_TIP_PX)).fold(0.0, f32::max);
        let size = (Vec2::new(text_w, lines.len() as f32 * MAGIC_TIP_LINE) + 2.0 * MAGIC_TIP_PAD).ceil();
        let at = Vec2::new(
            self.mouse.x.min(self.screen.x - size.x).max(0.0),
            (self.mouse.y - 42.0 - size.y).max(0.0),
        );
        f.quad("white", at, size, [0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.5]);
        kit::outline(gfx, f, at, size, MAGIC_TIP_FRAME);
        for (row, line) in lines.iter().enumerate() {
            let p = at + MAGIC_TIP_PAD + Vec2::new(0.0, row as f32 * MAGIC_TIP_LINE);
            self.font.draw(gfx, f, line, p, MAGIC_TIP_PX, WHITE, dpi);
        }
    }

    pub fn overlay(&self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        if let Some((id, _)) = self.held {
            if self.hit(self.mouse) != self.down.as_deref() {
                let size = Vec2::splat(SKILL_ICON.1);
                self.spell_icon(gfx, f, id, self.mouse - size / 2.0, size);
            }
            return;
        }
        if let Some(spot) = self.drag {
            if let Some(stack) = self.inv.get(spot) {
                self.icon_at(gfx, f, stack.id, self.mouse - ICON / 2.0, Vec2::splat(ICON), ICON);
            }
            return;
        }
        if let Some(skill) = self.spell_under_mouse(hero) {
            self.magic_tip(gfx, f, skill, hero, dpi);
            return;
        }
        let shop_item = self
            .hit(self.mouse)
            .and_then(|k| k.strip_prefix("shop "))
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| self.shop.as_ref()?.items.get(i).copied())
            .and_then(|id| self.items.get(&id));
        let (item, price_line) = if let Some(item) = shop_item {
            (item, (item.price > 0).then(|| format!("Price: {}", item.price)))
        } else {
            let Some(spot) = self.spot_at(self.mouse) else { return };
            let Some(item) = self.inv.get(spot).and_then(|stack| self.items.get(&stack.id)) else {
                return;
            };
            let sell = (self.shop.is_some() && matches!(spot, Spot::Bag(_)) && item.price >= 3)
                .then(|| format!("Sell: {}", item.price / 3));
            (item, sell)
        };
        // StrRes.ini's labels, in `[DlgItemTip]`'s order.
        let title = match quality(item.id) {
            Some((prefix, _, _)) => format!("{prefix} {}", item.name),
            None => item.name.clone(),
        };
        let mut lines = vec![(title, quality(item.id).map_or(WHITE, |(_, color, _)| color))];
        if !item.kind.is_empty() {
            lines.push((item.kind.clone(), WHITE));
        }
        if item.profession != 0 {
            let name = self.profession_name(Profession(item.profession));
            let color = if hero.profession.meets(item.profession) { WHITE } else { RED };
            lines.push((format!("Class: {name}"), color));
        }
        if item.level > 0 {
            let color = if hero.level >= item.level { WHITE } else { RED };
            lines.push((format!("Level: {}", item.level), color));
        }
        let mut add = |v: u32, line: String| {
            if v > 0 {
                lines.push((line, WHITE));
            }
        };
        add(item.max_attack, format!("Attack: {}-{}", item.min_attack, item.max_attack));
        add(item.defense, format!("Defense: +{}", item.defense));
        add(item.magic_attack, format!("Magic Attack:+{}", item.magic_attack));
        add(item.magic_defense, format!("Magic Defense:+{}", item.magic_defense));
        add(item.dodge, format!("Dodge: +{}", item.dodge));
        add(item.hp, format!("HP: +{}", item.hp));
        add(item.mp, format!("MP: +{}", item.mp));
        if let Some(price) = price_line {
            lines.push((price, [1.0, 1.0, 0.0, 1.0]));
        }
        if !item.description.is_empty() {
            lines.push((item.description.clone(), WHITE));
        }
        let id = item.id;
        self.tip(gfx, f, id, &lines, dpi);
    }

    /// `CDlgItemTip`, window 447: the icon at (10, 10), 14 px text from (75, 2) wrapped at 165;
    /// as wide as the text plus 75, as tall as it plus 2 but at least 74; half-black in a white
    /// frame (`CDlgItemTip::Show`), 42 px under the mouse (`BackGroundSelfAdaption`).
    fn tip(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, lines: &[(String, [f32; 4])], dpi: f32) {
        if !gfx.has("white") {
            gfx.upload("white", &tq::tex::Rgba { width: 1, height: 1, pixels: vec![255; 4] });
        }
        let lines: Vec<_> = lines
            .iter()
            .flat_map(|(line, color)| self.font.wrap(line, TIP_TEXT.x, TIP_PX).into_iter().map(move |w| (w, *color)))
            .collect();
        let text_w = lines.iter().map(|(line, _)| self.font.width(line, TIP_PX)).fold(0.0, f32::max);
        let size = Vec2::new(
            (75.0 + text_w.min(TIP_TEXT.x)).ceil(),
            (lines.len() as f32 * TIP_LINE + 2.0).max(74.0),
        );
        let mut at = self.mouse + Vec2::new(0.0, 42.0);
        if at.x + size.x + 12.0 >= self.screen.x {
            at.x = (self.screen.x - size.x - 12.0).max(1.0);
        }
        if at.y + size.y >= self.screen.y {
            at.y = self.screen.y - 1.0 - size.y;
        }
        let full = [0.0, 0.0, 1.0, 1.0];
        f.quad("white", at, size, full, [0.0, 0.0, 0.0, 0.5]);
        kit::outline(gfx, f, at, size, WHITE);
        self.icon_at(gfx, f, id, at + 10.0, Vec2::splat(64.0), 64.0);
        for (row, (line, color)) in lines.iter().enumerate() {
            let p = at + Vec2::new(75.0, 2.0 + row as f32 * TIP_LINE);
            self.font.draw(gfx, f, line, p, TIP_PX, *color, dpi);
        }
    }

    fn hit(&self, p: Vec2) -> Option<&str> {
        self.control_at(p).map(|(key, ..)| key.as_str())
    }

    pub fn over_button(&self) -> bool {
        self.control_at(self.mouse).is_some_and(|&(_, _, _, button)| button)
    }

    fn control_at(&self, p: Vec2) -> Option<&(String, Vec2, Vec2, bool)> {
        self.hot
            .iter()
            .rev()
            .find(|(_, at, size, _)| p.cmpge(*at).all() && p.cmplt(*at + *size).all())
    }

    fn spot_at(&self, p: Vec2) -> Option<Spot> {
        let key = self.hit(p)?;
        if let Some(i) = key.strip_prefix("bag ") {
            return i.parse().ok().map(Spot::Bag);
        }
        GEAR.iter().find(|(_, k)| *k == key).map(|(g, _)| Spot::Worn(*g))
    }

    pub(crate) fn bag_slot_under_cursor(&self) -> Option<usize> {
        match self.spot_at(self.mouse)? {
            Spot::Bag(slot) => Some(slot),
            Spot::Worn(_) => None,
        }
    }

    pub fn press(&mut self) -> Hit {
        let Some(key) = self.hit(self.mouse).map(str::to_string) else {
            self.chat_focus = ChatFocus::None;
            return Hit::Missed;
        };
        if !key.starts_with("145-") && !key.starts_with("174-") && !key.starts_with("whisper ")
            && !key.starts_with("141-") && !key.starts_with("268-") && !key.starts_with("456-")
            && !matches!(key.as_str(), "0-145" | "0-141" | "0-456" | "130-1011")
        {
            self.chat_focus = ChatFocus::None;
        }
        if let Some((i, control)) = Self::whisper_key(&key) {
            match control {
                "2232-2007" => self.chat_focus = ChatFocus::Whisper(i),
                "0-2232" => {
                    let offset = self.whispers.get(i).map_or(Vec2::ZERO, |w| w.offset);
                    (self.moving, self.whisper_moving) = (Some(("2232", self.mouse - offset)), Some(i));
                    // The one moved comes to the front.
                    let w = self.whispers.remove(i);
                    self.whispers.push(w);
                    self.whisper_moving = Some(self.whispers.len() - 1);
                }
                _ => self.down = Some(key.clone()),
            }
            return Hit::Handled;
        }
        if key == "137-1570" && self.trade.is_some() {
            self.chat_focus = ChatFocus::TradeSilver;
            return Hit::Handled;
        }
        if key == "173-1093" && self.npc_dialog.is_some() {
            self.chat_focus = ChatFocus::NpcInput;
            return Hit::Handled;
        }
        if key == "145-1542" || key == "0-145" {
            self.chat_focus = ChatFocus::Message;
            return Hit::Handled;
        }
        if let Some(name) = key.strip_prefix("whisper ") {
            self.whisper_to(&name.to_string());
            return Hit::Click;
        }
        if let Some(point) = self.minimap_point() {
            return Hit::Walk(point, false);
        }
        if key == "minimap-frame" {
            return Hit::Handled;
        }
        if let Some(spot) = self.spot_at(self.mouse) {
            if let (Spot::Bag(i), Some(shop)) = (spot, self.shop.as_ref())
                && shop.selling
                && self.inv.bag[i].is_some()
                && !self.offered(i)
            {
                self.shop_acts.push(ShopAct::Sell { npc: shop.npc, slot: i });
                return Hit::Click;
            }
            if self.inv.get(spot).is_some() && !matches!(spot, Spot::Bag(i) if self.offered(i)) {
                self.drag = Some(spot);
            }
            return Hit::Handled;
        }
        self.down = Some(key.clone());
        // A spell is picked up on the press; letting go where it was is a click.
        if let Some(id) = key.strip_prefix("spell ").and_then(|id| id.parse().ok()) {
            self.held = Some((id, None));
            return Hit::Handled;
        }
        if let Some(k) = key.strip_prefix("quick ").and_then(|k| k.parse::<usize>().ok()) {
            self.held = self.quick[k].map(|id| (id, Some(k)));
            return Hit::Handled;
        }
        if let Some(window) = key.strip_prefix("0-")
            && let Some(group) = self.group(window)
        {
            let offset = self.offsets.get(group).copied().unwrap_or_default();
            self.moving = Some((group, self.mouse - offset));
            self.settle = None;
            (self.row_target, self.gliding) = (offset, false);
            return Hit::Handled;
        }
        self.activate(&key)
    }

    pub fn release(&mut self, hero: &Hero) -> Hit {
        let down = self.down.take();
        let moving = if self.together { None } else { self.moving.take() };
        self.whisper_moving = None;
        if let Some((i, control)) = down.as_deref().and_then(Self::whisper_key)
            && self.hit(self.mouse) == down.as_deref()
        {
            match control {
                "2232-2234" => self.send_whisper(i),
                "2232-2336" | "2232-2334" => {
                    self.whispers.remove(i);
                    self.chat_focus = ChatFocus::None;
                }
                _ => return Hit::Handled,
            }
            return Hit::Click;
        }
        if let Some((group, _)) = moving
            && ROWS.contains(&group)
        {
            let to = self.row_dock(group, self.row_target).or(self.gliding.then_some(self.row_target));
            self.settle = to.map(|to| (group, to, Vec2::ZERO));
            self.gliding = false;
            return Hit::Handled;
        }
        if let Some((id, from)) = self.held.take() {
            return self.put_spell(id, from, down, &hero.skills);
        }
        // An empty slot opens its chooser as a full one does.
        if let Some(k) = down.as_deref().and_then(|d| d.strip_prefix("quick ")).and_then(|k| k.parse::<usize>().ok())
            && self.hit(self.mouse) == down.as_deref()
        {
            self.chooser = (self.chooser != Some(k)).then_some(k);
            return Hit::Click;
        }
        let Some(from) = self.drag.take() else {
            return Hit::Handled;
        };
        if let (Spot::Bag(i), Some(hit)) = (from, self.hit(self.mouse))
            && let Some(shop) = &self.shop
            && (hit == "0-152" || hit == "152-1552" || hit.starts_with("shop "))
        {
            self.shop_acts.push(ShopAct::Sell { npc: shop.npc, slot: i });
            return Hit::Handled;
        }
        if let (Spot::Bag(i), Some("137-1141")) = (from, self.hit(self.mouse))
            && let Some(t) = &mut self.trade
        {
            if !t.agreed && t.offered.len() < TRADE_SLOTS {
                self.trade_acts.push(TradeAct::Offer(i));
            }
            return Hit::Handled;
        }
        if let Some(to) = self.spot_at(self.mouse) {
            if self.swap(hero, from, to) && (matches!(from, Spot::Worn(_)) || matches!(to, Spot::Worn(_))) {
                return Hit::Gear;
            }
            return Hit::Handled;
        }
        if let Spot::Bag(i) = from
            && self.hit(self.mouse).is_none()
        {
            return Hit::Drop(i);
        }
        Hit::Handled
    }

    /// A right press on a row's grip takes both rows as they stand.
    pub fn press_rows(&mut self) -> bool {
        let Some(group) = self.hit(self.mouse).and_then(|k| ROWS.into_iter().find(|g| k.strip_prefix("0-") == Some(*g))) else {
            return false;
        };
        self.moving = Some((group, self.mouse - self.offsets.get(group).copied().unwrap_or_default()));
        self.together = true;
        self.settle = None;
        true
    }

    pub fn release_rows(&mut self) {
        if self.together {
            self.moving = None;
            self.together = false;
        }
    }

    pub(crate) fn cancel_pointer(&mut self) {
        self.down = None;
        self.moving = None;
        self.drag = None;
        self.held = None;
    }

    /// Where a held spell is let go: on its own place a click, which on a slot opens or shuts its
    /// chooser and on the skill page chooses the spell's row; on a slot it goes there, swapping
    /// with the slot it was in. Anywhere else it stays where it was.
    fn put_spell(&mut self, id: u32, from: Option<usize>, down: Option<String>, skills: &[Skill]) -> Hit {
        let over = self.hit(self.mouse).map(str::to_string);
        if over.is_some() && over == down {
            match from {
                Some(k) => self.chooser = (self.chooser != Some(k)).then_some(k),
                None => {
                    if let Some(Page::Skill(page)) = self.sheet
                        && let Some(row) = self.tab_skills(skills, page.tab).iter().position(|s| s.id == id)
                    {
                        self.sheet = Some(Page::Skill(SkillPage { chosen: Some(row), ..page }));
                    }
                }
            }
            return Hit::Click;
        }
        let to = over.as_deref().and_then(|key| key.strip_prefix("quick ")).and_then(|k| k.parse::<usize>().ok());
        match (from, to) {
            (Some(from), Some(to)) => self.quick.swap(from, to),
            (None, Some(to)) => self.set_slot(to, id),
            _ => {}
        }
        Hit::Handled
    }

    pub(crate) fn blur_chat(&mut self) {
        self.chat_focus = ChatFocus::None;
    }

    pub(crate) fn drink_potion(&mut self, slot: usize) -> Option<(u32, u32)> {
        if self.offered(slot) {
            return None;
        }
        let stack = self.inv.bag.get_mut(slot)?;
        let dose = stack.as_mut()?;
        let item = self.items.get(&dose.id)?;
        dose.amount = dose.amount.saturating_sub(1);
        if dose.amount == 0 {
            *stack = None;
        }
        Some((item.hp, item.mp))
    }

    /// A right click wears a bagged item or puts a worn one back in the bag.
    pub fn use_item(&mut self, hero: &Hero) -> Hit {
        if let Some(idx) = self
            .hit(self.mouse)
            .and_then(|k| k.strip_prefix("shop "))
            .and_then(|i| i.parse::<usize>().ok())
            && let Some(shop) = &self.shop
            && let Some(&item) = shop.items.get(idx)
        {
            self.shop_acts.push(ShopAct::Buy { npc: shop.npc, item });
            return Hit::Click;
        }
        let Some(spot) = self.spot_at(self.mouse) else {
            return if self.hit(self.mouse).is_some() { Hit::Handled } else { Hit::Missed };
        };
        let Some(Stack { id, .. }) = self.inv.get(spot) else { return Hit::Handled };
        if let Spot::Bag(slot) = spot
            && (1_000_000..=1_002_050).contains(&id)
            && self.items.get(&id).is_some_and(|item| item.hp > 0 || item.mp > 0)
        {
            return Hit::Potion(slot);
        }
        let to = match spot {
            Spot::Bag(_) => {
                let paired = self.inv.worn(Gear::Right)
                    .is_some_and(|right| Gear::dual_stance(right, id).is_some());
                if paired && hero.profession.dual_wields()
                    && (self.inv.worn(Gear::Left).is_none() || id / 1000 == 612)
                {
                    Some(Spot::Worn(Gear::Left))
                } else {
                    Gear::of(id).map(Spot::Worn)
                }
            }
            Spot::Worn(_) => self.inv.bag.iter().position(Option::is_none).map(Spot::Bag),
        };
        match to {
            Some(to) if self.swap(hero, spot, to) => Hit::Gear,
            _ => Hit::Handled,
        }
    }

    /// What clicking a control does; scripts call it by the control's GUI.ini name.
    pub fn activate(&mut self, key: &str) -> Hit {
        if let (Some(k), Some(id)) = (self.chooser, key.strip_prefix("choose ").and_then(|id| id.parse().ok())) {
            self.set_slot(k, id);
            self.chooser = None;
            return Hit::Click;
        }
        if let Some(id) = key.strip_prefix("xp ").and_then(|id| id.parse().ok()) {
            return Hit::XpSpell(id);
        }
        if let Some(id) = key.strip_prefix("npc option ").and_then(|id| id.parse::<u8>().ok()) {
            self.close_npc_dialog();
            self.npc_replies.push((id, String::new()));
            return Hit::Click;
        }
        if let Some(idx) = key.strip_prefix("shop ").and_then(|i| i.parse::<usize>().ok())
            && let Some(shop) = &self.shop
            && let Some(&item) = shop.items.get(idx)
        {
            self.shop_acts.push(ShopAct::Buy { npc: shop.npc, item });
            return Hit::Click;
        }
        if key == "152-1104" {
            self.close_shop();
            return Hit::Click;
        }
        if key == "152-1550" {
            if let Some(shop) = &mut self.shop {
                shop.page = shop.page.saturating_sub(1);
            }
            return Hit::Click;
        }
        if key == "152-1551" {
            if let Some(shop) = &mut self.shop
                && (shop.page + 1) * SHOP_SLOTS < shop.items.len()
            {
                shop.page += 1;
            }
            return Hit::Click;
        }
        if key == "152-1553" {
            if let Some(shop) = &mut self.shop {
                shop.selling = !shop.selling;
            }
            return Hit::Click;
        }
        if key == "173-1180" {
            self.close_npc_dialog();
            self.npc_replies.push((255, String::new()));
            return Hit::Click;
        }
        if key == "173-1549" {
            self.submit_npc_input();
            return Hit::Click;
        }
        if key.starts_with("0-") {
            return Hit::Handled;
        }
        match key {
            "130-1503" => self.sheet = if self.sheet.is_some() { None } else { Some(Page::Role) },
            "130-1010" => {
                self.picking_trader = !self.picking_trader;
                if self.picking_trader {
                    self.notice(PICK_TRADER, "");
                }
            }
            "revive" => return Hit::Revive(false),
            "revive here" => return Hit::Revive(true),
            "137-1145" => { self.submit_trade_silver(); }
            "137-1139" => {
                if !self.submit_trade_silver()
                    && let Some(t) = self.trade.as_ref().filter(|t| !t.agreed)
                {
                    self.trade_acts.push(TradeAct::Agree(t.revision));
                }
            }
            "137-1571" | "137-1138" => {
                if self.trade.is_some() {
                    self.close_trade();
                    self.trade_acts.push(TradeAct::Cancel);
                }
            }
            "130-1011" | "141-1642" => {
                self.team_open = key == "130-1011" && !self.team_open;
                if !self.team_open {
                    self.picking_team = None;
                    self.team_settings = false;
                }
            }
            "141-1640" => {
                if self.team.is_empty() {
                    self.team_acts.push(net::TeamAction::Create);
                } else if self.team_is_leader() {
                    self.picking_team = (self.picking_team != Some(true)).then_some(true);
                } else {
                    self.team_acts.push(net::TeamAction::Leave);
                }
            }
            "141-1641" => {
                if self.team.is_empty() {
                    self.picking_team = (self.picking_team != Some(false)).then_some(false);
                } else if self.team_is_leader() {
                    self.team_acts.push(net::TeamAction::Dismiss);
                }
            }
            "141-1643" | "141-1644" | "141-1645" | "141-1646" | "141-1647" => {
                let index = key["141-164".len()..].parse::<usize>().unwrap() - 3;
                self.team_selected = self.team.get(index).map(|member| member.id);
            }
            "141-1648" => {
                if self.team_is_leader() {
                    self.team_settings = !self.team_settings;
                }
            }
            "268-1650" | "268-1651" | "268-1652" => {
                if self.team_settings {
                    let rule = match key {
                        "268-1650" => net::TeamRule::Recruiting,
                        "268-1651" => net::TeamRule::Silver,
                        _ => net::TeamRule::Items,
                    };
                    self.team_acts.push(net::TeamAction::Toggle(rule));
                }
            }
            "141-1649" => {
                if self.team_is_leader() && let Some(id) = self.team_selected {
                    self.team_acts.push(net::TeamAction::Kick(id));
                }
            }
            "456-1665" | "456-1664" => {
                if !self.team_requests.is_empty() {
                    let id = self.team_requests.remove(0).id;
                    self.team_acts.push(if key == "456-1665" { net::TeamAction::Accept(id) } else { net::TeamAction::Decline(id) });
                }
            }
            "130-1007" => self.bag = !self.bag,
            "145-1094" => self.chat_menu = !self.chat_menu,
            "579-4167" => return Hit::ToggleRun,
            "357-1198" => {
                let top = self.at("0-357").map_or(0.0, |a| a.y);
                self.slider_grab = self.mouse.y - top - self.chat_slider;
                return Hit::Handled;
            }
            "145-1096" => {
                self.action_panel = self.action_panel.is_none().then_some(ActionPanel::Emoticons(0));
            }
            "367-2475" => self.action_panel = Some(ActionPanel::Actions),
            "367-2476" if !matches!(self.action_panel, Some(ActionPanel::Emoticons(_))) => {
                self.action_panel = Some(ActionPanel::Emoticons(0));
            }
            "274-1721" | "274-1722" if let Some(ActionPanel::Emoticons(page)) = self.action_panel => {
                let last = self.emotions.len().saturating_sub(1) / EMOTION_PAGE;
                let page = if key == "274-1721" { page.saturating_sub(1) } else { (page + 1).min(last) };
                self.action_panel = Some(ActionPanel::Emoticons(page));
            }
            "131-1504" => self.sheet = Some(Page::Role),
            "131-1506" => self.sheet = Some(Page::Equipment),
            "131-1028" => self.sheet = Some(Page::Skill(SkillPage { tab: Tab::KungFu, top: 0, chosen: None })),
            "131-1027" | "451-1180" => self.sheet = None,
            "153-1128" => self.bag = false,
            "454-1669" => return Hit::Quit,
            "454-1671" => self.exit = false,
            // Back to login and offline training wait for a login screen and a server.
            "454-1672" | "454-3013" => {}
            "579-4166" => self.minimap_open = !self.minimap_open,
            "minimap-in" => self.minimap_zoom = (self.minimap_zoom + 1).min(MINIMAP_MAX_ZOOM),
            "minimap-out" => self.minimap_zoom = self.minimap_zoom.saturating_sub(1),
            other if other.starts_with("emotion ") => {
                // `CDlgTalk::OnEmotionSelected` put `#NN` at the cursor, which a player typing
                // "#1" could send by mistake; it's a character no keyboard types instead.
                let n: u32 = other[8..].parse().unwrap_or(0);
                if let Some(emote) = char::from_u32(EMOTE + n)
                    && self.chat_input.text.chars().count() < CHAT_MSG_LIMIT
                {
                    self.chat_input.insert(&emote.to_string());
                }
                self.chat_focus = ChatFocus::Message;
            }
            other if let Some(Page::Skill(page)) = self.sheet && other.starts_with("163-") => {
                let page = match other {
                    // A page is a row: `CDlgQuery_Skill::OnSkillBtnUp` / `Down`.
                    "163-1058" => SkillPage { top: page.top.saturating_sub(1), ..page },
                    "163-1059" => SkillPage { top: page.top + 1, ..page },
                    key => match SKILL_TABS.iter().find(|(k, ..)| *k == key) {
                        Some(&(.., tab)) => SkillPage { tab, top: 0, chosen: None },
                        None => {
                            let row = key[4..].parse::<usize>().unwrap_or(0).saturating_sub(1160) % SKILL_ROWS;
                            SkillPage { chosen: Some(page.top + row), ..page }
                        }
                    },
                };
                self.sheet = Some(Page::Skill(page));
            }
            other => {
                if let Some(&(_, action)) = ACTIONS.iter().find(|&&(key, _)| key == other) {
                    return Hit::Gesture(action);
                }
                if let Some((ch, ..)) = CHANNELS.iter().find(|(_, k, ..)| *k == other) {
                    match ch {
                        Channel::Whisper if !self.chat_input.text.starts_with('@') => {
                            self.chat_input.home();
                            self.chat_input.insert("@");
                        }
                        Channel::Whisper => {}
                        ch => {
                            self.chat_channel = *ch;
                            if let Some((_, rest)) = self.chat_input.text.strip_prefix('@').map(|r| r.split_once(' ').unwrap_or((r, ""))) {
                                let rest = rest.to_string();
                                self.chat_input.clear();
                                self.chat_input.insert(&rest);
                            }
                        }
                    }
                    self.chat_menu = false;
                    self.chat_focus = ChatFocus::Message;
                }
            }
        }
        Hit::Click
    }
}

