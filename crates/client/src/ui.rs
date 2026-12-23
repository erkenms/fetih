//! The client's windows as `ini/GUI.ini` lays them out on 1024 × 768: `[0-<window>]` and
//! `[<window>-<control>]` give x, y, w, h and an `AniSection` of `ani/Control.Ani`, drawn
//! whole from the corner (textures are padded to powers of two, transparent past the picture).
//! A window's `Base` keeps it to a side of a bigger screen.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Context, Result};
use data::{Gift, Item};
use glam::{IVec2, Vec2};
pub(crate) use quest::promotion_ready;
use rules::gear::is_arrow;
pub use rules::gear::{Gear, Inventory, Spot, Stack};
use tq::Vfs;
use winit::keyboard::KeyCode;
use winit::window::UserAttentionType;

use crate::gfx::{Frame, Gfx, Soft, Vertex};
use crate::hero::{Hero, Profession, Stats, Travel};
use crate::kit::{self, Grip, Look, Orbs, Pill};
use crate::role::{ItemMesh, RoleDb};
use crate::skill::{Magic, Skill, Tab};
use crate::text::{Font, PX};
use crate::world::World;

mod arena;
mod bank;
pub mod bar;
mod bless;
mod booth;
mod broadcast;
pub mod cards;
mod face;
mod friends;
pub mod gifts;
mod nobility;
pub mod path;
mod pm;
pub mod profile;
mod quest;
mod subclass;
mod tree;
mod view;

pub const BAG: usize = net::BAG_SLOTS;
const COLUMNS: usize = rules::gear::BAG_COLUMNS;
const ROWS_BAG: usize = rules::gear::BAG_ROWS;
pub const QUICK: usize = 5;
/// The skill row (window `0-skills`), with a grip of its own: five slots in the buttons' frame,
/// 50 px apart as they are. A spell's icon is drawn `SKILL_ICON` a side where it's dragged.
const SKILL_ICON: f32 = 39.0;
/// A slot's well, inside the button frame's 4 px: a spell's framed icon fills it, its copper
/// corners against the frame.
const SKILL_WELL: (Vec2, Vec2) = (Vec2::new(4.0, 4.0), Vec2::new(43.0, 41.0));
/// A spell's picture is its 49 px icon, framed, in the corner of a 64 px texture.
const SPELL_ICON: (f32, f32) = (0.0, 49.0);
/// Each slot's key, on a cap in its well's bottom left corner; the letter's own top bearing
/// sits it `KEY_RAISE` low.
const KEY_CAP: f32 = 14.0;
const KEY_PX: f32 = 12.0;
const KEY_RAISE: f32 = -1.0;
/// A spell gone off darkens its slots' wells, the dark draining down from the top until it can
/// go again; a wait of `COOL_COUNT_MS` or more counts down its seconds over it.
const COOL_COUNT_MS: f64 = 3000.0;
/// A window's share of the frame's draws and of the controls.
struct Layer {
    name: &'static str,
    draws: std::ops::Range<usize>,
    hot: std::ops::Range<usize>,
}

/// Lies over gear the hero can't wear.
const UNFIT: [f32; 4] = [0.0, 0.0, 0.0, 0.7];
/// A spell that made its hero wait this long lights up as it is ready, for so long.
const READY_WAIT_MS: f64 = 1500.0;
const READY_MS: f64 = 450.0;
const COOL_SHADE: [f32; 4] = [0.0, 0.0, 0.0, 0.65];
const COOL_PX: f32 = 18.0;
/// A spell's picture, 50 px a side.
const SPELL_CELL: f32 = 50.0;
/// The spells a clicked slot can take, rising from it edge to edge, at most `CHOOSER_COLUMNS`
/// a row, the first nearest the slot.
const CHOOSER_COLUMNS: usize = 6;
const CHOOSER_PAD: f32 = 3.0;
const WHITE: [f32; 4] = [1.0; 4];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
/// A teammate's life, and its mark on the maps.
const LIFE: [f32; 4] = [0.48, 0.0, 0.0, 1.0];
const TEAMMATE: [f32; 4] = [0.2, 1.0, 0.35, 1.0];
const BETTER: [f32; 4] = [0.15, 0.9, 0.15, 1.0];
const WORSE: [f32; 4] = [1.0, 0.2, 0.12, 1.0];
/// The attribute panel's lines.
const LINE: f32 = 16.0;
const TIP_PX: f32 = 14.0;
const TIP_LINE: f32 = 16.0;
const TIP_WRAP: f32 = 165.0;
/// Under a tip's words. The client's is half-black, too clear over our sharper art.
const TIP_GROUND: [f32; 4] = [0.0, 0.0, 0.0, 0.78];
/// `CMyShellDlg::ShowMagicTip` as `ShowMsgDlg` calls it: 12 px white text wrapped at 30 half-
/// width characters (180 px), 5 px in from a `0xffcccccc` frame whose bottom is 42 px over
/// the mouse.
const MAGIC_TIP_PX: f32 = 12.0;
const MAGIC_TIP_LINE: f32 = 14.0;
const MAGIC_TIP_WRAP: f32 = 220.0;
const MAGIC_TIP_PAD: f32 = 5.0;
const MAGIC_TIP_FRAME: [f32; 4] = [0.8, 0.8, 0.8, 1.0];
const GRID: f32 = 41.0;
const GRID_AT: Vec2 = Vec2::new(18.0, 37.0);
const BAG_FOOT: f32 = 44.0;
/// Figure's feet on the equipment page, between the slot columns.
const FIGURE: Vec2 = Vec2::new(104.0, 232.0);
/// Equipment slots in page pixels (left, top), then width and height in cells.
const DOLL_GRID: f32 = 35.0;
const DOLL: [(Gear, [f32; 4]); net::WORN_SLOTS] = [
    (Gear::Ring, [9.0, 51.0, 1.0, 1.0]),
    (Gear::Neck, [44.0, 51.0, 1.0, 1.0]),
    (Gear::Head, [129.0, 16.0, 2.0, 2.0]),
    (Gear::Left, [9.0, 100.0, 2.0, 4.0]),
    (Gear::Right, [129.0, 100.0, 2.0, 4.0]),
    (Gear::LeftAccessory, [26.0, 254.0, 1.0, 1.0]),
    (Gear::RightAccessory, [146.0, 254.0, 1.0, 1.0]),
    (Gear::Boots, [9.0, 303.0, 2.0, 2.0]),
    (Gear::Body, [129.0, 303.0, 2.0, 3.0]),
    (Gear::Steed, [9.0, 387.0, 1.0, 1.0]),
    (Gear::Crop, [44.0, 387.0, 1.0, 1.0]),
    (Gear::Garment, [79.0, 387.0, 1.0, 1.0]),
];

fn percent(value: f32) -> String {
    data::percent(format!("{value:.1}"))
}

/// The window an equipment page lays its slots on: the main set's, or the alternate set's.
fn gear_page(alt: bool) -> &'static str {
    if alt { "0-428" } else { "0-135" }
}
/// The windows' frame (`Main3_RoleBG` painted again, `pack/art.py`), in the client's pixels.
/// Between its corners (left, top, right, bottom) the key pattern repeats, a turn of it
/// `PANEL_TURN` long: one from `x` for the top and bottom, `PANEL_TURNS` at once from `y` for
/// the sides, where the brass has no nicks to repeat.
const PANEL: &str = "art/blue_window.png";
const PANEL_SIZE: Vec2 = Vec2::new(204.0, 507.0);
const PANEL_CORNER: [f32; 4] = [24.0, 37.35, 34.75, 29.0];
const PANEL_EDGE: f32 = 10.0;
const PANEL_FROM: Vec2 = Vec2::new(96.6, 177.6);
const PANEL_TURN: Vec2 = Vec2::new(36.3, 6.6765);
const PANEL_TURNS: f32 = 15.0;
/// The character window's picture, `DialogQuery_Mission1BG` and `2BG` painted as one, and its
/// title plate.
const SHEET: &str = "art/character_window.png";
const SHEET_SIZE: Vec2 = Vec2::new(266.0, 552.0);
const SHEET_PLATE: (Vec2, Vec2) = (Vec2::new(59.0, 27.0), Vec2::new(51.0, 14.0));
/// The gold rules between the attributes, and the colour they had in the client's picture.
const ATTR_RULES: [f32; 2] = [74.0, 309.0];
const RULE: [f32; 4] = [0.3, 0.258, 0.053, 1.0];
/// Where an item dragged over the bag would go: free, onto one item it swaps with, or nowhere.
const FITS: [f32; 4] = [0.2, 0.8, 0.3, 0.35];
const SWAPS: [f32; 4] = [0.95, 0.8, 0.2, 0.35];
const BLOCKED: [f32; 4] = [0.9, 0.15, 0.1, 0.35];
/// An item's quality glow (`quality_glow`): texels a cell, how fast it fades in from the
/// edges, in cells, how strong it is at the edge, and over the item's place.
const GLOW_CELL: usize = 48;
const GLOW_FADE: f32 = 0.08;
const GLOW_EDGE: f32 = 0.4;
const QUALITY_GLOW: f32 = 0.7;
/// An item's picture keeps this far in from the cells it takes.
const ITEM_PAD: f32 = 3.0;
/// How much of its engraving an empty slot shows.
const ENGRAVED: [f32; 4] = [0.8, 0.92, 1.0, 0.32];
/// An icon whose shape is this many times off its long box's zooms in, losing at most
/// `ICON_CUT` of its length, faded over `ICON_FADE` px where it is cut.
const ICON_ZOOM_FROM: f32 = 1.5;
const ICON_CUT: f32 = 0.35;
const ICON_FADE: f32 = 5.0;
/// Arrow icons run corner to corner of a square; stretched to fill their 1 × 2 box less this
/// much at each end, they stand nearly upright.
const ARROW_MARGIN: f32 = 4.0;
/// A dragged item's model comes this far in front of those in the bag.
const DRAGGED_NEARER: f32 = 10_000.0;
/// The attribute panel is shorter than the client's, which has room for far more lines:
/// GUI.ini's blocks move up to match (see `Ui::new`).
const ATTR_H: f32 = 402.0;
/// The bar's buttons, out of it: a row the grip on its left moves (window `0-menu`). The buttons
/// are 50 px apart as on the bar; their pictures are 51 × 49 whatever their controls' sizes.
const MENU: [(&str, &str); 8] = [
    ("130-1503", "status"),
    ("130-1007", "items"),
    ("130-1009", "quest"),
    ("130-1010", "trade"),
    ("130-1011", "team"),
    ("403-2542", "arena"),
    ("130-1006", "peace"),
    ("130-1024", "social"),
];
/// A menu button's word along its bottom, and what darkens one held down.
const MENU_PX: f32 = 14.0;
const MENU_WORD: [f32; 4] = [0.16, 0.46, 0.79, 1.0];
const MENU_HELD: [f32; 4] = [0.45, 0.45, 0.45, 1.0];
const MENU_STEP: f32 = 50.0;
/// The PK mode button (`130-1006`) shows the mode's picture (`CDlgMain::RefreshPkModeBtn`) and
/// opens `CDlgPk` (window 191): the modes in a row of 50 × 45 buttons, in `CDlgPk::ResetData`'s
/// order, whose right end is 1 px in from the button's and whose bottom is 5 px over its top.
const PK_MODES: [(net::PkMode, &str); 4] = [
    (net::PkMode::Pk, "pk"),
    (net::PkMode::Peace, "peace"),
    (net::PkMode::Team, "pk_team"),
    (net::PkMode::Capture, "capture"),
];
const PK_BUTTON: Vec2 = Vec2::new(50.0, 45.0);
const PK_GAP: f32 = 5.0;
/// `CDlgMain::Show` alternates the PK button between frames 0 and 1 every 500 ms:
/// for 30 s on entering PK mode, and for 3 s when switching to another mode.
const PK_FLASH_STEP_MS: f64 = 500.0;
const PK_FLASH_FREE_MS: f64 = 30_000.0;
const PK_FLASH_OTHER_MS: f64 = 3_000.0;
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
const GROUPS: [(&str, &[&str]); 26] = [
    ("gift", &["gift"]),
    ("heart", &["heart"]),
    ("402", &["402", "404", "530"]),
    ("406", &["406"]),
    ("531", &["531"]),
    ("407", &["407"]),
    ("411", &["411"]),
    ("408", &["408"]),
    ("noble", &["noble"]),
    ("bank", &["bank"]),
    ("booth", &["booth"]),
    ("broadcast", &["broadcast"]),
    ("212", &["212"]),
    ("426", &["426"]),
    ("131", &["131", "132", "135", "163", "428", "451"]),
    ("258", &["258"]),
    ("152", &["152"]),
    ("153", &["153"]),
    ("137", &["137"]),
    ("2232", &["2232"]),
    ("2002", &["2002"]),
    ("239", &["239"]),
    ("218", &["218"]),
    ("594", &["594"]),
    ("menu", &["menu"]),
    ("skills", &["skills"]),
];
/// `CDlgTrade`'s grids: 4 × 5 cells.
const TRADE_GRID: Vec2 = Vec2::new(
    net::TRADE_COLUMNS as f32 * GRID,
    net::TRADE_ROWS as f32 * GRID,
);
/// A new whisper window opens this far down and right of the last.
const WHISPER_STEP: Vec2 = Vec2::new(24.0, 24.0);
const WHISPER_LINES: usize = 100;
/// Minimap framed by SmallwindowBG.dds (399 × 246 content, 8 px edge, 15 px corner).
const MINIMAP_MAX: f32 = 160.0;
const MINIMAP_MARGIN: f32 = 4.0;
const MINIMAP_MAX_ZOOM: u8 = 3;
const MINIMAP_MAX_SCALE: f32 = 4.0;
/// Room left round the big map (Shift+M) on every side.
const BIG_MAP_MARGIN: f32 = 32.0;
const FRAME_CONTENT: Vec2 = Vec2::new(399.0, 246.0);
const FRAME_EDGE: f32 = 8.0;
const FRAME_CORNER: f32 = 15.0;

/// A map drawn on screen: its box, and the world point at the box's top left and the
/// screen pixels to a world pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct MapView {
    at: Vec2,
    size: Vec2,
    origin: Vec2,
    scale: f32,
}

impl MapView {
    fn to_screen(self, p: Vec2) -> Vec2 {
        self.at + (p - self.origin) * self.scale
    }

    fn to_world(self, p: Vec2) -> Vec2 {
        self.origin + (p - self.at) / self.scale
    }
}

/// The world's top left and size, in world pixels.
fn world_rect(world: &World) -> (Vec2, Vec2) {
    let size = Vec2::new(world.tiles_w.max(1) as f32, world.tiles_h.max(1) as f32) * world.tile_px;
    (world.tile_origin, size)
}

/// The whole of `(min, size)` as large as `screen` holds with `BIG_MAP_MARGIN` and the frame
/// round it, in the middle of the screen.
fn big_map_view(screen: Vec2, (min, size): (Vec2, Vec2)) -> MapView {
    let room = (screen - 2.0 * (BIG_MAP_MARGIN + FRAME_EDGE)).max(Vec2::ONE);
    let scale = (room / size).min_element();
    let size = (size * scale).floor();
    MapView {
        at: ((screen - size) / 2.0).round(),
        size,
        origin: min,
        scale,
    }
}
/// The bag, shop, and character window open no higher than this, under the minimap at its
/// largest and the top bars, unless that runs them into the orbs.
const WINDOW_TOP: f32 = MINIMAP_MARGIN + MINIMAP_MAX + 2.0 * FRAME_EDGE + 8.0;
/// The ground of `SmallwindowBG`, (30, 36, 57) on screen.
const SMALL_WINDOW: [f32; 4] = [0.013, 0.0176, 0.0409, 1.0];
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
const XP_BAR_HEIGHT: f32 = 10.0;
const VIGOR_H: f32 = 5.0;
/// The word on the Walk/Run button, in its figure's blue.
const GAIT: [f32; 4] = kit::rgb(0x9c, 0xd4, 0xf4);
/// The steed button's edge while it's ridden.
const RIDING: [f32; 4] = [1.0, 0.85, 0.3, 1.0];
const CHAT_W: f32 = 420.0;
const CHAT_BAR: Vec2 = Vec2::new(360.0, 24.0);
const CHAT_ORB_GAP: f32 = 6.0;
const CHAT_LINE: f32 = PX + 4.0;
const CHAT_LINES_OPEN: usize = 16;
/// A line of the team leader's options.
const TEAM_RULE: Vec2 = Vec2::new(118.0, 25.0);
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
const CHAT_SENT_KEPT: usize = 30;
/// Inline emotes drawn inside chat and PM lines fit within `CHAT_LINE` without clipping
/// adjacent lines.
const INLINE_EMOTION: f32 = 15.0;
const EMOTION_PAGE: usize = 48;
/// `Action_DialogActBG`'s picture (227 × 152 of its texture) sits 20 px under the tabs,
/// stretched 30 px wider (`CDlgEmotionAndAct::ShowBg`) to take all four. GUI.ini's 226 px
/// window 274 would bunch the icons and pager to its left, so they spread over this instead.
const EMOTION_W: f32 = 257.0;
const EMOTION_H: f32 = 152.0;
// CDlgAct::OnActBtn1 through OnActBtn10, in Action_Act0Btn through Action_Act9Btn order.
const ACTIONS: [(&str, &str, u32); 10] = [
    ("140-1536", "act_cool", 230),
    ("140-1537", "act_kneel", 210),
    ("140-1538", "act_sad", 170),
    ("140-1539", "act_happy", 150),
    ("140-1540", "act_angry", 160),
    ("140-1541", "act_lie", 270),
    ("140-1088", "act_dance", 1),
    ("140-1726", "act_wave", 190),
    ("140-1090", "act_bow", 200),
    ("140-1091", "act_sit", crate::hero::SIT),
];
/// The buttons of the emote panel, four a row.
const ACTION_STEP: Vec2 = Vec2::new(62.0, 27.0);
const ACTION_BUTTON: Vec2 = Vec2::new(58.0, 22.0);
/// `CDlgDanceAct`'s buttons, `421-2719` on, hold the hero's dances in order.
const DANCE_KEY: usize = 2719;
const DANCE_BUTTONS: usize = 20;
const CHAT_MAX_MESSAGES: usize = 200;
/// Emote `n` in a line is the character `EMOTE + n`, from Unicode's private use area.
const EMOTE: u32 = 0xE000;
/// `CDlgTalk::OnInitDialog`'s limit for `145-1542`: `0x58`.
const CHAT_MSG_LIMIT: usize = net::SAY_LIMIT;
/// `CSayHello::ShowWords`: shown 6000 ms (`0x176f`), wrapped at 130 px (`0x82`); the picture
/// 112 px over the zoomed head, clear of the name, `DialogL` at x or `DialogR` 170 px left of it, the lines 12 px
/// in and 8 px down.
const BUBBLE_MS: f64 = 6000.0;
const BUBBLE_WRAP_W: f32 = 130.0;
const BUBBLE_LINE: f32 = PX + 2.0;
const BUBBLE_Y: f32 = -112.0;
const BUBBLE_LEFT_X: f32 = -170.0;
const BUBBLE_TEXT_PAD: Vec2 = Vec2::new(12.0, 8.0);
/// `CGameMsgUnit::Show` segment colours (`0xb8`, `0xc0`, `0xc4`, `0xffff00ff`, `CGameMsg` default `0xffffff00`).
const MSG_TAG: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const MSG_SELF: [f32; 4] = [1.0, 0.0, 1.0, 1.0];
const MSG_LINK: [f32; 4] = [0xAA as f32 / 255.0, 1.0, 0xAA as f32 / 255.0, 1.0];
const MSG_BODY: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// `CItemTipBase::CombineAttrReduceDamage`'s colour.
const BLESS_TIP: [f32; 4] = [0.973, 0.455, 0.035, 1.0];

/// What a stack is called: its quality, its name, and a mark if it is bound.
fn stack_name(stack: Stack) -> String {
    let name = data::get().item(stack.id).map_or("", |i| &i.name);
    let quality = quality(stack.id).map_or(String::new(), |(q, ..)| format!("{q} "));
    let mark = if stack.bound { "(B)" } else { "" };
    format!("{quality}{name}{mark}")
}

/// Quality name, tip colour (`CItem::GetTipNameColor`), and slot animation (`CItem::GetActType`).
fn quality(id: u32) -> Option<(&'static str, [f32; 4], &'static str)> {
    if id >= 1_000_000
        || (700_000..=800_000).contains(&id)
        || (350..=389).contains(&(id / 1000))
        || rules::gear::is_steed(id)
    {
        return None;
    }
    Some(match id % 10 {
        6 => (
            data::text("quality_refined"),
            [0.369, 0.529, 0.792, 1.0],
            "royalbluelight",
        ),
        7 => (
            data::text("quality_unique"),
            [0.0, 1.0, 0.0, 1.0],
            "bluelight",
        ),
        8 => (
            data::text("quality_elite"),
            [0.910, 0.016, 0.992, 1.0],
            "redlight",
        ),
        9 => (
            data::text("quality_super"),
            [0.922, 0.898, 0.498, 1.0],
            "firelight",
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod inventory_tests {
    use super::*;

    #[test]
    fn grid_separators_and_bevels_keep_their_pixel_width() {
        let mut f = Frame::default();
        for step in 10..=80 {
            let snap = step as f32 / 20.0;
            f.snap = snap;
            let pixels = |v: Vec2| (v * snap).round();
            let line = Vec2::splat(f.snap.round());
            for origin in [Vec2::new(59., 112.), Vec2::new(1554.25, 28.5)] {
                for i in 0..12 {
                    let pos = origin + (i as f32 * GRID);
                    let next = origin + ((i + 1) as f32 * GRID);
                    let (at, size) = grid_rect(&f, pos, Vec2::splat(GRID));
                    assert_eq!(pixels(at), pixels(pos));
                    assert_eq!(pixels(next) - pixels(at + size), line);
                    assert_eq!(pixels(at + f.hairline()) - pixels(at), line);
                    assert_eq!(pixels(at + size) - pixels(at + (size - f.hairline())), line);
                }
            }
        }
    }

    #[test]
    fn dragged_grid_cells_keep_constant_size_and_lockstep() {
        let mut f = Frame::default();
        let grid_offset = Vec2::new(GRID_AT.x, 66.0);
        for step in 10..=80 {
            let snap = step as f32 / 20.0;
            f.snap = snap;
            let pixels = |v: Vec2| (v * snap).round();
            let mut expected: Option<Vec<(Vec2, Vec2)>> = None;
            for k in 0..40 {
                let raw = Vec2::new(59.0 + k as f32 * 0.37, 112.0 + k as f32 * 0.29);
                let prev = f.set_snap_origin(raw);
                let origin = f.snap_point(raw);
                let origin_px = pixels(origin);
                let mut layout = Vec::with_capacity(SHOP_COLS * SHOP_ROWS);
                for row in 0..SHOP_ROWS {
                    for col in 0..SHOP_COLS {
                        let pos = raw + grid_offset + Vec2::new(col as f32, row as f32) * GRID;
                        let (at, size) = grid_rect(&f, pos, Vec2::splat(GRID));
                        layout.push((pixels(at) - origin_px, pixels(size)));
                    }
                }
                f.restore_snap_origin(prev);
                if let Some(ref want) = expected {
                    assert_eq!(
                        &layout, want,
                        "cell layout shifted at snap={} step={k}",
                        f.snap
                    );
                } else {
                    expected = Some(layout);
                }
            }
        }
    }

    fn stack(id: u32) -> Option<Stack> {
        Some(Stack {
            id,
            amount: 1,
            bless: 0,
            bound: false,
        })
    }

    #[test]
    fn the_big_map_shows_the_whole_map_in_the_middle_of_the_screen() {
        let screen = Vec2::new(1280.0, 800.0);
        for (min, size) in [
            (Vec2::new(-500.0, 40.0), Vec2::new(4000.0, 2000.0)),
            (Vec2::ZERO, Vec2::new(1000.0, 3000.0)),
            (Vec2::ZERO, Vec2::new(300.0, 200.0)),
        ] {
            let view = big_map_view(screen, (min, size));
            let room = BIG_MAP_MARGIN + FRAME_EDGE;
            assert!(view.at.cmpge(Vec2::splat(room)).all(), "{view:?}");
            assert!((view.at + view.size).cmple(screen - room).all(), "{view:?}");
            let gaps = (view.at, screen - view.at - view.size);
            assert!((gaps.0 - gaps.1).abs().max_element() <= 1.0, "{view:?}");
            assert!(view.to_screen(min).abs_diff_eq(view.at, 1e-3));
            assert!(
                view.to_screen(min + size)
                    .abs_diff_eq(view.at + view.size, 1.0)
            );
            let mid = min + size / 2.0;
            assert!(view.to_world(view.to_screen(mid)).abs_diff_eq(mid, 1e-2));
        }
    }

    #[test]
    fn shop_opens_on_the_hero_class_and_fills_eight_columns() {
        let data = data::get();
        let archer = data.profession_named("intern_archer").unwrap().id;
        let mut stock = vec![data.items["stancher"]; 49];
        stock.push(data.items["lucky_bow"]);
        let mut shop = ShopUi::new(1, stock, Profession(archer));
        assert_eq!(shop.tab, ShopTab::Class(&data.class(archer).name));
        assert_eq!(shop.pages[0], [(0, 49)]);
        shop.filter(ShopTab::Kind("shop_hp"));
        assert_eq!(shop.pages[0].len(), 48);
        assert_eq!(shop.pages[1], [(0, 48)]);
        assert_eq!(cell_pos(7, SHOP_COLS), Vec2::new(7.0, 0.0));
    }

    #[test]
    fn shop_pages_fit_and_keep_stock_indices() {
        for npc in &data::get().npcs {
            let Some(data::Job::Sells(items)) = &npc.job else {
                continue;
            };
            let mut shop = ShopUi::new(1, items.clone(), Profession(10));
            let mut filtered = Vec::new();
            for tab in shop.tabs.clone() {
                shop.filter(tab);
                assert_eq!(shop.page, 0);
                for page in &shop.pages {
                    assert!(!page.is_empty());
                    let mut used = [false; SHOP_COLS * SHOP_ROWS];
                    for &(cell, idx) in page {
                        assert_eq!(shop_category(items[idx]), tab);
                        for c in
                            rules::gear::footprint(cell, items[idx], SHOP_COLS, SHOP_ROWS).unwrap()
                        {
                            assert!(!used[c]);
                            used[c] = true;
                        }
                        filtered.push(idx);
                    }
                }
                shop.page = shop.pages.len() - 1;
            }
            filtered.sort_unstable();
            assert_eq!(filtered, (0..items.len()).collect::<Vec<_>>());
        }
    }

    #[test]
    fn shop_window_can_be_dragged() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1280.0, 720.0);
        ui.open_shop(
            1,
            String::new(),
            vec![data::get().items["stancher"]],
            Profession(10),
        );
        ui.open_lower("152");
        let start = ui.at("0-152").unwrap();
        assert!(start.y >= WINDOW_TOP.floor());
        let close_start = ui.at("152-1104").unwrap();
        let size = ui.size("0-152");
        ui.hot.push(("0-152".into(), start, size, false));
        ui.mouse = start + Vec2::new(4.0, 4.0);
        ui.press();
        assert!(ui.moving.is_some_and(|(g, _)| g == "152"));
        ui.mouse += Vec2::new(100.0, 80.0);
        ui.follow_mouse(0.016);
        assert_eq!(ui.at("0-152"), Some(start + Vec2::new(100.0, 80.0)));
        assert_eq!(
            ui.at("152-1104"),
            Some(close_start + Vec2::new(100.0, 80.0))
        );
        ui.release(&game.hero);
        assert!(ui.moving.is_none());
        assert_eq!(ui.at("0-152"), Some(start + Vec2::new(100.0, 80.0)));
        // Dragged, it isn't pulled back to WINDOW_TOP.
        ui.open_lower("152");
        assert_eq!(ui.at("0-152"), Some(start + Vec2::new(100.0, 80.0)));
    }

    #[test]
    fn the_bag_and_character_window_open_under_the_minimap() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        for screen in [Vec2::new(1470.0, 919.0), Vec2::new(1024.0, 768.0)] {
            ui.screen = screen;
            for group in ["131", "153"] {
                let key = format!("0-{group}");
                ui.offsets.remove(group);
                let top = ui.at(&key).unwrap().y;
                ui.open_lower(group);
                let at = ui.at(&key).unwrap();
                let bottom = at.y + ui.size(&key).y;
                assert!(at.y >= top);
                assert!(at.y >= WINDOW_TOP.floor() || bottom >= screen.y - kit::ORB_SHOWN.y - 1.0);
                assert!(at.y == top || bottom <= screen.y - kit::ORB_SHOWN.y);

                // Dragged, it isn't pulled back down.
                ui.offsets.insert(group, Vec2::new(-30.0, -40.0));
                ui.open_lower(group);
                assert_eq!(ui.offsets[group], Vec2::new(-30.0, -40.0));
            }
        }
    }

    #[test]
    fn rows_keep_apart_and_spring_onto_each_other() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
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
        ui.settle = ui
            .row_dock("menu", near)
            .map(|dock| ("menu", dock, Vec2::ZERO));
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
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        // The buttons down at the very bottom, the skills dragged all round them.
        ui.offsets.insert("skills", Vec2::new(0.0, -400.0));
        ui.offsets
            .insert("menu", ui.on_screen("menu", Vec2::new(0.0, 500.0)));
        for x in (-300..=300).step_by(7) {
            for y in (-120..=60).step_by(5) {
                let want = ui.offsets["menu"] + Vec2::new(x as f32, y as f32 - 100.0);
                let skills = ui.row_offset(
                    "skills",
                    want - ui.row_home("skills") + ui.row_home("menu"),
                    ui.offsets["skills"],
                );
                assert!(!ui.rows_overlap("skills", skills), "{x},{y}");
                ui.offsets.insert("skills", skills);
            }
        }
    }

    #[test]
    fn a_row_held_on_the_other_stays_put_and_glides_when_it_crosses() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        ui.offsets.insert("menu", Vec2::new(0.0, -300.0));
        ui.offsets.insert("skills", Vec2::ZERO);
        let grip = ui.at("0-skills").unwrap() + Vec2::splat(5.0);
        ui.hot = vec![(
            "0-skills".into(),
            grip - 5.0,
            Vec2::new(Grip::STEP, MENU_H),
            false,
        )];
        ui.mouse = grip;
        assert!(ui.press() == Hit::Handled);

        // Wobbling about the buttons' middle from below, the skills stay under them.
        let middle = ui.at("0-menu").unwrap().y + MENU_H / 2.0 - ui.row_home("skills").y + grip.y;
        for wobble in [-6.0, 6.0, -10.0, 10.0, -3.0, 3.0] {
            ui.mouse = Vec2::new(grip.x, middle + wobble);
            ui.follow_mouse(0.016);
            assert!(
                ui.at("0-skills").unwrap().y > ui.at("0-menu").unwrap().y,
                "{wobble}"
            );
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
    fn bank_edits_end_on_confirmation_and_zero_transfers_stay_local() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &game.hero);
        let mut bank = net::Bank::default();
        bank.tabs[0].name = "Eski".into();
        bank.tabs.push(net::BankTab::new(2));
        ui.open_bank(bank);
        ui.bank_click("bank-edit");
        let field = ui.active_input().unwrap();
        assert_eq!(field.text, "Eski");
        field.clear();
        ui.chat_text("Yeni");
        ui.bank_click("bank-rename");
        assert!(!ui.chat_focused());
        assert!(matches!(
            ui.bank_acts.as_slice(),
            [net::BankAction::Rename(0, name)] if name == "Yeni"
        ));
        ui.bank_click("bank-edit");
        ui.hot
            .push(("bank-tab 1".into(), ui.mouse, Vec2::splat(20.), true));
        ui.press();
        assert!(!ui.chat_focused());
        assert_eq!(ui.bank.as_ref().unwrap().tab, 0);
        ui.release(hero);
        assert_eq!(ui.bank.as_ref().unwrap().tab, 1);
        ui.bank_click("bank-silver");
        ui.chat_text("0");
        ui.bank_click("bank-deposit");
        ui.bank_click("bank-withdraw");
        assert_eq!(ui.bank_acts.len(), 1);
    }

    #[test]
    fn wrapping_preserves_blank_lines_and_turkish_text() {
        let Some(game) = crate::test_game() else {
            return;
        };
        let font = &game.ui.font;
        assert_eq!(
            font.wrap("Çalışma\r\n\nPuanı\n", 120., PX),
            ["Çalışma", "", "Puanı", ""]
        );
        let mut lines = Vec::new();
        game.ui
            .wrap_chat(&[(WHITE, "Merhaba dünya")], 40., &mut lines);
        assert!(lines.len() > 1);
        for row in lines {
            assert!(row.iter().map(|p| game.ui.piece_width(p)).sum::<f32>() <= 40.);
        }
    }

    #[test]
    fn bubble_lines_count_emotes_at_their_drawn_width() {
        let Some(game) = crate::test_game() else {
            return;
        };
        let ui = &game.ui;
        let emote = char::from_u32(EMOTE).unwrap();
        let text = format!(
            "selam {} dünya {}",
            emote.to_string().repeat(9),
            "a".repeat(40)
        );
        let lines = ui.wrap_rich(&text, BUBBLE_WRAP_W);
        assert!(lines.len() > 2);
        for line in &lines {
            assert!(ui.rich_width(line) <= BUBBLE_WRAP_W, "{line:?}");
        }
        assert_eq!(lines.concat().replace(' ', ""), text.replace(' ', ""));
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

        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.focus_chat();
        ui.chat_text("selam");
        assert!(ui.chat_key(KeyCode::Enter, "Hero", 0.0));
        assert!(!ui.chat_focused());
        ui.focus_chat();
        assert!(!ui.chat_key(KeyCode::Enter, "Hero", 0.0));
        assert!(!ui.chat_focused());
    }

    #[test]
    fn ghost_chat_follows_death_and_revival_without_a_menu_entry() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        game.ui.activate("174-2444");
        game.ui.activate("145-1094");
        assert!(game.ui.chat_menu && game.ui.chat_channel == Channel::World);
        game.die(1000.0);
        let ui = &mut game.ui;
        assert!(!ui.chat_menu);
        ui.focus_chat();
        ui.activate("145-1094");
        assert!(!ui.chat_menu);
        ui.activate("174-1184");
        ui.chat_key(KeyCode::Tab, "Hero", 4100.0);
        assert_eq!(ui.outgoing_channel().label(), "Ghost");
        assert!(!CHANNELS.iter().any(|(c, _)| *c == Channel::Ghost));
        ui.chat_text("selam");
        assert!(ui.submit_chat("Hero", 4100.0));
        assert_eq!(ui.said.last().unwrap().0, net::GHOST_CHAT);
        assert_eq!(ui.chat_messages.last().unwrap().channel.tag(), "[Ghost]");
        ui.chat_text("@Other private");
        assert!(!ui.submit_chat("Hero", 4200.0));
        let i = ui.open_whisper("Other", None);
        ui.pm.sessions[i].input.insert("private");
        ui.send_whisper(i);
        assert_eq!(ui.said.len(), 1);
        assert_eq!(ui.pm.sessions[i].input.text, "private");
        ui.chat_input.clear();
        game.revive(25000.0);
        assert!(game.ui.outgoing_channel() == Channel::World);
        game.ui.chat_text("selam");
        assert!(game.ui.submit_chat("Hero", 25100.0));
        assert_eq!(game.ui.said.last().unwrap().0, net::WORLD_CHAT);
        assert!(game.ui.hear(net::GHOST_CHAT, "Other", "", "selam"));
        assert_eq!(
            game.ui.chat_messages.last().unwrap().channel.tag(),
            "[Ghost]"
        );
    }

    #[test]
    fn the_arrows_bring_back_sent_lines_but_never_over_one_being_written() {
        let Some(game) = crate::test_game() else {
            return;
        };
        let mut ui = game.ui;
        for line in ["bir", "iki", "iki"] {
            ui.focus_chat();
            ui.chat_text(line);
            assert!(ui.submit_chat("Hero", 0.0));
        }
        let mut press = |key, line: &str| {
            ui.chat_key(key, "Hero", 0.0);
            assert_eq!(ui.chat_input.text, line);
        };
        press(KeyCode::ArrowUp, "iki");
        press(KeyCode::ArrowUp, "bir");
        press(KeyCode::ArrowUp, "bir");
        press(KeyCode::ArrowDown, "iki");
        press(KeyCode::ArrowDown, "");
        ui.chat_text("yeni");
        ui.chat_key(KeyCode::ArrowUp, "Hero", 0.0);
        assert_eq!(ui.chat_input.text, "yeni");
    }

    #[test]
    fn rows_dock_either_way_round_and_move_together_by_the_right_button() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.screen = Vec2::new(1200.0, 800.0);
        let away = Vec2::new(-200.0, -300.0);
        ui.offsets.insert("menu", away);
        // The skills over the buttons, their grips lined up.
        let over = away - Vec2::new(0.0, 2.0 * ROW_STEP);
        assert_eq!(
            ui.row_dock("skills", over + Vec2::new(9.0, -7.0)),
            Some(over)
        );
        ui.offsets.insert("skills", over);

        let grip = ui.at("0-skills").unwrap() + Vec2::splat(5.0);
        ui.hot = vec![(
            "0-skills".into(),
            grip - 5.0,
            Vec2::new(Grip::STEP, MENU_H),
            false,
        )];
        ui.mouse = grip;
        assert!(ui.press_rows());
        ui.mouse += Vec2::new(150.0, 60.0);
        ui.follow_mouse(0.016);
        ui.release_rows();
        assert_eq!(ui.offsets["menu"], away + Vec2::new(150.0, 60.0));
        assert_eq!(ui.offsets["skills"], over + Vec2::new(150.0, 60.0));
    }

    #[test]
    fn windows_come_back_where_they_were_put_and_stay_on_the_screen() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        let file = std::env::temp_dir().join(format!("fetih-places-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        ui.keep_places_in(file.clone());
        ui.screen = Vec2::new(1600.0, 1000.0);
        for (group, x, y) in [
            ("152", 700.0, 40.0),
            ("menu", 500.0, -100.0),
            ("skills", 500.0, -100.0),
        ] {
            ui.offsets.insert(group, Vec2::new(x, y));
            ui.place(&[group]);
        }
        let (put, row) = (ui.at("0-152").unwrap(), ui.at("0-menu").unwrap());

        ui.offsets.clear();
        ui.placed.clear();
        ui.keep_places_in(file.clone());
        std::fs::remove_file(file).unwrap();
        for (wide, fits) in [(1600.0, true), (800.0, false), (1600.0, true)] {
            ui.screen = Vec2::new(wide, 1000.0);
            ui.fit_screen();
            for (key, was) in [("0-152", put), ("0-menu", row)] {
                let (at, size) = (ui.at(key).unwrap(), ui.size(key));
                assert!(at.x >= 0.0 && at.x + size.x <= wide, "{key} {at}");
                assert_eq!(at == was, fits, "{key} {at} {was}");
            }
        }
    }

    #[test]
    fn a_cancelled_right_drag_leaves_the_rows_free_to_let_go() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &game.hero);
        let grip = ui.at("0-skills").unwrap() + Vec2::splat(5.0);
        ui.hot = vec![(
            "0-skills".into(),
            grip - 5.0,
            Vec2::new(Grip::STEP, MENU_H),
            false,
        )];
        ui.mouse = grip;
        assert!(ui.press_rows());
        ui.cancel_pointer();
        assert!(!ui.together && ui.pm.moving.is_none());

        assert!(ui.press() == Hit::Handled);
        assert!(ui.moving.is_some());
        ui.release(hero);
        assert!(ui.moving.is_none());
    }

    #[test]
    fn a_button_acts_on_release_and_sliding_off_takes_the_press_back() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &game.hero);
        ui.hot = vec![("130-1007".into(), Vec2::ZERO, Vec2::splat(20.0), true)];
        let bag = ui.bag;
        ui.mouse = Vec2::splat(10.0);
        assert!(ui.press() == Hit::Handled);
        assert_eq!(ui.bag, bag);
        ui.mouse = Vec2::splat(100.0);
        assert!(ui.release(hero) == Hit::Handled);
        assert_eq!(ui.bag, bag);

        ui.mouse = Vec2::splat(10.0);
        assert!(ui.press() == Hit::Handled);
        assert!(ui.release(hero) == Hit::Click);
        assert_eq!(ui.bag, !bag);
    }

    #[test]
    fn escape_closes_one_thing_at_a_time_and_enter_answers_the_question() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        while !ui.exit {
            ui.escape();
        }
        ui.escape();
        (ui.bag, ui.subclass, ui.subclass_ask, ui.picking_trader) = (true, true, Some(0), true);

        ui.escape();
        assert!(ui.subclass_ask.is_none() && ui.picking_trader && !ui.exit);
        ui.escape();
        assert!(!ui.picking_trader && ui.subclass && !ui.exit);
        ui.escape();
        assert!(!ui.subclass && ui.bag && !ui.exit);
        ui.escape();
        assert!(!ui.bag && !ui.exit);
        ui.escape();
        assert!(ui.exit);

        // Enter neither quits nor types behind the exit dialog.
        ui.enter();
        assert!(ui.exit && !ui.chat_focused());
        ui.escape();
        ui.enter();
        assert!(!ui.exit && ui.chat_focused());

        // Leaving chat closes the action panel that kept the bar open.
        ui.action_panel = Some(ActionPanel::Actions);
        ui.chat_key(KeyCode::Escape, "", 0.0);
        assert!(!ui.chat_focused() && ui.action_panel.is_none());
    }

    #[test]
    fn escape_closes_the_window_on_top() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.exit = false;
        (ui.bag, ui.subclass) = (true, true);
        ui.stack = vec!["0-594", "0-153"];
        ui.escape();
        assert!(ui.subclass && !ui.bag);
        ui.escape();
        assert!(!ui.subclass && !ui.exit);
    }

    #[test]
    fn a_shop_closes_the_bag_only_when_it_opened_it() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        let stock = vec![data::get().items["stancher"]];
        let open = |ui: &mut Ui| ui.open_shop(1, String::new(), stock.clone(), Profession(10));

        // Opened by the shop, the bag goes with its close button, Escape or the server.
        ui.bag = false;
        open(ui);
        assert!(ui.bag);
        ui.activate("152-1104");
        assert!(!ui.shop_open() && !ui.bag);
        open(ui);
        open(ui);
        ui.escape();
        assert!(!ui.shop_open() && !ui.bag);
        open(ui);
        ui.close_shop();
        assert!(!ui.bag);

        // Open before, or opened again by hand, the bag stays.
        ui.bag = true;
        open(ui);
        ui.escape();
        assert!(!ui.shop_open() && ui.bag);
        ui.bag = false;
        open(ui);
        ui.activate("130-1007");
        ui.activate("130-1007");
        ui.activate("152-1104");
        assert!(!ui.shop_open() && ui.bag);

        // The bank does the same, and one taking over from the other keeps its claim.
        let bank = |ui: &mut Ui| ui.open_bank(net::Bank::default());
        ui.bag = false;
        bank(ui);
        assert!(ui.bag);
        ui.bank_click("bank-close");
        assert!(!ui.shop_open() && !ui.bag);
        open(ui);
        bank(ui);
        assert!(ui.bag && ui.bank.is_some() && ui.shop.is_none());
        ui.escape();
        assert!(!ui.shop_open() && !ui.bag);
        ui.bag = true;
        bank(ui);
        open(ui);
        ui.escape();
        assert!(!ui.shop_open() && ui.bag);
    }

    #[test]
    fn closing_the_attributes_pane_keeps_the_status_window_open() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.activate("131-1506");
        assert!(ui.sheet == Some(Page::Equipment) && ui.attributes_open);

        ui.activate("451-1180");
        assert!(ui.sheet == Some(Page::Equipment) && !ui.attributes_open);

        ui.activate("131-1030");
        assert!(ui.sheet == Some(Page::Alternate) && ui.attributes_open);

        ui.activate("451-1180");
        assert!(ui.sheet == Some(Page::Alternate) && !ui.attributes_open);

        ui.activate("131-1027");
        assert!(ui.sheet.is_none());

        ui.toggle_status();
        assert!(ui.sheet == Some(Page::Role) && ui.attributes_open);
    }

    #[test]
    fn passive_skills_stay_learned_but_out_of_the_hotbar() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let skills = [11120, 1000].map(|id| Skill { id, level: 0 });
        crate::teach(hero, ui, skills.to_vec());
        assert_eq!(hero.skills.len(), 2);
        assert_eq!(ui.quick[0], Some(1000));
        assert!(!ui.quick.contains(&Some(11120)));
        let listed = ui.tab_skills(&hero.skills, Tab::Magic);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, 1000);
        ui.set_slot(0, 11120);
        assert_eq!(ui.quick[0], Some(1000));
        for s in data::get().skills.values() {
            let alone = s.about.starts_with("Edilgen") || s.kind == crate::skill::BLESS;
            assert!(!(alone && ui.slottable(s.kind)), "{}", s.name);
        }
    }

    #[test]
    fn spells_go_in_slots_from_the_skill_page_and_the_chooser() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &game.hero);
        let first = ui.quick[0].unwrap();
        let spare = |s: &&Skill| ui.slottable(s.id) && !ui.quick.contains(&Some(s.id));
        let last = hero.skills.iter().rfind(spare).unwrap().id;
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
        ui.hot
            .push((format!("choose {first}"), Vec2::splat(200.0), cell, true));
        ui.mouse = Vec2::splat(201.0);
        assert!(ui.press() == Hit::Handled);
        assert!(ui.release(hero) == Hit::Click);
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
    fn a_dragged_item_lands_centred_on_the_mouse_in_the_bag() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        ui.inv = Inventory::default();
        ui.grid_at = Vec2::ZERO;
        ui.hot = (0..BAG)
            .map(|cell| {
                (
                    format!("bag {cell}"),
                    cell_pos(cell, COLUMNS) * GRID,
                    Vec2::splat(GRID),
                    false,
                )
            })
            .collect();
        let centre = |col: f32, row: f32| Vec2::new(col, row) * GRID;
        ui.inv.bag[0] = stack(150009);
        ui.inv.bag[2] = stack(130009);

        ui.mouse = centre(0.5, 0.5);
        assert!(ui.press() == Hit::Handled);
        ui.mouse = centre(5.5, 11.5);
        assert!(ui.release(hero) == Hit::Handled);
        assert_eq!(ui.inv.bag[BAG - 1], stack(150009));

        // The armour, taken by its bottom cell, goes where its middle is let go.
        ui.mouse = centre(2.5, 2.5);
        assert!(ui.press() == Hit::Handled);
        ui.mouse = centre(1.0, 7.5);
        ui.release(hero);
        assert_eq!(ui.inv.bag[6 * COLUMNS], stack(130009));
        assert_eq!(ui.spot_at(centre(1.5, 8.5)), Some(Spot::Bag(6 * COLUMNS)));
    }

    #[test]
    fn right_click_sends_city_scroll_use() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.inv
            .set(Spot::Bag(0), stack(data::get().items["castle_gate"]));
        ui.hot = vec![("bag 0".into(), Vec2::ZERO, Vec2::splat(40.0), false)];
        ui.mouse = Vec2::splat(10.0);
        assert!(ui.use_item(&game.hero) == Hit::Click);
        assert!(matches!(
            ui.item_acts.pop(),
            Some(ItemAct::Use(Spot::Bag(0)))
        ));
    }

    #[test]
    fn equipment_moves_require_the_class_rank_and_level() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let bag = Spot::Bag(0);
        let body = Spot::Worn(Gear::Body);
        let armor = stack(131159);
        let coat = ui.inv.get(body);
        ui.inv.set(bag, armor);
        ui.hot = vec![
            ("bag 0".into(), Vec2::ZERO, Vec2::splat(40.0), false),
            ("gear 8".into(), Vec2::splat(50.0), Vec2::splat(40.0), false),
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
    fn the_alternate_page_dresses_the_alternate_set_and_switches_sets() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let helm = stack(118039);
        let head = DOLL.iter().position(|&(g, _)| g == Gear::Head).unwrap();
        ui.inv = rules::gear::Inventory::default();
        ui.inv.set(Spot::Bag(0), helm);
        hero.level = 130;
        hero.profession = ui.profession("trojan").unwrap();
        ui.sheet = Some(Page::Alternate);
        ui.hot = vec![
            ("bag 0".into(), Vec2::ZERO, Vec2::splat(40.0), false),
            (
                format!("gear {head}"),
                Vec2::splat(50.0),
                Vec2::splat(40.0),
                false,
            ),
        ];
        assert!(ui.press() == Hit::Handled);
        ui.mouse = Vec2::splat(51.0);
        assert!(ui.release(hero) == Hit::Gear);
        assert_eq!(
            (ui.inv.get(Spot::Alt(Gear::Head)), ui.inv.worn(Gear::Head)),
            (helm, None)
        );
        assert!(ui.activate("428-1681") == Hit::Gear);
        assert_eq!(ui.inv.worn(Gear::Head), Some(118039));
        assert!(ui.use_item(hero) == Hit::Gear);
        assert_eq!(
            (ui.inv.get(Spot::Alt(Gear::Head)), ui.inv.get(Spot::Bag(0))),
            (None, helm)
        );
    }

    #[test]
    fn small_weapons_move_freely_inside_equipment_slot_grid() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let left = DOLL.iter().position(|&(g, _)| g == Gear::Left).unwrap();
        let left_spot = Spot::Worn(Gear::Left);
        let arrows = stack(1050000);
        let shield = stack(900009);
        assert_eq!(rules::gear::size(1050000), (1, 2));
        assert_eq!(rules::gear::size(900009), (2, 3));

        ui.sheet = Some(Page::Equipment);
        let page = ui.at(gear_page(false)).unwrap();
        let [x, y, sw, sh] = DOLL[left].1;
        let slot_pos = page + Vec2::new(x, y);
        let slot_size = Vec2::new(sw, sh) * DOLL_GRID;

        ui.inv = rules::gear::Inventory::default();
        ui.inv.set(left_spot, arrows);
        ui.hot = vec![
            (format!("gear-slot {left}"), slot_pos, slot_size, false),
            (
                format!("gear {left}"),
                slot_pos,
                Vec2::new(1.0, 2.0) * DOLL_GRID,
                false,
            ),
        ];

        // Empty cells in the 2x4 grid do not hover/pick the 1x2 item.
        ui.mouse = slot_pos + Vec2::new(1.5, 3.0) * DOLL_GRID;
        assert_eq!(ui.spot_at(ui.mouse), None);

        // Pick up the 1x2 item and drop it at (1, 2) inside the same slot.
        ui.mouse = slot_pos + Vec2::new(0.5, 1.0) * DOLL_GRID;
        assert_eq!(ui.spot_at(ui.mouse), Some(left_spot));
        assert!(ui.press() == Hit::Handled);
        ui.mouse = slot_pos + Vec2::new(1.5, 3.0) * DOLL_GRID;
        assert_eq!(ui.drop_spot(left_spot), Some(left_spot));
        assert!(ui.release(hero) == Hit::Handled);
        assert_eq!(ui.gear_cell(left, left_spot, 1050000), (1, 2));

        // A larger 2x3 item clamps back inside the 2x4 grid.
        ui.inv.set(left_spot, shield);
        assert_eq!(ui.gear_cell(left, left_spot, 900009), (0, 1));
    }

    #[test]
    fn taoist_branches_share_general_gear_and_keep_branch_requirements() {
        // Gear for every taoist needs the class's first profession, `intern_taoist`.
        assert!(Profession(100).meets(100));
        assert!(Profession(135).meets(100));
        assert!(Profession(143).meets(143));
        assert!(!Profession(142).meets(143));
        assert!(!Profession(135).meets(143));
        assert!(!Profession(75).meets(100));
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Channel {
    System,
    Ghost,
    Talk,
    Whisper,
    Team,
    Broadcast,
    World,
}

/// `CMenuTalk` (window `174`) buttons.
const CHANNELS: [(Channel, &str); 5] = [
    (Channel::Talk, "174-1182"),
    (Channel::Whisper, "174-1183"),
    (Channel::Team, "174-1184"),
    (Channel::Broadcast, "174-1549"),
    (Channel::World, "174-2444"),
];

impl Channel {
    fn label(self) -> &'static str {
        match self {
            Channel::Talk | Channel::System => data::text("channel_talk"),
            Channel::Ghost => data::text("channel_ghost"),
            Channel::Whisper => data::text("channel_whisper"),
            Channel::Team => data::text("channel_team"),
            Channel::Broadcast => data::text("channel_broadcast"),
            Channel::World => data::text("channel_world"),
        }
    }

    /// What a line in the channel starts with.
    fn tag(self) -> &'static str {
        match self {
            Channel::Talk | Channel::System => data::text("tag_talk"),
            Channel::Ghost => data::text("tag_ghost"),
            Channel::Whisper => data::text("tag_whisper"),
            Channel::Team => data::text("tag_team"),
            Channel::Broadcast => data::text("tag_broadcast"),
            Channel::World => data::text("tag_world"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ChatFocus {
    None,
    Message,
    /// A whisper window's line.
    Whisper(usize),
    Blacklist,
    Friend,
    BankName,
    BankSilver,
    BoothPrice,
    BoothHawk,
    Donation,
    TradeSilver,
    NpcInput,
    TreeSearch,
}

struct NpcDialogUi {
    dialog: net::NpcDialog,
    input: TextInput,
}

/// What the hero asks the server to do with its things.
pub enum ItemAct {
    Swap { from: Spot, to: Spot },
    PlaceGear { spot: Spot, pos: [u8; 2] },
    Use(Spot),
    WearAlt(bool),
    Tidy,
}

pub enum ShopAct {
    Buy { npc: u32, item: u32 },
    Sell { npc: u32, slot: usize },
}

const SHOP_COLS: usize = 8;
const SHOP_ROWS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShopTab {
    Class(&'static str),
    Kind(&'static str),
}

impl ShopTab {
    fn label(self) -> &'static str {
        match self {
            Self::Class(name) => name,
            Self::Kind(key) => data::text(key),
        }
    }
}

fn shop_category(id: u32) -> ShopTab {
    let item = data::get().item(id);
    if let Some(i) = item
        && i.profession != 0
    {
        return ShopTab::Class(&data::get().class(i.profession).name);
    }
    ShopTab::Kind(match Gear::of(id) {
        Some(Gear::Right) if rules::gear::is_two_handed(id) => "shop_two",
        Some(Gear::Right) => "shop_one",
        Some(Gear::Head) if item.is_some_and(|i| i.kind_key == "earring") => "shop_jewelry",
        Some(Gear::Head | Gear::Body | Gear::Left) => "shop_shared",
        Some(Gear::Ring | Gear::Neck) => "shop_jewelry",
        Some(Gear::Boots) => "kind_boots",
        Some(Gear::Steed | Gear::Crop) => "shop_mount",
        _ => match item {
            Some(i) if i.teleport.is_some() => "shop_scroll",
            Some(i) if i.hp > 0 => "shop_hp",
            Some(i) if i.mp > 0 => "shop_mp",
            _ => "shop_other",
        },
    })
}

struct ShopUi {
    npc: u32,
    name: String,
    items: Vec<u32>,
    tabs: Vec<ShopTab>,
    tab: ShopTab,
    // (grid cell, original stock index) on each page.
    pages: Vec<Vec<(usize, usize)>>,
    page: usize,
    selling: bool,
}

impl ShopUi {
    fn top(&self) -> f32 {
        match self.tabs.len() {
            0 | 1 => GRID_AT.y,
            2..=5 => 62.0,
            _ => 88.0,
        }
    }

    fn new(npc: u32, items: Vec<u32>, profession: Profession) -> Self {
        let mut tabs = Vec::new();
        for &id in &items {
            let category = shop_category(id);
            if !tabs.contains(&category) {
                tabs.push(category);
            }
        }
        tabs.sort_by_key(|t| match t {
            ShopTab::Class(name) => *name,
            ShopTab::Kind(_) => "",
        });
        let class = ShopTab::Class(&data::get().class(profession.0).name);
        let tab = if tabs.contains(&class) {
            class
        } else {
            tabs.first().copied().unwrap_or(ShopTab::Kind("shop_other"))
        };
        let mut shop = Self {
            npc,
            name: String::new(),
            items,
            tabs,
            tab,
            pages: Vec::new(),
            page: 0,
            selling: false,
        };
        shop.filter(tab);
        shop
    }

    fn filter(&mut self, tab: ShopTab) {
        self.tab = tab;
        self.page = 0;
        self.pages = vec![Vec::new()];
        let mut used = [false; SHOP_COLS * SHOP_ROWS];
        for (idx, &id) in self.items.iter().enumerate() {
            if shop_category(id) != tab {
                continue;
            }
            let cell = (0..used.len())
                .find(|&cell| {
                    rules::gear::footprint(cell, id, SHOP_COLS, SHOP_ROWS)
                        .is_some_and(|mut cells| cells.all(|c| !used[c]))
                })
                .unwrap_or_else(|| {
                    self.pages.push(Vec::new());
                    used.fill(false);
                    0
                });
            for c in rules::gear::footprint(cell, id, SHOP_COLS, SHOP_ROWS).unwrap() {
                used[c] = true;
            }
            self.pages.last_mut().unwrap().push((cell, idx));
        }
    }
}

/// `CDlgTrade` (window 137).
pub struct Trade {
    name: String,
    level: u32,
    /// The bag slots put in and what the other put in, each with its cell in the grid.
    pub offered: Vec<(usize, usize)>,
    theirs: Vec<(usize, Stack)>,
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
    /// Agrees to trade with the hero who asked.
    Accept(u32),
    Offer {
        slot: usize,
        cell: usize,
    },
    Silver(u32),
    Agree(u64),
    Cancel,
}

struct TeamRequest {
    id: u32,
    name: String,
    invite: bool,
}

#[derive(Clone)]
pub(crate) struct TextInput {
    pub(crate) text: String,
    pub(crate) cursor: usize,
    limit: usize,
}

impl TextInput {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            limit,
        }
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

    /// Its digits grouped as the language writes numbers, the cursor after the same digit.
    pub(crate) fn grouped(&self) -> Self {
        let text = data::number(&self.text);
        let before = self.text[..self.cursor]
            .chars()
            .filter(char::is_ascii_digit)
            .count();
        let cursor = text
            .char_indices()
            .filter(|(_, c)| c.is_ascii_digit())
            .nth(before.wrapping_sub(1))
            .map_or(0, |(i, c)| i + c.len_utf8());
        Self {
            text,
            cursor,
            limit: self.limit,
        }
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

    pub(crate) fn edit_key(&mut self, key: KeyCode) -> bool {
        match key {
            KeyCode::Backspace => self.backspace(),
            KeyCode::Delete => self.delete(),
            KeyCode::ArrowLeft => self.left(),
            KeyCode::ArrowRight => self.right(),
            KeyCode::Home => self.home(),
            KeyCode::End => self.end(),
            _ => return false,
        }
        true
    }
}

/// How full the hero's vigor bar is, and its fill: grey while the steed is winded.
pub(crate) fn vigor(hero: &Hero) -> (f32, [f32; 4]) {
    let ratio = (hero.vigor_shown / hero.max_vigor.max(1) as f32).clamp(0.0, 1.0);
    let color = if hero.winded {
        [0.55, 0.55, 0.55, 1.0]
    } else {
        vigor_color(ratio)
    };
    (ratio, color)
}

/// The vigor bar's fill: red when spent, through orange and yellow, to green when full.
fn vigor_color(ratio: f32) -> [f32; 4] {
    const STOPS: [(f32, [f32; 3]); 4] = [
        (0.0, [0.85, 0.18, 0.15]),
        (0.3, [0.92, 0.48, 0.16]),
        (0.6, [0.92, 0.80, 0.22]),
        (1.0, [0.25, 0.82, 0.42]),
    ];
    let i = STOPS
        .iter()
        .rposition(|(at, _)| *at <= ratio)
        .unwrap_or(0)
        .min(STOPS.len() - 2);
    let ((a, from), (b, to)) = (STOPS[i], STOPS[i + 1]);
    let t = ((ratio - a) / (b - a)).clamp(0.0, 1.0);
    let c = |k: usize| from[k] + (to[k] - from[k]) * t;
    [c(0), c(1), c(2), 1.0]
}

/// The texture coordinates round an icon's picture: where it isn't clear.
pub(crate) fn opaque_bounds(img: &tq::tex::Rgba) -> [f32; 4] {
    let (w, h) = (img.width as usize, img.height as usize);
    let solid = |x: usize, y: usize| img.pixels[(y * w + x) * 4 + 3] > 24;
    let (mut lo, mut hi) = ((w, h), (0, 0));
    for y in 0..h {
        for x in 0..w {
            if solid(x, y) {
                lo = (lo.0.min(x), lo.1.min(y));
                hi = (hi.0.max(x + 1), hi.1.max(y + 1));
            }
        }
    }
    if hi.0 <= lo.0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    [
        lo.0 as f32 / w as f32,
        lo.1 as f32 / h as f32,
        hi.0 as f32 / w as f32,
        hi.1 as f32 / h as f32,
    ]
}

fn cell_pos(cell: usize, columns: usize) -> Vec2 {
    Vec2::new((cell % columns) as f32, (cell / columns) as f32)
}

fn footprint(id: u32) -> Vec2 {
    let (w, h) = rules::gear::size(id);
    Vec2::new(w as f32, h as f32) * GRID
}

// Snap the full footprint before reserving its right and bottom separators.
fn grid_rect(f: &Frame, at: Vec2, size: Vec2) -> (Vec2, Vec2) {
    let (at, size) = f.snap_rect(at, size);
    (at, size - f.hairline())
}

/// What goes into an empty slot, as if carved behind it.
fn engraving(gfx: &mut Gfx, f: &mut Frame, gear: Gear, at: Vec2, size: Vec2) {
    let path = format!("art/engraving_{gear:?}.png").to_lowercase();
    if gfx.texture_size(&path).is_some() {
        f.quad(&path, at, size, [0.0, 0.0, 1.0, 1.0], ENGRAVED);
    }
}

fn glow_key(ani: &str, (w, h): (usize, usize), frame: usize) -> String {
    format!("glow/{ani}/{w}x{h}/{frame}")
}

/// A quality's light (`ani/effect.ani`, one 64 × 64 frame a slot) for an item `w` × `h`
/// cells: the frame's lightning, softened and mirrored across the cells, and a wash of its
/// colour, both strongest just in from the item's (rounded) edges and gone a few px in;
/// dithered.
fn quality_glow(frame: &tq::tex::Rgba, (w, h): (usize, usize)) -> tq::tex::Rgba {
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    let texel = |x: usize, y: usize| {
        let i = (y.min(fh - 1) * fw + x.min(fw - 1)) * 4;
        let p = &frame.pixels[i..i + 4];
        let a = p[3] as f32 / 255.0;
        [
            p[0] as f32 / 255.0 * a,
            p[1] as f32 / 255.0 * a,
            p[2] as f32 / 255.0 * a,
            a,
        ]
    };
    // The frame's own lightning, inside its rounded ring, blurred a little.
    let (from, side) = (fw / 6, fw - 2 * (fw / 6));
    let mut light = vec![[0.0f32; 4]; side * side];
    for y in 0..side {
        for x in 0..side {
            let mut sum = [0.0; 4];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (2, 1), (1, 2), (1, 1)] {
                let p = texel(from + x + dx, from + y + dy);
                for k in 0..4 {
                    sum[k] += p[k] / 6.0;
                }
            }
            light[y * side + x] = sum;
        }
    }
    let total = light.iter().fold([0.0f32; 4], |s, p| {
        [s[0] + p[0], s[1] + p[1], s[2] + p[2], s[3] + p[3]]
    });
    let colour = [
        total[0] / total[3].max(1e-3),
        total[1] / total[3].max(1e-3),
        total[2] / total[3].max(1e-3),
    ];
    let mirror = |t: usize| {
        let t = t % (2 * side);
        if t < side { t } else { 2 * side - 1 - t }
    };
    let (width, height) = (w * GLOW_CELL, h * GLOW_CELL);
    let cell = GLOW_CELL as f32;
    let (fade, round) = (GLOW_FADE * cell, 0.18 * cell);
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let (ex, ey) = (px.min(width as f32 - px), py.min(height as f32 - py));
            let edge = if ex < round && ey < round {
                round - Vec2::new(round - ex, round - ey).length()
            } else {
                ex.min(ey)
            }
            .max(0.0);
            let rise = (edge / (0.05 * cell)).min(1.0);
            let near = (-edge / fade).exp() * rise * (2.0 - rise);
            let l = light[mirror(y * side / GLOW_CELL) * side + mirror(x * side / GLOW_CELL)];
            let wash = GLOW_EDGE * near;
            let spark = (l[3] * near).min(1.0);
            let alpha = 1.0 - (1.0 - wash) * (1.0 - spark);
            let rgb: [f32; 3] = std::array::from_fn(|k| {
                let lit = if l[3] > 0.0 { l[k] / l[3] } else { colour[k] };
                (colour[k] * wash + lit * spark * (1.0 - wash)) / alpha.max(1e-3)
            });
            let dither = ((x * 7 + y * 13) % 16) as f32 / 16.0 - 0.5;
            let byte = |v: f32| (v * 255.0 + dither).round().clamp(0.0, 255.0) as u8;
            pixels.extend([byte(rgb[0]), byte(rgb[1]), byte(rgb[2]), byte(alpha)]);
        }
    }
    tq::tex::Rgba {
        width: width as u32,
        height: height as u32,
        pixels,
    }
}

fn anim_frame<'a>(gfx: &mut Gfx, frames: &'a [String], now: f64, ms: u64) -> Option<&'a str> {
    if frames.is_empty() {
        return None;
    }
    let path = &frames[(now as u64 / ms) as usize % frames.len()];
    let ready = gfx.texture_size(path).is_some();
    for other in frames {
        gfx.texture_size(other);
    }
    ready.then_some(path.as_str())
}

fn draw_part(
    gfx: &mut Gfx,
    f: &mut Frame,
    path: &str,
    at: Vec2,
    size: Vec2,
    part: (f32, f32),
) -> bool {
    let Some(tex) = gfx.texture_size(path) else {
        return false;
    };
    f.quad(
        path,
        at,
        size,
        [
            part.0 / tex.x,
            part.0 / tex.y,
            part.1 / tex.x,
            part.1 / tex.y,
        ],
        WHITE,
    );
    true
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
    Settings,
    Gear,
    Potion(usize),
    Gesture(u32),
    /// Clicking an XP skill icon on `CDlgXp` (`0-189`), or a skill on the item bar.
    XpSpell(u32),
    Ride,
    Revive,
    /// A place to be taken to.
    Travel(path::Goal),
    /// A minimap point to go to; `true` to jump there (Ctrl).
    Walk(Vec2, Travel),
    PkMode(net::PkMode),
    /// Lets a bag slot's item fall under the mouse, or at the hero's feet.
    Drop(usize),
    DropHere(usize),
    Quit,
    SwitchHero,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Role,
    Equipment,
    /// `CDlgSubWeapon` (window 428).
    Alternate,
}

#[derive(Clone, Copy)]
enum ActionPanel {
    Actions,
    Emoticons(usize),
    /// `CDlgDance` (window 421).
    Dances,
}

#[derive(Clone)]
struct Control {
    pos: Vec2,
    size: Vec2,
    base: u32,
    ani: Option<String>,
    /// `BGShowType=2`: the picture's frames stack top to bottom.
    stacked: bool,
}

pub struct Ui {
    pub(crate) prefs: crate::settings::Preferences,
    pub magics: HashMap<u32, Magic>,
    /// The spells in the skill row.
    pub quick: [Option<u32>; QUICK],
    /// Where the hero's skill row is kept, if it is.
    quick_file: Option<PathBuf>,
    /// The slot whose spell chooser is open.
    chooser: Option<usize>,
    /// A spell under the mouse button, and the slot it was taken from.
    held: Option<(u32, Option<usize>)>,
    pub bar: bar::Bar,
    controls: HashMap<String, Control>,
    pictures: tq::map::AniTable,
    icons: tq::map::AniTable,
    slot_fx: HashMap<String, Vec<String>>,
    pub(crate) hero_icon: Option<String>,
    /// Where the hero's parked or recalled steed is, for the maps.
    pub(crate) steed_mark: Option<Vec2>,
    dialog_bubble: Vec<String>,
    arrow_icon: Option<String>,
    /// The status cards shown, and the pictures in `ani/effect.ani`.
    cards: Vec<cards::Card>,
    card_pictures: HashMap<String, String>,
    lucky_finish: Option<f64>,
    emotions: Vec<Vec<String>>,
    pub inv: Inventory,
    pub silver: u32,
    /// Items' own models, for their pictures; none for an item drawn by its icon.
    item_meshes: HashMap<u32, Option<ItemMesh>>,
    /// Quality glows made so far, by animation, item size and frame.
    glows: HashSet<(&'static str, (usize, usize), usize)>,
    clock: f64,
    /// The last thing that couldn't be done and why, and when it was said.
    refused: Option<(String, f64)>,
    /// The part of each icon its picture takes, as texture coordinates.
    icon_crops: HashMap<String, [f32; 4]>,
    /// The bag grid's top left, as last drawn.
    grid_at: Vec2,
    /// Where each worn/alternate item sits inside its slot grid (col, row), indexed by `Gear`.
    worn_pos: [[u8; 2]; net::WORN_SLOTS],
    alt_pos: [[u8; 2]; net::WORN_SLOTS],
    pub(crate) font: Font,
    pub(crate) title: Font,
    pub(crate) pill: Pill,
    /// The character window's title plate (`OpenHole_EquipOutBG`).
    orbs: Orbs,
    menu_grip: Grip,
    pub screen: Vec2,
    pub mouse: Vec2,
    /// Pixels to a unit: see `crate::ui_scale`.
    pub scale: f32,
    minimap_open: bool,
    minimap_zoom: u8,
    minimap_view: MapView,
    /// The whole map over the screen while Shift+M is held.
    big_map: bool,
    big_map_view: MapView,
    pub(crate) path: path::PathUi,
    bag: bool,
    sheet: Option<Page>,
    attributes_open: bool,
    offsets: HashMap<&'static str, Vec2>,
    /// Where the player put things, and the file that keeps it, if one does.
    placed: BTreeMap<&'static str, Vec2>,
    placed_file: Option<PathBuf>,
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
    /// The lines sent, and how many back the arrows have gone.
    chat_sent: Vec<String>,
    chat_back: usize,
    /// The names last whispered to, latest first.
    whispered: Vec<String>,
    chat_focus: ChatFocus,
    chat_messages: Vec<ChatMessage>,
    chat_cache: Option<(f32, Vec<Vec<Piece>>)>,
    pub chat_bubble: Option<(String, f64)>,
    /// Lines sent and not yet handed to the server: channel, whom to, what.
    pub said: Vec<(u8, String, String)>,
    chat_scroll: usize,
    chat_log_rect: Option<(Vec2, Vec2)>,
    chat_slider: f32,
    slider_grab: f32,
    action_panel: Option<ActionPanel>,
    /// `CDlgPk`, the PK modes to choose from.
    pk_open: bool,
    /// Last seen PK mode and active button flash `(start_ms, duration_ms)`.
    pk_mode: Option<net::PkMode>,
    pk_flash: Option<(f64, f64)>,
    exit: bool,
    pub trade: Option<Trade>,
    pub trade_acts: Vec<TradeAct>,
    broadcast: broadcast::BroadcastUi,
    pub broadcast_acts: Vec<net::BroadcastAct>,
    /// The Trade button is waiting for a hero to be clicked.
    pub picking_trader: bool,
    /// The View button (`580-4168`) is waiting for a hero to be clicked.
    pub picking_view: bool,
    pub picking_team: Option<bool>,
    pub view_equip: Option<view::PeerEquipView>,
    pub team_acts: Vec<net::TeamAction>,
    team_open: bool,
    team_self: u32,
    team: Vec<net::TeamMember>,
    pub team_states: Vec<net::TeamState>,
    team_selected: Option<u32>,
    team_settings: bool,
    team_rules: net::TeamRules,
    team_requests: Vec<TeamRequest>,
    marry_request: Option<(u32, String)>,
    trade_request: Option<(u32, String)>,
    /// What the hero is asked about before it is gone: its bag slot and the shop it goes to,
    /// if not the ground.
    losing: Option<(usize, Stack, Option<u32>)>,
    pub marry_acts: Vec<(u32, bool)>,
    pub(crate) pm: pm::PmUi,
    /// The hero's name and appearance, for its own whispers.
    pub me: String,
    me_body: u32,
    me_face: u16,
    npc_dialog: Option<NpcDialogUi>,
    pub npc_replies: Vec<(u8, String)>,
    bank: Option<bank::BankUi>,
    booth: Option<booth::BoothUi>,
    face: Option<face::FaceUi>,
    pub face_pick: Option<u16>,
    bless: Option<bless::BlessUi>,
    /// The bag slot whose stack is to be blessed.
    pub bless_ask: Option<(usize, Stack)>,
    pub nobility: nobility::Nobility,
    pub gifts: gifts::Gifts,
    pub arena: arena::Arena,
    pub bank_acts: Vec<net::BankAction>,
    pub booth_acts: Vec<net::BoothAction>,
    /// The empty booth `CDlgMsgBox` asks about before vending starts there.
    pub booth_ask: Option<u32>,
    /// The empty booth the hero agreed to vend at.
    pub booth_go: Option<u32>,
    shop: Option<ShopUi>,
    /// The shop or bank opened the bag, so the bag closes with it.
    shop_bag: bool,
    pub shop_acts: Vec<ShopAct>,
    /// Something waits for the player, who may be in another program.
    pub calls: Option<UserAttentionType>,
    /// What the last frame drew, bottom first; each is one window or part of the screen.
    layers: Vec<Layer>,
    /// The open windows, the last touched on top.
    stack: Vec<&'static str>,
    /// The layer being drawn, and the one that was under the mouse.
    drawing: Option<&'static str>,
    under: Option<&'static str>,
    /// The hero's class, level and body, to tell what it can wear.
    wearer: (Profession, u32, u32),
    /// Sounds to play, each where the original's windows play it.
    pub sounds: Vec<&'static str>,
    pub item_acts: Vec<ItemAct>,
    subclass: bool,
    /// The ranks' window is open.
    quest: bool,
    profession: u8,
    /// The subclass whose upgrade `CDlgMsgBox` asks about.
    subclass_ask: Option<usize>,
    /// `CDlgSubProfession`'s title plate.
    pub subclass_acts: Vec<net::SubclassAct>,
    /// The hero as the subclass window reads it.
    subclasses: net::Subclasses,
    level: u32,
    dead: bool,
    tree: Option<tree::TreeView>,
    /// `JianghuBG`'s title plate, for the passive tree window.
    /// Star Land's sky behind the tree: its tiles' size and its puzzle.
    tree_sky: Option<(f32, crate::world::Back)>,
    pub tree_acts: Vec<net::TreeAct>,
    /// The hero as the tree window reads it: what it holds, its class, the skills it knows.
    held_tree: net::Tree,
    class: String,
    tree_profession: u8,
    tree_known: Vec<u32>,
    tree_search: TextInput,
}

impl Ui {
    pub fn new(vfs: &Vfs) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        let mut controls: HashMap<String, Control> = HashMap::new();
        {
            let mut seen: HashMap<String, u8> = HashMap::new();
            tq::ini_visit(&read("ini/GUI.ini")?, |sec, k, v| {
                let bit = match k {
                    "x" => 1,
                    "y" => 2,
                    "w" => 4,
                    "h" => 8,
                    "base" => 16,
                    "anisection" => 32,
                    "bgshowtype" => 64,
                    _ => return,
                };
                let flags = seen.entry(sec.to_string()).or_insert(0);
                if *flags & bit != 0 {
                    return;
                }
                *flags |= bit;
                let c = controls.entry(sec.to_string()).or_insert_with(|| Control {
                    pos: Vec2::ZERO,
                    size: Vec2::ZERO,
                    base: 0,
                    ani: None,
                    stacked: false,
                });
                match k {
                    "x" => c.pos.x = v.parse().unwrap_or(0.0),
                    "y" => c.pos.y = v.parse().unwrap_or(0.0),
                    "w" => c.size.x = v.parse().unwrap_or(0.0),
                    "h" => c.size.y = v.parse().unwrap_or(0.0),
                    "base" => c.base = v.parse::<f32>().unwrap_or(0.0) as u32,
                    "anisection" => c.ani = Some(v.to_ascii_lowercase()),
                    "bgshowtype" => c.stacked = v == "2",
                    _ => {}
                }
            });
        }
        // `Chat.dll`'s windows: its own GUI file, whose window numbers GUI.ini doesn't use.
        if let Some(data) = vfs.read("ini/CHATGUI.ini") {
            let mut chat: HashMap<String, Control> = HashMap::new();
            let mut seen: HashMap<String, u8> = HashMap::new();
            tq::ini_visit(&data, |sec, k, v| {
                if controls.contains_key(sec) {
                    return;
                }
                let bit = match k {
                    "x" => 1,
                    "y" => 2,
                    "w" => 4,
                    "h" => 8,
                    "anisection" => 16,
                    _ => return,
                };
                let flags = seen.entry(sec.to_string()).or_insert(0);
                if *flags & bit != 0 {
                    return;
                }
                *flags |= bit;
                let c = chat.entry(sec.to_string()).or_insert_with(|| Control {
                    pos: Vec2::ZERO,
                    size: Vec2::ZERO,
                    base: 0,
                    ani: None,
                    stacked: false,
                });
                match k {
                    "x" => c.pos.x = v.parse().unwrap_or(0.0),
                    "y" => c.pos.y = v.parse().unwrap_or(0.0),
                    "w" => c.size.x = v.parse().unwrap_or(0.0),
                    "h" => c.size.y = v.parse().unwrap_or(0.0),
                    "anisection" => c.ani = Some(v.to_ascii_lowercase()),
                    _ => {}
                }
            });
            controls.extend(chat);
        }
        Self::register_view_controls(&mut controls);
        Self::register_booth_controls(&mut controls);
        Self::register_broadcast_controls(&mut controls);
        Self::register_pm_controls(&mut controls);
        Self::register_gift_controls(&mut controls);
        for (key, x, y, w, h) in [
            ("0-noble", 100., 50., 684., 512.),
            ("noble-amount", 106., 161., 105., 20.),
            ("0-bank", 32., 45., 462., 524.),
            ("0-quest", 292., 120., 440., 312.),
            ("bank-name", 0., 0., 103., 18.),
            ("bank-silver", 185., 0., 119., 22.),
        ] {
            controls.insert(
                key.into(),
                Control {
                    pos: Vec2::new(x, y),
                    size: Vec2::new(w, h),
                    base: 0,
                    ani: None,
                    stacked: false,
                },
            );
        }
        let menu_w = Grip::STEP + (MENU.len() - 1) as f32 * MENU_STEP + 51.0;
        controls.insert(
            "0-menu".into(),
            Control {
                pos: Vec2::ZERO,
                size: Vec2::new(menu_w, MENU_H),
                base: 0,
                ani: None,
                stacked: false,
            },
        );
        let skills_w = Grip::STEP + (QUICK - 1) as f32 * MENU_STEP + 51.0;
        controls.insert(
            "0-skills".into(),
            Control {
                pos: Vec2::ZERO,
                size: Vec2::new(skills_w, MENU_H),
                base: 0,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            "0-items".into(),
            Control {
                pos: Vec2::ZERO,
                size: bar::SIZE,
                base: 0,
                ani: None,
                stacked: false,
            },
        );
        // The chat's windows, bottom-left anchored (Base 8), placed in GUI.ini's 1024 × 768.
        let bar = Vec2::new(CHAT_X, 768.0 - kit::ORB_SHOWN.y - CHAT_ORB_GAP - CHAT_BAR.y);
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
        // The team window's buttons in a row under the faces, the leader's options hanging from
        // theirs.
        place(
            "0-141",
            Vec2::new(380.0, 0.0),
            Some(Vec2::new(290.0, 104.0)),
        );
        for (i, key) in ["141-1640", "141-1641", "141-1648", "141-1649"]
            .iter()
            .enumerate()
        {
            place(
                key,
                Vec2::new(15.0 + 66.0 * i as f32, 68.0),
                Some(arena::SMALL),
            );
        }
        for i in 0..5 {
            let at = Vec2::new(17.0 + 49.0 * i as f32, 15.0);
            place(&format!("141-{}", 1643 + i), at, None);
        }
        place("141-1642", Vec2::new(265.0, 9.0), Some(Vec2::splat(16.0)));
        place("0-268", Vec2::new(527.0, 92.0), None);
        for i in 0..3 {
            let at = Vec2::new(0.0, 24.0 * i as f32);
            place(&format!("268-{}", 1650 + i), at, Some(TEAM_RULE));
        }
        place("0-145", bar, Some(CHAT_BAR));
        place("145-1094", Vec2::new(1.0, 1.0), None);
        place("0-357", Vec2::new(0.0, bar.y - slider - 2.0), None);
        place("145-1096", Vec2::new(CHAT_BAR.x - 22.0, 3.0), None);
        place(
            "0-174",
            bar + Vec2::new(2.0, 1.0 - CHANNELS.len() as f32 * CHANNEL_STEP),
            None,
        );
        for (i, (_, key)) in CHANNELS.iter().enumerate() {
            place(
                key,
                Vec2::new(0.0, (CHANNELS.len() - 1 - i) as f32 * CHANNEL_STEP),
                None,
            );
        }
        // The emote panel's three windows, moved together so their bottom right is over the
        // bar's: tabs (`367`) at 574, 520, the panel 30 px under them, 152 px tall.
        let shift = bar + Vec2::new(CHAT_BAR.x - 4.0, -4.0)
            - Vec2::new(574.0 + EMOTION_W, 550.0 + EMOTION_H);
        for key in ["0-367", "0-274"] {
            controls.entry(key.into()).and_modify(|c| c.pos += shift);
        }
        for (key, y) in [("451-3039", 77.0), ("451-3040", 315.0)] {
            controls.entry(key.into()).and_modify(|c| c.pos.y = y);
        }
        // The pager centred on the widened emotion panel, as it is on the window.
        for key in ["274-1721", "274-1722"] {
            controls
                .entry(key.into())
                .and_modify(|c| c.pos.x += ((EMOTION_W - 226.0) / 2.0).floor());
        }
        if let Some(panel) = controls.get_mut("0-451") {
            panel.size.y = ATTR_H;
        }
        if let Some(arena) = controls.get_mut("0-402") {
            arena.size = arena::SIZE;
        }
        if let Some(page) = controls.get("0-135").map(|c| c.pos) {
            controls.entry("0-428".into()).and_modify(|c| c.pos = page);
        }
        controls
            .entry("428-1681".into())
            .and_modify(|c| c.pos = Vec2::new(9.0, 16.0));
        if let Some(bag) = controls.get_mut("0-153") {
            let grid = Vec2::new(COLUMNS as f32, ROWS_BAG as f32) * GRID;
            let size = Vec2::new(2.0 * GRID_AT.x + grid.x, GRID_AT.y + grid.y + BAG_FOOT);
            bag.pos.x += bag.size.x - size.x;
            bag.size = size;
        }
        // Weapon proficiency (`131-1505`) is unused; pull the subclass tab up into its slot.
        if let Some(pos) = controls.get("131-1505").map(|c| c.pos) {
            controls
                .entry("131-3009".into())
                .and_modify(|sub| sub.pos = pos);
        }
        // Precedence (lowest to highest): chat.ANI, Control1.Ani, Control.Ani, Magic.Ani.
        let chat_ani = vfs.read("ani/chat.ANI");
        let control1_ani = vfs.read("ani/Control1.Ani");
        let control_ani = read("ani/Control.Ani")?;
        let magic_ani = read("ani/Magic.Ani")?;
        let mut pic_files: Vec<&[u8]> = Vec::with_capacity(4);
        if let Some(d) = &chat_ani {
            pic_files.push(d);
        }
        if let Some(d) = &control1_ani {
            pic_files.push(d);
        }
        pic_files.push(&control_ani);
        pic_files.push(&magic_ani);
        let pictures = tq::map::AniTable::parse_many(&pic_files);
        drop((chat_ani, control1_ani, control_ani, magic_ani));
        let ring = vfs
            .read("art/orb_frame.png")
            .and_then(|d| image::load_from_memory(&d).ok())
            .context("no art/orb_frame.png in the pack (pack files)")?
            .to_rgba8();
        let orbs = Orbs::new(&tq::tex::Rgba {
            width: ring.width(),
            height: ring.height(),
            pixels: ring.into_raw(),
        });
        let slot_fx = vfs
            .read("ani/effect.ani")
            .map(|d| tq::map::ani(&d))
            .unwrap_or_default();
        let hero_icon = vfs
            .read("ani/MiniMap.Ani")
            .and_then(|d| tq::map::ani(&d).remove("hero"))
            .and_then(|mut f| f.drain(..).next());
        let mut common = vfs
            .read("ani/common.ani")
            .map(|d| tq::map::ani(&d))
            .unwrap_or_default();
        let dialog_bubble = common.remove("dialog").unwrap_or_default();
        let arrow_icon = common
            .remove("noarrow")
            .and_then(|frames| frames.into_iter().next());
        let card_pictures = vfs
            .read("ani/effect.ani")
            .map(|d| tq::map::ani(&d))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(key, frames)| Some((key, frames.into_iter().next()?)))
            .collect();
        let emotion_ani = vfs
            .read("ani/emotionico.ani")
            .map(|d| tq::map::ani(&d))
            .unwrap_or_default();
        let emotions = (0..)
            .map_while(|i| emotion_ani.get(&format!("icon{i}")).cloned())
            .collect();
        Ok(Self {
            magics: crate::skill::load(vfs)?,
            prefs: Default::default(),
            quick: [None; QUICK],
            quick_file: None,
            chooser: None,
            held: None,
            bar: bar::Bar::default(),
            controls,
            pictures,
            icons: tq::map::AniTable::parse(&read("ani/ItemMinIcon.Ani")?),
            slot_fx,
            hero_icon,
            steed_mark: None,
            dialog_bubble,
            arrow_icon,
            cards: Vec::new(),
            card_pictures,
            lucky_finish: None,
            emotions,
            silver: 0,
            inv: Inventory::default(),
            item_meshes: HashMap::new(),
            glows: HashSet::new(),
            clock: 0.0,
            refused: None,
            icon_crops: HashMap::new(),
            grid_at: Vec2::ZERO,
            worn_pos: [[0, 0]; net::WORN_SLOTS],
            alt_pos: [[0, 0]; net::WORN_SLOTS],
            font: Font::text(vfs)?,
            title: Font::title(vfs)?,
            pill: Pill::new(vfs)?,
            tree: None,
            tree_sky: data::MapId::by_key("star_land")
                .and_then(|map| World::load(vfs, map).ok())
                .and_then(|w| Some((w.tile_px, w.backs.into_iter().next()?))),
            tree_acts: Vec::new(),
            held_tree: Default::default(),
            class: String::new(),
            tree_profession: 0,
            tree_known: Vec::new(),
            tree_search: TextInput::new(24),
            orbs,
            menu_grip: Grip::new(),
            screen: Vec2::new(1024.0, 768.0),
            mouse: Vec2::ZERO,
            scale: 1.0,
            minimap_open: true,
            minimap_zoom: 0,
            minimap_view: MapView::default(),
            big_map: false,
            big_map_view: MapView::default(),
            path: path::PathUi::default(),
            bag: false,
            sheet: None,
            attributes_open: true,
            offsets: HashMap::new(),
            placed: BTreeMap::new(),
            placed_file: None,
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
            chat_sent: Vec::new(),
            chat_back: 0,
            whispered: Vec::new(),
            chat_focus: ChatFocus::None,
            chat_messages: Vec::new(),
            chat_cache: None,
            chat_bubble: None,
            said: Vec::new(),
            chat_scroll: 0,
            chat_log_rect: None,
            chat_slider: CHAT_SLIDER_START,
            slider_grab: 0.0,
            action_panel: None,
            pk_open: false,
            pk_mode: None,
            pk_flash: None,
            exit: false,
            trade: None,
            trade_acts: Vec::new(),
            broadcast: Default::default(),
            broadcast_acts: Vec::new(),
            picking_trader: false,
            picking_view: false,
            picking_team: None,
            view_equip: None,
            team_acts: Vec::new(),
            team_open: false,
            team_self: 0,
            team_states: Vec::new(),
            team: Vec::new(),
            team_selected: None,
            team_settings: false,
            team_rules: net::TeamRules::default(),
            team_requests: Vec::new(),
            marry_request: None,
            trade_request: None,
            losing: None,
            marry_acts: Vec::new(),
            pm: pm::PmUi::new(),
            me: String::new(),
            me_body: 3,
            me_face: 0,
            npc_dialog: None,
            npc_replies: Vec::new(),
            bank: None,
            booth: None,
            face: None,
            face_pick: None,
            bless: None,
            bless_ask: None,
            nobility: Default::default(),
            gifts: Default::default(),
            arena: Default::default(),
            bank_acts: vec![],
            booth_acts: vec![],
            booth_ask: None,
            booth_go: None,
            shop: None,
            shop_bag: false,
            shop_acts: Vec::new(),
            calls: None,
            layers: Vec::new(),
            stack: Vec::new(),
            drawing: None,
            under: None,
            wearer: (Profession(0), 0, 0),
            sounds: Vec::new(),
            item_acts: Vec::new(),
            subclass: false,
            quest: false,
            profession: 0,
            subclass_ask: None,
            subclass_acts: Vec::new(),
            subclasses: Default::default(),
            level: 0,
            dead: false,
        })
    }

    /// A window's or control's corner on screen.
    fn at(&self, key: &str) -> Option<Vec2> {
        let (window, id) = key.split_once('-')?;
        let c = self.controls.get(key)?;
        if let Some(i) = MENU.iter().position(|(k, _)| *k == key) {
            return Some(self.at("0-menu")? + Vec2::new(Grip::STEP + i as f32 * MENU_STEP, 0.0));
        }
        if let Some(group) = ROWS.iter().find(|g| key.strip_prefix("0-") == Some(**g)) {
            return Some(
                self.row_home(group) + self.offsets.get(group).copied().unwrap_or_default(),
            );
        }
        if key == "0-items" {
            return Some(self.bar_at());
        }
        if window != "0" {
            return Some(self.at(&format!("0-{window}"))? + c.pos);
        }
        let extra = self.screen - Vec2::new(1024.0, 768.0);
        // The bar's left end is cut for small screens, so it sits bottom left, not centred.
        let x = match c.base {
            // Centred, but never past the left edge when the screen is narrower than 1024.
            2 | 5 => (extra.x / 2.0).floor().max(-c.pos.x),
            3 | 6 | 9 => extra.x,
            _ => 0.0,
        };
        let y = match c.base {
            5 => (extra.y / 2.0).floor(),
            7..=9 => extra.y,
            _ => 0.0,
        };
        Some(
            c.pos
                + Vec2::new(x, y)
                + self.group(id).map_or(Vec2::ZERO, |g| {
                    self.offsets.get(g).copied().unwrap_or_default()
                }),
        )
    }

    /// The first time a window opens, it comes down to `WINDOW_TOP`; dragged, it stays put.
    fn open_lower(&mut self, group: &'static str) {
        if self.offsets.contains_key(group) {
            return;
        }
        let key = format!("0-{group}");
        let Some(at) = self.at(&key) else { return };
        let room = self.screen.y - kit::ORB_SHOWN.y - at.y - self.size(&key).y;
        let drop = (WINDOW_TOP - at.y).min(room).max(0.0);
        self.offsets.insert(group, Vec2::new(0.0, drop.floor()));
    }

    fn group(&self, window: &str) -> Option<&'static str> {
        GROUPS
            .iter()
            .find(|(_, members)| members.contains(&window))
            .map(|(g, _)| *g)
    }

    fn size(&self, key: &str) -> Vec2 {
        self.controls.get(key).map_or(Vec2::ZERO, |c| c.size)
    }

    pub(crate) fn picture(&self, section: &str, frame: usize) -> Option<&str> {
        self.pictures
            .get(section, frame)
            .or_else(|| self.pictures.first(section))
    }

    /// Worn items have an icon per body: 3 in front for this one; steeds use `item300000<coat>`.
    fn icon(&self, id: u32) -> Option<&str> {
        if rules::gear::is_steed(id) {
            return self
                .icons
                .first(&format!("item{}", 30_000_000 + rules::gear::steed_coat(id)))
                .or_else(|| self.icons.first("item300000"))
                .or_else(|| self.icons.first("itemdefault"));
        }
        self.icons
            .first(&format!("item{id}"))
            .or_else(|| self.icons.first(&format!("item{}", 3_000_000 + id)))
            .or_else(|| self.icons.first("itemdefault"))
    }

    /// Draws a picture; nothing while it loads.
    pub(crate) fn pic(&self, gfx: &mut Gfx, f: &mut Frame, path: &str, at: Vec2) {
        if let Some(size) = gfx.texture_size(path) {
            f.sprite(path, at, size);
        }
    }

    pub(crate) fn icon_at(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        id: u32,
        at: Vec2,
        box_size: Vec2,
        size: f32,
    ) {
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
    fn control_as(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        key: &str,
        section: Option<&str>,
        on: bool,
    ) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        if self.controls.get(key).is_some_and(|c| c.stacked) {
            let frames = section
                .and_then(|a| self.pictures.frames_vec(a))
                .unwrap_or_default();
            let mut y = 0.0;
            for path in frames {
                self.pic(gfx, f, &path, at + Vec2::new(0.0, y));
                y += gfx.texture_size(&path).map_or(0.0, |s| s.y);
            }
        } else if let Some(path) = section
            .and_then(|a| self.picture(a, on as usize))
            .map(str::to_owned)
        {
            self.pic(gfx, f, &path, at);
        }
        self.hot
            .push((key.to_string(), at, size, !key.starts_with("0-")));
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
        let min = CHANNELS
            .iter()
            .map(|(c, _)| self.pill.width(c.label()))
            .fold(self.size(key).x, f32::max);
        let size = self
            .pill
            .draw(gfx, f, at, min, label, Look::held(down), dpi);
        self.hot.push((key.to_string(), at, size, true));
    }

    fn text(&self, gfx: &mut Gfx, f: &mut Frame, key: &str, s: &str, dpi: f32) {
        if let Some(at) = self.at(key) {
            self.font.draw(gfx, f, s, at, PX, WHITE, dpi);
        }
    }

    pub fn worn_items(&self) -> impl Iterator<Item = &'static Item> + use<> {
        self.inv.worn_items()
    }

    /// A profession by its `classes.toml` key or name ("InternTrojan" works too).
    #[cfg(test)]
    pub fn profession(&self, name: &str) -> Option<Profession> {
        data::get().profession_named(name).map(|p| Profession(p.id))
    }

    pub(crate) fn profession_name(&self, profession: Profession) -> &'static str {
        data::get()
            .profession(profession.0)
            .map_or("", |p| p.name.as_str())
    }

    /// Where an equipment page stands its figure, when one is open, and whether it is the
    /// alternate set's.
    pub fn figure(&self) -> Option<(Vec2, bool)> {
        let alt = match self.sheet? {
            Page::Equipment => false,
            Page::Alternate => true,
            _ => return None,
        };
        Some((self.at(gear_page(alt))? + FIGURE, alt))
    }

    fn spot_offered(&self, spot: Spot) -> bool {
        matches!(spot, Spot::Bag(i) if self.offered(i))
    }

    pub(crate) fn restore_gear_pos(&mut self, worn: &[[u8; 2]], alt: &[[u8; 2]]) {
        self.worn_pos = [[0, 0]; net::WORN_SLOTS];
        self.alt_pos = [[0, 0]; net::WORN_SLOTS];
        for (dst, src) in self.worn_pos.iter_mut().zip(worn) {
            *dst = *src;
        }
        for (dst, src) in self.alt_pos.iter_mut().zip(alt) {
            *dst = *src;
        }
    }

    fn sync_gear_pos(
        &mut self,
        before_worn: [Option<u32>; net::WORN_SLOTS],
        before_alt: [Option<u32>; net::WORN_SLOTS],
    ) {
        for gear in Gear::ALL {
            let i = gear as usize;
            let new_worn = self.inv.worn[i].map(|s| s.id);
            if new_worn != before_worn[i] {
                self.worn_pos[i] = new_worn
                    .map(|id| rules::gear::default_gear_pos(gear, id))
                    .unwrap_or([0, 0]);
            }
            let new_alt = self.inv.alt[i].map(|s| s.id);
            if new_alt != before_alt[i] {
                self.alt_pos[i] = new_alt
                    .map(|id| rules::gear::default_gear_pos(gear, id))
                    .unwrap_or([0, 0]);
            }
        }
    }

    /// Moves a thing between bag and body, and asks the server to.
    fn swap(&mut self, hero: &Hero, from: Spot, to: Spot) -> bool {
        if self.spot_offered(from) || self.spot_offered(to) {
            return false;
        }
        let before_worn = self.inv.worn.map(|s| s.map(|s| s.id));
        let before_alt = self.inv.alt.map(|s| s.map(|s| s.id));
        let swapped = self
            .inv
            .swap(hero.profession, hero.level, hero.body, from, to);
        if swapped {
            self.sync_gear_pos(before_worn, before_alt);
            match (from, to) {
                (_, Spot::Worn(_) | Spot::Alt(_)) => self.sounds.push("sound/Equip.wav"),
                (Spot::Worn(_) | Spot::Alt(_), _) => self.sounds.push("sound/Unequip.wav"),
                _ => {}
            }
            self.item_acts.push(ItemAct::Swap { from, to });
        }
        swapped
    }

    pub fn available_arrows(&self, hero: &Hero) -> Option<Stack> {
        self.inv.available_arrows(hero.profession, hero.level)
    }

    pub fn ready_arrows(&mut self, hero: &Hero) -> Option<Stack> {
        self.inv.ready_arrows(hero.profession, hero.level)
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
        active_xp: Option<rules::status::ActiveXp>,
        xp_skills: &[u32],
        cards: Option<Vec<cards::Card>>,
        effects: &mut crate::effect::EffectDb,
        models: (&Vfs, &RoleDb),
        figure: impl FnOnce(&mut Gfx, &mut Frame, &mut crate::effect::EffectDb, Vec2, bool),
        view_figure: impl FnOnce(&mut Gfx, &mut Frame, &mut crate::effect::EffectDb, Vec2),
    ) {
        self.wearer = (hero.profession, hero.level, hero.body);
        if self.screen != screen {
            self.screen = screen;
            self.fit_screen();
        }
        self.scale = dpi;
        self.clock = now;
        gfx.set_clock(now);
        self.pill.under = self
            .control_at(self.mouse)
            .map(|&(_, at, size, _)| (at, size));
        self.under = self.layer_at(self.mouse);
        self.layers.clear();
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
        self.profession = hero.profession.0;
        self.know_hero(hero.level, hero.dead(), &hero.subclasses);

        self.layer(gfx, f, "chat", None, |ui, gfx, f| {
            ui.chat(gfx, f, dpi, now);
        });
        if let Some(at) = self.at("0-menu") {
            self.menu_grip.draw(gfx, f, at);
            self.hot
                .push(("0-menu".into(), at, Vec2::new(Grip::STEP, MENU_H), false));
        }
        let sheet = self.sheet.is_some();
        for (key, art) in MENU {
            let mut held = self.down.as_deref() == Some(key);
            let mut art = art;
            match key {
                "130-1503" => held |= sheet,
                "130-1007" => held |= self.bag,
                "403-2542" => held |= self.arena.open.is_some(),
                "130-1009" => held |= self.quest,
                "130-1024" => held |= self.pm.list_open,
                "130-1006" => {
                    held |= self.pk_flashing(hero.pk_mode, now);
                    art = PK_MODES
                        .iter()
                        .find(|(m, _)| *m == hero.pk_mode)
                        .map_or(art, |(_, art)| art);
                }
                _ => {}
            }
            let Some(at) = self.at(key) else { continue };
            self.menu_button(gfx, f, art, at, held, dpi);
            self.hot.push((key.into(), at, self.size(key), true));
        }
        if self.pk_open
            && let Some(button) = self.at("130-1006")
        {
            let right = button.x + PK_BUTTON.x - 1.0;
            for (i, (_, art)) in PK_MODES.iter().enumerate() {
                let key = format!("191-{i}");
                let at = Vec2::new(
                    right - (PK_MODES.len() - i) as f32 * PK_BUTTON.x,
                    button.y - PK_GAP - PK_BUTTON.y,
                );
                let held = self.down.as_deref() == Some(key.as_str());
                self.menu_button(gfx, f, art, at, held, dpi);
                self.hot.push((key, at, PK_BUTTON, true));
            }
        }
        self.orbs.danger(gfx, f, self.screen, now);
        self.layer(gfx, f, "skills", None, |ui, gfx, f| {
            ui.skill_row(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "items", None, |ui, gfx, f| {
            ui.item_bar(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "view button", None, |ui, gfx, f| {
            ui.view_button(gfx, f);
        });
        self.layer(gfx, f, "xp", None, |ui, gfx, f| {
            ui.xp_hud(gfx, f, hero, active_xp, xp_skills, dpi, now);
        });
        // Over the rows.
        self.orbs.update(
            hero.hp as f32 / stats.max_hp.max(1) as f32,
            hero.mp as f32 / stats.max_mp.max(1) as f32,
            now,
        );
        let cut = kit::ORB_CUT * kit::ORB_SIDE;
        let y = self.screen.y - cut.y;
        let (left, right) = (
            Vec2::new(-cut.x, y),
            Vec2::new(self.screen.x - kit::ORB_SIDE + cut.x, y),
        );
        self.orbs.draw(gfx, f, left, false, now);
        self.orbs.draw(gfx, f, right, true, now);
        let shown = kit::ORB_SHOWN;
        self.hot.push((
            "0-orb".into(),
            Vec2::new(0.0, self.screen.y - shown.y),
            shown,
            false,
        ));
        self.hot
            .push(("0-orb".into(), self.screen - shown, shown, false));
        self.layer(gfx, f, "minimap", None, |ui, gfx, f| {
            ui.minimap(gfx, f, hero.run, world, hero.pos, &hero.trail(world), dpi);
        });
        let mut cards = cards;
        self.layer(gfx, f, "cards", None, |ui, gfx, f| {
            if let Some(mut cards) = cards.take() {
                if ui.gifts.free(hero.level) {
                    cards.push(cards::Card {
                        face: cards::Face::Free,
                        name: data::text(if hero.body <= 2 {
                            "card_free_kiss"
                        } else {
                            "card_free_flower"
                        })
                        .into(),
                        left: None,
                    });
                }
                let has_luck = cards
                    .iter()
                    .any(|c| c.face == cards::Face::Lucky && c.left.is_some());
                let lucky = ui.show_cards(gfx, f, cards, hero.body <= 2, now);
                let animate = if has_luck {
                    ui.lucky_finish = effects
                        .period(models.0, "Lucky")
                        .map(|p| now + p - (now % p));
                    true
                } else if ui.lucky_finish.is_some_and(|end| now < end) {
                    true
                } else {
                    ui.lucky_finish = None;
                    false
                };
                if animate {
                    effects.draw_screen(models.0, gfx, f, "Lucky", lucky, 1.0, now, true);
                } else {
                    effects.draw_screen_still(models.0, gfx, f, "Lucky", lucky, 1.0);
                }
            }
        });
        let windows = self.layers.len();
        if self.sheet.is_some() {
            self.open_lower("131");
        }
        if self.shop.is_some() {
            self.open_lower("152");
        }
        if self.bag {
            self.open_lower("153");
        }
        if self.view_equip.is_some() {
            self.open_lower("258");
        }

        if self.bag
            || self.bank.is_some()
            || self.shop.is_some()
            || self.view_equip.is_some()
            || matches!(self.sheet, Some(Page::Equipment | Page::Alternate))
        {
            self.load_meshes(gfx, models);
        }
        let sheet_at = self.at("0-131");
        let mut figure = Some(figure);
        self.layer(gfx, f, "0-131", sheet_at, |ui, gfx, f| {
            ui.draw_sheet(gfx, f, hero, &stats, dpi);
            if let Some((feet, alt)) = ui.figure()
                && let Some(figure) = figure.take()
            {
                figure(gfx, f, effects, feet, alt);
            }
        });
        let view_at = self.at("0-258");
        let mut view_figure = Some(view_figure);
        self.layer(gfx, f, "0-258", view_at, |ui, gfx, f| {
            ui.view_window(gfx, f, dpi);
            if let Some(feet) = ui.view_figure()
                && let Some(view_figure) = view_figure.take()
            {
                view_figure(gfx, f, effects, feet);
            }
        });

        if self.bag {
            let bag_at = self.at("0-153");
            self.layer(gfx, f, "0-153", bag_at, |ui, gfx, f| {
                ui.bag_window(gfx, f, hero, dpi);
            });
        }

        let team_at = self.at("0-141");
        self.layer(gfx, f, "0-141", team_at, |ui, gfx, f| {
            ui.team_window(gfx, f, dpi);
        });
        let trade_at = self.at("0-137");
        self.layer(gfx, f, "0-137", trade_at, |ui, gfx, f| {
            ui.trade_window(gfx, f, hero, dpi, now);
        });
        let shop_at = self.at("0-152");
        self.layer(gfx, f, "0-152", shop_at, |ui, gfx, f| {
            ui.shop_window(gfx, f, dpi);
        });
        let bank_at = self.at("0-bank");
        self.layer(gfx, f, "0-bank", bank_at, |ui, gfx, f| {
            ui.bank_window(gfx, f, dpi, now);
        });
        let booth_at = self.at("0-booth");
        self.layer(gfx, f, "0-booth", booth_at, |ui, gfx, f| {
            ui.booth_window(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "broadcast banner", None, |ui, gfx, f| {
            ui.broadcast_banner(gfx, f, effects, models.0, dpi, now);
        });
        let broadcast_at = self.at("0-broadcast");
        self.layer(gfx, f, "0-broadcast", broadcast_at, |ui, gfx, f| {
            ui.broadcast_window(gfx, f, dpi, now);
        });
        let face_at = self.at("0-212");
        self.layer(gfx, f, "0-212", face_at, |ui, gfx, f| {
            ui.face_window(gfx, f, dpi);
        });
        let bless_at = self.at("0-426");
        self.layer(gfx, f, "0-426", bless_at, |ui, gfx, f| {
            ui.bless_window(gfx, f, effects, models.0, dpi, now);
        });
        let noble_at = self.at("0-noble");
        self.layer(gfx, f, "0-noble", noble_at, |ui, gfx, f| {
            ui.noble_window(gfx, f, hero.body <= 2, dpi, now);
        });
        let gift_at = self.at("0-gift");
        self.layer(gfx, f, "0-gift", gift_at, |ui, gfx, f| {
            ui.gift_window(gfx, f, hero.body <= 2, dpi);
        });
        let arena_at = self.at("0-402");
        self.layer(gfx, f, "0-402", arena_at, |ui, gfx, f| {
            ui.arena_window(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "arena ranking", None, |ui, gfx, f| {
            ui.arena_ranking(gfx, f, dpi);
        });
        self.layer(gfx, f, "arena score", None, |ui, gfx, f| {
            ui.arena_score(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "arena call", None, |ui, gfx, f| {
            ui.arena_call(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "arena result", None, |ui, gfx, f| {
            ui.arena_result(gfx, f, dpi);
        });
        self.layer(gfx, f, "npc", None, |ui, gfx, f| {
            ui.npc_dialog_window(gfx, f, dpi, now);
        });
        let sub_at = self.at("0-594");
        self.layer(gfx, f, "0-594", sub_at, |ui, gfx, f| {
            ui.subclass_window(gfx, f, dpi);
        });
        let quest_at = self.at("0-quest");
        self.layer(gfx, f, "0-quest", quest_at, |ui, gfx, f| {
            ui.quest_window(gfx, f, hero, dpi);
        });
        self.layer(gfx, f, "tree", None, |ui, gfx, f| {
            ui.tree_window(gfx, f, hero, dpi);
        });
        self.layer(gfx, f, "pm", None, |ui, gfx, f| {
            ui.pm_windows(gfx, f, dpi, now);
        });
        self.layer(gfx, f, "path", None, |ui, gfx, f| {
            ui.path_menu(gfx, f, dpi);
        });
        let heart_at = self.at("0-heart");
        self.layer(gfx, f, "0-heart", heart_at, |ui, gfx, f| {
            ui.heart_window(gfx, f, dpi);
        });
        if self.big_map {
            self.layer(gfx, f, "big map", None, |ui, gfx, f| {
                ui.big_map(gfx, f, world, hero.pos, &hero.trail(world), dpi);
            });
        }

        self.layer(gfx, f, "booth start", None, |ui, gfx, f| {
            ui.booth_start_window(gfx, f, dpi);
        });
        self.stack_windows(f, windows);
        self.layer(gfx, f, "0-454", None, |ui, gfx, f| {
            if ui.exit
                && let Some(at) = ui.at("0-454")
            {
                let size = ui.size("0-454");
                ui.control(gfx, f, "0-454", false);

                let question = data::text("exit_question");
                let px = 17.;
                let x = ((size.x - ui.font.width(question, px)) * 0.5).round();
                let pos = at + Vec2::new(x, 18.);
                ui.font
                    .draw(gfx, f, question, pos + Vec2::ONE, px, BLACK, dpi);
                ui.font
                    .draw(gfx, f, question, pos, px, [1., 0.78, 0.32, 1.], dpi);

                let width = 120.;
                let center = at + Vec2::X * ((size.x - width) * 0.5);
                for (key, label, offset) in [
                    ("454-1669", data::text("exit_game"), Vec2::new(-64., 50.)),
                    ("454-1672", data::text("exit_switch"), Vec2::new(64., 50.)),
                    ("454-settings", data::text("settings"), Vec2::new(-64., 83.)),
                    ("454-1671", data::text("exit_resume"), Vec2::new(64., 83.)),
                ] {
                    let pos = center + offset;
                    let down = ui.down.as_deref() == Some(key);
                    let button = ui
                        .pill
                        .draw(gfx, f, pos, width, label, Look::held(down), dpi);
                    ui.hot.push((key.into(), pos, button, true));
                }
            }
        });
        self.layer(gfx, f, "chooser", None, |ui, gfx, f| {
            ui.chooser(gfx, f, &hero.skills);
        });
        self.layer(gfx, f, "bar chooser", None, |ui, gfx, f| {
            ui.bar_chooser(gfx, f, &hero.skills);
        });
    }

    /// Draws one window. It shows once its pictures are in, so its words never come before its
    /// frame.
    fn layer(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &'static str,
        at: Option<Vec2>,
        draw: impl FnOnce(&mut Self, &mut Gfx, &mut Frame),
    ) {
        let (draws, hot) = (f.cut(), self.hot.len());
        let window = gfx.begin_window(f, name);
        let prev = at.and_then(|p| f.set_snap_origin(p));
        self.drawing = Some(name);
        draw(self, gfx, f);
        self.drawing = None;
        f.restore_snap_origin(prev);
        gfx.end_window(f, window);
        self.layers.push(Layer {
            name,
            draws: draws..f.cut(),
            hot: hot..self.hot.len(),
        });
    }

    /// Puts the layers from `first` on in the order the player opened or last touched them.
    fn stack_windows(&mut self, f: &mut Frame, first: usize) {
        let mut windows = self.layers.split_off(first);
        for w in &windows {
            let open = !w.hot.is_empty();
            let known = self.stack.contains(&w.name);
            if open && !known {
                self.stack.push(w.name);
            } else if !open && known {
                self.stack.retain(|&name| name != w.name);
            }
        }
        let (Some(draws), Some(hot)) = (
            windows.first().map(|w| w.draws.start),
            windows.first().map(|w| w.hot.start),
        ) else {
            return;
        };
        windows.sort_by_key(|w| self.stack.iter().position(|&name| name == w.name));
        f.reorder(draws, windows.iter().map(|w| w.draws.clone()));
        let mut old: Vec<_> = self.hot.drain(hot..).map(Some).collect();
        for w in &mut windows {
            let start = self.hot.len();
            for control in &mut old[w.hot.start - hot..w.hot.end - hot] {
                self.hot.extend(control.take());
            }
            w.hot = start..self.hot.len();
        }
        self.layers.extend(windows);
    }

    fn layer_at(&self, p: Vec2) -> Option<&'static str> {
        let control = self.control_index(p)?;
        let layer = self.layers.iter().find(|l| l.hot.contains(&control))?;
        Some(layer.name)
    }

    /// Whether the PK mode's button is in the dark half of its flash.
    fn pk_flashing(&mut self, mode: net::PkMode, now: f64) -> bool {
        if self.pk_mode != Some(mode) {
            let prev = self.pk_mode.replace(mode);
            self.pk_flash = if mode == net::PkMode::Pk {
                Some((now, PK_FLASH_FREE_MS))
            } else if prev.is_some() {
                Some((now, PK_FLASH_OTHER_MS))
            } else {
                None
            };
        }
        let Some((start, lasts)) = self.pk_flash else {
            return false;
        };
        let elapsed = (now - start).max(0.0);
        if elapsed > lasts {
            self.pk_flash = None;
            return false;
        }
        ((elapsed / PK_FLASH_STEP_MS) as u64) % 2 == 1
    }

    /// A menu button and its word, in the language played in.
    fn menu_button(&self, gfx: &mut Gfx, f: &mut Frame, art: &str, at: Vec2, held: bool, dpi: f32) {
        let path = format!("art/menu_{art}.png");
        if gfx.texture_size(&path).is_none() {
            return;
        }
        let tint = if held { MENU_HELD } else { WHITE };
        f.quad(&path, at, kit::BUTTON, [0.0, 0.0, 1.0, 1.0], tint);
        let word = data::text(&format!("menu_{art}"));
        let px = self.title.fit(word, kit::BUTTON.x - 5.0, MENU_PX);
        let (_, bottom) = self.title.figures(px);
        let x = (kit::BUTTON.x - self.title.width(word, px)) / 2.0;
        let at = f.snap_point(at + Vec2::new(x, 42.0 - bottom));
        for step in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            self.title.draw(gfx, f, word, at + step, px, BLACK, dpi);
        }
        let color = std::array::from_fn(|i| MENU_WORD[i] * tint[i]);
        self.title.draw(gfx, f, word, at, px, color, dpi);
    }

    /// Moves what's being dragged to the mouse: a row (`row_offset`), both rows, or a window.
    fn follow_mouse(&mut self, dt: f32) {
        if let Some((group, grab)) = self.moving
            && self.together
        {
            let mut shift =
                self.mouse - grab - self.offsets.get(group).copied().unwrap_or_default();
            for g in ROWS {
                let (at, size) = (
                    self.at(&format!("0-{g}")).unwrap_or_default(),
                    self.size(&format!("0-{g}")),
                );
                shift = shift.clamp(
                    -at,
                    (self.screen - at - size - Vec2::Y * XP_BAR_HEIGHT).max(-at),
                );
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
            shown = if self.gliding {
                shown + (target - shown) * (1.0 - (-ROW_GLIDE * dt).exp())
            } else {
                target
            };
            if shown.distance(target) < 0.5 {
                (shown, self.gliding) = (target, false);
            }
            self.offsets.insert(group, shown);
        } else if let (Some((_, grab)), Some(w)) = (self.moving, self.pm.moving) {
            if let Some(w) = self.pm.sessions.get_mut(w) {
                w.offset = self.mouse - grab;
            }
        } else if let Some((group, grab)) = self.moving {
            self.put_window(group, self.mouse - grab);
        }
    }

    /// Moves a window to `offset`, or as near as the screen has room.
    fn put_window(&mut self, group: &'static str, offset: Vec2) {
        self.offsets.insert(group, Vec2::ZERO);
        let members = GROUPS
            .iter()
            .find(|(g, _)| *g == group)
            .map_or(&[][..], |(_, m)| *m);
        let (mut lo, mut hi) = (Vec2::MAX, Vec2::MIN);
        for w in members {
            let key = format!("0-{w}");
            if let Some(at) = self.at(&key) {
                lo = lo.min(at);
                hi = hi.max(at + self.size(&key));
            }
        }
        let offset = offset.clamp(-lo, (self.screen - hi).max(-lo));
        self.offsets.insert(group, offset);
    }

    /// After a change of the screen's size: all where the player put it, or as near as it has
    /// room.
    fn fit_screen(&mut self) {
        let moved: Vec<_> = self.offsets.iter().map(|(&g, &o)| (g, o)).collect();
        for (group, offset) in moved {
            let offset = self.placed.get(group).copied().unwrap_or(offset);
            if ROWS.contains(&group) {
                self.offsets.insert(group, self.on_screen(group, offset));
            } else {
                self.put_window(group, offset);
            }
        }
        let skills = self.offsets.get("skills").copied().unwrap_or_default();
        if self.rows_overlap("skills", skills) {
            for group in ROWS {
                self.offsets.remove(group);
            }
        }
    }

    /// Puts things where `file` says the player left them, and keeps it up to date.
    pub fn keep_places_in(&mut self, file: PathBuf) {
        for line in std::fs::read_to_string(&file).unwrap_or_default().lines() {
            let mut words = line.split_whitespace();
            let group = words.next();
            let mut number = || words.next()?.parse().ok().filter(|n: &f32| n.is_finite());
            if let Some((group, _)) = GROUPS.iter().find(|(g, _)| Some(*g) == group)
                && let (Some(x), Some(y)) = (number(), number())
            {
                self.placed.insert(group, Vec2::new(x, y));
            }
        }
        self.offsets.extend(&self.placed);
        self.placed_file = Some(file);
        // The first frame, which knows the screen's size, fits them to it.
        self.screen = Vec2::ZERO;
    }

    fn place(&mut self, groups: &[&'static str]) {
        for &group in groups {
            if let Some(&offset) = self.offsets.get(group) {
                self.placed.insert(group, offset);
            }
        }
        if let Some(file) = &self.placed_file {
            let line = |(group, at): (&&str, &Vec2)| format!("{group} {} {}\n", at.x, at.y);
            bar::write(file, self.placed.iter().map(line).collect());
        }
    }

    /// Where a row sits undragged: see `ROWS`.
    fn row_home(&self, group: &str) -> Vec2 {
        let lift = if group == "menu" { ROW_STEP } else { 0.0 };
        let width = self.size("0-menu").x;
        // Where a narrow screen leaves the item bar no room by the mana orb, they all move left.
        let last = self.bar_at().x - bar::ROW_GAP - width;
        let x = ((self.screen.x - width) / 2.0).min(last).floor();
        Vec2::new(x, self.screen.y - ROWS_BOTTOM - MENU_H - lift)
    }

    fn row_pair(&self, group: &str, offset: Vec2) -> (Vec2, Vec2, Vec2, Vec2) {
        let other = if group == "menu" { "skills" } else { "menu" };
        let at = self.row_home(group) + offset;
        let size = self.size(&format!("0-{group}"));
        let lo = self.row_home(other) + self.offsets.get(other).copied().unwrap_or_default() + 1.0;
        let hi = lo + self.size(&format!("0-{other}")) - 2.0;
        (at, size, lo, hi)
    }

    /// Whether a row at `offset` would overlap the other, the brass edge they share aside.
    fn rows_overlap(&self, group: &str, offset: Vec2) -> bool {
        let (at, size, lo, hi) = self.row_pair(group, offset);
        at.x < hi.x && lo.x < at.x + size.x && at.y < hi.y && lo.y < at.y + size.y
    }

    /// A row at `offset`, kept on the screen.
    fn on_screen(&self, group: &str, offset: Vec2) -> Vec2 {
        let (home, size) = (self.row_home(group), self.size(&format!("0-{group}")));
        offset.clamp(
            -home,
            (self.screen - home - size - Vec2::Y * XP_BAR_HEIGHT).max(-home),
        )
    }

    /// Where a row (`group`, one of `ROWS`) at `offset` docks, if it's that near: over or under
    /// the other with their grips lined up, or at the bottom centre, over or under; never
    /// off the screen or on the other.
    fn row_dock(&self, group: &str, offset: Vec2) -> Option<Vec2> {
        let other = if group == "menu" { "skills" } else { "menu" };
        let theirs = self.offsets.get(other).copied().unwrap_or_default();
        // Offsets are from where each starts, the buttons a row over the skills.
        let (up, down) = (Vec2::new(0.0, -ROW_STEP), Vec2::new(0.0, ROW_STEP));
        let (over, under) = if group == "menu" {
            (theirs, theirs + 2.0 * down)
        } else {
            (theirs + 2.0 * up, theirs)
        };
        let bottom = if group == "menu" {
            [Vec2::ZERO, down]
        } else {
            [Vec2::ZERO, up]
        };
        [over, under, bottom[0], bottom[1]]
            .into_iter()
            .filter(|dock| {
                self.on_screen(group, *dock) == *dock && !self.rows_overlap(group, *dock)
            })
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
        let (at, size, lo, hi) = self.row_pair(group, offset);
        let was = self.row_home(group) + from;
        // Left, right, over, under; and which of them `from` is clear on.
        let pushes = [
            (
                Vec2::new(lo.x - (at.x + size.x), 0.0),
                was.x + size.x <= lo.x,
            ),
            (Vec2::new(hi.x - at.x, 0.0), was.x >= hi.x),
            (
                Vec2::new(0.0, lo.y - (at.y + size.y)),
                was.y + size.y <= lo.y,
            ),
            (Vec2::new(0.0, hi.y - at.y), was.y >= hi.y),
        ];
        let outs: Vec<(Vec2, bool)> = pushes
            .into_iter()
            .map(|(push, side)| (self.on_screen(group, offset + push), side))
            .filter(|(out, _)| !self.rows_overlap(group, *out))
            .collect();
        outs.iter()
            .find(|(_, side)| *side)
            .or_else(|| {
                outs.iter()
                    .min_by(|a, b| a.0.distance(offset).total_cmp(&b.0.distance(offset)))
            })
            .map_or(from, |(out, _)| *out)
    }

    /// A row let go near where it docks springs in, critically damped: no overshoot.
    fn settle_row(&mut self, dt: f32) {
        let Some((group, dock, mut speed)) = self.settle else {
            return;
        };
        let mut offset = self.offsets.get(group).copied().unwrap_or_default();
        speed += ((dock - offset) * 900.0 - speed * 60.0) * dt;
        offset += speed * dt;
        self.settle = Some((group, dock, speed));
        if dock.distance(offset) < 0.25 && speed.length() < 5.0 {
            offset = dock;
            self.settle = None;
        }
        self.offsets.insert(group, offset);
        if self.settle.is_none() {
            self.place(&ROWS);
        }
    }

    /// The spells slot `chooser` can take: see `CHOOSER_COLUMNS`.
    fn chooser(&mut self, gfx: &mut Gfx, f: &mut Frame, skills: &[Skill]) {
        let (Some(k), Some(row)) = (self.chooser, self.at("0-skills")) else {
            return;
        };
        let mut listed = self.tab_skills(skills, Tab::KungFu);
        listed.extend(self.tab_skills(skills, Tab::Magic));
        // A hero with no spell yet learns one there.
        if listed.is_empty() {
            self.chooser = None;
            if self.tree.is_none() {
                self.toggle_tree();
            }
            return;
        }
        let slot = row + Vec2::new(Grip::STEP + k as f32 * MENU_STEP, 0.0);
        let size = kit::BUTTON;
        let cells = self.popup(gfx, f, (slot, size), listed.len());
        for (skill, at) in listed.iter().zip(cells) {
            let size = Vec2::splat(SKILL_ICON);
            self.spell_art(gfx, f, skill.id, at, size, SPELL_ICON);
            if self.quick[k] == Some(skill.id) {
                kit::outline(gfx, f, at, size, kit::BRASS);
            }
            self.hot
                .push((format!("choose {}", skill.id), at, size, true));
        }
    }

    /// A chooser's box over a slot (its corner and size), or under it near the screen's top:
    /// where its `count` cells go.
    fn popup(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        (slot, slot_size): (Vec2, Vec2),
        count: usize,
    ) -> Vec<Vec2> {
        let cols = count.min(CHOOSER_COLUMNS);
        let rows = count.div_ceil(cols);
        let cell = SKILL_ICON;
        let size = Vec2::new(cols as f32, rows as f32) * cell + 2.0 * CHOOSER_PAD;
        let x = (slot.x + (slot_size.x - size.x) / 2.0)
            .floor()
            .clamp(0.0, (self.screen.x - size.x).max(0.0));
        let up = slot.y >= size.y;
        let at = Vec2::new(
            x,
            if up {
                slot.y - size.y + 1.0
            } else {
                slot.y + slot_size.y - 1.0
            },
        );
        kit::fill(gfx, f, at, size, kit::WELL);
        kit::outline(gfx, f, at, size, kit::BRASS_DARK);
        self.hot.push(("chooser".into(), at, size, false));
        (0..count)
            .map(|i| {
                let line = if up { rows - 1 - i / cols } else { i / cols };
                at + CHOOSER_PAD + cell * Vec2::new((i % cols) as f32, line as f32)
            })
            .collect()
    }

    /// Whether the skill row takes spell `id`: no passive, not those about steeds, which have
    /// the G key and the item bar, nor the Lucky Time card's prayer.
    pub(crate) fn slottable(&self, id: u32) -> bool {
        !matches!(id, crate::skill::RIDING_ID | crate::skill::BLESS)
            && !crate::skill::DISMOUNTING.contains(&id)
            && self.magics.get(&id).is_some_and(|m| !m.passive())
    }

    /// Puts spell `id` in slot `k`, swapping it with the slot it was in.
    fn set_slot(&mut self, k: usize, id: u32) {
        if !self.slottable(id) {
            return;
        }
        match self.quick.iter().position(|s| *s == Some(id)) {
            Some(j) => self.quick.swap(j, k),
            None => self.quick[k] = Some(id),
        }
        self.store_skills();
    }

    /// `CXpCounterDown::ShowBlock` and `CDlgXp` (`0-189`)
    /// floating 50 × 50 XP skill icons when `XPFULL` is active.
    #[allow(clippy::too_many_arguments)]
    fn xp_hud(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        hero: &Hero,
        active_xp: Option<rules::status::ActiveXp>,
        xp_skills: &[u32],
        dpi: f32,
        now: f64,
    ) {
        let ready = hero.xp_ready(now);
        use crate::gfx::XpPhase;
        let (phase, ratio, elapsed) = if ready {
            let left = hero.xp_ready_until - now;
            let window = (hero.xp_ready_until - hero.xp_ready_since).max(1.0);
            (
                XpPhase::Ready,
                (left / window) as f32,
                now - hero.xp_ready_since,
            )
        } else if let Some(xp) = active_xp {
            let left = (xp.until - now) / xp.total_ms.max(1.0);
            (XpPhase::Active, left as f32, now - xp.start)
        } else {
            (XpPhase::Charging, hero.xp_shown, now)
        };
        let time = ((elapsed.max(0.0) / 1000.0) % 3600.0) as f32;
        let lift = match phase {
            XpPhase::Charging => 0.0,
            XpPhase::Ready => 3.0 * (1.0 - (-time * 10.0).exp()),
            XpPhase::Active => 2.0 + (-time * 3.0).exp(),
        } * (ratio * 20.0).clamp(0.0, 1.0);
        let height = XP_BAR_HEIGHT + lift;
        // Tuck the ends under the scrollwork on both orbs.
        let x = (kit::ORB_SHOWN.x - 0.06 * kit::ORB_SIDE).round();
        let at = Vec2::new(x, self.screen.y - height);
        let size = Vec2::new(self.screen.x - 2.0 * x, height);
        let cap = 10.0;
        if size.x > 2.0 * cap {
            let texture = "art/experience.png";
            if gfx.texture_size(texture).is_none() {
                return;
            }
            let u = cap / 107.0;
            let mid = size.x - 2.0 * cap;
            f.quad(
                texture,
                at,
                Vec2::new(cap, size.y),
                [0.0, 0.0, u, 1.0],
                [1.0; 4],
            );
            f.quad(
                texture,
                at + Vec2::X * cap,
                Vec2::new(mid, size.y),
                [u, 0.0, 1.0 - u, 1.0],
                [1.0; 4],
            );
            f.quad(
                texture,
                at + Vec2::X * (size.x - cap),
                Vec2::new(cap, size.y),
                [1.0 - u, 0.0, 1.0, 1.0],
                [1.0; 4],
            );
            if ratio > 0.0 {
                f.xp_liquid(
                    at + Vec2::new(cap, 2.0),
                    Vec2::new(mid, size.y - 4.0),
                    ratio.min(1.0),
                    phase,
                    time,
                );
            }
            self.hot.push(("0-xp".into(), at, size, false));
        }
        // The steed's button and vigor, then the quiver count, by the life orb.
        let mut side_x = kit::ORB_SHOWN.x + bar::ORB_GAP;
        if self.inv.steed().is_some() {
            let panel = Vec2::new(bar::STEED, bar::STEED + VIGOR_H + bar::LINE);
            let pos = Vec2::new(side_x, self.screen.y - ROWS_BOTTOM - panel.y);
            bar::plate(gfx, f, pos, panel);
            let (at, btn) = (pos + bar::LINE, Vec2::splat(bar::STEED - 2.0 * bar::LINE));
            kit::fill(gfx, f, at, btn, kit::WELL);
            self.bar_spell(gfx, f, crate::skill::RIDING_ID, at, btn);
            self.cast_look(
                gfx,
                f,
                crate::skill::RIDING_ID,
                (at, btn),
                COOL_PX,
                dpi,
                now,
            );
            self.bar_key(
                gfx,
                f,
                &self.prefs.cap(crate::settings::Action::Ride),
                at,
                btn.y,
                KEY_CAP,
                KEY_PX,
                dpi,
            );
            let vigor_at = at + Vec2::Y * (btn.y + bar::LINE);
            let vigor = Vec2::new(btn.x, VIGOR_H);
            let (ratio, color) = self::vigor(hero);
            if ratio > 0.0 {
                let fill = Vec2::new(vigor.x * ratio, vigor.y);
                kit::fill(gfx, f, vigor_at, fill, color);
            }
            let edge = if hero.mounted { RIDING } else { kit::BRASS };
            bar::brass(gfx, f, (pos, panel), &[], &[bar::STEED - bar::LINE], edge);
            self.hot
                .push((format!("xp {}", crate::skill::RIDING_ID), at, btn, true));
            self.hot.push((
                "vigor".into(),
                vigor_at - Vec2::Y,
                vigor + Vec2::Y * 3.0,
                false,
            ));
            side_x += panel.x + bar::ORB_GAP;
        }
        if self.inv.worn(Gear::Right).is_some_and(rules::gear::is_bow)
            && let Some(icon) = &self.arrow_icon
            && let Some(tex) = gfx.texture_size(icon)
        {
            let height = bar::STEED;
            let draw = tex * (height / tex.y);
            let pos = Vec2::new(side_x, self.screen.y - ROWS_BOTTOM - draw.y);
            f.quad(icon, pos, draw, [0.0, 0.0, 1.0, 1.0], WHITE);
            let count = self.inv.arrows().map_or(0, |s| s.amount);
            let amount = count.to_string();
            let px = PX;
            let text_w = self.title.width(&amount, px);
            let (_top, bottom) = self.title.figures(px);
            let text_at = Vec2::new(
                pos.x + ((draw.x - text_w) * 0.5).round(),
                pos.y + draw.y - bottom - 2.0,
            );
            for d in [
                Vec2::new(-1.0, 0.0),
                Vec2::new(1.0, 0.0),
                Vec2::new(0.0, -1.0),
                Vec2::new(0.0, 1.0),
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(-1.0, 1.0),
                Vec2::new(1.0, 1.0),
            ] {
                self.title
                    .draw(gfx, f, &amount, text_at + d, px, BLACK, dpi);
            }
            let color = if count > 0 {
                kit::CREAM
            } else {
                [1.0, 0.32, 0.25, 1.0]
            };
            self.title.draw(gfx, f, &amount, text_at, px, color, dpi);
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
        self.spell_art(gfx, f, id, at, size, (0.0, SPELL_CELL));
    }

    /// `CDlgXp` prefers `XpSkillType<id>`, falling back to `MagicSkillType<id>`.
    fn xp_spell_icon(&self, gfx: &mut Gfx, f: &mut Frame, id: u32, at: Vec2, size: Vec2) {
        if let Some(path) = self
            .picture(&Magic::xp_icon(id), 0)
            .or_else(|| self.picture(&Magic::icon(id), 0))
        {
            draw_part(gfx, f, path, at, size, (0.0, SPELL_CELL));
        }
    }

    /// Part of a spell's picture, from `part.0` to `part.1` texels each way, stretched over `size`.
    fn spell_art(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        id: u32,
        at: Vec2,
        size: Vec2,
        part: (f32, f32),
    ) {
        if let Some(path) = self.spell_picture(id) {
            draw_part(gfx, f, path, at, size, part);
        }
    }

    /// Three XP skills have the revive button for a picture; `CDlgXp`'s is their own.
    fn spell_picture(&self, id: u32) -> Option<&str> {
        self.picture(&Magic::icon(id), 0)
            .filter(|path| !path.to_ascii_lowercase().ends_with("relive01.dds"))
            .or_else(|| self.picture(&Magic::xp_icon(id), 0))
    }

    /// Spell `id` has gone off, and can go again at `ready`.
    pub fn cast(&mut self, id: u32, now: f64, ready: f64) {
        self.casts
            .retain(|_, &mut (_, ready)| now < ready + READY_MS);
        self.casts.insert(id, (now, ready));
    }

    /// Syncs a server-driven cooldown overlay without resetting its start time when unchanged.
    pub fn sync_cast(&mut self, id: u32, now: f64, ready: f64) {
        if ready <= now {
            // Ready before its time: it shows so.
            if let Some((_, until)) = self.casts.get_mut(&id) {
                *until = until.min(now);
            }
            return;
        }
        if let Some(&(_, prev)) = self.casts.get(&id)
            && (prev - ready).abs() < 200.0
        {
            return;
        }
        self.casts.insert(id, (now, ready));
    }

    /// A well (its corner and size) after its spell went off, seconds `px` tall: see
    /// `COOL_COUNT_MS`.
    #[allow(clippy::too_many_arguments)]
    fn cast_look(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        id: u32,
        (at, size): (Vec2, Vec2),
        px: f32,
        dpi: f32,
        now: f64,
    ) {
        let Some(&(since, ready)) = self.casts.get(&id) else {
            return;
        };
        let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        if now >= ready {
            let left = 1.0 - ((now - ready) / READY_MS) as f32;
            if left > 0.0 && ready - since >= READY_WAIT_MS {
                let color = [1.0, 0.72, 0.3, 0.6 * left * left];
                let light = corners.map(|p| Vertex {
                    pos: (at + size * p).extend(0.0).into(),
                    uv: [0.5, 0.5],
                    color,
                });
                f.soft("white", Soft::Light, &light);
            }
            return;
        }
        let drained = (size.y * ((now - since) / (ready - since)) as f32).round();
        kit::fill(
            gfx,
            f,
            at + Vec2::new(0.0, drained),
            Vec2::new(size.x, size.y - drained),
            COOL_SHADE,
        );
        if ready - since >= COOL_COUNT_MS {
            let secs = ((ready - now) / 1000.0).ceil().to_string();
            let middle = at + size / 2.0;
            let x = (middle.x - self.title.width(&secs, px) / 2.0).round();
            let at = Vec2::new(x, (middle.y - px * 0.55).round());
            self.title
                .draw(gfx, f, &secs, at + Vec2::ONE, px, BLACK, dpi);
            self.title.draw(gfx, f, &secs, at, px, kit::CREAM, dpi);
        }
    }

    /// A key's cap, `side` px a side.
    #[allow(clippy::too_many_arguments)]
    fn key_cap(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        label: &str,
        at: Vec2,
        side: f32,
        px: f32,
        dpi: f32,
    ) {
        let px = self.title.fit(label, SKILL_WELL.1.x - 2., px);
        let width = side.max(self.title.width(label, px).ceil() + 2.);
        kit::fill(gfx, f, at, Vec2::new(width, side), kit::KEY_CAP);
        kit::outline(gfx, f, at, Vec2::new(width, side), kit::BRASS_DARK);
        let x = at.x + ((width - self.title.width(label, px)) / 2.0).round();
        let at = Vec2::new(x, at.y + KEY_RAISE);
        self.title.draw(gfx, f, label, at, px, kit::BRASS, dpi);
    }

    /// The skill row: see `SKILL_ICON`.
    fn skill_row(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(row) = self.at("0-skills") else {
            return;
        };
        self.menu_grip.draw(gfx, f, row);
        self.hot
            .push(("0-skills".into(), row, Vec2::new(Grip::STEP, MENU_H), false));
        let slot = kit::BUTTON;
        let ready = gfx.texture_size(kit::EMPTY_BUTTON).is_some();
        for k in 0..QUICK {
            let at = row + Vec2::new(Grip::STEP + k as f32 * MENU_STEP, 0.0);
            if ready {
                f.quad(kit::EMPTY_BUTTON, at, slot, [0.0, 0.0, 1.0, 1.0], WHITE);
            }
            if let Some(id) = self.quick[k] {
                let well = (at + SKILL_WELL.0, SKILL_WELL.1);
                self.spell_art(gfx, f, id, well.0, well.1, SPELL_ICON);
                self.cast_look(gfx, f, id, well, COOL_PX, dpi, now);
            }
            let cap = at + SKILL_WELL.0 + Vec2::new(0.0, SKILL_WELL.1.y - KEY_CAP);
            self.key_cap(
                gfx,
                f,
                &self.prefs.cap(crate::settings::Action::Skill(k)),
                cap,
                KEY_CAP,
                KEY_PX,
                dpi,
            );
            let key = format!("quick {k}");
            self.hot.push((key, at, slot, false));
        }
    }

    /// The hero's spells a tab lists, in the order learned.
    fn tab_skills<'a>(&self, skills: &'a [Skill], tab: Tab) -> Vec<&'a Skill> {
        skills
            .iter()
            .filter(|s| {
                self.slottable(s.id) && self.magics.get(&s.id).is_some_and(|m| m.tab == tab)
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn wrapped(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        text: &str,
        at: Vec2,
        size: Vec2,
        color: [f32; 4],
        dpi: f32,
    ) {
        let mut px = PX;
        loop {
            let lines = self.font.wrap(text, size.x, px);
            let step = px + 2.0;
            if step * lines.len() as f32 <= size.y || px <= 9.0 {
                for (i, line) in lines.iter().take((size.y / step) as usize).enumerate() {
                    self.font.draw(
                        gfx,
                        f,
                        line,
                        at + Vec2::Y * (i as f32 * step),
                        px,
                        color,
                        dpi,
                    );
                }
                break;
            }
            px -= 0.5;
        }
    }

    /// Escape closes one thing, the most fleeting first; with nothing open it opens
    /// `CDlgExitGameConfirm`.
    pub fn escape(&mut self) {
        if std::mem::take(&mut self.exit)
            || self.chooser.take().is_some()
            || self.bar.chooser.take().is_some()
            || std::mem::take(&mut self.chat_menu)
            || self.action_panel.take().is_some()
            || self.losing.take().is_some()
            || self.subclass_ask.take().is_some()
            || self.booth_ask.take().is_some()
            || self.cancel_bank_buy()
            || self.cancel_booth_prompt()
            || std::mem::take(&mut self.picking_trader)
            || std::mem::take(&mut self.picking_view)
            || self.picking_team.take().is_some()
            || self.close_broadcast_confirm()
            || self.close_top_window()
            || self.tree.take().is_some()
            || self.nobility.page.take().is_some()
            || self.close_path()
            || self.gifts.picking.take().is_some()
            || self.gifts.close()
            || self.arena.escape()
        {
            return;
        }
        if self.npc_dialog.is_some() {
            self.close_npc_dialog();
            self.npc_replies.push((net::CLOSE_OPTION, String::new()));
        } else if self.trade.is_some() {
            self.close_trade();
            self.trade_acts.push(TradeAct::Cancel);
        } else if self.face_open() {
            self.close_face();
        } else if self.booth_visible() {
            self.dismiss_booth_window();
        } else if self.broadcast_open() {
            self.close_broadcast();
        } else if self.shop_open() {
            self.close_shop();
        } else if self.view_equip.take().is_some() {
            // Closes inspected player's equipment window.
        } else if std::mem::take(&mut self.team_open) {
            self.team_settings = false;
        } else {
            self.exit = !(std::mem::take(&mut self.subclass)
                || std::mem::take(&mut self.quest)
                || std::mem::take(&mut self.pk_open)
                || self.close_top_pm()
                || self.sheet.take().is_some()
                || std::mem::take(&mut self.bag));
        }
    }

    /// Closes the window that lies over the others. A shop's and a bank's bag goes with them.
    fn close_top_window(&mut self) -> bool {
        let trading = self.shop_open() || self.booth_visible() || self.trade.is_some();
        self.stack.clone().into_iter().rev().any(|name| match name {
            "0-131" => self.sheet.take().is_some(),
            "0-153" => !trading && std::mem::take(&mut self.bag),
            "0-258" => self.view_equip.take().is_some(),
            "0-141" => {
                self.team_settings = false;
                std::mem::take(&mut self.team_open)
            }
            "0-noble" => self.nobility.page.take().is_some(),
            "0-594" => std::mem::take(&mut self.subclass),
            "0-quest" => std::mem::take(&mut self.quest),
            "0-402" => self.arena.escape(),
            "tree" => self.tree.take().is_some(),
            "path" => self.close_path(),
            "pm" => self.close_top_pm(),
            _ => false,
        })
    }

    /// Enter answers the open question, or goes to chat when none is open.
    pub fn enter(&mut self) {
        if self.exit {
            return;
        }
        if self.subclass_ask.is_some() {
            self.subclass_click("452-ok");
        } else if self.booth_ask.is_some() {
            self.booth_click("booth-start-ok");
        } else if self.bank_buying() {
            self.bank_click("bank-ok");
        } else if self.booth_prompt_open() {
            self.confirm_booth_prompt();
        } else if let Some(d) = &self.npc_dialog {
            if d.dialog.input.is_some() {
                self.chat_focus = ChatFocus::NpcInput;
            }
        } else {
            self.focus_chat();
        }
    }

    pub fn shortcuts_blocked(&self) -> bool {
        self.exit || self.dragging() || self.chat_focused()
    }

    pub fn toggle_status(&mut self) -> Hit {
        self.sheet = if self.sheet.is_some() {
            None
        } else {
            self.attributes_open = true;
            Some(Page::Role)
        };
        Hit::Click
    }

    pub(crate) fn set_dead(&mut self, dead: bool) {
        self.dead = dead;
        if dead {
            self.chat_menu = false;
        }
    }

    fn outgoing_channel(&self) -> Channel {
        if self.dead {
            Channel::Ghost
        } else {
            self.chat_channel
        }
    }

    /// Chat panel (`CDlgTalk`, window 145), channel menu (`CMenuTalk`, window 174), and
    /// floating normal messages (`CGameMsg::ShowNormalMsg` + `CGameMsgUnit::Show`).
    fn chat(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let (Some(bar), size) = (self.at("0-145"), self.size("0-145")) else {
            return;
        };
        let focused = self.chat_focus == ChatFocus::Message;
        let open = focused || self.chat_menu || self.action_panel.is_some();

        let max_w = CHAT_W.min(self.screen.x - 12.0);
        if self
            .chat_cache
            .as_ref()
            .is_none_or(|(w, _)| (*w - max_w).abs() > 0.5)
        {
            let mut lines: Vec<Vec<Piece>> = Vec::new();
            let system = data::text("system_tag");
            for msg in &self.chat_messages {
                let target = if msg.target.is_empty() {
                    data::text("everyone")
                } else {
                    &msg.target
                };
                let spans: &[([f32; 4], &str)] = if msg.channel == Channel::System {
                    &[(MSG_TAG, system), (MSG_BODY, &msg.body)]
                } else {
                    &[
                        (MSG_TAG, msg.channel.tag()),
                        (MSG_SELF, &msg.sender),
                        (MSG_LINK, " → "),
                        (WHITE, target),
                        (MSG_LINK, ": "),
                        (MSG_BODY, &msg.body),
                    ]
                };
                self.wrap_chat(spans, max_w, &mut lines);
            }
            self.chat_cache = Some((max_w, lines));
        }
        let mut shown = ((CHAT_SLIDER - self.chat_slider) / CHAT_LINE) as usize + 1;
        if open {
            shown = shown.max(CHAT_LINES_OPEN);
        }
        let line_count = self.chat_cache.as_ref().map_or(0, |(_, l)| l.len());
        if line_count > 0 {
            let max_scroll = line_count.saturating_sub(shown);
            self.chat_scroll = self.chat_scroll.min(max_scroll);
            let end = line_count - self.chat_scroll;
            let start = end.saturating_sub(shown);
            let total_h = (end - start) as f32 * CHAT_LINE;
            let top_y = (bar.y - 4.0 - total_h).max(4.0);
            self.chat_log_rect = Some((Vec2::new(CHAT_X, top_y), Vec2::new(max_w, total_h)));

            // A shade under the words, gone toward the right and the top.
            let (dark, ink) = (if open { 0.72 } else { 0.56 }, [0.0, 0.01, 0.03]);
            let (left, right) = (0.0, CHAT_X + max_w + 30.0);
            let (head, foot) = (top_y - CHAT_LINE, top_y + total_h + 3.0);
            let corner = |x: f32, y: f32, a: f32| Vertex {
                pos: [x, y, 0.0],
                uv: [0.5; 2],
                color: [ink[0], ink[1], ink[2], a],
            };
            let middle = left + (right - left) * 0.55;
            let mut shade = Vec::new();
            for (x0, a0, x1, a1) in [(left, 1.0, middle, 0.75), (middle, 0.75, right, 0.0)] {
                for (y0, b0, y1) in [(head, 0.0, top_y), (top_y, 1.0, foot)] {
                    shade.extend([
                        corner(x0, y0, dark * a0 * b0),
                        corner(x1, y0, dark * a1 * b0),
                        corner(x1, y1, dark * a1),
                        corner(x0, y1, dark * a0),
                    ]);
                }
            }
            f.soft("white", Soft::Over, &shade);

            let cache = self.chat_cache.take().unwrap();
            for (i, row) in cache.1[start..end].iter().enumerate() {
                let y = top_y + i as f32 * CHAT_LINE;
                self.rich(gfx, f, row, Vec2::new(CHAT_X, y), dpi, now);
            }
            self.chat_cache = Some(cache);
        } else {
            self.chat_scroll = 0;
            self.chat_log_rect = None;
        }

        if let Some(at) = self.at("357-1198") {
            let at = at + Vec2::new(0.0, self.chat_slider);
            if let Some(path) = self.picture("slider0", 0).map(str::to_owned) {
                self.pic(gfx, f, &path, at);
            }
            self.hot
                .push(("357-1198".into(), at, self.size("357-1198"), false));
        }
        if open {
            kit::inset(gfx, f, bar, size);
            self.hot.push(("0-145".into(), bar, size, false));
            let label = if !self.dead && self.chat_input.text.starts_with('@') {
                Channel::Whisper.label()
            } else {
                self.outgoing_channel().label()
            };
            self.pill(gfx, f, "145-1094", label, dpi);
            let pill = self.hot.last().map_or(Vec2::ZERO, |(_, _, size, _)| *size);
            let x = 2.0 + pill.x + 4.0;
            if let Some(line) = self.controls.get_mut("145-1542") {
                (line.pos, line.size) = (Vec2::new(x, 0.0), Vec2::new(size.x - x - 26.0, size.y));
            }
            self.draw_field(gfx, f, "145-1542", None, focused, dpi, now);
            self.button(gfx, f, "145-1096", "button513");
            if !self.dead {
                self.offer_whispers(gfx, f, bar + Vec2::new(x, 0.0), dpi);
            }
        }
        if let Some(panel) = self.action_panel {
            self.action_panel(gfx, f, panel, dpi, now);
        }

        if self.chat_menu && open {
            for (channel, key) in CHANNELS {
                self.pill(gfx, f, key, channel.label(), dpi);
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
            self.font.draw(
                gfx,
                f,
                name,
                row + Vec2::new(6.0, 0.0),
                PX,
                if i == 0 { kit::CREAM } else { kit::BRASS },
                dpi,
            );
            self.hot.push((
                format!("whisper {name}"),
                row,
                Vec2::new(size.x, CHAT_LINE),
                true,
            ));
        }
    }

    /// The names whispered to that start as the `@name` being typed does, while it's typed.
    fn whisper_names(&self) -> Vec<String> {
        let Some(typed) = self
            .chat_input
            .text
            .strip_prefix('@')
            .filter(|t| !t.contains(' '))
        else {
            return Vec::new();
        };
        let typed = typed.to_lowercase();
        self.whispered
            .iter()
            .filter(|n| {
                let lower = n.to_lowercase();
                lower.starts_with(&typed) && lower.len() > typed.len()
            })
            .take(WHISPER_OFFERED)
            .cloned()
            .collect()
    }

    /// The line becomes `@name `, to whisper to them.
    fn whisper_to(&mut self, name: &str) {
        let rest = self
            .chat_input
            .text
            .split_once(' ')
            .map(|(_, r)| r.to_string())
            .unwrap_or_default();
        self.chat_input.clear();
        self.chat_input.insert(&format!("@{name} {rest}"));
        self.chat_focus = ChatFocus::Message;
    }

    fn emote_index(&self, c: char) -> Option<usize> {
        (c as u32)
            .checked_sub(EMOTE)
            .map(|n| n as usize)
            .filter(|&n| n < self.emotions.len())
    }

    fn wrap_chat(&self, spans: &[([f32; 4], &str)], max_w: f32, lines: &mut Vec<Vec<Piece>>) {
        let join = |row: Vec<(Piece, f32)>| {
            let mut line: Vec<Piece> = Vec::new();
            for (piece, _) in row {
                match (line.last_mut(), piece) {
                    (Some(Piece::Text(c, buf)), Piece::Text(pc, ps)) if *c == pc => {
                        buf.push_str(&ps)
                    }
                    (_, piece) => line.push(piece),
                }
            }
            line
        };
        let mut row: Vec<(Piece, f32)> = Vec::new();
        let mut x = 0.0f32;
        for &(color, text) in spans {
            for piece in self.pieces(text, color) {
                let w = self.piece_width(&piece);
                let blank = matches!(&piece, Piece::Text(_, s) if s == " ");
                if x + w > max_w && !blank && !row.is_empty() {
                    let space = |(p, _): &(Piece, f32)| matches!(p, Piece::Text(_, s) if s == " ");
                    let rest = match row.iter().rposition(space) {
                        Some(i) => row.split_off(i + 1),
                        None => Vec::new(),
                    };
                    lines.push(join(std::mem::replace(&mut row, rest)));
                    x = row.iter().map(|(_, w)| w).sum();
                }
                row.push((piece, w));
                x += w;
            }
        }
        if !row.is_empty() {
            lines.push(join(row));
        }
    }

    /// Lines at most `max` wide, broken at spaces (mid-word if a word alone is wider), emotions
    /// measured as drawn.
    fn wrap_rich(&self, text: &str, max: f32) -> Vec<String> {
        let space = self.rich_width(" ");
        let mut lines = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            let mut w = 0.0f32;
            for word in para.trim_end_matches('\r').split(' ') {
                let word_w = self.rich_width(word);
                if !line.is_empty() {
                    if w + space + word_w <= max {
                        line.push(' ');
                        line.push_str(word);
                        w += space + word_w;
                        continue;
                    }
                    lines.push(std::mem::take(&mut line));
                    w = 0.0;
                }
                let mut buf = [0u8; 4];
                for c in word.chars() {
                    let c_w = self.rich_width(c.encode_utf8(&mut buf));
                    if w + c_w > max && !line.is_empty() {
                        lines.push(std::mem::take(&mut line));
                        w = 0.0;
                    }
                    line.push(c);
                    w += c_w;
                }
            }
            lines.push(line);
        }
        lines
    }

    fn rich_width(&self, s: &str) -> f32 {
        let mut buf = [0u8; 4];
        s.chars()
            .map(|c| {
                if self.emote_index(c).is_some() {
                    INLINE_EMOTION
                } else {
                    self.font.width(c.encode_utf8(&mut buf), PX)
                }
            })
            .sum()
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_field(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        key: &str,
        input: Option<&TextInput>,
        focused: bool,
        dpi: f32,
        now: f64,
    ) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        self.hot.push((key.to_string(), at, size, false));

        let input = input.unwrap_or(&self.chat_input);
        let pad_x = 4.0;
        let inner_w = (size.x - pad_x * 2.0).max(1.0);

        let (text, cursor) = (input.text.as_str(), input.cursor);
        let mut start = 0;
        while start < cursor && self.rich_width(&text[start..cursor]) > inner_w {
            start = TextInput::next(text, start);
        }
        let mut end = start;
        while end < text.len() {
            let next = TextInput::next(text, end);
            if self.rich_width(&text[start..next]) > inner_w {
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
            let cx = at.x + pad_x + self.rich_width(&text[start..cursor]).round();
            kit::fill(
                gfx,
                f,
                f.snap_point(Vec2::new(cx, at.y + 3.0)),
                Vec2::new(f.hairline(), (size.y - 6.0).max(1.0)),
                WHITE,
            );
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
            ChatFocus::Whisper(i) => self.pm.sessions.get_mut(i).map(|w| &mut w.input),
            ChatFocus::Blacklist => Some(&mut self.pm.blacklist_input),
            ChatFocus::Friend => Some(&mut self.pm.friends.input),
            ChatFocus::BankName => self.bank.as_mut().map(|b| &mut b.name),
            ChatFocus::Donation => self.nobility.amount.as_mut(),
            ChatFocus::BankSilver => self.bank.as_mut().map(|b| &mut b.amount),
            ChatFocus::BoothPrice => self.booth.as_mut().map(|b| &mut b.price),
            ChatFocus::BoothHawk => self.booth.as_mut().map(|b| &mut b.hawk),
            ChatFocus::TradeSilver => self.trade.as_mut().map(|t| &mut t.silver_input),
            ChatFocus::NpcInput => self.npc_dialog.as_mut().map(|d| &mut d.input),
            ChatFocus::TreeSearch => Some(&mut self.tree_search),
            ChatFocus::None => None,
        }
    }

    pub fn chat_text(&mut self, s: &str) {
        let digits_only = matches!(
            self.chat_focus,
            ChatFocus::TradeSilver
                | ChatFocus::BankSilver
                | ChatFocus::BoothPrice
                | ChatFocus::Donation
        );
        if let Some(input) = self.active_input() {
            if digits_only {
                input.insert(&s.chars().filter(char::is_ascii_digit).collect::<String>());
            } else {
                input.insert(s);
            }
        }
    }

    pub fn chat_key(&mut self, key: KeyCode, sender: &str, now: f64) -> bool {
        match key {
            KeyCode::Escape => {
                if !std::mem::take(&mut self.chat_menu) {
                    if self.chat_focus == ChatFocus::Message {
                        self.action_panel = None;
                    }
                    self.chat_focus = ChatFocus::None;
                }
                false
            }
            KeyCode::Enter | KeyCode::NumpadEnter => match self.chat_focus {
                ChatFocus::Whisper(i) => {
                    self.send_whisper(i);
                    true
                }
                ChatFocus::Blacklist => {
                    self.blacklist_add_current();
                    true
                }
                ChatFocus::Friend => {
                    self.add_typed_friend();
                    true
                }
                ChatFocus::Message => {
                    let sent = self.submit_chat(sender, now);
                    self.chat_focus = ChatFocus::None;
                    self.chat_menu = false;
                    self.action_panel = None;
                    sent
                }
                ChatFocus::BankName | ChatFocus::BankSilver => {
                    self.bank_click(if self.chat_focus == ChatFocus::BankName {
                        "bank-rename"
                    } else {
                        "bank-deposit"
                    });
                    self.chat_focus = ChatFocus::None;
                    true
                }
                ChatFocus::BoothPrice => {
                    self.booth_click("booth-price-ok");
                    true
                }
                ChatFocus::BoothHawk => {
                    self.booth_click("booth-hawk-ok");
                    true
                }
                ChatFocus::Donation => {
                    self.noble_click("noble-give");
                    true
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
                ChatFocus::TreeSearch => {
                    self.chat_focus = ChatFocus::None;
                    true
                }
                ChatFocus::None => false,
            },
            KeyCode::Tab if !self.dead && self.chat_focus == ChatFocus::Message => {
                match self.whisper_names().first().cloned() {
                    Some(name) => self.whisper_to(&name),
                    None => {
                        // Whispers go by `@name`, not by the channel.
                        let at = CHANNELS
                            .iter()
                            .position(|(c, _)| *c == self.chat_channel)
                            .unwrap_or(0);
                        let next = (1..CHANNELS.len())
                            .map(|i| CHANNELS[(at + i) % CHANNELS.len()].0)
                            .find(|c| *c != Channel::Whisper);
                        self.chat_channel = next.unwrap_or(Channel::Talk);
                    }
                }
                false
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown if self.chat_focus == ChatFocus::Message => {
                self.recall_chat(key == KeyCode::ArrowUp);
                false
            }
            key => {
                if let Some(input) = self.active_input() {
                    input.edit_key(key);
                }
                false
            }
        }
    }

    /// Writes the line sent before the one shown, or after it; never over a line being written.
    fn recall_chat(&mut self, older: bool) {
        let sent = |back: usize| match back {
            0 => "",
            _ => self.chat_sent[self.chat_sent.len() - back].as_str(),
        };
        if self.chat_input.text != sent(self.chat_back) {
            if !self.chat_input.text.is_empty() {
                return;
            }
            self.chat_back = 0;
        }
        let back = if older {
            (self.chat_back + 1).min(self.chat_sent.len())
        } else {
            self.chat_back.saturating_sub(1)
        };
        let line = sent(back).to_string();
        self.chat_back = back;
        self.chat_input.clear();
        self.chat_input.insert(&line);
    }

    fn remember_whisper(&mut self, name: &str) {
        self.whispered.retain(|n| n != name);
        self.whispered.insert(0, name.to_string());
        self.whispered.truncate(WHISPER_KEPT);
    }

    pub fn submit_chat(&mut self, sender: &str, now: f64) -> bool {
        let body = self.chat_input.text.trim();
        if body.is_empty() {
            return false;
        }
        let line = body.to_string();
        let (channel, target, body) = match body.strip_prefix('@') {
            Some(_) if self.dead => return false,
            Some(rest) => {
                let (name, said) = rest.split_once(' ').unwrap_or((rest, ""));
                if name.is_empty() || said.trim().is_empty() {
                    return false;
                }
                let (name, said) = (name.to_string(), said.trim().to_string());
                self.remember_whisper(&name);
                self.record_chat_bar_whisper(sender, &name, &said);
                (Channel::Whisper, name, said)
            }
            None => (self.outgoing_channel(), String::new(), body.to_string()),
        };
        self.chat_back = 0;
        if self.chat_sent.last() != Some(&line) {
            self.chat_sent.push(line);
            let old = self.chat_sent.len().saturating_sub(CHAT_SENT_KEPT);
            self.chat_sent.drain(..old);
        }
        if channel == Channel::Broadcast {
            self.prompt_broadcast_send(&body);
            self.chat_input.clear();
            return true;
        }
        if channel != Channel::Whisper {
            self.chat_bubble = Some((body.clone(), now));
        }
        let index = if channel == Channel::Ghost {
            net::GHOST_CHAT
        } else {
            CHANNELS.iter().position(|(c, _)| *c == channel).unwrap() as u8
        };
        self.said.push((index, target.clone(), body.clone()));
        self.log(ChatMessage {
            channel,
            sender: sender.to_string(),
            target,
            body,
        });
        self.chat_input.clear();
        true
    }

    /// What someone else said; false for a channel there's no such of.
    pub fn hear(&mut self, channel: u8, sender: &str, target: &str, body: &str) -> bool {
        if self.pm.is_blacklisted(sender) {
            return false;
        }
        let channel = match channel {
            net::GHOST_CHAT => Channel::Ghost,
            id => match CHANNELS.get(id as usize) {
                Some(&(channel, _)) => channel,
                None => return false,
            },
        };
        self.log(ChatMessage {
            channel,
            sender: sender.into(),
            target: target.into(),
            body: body.into(),
        });
        if channel == Channel::Whisper {
            self.receive_whisper(sender, body, None);
        }
        matches!(channel, Channel::Talk | Channel::Ghost)
    }

    /// Says over the bars why something can't be done.
    pub fn refuse(&mut self, line: impl Into<net::Line>) {
        self.refused = Some((line.into().say(), self.clock));
    }

    pub(crate) fn refusal(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        const PX: f32 = 18.0;
        const FADE_MS: f64 = 400.0;
        // As long as it takes to read.
        let stand = |words: &str| 800.0 + 40.0 * words.chars().count() as f64;
        let clock = self.clock;
        self.refused
            .take_if(|(words, at)| clock - *at > stand(words) + FADE_MS);
        let Some((words, at)) = &self.refused else {
            return;
        };
        let shown = 1.0 - ((clock - at - stand(words)) / FADE_MS).max(0.0) as f32;
        let middle = Vec2::new(self.screen.x / 2.0, self.screen.y * 0.74);
        let at = middle - self.title.ink_center(words, PX, dpi);
        for i in 0..8 {
            let off = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4) * 1.2;
            let edge = [0.0, 0.0, 0.0, 0.8 * shown];
            self.title.draw(gfx, f, words, at + off, PX, edge, dpi);
        }
        let color = [1.0, 0.55, 0.38, shown];
        self.title.draw(gfx, f, words, at, PX, color, dpi);
    }

    /// A line from the system.
    pub fn notice(&mut self, line: impl Into<net::Line>) {
        let line = line.into();
        self.log(ChatMessage {
            channel: Channel::System,
            sender: String::new(),
            target: String::new(),
            body: line.say(),
        });
    }

    pub fn revival(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        effects: &crate::effect::EffectDb,
        left: u32,
        dpi: f32,
        now: f64,
    ) {
        let corner = self.screen - Vec2::new(2.0, kit::ORB_SHOWN.y - 4.0);
        if left > 0 {
            crate::zoomnum::revive_countdown(effects, gfx, f, corner, left);
            return;
        }
        let size = Vec2::splat(SPELL_CELL);
        let at = corner - size;
        if let Some(path) = self.picture("xpskilltype0", 0)
            && draw_part(gfx, f, path, at, size, (0.0, SPELL_CELL))
        {
            let beat = 0.5 - 0.5 * (now / 1400.0 * std::f64::consts::TAU).cos() as f32;
            let light = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|p| Vertex {
                pos: (at + size * p).extend(0.0).into(),
                uv: [0.5, 0.5],
                color: [1.0, 0.6, 0.2, 0.12 * beat],
            });
            f.soft("white", Soft::Light, &light);
            let word = data::text("revive_button");
            let px = self.title.fit(word, size.x - 8.0, 14.0);
            let room = size - Vec2::new(self.title.width(word, px), px * 1.2);
            self.title
                .draw(gfx, f, word, at + room / 2.0, px, kit::BRASS, dpi);
            self.hot.push(("revive".into(), at, size, true));
        }
    }

    fn offered(&self, slot: usize) -> bool {
        self.trade
            .as_ref()
            .is_some_and(|t| t.offered.iter().any(|&(i, _)| i == slot))
    }

    pub fn open_trade(&mut self, name: String, level: u32, revision: u64) {
        self.picking_trader = false;
        self.trade_request = None;
        let mut silver_input = TextInput::new(10);
        silver_input.insert("0");
        self.trade = Some(Trade {
            name,
            level,
            revision,
            silver_input,
            offered: Vec::new(),
            theirs: Vec::new(),
            agreed: false,
            they_agreed: false,
            silver: 0,
            their_silver: 0,
            pending_silver: false,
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
        let Some(t) = &mut self.trade else {
            return false;
        };
        if t.pending_silver {
            return true;
        }
        let text = &t.silver_input.text;
        let Ok(amount) = (if text.is_empty() {
            Ok(0)
        } else {
            text.parse::<u32>()
        }) else {
            self.refuse("no_silver");
            return true;
        };
        if amount == t.silver {
            return false;
        }
        t.pending_silver = true;
        self.trade_acts.push(TradeAct::Silver(amount));
        true
    }

    pub fn trade_offered(
        &mut self,
        slot: Option<usize>,
        cell: usize,
        stack: net::Stack,
        revision: u64,
    ) {
        let Some(t) = &mut self.trade else { return };
        if let Some(slot) = slot {
            t.offered.push((slot, cell));
        } else {
            t.theirs.push((cell, stack.into()));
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

    /// The items in the trade's grid `key`, by cell.
    fn trade_items(&self, key: &str) -> Vec<(usize, Stack)> {
        let Some(t) = &self.trade else {
            return Vec::new();
        };
        if key == "137-1140" {
            return t.theirs.clone();
        }
        t.offered
            .iter()
            .filter_map(|&(slot, cell)| Some((cell, self.inv.bag[slot]?)))
            .collect()
    }

    fn trade_fits(&self, cell: usize, id: u32) -> bool {
        let placed = self.trade_items("137-1141");
        let placed = placed.iter().map(|&(cell, stack)| (cell, stack.id));
        rules::gear::fits(placed, cell, id, net::TRADE_COLUMNS, net::TRADE_ROWS)
    }

    /// The cell what is dragged from `from` would take in the hero's grid, and whether it can.
    fn trade_drop(&self, from: Spot) -> Option<(usize, bool)> {
        let id = self.inv.get(from)?.id;
        let grid = self.at("137-1141")?;
        let cell = self.grid_drop(id, grid, net::TRADE_COLUMNS, net::TRADE_ROWS);
        Some((cell, self.trade_fits(cell, id)))
    }

    /// Offers the bag slot's stack where it first fits, for a script.
    pub fn offer_first(&mut self, slot: usize) {
        if let Some(&Some(stack)) = self.inv.bag.get(slot)
            && let Some(cell) = (0..net::TRADE_COLUMNS * net::TRADE_ROWS)
                .find(|&cell| self.trade_fits(cell, stack.id))
        {
            self.trade_acts.push(TradeAct::Offer { slot, cell });
        }
    }

    fn trade_item_under_mouse(&self) -> Option<Stack> {
        let key = self
            .hit(self.mouse)
            .filter(|k| matches!(*k, "137-1140" | "137-1141"))?;
        let at = ((self.mouse - self.at(key)?) / GRID).floor();
        let (columns, rows) = (net::TRADE_COLUMNS, net::TRADE_ROWS);
        let under = at.y as usize * columns + at.x as usize;
        self.trade_items(key).into_iter().find_map(|(cell, stack)| {
            rules::gear::footprint(cell, stack.id, columns, rows)?
                .any(|c| c == under)
                .then_some(stack)
        })
    }

    /// `CDlgTrade` without its row of gems: the other's stacks on the left, the hero's on the right.
    fn trade_window(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32, now: f64) {
        const GAP: f32 = 16.0;
        const TOP: f32 = 60.0;
        const RIGHT: f32 = GRID_AT.x + TRADE_GRID.x + GAP;
        const FOOT: f32 = TOP + TRADE_GRID.y;
        const SIZE: Vec2 = Vec2::new(RIGHT + TRADE_GRID.x + GRID_AT.x, FOOT + 106.0);
        const COIN: Vec2 = Vec2::new(38.0, 19.0);
        let Some(t) = &self.trade else { return };
        let (name, level, agreed, they_agreed) = (t.name.clone(), t.level, t.agreed, t.they_agreed);
        let their_silver = data::number(t.their_silver);
        let silver_input = t.silver_input.clone();
        self.controls.get_mut("0-137").unwrap().size = SIZE;
        let field = Vec2::new(TRADE_GRID.x - COIN.x - 4.0, 19.0);
        for (key, x, y, size) in [
            ("137-1146", GRID_AT.x + 2.0, 38.0, Vec2::new(180.0, 18.0)),
            ("137-1149", RIGHT - GAP - 30.0, 38.0, Vec2::new(30.0, 16.0)),
            ("137-1140", GRID_AT.x, TOP, TRADE_GRID),
            ("137-1141", RIGHT, TOP, TRADE_GRID),
            ("137-1142", GRID_AT.x + COIN.x + 4.0, FOOT + 10.0, field),
            ("137-1570", RIGHT + COIN.x + 4.0, FOOT + 10.0, field),
        ] {
            let control = self.controls.get_mut(key).unwrap();
            (control.pos, control.size) = (Vec2::new(x, y), size);
        }
        let Some(at) = self.at("0-137") else { return };
        let title = data::text("menu_trade");
        self.titled_panel(gfx, f, "0-137", (at, SIZE), title, false, dpi);
        self.text(gfx, f, "137-1146", &name, dpi);
        if let Some(at) = self.at("137-1149") {
            let at = at - Vec2::Y;
            self.font
                .draw(gfx, f, &level.to_string(), at, PX, MSG_BODY, dpi);
            let side = Vec2::X * (RIGHT - GRID_AT.x);
            let own = hero.level.to_string();
            self.font.draw(gfx, f, &own, at + side, PX, MSG_BODY, dpi);
        }
        if let Some(at) = self.at("137-1146") {
            let at = at + Vec2::X * (RIGHT - GRID_AT.x);
            self.font.draw(gfx, f, &hero.name, at, PX, WHITE, dpi);
        }
        for key in ["137-1140", "137-1141"] {
            let Some(grid) = self.at(key) else { continue };
            self.hot.push((key.into(), grid, TRADE_GRID, false));
            self.item_grid(gfx, f, grid, net::TRADE_COLUMNS, net::TRADE_ROWS);
            for (cell, stack) in self.trade_items(key) {
                let pos = grid + cell_pos(cell, net::TRADE_COLUMNS) * GRID;
                self.grid_item(gfx, f, stack, pos, footprint(stack.id), false);
            }
        }
        if let Some(from @ Spot::Bag(_)) = self.drag
            && !agreed
            && self.hit(self.mouse) == Some("137-1141")
            && let (Some((cell, fits)), Some(stack)) = (self.trade_drop(from), self.inv.get(from))
            && let Some(grid) = self.at("137-1141")
        {
            let pos = grid + cell_pos(cell, net::TRADE_COLUMNS) * GRID;
            let color = if fits { FITS } else { BLOCKED };
            Self::drop_preview(gfx, f, pos, footprint(stack.id), color);
        }
        for key in ["137-1142", "137-1570"] {
            let Some(field) = self.at(key) else { continue };
            kit::fill(gfx, f, field, self.size(key), arena::CARD);
            kit::outline(gfx, f, field, self.size(key), arena::CARD_EDGE);
            Self::art(gfx, f, "silver", field - Vec2::X * (COIN.x + 4.0), COIN);
        }
        if let Some(field) = self.at("137-1142") {
            let at = field + Vec2::new(4.0, 3.0);
            self.font.draw(gfx, f, &their_silver, at, PX, WHITE, dpi);
        }
        self.draw_field(
            gfx,
            f,
            "137-1570",
            Some(&silver_input),
            self.chat_focus == ChatFocus::TradeSilver,
            dpi,
            now,
        );
        let (word, color) = if they_agreed {
            ("trade_agreed", kit::rgb(0x5f, 0xd8, 0xa8))
        } else {
            ("trade_waiting", subclass::GREY)
        };
        let word_at = at + Vec2::new(GRID_AT.x + COIN.x + 8.0, FOOT + 40.0);
        self.font
            .draw(gfx, f, data::text(word), word_at, PX, color, dpi);
        for (key, x, y, word, held) in [
            (
                "137-1145",
                SIZE.x - GRID_AT.x - 64.0,
                FOOT + 35.0,
                "trade_set",
                false,
            ),
            (
                "137-1139",
                SIZE.x / 2.0 - 72.0,
                FOOT + 68.0,
                "trade_agree",
                agreed,
            ),
            (
                "137-1571",
                SIZE.x / 2.0 + 8.0,
                FOOT + 68.0,
                "trade_cancel",
                false,
            ),
        ] {
            let place = (at + Vec2::new(x, y), arena::SMALL);
            let look = if held { Look::Off } else { Look::Up };
            self.word_button(gfx, f, key, place, data::text(word), look, dpi);
        }
        self.close_button(gfx, f, "137-1138", at + Vec2::new(SIZE.x - 32.0, 9.0));
    }

    /// A question over `window`, answered by `keys`.
    fn confirm(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        dpi: f32,
        window: &str,
        ask: &str,
        keys: [&str; 2],
    ) {
        const BOX: Vec2 = Vec2::new(300.0, 122.0);
        const ASK_TEXT: (Vec2, f32) = (Vec2::new(24.0, 24.0), 252.0);
        const ASK_PX: f32 = 14.0;
        let Some(origin) = self.at(window) else {
            return;
        };
        let at = (origin + (self.size(window) - BOX) / 2.0).round();
        self.panel(gfx, f, at, BOX);
        self.hot.push(("0-452".into(), at, BOX, false));
        for (i, row) in self.font.wrap(ask, ASK_TEXT.1, ASK_PX).iter().enumerate() {
            let row_at = at + ASK_TEXT.0 + Vec2::new(0.0, i as f32 * LINE);
            self.font.draw(gfx, f, row, row_at, ASK_PX, MSG_BODY, dpi);
        }
        let gap = 12.0;
        let mut pos = at
            + Vec2::new(
                (BOX.x - gap) / 2.0 - arena::SMALL.x,
                BOX.y - arena::SMALL.y - 14.0,
            );
        for (key, word) in keys.into_iter().zip(["confirm_yes", "confirm_no"]) {
            let place = (pos, arena::SMALL);
            self.word_button(gfx, f, key, place, data::text(word), Look::Up, dpi);
            pos.x += arena::SMALL.x + gap;
        }
    }

    pub fn open_shop(&mut self, npc: u32, name: String, items: Vec<u32>, profession: Profession) {
        let opened = self.npc_opens_bag();
        self.close_bank();
        self.bless = None;
        let shop = ShopUi {
            name,
            ..ShopUi::new(npc, items, profession)
        };
        let bottom = shop.top() + SHOP_ROWS as f32 * GRID;
        let right = GRID_AT.x + SHOP_COLS as f32 * GRID;
        for (key, x, y) in [
            ("152-1550", GRID_AT.x, bottom + 10.0),
            ("152-1551", 98.0, bottom + 10.0),
            ("152-1553", right - 136.0, bottom + 10.0),
            ("152-1104", right - 64.0, bottom + 10.0),
        ] {
            if let Some(c) = self.controls.get_mut(key) {
                c.pos = Vec2::new(x, y);
            }
        }
        if let Some(shop) = self.controls.get_mut("0-152") {
            shop.size = Vec2::new(2.0 * GRID_AT.x + SHOP_COLS as f32 * GRID, bottom + BAG_FOOT);
        }
        self.shop = Some(shop);
        self.bag = true;
        self.shop_bag = opened;
    }

    /// Whether the shop or bank about to open counts as opening the bag: one already open
    /// passes on its claim.
    fn npc_opens_bag(&mut self) -> bool {
        let opened = if self.shop_open() {
            self.shop_bag
        } else {
            !self.bag
        };
        self.shop_bag = false;
        opened
    }

    pub fn close_shop(&mut self) {
        self.close_bank();
        let open = self.shop.take().is_some() | self.bless.take().is_some();
        if open && std::mem::take(&mut self.shop_bag) {
            self.bag = false;
        }
    }

    pub fn shop_open(&self) -> bool {
        self.bank.is_some() || self.shop.is_some() || self.bless.is_some()
    }

    fn shop_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let Some(shop) = &self.shop else { return };
        let Some(at) = self.at("0-152") else { return };
        let size = self.size("0-152");
        let name = shop.name.clone();
        self.titled_panel(gfx, f, "0-152", (at, size), &name, false, dpi);
        let Some(shop) = &self.shop else { return };
        let (page, selling, count) = (shop.page, shop.selling, shop.pages.len());
        let has_prev = page > 0;
        let has_next = page + 1 < count;
        let top = shop.top();
        if shop.tabs.len() > 1 {
            let per_row = if shop.tabs.len() > 5 {
                shop.tabs.len().div_ceil(2)
            } else {
                shop.tabs.len()
            };
            for (row, tabs) in shop.tabs.chunks(per_row).enumerate() {
                let step = (SHOP_COLS as f32 * GRID / tabs.len() as f32).floor();
                let mut pos = at
                    + Vec2::new(
                        ((size.x - step * tabs.len() as f32) / 2.0).round(),
                        32.0 + row as f32 * 26.0,
                    );
                for (col, &tab) in tabs.iter().enumerate() {
                    let key = format!("shop_tab {}", row * per_row + col);
                    let look = if tab == shop.tab {
                        Look::On
                    } else {
                        Look::held(self.down.as_deref() == Some(&key))
                    };
                    let button = self
                        .pill
                        .draw(gfx, f, pos, step - 2.0, tab.label(), look, dpi);
                    self.hot.push((key, pos, button, true));
                    pos.x += step;
                }
            }
        }
        let items: Vec<_> = shop.pages[page]
            .iter()
            .map(|&(cell, idx)| (cell, idx, shop.items[idx]))
            .collect();
        let grid = at + Vec2::new(GRID_AT.x, top);
        self.item_grid(gfx, f, grid, SHOP_COLS, SHOP_ROWS);
        for (cell, idx, id) in items {
            let pos = grid + cell_pos(cell, SHOP_COLS) * GRID;
            let size = footprint(id);
            let key = format!("shop {idx}");
            self.hot.push((key.clone(), pos, size, false));
            let hovered = self.drag.is_none() && self.hit(self.mouse) == Some(&key);
            self.grid_item(
                gfx,
                f,
                Stack {
                    id,
                    amount: 500,
                    bless: 0,
                    bound: false,
                },
                pos,
                size,
                hovered,
            );
        }
        if count > 1 {
            let label = format!("{} / {count}", page + 1);
            let pos = at
                + Vec2::new(
                    75.0 - (self.font.width(&label, PX) / 2.0).round(),
                    top + SHOP_ROWS as f32 * GRID + 10.0,
                );
            self.font.draw(gfx, f, &label, pos, PX, WHITE, dpi);
        }
        if has_prev {
            self.button(gfx, f, "152-1550", "button203");
        }
        if has_next {
            self.button(gfx, f, "152-1551", "button204");
        }
        for (key, word, held) in [
            ("152-1553", "shop_sell", selling),
            ("152-1104", "shop_close", false),
        ] {
            let Some(at) = self.at(key) else { continue };
            let look = if held { Look::On } else { Look::Up };
            let place = (at, arena::SMALL);
            self.word_button(gfx, f, key, place, data::text(word), look, dpi);
        }
    }

    pub fn open_npc_dialog(&mut self, dialog: net::NpcDialog) {
        let limit = dialog
            .input
            .as_ref()
            .map_or(0, |i| usize::from(i.max_len.max(1)));
        self.npc_dialog = Some(NpcDialogUi {
            dialog,
            input: TextInput::new(limit),
        });
    }

    /// The barber's hair style under the mouse.
    pub fn hovered_hair(&self) -> Option<u32> {
        let id = self.hit(self.mouse)?.strip_prefix("npc option ")?;
        let id = id.parse::<u8>().ok()?;
        let options = &self.npc_dialog.as_ref()?.dialog.options;
        let text = &options.iter().find(|o| o.id == id)?.text;
        match text.with[..] {
            [net::Arg::Number(style)] if text.key == "barber_style_n" => Some(style),
            _ => None,
        }
    }

    pub fn close_npc_dialog(&mut self) {
        self.npc_dialog = None;
        if self.chat_focus == ChatFocus::NpcInput {
            self.chat_focus = ChatFocus::None;
        }
    }

    fn submit_npc_input(&mut self) {
        let Some(dlg) = self.npc_dialog.take() else {
            return;
        };
        if self.chat_focus == ChatFocus::NpcInput {
            self.chat_focus = ChatFocus::None;
        }
        if let Some(input) = dlg.dialog.input {
            self.npc_replies.push((input.id, dlg.input.text));
        }
    }

    /// `CDlgTask` (window 173, `Dialog23`): 544 px wide, top-centered, portrait at (10, 12) 64×64
    /// (the client's, at 30, stands in the middle of a short window), yellow text at x=84 (wrap 420), 2-column white/red-hover links at x=22 and x=282 from y≥104.
    fn npc_dialog_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(dlg) = self.npc_dialog.as_ref() else {
            return;
        };
        const W: f32 = 544.0;
        const FACE_POS: Vec2 = Vec2::new(10.0, 12.0);
        const FACE_SIZE: Vec2 = Vec2::splat(64.0);
        const TEXT_X: f32 = 84.0;
        const TEXT_Y: f32 = 30.0;
        const TEXT_W: f32 = 420.0;
        const LINKS_MIN_Y: f32 = 104.0;
        const LINK_X: [f32; 2] = [22.0, 282.0];
        const LINK_W: f32 = 210.0;
        const BOTTOM_PAD: f32 = 10.0;
        const CLOSE_POS: Vec2 = Vec2::new(512.0, 8.0);
        const YELLOW: [f32; 4] = MSG_BODY;

        let line_h = PX + 4.0;
        let face = (dlg.dialog.face.map(|face| format!("art/npc_{face}.png")))
            .filter(|path| gfx.texture_size(path).is_some());
        let text_x = if face.is_some() { TEXT_X } else { LINK_X[0] };
        let text_w = TEXT_W + TEXT_X - text_x;

        let mut text_lines = Vec::new();
        for line in &dlg.dialog.text {
            text_lines.extend(self.font.wrap(&line.say(), text_w, PX));
        }
        // `CDlgTask::InitTaskDialog` clamps to y >= 104 (0x68) before the first link or input,
        // regardless of whether a face is shown.
        let mut y = TEXT_Y + text_lines.len() as f32 * line_h;
        if !dlg.dialog.options.is_empty() || dlg.dialog.input.is_some() {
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
                let wrapped = self.font.wrap(&opt.text.say(), LINK_W, PX);
                let w = wrapped
                    .iter()
                    .map(|l| self.font.width(l, PX))
                    .fold(0.0f32, f32::max)
                    .clamp(24.0, LINK_W);
                let h = (wrapped.len().max(1) as f32) * line_h;
                row_h = row_h.max(h);
                links.push(LinkLayout {
                    id: opt.id,
                    pos: Vec2::new(LINK_X[col], y),
                    size: Vec2::new(w, h),
                    lines: wrapped,
                });
            }
            y += row_h + 1.0;
        }

        let input_meta = dlg.dialog.input.as_ref().map(|i| {
            let width = W - 2.0 * LINK_X[0] - 8.0 - 150.0 - 6.0 - 20.0;
            (
                self.font.wrap(&i.prompt.say(), width, PX),
                dlg.input.clone(),
            )
        });
        let input_y = y + 4.0;
        if let Some((rows, _)) = &input_meta {
            y += 28.0 + rows.len().saturating_sub(1) as f32 * line_h;
        }
        let h = y + BOTTOM_PAD;
        let origin = Vec2::new((self.screen.x - W) * 0.5, 0.0);
        let prev = f.set_snap_origin(origin);

        if let Some(path) = self.picture("dialog23", 0).map(str::to_owned) {
            // Keep the ends of CDlgTask's 544×200 source rectangle at their native size.
            for (src, dst, height) in [(0., 0., 40.), (40., 40., h - 80.), (160., h - 40., 40.)] {
                let source_h = if src == 40. { 120. } else { 40. };
                self.part(
                    gfx,
                    f,
                    &path,
                    (Vec2::Y * src, Vec2::new(W, source_h)),
                    origin + Vec2::Y * dst,
                    Vec2::new(W, height),
                    WHITE,
                );
            }
        }
        self.hot
            .push(("0-173".into(), origin, Vec2::new(W, h), false));

        if let Some(path) = face {
            f.sprite(&path, origin + FACE_POS, FACE_SIZE);
        }

        self.close_button(gfx, f, "173-1180", origin + CLOSE_POS);

        for (i, line) in text_lines.iter().enumerate() {
            let pos = origin + Vec2::new(text_x, TEXT_Y + i as f32 * line_h);
            self.font.draw(gfx, f, line, pos, PX, YELLOW, dpi);
        }

        for link in links {
            let at = origin + link.pos;
            let hovered = self.mouse.cmpge(at).all() && self.mouse.cmplt(at + link.size).all();
            let color = if hovered { RED } else { WHITE };
            for (i, line) in link.lines.iter().enumerate() {
                self.font.draw(
                    gfx,
                    f,
                    line,
                    at + Vec2::new(0.0, i as f32 * line_h),
                    PX,
                    color,
                    dpi,
                );
            }
            self.hot
                .push((format!("npc option {}", link.id), at, link.size, true));
        }

        if let Some((prompt, input)) = input_meta {
            let mut field_x = LINK_X[0];
            let mut input_y = input_y;
            for (index, line) in prompt.iter().enumerate() {
                if index > 0 {
                    input_y += line_h;
                }
                self.font.draw(
                    gfx,
                    f,
                    line,
                    origin + Vec2::new(LINK_X[0], input_y + 2.0),
                    PX,
                    WHITE,
                    dpi,
                );
                field_x =
                    LINK_X[0] + self.font.width(line, PX) + if line.is_empty() { 0.0 } else { 8.0 };
            }
            let field_at = origin + Vec2::new(field_x, input_y);
            let field_size = Vec2::new(150.0, 20.0);
            kit::inset(gfx, f, field_at, field_size);
            self.hot
                .push(("173-1093".into(), field_at, field_size, false));
            let text_at = field_at + Vec2::new(4.0, 3.0);
            let inner_w = (field_size.x - 8.0).max(1.0);
            let text = input.text.as_str();
            let mut start = 0;
            while start < input.cursor && self.font.width(&text[start..input.cursor], PX) > inner_w
            {
                start = TextInput::next(text, start);
            }
            let mut end = start;
            while end < text.len() {
                let next = TextInput::next(text, end);
                if self.font.width(&text[start..next], PX) > inner_w {
                    break;
                }
                end = next;
            }
            self.font
                .draw(gfx, f, &text[start..end], text_at, PX, WHITE, dpi);
            if self.chat_focus == ChatFocus::NpcInput && ((now / 500.0) as u64).is_multiple_of(2) {
                let cx = self.font.width(&text[start..input.cursor], PX);
                kit::fill(
                    gfx,
                    f,
                    f.snap_point(text_at + Vec2::new(cx, 0.0)),
                    Vec2::new(f.hairline(), PX),
                    WHITE,
                );
            }
            self.pic_button(
                gfx,
                f,
                "173-1549",
                "button230",
                field_at + Vec2::new(field_size.x + 6.0, 0.0),
                Vec2::splat(20.0),
                self.down.as_deref() == Some("173-1549"),
            );
            let middle = field_at + Vec2::new(field_size.x + 15.5, 9.5);
            let ok = data::text("create_ok");
            self.title_word(gfx, f, ok, middle, (15.0, 9.0), arena::GOLD, dpi);
        }
        f.restore_snap_origin(prev);
    }

    pub fn team_roster(&mut self, roster: Vec<net::TeamMember>, rules: net::TeamRules, me: u32) {
        self.team_self = me;
        self.team_rules = rules;
        self.team_settings &= roster.first().is_some_and(|p| p.id == me);
        self.team_selected = self
            .team_selected
            .filter(|id| roster.iter().any(|member| member.id == *id));
        self.team = roster;
        self.team_states
            .retain(|s| self.team.iter().any(|m| m.id == s.id));
    }

    /// A teammate's life, from 0 to 1.
    pub fn team_life(&self, id: u32) -> Option<f32> {
        let state = self.team_states.iter().find(|s| s.id == id)?;
        Some(f32::from(state.life) / 100.0)
    }

    pub fn teammate(&self, id: u32) -> bool {
        self.team.iter().any(|member| member.id == id)
    }

    pub fn team_request(&mut self, id: u32, name: String, invite: bool) {
        self.team_request_gone(id);
        self.team_requests.push(TeamRequest { id, name, invite });
        self.calls = self.calls.or(Some(UserAttentionType::Informational));
    }

    pub fn team_request_gone(&mut self, id: u32) {
        self.team_requests.retain(|request| request.id != id);
    }

    pub fn marry_request(&mut self, from: u32, name: String) {
        self.marry_request = Some((from, name));
        self.calls = self.calls.or(Some(UserAttentionType::Informational));
    }

    pub fn trade_request(&mut self, from: u32, name: String) {
        if !self.pm.is_blacklisted(&name) {
            self.trade_request = Some((from, name));
            self.calls = self.calls.or(Some(UserAttentionType::Informational));
        }
    }

    pub fn trade_request_gone(&mut self, from: u32) {
        self.trade_request.take_if(|(id, _)| *id == from);
    }

    pub fn marry_request_gone(&mut self, from: u32) {
        if self
            .marry_request
            .as_ref()
            .is_some_and(|(id, _)| *id == from)
        {
            self.marry_request = None;
        }
    }

    fn team_is_leader(&self) -> bool {
        self.team.first().is_some_and(|p| p.id == self.team_self)
    }

    /// What `name` asks, with Yes and No under it.
    fn ask(&mut self, gfx: &mut Gfx, f: &mut Frame, name: &str, words: &str, dpi: f32) {
        const GAP: f32 = 12.0;
        let Some(at) = self.at("0-456") else { return };
        let size = self.size("0-456");
        self.panel(gfx, f, at, size);
        self.hot.push(("0-456".into(), at, size, false));
        let middle = at + Vec2::new(size.x / 2.0, 16.0);
        self.title_word(
            gfx,
            f,
            name,
            middle,
            (size.x - 40.0, 14.0),
            arena::GOLD,
            dpi,
        );
        let px = self.font.fit(words, size.x - 30.0, PX);
        let x = ((size.x - self.font.width(words, px)) / 2.0).round();
        self.font
            .draw(gfx, f, words, at + Vec2::new(x, 41.0), px, WHITE, dpi);
        let mut at = at
            + Vec2::new(
                (size.x - GAP) / 2.0 - arena::SMALL.x,
                size.y - arena::SMALL.y - 19.0,
            );
        for (key, word) in [("456-1665", "confirm_yes"), ("456-1664", "confirm_no")] {
            self.word_button(
                gfx,
                f,
                key,
                (at, arena::SMALL),
                data::text(word),
                Look::Up,
                dpi,
            );
            at.x += arena::SMALL.x + GAP;
        }
    }

    fn team_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if self.team_open {
            if let Some(at) = self.at("0-141") {
                let size = self.size("0-141");
                self.panel(gfx, f, at, size);
                self.hot.push(("0-141".into(), at, size, false));
            }
            for i in 0..5 {
                if let Some(at) = self.at(&format!("141-{}", 1643 + i)) {
                    let size = Vec2::splat(49.0);
                    Self::art(gfx, f, "portrait_small", at - 1.0, size);
                }
            }
            let members = self.team.clone();
            let leader = self.team_is_leader();
            for (i, member) in members.iter().enumerate() {
                let key = format!("141-{}", 1643 + i);
                let Some(at) = self.at(&key) else { continue };
                let size = self.size(&key);
                let path = profile::face(member.body, member.face);
                if gfx.texture_size(&path).is_some() {
                    f.sprite(&path, at, size);
                }
                if i == 0
                    && let Some(path) = self.picture("teamleaderflag", 0)
                {
                    self.pic(gfx, f, path, at);
                }
                if let Some(life) = self.team_life(member.id) {
                    let bar = at + Vec2::new(1.0, size.y - 5.0);
                    let full = Vec2::new(size.x - 2.0, 4.0);
                    kit::fill(gfx, f, bar - 1.0, full + 2.0, [0.0, 0.0, 0.0, 0.85]);
                    kit::fill(gfx, f, bar, Vec2::new(full.x * life, full.y), LIFE);
                }
                if self.team_selected == Some(member.id) {
                    kit::outline(gfx, f, at, size, MSG_BODY);
                }
                self.hot.push((key, at, size, true));
                if self.mouse.cmpge(at).all() && self.mouse.cmplt(at + size).all() {
                    let label = Vec2::new(self.font.width(&member.name, PX).ceil() + 8.0, PX + 8.0);
                    let mut pos = at + Vec2::new(size.x + 4.0, (size.y - label.y) / 2.0);
                    if pos.x + label.x > self.screen.x {
                        pos.x = at.x - label.x - 4.0;
                    }
                    kit::inset(gfx, f, pos, label);
                    self.font
                        .draw(gfx, f, &member.name, pos + 4.0, PX, WHITE, dpi);
                }
            }
            let mut buttons = vec![(
                "141-1640",
                if members.is_empty() {
                    "team_create"
                } else if leader {
                    "team_ask"
                } else {
                    "team_leave"
                },
            )];
            if members.is_empty() || leader {
                let key = if leader { "team_dismiss" } else { "team_join" };
                buttons.push(("141-1641", key));
            }
            if leader {
                buttons.push(("141-1648", "team_options"));
                if self.team_selected.is_some_and(|id| id != members[0].id) {
                    buttons.push(("141-1649", "team_kick"));
                }
            }
            for (key, word) in buttons {
                let Some(at) = self.at(key) else { continue };
                let on = match key {
                    "141-1640" => self.picking_team == Some(true),
                    "141-1641" => self.picking_team == Some(false),
                    "141-1648" => self.team_settings,
                    _ => false,
                };
                let look = if on { Look::On } else { Look::Up };
                let place = (at, arena::SMALL);
                self.word_button(gfx, f, key, place, data::text(word), look, dpi);
            }
            if leader && self.team_settings {
                for (key, word, on) in [
                    ("268-1650", "team_closed", !self.team_rules.recruiting),
                    ("268-1651", "team_silver", self.team_rules.silver),
                    ("268-1652", "team_items", self.team_rules.items),
                ] {
                    let Some(at) = self.at(key) else { continue };
                    kit::fill(gfx, f, at, TEAM_RULE, SMALL_WINDOW);
                    kit::outline(gfx, f, at, TEAM_RULE, kit::BRASS_DARK);
                    let tick = at + Vec2::new(5.0, 5.5);
                    let size = Vec2::splat(14.0);
                    if on {
                        Self::art(gfx, f, "tick", tick, size);
                    } else {
                        Self::well(gfx, f, tick, size);
                    }
                    let word = data::text(word);
                    let px = self.font.fit(word, TEAM_RULE.x - 28.0, PX);
                    let words = at + Vec2::new(24.0, ((TEAM_RULE.y - px) / 2.0).floor());
                    self.font.draw(gfx, f, word, words, px, kit::CREAM, dpi);
                    self.hot.push((key.into(), at, TEAM_RULE, true));
                }
            }
            if let Some(at) = self.at("141-1642") {
                self.close_button(gfx, f, "141-1642", at);
            }
        }
        // It may have been moved, or the shop left, before the answer.
        let shop = self.shop.as_ref().map(|s| s.npc);
        self.losing.take_if(|(slot, stack, to)| {
            self.inv.bag[*slot] != Some(*stack) || to.is_some() && *to != shop
        });
        let asked = if let Some((_, stack, shop)) = &self.losing {
            Some((
                stack_name(*stack),
                if shop.is_some() {
                    "ask_sell"
                } else if stack.bound {
                    "ask_discard"
                } else {
                    "ask_drop"
                },
            ))
        } else if let Some((_, name)) = &self.marry_request {
            Some((name.clone(), "marry_request"))
        } else if let Some((_, name)) = &self.trade_request {
            Some((name.clone(), "trade_request"))
        } else {
            self.team_requests.first().map(|request| {
                let key = if request.invite {
                    "team_invite"
                } else {
                    "team_apply"
                };
                (request.name.clone(), key)
            })
        };
        if let Some((name, key)) = asked {
            self.ask(gfx, f, &name, data::text(key), dpi);
        }
    }

    fn log(&mut self, message: ChatMessage) {
        self.chat_messages.push(message);
        if self.chat_messages.len() > CHAT_MAX_MESSAGES {
            let drop = self.chat_messages.len() - CHAT_MAX_MESSAGES;
            self.chat_messages.drain(..drop);
        }
        self.chat_scroll = 0;
        self.chat_cache = None;
    }

    /// Overhead speech bubble (`CSayHello::ShowWords`, `ani/common.ani` `[Dialog]`), `head` on
    /// screen. Within 100 px of a screen side it opens away from it, else the way the hero faces;
    /// it stays on screen and shows only the lines that fit in it.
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
        let (frame, dx) = if right_side {
            (0, 0.0)
        } else {
            (1, BUBBLE_LEFT_X)
        };
        let path = &self.dialog_bubble[frame];
        if gfx.texture_size(path).is_none() {
            return;
        }
        let lines = self.wrap_rich(text, BUBBLE_WRAP_W);
        let wide = lines.iter().map(|l| self.rich_width(l)).fold(0.0, f32::max);
        // Its box in the art, and what of that isn't stretched: the corners and the tail.
        let (from, to, tail_end) = (Vec2::new(2.0, 3.0), Vec2::new(157.0, 78.0), 94.0);
        let corner = 12.0;
        let tail = 68.0;
        let size = Vec2::new(
            (wide + 2.0 * BUBBLE_TEXT_PAD.x).max(corner + tail),
            lines.len() as f32 * BUBBLE_LINE + 2.0 * BUBBLE_TEXT_PAD.y,
        );
        let offset = Vec2::new((dx * dpi).round(), (BUBBLE_Y * dpi).round()) / dpi;
        let mut at = head + offset + Vec2::new(from.x, to.y - size.y);
        if !right_side {
            at.x += to.x - from.x - size.x;
        }
        let foot = tail_end - to.y;
        let at = at.min(screen - size - Vec2::new(0.0, foot)).max(Vec2::ZERO);
        let (near, far) = if right_side {
            (tail, corner)
        } else {
            (corner, tail)
        };
        let xs = [0.0, near, size.x - far, size.x];
        let us = [from.x, from.x + near, to.x - far, to.x];
        let ys = [0.0, corner, size.y - corner, size.y + foot];
        let vs = [from.y, from.y + corner, to.y - corner, tail_end];
        // The art is all but clear: a dark glass under it, so the words show on any ground.
        for color in [[0.05, 0.1, 0.17, 1.7], [1.0, 1.0, 1.0, 0.7]] {
            for i in 0..3 {
                for j in 0..3 {
                    let uv = [us[i], vs[j], us[i + 1], vs[j + 1]].map(|v| v / 256.0);
                    let size = Vec2::new(xs[i + 1] - xs[i], ys[j + 1] - ys[j]);
                    f.quad(path, at + Vec2::new(xs[i], ys[j]), size, uv, color);
                }
            }
        }
        for (i, line) in lines.iter().enumerate() {
            let pieces = self.pieces(line, MSG_BODY);
            let row = Vec2::new(0.0, (i as f32 * BUBBLE_LINE * dpi).round() / dpi);
            self.rich(gfx, f, &pieces, at + BUBBLE_TEXT_PAD + row, dpi, now);
        }
    }

    /// Text split into one-character pieces and `#NN` emotions (`CMyBitmap::ShowEmotionStringEx`).
    fn pieces(&self, text: &str, color: [f32; 4]) -> Vec<Piece> {
        text.chars()
            .map(|c| match self.emote_index(c) {
                Some(n) => Piece::Emotion(n),
                None => Piece::Text(color, c.to_string()),
            })
            .collect()
    }

    fn piece_width(&self, p: &Piece) -> f32 {
        match p {
            Piece::Text(_, s) => self.font.width(s, PX),
            Piece::Emotion(_) => INLINE_EMOTION,
        }
    }

    /// A line of pieces, black-shadowed, inline emotions sized and centred within `CHAT_LINE`.
    fn rich(&self, gfx: &mut Gfx, f: &mut Frame, pieces: &[Piece], at: Vec2, dpi: f32, now: f64) {
        let drop = Vec2::splat(dpi.round().max(1.0) / dpi);
        let mut x = at.x;
        for p in pieces {
            match p {
                Piece::Text(color, text) => {
                    let p = Vec2::new(x, at.y);
                    self.font.draw(gfx, f, text, p + drop, PX, BLACK, dpi);
                    self.font.draw(gfx, f, text, p, PX, *color, dpi);
                }
                Piece::Emotion(n) => {
                    let p = Vec2::new(x, at.y);
                    self.emotion_sized(gfx, f, *n, p, INLINE_EMOTION, now);
                }
            }
            x += self.piece_width(p);
        }
    }

    fn emotion(&self, gfx: &mut Gfx, f: &mut Frame, n: usize, at: Vec2, now: f64) {
        self.emotion_sized(gfx, f, n, at, EMOTION, now);
    }

    fn emotion_sized(&self, gfx: &mut Gfx, f: &mut Frame, n: usize, at: Vec2, size: f32, now: f64) {
        let Some(frames) = self.emotions.get(n) else {
            return;
        };
        if let Some(path) = anim_frame(gfx, frames, now, 300) {
            f.quad(
                path,
                at,
                Vec2::splat(size),
                [0.0, 0.0, EMOTION / 32.0, EMOTION / 32.0],
                WHITE,
            );
        }
    }

    fn action_panel(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        panel: ActionPanel,
        dpi: f32,
        now: f64,
    ) {
        let Some(at) = self.at("0-367") else { return };
        let body = at + Vec2::new(0.0, 20.0);
        let rim = Vec2::new(10.0, 12.0);
        let size = Vec2::new(EMOTION_W, 20.0 + EMOTION_H) + 2.0 * rim;
        self.panel(gfx, f, at - rim, size);
        self.hot.push(("0-367".into(), at - rim, size, false));
        let step = EMOTION_W / 3.0;
        for (i, (key, word, on)) in [
            (
                "367-2475",
                "act_actions",
                matches!(panel, ActionPanel::Actions),
            ),
            (
                "367-2476",
                "act_emotions",
                matches!(panel, ActionPanel::Emoticons(_)),
            ),
            (
                "367-2718",
                "act_dances",
                matches!(panel, ActionPanel::Dances),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let at = at + Vec2::new((i as f32 * step).floor() + 2.0, -1.0);
            let look = if on { Look::On } else { Look::Up };
            let place = (at, Vec2::new(step.floor() - 4.0, 22.0));
            self.word_button(gfx, f, key, place, data::text(word), look, dpi);
        }
        let buttons: Vec<(String, String)> = match panel {
            ActionPanel::Actions => ACTIONS
                .iter()
                .map(|&(key, word, _)| (key.into(), data::text(word).into()))
                .collect(),
            ActionPanel::Dances => self
                .subclasses
                .dances()
                .take(DANCE_BUTTONS)
                .enumerate()
                .map(|(i, dance)| (format!("421-{}", DANCE_KEY + i), dance.name.clone()))
                .collect(),
            ActionPanel::Emoticons(_) => Vec::new(),
        };
        for (i, (key, word)) in buttons.iter().enumerate() {
            let cell = Vec2::new((i % 4) as f32, (i / 4) as f32);
            let place = (
                body + Vec2::new(6.0, 9.0) + cell * ACTION_STEP,
                ACTION_BUTTON,
            );
            self.word_button(gfx, f, key, place, word, Look::Up, dpi);
        }
        let ActionPanel::Emoticons(page) = panel else {
            return;
        };
        let Some(at) = self.at("0-274") else { return };
        let first = page * EMOTION_PAGE;
        let gap = ((EMOTION_W / 8.0 - EMOTION) / 2.0).trunc();
        let step = Vec2::new(2.0 * gap + EMOTION, EMOTION);
        for i in 0..EMOTION_PAGE.min(self.emotions.len().saturating_sub(first)) {
            let cell = at + step * Vec2::new((i % 8) as f32, (i / 8) as f32);
            self.emotion(gfx, f, first + i, cell + Vec2::new(gap, 0.0), now);
            self.hot
                .push((format!("emotion {}", first + i), cell, step, true));
        }
        for (key, art) in [("274-1721", "ranking_back"), ("274-1722", "ranking_next")] {
            if let Some(at) = self.at(key) {
                let place = (at + Vec2::new(9.0, -2.0), Vec2::splat(22.0));
                self.art_icon(gfx, f, key, art, place, dpi);
            }
        }
    }

    pub fn scroll_chat(&mut self, delta: i32) -> bool {
        if self.scroll_pm(delta) {
            return true;
        }
        let Some((at, size)) = self.chat_log_rect else {
            return false;
        };
        if !(self.mouse.cmpge(at).all() && self.mouse.cmplt(at + size).all()) {
            return false;
        }
        if delta > 0 {
            self.chat_scroll = self.chat_scroll.saturating_add(delta as usize);
        } else {
            self.chat_scroll = self
                .chat_scroll
                .saturating_sub(delta.unsigned_abs() as usize);
        }
        true
    }

    fn minimap_rect(&self, inner_size: Vec2) -> (Vec2, Vec2, Vec2) {
        let outer_size = inner_size + Vec2::splat(2.0 * FRAME_EDGE);
        let outer_pos = Vec2::new(
            self.screen.x - outer_size.x - MINIMAP_MARGIN,
            MINIMAP_MARGIN,
        );
        let inner_pos = outer_pos + Vec2::splat(FRAME_EDGE);
        (outer_pos, outer_size, inner_pos)
    }

    /// The world point under the mouse on the minimap or the big map.
    pub(crate) fn minimap_point(&self) -> Option<Vec2> {
        let view = match self.hit(self.mouse)? {
            "minimap" => self.minimap_view,
            "big-map" => self.big_map_view,
            _ => return None,
        };
        Some(view.to_world(self.mouse))
    }

    /// M: shows or hides the minimap.
    pub fn toggle_minimap(&mut self) -> Hit {
        self.minimap_open = !self.minimap_open;
        Hit::Handled
    }

    /// Shift+M: the whole map over the screen, until M is let go.
    pub fn show_big_map(&mut self, shown: bool) {
        self.big_map = shown;
    }

    /// `SmallwindowBG`'s border round `size`, its meander (12 px a turn) repeated as needed.
    fn frame(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
        let Some(path) = self.picture("smallwindow_smallwindowbg", 0) else {
            return;
        };
        let Some(tex) = gfx.texture_size(path) else {
            return;
        };
        let (c, e) = (FRAME_CORNER, FRAME_EDGE);
        let far = FRAME_CONTENT - c;
        let mut part = |pos: Vec2, size: Vec2, from: Vec2| {
            let (a, b) = (from / tex, (from + size) / tex);
            f.quad(path, at + pos, size, [a.x, a.y, b.x, b.y], WHITE);
        };
        for (x, u) in [(0.0, 0.0), (size.x - c, far.x)] {
            for (y, v) in [(0.0, 0.0), (size.y - c, far.y)] {
                part(Vec2::new(x, y), Vec2::splat(c), Vec2::new(u, v));
            }
        }
        for (axis, turns) in [(Vec2::X, 360.0f32), (Vec2::Y, 216.0)] {
            let across = Vec2::ONE - axis;
            let end = size.dot(axis) - c;
            let mut from = c;
            while from < end {
                let len = turns.min(end - from);
                let band = axis * len + across * e;
                part(axis * from, band, axis * c);
                part(
                    axis * from + across * (size - e),
                    band,
                    axis * c + across * (FRAME_CONTENT - e),
                );
                from += len;
            }
        }
    }

    /// A small window: the border on its dark blue.
    pub(crate) fn small_window(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
        self.panel(gfx, f, at, size);
    }

    /// Clears the interface: what is drawn next is all that is on the screen.
    pub(crate) fn clear(&mut self, f: &mut Frame, screen: Vec2, dpi: f32) {
        (self.screen, self.scale) = (screen, dpi);
        self.pill.under = self
            .control_at(self.mouse)
            .map(|&(_, at, size, _)| (at, size));
        self.layers.clear();
        self.hot.clear();
        f.clear();
        f.snap = dpi;
    }

    /// A window drawn over the interface by another: the mouse on it is on no control under it.
    pub(crate) fn cover(&mut self, at: Vec2, size: Vec2) {
        self.hot.push(("gm".into(), at, size, false));
    }

    #[allow(clippy::too_many_arguments)]
    fn pic_button(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        key: &str,
        section: &str,
        at: Vec2,
        size: Vec2,
        on: bool,
    ) {
        if let Some(path) = self.picture(section, on as usize).map(str::to_owned) {
            self.pic(gfx, f, &path, at);
        }
        self.hot.push((key.to_string(), at, size, true));
    }

    #[allow(clippy::too_many_arguments)]
    fn minimap(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        run: bool,
        world: &World,
        hero_pos: Vec2,
        hero_route: &[Vec2],
        dpi: f32,
    ) {
        let (bg_min, bg_size) = world_rect(world);
        let inner_size = (bg_size * (MINIMAP_MAX / bg_size.max_element()))
            .round()
            .clamp(Vec2::splat(64.0), Vec2::splat(MINIMAP_MAX));
        let (outer_pos, outer_size, inner_pos) = self.minimap_rect(inner_size);

        // Walk/Run (Check40, 38 × 37) sits tightly beside the minimap when it's shown, and at the
        // top-right corner when M hides it.
        let right = if self.minimap_open {
            outer_pos.x - 6.0
        } else {
            self.screen.x - MINIMAP_MARGIN
        };
        self.pic_button(
            gfx,
            f,
            "579-4167",
            "check40",
            Vec2::new(right - 38.0, MINIMAP_MARGIN + 2.0),
            Vec2::new(38.0, 37.0),
            run,
        );
        self.title_word(
            gfx,
            f,
            data::text(if run { "gait_run" } else { "gait_walk" }),
            Vec2::new(right - 19.0, MINIMAP_MARGIN + 31.0),
            (40.0, 14.0),
            GAIT,
            dpi,
        );
        self.path_button(gfx, f, right, dpi);
        if !self.minimap_open {
            return;
        }

        let inner_max = inner_pos + inner_size;
        self.hot
            .push(("minimap-frame".into(), outer_pos, outer_size, false));
        self.hot
            .push(("minimap".into(), inner_pos, inner_size, false));

        let bg_max = bg_min + bg_size;
        // Cover the inner rect with no gaps; inner_size already matches bg_size's aspect ratio.
        let base_scale = (inner_size.x / bg_size.x).max(inner_size.y / bg_size.y);
        let zoom = MINIMAP_MAX_SCALE.powf(self.minimap_zoom as f32 / MINIMAP_MAX_ZOOM as f32);
        let scale = base_scale * zoom;
        let view = inner_size / scale;
        let desired = hero_pos - view / 2.0;
        let clamp_axis = |d: f32, lo: f32, hi: f32, span: f32, v: f32| {
            if span <= v {
                lo - (v - span) / 2.0
            } else {
                d.clamp(lo, hi - v)
            }
        };
        let origin = Vec2::new(
            clamp_axis(desired.x, bg_min.x, bg_max.x, bg_size.x, view.x),
            clamp_axis(desired.y, bg_min.y, bg_max.y, bg_size.y, view.y),
        );
        self.minimap_view = MapView {
            at: inner_pos,
            size: inner_size,
            origin,
            scale,
        };
        self.draw_map(gfx, f, self.minimap_view, world, hero_pos, hero_route);
        self.frame(gfx, f, outer_pos, outer_size);

        // Original client overlays the magnifying-glass buttons (0-1199 / 0-1200) inside the top-right.
        for (key, section, dx) in [
            ("minimap-in", "button00", -42.0),
            ("minimap-out", "button01", -22.0),
        ] {
            let held = self.down.as_deref() == Some(key);
            self.pic_button(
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

    /// The whole map, framed, as large as the screen holds and in its middle.
    fn big_map(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        world: &World,
        hero_pos: Vec2,
        hero_route: &[Vec2],
        dpi: f32,
    ) {
        let view = big_map_view(self.screen, world_rect(world));
        self.big_map_view = view;
        let (outer_pos, outer_size) = (view.at - FRAME_EDGE, view.size + 2.0 * FRAME_EDGE);
        self.hot
            .push(("minimap-frame".into(), outer_pos, outer_size, false));
        self.hot.push(("big-map".into(), view.at, view.size, false));
        self.draw_map(gfx, f, view, world, hero_pos, hero_route);
        self.landmarks(gfx, f, view, world, dpi);
        self.frame(gfx, f, outer_pos, outer_size);
    }

    /// The big map's names, each over its place; one that would cover another before it is left
    /// out.
    fn landmarks(&self, gfx: &mut Gfx, f: &mut Frame, view: MapView, world: &World, dpi: f32) {
        const EDGE: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
        let mut taken: Vec<(Vec2, Vec2)> = Vec::new();
        for (name, color, cell) in path::landmarks(world.id) {
            let gate = color == path::GATE;
            let (font, px) = if gate {
                (&self.title, 16.0)
            } else {
                (&self.font, 12.0)
            };
            let spot = view.to_screen(world.cell_to_world(cell.into())).round();
            let size = Vec2::new(font.width(&name, px), px);
            let room = (view.at + view.size - size - 4.0).max(view.at + 4.0);
            let at = (spot - Vec2::new(size.x / 2.0, size.y + 5.0)).round();
            let at = at.clamp(view.at + 4.0, room);
            let (from, to) = (at - 2.0, at + size + Vec2::new(2.0, 6.0));
            let covers = |&(a, b): &(Vec2, Vec2)| from.cmplt(b).all() && to.cmpgt(a).all();
            if taken.iter().any(covers) {
                continue;
            }
            taken.push((from, to));
            kit::fill(gfx, f, spot - 3.0, Vec2::splat(6.0), EDGE);
            kit::fill(gfx, f, spot - 2.0, Vec2::splat(4.0), color);
            for i in 0..8 {
                let off = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4) * 1.2;
                font.draw(gfx, f, &name, at + off, px, EDGE, dpi);
            }
            font.draw(gfx, f, &name, at, px, color, dpi);
        }
    }

    /// The map's ground, the hero's route, its steed and the hero in `view`, cut to its box.
    fn draw_map(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        view: MapView,
        world: &World,
        hero_pos: Vec2,
        hero_route: &[Vec2],
    ) {
        let (inner_pos, inner_size) = (view.at, view.size);
        let inner_max = inner_pos + inner_size;
        let (bg_min, bg_size) = world_rect(world);
        kit::fill(gfx, f, inner_pos, inner_size, [0.04, 0.06, 0.09, 0.85]);
        let draw_clipped = |f: &mut Frame, path: &str, p0: Vec2, size: Vec2| {
            let c0 = p0.max(inner_pos);
            let c1 = (p0 + size).min(inner_max);
            if c0.x < c1.x && c0.y < c1.y {
                let uv = [
                    (c0.x - p0.x) / size.x,
                    (c0.y - p0.y) / size.y,
                    (c1.x - p0.x) / size.x,
                    (c1.y - p0.y) / size.y,
                ];
                f.quad(path, c0, c1 - c0, uv, WHITE);
            }
        };

        if gfx.has("minimap") {
            draw_clipped(f, "minimap", view.to_screen(bg_min), bg_size * view.scale);
        }

        if let Some(&goal) = hero_route.last() {
            // A dot every 4 px back from the goal, so they stay put as the hero walks.
            let corners: Vec<Vec2> = hero_route
                .iter()
                .rev()
                .copied()
                .chain([hero_pos])
                .map(|p| view.to_screen(p))
                .collect();
            let mut gap = 0.0;
            for pair in corners.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let len = a.distance(b);
                while gap <= len {
                    let p = a.lerp(b, gap / len.max(1e-3));
                    if p.cmpge(inner_pos + 1.0).all() && p.cmple(inner_max - 1.0).all() {
                        let q = p.round();
                        kit::fill(gfx, f, q - 2.0, Vec2::splat(4.0), [0.0, 0.0, 0.0, 0.5]);
                        kit::fill(gfx, f, q - 1.0, Vec2::splat(2.0), [1.0, 0.88, 0.25, 0.95]);
                    }
                    gap += 4.0;
                }
                gap -= len;
            }
            let p = view.to_screen(goal);
            if p.cmpge(inner_pos + 2.0).all() && p.cmple(inner_max - 2.0).all() {
                let q = p.round();
                kit::fill(gfx, f, q - 3.0, Vec2::splat(6.0), [0.0, 0.0, 0.0, 0.8]);
                kit::fill(gfx, f, q - 2.0, Vec2::splat(4.0), [1.0, 0.35, 0.15, 1.0]);
            }
        }

        if let Some(at) = self.steed_mark {
            let p = view.to_screen(at);
            if p.cmpge(inner_pos + 3.0).all() && p.cmple(inner_max - 3.0).all() {
                let q = p.round();
                kit::fill(gfx, f, q - 4.0, Vec2::splat(8.0), [0.0, 0.0, 0.0, 0.8]);
                kit::fill(gfx, f, q - 3.0, Vec2::splat(6.0), [0.95, 0.95, 0.95, 1.0]);
            }
        }

        for mate in &self.team_states {
            if mate.map != world.id || mate.id == self.team_self {
                continue;
            }
            let p = view.to_screen(world.cell_to_world(mate.cell.into()));
            if p.cmpge(inner_pos + 3.0).all() && p.cmple(inner_max - 3.0).all() {
                let q = p.round();
                kit::fill(gfx, f, q - 4.0, Vec2::splat(8.0), [0.0, 0.0, 0.0, 0.8]);
                kit::fill(gfx, f, q - 3.0, Vec2::splat(6.0), TEAMMATE);
            }
        }

        if let Some(path) = self.hero_icon.as_deref()
            && let Some(size) = gfx.texture_size(path)
        {
            let size = if view == self.big_map_view {
                size * 2.0
            } else {
                size
            };
            draw_clipped(
                f,
                path,
                (view.to_screen(hero_pos) - size / 2.0).round(),
                size,
            );
        }
    }

    /// The character page: `Dialog7`'s lines and its box, with the tree's points.
    fn role(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        let Some(at) = self.at("0-132") else { return };
        let right = at.x + self.size("0-132").x - 12.0;
        let level = hero.level.to_string();
        let exp = percent(hero.exp_ratio() * 100.0);
        let pk = hero.infamy.points.to_string();
        let lines = [
            (data::text("role_name"), hero.name.as_str()),
            (data::text("role_level"), level.as_str()),
            (data::text("role_exp"), exp.as_str()),
            (
                data::text("role_class"),
                self.profession_name(hero.profession),
            ),
            (data::text("role_pk"), pk.as_str()),
            (
                data::text("role_spouse"),
                hero.spouse.as_deref().unwrap_or("—"),
            ),
            (
                data::text("role_title"),
                self.nobility.title(hero.body <= 2),
            ),
        ];
        for (i, (label, value)) in lines.iter().enumerate() {
            kit::line(
                gfx,
                f,
                &self.font,
                at + Vec2::new(12.0, 14.0 + i as f32 * 30.0),
                right,
                label,
                value,
                dpi,
            );
        }
        // Where the attribute points were: the passive tree's.
        let (box_at, box_size) = (
            at + Vec2::new(8.0, 222.0),
            Vec2::new(self.size("0-132").x - 16.0, 36.0),
        );
        kit::inset(gfx, f, box_at, box_size);
        let left = hero.tree.left(hero.profession.0).to_string();
        let p = box_at + Vec2::new(10.0, 12.0);
        kit::line(
            gfx,
            f,
            &self.font,
            p,
            box_at.x + box_size.x - 10.0,
            data::text("tree_points"),
            &left,
            dpi,
        );
    }

    fn attributes(&mut self, gfx: &mut Gfx, f: &mut Frame, stats: &Stats, dpi: f32) {
        if let Some(at) = self.at("0-451") {
            let size = Vec2::new(PANEL_SIZE.x, ATTR_H);
            self.panel(gfx, f, at, size);
            for y in ATTR_RULES {
                let (at, size) =
                    f.snap_rect(at + Vec2::new(11.0, y), Vec2::new(size.x - 22.0, 1.0));
                kit::fill(gfx, f, at, size, RULE);
            }
        }
        self.hot.push((
            "0-451".into(),
            self.at("0-451").unwrap_or_default(),
            self.size("0-451"),
            false,
        ));
        self.button(gfx, f, "451-1180", "public_closesignbtn");
        let n = |v: u32| data::number(v);
        let worn: Vec<&Item> = self.worn_items().collect();
        let gift = |g| {
            let v = self.subclasses.gift(g) as i32 + self.held_tree.gift(g, worn.iter().copied());
            percent(v as f32)
        };
        let sections: [(&str, Vec<(&str, String)>); 3] = [
            (
                "451-3038",
                vec![
                    (data::text("stat_hp"), n(stats.max_hp)),
                    (data::text("stat_mp"), n(stats.max_mp)),
                ],
            ),
            (
                "451-3039",
                vec![
                    (
                        data::text("stat_attack"),
                        format!("{}-{}", n(stats.min_attack), n(stats.max_attack)),
                    ),
                    (data::text("stat_defense"), n(stats.defense)),
                    (data::text("stat_magic_attack"), n(stats.magic_attack)),
                    (data::text("stat_magic_defense"), n(stats.magic_defense)),
                    (data::text("stat_dodge"), n(stats.dodge)),
                    (data::text("stat_accuracy"), gift(Gift::Accuracy)),
                    (data::text("stat_critical"), gift(Gift::CriticalStrike)),
                    (
                        data::text("stat_magic_critical"),
                        gift(Gift::SkillCriticalStrike),
                    ),
                    (data::text("stat_immunity"), gift(Gift::Immunity)),
                    (data::text("stat_penetration"), gift(Gift::Penetration)),
                    (data::text("stat_armor_piercing"), gift(Gift::ArmorPiercing)),
                    (data::text("stat_block"), gift(Gift::Block)),
                    (data::text("stat_detoxication"), gift(Gift::Detoxication)),
                    (data::text("stat_life_leech"), gift(Gift::LifeLeech)),
                ],
            ),
            (
                "451-3040",
                vec![
                    (
                        data::text("stat_damage_reduction"),
                        gift(Gift::DamageReduction),
                    ),
                    (
                        data::text("stat_magic_damage_reduction"),
                        gift(Gift::MagicDamageReduction),
                    ),
                ],
            ),
        ];
        let right = self.at("0-451").map_or(0.0, |a| a.x + 204.0 - 14.0);
        for (key, lines) in sections {
            let Some(at) = self.at(key) else { continue };
            for (i, (label, value)) in lines.iter().enumerate() {
                kit::line(
                    gfx,
                    f,
                    &self.font,
                    at + Vec2::new(0.0, i as f32 * LINE),
                    right,
                    label,
                    value,
                    dpi,
                );
            }
        }
    }

    /// A window of ours, the blue one's frame round its plain ground, at any size.
    fn panel(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
        if gfx.texture_size(PANEL).is_none() {
            return;
        }
        let quad = |f: &mut Frame, pos: Vec2, size: Vec2, from: Vec2, span: Vec2| {
            let (a, b) = (from / PANEL_SIZE, (from + span) / PANEL_SIZE);
            f.quad(PANEL, at + pos, size, [a.x, a.y, b.x, b.y], WHITE);
        };
        let [left, top, right, bottom] = PANEL_CORNER;
        let far = size - Vec2::new(right, bottom);
        let from_far = PANEL_SIZE - Vec2::new(right, bottom);
        let middle = far - Vec2::new(left, top);
        quad(
            f,
            Vec2::splat(PANEL_EDGE),
            size - 2.0 * PANEL_EDGE,
            Vec2::new(left, top),
            from_far - Vec2::new(left, top),
        );
        for (y, v, h) in [(0.0, 0.0, top), (far.y, from_far.y, bottom)] {
            for (x, u, w) in [(0.0, 0.0, left), (far.x, from_far.x, right)] {
                let size = Vec2::new(w, h);
                quad(f, Vec2::new(x, y), size, Vec2::new(u, v), size);
            }
        }
        // Whole turns, each a little longer or shorter so they fill the edge.
        let turns = (middle.x / PANEL_TURN.x).round().max(1.0);
        let turn = middle.x / turns;
        for i in 0..turns as u32 {
            let x = left + i as f32 * turn;
            for (y, v, h) in [(0.0, 0.0, top), (far.y, from_far.y, bottom)] {
                quad(
                    f,
                    Vec2::new(x, y),
                    Vec2::new(turn, h),
                    Vec2::new(PANEL_FROM.x, v),
                    Vec2::new(PANEL_TURN.x, h),
                );
            }
        }
        let turns = (middle.y / PANEL_TURN.y).round().max(1.0);
        let turn = middle.y / turns;
        let mut done = 0.0;
        while done < turns {
            let n = PANEL_TURNS.min(turns - done);
            let y = top + done * turn;
            for (x, u, w) in [(0.0, 0.0, left), (far.x, from_far.x, right)] {
                quad(
                    f,
                    Vec2::new(x, y),
                    Vec2::new(w, n * turn),
                    Vec2::new(u, PANEL_FROM.y),
                    Vec2::new(w, n * PANEL_TURN.y),
                );
            }
            done += n;
        }
    }

    /// The character window and the title on its plate.
    fn sheet_window(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, title: &str, dpi: f32) {
        if gfx.texture_size(SHEET).is_none() {
            return;
        }
        f.quad(SHEET, at, SHEET_SIZE, [0.0, 0.0, 1.0, 1.0], WHITE);
        let (plate, room) = SHEET_PLATE;
        let px = self.title.fit(title, room.x, 13.0);
        let middle = at + plate + room / 2.0;
        let at = f.snap_point(middle - self.title.ink_center(title, px, dpi));
        self.title.draw(gfx, f, title, at, px, kit::BRASS, dpi);
    }

    /// Items on display use their own models when available, otherwise their cropped icons.
    fn load_meshes(&mut self, gfx: &mut Gfx, models: (&Vfs, &RoleDb)) {
        let ids: Vec<u32> = self
            .inv
            .bag
            .iter()
            .chain(&self.inv.worn)
            .chain(&self.inv.alt)
            .flatten()
            .map(|s| s.id)
            .chain(
                self.bank
                    .iter()
                    .flat_map(|b| b.data.tabs[b.tab].slots.iter().flatten().map(|s| s[0])),
            )
            .chain(
                self.view_equip
                    .iter()
                    .flat_map(|v| v.inv.worn.iter().flatten().map(|s| s.id)),
            )
            .chain(
                self.trade
                    .iter()
                    .flat_map(|t| t.theirs.iter().map(|(_, s)| s.id)),
            )
            .chain(self.shop.iter().flat_map(|shop| {
                shop.pages[shop.page]
                    .iter()
                    .map(|&(_, idx)| shop.items[idx])
            }))
            .collect();
        for &id in &ids {
            let Some((_, _, ani)) = quality(id) else {
                continue;
            };
            let shape = rules::gear::size(id);
            let frames = self.slot_fx.get(ani).cloned().unwrap_or_default();
            for (i, path) in frames.iter().enumerate() {
                if self.glows.insert((ani, shape, i))
                    && let Some(img) = models.0.picture(path)
                {
                    gfx.upload(&glow_key(ani, shape, i), &quality_glow(&img, shape));
                }
            }
        }
        for id in ids {
            // A garment shows its own icon; only one the client has none for, its model.
            let iconed =
                Gear::of(id) == Some(Gear::Garment) && self.icons.len_of(&format!("item{id}")) > 0;
            let mesh = self.item_meshes.entry(id).or_insert_with(|| {
                (!iconed)
                    .then(|| ItemMesh::load(models.0, models.1, id))
                    .flatten()
            });
            if mesh.is_none()
                && let Some(path) = self.icon(id).map(str::to_owned)
                && !self.icon_crops.contains_key(&path)
            {
                let crop = models
                    .0
                    .picture(&path)
                    .map_or([0.0, 0.0, 1.0, 1.0], |img| opaque_bounds(&img));
                self.icon_crops.insert(path, crop);
            }
        }
    }

    /// Dialog12's first slot is 40 × 40 at (28, 28). Compress the bevel to a
    /// hairline and stretch only the blue interior across a multi-cell item.
    fn item_well(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2) {
        let Some(path) = self
            .controls
            .get("0-153")
            .and_then(|c| c.ani.as_deref())
            .and_then(|a| self.picture(a, 0))
        else {
            return;
        };
        let Some(tex) = gfx.texture_size(path) else {
            return;
        };
        let line = f.hairline();
        let cuts = |len: f32| {
            [
                (0.0, line, 28.0, 32.0),
                (line, len - 2.0 * line, 32.0, 64.0),
                (len - line, line, 64.0, 68.0),
            ]
        };
        for (y, h, v0, v1) in cuts(size.y) {
            for (x, w, u0, u1) in cuts(size.x) {
                f.quad(
                    path,
                    at + Vec2::new(x, y),
                    Vec2::new(w, h),
                    [u0 / tex.x, v0 / tex.y, u1 / tex.x, v1 / tex.y],
                    WHITE,
                );
            }
        }
    }

    fn drop_preview(gfx: &mut Gfx, f: &mut Frame, at: Vec2, size: Vec2, color: [f32; 4]) {
        let (at, size) = grid_rect(f, at, size);
        kit::fill(gfx, f, at, size, color);
        let [r, g, b, _] = color;
        kit::outline(gfx, f, at, size, [r, g, b, 1.0]);
    }

    fn draw_level_orb(&self, gfx: &mut Gfx, f: &mut Frame, at: Vec2, level: u32) {
        // CDlgQuery::ShowBattleLevel uses 64 px CountB quads at (0.3, 0.25).
        // Narrow three digits to stay inside the badge's 34 px rim.
        let level = level.to_string();
        let scale = if level.len() == 3 { 0.275 } else { 0.33 };
        let size = Vec2::new(64.0 * scale, 18.0);
        let step = 40.0 * scale;
        let centre = at + Vec2::new(30.0, 32.0);
        let mut pos = centre - size / 2.0;
        pos.x -= step * (level.len() - 1) as f32 / 2.0;
        for digit in level.chars() {
            let path = format!("c3/effect/countb/countb{digit}.dds");
            if gfx.texture_size(&path).is_some() {
                f.sprite(&path, pos, size);
            }
            pos.x += step;
        }
    }

    fn draw_sheet(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, stats: &Stats, dpi: f32) {
        if let Some(page) = self.sheet {
            if let Some(at) = self.at("0-131") {
                let title = match page {
                    Page::Role => data::text("page_role"),
                    Page::Equipment => data::text("page_equipment"),
                    Page::Alternate => data::text("page_alternate"),
                };
                self.sheet_window(gfx, f, at, title, dpi);
                self.hot
                    .push(("0-131".into(), at, self.size("0-131"), false));
                self.draw_level_orb(gfx, f, at, hero.level);
            }
            self.control_as(gfx, f, "131-1504", Some("check61"), page == Page::Role);
            self.control_as(gfx, f, "131-1506", Some("check64"), page == Page::Equipment);
            self.control_as(
                gfx,
                f,
                "131-1030",
                Some("swapuse_standbybtn"),
                page == Page::Alternate,
            );
            self.control_as(gfx, f, "131-1028", Some("check65"), self.tree.is_some());
            self.control_as(
                gfx,
                f,
                "131-3009",
                Some("fitwork_queryfitworkbtn"),
                self.subclass,
            );
            self.button(gfx, f, "131-1027", "public_closesignbtn");
            if self.attributes_open && matches!(page, Page::Equipment | Page::Alternate) {
                self.attributes(gfx, f, stats, dpi);
            }
            match page {
                Page::Role => self.role(gfx, f, hero, dpi),
                Page::Equipment => self.equipment(gfx, f, hero, false),
                Page::Alternate => self.equipment(gfx, f, hero, true),
            }
        }
    }

    /// An equipment page: a slot for each piece of the main set, or of the alternate set with
    /// the button that switches sets, as big as it is in the bag.
    fn equipment(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, alt: bool) {
        let Some(page) = self.at(gear_page(alt)) else {
            return;
        };
        for (i, &(gear, [x, y, w, h])) in DOLL.iter().enumerate() {
            if alt && !rules::gear::ALT_GEAR.contains(&gear) {
                continue;
            }
            let spot = if alt {
                Spot::Alt(gear)
            } else {
                Spot::Worn(gear)
            };
            let (pos, size) = (page + Vec2::new(x, y), Vec2::new(w, h) * DOLL_GRID);
            self.hot.push((format!("gear-slot {i}"), pos, size, false));
            let line = f.hairline();
            let (pos, size) = f.snap_rect(pos, size);
            let inner = size - line;
            kit::fill(gfx, f, pos, size, BLACK);
            self.item_well(gfx, f, pos, inner);
            for col in 1..w as usize {
                let at = f.snap_point(pos + Vec2::X * (col as f32 * DOLL_GRID)) - Vec2::X * line;
                kit::fill(gfx, f, at, Vec2::new(line, inner.y), [0., 0., 0., 0.65]);
            }
            for row in 1..h as usize {
                let at = f.snap_point(pos + Vec2::Y * (row as f32 * DOLL_GRID)) - Vec2::Y * line;
                kit::fill(gfx, f, at, Vec2::new(inner.x, line), [0., 0., 0., 0.65]);
            }
            if self.drag != Some(spot)
                && let Some(stack) = self.inv.get(spot)
            {
                let (iw, ih) = rules::gear::size(stack.id);
                let (iw, ih) = (iw.min(w as usize), ih.min(h as usize));
                let (col, row) = self.gear_cell(i, spot, stack.id);
                let (item_pos, item_size) = f.snap_rect(
                    pos + Vec2::new(col as f32, row as f32) * DOLL_GRID,
                    Vec2::new(iw as f32, ih as f32) * DOLL_GRID,
                );
                let item_inner = item_size - line;
                self.hot
                    .push((format!("gear {i}"), item_pos, item_size, false));
                let hovered = !self.dragging() && self.spot_at(self.mouse) == Some(spot);
                self.item_well(gfx, f, item_pos, item_inner);
                self.framed_item(gfx, f, stack, item_pos, item_inner, hovered);
            } else {
                engraving(gfx, f, gear, pos, inner);
            }
            if let Some(from) = self.drag
                && let Some(stack) = self.inv.get(from)
                && (from == spot || {
                    let mut next = self.inv;
                    next.swap(hero.profession, hero.level, hero.body, from, spot)
                })
            {
                if self.gear_slot_index_at(self.mouse) == Some(i) {
                    let (iw, ih) = rules::gear::size(stack.id);
                    let (iw, ih) = (iw.min(w as usize), ih.min(h as usize));
                    let (col, row) =
                        self.grid_cell_at(stack.id, pos, DOLL_GRID, w as usize, h as usize);
                    let (drop_pos, drop_size) = f.snap_rect(
                        pos + Vec2::new(col as f32, row as f32) * DOLL_GRID,
                        Vec2::new(iw as f32, ih as f32) * DOLL_GRID,
                    );
                    Self::drop_preview(gfx, f, drop_pos, drop_size, FITS);
                } else if from != spot {
                    Self::drop_preview(gfx, f, pos, size, FITS);
                }
            }
        }
        if alt {
            // `CDlgSubWeapon::OnRefreshWindow`: the picture by the set worn.
            let section = if self.inv.alt_on {
                "swapuse_swapmainsbtn"
            } else {
                "swapuse_usemainsbtn"
            };
            self.button(gfx, f, "428-1681", section);
        }
    }

    fn item_grid(&self, gfx: &mut Gfx, f: &mut Frame, grid: Vec2, columns: usize, rows: usize) {
        let size = Vec2::new(columns as f32, rows as f32) * GRID;
        let line = f.hairline();
        let (at, size) = f.snap_rect(grid, size);
        kit::fill(gfx, f, at - line, size + line, BLACK);
        for cell in 0..columns * rows {
            let pos = grid + cell_pos(cell, columns) * GRID;
            let (pos, size) = grid_rect(f, pos, Vec2::splat(GRID));
            self.item_well(gfx, f, pos, size);
        }
    }

    fn grid_item(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        stack: Stack,
        pos: Vec2,
        size: Vec2,
        hovered: bool,
    ) {
        let (pos, size) = grid_rect(f, pos, size);
        self.item_well(gfx, f, pos, size);
        let (profession, level, body) = self.wearer;
        let fits = |gear| {
            rules::gear::can_equip(profession, level, stack.id, gear)
                && rules::gear::cut_for(stack.id, body)
        };
        self.framed_item(gfx, f, stack, pos, size, hovered);
        if Gear::of(stack.id).is_some_and(|gear| !fits(gear)) {
            kit::fill(gfx, f, pos, size, UNFIT);
        }
    }

    fn framed_item(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        stack: Stack,
        pos: Vec2,
        size: Vec2,
        hovered: bool,
    ) {
        let mut rim = quality(stack.id).map_or([0.14, 0.23, 0.29, 1.0], |(_, color, _)| color);
        if hovered {
            rim = kit::BRASS;
            kit::fill(gfx, f, pos, size, [1.0, 0.74, 0.32, 0.12]);
        }
        self.item_cell(gfx, f, stack, pos, size);
        kit::outline(gfx, f, pos, size, rim);
    }

    /// The bag: its grid, the items over it, and the silver.
    fn bag_window(&mut self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        let Some(at) = self.at("0-153") else { return };
        let size = self.size("0-153");
        self.panel(gfx, f, at, size);
        self.hot.push(("0-153".into(), at, size, false));
        let close = self.size("131-1027");
        let held = self.down.as_deref() == Some("153-close");
        let close_at = at + Vec2::new(10.0, 9.0);
        self.pic_button(
            gfx,
            f,
            "153-close",
            "public_closesignbtn",
            close_at,
            close,
            held,
        );

        let grid = at + GRID_AT;
        self.grid_at = grid;
        self.item_grid(gfx, f, grid, COLUMNS, ROWS_BAG);
        for cell in 0..BAG {
            let pos = grid + cell_pos(cell, COLUMNS) * GRID;
            self.hot
                .push((format!("bag {cell}"), pos, Vec2::splat(GRID), false));
        }
        let hovered = self.spot_at(self.mouse);
        for i in 0..BAG {
            let Some(stack) = self.inv.bag[i] else {
                continue;
            };
            if self.drag == Some(Spot::Bag(i)) || self.offered(i) {
                continue;
            }
            let (pos, size) = (grid + cell_pos(i, COLUMNS) * GRID, footprint(stack.id));
            self.grid_item(
                gfx,
                f,
                stack,
                pos,
                size,
                !self.dragging() && hovered == Some(Spot::Bag(i)),
            );
            if self.booth_locked(net::BankSlot::Bag(i)) || self.blessing(i) {
                let (lp, ls) = grid_rect(f, pos, size);
                kit::fill(gfx, f, lp, ls, [0.0, 0.0, 0.0, 0.45]);
                kit::outline(gfx, f, lp, ls, kit::BRASS);
            }
        }
        if let Some(stack) = self
            .booth_drag()
            .or_else(|| self.bank_drag())
            .or_else(|| self.drag.and_then(|spot| self.inv.get(spot)))
            && self.hit(self.mouse).is_some_and(|k| k.starts_with("bag "))
        {
            let cell = self.drop_cell(stack.id);
            let skip = match self.drag {
                Some(Spot::Bag(i)) => Some(i),
                _ => None,
            };
            let can_swap = |from| {
                let mut next = self.inv;
                next.swap(
                    hero.profession,
                    hero.level,
                    hero.body,
                    from,
                    Spot::Bag(cell),
                )
            };
            let color = match self.inv.under(cell, stack.id, skip).as_deref() {
                Some([]) => FITS,
                Some([_]) if self.drag.is_some_and(can_swap) => SWAPS,
                _ => BLOCKED,
            };
            let pos = grid + cell_pos(cell, COLUMNS) * GRID;
            Self::drop_preview(gfx, f, pos, footprint(stack.id), color);
        }
        let line = grid + Vec2::new(0.0, ROWS_BAG as f32 * GRID + 10.0);
        Self::art(gfx, f, "silver", line, Vec2::new(38.0, 19.0));
        let amount = data::number(self.silver);
        let at = line + Vec2::new(44.0, 3.0);
        self.font.draw(gfx, f, &amount, at, PX, WHITE, dpi);
        let right = line + Vec2::new(COLUMNS as f32 * GRID - arena::SMALL.x, -2.0);
        let look = if self.bag_in_use() {
            Look::Off
        } else {
            Look::Up
        };
        let place = (right, arena::SMALL);
        self.word_button(gfx, f, "bag-tidy", place, data::text("bag_tidy"), look, dpi);
    }

    /// Whether another window counts on where things in the bag lie.
    fn bag_in_use(&self) -> bool {
        (0..BAG).any(|i| {
            self.offered(i) || self.blessing(i) || self.booth_locked(net::BankSlot::Bag(i))
        })
    }

    /// An item where it lies: in its quality's colour, its picture and count.
    fn item_cell(&mut self, gfx: &mut Gfx, f: &mut Frame, stack: Stack, at: Vec2, size: Vec2) {
        if let Some((_, _, ani)) = quality(stack.id)
            && let Some(frames) = self.slot_fx.get(ani).filter(|f| !f.is_empty())
        {
            let key = glow_key(
                ani,
                rules::gear::size(stack.id),
                (self.clock / 100.0) as usize % frames.len(),
            );
            if gfx.has(&key) {
                f.quad(
                    &key,
                    at,
                    size,
                    [0.0, 0.0, 1.0, 1.0],
                    [1.0, 1.0, 1.0, QUALITY_GLOW],
                );
            }
        }
        self.item_picture(gfx, f, stack.id, at, size, 0.0);
        self.stack_count(gfx, f, stack, at + size);
    }

    /// An item's own model as large as fits in the box, or its icon.
    fn item_picture(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        id: u32,
        at: Vec2,
        size: Vec2,
        depth: f32,
    ) {
        if let Some(Some(mesh)) = self.item_meshes.get(&id) {
            let pad = Vec2::splat(ITEM_PAD);
            let look = *gfx.look();
            mesh.build(
                at + pad,
                size - 2.0 * pad,
                &look,
                &mut f.role.vertices,
                &mut f.role.indices,
                &mut f.role.batches,
            );
            for b in &f.role.batches {
                gfx.texture_size(&b.texture);
            }
            f.take_role(depth);
            return;
        }
        let Some(path) = self.icon(id) else { return };
        let Some(tex) = gfx.texture_size(path) else {
            return;
        };
        let uv = self
            .icon_crops
            .get(path)
            .copied()
            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let picture = Vec2::new(uv[2] - uv[0], uv[3] - uv[1]) * tex;
        let room = size - 2.0 * ITEM_PAD;
        if is_arrow(id) {
            let shown = room - Vec2::new(0.0, 2.0 * ARROW_MARGIN);
            f.quad(
                path,
                f.snap_point(at + (size - shown) / 2.0),
                shown,
                uv,
                WHITE,
            );
            return;
        }
        let fit = room / picture;
        // The axis the picture runs off when zoomed, and how far it zooms.
        let (long, short) = if fit.x < fit.y { (0, 1) } else { (1, 0) };
        let mismatch = fit[short] / fit[long];
        let long_box = room.max_element() > room.min_element() * 1.2;
        let zoom = if long_box && mismatch > ICON_ZOOM_FROM {
            mismatch.min(1.0 / (1.0 - ICON_CUT))
        } else {
            1.0
        };
        let shown = picture * fit[long] * zoom;
        let mut seen = shown;
        seen[long] = shown[long].min(room[long]);
        let pos = f.snap_point(at + (size - seen) / 2.0);
        let kept = seen[long] / shown[long];
        let (u0, u1) = (
            uv[long] + (uv[long + 2] - uv[long]) * (1.0 - kept) / 2.0,
            uv[long + 2] - (uv[long + 2] - uv[long]) * (1.0 - kept) / 2.0,
        );
        // Where it runs off, it fades out over `ICON_FADE` px in 1 px steps.
        let fade = if zoom > 1.0 { ICON_FADE } else { 0.0 };
        let steps = fade as usize;
        let mut band = |from: f32, to: f32, alpha: f32| {
            let (mut p, mut s, mut t) = (pos, seen, uv);
            p[long] += from;
            s[long] = to - from;
            t[long] = u0 + (u1 - u0) * from / seen[long];
            t[long + 2] = u0 + (u1 - u0) * to / seen[long];
            f.quad(path, p, s, t, [1.0, 1.0, 1.0, alpha]);
        };
        band(fade, seen[long] - fade, 1.0);
        for k in 0..steps {
            let (a, k) = ((k as f32 + 0.5) / fade, k as f32);
            band(k, k + 1.0, a);
            band(seen[long] - k - 1.0, seen[long] - k, a);
        }
    }

    /// The bag cell an item dragged at the mouse would take as its top left: the one that
    /// centres it on the mouse, kept in the bag.
    fn drop_cell(&self, id: u32) -> usize {
        self.grid_drop(id, self.grid_at, COLUMNS, ROWS_BAG)
    }

    fn grid_cell_at(
        &self,
        id: u32,
        grid: Vec2,
        step: f32,
        cols: usize,
        rows: usize,
    ) -> (usize, usize) {
        let (w, h) = rules::gear::size(id);
        let (w, h) = (w.min(cols), h.min(rows));
        let p = (self.mouse - grid) / step - Vec2::new(w as f32, h as f32) / 2.0 + 0.5;
        let col = (p.x.floor().max(0.0) as usize).min(cols - w);
        let row = (p.y.floor().max(0.0) as usize).min(rows - h);
        (col, row)
    }

    fn grid_drop(&self, id: u32, grid: Vec2, cols: usize, rows: usize) -> usize {
        let (col, row) = self.grid_cell_at(id, grid, GRID, cols, rows);
        row * cols + col
    }

    fn gear_cell(&self, i: usize, spot: Spot, id: u32) -> (usize, usize) {
        let Some(&(gear, _)) = DOLL.get(i) else {
            return (0, 0);
        };
        let pos = match spot {
            Spot::Alt(_) => self.alt_pos[gear as usize],
            Spot::Worn(_) => self.worn_pos[gear as usize],
            Spot::Bag(_) => [0, 0],
        };
        let [col, row] = rules::gear::clamp_gear_pos(gear, id, pos);
        (col as usize, row as usize)
    }

    fn set_gear_cell(&mut self, spot: Spot, cell: (usize, usize)) {
        let (arr, gear) = match spot {
            Spot::Worn(g) => (&mut self.worn_pos, g),
            Spot::Alt(g) => (&mut self.alt_pos, g),
            Spot::Bag(_) => return,
        };
        arr[gear as usize] = [cell.0 as u8, cell.1 as u8];
    }

    fn gear_slot_index_at(&self, p: Vec2) -> Option<usize> {
        let key = self.hit(p)?;
        key.strip_prefix("gear ")
            .or_else(|| key.strip_prefix("gear-slot "))?
            .parse()
            .ok()
    }

    fn gear_drop_cell(&self, i: usize, id: u32) -> Option<(usize, usize)> {
        let alt = self.sheet == Some(Page::Alternate);
        let page = self.at(gear_page(alt))?;
        let &(_, [x, y, sw, sh]) = DOLL.get(i)?;
        Some(self.grid_cell_at(
            id,
            page + Vec2::new(x, y),
            DOLL_GRID,
            sw as usize,
            sh as usize,
        ))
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

    /// `GameShow`'s line at the top left: its yellow, shadowed, on a dim strip to read on any ground.
    pub fn status_line(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        cell: IVec2,
        ping: Option<u32>,
        fps: u32,
        dpi: f32,
    ) {
        let ping = ping.map_or("–".into(), |ms| format!("{ms} ms"));
        let s = [format!("{},{}", cell.x, cell.y), ping, fps.to_string()]
            .iter()
            .fold(data::text("status_line").to_owned(), |s, part| {
                s.replacen("%s", part, 1)
            });
        let at = Vec2::new(5.0, 2.0);
        let width = self.font.width(&s, PX);
        crate::kit::fill(
            gfx,
            f,
            Vec2::ZERO,
            Vec2::new(at.x * 2.0 + width + 1.0, at.y * 2.0 + PX + 3.0),
            [0.0, 0.0, 0.0, 0.8],
        );
        self.font.draw(gfx, f, &s, at + Vec2::ONE, PX, BLACK, dpi);
        self.font.draw(gfx, f, &s, at, PX, MSG_BODY, dpi);
    }

    /// A role's name (`CPlayer::ShowName`): its top centred on `top`, shadowed 1 px down right.
    #[allow(clippy::too_many_arguments)]
    pub fn role_name(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        text: &str,
        color: [f32; 4],
        shadow: [f32; 4],
        top: Vec2,
        dpi: f32,
    ) {
        let half = (self.font.width(text, PX) * dpi / 2.0).round() / dpi;
        let at = Vec2::new(top.x - half, top.y);
        let drop = Vec2::splat(dpi.round().max(1.0) / dpi);
        self.font.draw(gfx, f, text, at + drop, PX, shadow, dpi);
        self.font.draw(gfx, f, text, at, PX, color, dpi);
    }

    /// `CPlayer::ShowInfo`: player avatar to the left of the name when hovered (never NPCs).
    pub fn role_face(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        text: &str,
        body: u32,
        face: u16,
        top: Vec2,
        scale: f32,
        dpi: f32,
    ) {
        let path = profile::face(body, face);
        if gfx.texture_size(&path).is_none() {
            return;
        }
        let half = (self.font.width(text, PX) * dpi / 2.0).round() / dpi;
        let size = (Vec2::splat(32.0) * scale).round() / dpi;
        let gap = (4.0 * scale).round() / dpi;
        let at = Vec2::new(top.x - half - gap - size.x, top.y - (size.y - PX) * 0.5);
        f.sprite(&path, at, size);
    }

    /// `C2DMapItem::Show`: each item's name centred on its `top` in quality colour
    /// (`CItem::GetTipNameColor`) or `0xffff00`, outlined 1 px in black so every rarity stays
    /// readable on bright floors. One that would lie on another goes over it; the one under the
    /// mouse stands on a plate, over the others.
    pub fn ground_labels(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        mut tags: Vec<(u32, Vec2, bool)>,
        line: f32,
        dpi: f32,
    ) {
        tags.sort_by(|a, b| b.1.y.total_cmp(&a.1.y));
        let mut laid: Vec<(Vec2, Vec2)> = Vec::new();
        let mut names = Vec::new();
        for (id, top, lit) in tags {
            let Some(item) = data::get().item(id) else {
                continue;
            };
            let width = self.font.width(&item.name, PX);
            let mut at = Vec2::new(top.x - (width * dpi / 2.0).round() / dpi, top.y);
            let size = Vec2::new(width + 4.0, line);
            while let Some((other, _)) = laid.iter().find(|&&(other, wide)| {
                at.cmplt(other + wide - 0.01).all() && other.cmplt(at + size - 0.01).all()
            }) {
                at.y = other.y - line;
            }
            laid.push((at, size));
            names.push((id, &item.name, at, size, lit));
        }
        names.sort_by_key(|n| n.4);
        for (id, name, at, size, lit) in names {
            let color = quality(id).map_or(MSG_BODY, |(_, color, _)| color);
            if lit {
                let plate = (at - Vec2::new(5.0, 3.0), size + Vec2::new(6.0, 5.0));
                kit::fill(gfx, f, plate.0, plate.1, [0.0, 0.0, 0.0, 0.7]);
            }
            let px = dpi.round().max(1.0) / dpi;
            for off in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                self.font.draw(gfx, f, name, at + off * px, PX, BLACK, dpi);
            }
            self.font.draw(gfx, f, name, at, PX, color, dpi);
        }
    }

    pub fn over_ui(&self) -> bool {
        self.hit(self.mouse).is_some()
    }

    /// The spell on the skill row or item bar key under the mouse.
    pub fn hovered_spell(&self) -> Option<u32> {
        let key = self.hit(self.mouse)?;
        if let Some(k) = key.strip_prefix("quick ") {
            return self.quick[k.parse::<usize>().ok()?];
        }
        match self.bar.slots[key.strip_prefix("bar ")?.parse::<usize>().ok()?] {
            Some(bar::Quick::Skill(id)) => Some(id),
            _ => None,
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
            || self.held.is_some()
            || self.bar.held.is_some()
            || self.bank_drag().is_some()
            || self.booth_drag().is_some()
    }

    /// The spell under the mouse: on the skill row, the item bar or a slot's chooser.
    fn spell_under_mouse(&self, hero: &Hero) -> Option<Skill> {
        let id = if let Some(bar::Quick::Skill(id)) = self.bar_under_mouse() {
            id
        } else {
            match self.hit(self.mouse)?.split_once(' ')? {
                // The list to choose from stands where the tip would.
                ("quick", _) if self.chooser.is_some() => return None,
                ("quick", k) => self.quick[k.parse::<usize>().ok()?]?,
                ("spell" | "choose" | "xp", id) => id.parse().ok()?,
                _ => return None,
            }
        };
        hero.skills.iter().find(|s| s.id == id).copied()
    }

    /// `CMyShellDlg::ShowMagicTip`: its name, its level line and what it does; the passive
    /// tree raises it.
    fn magic_tip(&self, gfx: &mut Gfx, f: &mut Frame, skill: Skill, dpi: f32) {
        let Some((magic, rank)) = self
            .magics
            .get(&skill.id)
            .and_then(|m| Some((m, m.ranks.get(skill.level)?)))
        else {
            return;
        };
        let level = data::text("skill_level").replace("%s", &(skill.level + 1).to_string());
        let lines = [
            magic.name.clone(),
            level,
            crate::skill::price(magic, rank),
            rank.desc_ex.clone(),
        ];
        self.text_tip(gfx, f, &lines, dpi);
    }

    /// `CMyShellDlg::ShowMagicTip`'s box: wrapped lines under a yellow name, above the mouse.
    fn text_tip(&self, gfx: &mut Gfx, f: &mut Frame, lines: &[String], dpi: f32) {
        let titled = lines.len() > 1;
        let lines: Vec<(String, [f32; 4])> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| !line.is_empty())
            .flat_map(|(i, line)| {
                let color = if titled && i == 0 { MSG_BODY } else { WHITE };
                let wrapped = self.font.wrap(line, MAGIC_TIP_WRAP, MAGIC_TIP_PX);
                wrapped.into_iter().map(move |line| (line, color))
            })
            .collect();
        let text_w = lines
            .iter()
            .map(|(line, _)| self.font.width(line, MAGIC_TIP_PX))
            .fold(0.0, f32::max);
        let size =
            (Vec2::new(text_w, lines.len() as f32 * MAGIC_TIP_LINE) + 2.0 * MAGIC_TIP_PAD).ceil();
        let at = Vec2::new(
            self.mouse.x.min(self.screen.x - size.x).max(0.0),
            if self.mouse.y >= 42.0 + size.y {
                self.mouse.y - 42.0 - size.y
            } else {
                (self.mouse.y + 42.0).min(self.screen.y - size.y).max(0.0)
            },
        );
        kit::fill(gfx, f, at, size, TIP_GROUND);
        kit::outline(gfx, f, at, size, MAGIC_TIP_FRAME);
        for (row, (line, color)) in lines.iter().enumerate() {
            let p = at + MAGIC_TIP_PAD + Vec2::new(0.0, row as f32 * MAGIC_TIP_LINE);
            self.font.draw(gfx, f, line, p, MAGIC_TIP_PX, *color, dpi);
        }
    }

    /// What's held or hovered, over all windows: a tip shows once its pictures are in.
    pub fn overlay(&self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        let window = gfx.begin_window(f, "tip");
        self.held_or_tip(gfx, f, hero, dpi);
        gfx.end_window(f, window);
    }

    fn held_or_tip(&self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        if let Some((id, _)) = self.held {
            if self.hit(self.mouse) != self.down.as_deref() {
                let size = Vec2::splat(SKILL_ICON);
                self.spell_icon(gfx, f, id, self.mouse - size / 2.0, size);
            }
            return;
        }
        if let Some(k) = self.bar.held {
            if let Some(quick) = self.bar.slots[k]
                && self.hit(self.mouse) != self.down.as_deref()
            {
                self.quick_art(gfx, f, quick, self.mouse - SKILL_ICON / 2.0, SKILL_ICON);
            }
            return;
        }
        if let Some(stack) = self
            .booth_drag()
            .or_else(|| self.bank_drag())
            .or_else(|| self.drag.and_then(|spot| self.inv.get(spot)))
        {
            let size = footprint(stack.id);
            self.item_picture(
                gfx,
                f,
                stack.id,
                f.snap_point(self.mouse - size / 2.0),
                size,
                -DRAGGED_NEARER,
            );
            return;
        }
        if let Some(lines) = self.tree_tip(hero) {
            self.text_tip(gfx, f, &lines, dpi);
            return;
        }
        if let Some(skill) = self.spell_under_mouse(hero) {
            self.magic_tip(gfx, f, skill, dpi);
            return;
        }
        let dance = self
            .hit(self.mouse)
            .and_then(|k| {
                k.strip_prefix("421-")?
                    .parse::<usize>()
                    .ok()?
                    .checked_sub(DANCE_KEY)
            })
            .and_then(|i| self.subclasses.dances().nth(i));
        if let Some(tip) = dance
            .map(|d| d.name.clone())
            .or_else(|| self.subclass_tip())
        {
            self.text_tip(gfx, f, &[tip], dpi);
            return;
        }
        match self.bar_under_mouse() {
            Some(bar::Quick::Item(id)) => {
                if let Some(item) = data::get().item(id) {
                    self.item_tip(gfx, f, hero, item, [id, 1, 0].into(), None, dpi);
                }
                return;
            }
            Some(bar::Quick::SwapGear) => {
                self.text_tip(gfx, f, &[data::text("page_alternate").into()], dpi);
                return;
            }
            _ => {}
        }
        if self.hit(self.mouse) == Some("noble-open") {
            self.text_tip(gfx, f, &self.nobility.tip(hero.body <= 2), dpi);
            return;
        }
        if let Some(tip) = self.pm_tip().or_else(|| self.broadcast_tip()) {
            self.text_tip(gfx, f, &[tip], dpi);
            return;
        }
        if let Some(tip) = self.card_tip() {
            self.text_tip(gfx, f, &tip, dpi);
            return;
        }
        let gauge = match self.hit(self.mouse) {
            Some("0-orb") => {
                let stats = hero.stats(self.worn_items());
                let (key, now, most) = if self.mouse.x < self.screen.x / 2.0 {
                    ("tip_life", hero.hp, stats.max_hp)
                } else {
                    ("tip_mana", hero.mp, stats.max_mp)
                };
                let shown = format!("{} / {}", data::number(now), data::number(most));
                Some(data::text(key).replace("%s", &shown))
            }
            Some("0-xp") => {
                let charge = data::percent((hero.xp_shown.clamp(0.0, 1.0) * 100.0) as u32);
                Some(data::text("tip_charge").replace("%s", &charge))
            }
            _ => None,
        };
        if let Some(gauge) = gauge {
            self.text_tip(gfx, f, &[gauge], dpi);
            return;
        }
        if self.hit(self.mouse) == Some("vigor") {
            let vigor = format!("{}/{}", hero.vigor_shown.round() as u32, hero.max_vigor);
            self.text_tip(
                gfx,
                f,
                &[data::text("tip_vigor").replace("%s", &vigor)],
                dpi,
            );
            return;
        }
        let shop_item = self
            .hit(self.mouse)
            .and_then(|k| k.strip_prefix("shop "))
            .and_then(|i| i.parse::<usize>().ok())
            .and_then(|i| self.shop.as_ref()?.items.get(i).copied())
            .and_then(|id| data::get().item(id));
        let price = |n: u32| {
            let color = if self.silver >= n { MSG_BODY } else { RED };
            let line = data::text("tip_price").replace("%s", &data::number(n));
            (line, color)
        };
        let (stack, price_line) = if let Some(stack) = self
            .view_item_under_mouse()
            .or_else(|| self.trade_item_under_mouse())
            .or_else(|| self.bless_item_under_mouse())
        {
            (stack, None)
        } else if let Some((stack, asked)) = self.booth_item_under_mouse() {
            (stack, Some(price(asked)))
        } else if let Some((_, stack)) = self.bank_item() {
            (stack, None)
        } else if let Some(item) = self.quest_item_under_mouse() {
            ([item, 1, 0].into(), None)
        } else if let Some(item) = shop_item {
            let stack = [item.id, 1, 0].into();
            (stack, (item.price > 0).then(|| price(item.price)))
        } else {
            let Some(spot) = self.spot_at(self.mouse).filter(|&s| !self.spot_offered(s)) else {
                return;
            };
            let Some(stack) = self.inv.get(spot) else {
                return;
            };
            let worth = data::get().item(stack.id).map_or(0, |item| item.price);
            let sellable = matches!(spot, Spot::Bag(_)) && worth >= 3 && !stack.bound;
            let sell = (self.shop.is_some() && sellable)
                .then(|| data::text("tip_sell").replace("%s", &data::number(worth / 3)))
                .map(|line| (line, MSG_BODY));
            (stack, sell)
        };
        let Some(item) = data::get().item(stack.id) else {
            return;
        };
        self.item_tip(gfx, f, hero, item, stack, price_line, dpi);
    }

    fn item_tip(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        hero: &Hero,
        item: &Item,
        stack: Stack,
        price_line: Option<(String, [f32; 4])>,
        dpi: f32,
    ) -> (Vec2, Vec2) {
        // StrRes.ini's labels, in `[DlgItemTip]`'s order.
        let title_color = quality(item.id).map_or(WHITE, |(_, color, _)| color);
        // What the hero wears where this would go, to say what changing them brings.
        let worn = Gear::of(item.id)
            .filter(|_| hero.profession.meets(item.profession))
            .and_then(|g| self.inv.worn(g))
            .filter(|&id| id != item.id)
            .and_then(|id| data::get().item(id));
        type Stat = fn(&Item) -> u32;
        let gain = |stat: Stat| worn.map_or(0, |w| i64::from(stat(item)) - i64::from(stat(w)));
        let mut lines = vec![(stack_name(stack), title_color, 0)];
        if stack.bound {
            lines.push((data::text("tip_bound").into(), WHITE, 0));
        }
        if !item.kind.is_empty() {
            lines.push((item.kind.to_string(), WHITE, 0));
        }
        if item.profession != 0 {
            let name = self.profession_name(Profession(item.profession));
            let color = if hero.profession.meets(item.profession) {
                WHITE
            } else {
                RED
            };
            lines.push((data::text("tip_class").replace("%s", name), color, 0));
        }
        if item.level > 0 {
            let color = if hero.level >= item.level { WHITE } else { RED };
            lines.push((
                data::text("tip_level").replace("%s", &item.level.to_string()),
                color,
                0,
            ));
        }
        if let Some(sex) = item.sex {
            let key = match sex {
                data::Sex::Female => "sex_female",
                data::Sex::Male => "sex_male",
            };
            let color = if rules::gear::cut_for(item.id, hero.body) {
                WHITE
            } else {
                RED
            };
            let line = data::text("tip_sex").replace("%s", data::text(key));
            lines.push((line, color, 0));
        }
        if item.max_attack > 0 {
            let range = format!(
                "{}-{}",
                data::number(item.min_attack),
                data::number(item.max_attack)
            );
            lines.push((
                data::text("tip_attack").replace("%s", &range),
                WHITE,
                gain(|i| i.min_attack.midpoint(i.max_attack)),
            ));
        }
        let stats: [(&str, Stat); 6] = [
            ("tip_defense", |i| i.defense),
            ("tip_magic_attack", |i| i.magic_attack),
            ("tip_magic_defense", |i| i.magic_defense),
            ("tip_dodge", |i| i.dodge),
            ("tip_hp", |i| i.hp),
            ("tip_mp", |i| i.mp),
        ];
        for (key, stat) in stats {
            let (value, gain) = (stat(item), gain(stat));
            if value > 0 || gain != 0 {
                let line = data::text(key).replace("%s", &data::number(value));
                lines.push((line, WHITE, gain));
            }
        }
        const CYAN: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
        if rules::gear::is_steed(item.id) {
            lines.push((
                data::text("tip_speed")
                    .replace("%s", &rules::gear::steed_speed_percent(item.id).to_string()),
                CYAN,
                0,
            ));
            lines.push((
                data::text("tip_vigor")
                    .replace("%s", &rules::gear::steed_max_vigor(item.id).to_string()),
                CYAN,
                0,
            ));
            lines.push((
                data::text("tip_lineage")
                    .replace("%s", &rules::gear::steed_lineage(item.id).to_string()),
                CYAN,
                0,
            ));
        }
        if rules::gear::is_crop(item.id) {
            let bonus = rules::gear::crop_lineage_bonus(item.id);
            if bonus > 0 {
                lines.push((
                    data::text("tip_speed").replace("%s", &bonus.to_string()),
                    CYAN,
                    0,
                ));
            }
            lines.push((
                data::text("tip_vigor").replace(
                    "%s",
                    &format!("+{}", rules::gear::crop_extra_vigor(item.id)),
                ),
                CYAN,
                0,
            ));
        }
        if stack.bless > 0 {
            let cut = data::percent(stack.bless);
            lines.push((data::text("tip_bless").replace("%s", &cut), BLESS_TIP, 0));
        }
        if let Some((price, color)) = price_line {
            lines.push((price, color, 0));
        }
        if !item.description.is_empty() {
            lines.push((item.description.to_string(), WHITE, 0));
        }
        let id = item.id;
        self.tip(gfx, f, id, &lines, dpi)
    }

    /// `CDlgItemTip`, window 447: the icon at (10, 10), 14 px text from (75, 2) wrapped at 165;
    /// as wide as the text plus 75, as tall as it plus 2 but at least 74; half-black in a white
    /// frame (`CDlgItemTip::Show`), 42 px under the mouse (`BackGroundSelfAdaption`).
    fn tip(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        id: u32,
        lines: &[(String, [f32; 4], i64)],
        dpi: f32,
    ) -> (Vec2, Vec2) {
        let lines: Vec<_> = lines
            .iter()
            .flat_map(|(line, color, gain)| {
                self.font
                    .wrap(line, TIP_WRAP, TIP_PX)
                    .into_iter()
                    .map(move |w| (w, *color, *gain))
            })
            .collect();
        let change = |gain: i64| match gain {
            0 => String::new(),
            _ => format!("  {gain:+}"),
        };
        let text_w = lines
            .iter()
            .map(|(line, _, gain)| self.font.width(&format!("{line}{}", change(*gain)), TIP_PX))
            .fold(0.0, f32::max);
        let size = Vec2::new(
            (92.0 + text_w).ceil(),
            (lines.len() as f32 * TIP_LINE + 8.0).max(84.0),
        );
        let mut at = self.mouse + Vec2::new(0.0, 42.0);
        if at.x + size.x + 12.0 >= self.screen.x {
            at.x = (self.screen.x - size.x - 12.0).max(1.0);
        }
        if at.y + size.y >= self.screen.y {
            at.y = (self.mouse.y - size.y - 12.0).max(0.0);
        }
        let full = [0.0, 0.0, 1.0, 1.0];
        f.quad("white", at, size, full, TIP_GROUND);
        kit::outline(gfx, f, at, size, WHITE);
        self.icon_at(gfx, f, id, at + 10.0, Vec2::splat(64.0), 64.0);
        for (row, (line, color, gain)) in lines.iter().enumerate() {
            let p = at + Vec2::new(82.0, 4.0 + row as f32 * TIP_LINE);
            self.font.draw(gfx, f, line, p, TIP_PX, *color, dpi);
            if *gain != 0 {
                let p = p + Vec2::X * self.font.width(line, TIP_PX);
                let color = if *gain > 0 { BETTER } else { WORSE };
                self.font
                    .draw(gfx, f, &change(*gain), p, TIP_PX, color, dpi);
            }
        }
        (at, size)
    }

    fn hit(&self, p: Vec2) -> Option<&str> {
        self.control_at(p).map(|(key, ..)| key.as_str())
    }

    /// The bag slot under the mouse and the shop, if a click there sells what it holds.
    fn sold(&self) -> Option<(usize, u32)> {
        let shop = self.shop.as_ref().filter(|shop| shop.selling)?;
        let Spot::Bag(i) = self.spot_at(self.mouse)? else {
            return None;
        };
        (self.inv.bag[i].is_some() && !self.offered(i)).then_some((i, shop.npc))
    }

    pub fn over_sold(&self) -> bool {
        self.sold().is_some()
    }

    pub fn over_button(&self) -> bool {
        self.control_at(self.mouse)
            .is_some_and(|&(_, _, _, button)| button)
    }

    fn control_at(&self, p: Vec2) -> Option<&(String, Vec2, Vec2, bool)> {
        // While drawing, what another window covers is not under the mouse.
        if self.drawing.is_some() && self.under.is_some() && self.drawing != self.under {
            return None;
        }
        self.control_index(p).map(|i| &self.hot[i])
    }

    fn control_index(&self, p: Vec2) -> Option<usize> {
        self.hot
            .iter()
            .rposition(|(_, at, size, _)| p.cmpge(*at).all() && p.cmplt(*at + *size).all())
    }

    /// The place under `p`: in the bag, the item over the cell, or the empty cell.
    fn spot_at(&self, p: Vec2) -> Option<Spot> {
        let key = self.hit(p)?;
        if let Some(cell) = key
            .strip_prefix("bag ")
            .and_then(|c| c.parse::<usize>().ok())
        {
            return Some(Spot::Bag(self.inv.at_cell(cell).unwrap_or(cell)));
        }
        let i: usize = key.strip_prefix("gear ")?.parse().ok()?;
        let g = DOLL.get(i)?.0;
        Some(if self.sheet == Some(Page::Alternate) {
            Spot::Alt(g)
        } else {
            Spot::Worn(g)
        })
    }

    /// Where the item dragged from `from` would go if let go now.
    fn drop_spot(&self, from: Spot) -> Option<Spot> {
        if self.hit(self.mouse).is_some_and(|k| k.starts_with("bag ")) {
            let stack = self.inv.get(from)?;
            return Some(Spot::Bag(self.drop_cell(stack.id)));
        }
        let i = self.gear_slot_index_at(self.mouse)?;
        let g = DOLL.get(i)?.0;
        Some(if self.sheet == Some(Page::Alternate) {
            Spot::Alt(g)
        } else {
            Spot::Worn(g)
        })
    }

    pub(crate) fn bag_cell_under_cursor(&self) -> Option<usize> {
        self.hit(self.mouse)?.strip_prefix("bag ")?.parse().ok()
    }

    pub fn press(&mut self) -> Hit {
        if let Some(name) = self.layer_at(self.mouse)
            && let Some(i) = self.stack.iter().position(|&n| n == name)
        {
            self.stack[i..].rotate_left(1);
        }
        let Some(key) = self.hit(self.mouse).map(str::to_string) else {
            self.chat_focus = ChatFocus::None;
            return Hit::Missed;
        };
        if !key.starts_with("145-")
            && !key.starts_with("174-")
            && !key.starts_with("whisper ")
            && !key.starts_with("141-")
            && !key.starts_with("268-")
            && !key.starts_with("456-")
            && !matches!(key.as_str(), "0-145" | "0-141" | "0-456" | "130-1011")
        {
            self.chat_focus = ChatFocus::None;
        }
        if self.pm_press(&key) {
            return Hit::Handled;
        }
        if key.starts_with("tree-") {
            return self.tree_press(key);
        }
        if key.starts_with("booth-") {
            self.booth_press(&key);
            return Hit::Handled;
        }
        if key.starts_with("bank-") {
            // Fields take focus and items are picked up on the press; buttons wait for release.
            if matches!(key.as_str(), "bank-name" | "bank-silver" | "bank-grid")
                || key.starts_with("bank-item ")
            {
                self.bank_click(&key);
            } else {
                self.down = Some(key);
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
        if let Some(point) = self.minimap_point() {
            return Hit::Walk(point, Travel::Run);
        }
        if key == "minimap-frame" {
            return Hit::Handled;
        }
        if let Some(spot) = self.spot_at(self.mouse) {
            if let Some((i, npc)) = self.sold() {
                self.sell(i, npc);
                return Hit::Click;
            }
            if self.inv.get(spot).is_some() && !matches!(spot, Spot::Bag(i) if self.offered(i)) {
                if matches!(spot, Spot::Bag(i) if self.booth_locked(net::BankSlot::Bag(i))) {
                    self.refuse("booth_locked");
                    return Hit::Handled;
                }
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
        if let Some(k) = key
            .strip_prefix("quick ")
            .and_then(|k| k.parse::<usize>().ok())
        {
            self.held = self.quick[k].map(|id| (id, Some(k)));
            return Hit::Handled;
        }
        if self.bar_press(&key) {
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
        // The chat's slider is held, not clicked.
        if key == "357-1198" {
            return self.activate(&key);
        }
        Hit::Handled
    }

    pub fn release(&mut self, hero: &Hero) -> Hit {
        let down = self.down.take();
        let moving = if self.together {
            None
        } else {
            self.moving.take()
        };
        self.pm.moving = None;
        if let Some((group, _)) = moving
            && !ROWS.contains(&group)
        {
            self.place(&[group]);
        }
        if let Some(key) = down.as_deref().filter(|k| k.starts_with("booth-")) {
            if self.hit(self.mouse) == Some(key) {
                self.booth_click(key);
            }
            return Hit::Handled;
        }
        if let Some(key) = down.as_deref().filter(|k| k.starts_with("bank-")) {
            if self.hit(self.mouse) == Some(key) {
                self.bank_click(key);
            }
            return Hit::Handled;
        }
        if let Some(key) = down.as_deref().filter(|k| k.starts_with("face-")) {
            if self.hit(self.mouse) == Some(key) {
                self.face_click(key);
            }
            return Hit::Handled;
        }
        if let Some(key) = down.as_deref().filter(|k| k.starts_with("426-")) {
            if self.hit(self.mouse) == Some(key) {
                self.bless_click(key);
            }
            return Hit::Click;
        }
        if let Some(key) = down.as_deref().filter(|k| k.starts_with("tree-")) {
            return self.tree_release(key);
        }
        if let Some(hit) = self.pm_release(down.as_deref()) {
            return hit;
        }
        if let Some((group, _)) = moving
            && ROWS.contains(&group)
        {
            let to = self
                .row_dock(group, self.row_target)
                .or(self.gliding.then_some(self.row_target));
            self.settle = to.map(|to| (group, to, Vec2::ZERO));
            self.gliding = false;
            if self.settle.is_none() {
                self.place(&ROWS);
            }
            return Hit::Handled;
        }
        if let Some((id, from)) = self.held.take() {
            return self.put_spell(id, from, down);
        }
        if let Some(hit) = self.bar_release(down.as_deref()) {
            return hit;
        }
        // An empty slot opens its chooser as a full one does.
        if let Some(k) = down
            .as_deref()
            .and_then(|d| d.strip_prefix("quick "))
            .and_then(|k| k.parse::<usize>().ok())
            && self.hit(self.mouse) == down.as_deref()
        {
            self.chooser = (self.chooser != Some(k)).then_some(k);
            return Hit::Click;
        }
        // A button acts when let go on it, so sliding off takes the press back.
        if let Some(key) = down.as_deref()
            && key != "357-1198"
            && self.hit(self.mouse) == Some(key)
        {
            return self.activate(key);
        }
        if self.booth_drop() {
            return Hit::Handled;
        }
        if self.bank_drop() {
            return Hit::Handled;
        }
        let Some(from) = self.drag.take() else {
            return Hit::Handled;
        };
        if let (Spot::Bag(i), Some(hit)) = (from, self.hit(self.mouse))
            && let Some(shop) = &self.shop
            && (hit == "0-152" || hit.starts_with("shop "))
        {
            let npc = shop.npc;
            self.sell(i, npc);
            return Hit::Handled;
        }
        if let Spot::Bag(i) = from
            && self.over_bless()
        {
            self.bless_put(i);
            return Hit::Handled;
        }
        if let (Spot::Bag(i), Some("137-1141")) = (from, self.hit(self.mouse))
            && let Some(agreed) = self.trade.as_ref().map(|t| t.agreed)
        {
            if self.inv.bag[i].is_some_and(|s| s.bound) {
                self.refuse("bound_trade");
            } else if !agreed && let Some((cell, true)) = self.trade_drop(from) {
                self.trade_acts.push(TradeAct::Offer { slot: i, cell });
            }
            return Hit::Handled;
        }
        if self.bar_drop(from) {
            return Hit::Handled;
        }
        if let Some(to) = self.drop_spot(from) {
            let target_cell = if let (Some(i), Some(stack)) =
                (self.gear_slot_index_at(self.mouse), self.inv.get(from))
            {
                self.gear_drop_cell(i, stack.id)
            } else {
                None
            };
            if from == to {
                if let Some(cell) = target_cell {
                    let pos = [cell.0 as u8, cell.1 as u8];
                    self.set_gear_cell(to, cell);
                    self.item_acts.push(ItemAct::PlaceGear { spot: to, pos });
                }
                return Hit::Handled;
            }
            if self.swap(hero, from, to) {
                if let Some(cell) = target_cell {
                    let pos = [cell.0 as u8, cell.1 as u8];
                    self.set_gear_cell(to, cell);
                    self.item_acts.push(ItemAct::PlaceGear { spot: to, pos });
                }
                if !matches!((from, to), (Spot::Bag(_), Spot::Bag(_))) {
                    return Hit::Gear;
                }
            }
            return Hit::Handled;
        }
        if let Spot::Bag(i) = from
            && self.hit(self.mouse).is_none()
        {
            if self.ask_losing(i, None) {
                return Hit::Handled;
            }
            return Hit::Drop(i);
        }
        Hit::Handled
    }

    fn sell(&mut self, slot: usize, npc: u32) {
        if self.inv.bag[slot].is_some_and(|s| s.bound) {
            self.refuse("bound_sell");
            return;
        }
        if !self.ask_losing(slot, Some(npc)) {
            self.shop_acts.push(ShopAct::Sell { npc, slot });
            self.sounds.push("sound/Sell.wav");
        }
    }

    /// Asks before a precious thing is sold to `shop` or dropped; false if this one isn't.
    fn ask_losing(&mut self, slot: usize, shop: Option<u32>) -> bool {
        let Some(stack) = self.inv.bag[slot] else {
            return false;
        };
        let precious =
            stack.bound || stack.bless > 0 || quality(stack.id).is_some_and(|_| stack.id % 10 >= 8);
        if precious {
            self.losing = Some((slot, stack, shop));
        }
        precious
    }

    /// A right press on a row's grip takes both rows as they stand.
    pub fn press_rows(&mut self) -> bool {
        let Some(group) = self
            .hit(self.mouse)
            .and_then(|k| ROWS.into_iter().find(|g| k.strip_prefix("0-") == Some(*g)))
        else {
            return false;
        };
        self.moving = Some((
            group,
            self.mouse - self.offsets.get(group).copied().unwrap_or_default(),
        ));
        self.together = true;
        self.settle = None;
        true
    }

    pub fn release_rows(&mut self) {
        if self.together {
            self.moving = None;
            self.together = false;
            self.place(&ROWS);
        }
    }

    pub(crate) fn cancel_pointer(&mut self) {
        self.down = None;
        self.moving = None;
        self.together = false;
        self.pm.moving = None;
        self.drag = None;
        if let Some(b) = &mut self.bank {
            b.drag = None;
        }
        self.held = None;
        self.bar.held = None;
    }

    /// Where a held spell is let go: on its own place a click, which on a slot opens or shuts its
    /// chooser; on a slot it goes there, swapping with the slot it was in. Anywhere else it
    /// stays where it was.
    fn put_spell(&mut self, id: u32, from: Option<usize>, down: Option<String>) -> Hit {
        let over = self.hit(self.mouse).map(str::to_string);
        if over.is_some() && over == down {
            if let Some(k) = from {
                self.chooser = (self.chooser != Some(k)).then_some(k);
            }
            return Hit::Click;
        }
        let to = over
            .as_deref()
            .and_then(|key| key.strip_prefix("quick "))
            .and_then(|k| k.parse::<usize>().ok());
        match (from, to) {
            (Some(from), Some(to)) => {
                self.quick.swap(from, to);
                self.store_skills();
            }
            (None, Some(to)) => self.set_slot(to, id),
            _ => {}
        }
        Hit::Handled
    }

    pub(crate) fn blur_chat(&mut self) {
        self.chat_focus = ChatFocus::None;
    }

    pub(crate) fn drink_potion(&mut self, slot: usize) -> bool {
        if self.offered(slot) {
            return false;
        }
        let stack = &mut self.inv.bag[slot];
        let Some(dose) = stack else { return false };
        dose.amount = dose.amount.saturating_sub(1);
        if dose.amount == 0 {
            *stack = None;
        }
        self.item_acts.push(ItemAct::Use(Spot::Bag(slot)));
        true
    }

    fn try_buy_shop(&mut self, key: &str) -> bool {
        let Some(idx) = key
            .strip_prefix("shop ")
            .and_then(|i| i.parse::<usize>().ok())
        else {
            return false;
        };
        let Some(shop) = &self.shop else { return false };
        let Some(&item) = shop.items.get(idx) else {
            return false;
        };
        self.shop_acts.push(ShopAct::Buy {
            npc: shop.npc,
            item,
        });
        true
    }

    /// Uses up one of bag slot `slot`'s `id`, if it's a potion or a city's scroll, or picks
    /// whom to give a present.
    fn use_bagged(&mut self, slot: usize, id: u32) -> Option<Hit> {
        if rules::gear::potion(id).is_some() {
            return Some(Hit::Potion(slot));
        }
        if data::get().item(id)?.present.is_some() {
            self.picking_trader = false;
            self.picking_view = false;
            self.picking_team = None;
            self.gifts.picking = Some(Some(id));
            return Some(Hit::Click);
        }
        let item = data::get().item(id)?;
        if item.teleport.is_none()
            && item.firework.is_none()
            && rules::hero::Look::dye_color(id).is_none()
        {
            return None;
        }
        self.item_acts.push(ItemAct::Use(Spot::Bag(slot)));
        Some(Hit::Click)
    }

    /// Goes to the other set of gear (`CDlgSubWeapon::OnBtnChgEquipMode`).
    fn swap_sets(&mut self) -> Hit {
        self.inv.alt_on = !self.inv.alt_on;
        self.sounds.push("sound/Equip.wav");
        self.item_acts.push(ItemAct::WearAlt(self.inv.alt_on));
        Hit::Gear
    }

    /// A right click uses a bagged item or a slot of the item bar, or puts a worn item back in
    /// the bag.
    pub fn use_item(&mut self, hero: &Hero) -> Hit {
        if self.booth_right_click() || self.bank_right_click() {
            return Hit::Click;
        }
        if let Some(key) = self.hit(self.mouse).map(str::to_owned) {
            if self.try_buy_shop(&key) {
                return Hit::Click;
            }
            if let Some(k) = key.strip_prefix("bar ").and_then(|k| k.parse().ok()) {
                return self.use_bar(k);
            }
        }
        let Some(spot) = self.spot_at(self.mouse) else {
            return if self.hit(self.mouse).is_some() {
                Hit::Handled
            } else {
                Hit::Missed
            };
        };
        if self.spot_offered(spot)
            || matches!(spot, Spot::Bag(i) if self.booth_locked(net::BankSlot::Bag(i)))
        {
            return Hit::Handled;
        }
        let Some(Stack { id, .. }) = self.inv.get(spot) else {
            return Hit::Handled;
        };
        if let Spot::Bag(slot) = spot
            && self.bless.is_some()
            && bless::goes_in(id)
        {
            self.bless_put(slot);
            return Hit::Click;
        }
        if let Spot::Bag(slot) = spot
            && let Some(hit) = self.use_bagged(slot, id)
        {
            return hit;
        }
        let to = self
            .inv
            .use_spot(hero.profession, spot, self.sheet == Some(Page::Alternate));
        match to {
            Some(to) if self.swap(hero, spot, to) => Hit::Gear,
            _ => {
                self.sounds.push("sound/error.wav");
                self.refuse(match (spot, to) {
                    (Spot::Bag(_), Some(_)) => "cannot_wear",
                    (Spot::Bag(_), None) => "cannot_use",
                    _ => "bag_full",
                });
                Hit::Handled
            }
        }
    }

    /// What clicking a control does; scripts call it by the control's GUI.ini name.
    pub fn activate(&mut self, key: &str) -> Hit {
        if key.starts_with("noble-") {
            self.noble_click(key);
            return Hit::Click;
        }
        if key.starts_with("path-") {
            return self.path_click(key);
        }
        if key.starts_with("gift-") {
            self.gift_click(key);
            return Hit::Click;
        }
        if self.arena_click(key) {
            return Hit::Click;
        }
        if key.starts_with("booth-") {
            self.booth_click(key);
            return Hit::Click;
        }
        if key.starts_with("broadcast-") {
            self.broadcast_click(key);
            return Hit::Click;
        }
        if let Some(hit) = self.pm_activate(key) {
            return hit;
        }
        if let (Some(k), Some(id)) = (
            self.chooser,
            key.strip_prefix("choose ").and_then(|id| id.parse().ok()),
        ) {
            self.set_slot(k, id);
            self.chooser = None;
            return Hit::Click;
        }
        if self.bar_choose(key) {
            return Hit::Click;
        }
        if key == cards::PRAY {
            return Hit::XpSpell(crate::skill::BLESS);
        }
        if let Some(id) = key.strip_prefix("xp ").and_then(|id| id.parse().ok()) {
            return if id == crate::skill::RIDING_ID {
                Hit::Ride
            } else {
                Hit::XpSpell(id)
            };
        }
        if let Some(id) = key
            .strip_prefix("npc option ")
            .and_then(|id| id.parse::<u8>().ok())
        {
            self.close_npc_dialog();
            self.npc_replies.push((id, String::new()));
            return Hit::Click;
        }
        if let Some(shop) = &mut self.shop
            && let Some(idx) = key
                .strip_prefix("shop_tab ")
                .and_then(|s| s.parse::<usize>().ok())
            && let Some(&tab) = shop.tabs.get(idx)
        {
            if tab != shop.tab {
                shop.filter(tab);
            }
            return Hit::Click;
        }
        if let Some(goal) = self.subclass_join(key) {
            return Hit::Travel(goal);
        }
        if self.try_buy_shop(key) || self.subclass_click(key) {
            return Hit::Click;
        }
        if self.dead
            && (key == "145-1094"
                || key.starts_with("whisper ")
                || CHANNELS.iter().any(|(_, k)| *k == key))
        {
            return Hit::Handled;
        }
        if let Some(name) = key.strip_prefix("whisper ") {
            self.whisper_to(name);
            return Hit::Click;
        }
        if key.starts_with("0-") {
            return Hit::Handled;
        }
        match key {
            "152-1104" => self.close_shop(),
            "152-1550" => {
                if let Some(shop) = &mut self.shop {
                    shop.page = shop.page.saturating_sub(1);
                }
            }
            "152-1551" => {
                if let Some(shop) = &mut self.shop
                    && shop.page + 1 < shop.pages.len()
                {
                    shop.page += 1;
                }
            }
            "152-1553" => {
                if let Some(shop) = &mut self.shop {
                    shop.selling = !shop.selling;
                }
            }
            "173-1180" => {
                self.close_npc_dialog();
                self.npc_replies.push((net::CLOSE_OPTION, String::new()));
            }
            "173-1549" => self.submit_npc_input(),
            "130-1503" => {
                self.sheet = if self.sheet.is_some() {
                    None
                } else {
                    self.attributes_open = true;
                    Some(Page::Role)
                }
            }
            "130-1006" => self.pk_open = !self.pk_open,
            "130-1024" => self.pm.list_open = !self.pm.list_open,
            "191-0" | "191-1" | "191-2" | "191-3" => {
                self.pk_open = false;
                return Hit::PkMode(PK_MODES[usize::from(key.as_bytes()[4] - b'0')].0);
            }
            "130-1010" => {
                self.picking_trader = !self.picking_trader;
                self.gifts.picking = None;
                if self.picking_trader {
                    self.picking_view = false;
                    self.notice("pick_trader");
                }
            }
            view::BTN_KEY => {
                self.picking_view = !self.picking_view;
                self.gifts.picking = None;
                if self.picking_view {
                    self.picking_trader = false;
                }
            }
            view::CLOSE_KEY => self.close_view_equip(),
            "revive" => return Hit::Revive,
            "137-1145" => {
                self.submit_trade_silver();
            }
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
                    self.gifts.picking = None;
                } else {
                    self.team_acts.push(net::TeamAction::Leave);
                }
            }
            "141-1641" => {
                if self.team.is_empty() {
                    self.picking_team = (self.picking_team != Some(false)).then_some(false);
                    self.gifts.picking = None;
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
                if self.team_is_leader()
                    && let Some(id) = self.team_selected
                {
                    self.team_acts.push(net::TeamAction::Kick(id));
                }
            }
            "456-1665" | "456-1664" => {
                if let Some((slot, stack, shop)) = self.losing.take() {
                    if key == "456-1665" && self.inv.bag[slot] == Some(stack) {
                        match shop {
                            Some(npc) => {
                                self.shop_acts.push(ShopAct::Sell { npc, slot });
                                self.sounds.push("sound/Sell.wav");
                            }
                            None => return Hit::DropHere(slot),
                        }
                    }
                } else if let Some((id, _)) = self.marry_request.take() {
                    self.marry_acts.push((id, key == "456-1665"));
                } else if let Some((id, _)) = self.trade_request.take() {
                    if key == "456-1665" {
                        self.trade_acts.push(TradeAct::Accept(id));
                    }
                } else if !self.team_requests.is_empty() {
                    let id = self.team_requests.remove(0).id;
                    self.team_acts.push(if key == "456-1665" {
                        net::TeamAction::Accept(id)
                    } else {
                        net::TeamAction::Decline(id)
                    });
                }
            }
            "130-1007" => {
                self.bag = !self.bag;
                if !self.bag {
                    self.sounds.push("sound/DlgClose.wav");
                }
                self.shop_bag = false;
            }
            "145-1094" => self.chat_menu = !self.chat_menu,
            "579-4167" => return Hit::ToggleRun,
            "357-1198" => {
                let top = self.at("0-357").map_or(0.0, |a| a.y);
                self.slider_grab = self.mouse.y - top - self.chat_slider;
                return Hit::Handled;
            }
            "145-1096" => {
                self.action_panel = self
                    .action_panel
                    .is_none()
                    .then_some(ActionPanel::Emoticons(0));
            }
            "367-2475" => self.action_panel = Some(ActionPanel::Actions),
            "367-2718" => self.action_panel = Some(ActionPanel::Dances),
            other
                if let Some(n) = other
                    .strip_prefix("421-")
                    .and_then(|n| n.parse::<usize>().ok()?.checked_sub(DANCE_KEY))
                    .and_then(|i| self.subclasses.dances().nth(i))
                    .map(|d| d.action) =>
            {
                return Hit::Gesture(n);
            }
            "367-2476" if !matches!(self.action_panel, Some(ActionPanel::Emoticons(_))) => {
                self.action_panel = Some(ActionPanel::Emoticons(0));
            }
            "274-1721" | "274-1722"
                if let Some(ActionPanel::Emoticons(page)) = self.action_panel =>
            {
                let last = self.emotions.len().saturating_sub(1) / EMOTION_PAGE;
                let page = if key == "274-1721" {
                    page.saturating_sub(1)
                } else {
                    (page + 1).min(last)
                };
                self.action_panel = Some(ActionPanel::Emoticons(page));
            }
            "131-1504" => self.sheet = Some(Page::Role),
            "131-3009" => self.toggle_subclass(),
            "130-1009" => self.quest = !self.quest,
            "quest-close" => self.quest = false,
            "quest-go" => return self.quest_goal().map_or(Hit::Handled, Hit::Travel),
            "131-1506" => {
                self.sheet = Some(Page::Equipment);
                self.attributes_open = true;
            }
            "131-1030" => {
                self.sheet = Some(Page::Alternate);
                self.attributes_open = true;
            }
            "428-1681" => return self.swap_sets(),
            "131-1028" => return self.toggle_tree(),
            k if k.starts_with("tree-") => return self.tree_click(k),
            "131-1027" => self.sheet = None,
            "451-1180" => self.attributes_open = false,
            "bag-tidy" => {
                if !self.bag_in_use() && self.inv.tidy() {
                    self.item_acts.push(ItemAct::Tidy);
                }
            }
            "153-close" => {
                self.sounds.push("sound/DlgClose.wav");
                self.bag = false;
                self.shop_bag = false;
            }
            "454-1669" => return Hit::Quit,
            "454-settings" => {
                self.exit = false;
                return Hit::Settings;
            }
            "454-1671" => self.exit = false,
            "454-1672" => return Hit::SwitchHero,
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
            other => {
                if let Some(&(_, _, action)) = ACTIONS.iter().find(|a| a.0 == other) {
                    return Hit::Gesture(action);
                }
                if let Some((ch, _)) = CHANNELS.iter().find(|(_, k)| *k == other) {
                    match ch {
                        Channel::Whisper if !self.chat_input.text.starts_with('@') => {
                            self.chat_input.home();
                            self.chat_input.insert("@");
                        }
                        Channel::Whisper => {}
                        ch => {
                            self.chat_channel = *ch;
                            if let Some((_, rest)) = self
                                .chat_input
                                .text
                                .strip_prefix('@')
                                .map(|r| r.split_once(' ').unwrap_or((r, "")))
                            {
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
