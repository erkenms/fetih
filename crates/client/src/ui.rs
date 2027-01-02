//! The client's windows as `ini/GUI.ini` lays them out on 1024 × 768: `[0-<window>]` and
//! `[<window>-<control>]` give x, y, w, h and an `AniSection` of `ani/Control.Ani`, drawn
//! whole from the corner (textures are padded to powers of two, transparent past the picture).
//! A window's `Base` keeps it to a side of a bigger screen.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

use anyhow::{Context, Result};
use data::{Gift, Item};
use glam::{IVec2, Vec2};
pub(crate) use quest::promotion_ready;
use rules::gear::is_arrow;
pub use rules::gear::{Gear, Inventory, Spot, Stack};
use rules::looks;
use tq::Vfs;
use winit::keyboard::KeyCode;
use winit::window::UserAttentionType;

use crate::gfx::{Frame, Gfx, Graphics, RoleMesh, Soft, Vertex};
use crate::hero::{Hero, Profession, Stats, Travel};
use crate::kit::{self, BLACK, Grip, Look, Orbs, Pen, Pill};
use crate::role::{ItemMesh, RoleDb};
use crate::skill::{Magic, Skill};
use crate::text::{Font, PX};
use crate::world::World;

mod arena;
mod bank;
pub mod bar;
mod bless;
mod booth;
mod breed;
mod broadcast;
pub mod cards;
mod face;
mod flag;
mod friends;
pub mod gifts;
mod mall;
pub use mall::Worn;
mod nobility;
pub mod path;
mod pistol;
pub(crate) mod places;
mod pm;
pub mod profile;
mod quest;
mod subclass;
pub mod tag;
mod tree;
mod view;
pub use view::PeerEquipView;

/// The original's hunting rope.
const ROPE: &str = "data/itemminicon/711333.dds";

pub const BAG: usize = net::BAG_SLOTS;
const COLUMNS: usize = rules::gear::BAG_COLUMNS;
const ROWS_BAG: usize = rules::gear::BAG_ROWS;
pub const QUICK: usize = 6;
/// The skill row (window `0-skills`), with a grip of its own: six slots in the buttons' frame,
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
/// Why a skill can't be cast: for mana, or for a weapon, arrows, a steed or the place.
#[derive(Clone, Copy)]
pub(crate) enum Lack {
    Mana,
    Means,
}
const COOL_SHADE: [f32; 4] = [0.0, 0.0, 0.0, 0.78];
const COOL_PX: f32 = 18.0;
/// A spell's picture, 50 px a side.
const SPELL_CELL: f32 = 50.0;
/// The spells a clicked slot can take, rising from it edge to edge, at most `CHOOSER_COLUMNS`
/// a row, the first nearest the slot.
const CHOOSER_COLUMNS: usize = 6;
const CHOOSER_PAD: f32 = 3.0;
const WHITE: [f32; 4] = [1.0; 4];
const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
/// How many there are of what has run out.
const NONE_LEFT: [f32; 4] = [1.0, 0.32, 0.25, 1.0];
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
const TIP_GROUND: [f32; 4] = [0.0, 0.0, 0.0, 0.98];
/// `CMyShellDlg::ShowMagicTip` as `ShowMsgDlg` calls it: 12 px white text wrapped at 30 half-
/// width characters (180 px), 5 px in from a `0xffcccccc` frame whose bottom is 42 px over
/// the mouse.
const MAGIC_TIP_PX: f32 = 12.0;
const MAGIC_TIP_LINE: f32 = 14.0;
const MAGIC_TIP_WRAP: f32 = 220.0;
const MAGIC_TIP_PAD: f32 = 5.0;
const MAGIC_TIP_FRAME: [f32; 4] = [0.8, 0.8, 0.8, 1.0];
/// How long after a swipe turned a page the rest of it is let run out.
const SWIPE_MS: f64 = 450.0;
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
    (Gear::Boots, [9.0, 303.0, 2.0, 2.0]),
    (Gear::Body, [129.0, 303.0, 2.0, 3.0]),
    (Gear::Steed, [9.0, 387.0, 1.0, 1.0]),
    (Gear::Crop, [44.0, 387.0, 1.0, 1.0]),
];

/// The button of the wardrobe, on the equipment page.
const CLOSET: Vec2 = Vec2::new(91.0, 412.0);

/// A floor of the tower, as the player reads it.
fn floor_name(floor: u32) -> String {
    data::text("tower_floor").replace("%s", &floor.to_string())
}

fn percent(value: f32) -> String {
    data::percent(format!("{value:.1}"))
}

fn exp_percent(hero: &Hero) -> String {
    let tenths = hero.exp_tenths();
    data::percent(format!("{}.{}", tenths / 10, tenths % 10))
}

/// The window an equipment page lays its slots on: the main set's, or the alternate set's.
fn gear_page(alt: bool) -> &'static str {
    if alt { "0-428" } else { "0-135" }
}
/// The windows' frame (`Main3_RoleBG` painted again), in the client's pixels.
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
pub(crate) const CLOSE_SIZE: Vec2 = Vec2::splat(16.0);
const CLOSE_INSET: Vec2 = Vec2::splat(CLOSE_SIZE.x / 2.0);

pub(crate) fn close_pos(width: f32) -> Vec2 {
    Vec2::new(width - CLOSE_SIZE.x - CLOSE_INSET.x, CLOSE_INSET.y)
}

pub(crate) fn close_target(at: Vec2, size: Vec2) -> (Vec2, Vec2) {
    let pad = Vec2::splat(6.0);
    (at - pad, size + 2.0 * pad)
}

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
/// How far an item's picture keeps in from the sides of its box: in one of a single cell, where
/// there is no room to spare, and in a larger one across a single cell and across more.
const CELL_PAD: f32 = 3.0;
const NARROW_PAD: f32 = 5.0;
const WIDE_PAD: f32 = 9.0;
/// How much of its engraving an empty slot shows.
const ENGRAVED: [f32; 4] = [0.8, 0.92, 1.0, 0.32];
/// An icon whose shape is this many times off its long box's zooms in, losing at most
/// `ICON_CUT` of its length, faded over `ICON_FADE` px where it is cut.
const ICON_ZOOM_FROM: f32 = 1.5;
const ICON_CUT: f32 = 0.35;
const ICON_FADE: f32 = 5.0;
/// How much of its box an armor's icon may cover: without it one with no sleeves, which fits
/// by its height, shows a far larger body than one with them.
const ARMOR_COVER: f32 = 0.54;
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
const GROUPS: &[(&str, &[&str])] = &[
    ("tree", &["tree"]),
    ("quest", &["quest"]),
    ("141", &["141", "268"]),
    ("456", &["456"]),
    ("454", &["454"]),
    ("367", &["367"]),
    ("452", &["452"]),
    ("boothprompt", &["boothprompt"]),
    ("296", &["296"]),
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
    ("country", &["country"]),
    ("426", &["426"]),
    ("breed", &["breed"]),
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
pub(crate) fn world_rect(world: &World) -> (Vec2, Vec2) {
    let size = Vec2::new(world.tiles_w.max(1) as f32, world.tiles_h.max(1) as f32) * world.tile_px;
    (world.tile_origin, size)
}

/// The skills and items under the big map.
const BIG_MAP_FOOT: f32 = ROWS_BOTTOM + MENU_H;
/// The whole of `(min, size)` as large as `screen` holds over them with `BIG_MAP_MARGIN` and the frame
/// round it, in the middle of the screen.
fn big_map_view(screen: Vec2, (min, size): (Vec2, Vec2)) -> MapView {
    let screen = screen - Vec2::Y * BIG_MAP_FOOT;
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
/// The word on the Walk/Run button, its figure's blue but lighter.
const GAIT: [f32; 4] = kit::rgb(0xe2, 0xf4, 0xff);
/// A boss on the maps.
/// How long the small map shows where a thief glinted.
const GLINT_MS: f64 = 3000.0;
const BOSS: [f32; 4] = kit::rgb(0xff, 0x30, 0x30);
/// Gilds the steed button's frame while it's ridden.
const RIDING: [f32; 4] = [1.9, 1.35, 0.6, 1.0];
const CHAT_W: f32 = 420.0;
const CHAT_BAR: Vec2 = Vec2::new(360.0, 26.0);
const CHAT_ORB_GAP: f32 = 6.0;
const CHAT_LINE: f32 = PX + 4.0;
const CHAT_LINES_OPEN: usize = 16;
/// A line of the team leader's options.
const TEAM_RULE: Vec2 = Vec2::new(118.0, 25.0);
/// The lines the slider (`357-1198`) gives the messages at first and at most. It stands
/// `CHAT_SLIDER_GAP` over the top one.
const CHAT_LINES: usize = 5;
const CHAT_LINES_MOST: usize = 18;
const CHAT_SLIDER_GAP: f32 = 9.0;
/// How fast the messages and what stands on them glide as the bar opens and shuts, per second.
const CHAT_GLIDE: f32 = 14.0;
/// Between the last message and the bar.
const CHAT_FOOT: f32 = 4.0;
/// How long a message stays while the bar is shut, and how long it then takes to go.
const CHAT_STAY_MS: f64 = 120_000.0;
const CHAT_FADE_MS: f64 = 3000.0;
/// `CGameMsgUnit::Show`: a message said again flashes for 3000 ms, down to half its brightness
/// and back in 16 frames.
const CHAT_FLASH_MS: f64 = 3000.0;
const CHAT_FLASH_BEAT: f64 = 500.0;
const CHANNEL_STEP: f32 = kit::PILL_H;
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
/// The emote panel, as wide as the chat bar under it: its tabs, and what a page has inside
/// its margins.
const EMOTE_TAB: Vec2 = Vec2::new(118.0, 22.0);
const EMOTE_PAGE: Vec2 = Vec2::new(336.0, 140.0);
const EMOTE_PAD: Vec2 = Vec2::splat(12.0);
/// `DialogActBG`'s colour, and a tab's that is not open.
const EMOTE_GROUND: [f32; 4] = [0.009, 0.009, 0.014, 0.93];
const EMOTE_BEHIND: [f32; 4] = [0.009, 0.009, 0.014, 0.8];
// CDlgAct::OnActBtn1 through OnActBtn10, in Action_Act0Btn through Action_Act9Btn order.
const ACTIONS: [(&str, &str, u32); 10] = [
    ("140-1536", "act_cool", crate::hero::COOL),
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
/// `CDlgDanceAct`'s buttons, `421-2719` on, hold the hero's dances in order.
const DANCE_KEY: usize = 2719;
const CHAT_MAX_MESSAGES: usize = 200;
/// Emote `n` in a line is the character `EMOTE + n`, from Unicode's private use area.
const EMOTE: u32 = 0xE000;
/// `CDlgTalk::OnInitDialog`'s limit for `145-1542`: `0x58`.
const CHAT_MSG_LIMIT: usize = net::SAY_LIMIT;
/// A line shows how many more characters fit from this many on.
const CHAT_ROOM_SHOWN: usize = 20;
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

/// `CItemTipBase::CombineAttrReduceDamage`'s colour.
const BLESS_TIP: [f32; 4] = [0.973, 0.455, 0.035, 1.0];

/// What a stack is called: its quality, its name, and a mark if it is bound.
fn stack_name(stack: Stack) -> String {
    let name = data::get().item(stack.id).map_or("", |i| &i.name);
    let quality = quality(stack.id).map_or(String::new(), |(q, ..)| format!("{q} "));
    let mark = if stack.bound { "(B)" } else { "" };
    let count = match stack.amount {
        n @ 2.. if is_arrow(stack.id) => format!(" x{n}"),
        _ => String::new(),
    };
    let plus = match stack.plus {
        0 => String::new(),
        n => format!(" +{n}"),
    };
    format!("{quality}{name}{plus}{mark}{count}")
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
    let (word, color, slot) = match id % 10 {
        6 => (
            "quality_refined",
            [0.369, 0.529, 0.792, 1.0],
            "royalbluelight",
        ),
        7 => ("quality_unique", [0.0, 1.0, 0.0, 1.0], "bluelight"),
        8 => ("quality_elite", [0.910, 0.016, 0.992, 1.0], "redlight"),
        9 => ("quality_super", [0.922, 0.898, 0.498, 1.0], "firelight"),
        _ => return None,
    };
    Some((data::text(word), color, slot))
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

    fn control(key: &str, at: Vec2, size: Vec2) -> (String, Vec2, Vec2, bool) {
        (key.into(), at, size, false)
    }

    fn stack(id: u32) -> Option<Stack> {
        Some([id, 1, 0].into())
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
            let over = screen - Vec2::Y * BIG_MAP_FOOT;
            let gaps = (view.at, over - view.at - view.size);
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
        let mut shop = ShopUi::new(1, stock, Profession(archer), 1);
        assert_eq!(shop.tab, ShopTab::Class(&data.class(archer).key));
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
            let mut shop = ShopUi::new(1, items.clone(), Profession(10), 1);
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
        ui.hot = vec![control(
            "0-skills",
            grip - 5.0,
            Vec2::new(Grip::STEP, MENU_H),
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
            &*font.wrap("Çalışma\r\n\nPuanı\n", 120., PX),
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
        assert!(ui.chat_bubble.is_none());
        assert_eq!(ui.said.last().unwrap().0, net::GHOST_CHAT);
        assert_eq!(
            ui.chat_messages.last().unwrap().said.channel.tag(),
            "[Ghost]"
        );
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
        assert!(
            !game
                .ui
                .hear(net::GHOST_CHAT, "Other", net::Role::Player, "", "selam")
        );
        assert_eq!(
            game.ui.chat_messages.last().unwrap().said.channel.tag(),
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
        ui.hot = vec![control(
            "0-skills",
            grip - 5.0,
            Vec2::new(Grip::STEP, MENU_H),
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
        ui.hot = vec![control(
            "0-skills",
            grip - 5.0,
            Vec2::new(Grip::STEP, MENU_H),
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

        // Trade opens the bag and closes it only when it opened it.
        let trade = |ui: &mut Ui| ui.open_trade("Peer".into(), 10, 1);
        ui.bag = false;
        trade(ui);
        assert!(ui.bag && ui.trade.is_some());
        ui.escape();
        assert!(ui.trade.is_none() && !ui.bag);
        trade(ui);
        ui.close_trade();
        assert!(ui.trade.is_none() && !ui.bag);

        ui.bag = true;
        trade(ui);
        ui.escape();
        assert!(ui.trade.is_none() && ui.bag);

        ui.bag = false;
        trade(ui);
        ui.activate("130-1007");
        ui.activate("130-1007");
        ui.close_trade();
        assert!(ui.trade.is_none() && ui.bag);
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
    fn each_key_has_the_spell_of_the_weapon_in_hand() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let (ui, hero) = (&mut game.ui, &mut game.hero);
        let skills = [1045, 1046, 1110, 11140].map(|id| Skill { id, level: 0 });
        let arm = |ui: &mut Ui, hands: [Option<u32>; 2]| {
            for (gear, id) in [Gear::Right, Gear::Left].into_iter().zip(hands) {
                ui.inv.worn[gear as usize] = id.and_then(stack);
            }
        };
        arm(ui, [Some(410_301), None]);
        crate::teach(hero, ui, skills.to_vec());
        assert_eq!(ui.quick, [Some(1045), Some(1110), None, None, None, None]);
        arm(ui, [Some(420_301), None]);
        ui.fit_row(&hero.skills);
        assert_eq!(
            (ui.quick[0], ui.keyed(&hero.skills, 0)),
            (Some(1046), vec![1046])
        );

        // With both in hand a click on the key offers both.
        arm(ui, [Some(420_301), Some(410_301)]);
        ui.fit_row(&hero.skills);
        assert_eq!(ui.keyed(&hero.skills, 0), [1045, 1046]);
        ui.hot = vec![("quick 0".into(), Vec2::ZERO, Vec2::splat(40.0), false)];
        ui.mouse = Vec2::splat(1.0);
        assert!(ui.press() == Hit::Handled);
        assert!(ui.release(hero) == Hit::Click);
        assert_eq!(ui.chooser, Some(0));
        ui.activate("choose 1045");
        ui.fit_row(&hero.skills);
        assert_eq!((ui.quick[0], ui.chooser), (Some(1045), None));
        for s in data::get().skills.values() {
            let alone = s.about.starts_with("Edilgen");
            assert!(!(alone && s.key.is_some()), "{}", s.name);
        }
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
            .map(|i| {
                let at = cell_pos(i, COLUMNS) * GRID;
                control(&format!("bag {i}"), at, Vec2::splat(GRID))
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
        ui.hot = vec![control("bag 0", Vec2::ZERO, Vec2::splat(40.0))];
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
            control("bag 0", Vec2::ZERO, Vec2::splat(40.0)),
            control("gear 8", Vec2::splat(50.0), Vec2::splat(40.0)),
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
            control("bag 0", Vec2::ZERO, Vec2::splat(40.0)),
            control(
                &format!("gear {head}"),
                Vec2::splat(50.0),
                Vec2::splat(40.0),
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
            control(&format!("gear-slot {left}"), slot_pos, slot_size),
            control(
                &format!("gear {left}"),
                slot_pos,
                Vec2::new(1.0, 2.0) * DOLL_GRID,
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
    /// Its name, and what a line in it starts with.
    fn words(self) -> [&'static str; 2] {
        match self {
            Channel::Talk | Channel::System => ["channel_talk", "tag_talk"],
            Channel::Ghost => ["channel_ghost", "tag_ghost"],
            Channel::Whisper => ["channel_whisper", "tag_whisper"],
            Channel::Team => ["channel_team", "tag_team"],
            Channel::Broadcast => ["channel_broadcast", "tag_broadcast"],
            Channel::World => ["channel_world", "tag_world"],
        }
    }

    fn label(self) -> &'static str {
        data::text(self.words()[0])
    }

    fn tag(self) -> &'static str {
        data::text(self.words()[1])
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
    Look { item: u32, lent: bool },
    Wear(looks::Part, Option<u32>),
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
            Self::Class(key) => data::get().class_name(key),
            Self::Kind(key) => data::text(key),
        }
    }
}

/// Whether it is worn for its look alone.
fn shop_category(id: u32) -> ShopTab {
    let item = data::get().item(id);
    if let Some(i) = item
        && i.profession != 0
    {
        return ShopTab::Class(&data::get().class(i.profession).key);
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
            _ if rules::gear::is_look(id) => "shop_looks",
            Some(i) if i.teleport.is_some() => "shop_scroll",
            Some(i) if !i.firework.is_empty() => "shop_fireworks",
            _ if rules::hero::Look::dye_color(id).is_some() => "shop_dyes",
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
    wheel: f32,
    selling: bool,
    /// Whether every look is sold here, with the item chosen and the one tried on.
    mall: bool,
    chosen: Option<u32>,
    trying: Option<u32>,
    tried_at: f64,
    /// When a swipe last turned the page.
    swiped: f64,
    /// Whether it is the wardrobe, and the looks there.
    closet: bool,
    owned: Vec<u32>,
    /// To have what is chosen for some days, rather than for good.
    lent: bool,
    /// Its visitor's.
    body: u32,
}

impl ShopUi {
    fn top(&self) -> f32 {
        match self.tabs.len() {
            0 | 1 => GRID_AT.y,
            2..=5 => 62.0,
            _ => 88.0,
        }
    }

    fn new(npc: u32, items: Vec<u32>, profession: Profession, body: u32) -> Self {
        let mall = mall::sells_looks(&items);
        let category = if mall { mall::category } else { shop_category };
        let mut tabs = Vec::new();
        for &id in &items {
            let category = category(id);
            if !tabs.contains(&category) {
                tabs.push(category);
            }
        }
        tabs.sort_by_key(|t| match t {
            ShopTab::Class(_) => t.label(),
            ShopTab::Kind(_) => "",
        });
        let class = ShopTab::Class(&data::get().class(profession.0).key);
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
            wheel: 0.0,
            selling: false,
            mall,
            chosen: None,
            trying: None,
            tried_at: 0.0,
            swiped: 0.0,
            closet: false,
            owned: Vec::new(),
            lent: false,
            body,
        };
        shop.filter(tab);
        shop
    }

    fn filter(&mut self, tab: ShopTab) {
        self.tab = tab;
        self.page = 0;
        self.wheel = 0.0;
        self.chosen = None;
        if self.mall {
            self.pages = mall::pages(&self.items, tab, self.body, &self.owned);
            let first = self.pages.first().and_then(|page| page.first());
            self.chosen = first.map(|&(_, idx)| self.items[idx]);
            self.lent = false;
            return;
        }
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

impl Trade {
    /// The silver typed, if that much can be.
    fn typed(&self) -> Option<u32> {
        match self.silver_input.text.as_str() {
            "" => Some(0),
            text => text.parse().ok(),
        }
    }

    /// Whether the silver typed is the silver offered.
    fn settled(&self) -> bool {
        !self.pending_silver && self.typed() == Some(self.silver)
    }
}

/// What the trade window asks of the server.
pub enum TradeAct {
    /// Whether it agrees to trade with the hero who asked.
    Reply(u32, bool),
    Offer {
        slot: usize,
        cell: usize,
    },
    Take(usize),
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

    /// With `text` in it already.
    pub(crate) fn with(limit: usize, text: &str) -> Self {
        let mut input = Self::new(limit);
        input.set(text);
        input
    }

    /// Writes `text` over what's there.
    pub(crate) fn set(&mut self, text: &str) {
        self.clear();
        self.insert(text);
    }

    /// Writes `s` at the cursor; false if some of it doesn't fit.
    pub(crate) fn insert(&mut self, s: &str) -> bool {
        let mut room = self.room();
        for ch in s.chars().filter(|ch| !ch.is_control()) {
            if room == 0 {
                return false;
            }
            self.text.insert(self.cursor, ch);
            self.cursor += ch.len_utf8();
            room -= 1;
        }
        true
    }

    /// How many more characters fit.
    fn room(&self) -> usize {
        self.limit.saturating_sub(self.text.chars().count())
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
        kit::on_screen([130.0, 130.0, 130.0])
    } else {
        vigor_color(ratio)
    };
    (ratio, color)
}

/// The vigor bar's fill: the life orb's red when spent, through amber, to the gold
/// of the bar over the hero.
fn vigor_color(ratio: f32) -> [f32; 4] {
    const STOPS: [(f32, [f32; 3]); 4] = [
        (0.0, [168.0, 34.0, 24.0]),
        (0.35, [196.0, 118.0, 40.0]),
        (0.5, [214.0, 160.0, 58.0]),
        (1.0, [214.0, 160.0, 58.0]),
    ];
    let i = STOPS
        .iter()
        .rposition(|(at, _)| *at <= ratio)
        .unwrap_or(0)
        .min(STOPS.len() - 2);
    let ((a, from), (b, to)) = (STOPS[i], STOPS[i + 1]);
    let t = ((ratio - a) / (b - a)).clamp(0.0, 1.0);
    let c = |k: usize| from[k] + (to[k] - from[k]) * t;
    kit::on_screen([c(0), c(1), c(2)])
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

/// How much of an icon isn't clear.
fn opaque_share(img: &tq::tex::Rgba) -> f32 {
    let solid = img.pixels.iter().skip(3).step_by(4).filter(|&&a| a > 24);
    solid.count() as f32 / (img.width * img.height) as f32
}

/// How much smaller than its box an item shows whose outline would take `part` of the box's
/// sides, so that a stout one looks no larger than its slim kin.
fn ease(id: u32, part: Vec2) -> f32 {
    let cover: f32 = match Gear::of(id) {
        Some(Gear::Boots) => 0.75,
        Some(Gear::Head) => 0.85,
        // Clubs, prayer beads, pistols and shields; the outline of a longer weapon is mostly
        // the air beside it.
        _ if matches!(id / 1000, 460 | 610 | 612 | 900) => 0.75,
        _ => return 1.0,
    };
    (cover / part.element_product()).sqrt().min(1.0)
}

/// The number of a control among its kind: `key` without `prefix`.
fn index<T: std::str::FromStr>(key: &str, prefix: &str) -> Option<T> {
    key.strip_prefix(prefix)?.parse().ok()
}

fn cell_pos(cell: usize, columns: usize) -> Vec2 {
    Vec2::new((cell % columns) as f32, (cell / columns) as f32)
}

fn footprint(id: u32) -> Vec2 {
    let (w, h) = rules::gear::size(id);
    Vec2::new(w as f32, h as f32) * GRID
}

/// Where an item in slot `i` of `DOLL`, itself at `slot`, lies, no larger than the slot.
fn gear_box(pen: &Pen, i: usize, slot: Vec2, id: u32, (col, row): (usize, usize)) -> (Vec2, Vec2) {
    let [_, _, w, h] = DOLL[i].1;
    let (iw, ih) = rules::gear::size(id);
    let size = Vec2::new(iw as f32, ih as f32).min(Vec2::new(w, h));
    let at = slot + Vec2::new(col as f32, row as f32) * DOLL_GRID;
    pen.f.snap_rect(at, size * DOLL_GRID)
}

/// What goes into an empty slot, as if carved behind it.
fn engraving(pen: &mut Pen, gear: Gear, at: Vec2, size: Vec2) {
    let path = format!("art/engraving_{gear:?}.png").to_lowercase();
    pen.tinted(&path, at, size, ENGRAVED);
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

// Snap the full footprint before reserving its right and bottom separators.
fn grid_rect(f: &Frame, at: Vec2, size: Vec2) -> (Vec2, Vec2) {
    let (at, size) = f.snap_rect(at, size);
    (at, size - f.hairline())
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

fn draw_part(pen: &mut Pen, path: &str, at: Vec2, size: Vec2, part: (f32, f32)) -> bool {
    let Some(tex) = pen.gfx.texture_size(path) else {
        return false;
    };
    let (from, to) = (part.0 / tex, part.1 / tex);
    pen.f
        .quad(path, at, size, [from.x, from.y, to.x, to.y], WHITE);
    true
}

#[derive(PartialEq)]
struct ChatMessage {
    channel: Channel,
    sender: String,
    target: String,
    body: String,
}

struct Logged {
    said: ChatMessage,
    /// When it was first drawn since it was last said.
    at: Option<f64>,
    again: bool,
    on_screen: bool,
}

impl Logged {
    /// How much of it is left, and how bright it is.
    fn look(&self, now: f64) -> (f32, f32) {
        let age = self.at.map_or(0.0, |at| now - at);
        let left = 1.0 - ((age - CHAT_STAY_MS) / CHAT_FADE_MS).clamp(0.0, 1.0);
        let light = if self.again && age < CHAT_FLASH_MS {
            0.5 + (age / CHAT_FLASH_BEAT % 1.0 - 0.5).abs()
        } else {
            1.0
        };
        (left as f32, light as f32)
    }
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
    /// Clicking a skill on the item bar.
    Spell(u32),
    Ride,
    Revive,
    /// A place to be taken to.
    Travel(path::Goal),
    /// A minimap point to go to; `true` to jump there (Ctrl).
    Walk(Vec2, Travel),
    PkMode(net::PkMode),
    /// Lets a bag slot's item fall under the mouse.
    Drop(usize),
    /// Let go under the mouse, but the player is asked first.
    DropAsked,
    DropConfirmed(usize),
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

#[derive(Clone, Copy, PartialEq)]
enum ActionPanel {
    Actions,
    Emoticons,
    /// `CDlgDance` (window 421).
    Dances,
}

#[derive(Clone, Default)]
struct Control {
    pos: Vec2,
    size: Vec2,
    base: u32,
    ani: Option<String>,
    /// `BGShowType=2`: the picture's frames stack top to bottom.
    stacked: bool,
}

/// GUI.ini's controls, by section; of a value given twice the first holds.
fn read_controls(data: &[u8]) -> HashMap<String, Control> {
    let mut controls: HashMap<String, Control> = HashMap::new();
    let mut seen = HashSet::new();
    tq::ini_visit(data, |section, key, v| {
        const KEYS: [&str; 7] = ["x", "y", "w", "h", "base", "anisection", "bgshowtype"];
        if !KEYS.contains(&key) || !seen.insert(format!("{section} {key}")) {
            return;
        }
        let c = controls.entry(section.into()).or_default();
        let number = || v.parse().unwrap_or(0.0);
        match key {
            "x" => c.pos.x = number(),
            "y" => c.pos.y = number(),
            "w" => c.size.x = number(),
            "h" => c.size.y = number(),
            "base" => c.base = number() as u32,
            "anisection" => c.ani = Some(v.to_ascii_lowercase()),
            _ => c.stacked = v == "2",
        }
    });
    controls
}

/// Items as built, by their id and the place they were built for.
type ItemMeshes = HashMap<(u32, [u32; 4]), RoleMesh>;

pub(crate) struct Question {
    bottom: f32,
    scale: f32,
    rows: Vec<String>,
    at: Vec2,
    size: Vec2,
}

impl Question {
    const TOP: f32 = 26.0;
    const PX: f32 = 14.0;

    pub fn new(font: &Font, ask: &str, center: Vec2, bottom: f32) -> Self {
        Self::scaled(font, ask, center, bottom, 1.0)
    }

    pub fn scaled(font: &Font, ask: &str, center: Vec2, bottom: f32, scale: f32) -> Self {
        const WIDTH: f32 = 300.0;
        let width = (WIDTH * scale).round();
        let px = Self::PX * scale;
        let line = LINE * scale;
        let top = Self::TOP * scale;
        let bottom = bottom * scale;
        let rows = font.wrap(ask, width - 48.0 * scale, px);
        let height = rows.len() as f32 * line;
        let foot = Self::button(scale).y + bottom;
        let size = Vec2::new(
            width,
            (top + height + 12.0 * scale + foot)
                .max(122.0 * scale)
                .round(),
        );
        Self {
            bottom,
            scale,
            rows: rows.to_vec(),
            at: (center - size / 2.0).round(),
            size,
        }
    }

    fn button(scale: f32) -> Vec2 {
        (arena::SMALL * scale).round()
    }

    /// Where Yes and No are.
    pub fn places(&self) -> [(Vec2, Vec2); 2] {
        self.answers().map(|(place, _)| place)
    }

    fn foot(&self) -> Vec2 {
        self.at + Vec2::new(self.size.x / 2.0, self.size.y - self.bottom)
    }

    fn answers(&self) -> [((Vec2, Vec2), &'static str); 2] {
        Self::answers_at(self.foot(), self.scale)
    }

    fn answers_at(foot: Vec2, scale: f32) -> [((Vec2, Vec2), &'static str); 2] {
        let button = Self::button(scale);
        let gap = (6.0 * scale).round();
        let left = foot - button - Vec2::X * gap;
        let right = foot + Vec2::new(gap, -button.y);
        [
            ((left, button), data::text("confirm_yes")),
            ((right, button), data::text("confirm_no")),
        ]
    }

    pub fn answer_at(&self, mouse: Vec2) -> Option<bool> {
        self.answers()
            .into_iter()
            .position(|((at, size), _)| kit::inside(mouse, at, size))
            .map(|i| i == 0)
    }

    fn draw(&self, pen: &mut Pen, font: &Font) {
        Ui::draw_window_scaled(pen, self.at, self.size, self.scale);
        let px = Self::PX * self.scale;
        let line = LINE * self.scale;
        let top = Self::TOP * self.scale;
        let button = Self::button(self.scale);
        let height = self.rows.len() as f32 * line;
        let y = (top + self.size.y - self.bottom - button.y - height + line) / 2.0;
        for (i, row) in self.rows.iter().enumerate() {
            let middle = self.at + Vec2::new(self.size.x / 2.0, y + i as f32 * line);
            let row_at = pen.f.snap_point(middle - font.ink_center(row, px, pen.dpi));
            pen.text(font, row, row_at, px, MSG_BODY);
        }
    }

    pub fn show(
        &self,
        pen: &mut Pen,
        font: &Font,
        pill: &Pill,
        mouse: Vec2,
        pressed: Option<bool>,
    ) {
        self.draw(pen, font);
        for (yes, (place, word)) in [true, false].into_iter().zip(self.answers()) {
            let look = if pressed == Some(yes) {
                Look::Held
            } else if kit::inside(mouse, place.0, place.1) {
                Look::On
            } else {
                Look::Up
            };
            pill.draw_in(pen, place, word, look);
        }
    }
}

pub struct Ui {
    pub(crate) prefs: crate::settings::Preferences,
    /// Shown by the website ([`profile`]): nothing in its windows can be pressed.
    on_page: bool,
    pub magics: HashMap<u32, Magic>,
    /// The spells in the skill row.
    pub quick: [Option<u32>; QUICK],
    /// Where the hero's skill row is kept, if it is.
    quick_file: Option<PathBuf>,
    /// The spell chosen for each key two or more are ready for.
    pub(crate) choice: [Option<u32>; QUICK],
    exp_shown: f32,
    /// Whether the captain has the day's jar, the errand the hero is at, and the jar it carries.
    pub(crate) day_jar: bool,
    pub(crate) errand: u8,
    pub(crate) jar: net::Jar,
    /// The arena honor it can spend.
    pub(crate) honor: u32,
    pub(crate) thieves: u32,
    pub(crate) arena_wins: [u32; 2],
    /// Where the thief last showed, and when.
    pub(crate) glint: Option<(Vec2, f64)>,
    /// Whether several of the hero's spells share the slot's key.
    shared: [bool; QUICK],
    /// The slot whose spell chooser is open.
    chooser: Option<usize>,
    pub bar: bar::Bar,
    controls: HashMap<String, Control>,
    pictures: tq::map::AniTable,
    icons: tq::map::AniTable,
    slot_fx: HashMap<String, Vec<String>>,
    pub(crate) hero_icon: Option<String>,
    dialog_bubble: Vec<String>,
    arrow_icon: Option<String>,
    /// Whether Q throws a rope.
    pub rope: bool,
    /// The cylinder of the pistol the hero shoots, if any, and when its last shot goes off.
    pub cylinder: Option<(rules::gear::Cylinder, f64)>,
    /// The status cards shown, and the pictures in `ani/effect.ani`.
    cards: Vec<cards::Card>,
    /// When the Lucky Time card's knot comes to rest.
    lucky_rest: f64,
    emotions: Vec<Vec<String>>,
    pub inv: Inventory,
    pub silver: u32,
    /// Items' own models, for their pictures; none for an item drawn by its icon.
    item_meshes: HashMap<u32, Option<ItemMesh>>,
    /// The models as last drawn, by item, place and size, with these settings.
    shown_items: RefCell<(Option<Graphics>, ItemMeshes)>,
    /// Quality glows made so far, by animation, item size and frame.
    glows: HashSet<(&'static str, (usize, usize), usize)>,
    clock: f64,
    /// The last thing that couldn't be done and why, and when it was said.
    refused: Option<(String, f64)>,
    /// Each icon's `opaque_bounds` and `opaque_share`.
    icon_crops: HashMap<String, ([f32; 4], f32)>,
    /// The bag grid's top left, as last drawn.
    grid_at: Vec2,
    /// Where each worn/alternate item sits inside its slot grid (col, row), indexed by `Gear`.
    worn_pos: [[u8; 2]; net::WORN_SLOTS],
    alt_pos: [[u8; 2]; net::WORN_SLOTS],
    pub(crate) font: Font,
    pub(crate) title: Font,
    places: Font,
    pub(crate) pill: Pill,
    orbs: Orbs,
    menu_grip: Grip,
    pub screen: Vec2,
    pub mouse: Vec2,
    /// A controller points at the world with it, whatever of the interface lies there.
    pub aims: bool,
    /// The controller in the player's hands, whose buttons the slots then show.
    pub pad: Option<crate::pad::Family>,
    /// It is at the screen's own buttons, so the chat's show too.
    pub at_hud: bool,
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
    /// The hero's skills it can't cast whether or not they are cool.
    pub(crate) lacks: HashMap<u32, Lack>,
    /// The skills that end what they began when cast again: from when, and until when.
    pub(crate) again: Vec<(u32, f64, f64)>,
    /// Its ninja went through an enemy just now: a Q opens a wound.
    pub(crate) pierced: bool,
    /// Its warrior parried a heavy blow just now: Dash stuns.
    pub(crate) parried: bool,
    /// Its monk has struck in Oblivion, and can let it go.
    pub(crate) lets_go: bool,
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
    chat_messages: Vec<Logged>,
    /// Each line with the message it is of, wrapped to a width.
    chat_cache: Option<(f32, Vec<(usize, Vec<Piece>)>)>,
    pub chat_bubble: Option<(String, f64)>,
    /// Lines sent and not yet handed to the server: channel, whom to, what.
    pub said: Vec<(u8, String, String, u32)>,
    chat_scroll: usize,
    chat_log_rect: Option<(Vec2, Vec2)>,
    chat_scrolled: f64,
    /// The lines the slider asks for, and those there is room for now.
    chat_lines: usize,
    chat_room: usize,
    /// `chat_room` as drawn, gliding to it, and how far the old messages have come back.
    chat_rise: f32,
    chat_shown: f32,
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
    /// The bosses in sight, for the maps.
    pub bosses: Vec<(String, Vec2)>,
    team_selected: Option<u32>,
    team_settings: bool,
    team_rules: net::TeamRules,
    team_requests: Vec<TeamRequest>,
    marry_requests: Vec<(u32, String)>,
    /// When the hero last struck, cast or was struck.
    pub fought_at: f64,
    trade_requests: Vec<(u32, String)>,
    /// What was asked when a button under it was pressed.
    asked: Option<(u8, u32)>,
    pub bank_locks: Vec<net::BankSlot>,
    /// What the hero is asked about before it is gone: its bag slot and the shop it goes to,
    /// if not the ground.
    losing: Option<(usize, Stack, Option<u32>)>,
    /// A dye about to be used.
    dyeing: Option<(usize, Stack)>,
    /// The garment or weapon look it is asked about before it is bought, and the shop.
    /// An item, its seller, and whether it is only lent.
    buying: Option<(u32, u32, bool)>,
    pub marry_acts: Vec<(u32, bool)>,
    pub(crate) pm: pm::PmUi,
    /// The hero's name and appearance, for its own whispers.
    pub me: String,
    /// Its role as others see it.
    pub me_role: net::Role,
    /// Whether a line that begins with / is an order.
    pub moderates: bool,
    pub orders: Vec<String>,
    me_body: u32,
    me_face: u16,
    npc_dialog: Option<NpcDialogUi>,
    pub npc_replies: Vec<(u8, String)>,
    bank: Option<bank::BankUi>,
    booth: Option<booth::BoothUi>,
    face: Option<face::FaceUi>,
    pub face_pick: Option<u16>,
    /// Whether the flags to choose from are open.
    flags: bool,
    pub flag_pick: Option<Option<String>>,
    bless: Option<bless::BlessUi>,
    /// The bag slot whose stack is to be blessed.
    pub bless_ask: Option<(usize, Stack)>,
    breed: Option<breed::BreedUi>,
    /// The major and minor steed to breed, by bag slot, and whether for the new breed.
    pub breed_ask: Option<((usize, Stack), (usize, Stack), bool)>,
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
    /// The shop, bank, booth or trade opened the bag, so the bag closes with it.
    shop_bag: bool,
    pub shop_acts: Vec<ShopAct>,
    /// The looks of the hero's account.
    pub wardrobe: looks::Wardrobe,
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
    pub subclass_acts: Vec<net::SubclassAct>,
    /// The hero as the subclass window reads it.
    subclasses: net::Subclasses,
    level: u32,
    dead: bool,
    tree: Option<tree::TreeView>,
    /// Trees the hero is to have, for the server.
    pub tree_acts: Vec<net::Tree>,
    held_tree: net::Tree,
    /// It with the points put on it that are not confirmed yet.
    tree_plan: Option<net::Tree>,
    tree_search: TextInput,
    /// The nodes it finds.
    tree_found: Vec<usize>,
}

impl Ui {
    pub fn new(vfs: &Vfs) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        let mut controls = read_controls(&read("ini/GUI.ini")?);
        // `Chat.dll`'s windows: its own GUI file, whose window numbers GUI.ini doesn't use.
        for (key, chat) in read_controls(&vfs.read("ini/CHATGUI.ini").unwrap_or_default()) {
            let chat = Control {
                base: 0,
                stacked: false,
                ..chat
            };
            controls.entry(key).or_insert(chat);
        }
        // The character frame starts below the level orb and ends one pixel inside the art.
        let sheet_close = Vec2::Y * 30.0 + close_pos(SHEET_SIZE.x - 1.0);
        let ask = controls.get("0-456").map_or(Vec2::ZERO, |c| c.size);
        let row =
            |slots: usize| Vec2::new(Grip::STEP + (slots - 1) as f32 * MENU_STEP + 51.0, MENU_H);
        for (key, base, pos, size) in [
            ("0-noble", 0, (100., 50.), Vec2::new(684., 512.)),
            ("noble-amount", 0, (106., 161.), Vec2::new(105., 20.)),
            ("0-bank", 0, (32., 45.), Vec2::new(462., 524.)),
            (breed::WINDOW, 0, (190., 60.), breed::WINDOW_SIZE),
            ("0-quest", 0, (292., 64.), Vec2::new(440., 516.)),
            ("bank-name", 0, (0., 0.), Vec2::new(103., 18.)),
            ("bank-silver", 0, (185., 0.), Vec2::new(119., kit::PILL_H)),
            ("0-menu", 0, (0., 0.), row(MENU.len())),
            ("0-skills", 0, (0., 0.), row(QUICK)),
            ("0-items", 0, (0., 0.), bar::SIZE),
            (view::WINDOW_KEY, 6, (762., 65.), view::WINDOW_SIZE),
            (view::CLOSE_KEY, 6, sheet_close.into(), CLOSE_SIZE),
            (booth::WINDOW_KEY, 0, (24., 96.), booth::WINDOW_SIZE),
            (booth::ASK_KEY, 5, (367., 330.), booth::ASK_SIZE),
            ("booth-price", 0, (0., 0.), Vec2::new(180., 22.)),
            ("booth-hawk-input", 0, (0., 0.), Vec2::new(250., 22.)),
            (
                broadcast::WINDOW_KEY,
                1,
                (100., 52.),
                broadcast::WINDOW_SIZE,
            ),
            (pm::WINDOW_KEY, 1, (212., 90.), pm::WINDOW_SIZE),
            (friends::LIST_KEY, 1, (16., 140.), friends::LIST_SIZE),
            (pm::BLACK_KEY, 5, (388., 280.), pm::BLACKLIST_SIZE),
            (pm::HISTORY_KEY, 5, (232., 140.), pm::HISTORY_SIZE),
            ("0-456", 2, (371., 198.), ask),
            ("0-gift", 5, (240., 50.), gifts::WINDOW),
            ("0-country", 5, (265., 94.), flag::SIZE),
            ("0-heart", 5, (246., 107.), gifts::HEART_SIZE),
        ] {
            let c = controls.entry(key.into()).or_default();
            (c.base, c.pos, c.size) = (base, pos.into(), size);
        }
        // The chat's windows, bottom-left anchored (Base 8), placed in GUI.ini's 1024 × 768.
        let bar = Vec2::new(CHAT_X, 768.0 - kit::ORB_SHOWN.y - CHAT_ORB_GAP - CHAT_BAR.y);
        let mut place = |key: &str, pos: Vec2, size: Option<Vec2>| {
            controls.entry(key.into()).and_modify(|c| {
                c.pos = pos;
                c.size = size.unwrap_or(c.size);
            });
        };
        place("131-1027", sheet_close, Some(CLOSE_SIZE));
        place("451-1180", close_pos(PANEL_SIZE.x), Some(CLOSE_SIZE));
        // The team window's buttons in a row under the faces, the leader's options hanging from
        // theirs.
        let team = Vec2::new(290.0, 104.0);
        place("0-141", Vec2::new(380.0, 0.0), Some(team));
        for (i, id) in [1640, 1641, 1648, 1649].into_iter().enumerate() {
            let at = Vec2::new(15.0 + 66.0 * i as f32, 68.0);
            place(&format!("141-{id}"), at, Some(arena::SMALL));
        }
        for i in 0..5 {
            let at = Vec2::new(17.0 + 49.0 * i as f32, 15.0);
            place(&format!("141-{}", 1643 + i), at, None);
        }
        place("141-1642", close_pos(team.x), Some(CLOSE_SIZE));
        place("0-268", Vec2::new(527.0, 92.0), None);
        for i in 0..3 {
            let at = Vec2::new(0.0, 24.0 * i as f32);
            place(&format!("268-{}", 1650 + i), at, Some(TEAM_RULE));
        }
        place("0-145", bar, Some(CHAT_BAR));
        place("145-1094", Vec2::new(1.0, 1.0), None);
        place("145-1096", Vec2::new(CHAT_BAR.x - 22.0, 3.0), None);
        let menu = Vec2::new(2.0, 1.0 - CHANNELS.len() as f32 * CHANNEL_STEP);
        place("0-174", bar + menu, None);
        for (i, (_, key)) in CHANNELS.iter().rev().enumerate() {
            place(key, Vec2::new(0.0, i as f32 * CHANNEL_STEP), None);
        }
        place("428-1681", Vec2::new(9.0, 16.0), None);
        let emotes = EMOTE_TAB.y + EMOTE_PAGE.y + 2.0 * EMOTE_PAD.y + 4.0;
        place(
            "0-367",
            bar - Vec2::new(0.0, emotes),
            Some(EMOTE_PAGE + 2.0 * EMOTE_PAD + Vec2::Y * EMOTE_TAB.y),
        );
        for (key, y) in [("451-3039", 77.0), ("451-3040", 315.0)] {
            controls.entry(key.into()).and_modify(|c| c.pos.y = y);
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
        // Lowest precedence first.
        let art = ["chat.ANI", "Control1.Ani", "Control.Ani", "Magic.Ani"]
            .map(|file| vfs.read(&format!("ani/{file}")).unwrap_or_default());
        let pictures = tq::map::AniTable::parse_many(&art.each_ref().map(Vec::as_slice));
        // The longest list by far.
        let icons = read("ani/ItemMinIcon.Ani")?;
        let parse = move || tq::map::AniTable::parse(&icons);
        #[cfg(target_arch = "wasm32")]
        let icons = parse();
        #[cfg(not(target_arch = "wasm32"))]
        let icons = std::thread::spawn(parse);
        let orbs = Orbs::new(vfs)?;
        let ani = |file: &str| vfs.read(file).map(|d| tq::map::ani(&d)).unwrap_or_default();
        let first = |frames: Option<Vec<String>>| frames.and_then(|f| f.into_iter().next());
        let mut common = ani("ani/common.ani");
        let slot_fx = ani("ani/effect.ani");
        let emotion_ani = ani("ani/emotionico.ani");
        let emotions = (0..)
            .map_while(|i| emotion_ani.get(&format!("icon{i}")).cloned())
            .collect();
        Ok(Self {
            on_page: false,
            magics: crate::skill::load(vfs)?,
            prefs: Default::default(),
            quick: [None; QUICK],
            quick_file: None,
            choice: [None; QUICK],
            exp_shown: 0.0,
            day_jar: false,
            errand: 0,
            jar: Default::default(),
            honor: 0,
            thieves: 0,
            arena_wins: [0; 2],
            glint: None,
            shared: [false; QUICK],
            chooser: None,
            bar: bar::Bar::default(),
            controls,
            pictures,
            #[cfg(target_arch = "wasm32")]
            icons,
            #[cfg(not(target_arch = "wasm32"))]
            icons: icons.join().unwrap(),
            slot_fx,
            hero_icon: first(ani("ani/MiniMap.Ani").remove("hero")),
            dialog_bubble: common.remove("dialog").unwrap_or_default(),
            arrow_icon: first(common.remove("noarrow")),
            rope: false,
            cylinder: None,
            cards: Vec::new(),
            lucky_rest: 0.0,
            emotions,
            silver: 0,
            inv: Inventory::default(),
            item_meshes: HashMap::new(),
            shown_items: RefCell::default(),
            glows: HashSet::new(),
            clock: 0.0,
            refused: None,
            icon_crops: HashMap::new(),
            grid_at: Vec2::ZERO,
            worn_pos: [[0, 0]; net::WORN_SLOTS],
            alt_pos: [[0, 0]; net::WORN_SLOTS],
            font: Font::text(vfs)?,
            title: Font::title(vfs)?,
            places: Font::places(vfs)?,
            pill: Pill::new(vfs)?,
            tree: None,
            tree_acts: Vec::new(),
            held_tree: Default::default(),
            tree_plan: None,
            tree_search: TextInput::new(24),
            tree_found: Vec::new(),
            orbs,
            menu_grip: Grip::new(),
            screen: Vec2::new(1024.0, 768.0),
            mouse: Vec2::ZERO,
            aims: false,
            pad: None,
            at_hud: false,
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
            lacks: HashMap::new(),
            again: Vec::new(),
            pierced: false,
            parried: false,
            lets_go: false,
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
            chat_scrolled: 0.0,
            chat_lines: CHAT_LINES,
            chat_room: CHAT_LINES,
            chat_rise: CHAT_LINES as f32,
            chat_shown: 0.0,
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
            bosses: Vec::new(),
            team: Vec::new(),
            team_selected: None,
            team_settings: false,
            team_rules: net::TeamRules::default(),
            team_requests: Vec::new(),
            marry_requests: Vec::new(),
            fought_at: f64::NEG_INFINITY,
            trade_requests: Vec::new(),
            asked: None,
            bank_locks: Vec::new(),
            losing: None,
            dyeing: None,
            buying: None,
            marry_acts: Vec::new(),
            pm: pm::PmUi::new(),
            me: String::new(),
            me_role: net::Role::default(),
            moderates: false,
            orders: Vec::new(),
            me_body: 3,
            me_face: 0,
            npc_dialog: None,
            npc_replies: Vec::new(),
            bank: None,
            booth: None,
            face: None,
            face_pick: None,
            flags: false,
            flag_pick: None,
            bless: None,
            bless_ask: None,
            breed: None,
            breed_ask: None,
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
            wardrobe: looks::Wardrobe::default(),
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
            return Some(self.row_home(group) + self.offset(group));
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
        Some(c.pos + Vec2::new(x, y) + self.group(id).map_or(Vec2::ZERO, |g| self.offset(g)))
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

    /// How far a window was moved from where it opens.
    fn offset(&self, group: &str) -> Vec2 {
        self.offsets.get(group).copied().unwrap_or_default()
    }

    /// Whether the mouse holds this control down.
    fn held(&self, key: &str) -> bool {
        self.down.as_deref() == Some(key)
    }

    /// The first frame of an effect of `ani/effect.ani`.
    fn effect_picture(&self, section: &str) -> Option<String> {
        self.slot_fx.get(section)?.first().cloned()
    }

    pub(crate) fn picture(&self, section: &str, frame: usize) -> Option<&str> {
        self.pictures
            .get(section, frame)
            .or_else(|| self.pictures.first(section))
    }

    fn icon(&self, id: u32) -> Option<&str> {
        rules::gear::icons(id)
            .iter()
            .find_map(|section| self.icons.first(section))
    }

    /// Draws a picture; nothing while it loads.
    pub(crate) fn pic(&self, pen: &mut Pen, path: &str, at: Vec2) {
        if let Some(size) = pen.gfx.texture_size(path) {
            pen.f.sprite(path, at, size);
        }
    }

    /// The same by its section and frame.
    fn pic_of(&self, pen: &mut Pen, section: &str, frame: usize, at: Vec2) {
        if let Some(path) = self.picture(section, frame) {
            self.pic(pen, path, at);
        }
    }

    pub(crate) fn icon_at(&self, pen: &mut Pen, id: u32, at: Vec2, box_size: Vec2, size: f32) {
        if let Some(path) = self.icon(id) {
            let at = at + ((box_size - size) / 2.0).floor();
            pen.picture(path, at, Vec2::splat(size));
            self.scroll_label(pen, id, at, Vec2::splat(size), false);
        }
    }

    fn scroll_label(&self, pen: &mut Pen, id: u32, at: Vec2, size: Vec2, on_bar: bool) {
        let Some(map) = data::get().item(id).and_then(|item| item.teleport) else {
            return;
        };
        let Some(label) = data::try_text(&format!("scroll_{}", map.key())) else {
            return;
        };
        let px = 11.0_f32.min(size.x * 0.32);
        let (top, bottom) = self.title.figures(px);
        let inset = 3.0;
        let offset = if on_bar {
            Vec2::new(size.x - inset - self.title.width(label, px), inset - top)
        } else {
            Vec2::new(inset, size.y - inset - bottom)
        };
        let at = at + offset.round();
        if on_bar {
            pen.edged(&self.title, label, at, px, kit::CREAM, true);
        } else {
            pen.shaded(&self.title, label, at, 1.0, px, kit::CREAM);
        }
    }

    /// Draws a control's own picture, frame 1 while `on`, and makes it clickable.
    fn control(&mut self, pen: &mut Pen, key: &str, on: bool) {
        let section = self.controls.get(key).and_then(|c| c.ani.clone());
        self.control_as(pen, key, section.as_deref(), on);
    }

    /// The same with a picture GUI.ini doesn't name.
    fn control_as(&mut self, pen: &mut Pen, key: &str, section: Option<&str>, on: bool) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        if self.controls.get(key).is_some_and(|c| c.stacked) {
            let frames = section
                .and_then(|a| self.pictures.frames_vec(a))
                .unwrap_or_default();
            let mut y = 0.0;
            for path in frames {
                self.pic(pen, &path, at + Vec2::new(0.0, y));
                y += pen.gfx.texture_size(&path).map_or(0.0, |s| s.y);
            }
        } else if let Some(section) = section {
            self.pic_of(pen, section, on as usize, at);
        }
        self.touch(key, at, size, !key.starts_with("0-"));
    }

    /// A button GUI.ini leaves bare, in the picture other windows give theirs; frame 1 held.
    fn button(&mut self, pen: &mut Pen, key: &str, section: &str) {
        let held = self.held(key);
        self.control_as(pen, key, Some(section), held);
    }

    /// A button of ours where GUI.ini puts one, as wide as its label needs; pressed while held.
    fn pill(&mut self, pen: &mut Pen, key: &str, label: &str) {
        let Some(at) = self.at(key) else { return };
        // The channel buttons are one column, as wide as its longest label.
        let min = CHANNELS
            .iter()
            .map(|(c, _)| self.pill.width(c.label()))
            .fold(self.size(key).x, f32::max);
        self.pill_at(pen, key, at, min, label);
    }

    /// Words of size `px`, or smaller to be no wider than `width`.
    fn fitted(&self, pen: &mut Pen, s: &str, at: Vec2, width: f32, px: f32, color: [f32; 4]) {
        let px = self.font.fit(s, width, px);
        pen.text(&self.font, s, at, px, color);
    }

    fn text(&self, pen: &mut Pen, key: &str, s: &str) {
        if let Some(at) = self.at(key) {
            pen.text(&self.font, s, at, PX, WHITE);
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

    fn spot_reserved(&self, spot: Spot) -> bool {
        matches!(spot, Spot::Bag(i) if self.reserved(i))
    }

    pub(crate) fn restore_gear_pos(&mut self, worn: &[[u8; 2]], alt: &[[u8; 2]]) {
        let all =
            |kept: &[[u8; 2]]| std::array::from_fn(|i| kept.get(i).copied().unwrap_or([0, 0]));
        (self.worn_pos, self.alt_pos) = (all(worn), all(alt));
    }

    /// Moves a thing between bag and body, and asks the server to.
    fn swap(&mut self, hero: &Hero, from: Spot, to: Spot) -> bool {
        self.swap_as((hero.profession, hero.level, hero.body), from, to)
    }

    fn swap_as(&mut self, who: (Profession, u32, u32), from: Spot, to: Spot) -> bool {
        if self.spot_reserved(from) || self.spot_reserved(to) {
            self.refuse("item_reserved");
            return false;
        }
        if self.inv.locked(from) || self.inv.locked(to) {
            return false;
        }
        let before = [self.inv.worn, self.inv.alt];
        let swapped = self.inv.swap(who.0, who.1, who.2, from, to);
        if swapped {
            // Another of its kind may lie there now.
            if [from, to]
                .iter()
                .any(|s| matches!(s, Spot::Bag(i) if self.blessing(*i)))
            {
                self.bless_empty();
            }
            let sets = [
                (before[0], self.inv.worn, &mut self.worn_pos),
                (before[1], self.inv.alt, &mut self.alt_pos),
            ];
            for (was, now, places) in sets {
                for gear in Gear::ALL {
                    let i = gear as usize;
                    let id = now[i].map(|s| s.id);
                    if id != was[i].map(|s| s.id) {
                        places[i] = id.map_or([0, 0], |id| rules::gear::default_gear_pos(gear, id));
                    }
                }
            }
            match (from, to) {
                (_, Spot::Worn(_) | Spot::Alt(_)) => self.sounds.push("sound/Equip.wav"),
                (Spot::Worn(_) | Spot::Alt(_), _) => self.sounds.push("sound/Unequip.wav"),
                _ => {}
            }
            self.item_acts.push(ItemAct::Swap { from, to });
        }
        swapped
    }

    fn arrow_reserve(&self, hero: &Hero) -> u32 {
        self.inv
            .bag
            .iter()
            .enumerate()
            .filter_map(|(i, slot)| {
                let s = slot.filter(|s| rules::gear::is_arrow(s.id))?;
                (!self.reserved(i)
                    && rules::gear::can_equip(hero.profession, hero.level, s.id, Gear::Left))
                .then_some(s.amount)
            })
            .sum()
    }

    pub fn available_arrows(&self, hero: &Hero, need: u32) -> Option<Stack> {
        let kept = |i| self.reserved(i);
        self.inv
            .available_arrows(hero.profession, hero.level, need, kept)
    }

    pub fn available_arrows_up_to(&self, hero: &Hero, want: u32) -> Option<Stack> {
        let kept = |i| self.reserved(i);
        self.inv
            .available_arrows_up_to(hero.profession, hero.level, want, kept)
    }

    pub fn ready_arrows(&mut self, hero: &Hero, need: u32) -> Option<Stack> {
        let kept: [bool; BAG] = std::array::from_fn(|i| self.reserved(i));
        self.inv
            .ready_arrows(hero.profession, hero.level, need, |i| kept[i])
    }

    pub fn ready_arrows_up_to(&mut self, hero: &Hero, want: u32) -> Option<Stack> {
        let kept: [bool; BAG] = std::array::from_fn(|i| self.reserved(i));
        self.inv
            .ready_arrows_up_to(hero.profession, hero.level, want, |i| kept[i])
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
        cards: Option<Vec<cards::Card>>,
        shield: u32,
        effects: &mut crate::effect::EffectDb,
        models: (&Vfs, &RoleDb),
        figure: impl FnOnce(&mut Gfx, &mut Frame, &mut crate::effect::EffectDb, Vec2, bool),
        view_figure: impl FnOnce(&mut Gfx, &mut Frame, &mut crate::effect::EffectDb, Vec2),
        mut dressed: impl FnMut(&mut Gfx, &mut Frame, &mut crate::effect::EffectDb, &mall::Worn),
    ) {
        let pen = &mut Pen::new(gfx, f, dpi);
        self.wearer = (hero.profession, hero.level, hero.body);
        if self.screen != screen {
            self.screen = screen;
            self.fit_screen();
        }
        self.scale = dpi;
        self.clock = now;
        self.pill.under = self
            .control_at(self.mouse)
            .map(|&(_, at, size, _)| (at, size));
        self.under = self.layer_at(self.mouse);
        self.layers.clear();
        self.hot.clear();
        pen.f.clear();
        pen.f.snap = dpi;
        let dt = ((now - self.last_draw) / 1000.0).clamp(0.0, 0.05) as f32;
        self.last_draw = now;
        self.follow_mouse(dt);
        self.settle_row(dt);
        if self.held("357-1198")
            && let Some(at) = self.chat_slider_at()
        {
            let up = at.y - (self.mouse.y - self.slider_grab);
            let lines = (self.chat_rise + up / CHAT_LINE).round();
            self.chat_lines = lines.clamp(1.0, CHAT_LINES_MOST as f32) as usize;
        }
        self.glide_chat(dt);

        let stats = hero.stats(self.worn_items());
        self.profession = hero.profession.0;
        self.know_hero(hero.level, hero.dead(), &hero.subclasses);

        self.layer(pen, "chat", Self::chat);
        // Both first: they stand edge to edge.
        let rows = [("0-menu", MENU.len()), ("0-skills", QUICK)];
        pen.shadow(|pen| {
            for (row, count) in rows {
                let Some(at) = self.at(row) else { continue };
                self.menu_grip.draw(pen, at);
                for i in 0..count {
                    let at = at + Vec2::X * (Grip::STEP + i as f32 * MENU_STEP);
                    pen.picture(kit::EMPTY_BUTTON, at, kit::BUTTON);
                }
            }
        });
        if let Some(at) = self.at("0-menu") {
            self.menu_grip.draw(pen, at);
            if let Some(family) = self.pad {
                let key = (crate::pad::Key::Select, family);
                let cap = at + Vec2::new((Grip::STEP - 19.0) / 2.0, MENU_H - 20.0);
                crate::pad::draw_key(pen, &self.title, key, cap, 19.0);
            }
            self.touch("0-menu", at, Vec2::new(Grip::STEP, MENU_H), false);
        }
        for (key, mut art) in MENU {
            let open = match key {
                "130-1503" => self.sheet.is_some(),
                "130-1007" => self.bag,
                "403-2542" => self.arena.open.is_some(),
                "130-1009" => self.quest,
                "130-1024" => self.pm.list_open,
                "130-1006" => {
                    let mode = PK_MODES.iter().find(|(m, _)| *m == hero.pk_mode);
                    art = mode.map_or(art, |(_, art)| art);
                    self.pk_flashing(hero.pk_mode, now)
                }
                _ => false,
            };
            let held = open || self.held(key);
            let Some(at) = self.at(key) else { continue };
            self.menu_button(pen, art, at, held);
            self.touch(key, at, self.size(key), true);
        }
        if self.pk_open
            && let Some(button) = self.at("130-1006")
        {
            for (i, (_, art)) in PK_MODES.iter().enumerate() {
                let key = format!("191-{i}");
                let left = (PK_MODES.len() - i - 1) as f32 * PK_BUTTON.x;
                let at = button - Vec2::new(1.0 + left, PK_GAP + PK_BUTTON.y);
                let held = self.held(&key);
                self.menu_button(pen, art, at, held);
                self.touch(key, at, PK_BUTTON, true);
            }
        }
        if !hero.dead() {
            self.orbs.danger(pen, self.screen, now);
        }
        self.layer(pen, "skills", Self::skill_row);
        self.layer(pen, "items", Self::item_bar);
        self.layer(pen, "view button", Self::view_button);
        self.layer(pen, "exp", |ui, pen| {
            ui.exp_bar(pen, hero);
        });
        // Over the rows.
        self.orbs.update(
            (hero.hp, stats.max_hp),
            shield,
            hero.mp as f32 / stats.max_mp.max(1) as f32,
            now,
        );
        let cut = kit::ORB_CUT * kit::ORB_SIDE;
        let shown = kit::ORB_SHOWN;
        let y = self.screen.y - cut.y;
        let right = self.screen.x - kit::ORB_SIDE + cut.x;
        for (mana, x, left) in [(false, -cut.x, 0.0), (true, right, self.screen.x - shown.x)] {
            self.orbs.draw(pen, Vec2::new(x, y), mana, now);
            let at = Vec2::new(left, self.screen.y - shown.y);
            self.touch("0-orb", at, shown, false);
        }
        // Under the minimap with its buttons, and the windows.
        if self.big_map {
            self.layer(pen, "big map", |ui, pen| {
                ui.big_map(pen, world, hero.pos, &hero.trail(world));
            });
        }
        self.layer(pen, "minimap", |ui, pen| {
            ui.minimap(pen, hero.run, world, hero.pos, &hero.trail(world));
        });
        let woman = hero.body <= 2;
        self.layer(pen, "cards", |ui, pen| {
            if let Some(mut cards) = cards {
                let ready = ui.gifts.free(hero.level);
                if ready || !woman && hero.level >= net::FREE_GIFT_LEVEL {
                    let word = match (woman, ready) {
                        (true, _) => "card_free_kiss",
                        (false, true) => "card_free_flower",
                        (false, false) => "card_flower_sent",
                    };
                    cards.push(cards::Card {
                        face: cards::Face::Free(ready),
                        name: data::text(word).into(),
                        left: None,
                    });
                }
                ui.show_cards(pen, cards, woman, now);
            }
        });
        self.layer(pen, "broadcast banner", |ui, pen| {
            ui.broadcast_banner(pen, effects, models.0);
        });
        if let Some(panel) = self.action_panel {
            self.layer(pen, "emotes", |ui, pen| ui.action_panel(pen, panel));
        }
        let windows = self.layers.len();
        for (open, group) in [
            (self.sheet.is_some(), "131"),
            (self.shop.is_some(), "152"),
            (self.bag, "153"),
            (self.view_equip.is_some(), "258"),
        ] {
            if open {
                self.open_lower(group);
            }
        }

        // What the hero has is read as the game starts, so that the bag opens without a wait. A
        // browser would have to wait for each file.
        let first = !cfg!(target_arch = "wasm32") && self.item_meshes.is_empty();
        if self.bag
            || first
            || self.bank.is_some()
            || self.shop.is_some()
            || self.view_equip.is_some()
            || matches!(self.sheet, Some(Page::Equipment | Page::Alternate))
        {
            self.load_meshes(pen.gfx, models);
        }
        if self.sheet.is_some() {
            self.layer(pen, "0-131", |ui, pen| {
                ui.draw_sheet(pen, hero, &stats);
                if let Some((feet, alt)) = ui.figure() {
                    figure(pen.gfx, pen.f, effects, feet, alt);
                }
            });
        }
        if self.view_equip.is_some() {
            self.layer(pen, "0-258", |ui, pen| {
                ui.view_window(pen);
                if let Some(feet) = ui.view_figure() {
                    view_figure(pen.gfx, pen.f, effects, feet);
                }
            });
        }
        if self.bag {
            self.layer(pen, "0-153", |ui, pen| ui.bag_window(pen, hero));
        }
        self.layer(pen, "0-141", Self::team_window);
        if self.trade.is_some() {
            self.layer(pen, "0-137", |ui, pen| ui.trade_window(pen, hero));
        }
        if self.shop.is_some() {
            self.layer(pen, "0-152", |ui, pen| {
                ui.shop_window(pen);
                for worn in ui.mall_figures() {
                    dressed(pen.gfx, pen.f, effects, &worn);
                }
            });
        }
        if self.bank.is_some() {
            self.layer(pen, "0-bank", Self::bank_window);
        }
        if self.booth.as_ref().is_some_and(|b| b.visible) {
            self.layer(pen, "0-booth", Self::booth_window);
        }
        self.layer(pen, "0-broadcast", Self::broadcast_window);
        if self.face.is_some() {
            self.layer(pen, "0-212", Self::face_window);
        }
        if self.flags {
            self.layer(pen, "0-country", Self::flag_window);
        }
        if self.bless.is_some() {
            self.layer(pen, "0-426", |ui, pen| {
                ui.bless_window(pen, effects, models.0);
            });
        }
        if self.breed.is_some() {
            self.layer(pen, breed::WINDOW, |ui, pen| {
                ui.breed_window(pen, effects, models.0);
            });
        }
        if self.nobility.page.is_some() || self.held("noble-open") {
            self.layer(pen, "0-noble", |ui, pen| ui.noble_window(pen, woman));
        }
        self.layer(pen, "0-gift", |ui, pen| ui.gift_window(pen, woman));
        if self.arena.open.is_some() {
            self.layer(pen, "0-402", Self::arena_window);
        }
        if self.arena.has_ranking() {
            self.layer(pen, "arena ranking", Self::arena_ranking);
        }
        if matches!(self.arena.state, net::ArenaState::Fighting { .. }) {
            self.layer(pen, "arena score", Self::arena_score);
        }
        if matches!(self.arena.state, net::ArenaState::Called { .. }) {
            self.layer(pen, "arena call", Self::arena_call);
        }
        if self.arena.has_result() {
            self.layer(pen, "arena result", Self::arena_result);
        }
        if self.npc_dialog.is_some() {
            self.layer(pen, "npc", Self::npc_dialog_window);
        }
        if self.subclass {
            self.layer(pen, "0-594", |ui, pen| ui.subclass_window(pen));
        }
        if self.quest {
            self.layer(pen, "0-quest", |ui, pen| ui.quest_window(pen, hero));
        }
        self.layer(pen, "tree", |ui, pen| ui.tree_window(pen, hero));
        self.layer(pen, "pm", Self::pm_windows);
        if self.path.menu_open() {
            self.layer(pen, "path", Self::path_menu);
        }
        self.layer(pen, "0-heart", Self::heart_window);
        self.layer(pen, "booth start", Self::booth_start_window);
        self.stack_windows(pen.f, windows);
        if self.exit {
            self.layer(pen, "exit", Self::exit_window);
        }
        if self.chooser.is_some() {
            self.layer(pen, "chooser", |ui, pen| ui.chooser(pen, &hero.skills));
        }
        if self.bar.chooser.is_some() {
            self.layer(pen, "bar chooser", |ui, pen| {
                ui.bar_chooser(pen, &hero.skills)
            });
        }
    }

    fn exit_window(&mut self, pen: &mut Pen) {
        if !self.exit {
            return;
        }
        let Some(at) = self.at("0-454") else { return };
        let size = self.size("0-454");
        self.control(pen, "0-454", false);
        pen.fill(at, size, [0.0, 0.0, 0.0, 0.6]);
        let question = data::text("exit_question");
        let px = 17.;
        let x = ((size.x - self.font.width(question, px)) * 0.5).round();
        let pos = at + Vec2::new(x, 18.);
        pen.shaded(&self.font, question, pos, 1.0, px, [1., 0.78, 0.32, 1.]);
        let width = 120.;
        let center = at + Vec2::X * ((size.x - width) * 0.5);
        for (key, label, offset) in [
            ("454-1669", "exit_game", Vec2::new(-64., 50.)),
            ("454-1672", "exit_switch", Vec2::new(64., 50.)),
            ("454-settings", "settings", Vec2::new(-64., 83.)),
            ("454-1671", "exit_resume", Vec2::new(64., 83.)),
        ] {
            self.pill_at(pen, key, center + offset, width, data::text(label));
        }
    }

    /// A button with `label` on it, at least `min` wide: held while the mouse holds it.
    fn pill_at(&mut self, pen: &mut Pen, key: &str, at: Vec2, min: f32, label: &str) -> Vec2 {
        let look = Look::held(self.held(key));
        let size = self.pill.show(pen, at, min, label, look);
        self.touch(key, at, size, true);
        size
    }

    /// Draws one window. It shows once its pictures are in, so its words never come before its
    /// frame.
    fn layer(&mut self, pen: &mut Pen, name: &'static str, draw: impl FnOnce(&mut Self, &mut Pen)) {
        let (draws, hot) = (pen.f.cut(), self.hot.len());
        let window = pen.gfx.begin_window(pen.f, name);
        let at = name.starts_with("0-").then(|| self.at(name)).flatten();
        let prev = at.and_then(|p| pen.f.set_snap_origin(p));
        self.drawing = Some(name);
        draw(self, pen);
        self.drawing = None;
        pen.f.restore_snap_origin(prev);
        pen.gfx.end_window(pen.f, window);
        self.layers.push(Layer {
            name,
            draws: draws..pen.f.cut(),
            hot: hot..self.hot.len(),
        });
    }

    /// Puts the layers from `first` on in the order the player opened or last touched them.
    fn stack_windows(&mut self, f: &mut Frame, first: usize) {
        let mut windows = self.layers.split_off(first);
        self.stack
            .retain(|&name| windows.iter().any(|w| w.name == name && !w.hot.is_empty()));
        for w in &windows {
            if !w.hot.is_empty() && !self.stack.contains(&w.name) {
                self.stack.push(w.name);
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
            self.pk_flash = match mode {
                net::PkMode::Pk => Some((now, PK_FLASH_FREE_MS)),
                _ => prev.map(|_| (now, PK_FLASH_OTHER_MS)),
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
    fn menu_button(&self, pen: &mut Pen, art: &str, at: Vec2, held: bool) {
        let path = format!("art/menu_{art}.png");
        let tint = if held { MENU_HELD } else { WHITE };
        if !pen.tinted(&path, at, kit::BUTTON, tint) {
            return;
        }
        let word = data::text(&format!("menu_{art}"));
        let px = self.title.fit(word, kit::BUTTON.x - 5.0, MENU_PX);
        let (_, bottom) = self.title.figures(px);
        let x = (kit::BUTTON.x - self.title.width(word, px)) / 2.0;
        let at = pen.f.snap_point(at + Vec2::new(x, 42.0 - bottom));
        let color = std::array::from_fn(|i| MENU_WORD[i] * tint[i]);
        pen.edged(&self.title, word, at, px, color, false);
    }

    /// Moves what's being dragged to the mouse: a row (`row_offset`), both rows, or a window.
    fn follow_mouse(&mut self, dt: f32) {
        if let Some((group, grab)) = self.moving
            && self.together
        {
            let mut shift = self.mouse - grab - self.offset(group);
            for g in ROWS {
                shift = self.on_screen(g, self.offset(g) + shift) - self.offset(g);
            }
            for g in ROWS {
                *self.offsets.entry(g).or_default() += shift;
            }
        } else if let Some((group, grab)) = self.moving
            && ROWS.contains(&group)
        {
            let target = self.row_offset(group, self.mouse - grab, self.row_target);
            self.row_target = target;
            let mut shown = self.offset(group);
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

    /// Windows whose home or size depends on their contents or the current screen.
    fn layout_window(&mut self, key: &str, home: Vec2, size: Vec2) -> Vec2 {
        let group = self.group(key.strip_prefix("0-").unwrap()).unwrap();
        let control = self.controls.entry(key.into()).or_default();
        (control.base, control.pos, control.size) = (0, home, size);
        let limit = (self.screen - size).max(Vec2::ZERO);
        let offset = self.offsets.entry(group).or_default();
        *offset = offset.clamp(-home, limit - home);
        home + *offset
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
        let skills = self.offset("skills");
        if self.rows_overlap("skills", skills) {
            for group in ROWS {
                self.offsets.remove(group);
            }
        }
    }

    /// Puts things where `file` says the player left them, and keeps it up to date.
    pub fn keep_places_in(&mut self, file: PathBuf) {
        for line in data::files::read(&file).unwrap_or_default().lines() {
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
        let last = if self.bar_lifted() {
            f32::INFINITY
        } else {
            self.bar_at().x - bar::ROW_GAP - width
        };
        let x = ((self.screen.x - width) / 2.0).min(last).floor();
        Vec2::new(x, self.screen.y - ROWS_BOTTOM - MENU_H - lift)
    }

    fn row_pair(&self, group: &str, offset: Vec2) -> (Vec2, Vec2, Vec2, Vec2) {
        let other = if group == "menu" { "skills" } else { "menu" };
        let at = self.row_home(group) + offset;
        let size = self.size(&format!("0-{group}"));
        let lo = self.row_home(other) + self.offset(other) + 1.0;
        let hi = lo + self.size(&format!("0-{other}")) - 2.0;
        (at, size, lo, hi)
    }

    /// Whether a row at `offset` would overlap the other, the brass edge they share aside.
    fn rows_overlap(&self, group: &str, offset: Vec2) -> bool {
        let (at, size, lo, hi) = self.row_pair(group, offset);
        at.x < hi.x && lo.x < at.x + size.x && at.y < hi.y && lo.y < at.y + size.y
    }

    /// A row at `offset`, kept on the screen and its grip out from under the life orb. The mana
    /// orb never reaches one.
    fn on_screen(&self, group: &str, offset: Vec2) -> Vec2 {
        let (home, size) = (self.row_home(group), self.size(&format!("0-{group}")));
        let most = (self.screen - home - size - Vec2::Y * XP_BAR_HEIGHT).max(-home);
        let offset = offset.clamp(-home, most);
        let orb = Vec2::new(kit::ORB_SHOWN.x, self.screen.y - kit::ORB_SHOWN.y);
        let (beside, over) = (orb.x - home.x, orb.y - size.y - home.y);
        if offset == Vec2::ZERO || offset.x >= beside || offset.y <= over {
            offset
        } else if beside <= most.x && beside - offset.x <= offset.y - over {
            Vec2::new(beside, offset.y)
        } else {
            Vec2::new(offset.x, over)
        }
    }

    /// Where a row (`group`, one of `ROWS`) at `offset` docks, if it's that near: over or under
    /// the other with their grips lined up, or at the bottom centre, over or under; never
    /// off the screen or on the other.
    fn row_dock(&self, group: &str, offset: Vec2) -> Option<Vec2> {
        let other = if group == "menu" { "skills" } else { "menu" };
        let theirs = self.offset(other);
        // Offsets are from where each starts, the buttons a row over the skills: `group` is over
        // the other, or under it, by two rows, and over or under the bottom centre by one.
        let row = Vec2::Y * if group == "menu" { ROW_STEP } else { -ROW_STEP };
        [theirs, theirs + 2.0 * row, Vec2::ZERO, row]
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
        let (before, after) = (lo - (at + size), hi - at);
        // Left, right, over, under; and which of them `from` is clear on.
        let pushes = [
            (Vec2::X * before.x, was.x + size.x <= lo.x),
            (Vec2::X * after.x, was.x >= hi.x),
            (Vec2::Y * before.y, was.y + size.y <= lo.y),
            (Vec2::Y * after.y, was.y >= hi.y),
        ];
        let outs: Vec<(Vec2, bool)> = pushes
            .into_iter()
            .map(|(push, side)| (self.on_screen(group, offset + push), side))
            .filter(|(out, _)| !self.rows_overlap(group, *out))
            .collect();
        let near = |a: &&(Vec2, bool), b: &&(Vec2, bool)| {
            let far = |out: Vec2| out.distance(offset);
            far(a.0).total_cmp(&far(b.0))
        };
        (outs.iter().find(|(_, side)| *side))
            .or_else(|| outs.iter().min_by(near))
            .map_or(from, |out| out.0)
    }

    /// A row let go near where it docks springs in, critically damped: no overshoot.
    fn settle_row(&mut self, dt: f32) {
        let Some((group, dock, mut speed)) = self.settle else {
            return;
        };
        let mut offset = self.offset(group);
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
    fn chooser(&mut self, pen: &mut Pen, skills: &[Skill]) {
        let (Some(k), Some(row)) = (self.chooser, self.at("0-skills")) else {
            return;
        };
        let listed = self.keyed(skills, k);
        if listed.len() < 2 {
            self.chooser = None;
            // A hero with no spell there yet learns one in the tree.
            if listed.is_empty() {
                self.tree_search.clear();
                if self.tree.is_none() {
                    self.toggle_tree();
                }
                if let Some(view) = &mut self.tree {
                    view.slot = Some(k);
                }
            }
            return;
        }
        let slot = row + Vec2::new(Grip::STEP + k as f32 * MENU_STEP, 0.0);
        let size = kit::BUTTON;
        let cells = self.popup(pen, (slot, size), listed.len());
        for (id, at) in listed.into_iter().zip(cells) {
            let size = Vec2::splat(SKILL_ICON);
            let form = crate::skill::form(id, self.inv.epic);
            self.spell_art(pen, form, at, size, SPELL_ICON);
            self.cast_look(pen, id, (at, size), COOL_PX);
            if self.quick[k] == Some(id) {
                pen.outline(at, size, kit::BRASS);
            }
            self.touch(format!("choose {id}"), at, size, true);
        }
    }

    /// A chooser's box over a slot (its corner and size), or under it near the screen's top:
    /// where its `count` cells go.
    fn popup(&mut self, pen: &mut Pen, (slot, slot_size): (Vec2, Vec2), count: usize) -> Vec<Vec2> {
        let cols = count.min(CHOOSER_COLUMNS);
        let rows = count.div_ceil(cols);
        let cell = SKILL_ICON;
        let size = Vec2::new(cols as f32, rows as f32) * cell + 2.0 * CHOOSER_PAD;
        let x = (slot.x + (slot_size.x - size.x) / 2.0)
            .floor()
            .clamp(0.0, (self.screen.x - size.x).max(0.0));
        let up = slot.y >= size.y;
        let y = slot.y + if up { 1.0 - size.y } else { slot_size.y - 1.0 };
        let mut at = Vec2::new(x, y);
        // Clear of the buttons, the orbs and the magnifying glass over the slot.
        let covers = |at: Vec2| {
            let under = |(key, a, s, _): &&(String, Vec2, Vec2, bool)| {
                let fixed = key == "0-orb" || key == view::BTN_KEY || key == "ride";
                (fixed || MENU.iter().any(|(k, _)| k == key))
                    && at.cmplt(a + s).all()
                    && a.cmplt(at + size - 1.0).all()
            };
            self.hot.iter().find(under).map(|(_, a, ..)| a.y)
        };
        while up && let Some(top) = covers(at).filter(|top| *top >= size.y) {
            at.y = top - size.y;
        }
        pen.shadow(|pen| pen.fill(at, size, BLACK));
        pen.fill(at, size, kit::WELL);
        pen.outline(at, size, kit::BRASS_DARK);
        self.touch("chooser", at, size, false);
        (0..count)
            .map(|i| {
                let line = if up { rows - 1 - i / cols } else { i / cols };
                at + CHOOSER_PAD + cell * Vec2::new((i % cols) as f32, line as f32)
            })
            .collect()
    }

    /// The hero's spells for key `k`: those the weapon in hand casts, else the last learned.
    fn keyed(&self, skills: &[Skill], k: usize) -> Vec<u32> {
        let of_key =
            |s: &&Skill| (self.magics.get(&s.id)).is_some_and(|m| m.key == Some(k) && !m.passive());
        let ready: Vec<u32> = skills
            .iter()
            .filter(of_key)
            .filter(|s| self.magics[&s.id].held(self.inv.hands()))
            .map(|s| s.id)
            .collect();
        if ready.is_empty() {
            return skills
                .iter()
                .rfind(|s| of_key(s) && !crate::skill::lent(s.id))
                .map(|s| s.id)
                .into_iter()
                .collect();
        }
        ready
    }

    /// Puts each key's spell on it: of several, the one chosen, else the weapon's own.
    pub(crate) fn fit_row(&mut self, skills: &[Skill]) {
        let mut chosen = [false; QUICK];
        self.shared.fill(false);
        let mut best = [None::<(u32, bool)>; QUICK];
        let mut fallback = [None::<u32>; QUICK];
        for s in skills {
            let Some(m) = self.magics.get(&s.id) else {
                continue;
            };
            let Some(k) = m.key.filter(|&k| k < QUICK && !m.passive()) else {
                continue;
            };
            if !crate::skill::lent(s.id) {
                fallback[k] = Some(s.id);
            }
            if m.held(self.inv.hands()) {
                self.shared[k] |= best[k].is_some();
                if self.choice[k] == Some(s.id) {
                    chosen[k] = true;
                }
                let needs = m.weapon != 0;
                if best[k].is_none_or(|(_, prev)| needs >= prev) {
                    best[k] = Some((s.id, needs));
                }
            }
        }
        for k in 0..QUICK {
            self.quick[k] = if chosen[k] {
                self.choice[k]
            } else {
                best[k].map(|(id, _)| id).or(fallback[k])
            };
        }
    }

    /// How far the hero is through its level, between the orbs, where the client had its XP; and
    /// the steed and the quiver by the life orb.
    fn exp_bar(&mut self, pen: &mut Pen, hero: &Hero) {
        let now = self.clock;
        let ratio = hero.exp_ratio();
        // It runs up to what a kill gave; a new level starts it over.
        self.exp_shown = if ratio < self.exp_shown || ratio - self.exp_shown < 1e-4 {
            ratio
        } else {
            self.exp_shown + (ratio - self.exp_shown) * 0.12
        };
        let (ratio, height) = (self.exp_shown, XP_BAR_HEIGHT);
        let time = ((now / 1000.0) % 3600.0) as f32;
        // Tuck the ends under the scrollwork on both orbs.
        let x = (kit::ORB_SHOWN.x - 0.06 * kit::ORB_SIDE).round();
        let at = Vec2::new(x, self.screen.y - height);
        let size = Vec2::new(self.screen.x - 2.0 * x, height);
        let cap = 10.0;
        if size.x > 2.0 * cap {
            if !pen.stretched("art/experience.png", at, size, cap, cap / 107.0) {
                return;
            }
            if ratio > 0.0 {
                let liquid = size - Vec2::new(2.0 * cap, 4.0);
                pen.f
                    .xp_liquid(at + Vec2::new(cap, 2.0), liquid, ratio, time);
            }
            self.touch("0-exp", at, size, false);
        }
        // The steed's button and vigor, then the quiver count, by the life orb.
        let mut side_x = kit::ORB_SHOWN.x + bar::ORB_GAP;
        if self.inv.steed().is_some() {
            let btn = Vec2::splat(bar::STEED - 2.0 * kit::FRAME);
            let panel = Vec2::new(bar::STEED, bar::STEED + bar::LINE + VIGOR_H);
            let pos = Vec2::new(side_x, self.screen.y - ROWS_BOTTOM - panel.y);
            let at = pos + kit::FRAME;
            pen.shadow(|pen| pen.button_frame(pos, panel, WHITE));
            pen.button_frame(pos, panel, if hero.mounted { RIDING } else { WHITE });
            self.bar_spell(pen, crate::skill::RIDING_ID, at, btn);
            if self.dead {
                pen.fill(at, btn, bar::DEAD);
            }
            self.cast_look(pen, crate::skill::RIDING_ID, (at, btn), COOL_PX);
            self.pad_cap(pen, crate::settings::Action::Ride, at + Vec2::Y * btn.y);
            bar::rule(pen, at + Vec2::Y * btn.y, Vec2::new(btn.x, bar::LINE));
            let vigor_at = at + Vec2::Y * (btn.y + bar::LINE);
            let vigor = Vec2::new(btn.x, VIGOR_H);
            pen.fill(vigor_at, vigor, BLACK);
            let (ratio, color) = self::vigor(hero);
            if ratio > 0.0 {
                let fill = Vec2::new(vigor.x * ratio, vigor.y);
                pen.fill(vigor_at, fill, color);
                // Round, as the light falls on it.
                let line = Vec2::new(fill.x, 1.0);
                pen.fill(vigor_at + Vec2::Y, line, [1.0, 1.0, 1.0, 0.16]);
                let foot = vigor_at + Vec2::Y * (VIGOR_H - 1.0);
                pen.fill(foot, line, [0.0, 0.0, 0.0, 0.5]);
            }
            self.touch("ride", at, btn, true);
            let (bar_at, bar) = (vigor_at - Vec2::Y, vigor + Vec2::Y * 3.0);
            self.touch("vigor", bar_at, bar, false);
            side_x += panel.x + bar::ORB_GAP;
        }
        if let Some((cylinder, shot)) = &self.cylinder {
            let foot = Vec2::new(side_x, self.screen.y - ROWS_BOTTOM);
            pistol::draw(pen, foot, cylinder, *shot, now);
        }
        if self.inv.worn(Gear::Right).is_some_and(rules::gear::is_bow)
            && let Some(icon) = &self.arrow_icon
            && pen.gfx.texture_size(icon).is_some()
        {
            // The quiver fills only this much of its picture, from the top left.
            const PART: [f32; 4] = [0.027, 0.045, 0.528, 0.79];
            let shape = Vec2::new(PART[2] - PART[0], PART[3] - PART[1]);
            let draw = shape * (pistol::WIDE / shape.y);
            let pos = Vec2::new(side_x, self.screen.y - ROWS_BOTTOM - 2.5 - draw.y);
            pen.deep_shadow(|pen| pen.f.quad(icon, pos, draw, PART, WHITE));
            pen.f.quad(icon, pos, draw, PART, WHITE);
            let worn = self.inv.arrows();
            let total = worn.map_or(0, |s| s.amount) + self.arrow_reserve(hero);
            let amount = total.to_string();
            let text_w = self.font.width(&amount, PX);
            let (_, bottom) = self.font.figures(PX);
            let text_at = Vec2::new(
                pos.x + ((draw.x - text_w) * 0.5).round(),
                pos.y + draw.y - bottom - 2.0,
            );
            let color = match worn {
                Some(_) => kit::CREAM,
                None if total > 0 => arena::GOLD,
                None => NONE_LEFT,
            };
            pen.edged(&self.font, &amount, text_at, PX, color, true);
            self.touch("arrows", pos, draw, false);
        }
    }

    /// Part of a spell's picture, from `part.0` to `part.1` texels each way, stretched over `size`.
    fn spell_art(&self, pen: &mut Pen, id: u32, at: Vec2, size: Vec2, part: (f32, f32)) {
        if let Some(path) = self.spell_picture(id) {
            draw_part(pen, path, at, size, part);
        }
    }

    /// Three skills have the revive button for a picture; `CDlgXp`'s is their own.
    fn spell_picture(&self, id: u32) -> Option<&str> {
        fn format_key<'a>(buf: &'a mut [u8; 32], prefix: &str, id: u32) -> &'a str {
            use std::io::Write;
            let mut cursor = std::io::Cursor::new(&mut buf[..]);
            let _ = write!(cursor, "{prefix}{id}");
            let len = cursor.position() as usize;
            std::str::from_utf8(&buf[..len]).unwrap_or_default()
        }
        let id = if id == crate::skill::SUPER_WHIRL {
            crate::skill::WHIRL_ID
        } else {
            id
        };
        if let Some((_, path)) = crate::skill::PICTURES.iter().find(|p| p.0 == id) {
            return Some(path);
        }
        let mut buf = [0u8; 32];
        let relive = |path: &&str| {
            path.len() >= 12
                && path.as_bytes()[path.len() - 12..].eq_ignore_ascii_case(b"relive01.dds")
        };
        self.picture(format_key(&mut buf, "magicskilltype", id), 0)
            .filter(|path| !relive(path))
            .or_else(|| self.picture(format_key(&mut buf, "xpskilltype", id), 0))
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
    fn cast_look(&mut self, pen: &mut Pen, id: u32, (at, size): (Vec2, Vec2), px: f32) {
        let now = self.clock;
        if let Some(lack) = self.lacks.get(&id) {
            let shade = match lack {
                Lack::Mana => [0.0, 0.03, 0.22, 0.72],
                Lack::Means => [0.0, 0.0, 0.0, 0.66],
            };
            pen.fill(at, size, shade);
        }
        if self.pierced && crate::skill::opens_wounds(id)
            || self.parried && id == crate::skill::DASH_ID
            || self.lets_go && id == crate::skill::OBLIVION_ID
        {
            pen.outline(at, size, kit::BRASS);
            pen.outline(at + 1.0, size - 2.0, kit::BRASS);
        }
        let again = (self.again.iter()).find(|a| a.0 == id && (a.1..a.2).contains(&now));
        if let Some(&(_, _, until)) = again {
            // How long it can still be cast again.
            pen.outline(at, size, kit::BRASS);
            pen.outline(at + 1.0, size - 2.0, kit::BRASS);
            let secs = ((until - now) / 1000.0).ceil().to_string();
            let x = at.x + (size.x - self.title.width(&secs, px)) / 2.0;
            let word_at = Vec2::new(x.round(), (at.y + size.y / 2.0 - px * 0.55).round());
            pen.edged(&self.title, &secs, word_at, px, kit::BRASS, true);
            return;
        }
        let Some(&(since, ready)) = self.casts.get(&rules::skill::wait(id)) else {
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
                pen.f.soft("white", Soft::Light, &light);
            }
            return;
        }
        let drained = (size.y * ((now - since) / (ready - since)) as f32).round();
        let shade = Vec2::new(size.x, size.y - drained);
        pen.fill(at + Vec2::Y * drained, shade, COOL_SHADE);
        if ready - since >= COOL_COUNT_MS {
            let secs = ((ready - now) / 1000.0).ceil().to_string();
            // An item's stands over how many there are.
            let high = if px == bar::COOL { 0.32 } else { 0.5 };
            let middle = at + size * Vec2::new(0.5, high);
            let x = (middle.x - self.title.width(&secs, px) / 2.0).round();
            let at = Vec2::new(x, (middle.y - px * 0.55).round());
            pen.edged(&self.title, &secs, at, px, kit::CREAM, true);
        }
    }

    /// The controller's button for `action` in place of a key's cap, its foot at `foot`; false
    /// while the player's hands are on the mouse.
    fn pad_cap(&self, pen: &mut Pen, action: crate::settings::Action, foot: Vec2) -> bool {
        const SIDE: f32 = 19.0;
        let Some(family) = self.pad else {
            return false;
        };
        let key = self.prefs.pad_key(action);
        let at = foot + Vec2::new(-1.0, 1.0 - SIDE);
        crate::pad::draw_key(pen, &self.title, (key, family), at, SIDE);
        true
    }

    /// A key's cap, `side` px a side.
    fn key_cap(&self, pen: &mut Pen, label: &str, at: Vec2, side: f32, px: f32) {
        let px = self.title.fit(label, SKILL_WELL.1.x - 2., px);
        let width = side.max(self.title.width(label, px).ceil() + 2.);
        pen.fill(at, Vec2::new(width, side), kit::KEY_CAP);
        pen.outline(at, Vec2::new(width, side), kit::BRASS_DARK);
        let x = at.x + ((width - self.title.width(label, px)) / 2.0).round();
        let at = Vec2::new(x, at.y + KEY_RAISE);
        pen.text(&self.title, label, at, px, kit::BRASS);
    }

    /// The skill row: see `SKILL_ICON`.
    fn skill_row(&mut self, pen: &mut Pen) {
        let Some(row) = self.at("0-skills") else {
            return;
        };
        self.menu_grip.draw(pen, row);
        self.touch("0-skills", row, Vec2::new(Grip::STEP, MENU_H), false);
        let points = self.held_tree.left(self.profession, self.level) > 0;
        for k in 0..QUICK {
            let at = row + Vec2::new(Grip::STEP + k as f32 * MENU_STEP, 0.0);
            pen.picture(kit::EMPTY_BUTTON, at, kit::BUTTON);
            let well = (at + SKILL_WELL.0, SKILL_WELL.1);
            if self.rope && k == 0 {
                pen.picture(ROPE, well.0, well.1);
            } else if let Some(id) = self.quick[k] {
                let form = crate::skill::form(id, self.inv.epic);
                self.spell_art(pen, form, well.0, well.1, SPELL_ICON);
                self.cast_look(pen, id, well, COOL_PX);
            } else if points {
                // There's a skill to learn for it.
                let middle = at + SKILL_WELL.0 + SKILL_WELL.1 / 2.0;
                self.heading(pen, "+", middle, (SKILL_WELL.1.x, 26.0), kit::BRASS);
            }
            if self.shared[k] && !(self.rope && k == 0) {
                // More to choose from.
                let tip = at + SKILL_WELL.0 + Vec2::new(SKILL_WELL.1.x - 8.0, 3.0);
                for (grow, color) in [(1.5, kit::KEY_CAP), (0.0, kit::BRASS)] {
                    let left = tip + Vec2::new(-5.0 - grow, 5.0 + grow);
                    let right = tip + Vec2::new(5.0 + grow, 5.0 + grow);
                    let top = tip - Vec2::Y * grow;
                    (pen.f).quad_points("white", [top, top, right, left], kit::WHOLE, color);
                }
            }
            let cap = at + SKILL_WELL.0 + Vec2::new(0.0, SKILL_WELL.1.y - KEY_CAP);
            let skill = crate::settings::Action::Skill(k);
            if !self.pad_cap(pen, skill, cap + Vec2::Y * KEY_CAP) {
                self.key_cap(pen, &self.prefs.cap(skill), cap, KEY_CAP, KEY_PX);
            }
            let empty = self.quick[k].is_none();
            self.touch(format!("quick {k}"), at, kit::BUTTON, empty);
        }
    }

    fn wrapped(&self, pen: &mut Pen, text: &str, at: Vec2, size: Vec2, color: [f32; 4]) {
        let mut px = PX;
        loop {
            let lines = self.font.wrap(text, size.x, px);
            let step = px + 2.0;
            if step * lines.len() as f32 <= size.y || px <= 9.0 {
                for (i, line) in lines.iter().take((size.y / step) as usize).enumerate() {
                    let at = at + Vec2::Y * (i as f32 * step);
                    pen.text(&self.font, line, at, px, color);
                }
                break;
            }
            px -= 0.5;
        }
    }

    /// Escape closes one thing, the most fleeting first; with nothing open it opens
    /// `CDlgExitGameConfirm`.
    pub fn escape(&mut self) {
        self.close_one(true);
    }

    /// Escape; it says No to what the hero is asked if it `answers`.
    pub(crate) fn close_one(&mut self, answers: bool) {
        if self.dragging() {
            return self.cancel_pointer();
        }
        if std::mem::take(&mut self.exit)
            || self.chooser.take().is_some()
            || self.bar.chooser.take().is_some()
            || std::mem::take(&mut self.chat_menu)
            || self.action_panel.take().is_some()
            || answers && self.answer_no()
            || self.subclass_ask.take().is_some()
            || self.pm.removing.take().is_some()
            || self.booth_ask.take().is_some()
            || self.cancel_bank_buy()
            || self.cancel_booth_prompt()
            || self.cancel_breed()
            || self.nobility.ask.take().is_some()
            || std::mem::take(&mut self.picking_trader)
            || std::mem::take(&mut self.picking_view)
            || self.picking_team.take().is_some()
            || std::mem::take(&mut self.pk_open)
            || self.close_broadcast_confirm()
            || self.close_top_window()
            || self.tree.take().is_some()
            || self.nobility.page.take().is_some()
            || self.close_path()
            || self.gifts.picking.take().is_some()
            || self.close_gifts()
            || self.arena.escape()
            || self.leave_npc()
            || self.leave_trade()
            || self.face.take().is_some()
            || std::mem::take(&mut self.flags)
            || self.leave_booth()
            || std::mem::take(&mut self.broadcast.open)
            || self.leave_shop()
            || self.view_equip.take().is_some()
            || self.leave_team()
        {
            return;
        }
        self.exit = !(std::mem::take(&mut self.subclass)
            || std::mem::take(&mut self.quest)
            || self.close_top_pm()
            || self.sheet.take().is_some()
            || std::mem::take(&mut self.bag));
    }

    /// What the hero is asked, and who or what it is about.
    pub(crate) fn asking(&self) -> Option<(u8, u32)> {
        let losing = self.losing.as_ref().map(|&(slot, ..)| (0, slot as u32));
        losing
            .or_else(|| self.dyeing.as_ref().map(|&(slot, _)| (4, slot as u32)))
            .or_else(|| self.buying.map(|(item, ..)| (5, item)))
            .or_else(|| self.marry_requests.first().map(|r| (1, r.0)))
            .or_else(|| self.trade_requests.first().map(|r| (2, r.0)))
            .or_else(|| self.team_requests.first().map(|r| (3, r.id)))
    }

    /// Says No to what the hero is asked; false if it is asked nothing.
    fn answer_no(&mut self) -> bool {
        let asked = self.asking().is_some();
        if asked {
            self.activate("456-1664");
        }
        asked
    }

    /// Closes the window that lies over the others. A shop's and a bank's bag goes with them.
    fn close_top_window(&mut self) -> bool {
        let trading = self.shop_open() || self.booth_visible() || self.trade.is_some();
        self.stack.clone().into_iter().rev().any(|name| match name {
            "0-131" => self.sheet.take().is_some(),
            "0-153" => !trading && std::mem::take(&mut self.bag),
            "0-258" => self.view_equip.take().is_some(),
            "0-141" => self.leave_team(),
            "0-137" => self.leave_trade(),
            "0-152" | "0-bank" | "0-426" | breed::WINDOW => self.leave_shop(),
            booth::WINDOW_KEY => self.leave_booth(),
            broadcast::WINDOW_KEY => std::mem::take(&mut self.broadcast.open),
            "0-212" => self.face.take().is_some(),
            "0-country" => std::mem::take(&mut self.flags),
            "0-gift" => self.close_gifts(),
            "0-noble" => self.nobility.page.take().is_some(),
            "0-594" => std::mem::take(&mut self.subclass),
            "0-quest" => std::mem::take(&mut self.quest),
            "0-402" | "arena ranking" | "arena score" | "arena result" => self.arena.escape(),
            "npc" => self.leave_npc(),
            "tree" => self.tree.take().is_some(),
            "path" => self.close_path(),
            "pm" => self.close_top_pm(),
            _ => false,
        })
    }

    /// The window `name`, opened again while a part of it still showed, goes over the others.
    fn raise(&mut self, name: &str) {
        self.stack.retain(|&other| other != name);
    }

    fn leave_npc(&mut self) -> bool {
        let open = self.npc_dialog.is_some();
        if open {
            self.close_npc_dialog();
            self.npc_replies.push((net::CLOSE_OPTION, String::new()));
        }
        open
    }

    fn leave_trade(&mut self) -> bool {
        let open = self.trade.is_some();
        if open {
            self.close_trade();
            self.trade_acts.push(TradeAct::Cancel);
        }
        open
    }

    fn leave_booth(&mut self) -> bool {
        let open = self.booth_visible();
        if open {
            self.dismiss_booth_window();
        }
        open
    }

    fn leave_shop(&mut self) -> bool {
        if self.trying() {
            self.end_trial();
            return true;
        }
        let open = self.shop_open();
        self.close_shop();
        open
    }

    fn leave_team(&mut self) -> bool {
        self.team_settings = false;
        std::mem::take(&mut self.team_open)
    }

    /// Enter answers the open question, or goes to chat when none is open.
    pub fn enter(&mut self) {
        if self.exit {
            return;
        }
        if self.subclass_ask.is_some() {
            self.subclass_click("452-ok");
        } else if self.pm.removing.is_some() {
            self.remove_asked();
        } else if self.booth_ask.is_some() {
            self.booth_click("booth-start-ok");
        } else if self.bank_buying() {
            self.bank_click("bank-ok");
        } else if self.booth_prompt_open() {
            self.confirm_booth_prompt();
        } else if self.asking_to_breed() {
            self.breed_click("breed-ok");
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
            self.chat_bubble = None;
        }
    }

    fn outgoing_channel(&self) -> Channel {
        if self.dead {
            Channel::Ghost
        } else {
            self.chat_channel
        }
    }

    fn chat_open(&self) -> bool {
        self.chat_focus == ChatFocus::Message
            || self.at_hud
            || self.chat_menu
            || self.action_panel.is_some()
    }

    fn glide_chat(&mut self, dt: f32) {
        let (open, held) = (self.chat_open(), self.held("357-1198"));
        self.chat_room = if open && !held {
            self.chat_lines.max(CHAT_LINES_OPEN)
        } else {
            self.chat_lines
        };
        let step = 1.0 - (-CHAT_GLIDE * dt).exp();
        let glide = |from: f32, to: f32| {
            let next = from + (to - from) * step;
            if (to - next).abs() < 0.01 { to } else { next }
        };
        let room = self.chat_room as f32;
        self.chat_rise = if held {
            room
        } else {
            glide(self.chat_rise, room)
        };
        let all = open || held || self.chat_scroll > 0;
        self.chat_shown = glide(self.chat_shown, if all { 1.0 } else { 0.0 });
    }

    /// Chat panel (`CDlgTalk`, window 145), channel menu (`CMenuTalk`, window 174), and
    /// floating normal messages (`CGameMsg::ShowNormalMsg` + `CGameMsgUnit::Show`).
    fn chat(&mut self, pen: &mut Pen) {
        let (Some(bar), size) = (self.at("0-145"), self.size("0-145")) else {
            return;
        };
        let focused = self.chat_focus == ChatFocus::Message;
        let open = self.chat_open();

        let max_w = CHAT_W.min(self.screen.x - 12.0);
        if self
            .chat_cache
            .as_ref()
            .is_none_or(|(w, _)| (*w - max_w).abs() > 0.5)
        {
            let mut lines = Vec::new();
            let system = data::text("system_tag");
            for (n, Logged { said: msg, .. }) in self.chat_messages.iter().enumerate() {
                let target = if msg.target.is_empty() {
                    data::text("everyone")
                } else {
                    &msg.target
                };
                let spans: &[([f32; 4], &str)] = if msg.channel == Channel::System {
                    &[(MSG_TAG, system), (MSG_TAG, " "), (MSG_BODY, &msg.body)]
                } else {
                    &[
                        (MSG_TAG, msg.channel.tag()),
                        (MSG_TAG, " "),
                        (MSG_SELF, &msg.sender),
                        (MSG_LINK, " → "),
                        (WHITE, target),
                        (MSG_LINK, ": "),
                        (MSG_BODY, &msg.body),
                    ]
                };
                let mut rows = Vec::new();
                self.wrap_chat(spans, max_w, &mut rows);
                lines.extend(rows.into_iter().map(|row| (n, row)));
            }
            self.chat_cache = Some((max_w, lines));
        }
        let now = self.clock;
        if !open && now - self.chat_scrolled > CHAT_STAY_MS {
            self.chat_scroll = 0;
        }
        let shown = self.chat_shown;
        let looks: Vec<(f32, f32)> = (self.chat_messages.iter_mut())
            .map(|m| {
                m.at.get_or_insert(now);
                m.on_screen = false;
                let (left, light) = m.look(now);
                (left.max(shown), light)
            })
            .collect();
        let cache = self.chat_cache.take().unwrap();
        let rows: Vec<_> = (cache.1.iter())
            .filter(|(n, _)| looks[*n].0 > 0.0)
            .collect();
        if !rows.is_empty() {
            let max_scroll = rows.len().saturating_sub(self.chat_room);
            self.chat_scroll = self.chat_scroll.min(max_scroll);
            let end = rows.len() - self.chat_scroll;
            let rows = &rows[end.saturating_sub(self.chat_rise.ceil() as usize)..end];
            let total_h = rows.len() as f32 * CHAT_LINE;
            // The top line comes and goes as the slider passes it.
            let part = 1.0 - (rows.len() as f32 - self.chat_rise).max(0.0);
            let top_y = (bar.y - CHAT_FOOT - total_h).max(4.0);
            self.chat_log_rect = Some((Vec2::new(CHAT_X, top_y), Vec2::new(max_w, total_h)));

            // A shade under the words, gone toward the right and the top.
            let left = rows.iter().map(|(n, _)| looks[*n].0).fold(0.0, f32::max);
            let (dark, ink) = (left * (0.68 + 0.12 * shown), [0.0, 0.01, 0.03]);
            let (left, right) = (0.0, CHAT_X + max_w + 30.0);
            let foot = top_y + total_h + 3.0;
            let top = top_y + (1.0 - part) * CHAT_LINE;
            let head = top - CHAT_LINE;
            let corner = |x: f32, y: f32, a: f32| Vertex {
                pos: [x, y, 0.0],
                uv: [0.5; 2],
                color: [ink[0], ink[1], ink[2], a],
            };
            let middle = left + (right - left) * 0.55;
            let mut shade = Vec::new();
            for (x0, a0, x1, a1) in [(left, 1.0, middle, 0.75), (middle, 0.75, right, 0.0)] {
                for (y0, b0, y1) in [(head, 0.0, top), (top, 1.0, foot)] {
                    shade.extend([
                        corner(x0, y0, dark * a0 * b0),
                        corner(x1, y0, dark * a1 * b0),
                        corner(x1, y1, dark * a1),
                        corner(x0, y1, dark * a0),
                    ]);
                }
            }
            pen.f.soft("white", Soft::Over, &shade);

            for (i, (n, row)) in rows.iter().enumerate() {
                let y = top_y + i as f32 * CHAT_LINE;
                let (left, light) = looks[*n];
                let left = if i == 0 { left * part } else { left };
                self.rich(pen, row, Vec2::new(CHAT_X, y), (left, light));
                self.chat_messages[*n].on_screen = true;
            }
        } else {
            self.chat_scroll = 0;
            self.chat_log_rect = None;
        }
        self.chat_cache = Some(cache);

        if let Some(at) = self.chat_slider_at() {
            self.pic_of(pen, "slider0", 0, at);
            self.touch("357-1198", at, self.size("357-1198"), false);
        }
        if open {
            pen.inset(bar, size);
            self.touch("0-145", bar, size, false);
            let label = if !self.dead && self.chat_input.text.starts_with('@') {
                Channel::Whisper.label()
            } else {
                self.outgoing_channel().label()
            };
            self.pill(pen, "145-1094", label);
            let pill = self.hot.last().map_or(Vec2::ZERO, |(_, _, size, _)| *size);
            let x = 2.0 + pill.x + 4.0;
            let corner = bar + Vec2::new(size.x - 26.0, 18.0);
            let room = size.x - 26.0 - self.room_left(pen, &self.chat_input, corner);
            if let Some(line) = self.controls.get_mut("145-1542") {
                (line.pos, line.size) = (Vec2::new(x, 0.0), Vec2::new(room - x, size.y));
            }
            self.draw_field(pen, "145-1542", None, focused);
            self.button(pen, "145-1096", "button513");
            if !self.dead {
                self.offer_whispers(pen, bar + Vec2::new(x, 0.0));
            }
        }
        if self.chat_menu && open {
            for (channel, key) in CHANNELS {
                self.pill(pen, key, channel.label());
            }
        }
    }

    pub(super) fn chat_slider_at(&self) -> Option<Vec2> {
        let bar = self.at("0-145")?;
        let up = CHAT_FOOT + self.chat_rise * CHAT_LINE + CHAT_SLIDER_GAP;
        Some(Vec2::new(0.0, bar.y - up - self.size("357-1198").y))
    }

    /// The names whispered to that the `@name` being typed could be, over the line at `at`.
    fn offer_whispers(&mut self, pen: &mut Pen, at: Vec2) {
        let names = self.whisper_names();
        if names.is_empty() {
            return;
        }
        let size = Vec2::new(160.0, names.len() as f32 * CHAT_LINE + 4.0);
        let at = at - Vec2::new(0.0, size.y + 2.0);
        pen.fill(at, size, kit::WELL);
        pen.outline(at, size, kit::BRASS_DARK);
        for (i, name) in names.iter().enumerate() {
            let row = at + Vec2::new(0.0, 2.0 + i as f32 * CHAT_LINE);
            let color = if i == 0 { kit::CREAM } else { kit::BRASS };
            pen.text(&self.font, name, row + Vec2::X * 6.0, PX, color);
            self.touch(
                format!("whisper {name}"),
                row,
                Vec2::new(size.x, CHAT_LINE),
                true,
            );
        }
    }

    /// The names whispered to that start as the `@name` being typed does, while it's typed.
    fn whisper_names(&self) -> Vec<String> {
        let typed = self.chat_input.text.strip_prefix('@');
        let Some(typed) = typed.filter(|t| !t.contains(' ')) else {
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
        let rest = self.chat_input.text.split_once(' ').map_or("", |(_, r)| r);
        let line = format!("@{name} {rest}");
        self.chat_input.set(&line);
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

    /// As much of its start as is no wider than `max`.
    fn rich_prefix<'a>(&self, s: &'a str, max: f32) -> &'a str {
        let mut width = 0.0;
        let mut buf = [0u8; 4];
        let end = s.char_indices().find(|(_, c)| {
            width += self.rich_width(c.encode_utf8(&mut buf));
            width > max
        });
        end.map_or(s, |(i, _)| &s[..i])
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

    fn draw_field(&mut self, pen: &mut Pen, key: &str, input: Option<&TextInput>, focused: bool) {
        let Some(at) = self.at(key) else { return };
        let size = self.size(key);
        self.touch(key, at, size, false);

        let input = input.unwrap_or(&self.chat_input);
        self.type_field(pen, (at, size), false, input, focused);
    }

    /// What is typed in a field, from where the cursor shows, and the cursor. `plain` is for a
    /// name: no shadow, no emotions.
    fn type_field(
        &self,
        pen: &mut Pen,
        (at, size): (Vec2, Vec2),
        plain: bool,
        input: &TextInput,
        focused: bool,
    ) {
        let left = at.x + 4.0;
        let width = (size.x - 8.0).max(1.0);
        let (text, cursor) = (input.text.as_str(), input.cursor);
        let mut start = 0;
        while start < cursor && self.rich_width(&text[start..cursor]) > width {
            start = TextInput::next(text, start);
        }
        let shown = self.rich_prefix(&text[start..], width);
        let text_y = at.y + ((size.y - PX) / 2.0).floor();
        let text_at = Vec2::new(left, text_y);
        if plain {
            pen.text(&self.font, shown, text_at, PX, WHITE);
        } else {
            self.rich_line(pen, shown, text_at, WHITE);
        }
        if focused {
            let inset = if plain { 2.0 } else { 3.0 };
            let x = left + self.rich_width(&text[start..cursor]).round();
            let height = (size.y - 2.0 * inset).max(1.0);
            self.cursor(pen, Vec2::new(x, at.y + inset), height);
        }
    }

    /// How many more characters fit in a line, up to `corner`, once they run short; gives its
    /// width.
    fn room_left(&self, pen: &mut Pen, input: &TextInput, corner: Vec2) -> f32 {
        const PX: f32 = 12.0;
        let room = input.room();
        if room > CHAT_ROOM_SHOWN {
            return 0.0;
        }
        let count = room.to_string();
        let size = Vec2::new(self.font.width(&count, PX), PX);
        let color = if room > 0 { kit::CREAM } else { WORSE };
        let at = corner - size;
        pen.shaded(&self.font, &count, at, pen.f.hairline(), PX, color);
        size.x
    }

    /// Where the next letter goes, blinking.
    fn cursor(&self, pen: &mut Pen, at: Vec2, height: f32) {
        if ((self.clock as u64) / 500).is_multiple_of(2) {
            let bar = Vec2::new(pen.f.hairline(), height);
            pen.fill(pen.f.snap_point(at), bar, WHITE);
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
            ChatFocus::TradeSilver | ChatFocus::BankSilver | ChatFocus::Donation
        );
        let priced = self.chat_focus == ChatFocus::BoothPrice;
        let said = match self.chat_focus {
            ChatFocus::Message | ChatFocus::Whisper(_) => Some(CHAT_MSG_LIMIT),
            ChatFocus::BoothHawk => Some(net::BOOTH_HAWK_LIMIT),
            _ => None,
        };
        if let Some(input) = self.active_input() {
            if digits_only {
                input.insert(&s.chars().filter(char::is_ascii_digit).collect::<String>());
            } else if priced {
                let silver = |c: &char| c.is_ascii_digit() || ".,kmbKMB".contains(*c);
                input.insert(&s.chars().filter(silver).collect::<String>());
            } else if !input.insert(s)
                && let Some(limit) = said
            {
                self.refuse(net::Line::new("chat_cut").with(net::Arg::Number(limit as u32)));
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
            KeyCode::Enter | KeyCode::NumpadEnter => {
                match self.chat_focus {
                    ChatFocus::None => return false,
                    ChatFocus::Message => {
                        let sent = self.submit_chat(sender, now);
                        if !sent && !self.chat_input.text.trim().is_empty() {
                            return false;
                        }
                        self.chat_focus = ChatFocus::None;
                        self.chat_menu = false;
                        self.action_panel = None;
                        return sent;
                    }
                    ChatFocus::Whisper(i) => self.send_whisper(i),
                    ChatFocus::Blacklist => self.blacklist_add_current(),
                    ChatFocus::Friend => self.add_typed_friend(),
                    ChatFocus::BankName => self.bank_click("bank-rename"),
                    ChatFocus::BankSilver => {
                        self.bank_click("bank-deposit");
                        self.chat_focus = ChatFocus::None;
                    }
                    ChatFocus::BoothPrice => self.booth_click("booth-price-ok"),
                    ChatFocus::BoothHawk => self.booth_click("booth-hawk-ok"),
                    ChatFocus::Donation => self.noble_click("noble-give"),
                    ChatFocus::TradeSilver => {
                        self.submit_trade_silver();
                        self.chat_focus = ChatFocus::None;
                    }
                    ChatFocus::NpcInput => self.submit_npc_input(),
                    ChatFocus::TreeSearch => self.next_found(),
                }
                true
            }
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
        self.chat_input.set(&line);
    }

    fn remember_whisper(&mut self, name: &str) {
        self.whispered.retain(|n| n != name);
        self.whispered.insert(0, name.to_string());
        self.whispered.truncate(WHISPER_KEPT);
    }

    /// Keeps what was typed, for the arrow keys to bring back.
    fn remember_line(&mut self, line: String) {
        self.chat_back = 0;
        if self.chat_sent.last() != Some(&line) {
            self.chat_sent.push(line);
            let old = self.chat_sent.len().saturating_sub(CHAT_SENT_KEPT);
            self.chat_sent.drain(..old);
        }
    }

    pub fn submit_chat(&mut self, sender: &str, now: f64) -> bool {
        let body = self.chat_input.text.trim();
        if body.is_empty() {
            return false;
        }
        if self.moderates && body.starts_with('/') {
            let line = body.to_string();
            self.orders.push(line.clone());
            self.remember_line(line);
            self.chat_input.clear();
            return true;
        }
        let line = body.to_string();
        let (channel, target, body, seq) = match body.strip_prefix('@') {
            Some(_) if self.dead => {
                self.refuse("ghost_whisper");
                return false;
            }
            Some(rest) => {
                let (name, said) = rest.split_once(' ').unwrap_or((rest, ""));
                if name.is_empty() || said.trim().is_empty() {
                    return false;
                }
                if name.eq_ignore_ascii_case(sender)
                    || (!self.me.is_empty() && name.eq_ignore_ascii_case(&self.me))
                {
                    self.refuse("whisper_self");
                    return false;
                }
                let (name, said) = (name.to_string(), said.trim().to_string());
                self.remember_whisper(&name);
                let seq = self.record_chat_bar_whisper(sender, &name, &said);
                (Channel::Whisper, name, said, seq)
            }
            None if self.outgoing_channel() == Channel::Team && self.team.is_empty() => {
                self.refuse("team_none");
                return false;
            }
            None => (self.outgoing_channel(), String::new(), body.to_string(), 0),
        };
        self.remember_line(line);
        if channel == Channel::Broadcast {
            self.prompt_broadcast_send(&body);
            self.chat_input.clear();
            return true;
        }
        if !self.dead && channel != Channel::Whisper {
            self.chat_bubble = Some((body.clone(), now));
        }
        let index = if channel == Channel::Ghost {
            net::GHOST_CHAT
        } else {
            CHANNELS.iter().position(|(c, _)| *c == channel).unwrap() as u8
        };
        self.said.push((index, target.clone(), body.clone(), seq));
        self.log(ChatMessage {
            channel,
            sender: self.me_role.tagged(sender),
            target,
            body,
        });
        self.chat_input.clear();
        true
    }

    /// What someone else said; false for a channel there's no such of.
    pub fn hear(
        &mut self,
        channel: u8,
        sender: &str,
        role: net::Role,
        target: &str,
        body: &str,
    ) -> bool {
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
            sender: role.tagged(sender),
            target: target.into(),
            body: body.into(),
        });
        if channel == Channel::Whisper {
            self.receive_whisper(sender, body, None);
        }
        channel == Channel::Talk
    }

    /// Says over the bars why something can't be done.
    pub fn refuse(&mut self, line: impl Into<net::Line>) {
        self.refused = Some((line.into().say(), self.clock));
    }

    /// Why the hands don't allow the move of `from` to `to`, if it is they.
    fn hands_refusal(&self, hero: &Hero, from: Spot, to: Spot) -> Option<net::Line> {
        let id = self.inv.get(from)?.id;
        if self.inv.locked(from) || self.inv.locked(to) {
            return Some(net::Line::new("dagger_away"));
        }
        match (from, to) {
            (Spot::Bag(_), Spot::Worn(Gear::Left) | Spot::Alt(Gear::Left)) => {
                let right = match to {
                    Spot::Alt(_) => Spot::Alt(Gear::Right),
                    _ => Spot::Worn(Gear::Right),
                };
                (self.inv.get(right).is_none()
                    && rules::gear::can_equip(hero.profession, hero.level, id, Gear::Left))
                .then(|| net::Line::new("need_right_hand"))
            }
            // The bag takes the right hand's, but not the left's that comes off with it.
            (Spot::Worn(Gear::Right) | Spot::Alt(Gear::Right), Spot::Bag(cell))
                if self.inv.fits(cell, id) =>
            {
                let left = match from {
                    Spot::Alt(_) => Spot::Alt(Gear::Left),
                    _ => Spot::Worn(Gear::Left),
                };
                Some(self.bag_full_line(self.inv.get(left)?.id))
            }
            _ => None,
        }
    }

    pub(super) fn bag_full_line(&self, id: u32) -> net::Line {
        match self.inv.needed_space(id) {
            Some((w, h)) => net::Line::new("bag_needs_space")
                .with(net::Arg::Number(w))
                .with(net::Arg::Number(h)),
            None => net::Line::new("bag_full"),
        }
    }

    pub(crate) fn refusal(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        let pen = &mut Pen::new(gfx, f, dpi);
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
        let at = middle - self.title.ink_center(words, PX, pen.dpi);
        let (color, edge) = ([1.0, 0.55, 0.38, shown], [0.0, 0.0, 0.0, 0.8 * shown]);
        pen.ringed(&self.title, words, at, PX, color, edge);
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
        let pen = &mut Pen::new(gfx, f, dpi);
        let words = match left {
            0 => data::text("revive_now").to_string(),
            _ => data::text("revive_in").replace("%s", &left.div_ceil(1000).to_string()),
        };
        const WORDS_PX: f32 = 20.0;
        let x = (self.screen.x - self.title.width(&words, WORDS_PX)) / 2.0;
        let words_at = Vec2::new(x, self.screen.y * 0.2).round();
        pen.ringed(&self.title, &words, words_at, WORDS_PX, kit::CREAM, BLACK);
        let corner = self.screen - Vec2::new(2.0, kit::ORB_SHOWN.y - 4.0);
        let size = Vec2::splat(SPELL_CELL);
        let at = corner - size;
        if let Some(path) = self.picture("xpskilltype0", 0)
            && draw_part(pen, path, at, size, (0.0, SPELL_CELL))
        {
            // The box counts down to being the button.
            if left > 0 {
                let middle = at + size / 2.0;
                crate::zoomnum::revive_countdown(effects, pen.gfx, pen.f, middle, left);
                return;
            }
            let beat = 0.5 - 0.5 * (now / 1400.0 * std::f64::consts::TAU).cos() as f32;
            let light = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|p| Vertex {
                pos: (at + size * p).extend(0.0).into(),
                uv: [0.5, 0.5],
                color: [1.0, 0.6, 0.2, 0.12 * beat],
            });
            pen.f.soft("white", Soft::Light, &light);
            let word = data::text("revive_button");
            let px = self.title.fit(word, size.x - 8.0, 14.0);
            let room = size - Vec2::new(self.title.width(word, px), px * 1.2);
            pen.text(&self.title, word, at + room / 2.0, px, kit::BRASS);
            self.touch("revive", at, size, true);
        }
    }

    fn offered(&self, slot: usize) -> bool {
        let trade = self.trade.as_ref();
        trade.is_some_and(|t| t.offered.iter().any(|&(i, _)| i == slot))
    }

    /// Whether what bag slot `slot` holds is offered in a trade or a booth.
    pub(super) fn reserved(&self, slot: usize) -> bool {
        self.offered(slot) || self.booth_locked(net::BankSlot::Bag(slot))
    }

    pub fn open_trade(&mut self, name: String, level: u32, revision: u64) {
        self.picking_trader = false;
        self.trade_requests.clear();
        if !self.bag {
            self.bag = true;
            self.shop_bag = true;
        }
        let silver_input = TextInput::with(10, "0");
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
        if self.trade.take().is_some() {
            self.release_shop_bag();
        }
        self.lose_focus(ChatFocus::TradeSilver);
    }

    pub fn trade_silver(&mut self, mine: bool, amount: u32, revision: u64) {
        let Some(t) = &mut self.trade else { return };
        if mine {
            t.silver = amount;
            t.pending_silver = false;
            if self.chat_focus != ChatFocus::TradeSilver {
                t.silver_input.set(&amount.to_string());
            }
        } else {
            t.their_silver = amount;
        }
        self.trade_revised(revision);
    }

    /// Neither agrees to an offer that changed, nor does a press begun before it.
    fn trade_revised(&mut self, revision: u64) {
        if let Some(t) = self.trade.as_mut().filter(|t| t.revision != revision) {
            (t.agreed, t.they_agreed, t.revision) = (false, false, revision);
            self.down.take_if(|key| key == "137-1139");
        }
    }

    fn submit_trade_silver(&mut self) {
        let Some(t) = self.trade.as_mut().filter(|t| !t.pending_silver) else {
            return;
        };
        let Some(amount) = t.typed() else {
            return self.refuse("no_silver");
        };
        if amount != t.silver {
            t.pending_silver = true;
            self.trade_acts.push(TradeAct::Silver(amount));
        }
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
        self.trade_revised(revision);
    }

    pub fn trade_taken(&mut self, mine: bool, cell: usize, revision: u64) {
        let Some(t) = &mut self.trade else { return };
        if mine {
            t.offered.retain(|&(_, at)| at != cell);
        } else {
            t.theirs.retain(|&(at, _)| at != cell);
        }
        self.trade_revised(revision);
    }

    pub fn trade_agreed(&mut self, mine: bool) {
        if let Some(t) = &mut self.trade {
            *(if mine {
                &mut t.agreed
            } else {
                &mut t.they_agreed
            }) = true;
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

    /// Offers the bag slot's stack where it first fits.
    pub fn offer_first(&mut self, slot: usize) {
        if let Some(&Some(stack)) = self.inv.bag.get(slot)
            && let Some(cell) = (0..net::TRADE_COLUMNS * net::TRADE_ROWS)
                .find(|&cell| self.trade_fits(cell, stack.id))
        {
            self.trade_acts.push(TradeAct::Offer { slot, cell });
        }
    }

    fn trade_item_under_mouse(&self) -> Option<Stack> {
        self.traded_under_mouse().map(|(_, _, stack)| stack)
    }

    /// The trade grid under the mouse, and the cell and stack of the item there.
    fn traded_under_mouse(&self) -> Option<(&str, usize, Stack)> {
        let key = self
            .hit(self.mouse)
            .filter(|k| matches!(*k, "137-1140" | "137-1141"))?;
        let at = ((self.mouse - self.at(key)?) / GRID).floor();
        let (columns, rows) = (net::TRADE_COLUMNS, net::TRADE_ROWS);
        let under = at.y as usize * columns + at.x as usize;
        self.trade_items(key).into_iter().find_map(|(cell, stack)| {
            rules::gear::footprint(cell, stack.id, columns, rows)?
                .any(|c| c == under)
                .then_some((key, cell, stack))
        })
    }

    /// The bag slot of the hero's own offer under the mouse.
    fn offer_under_mouse(&self) -> Option<usize> {
        let (_, cell, _) = (self.traded_under_mouse()).filter(|t| t.0 == "137-1141")?;
        let offered = &self.trade.as_ref()?.offered;
        offered.iter().find(|o| o.1 == cell).map(|o| o.0)
    }

    /// `CDlgTrade` without its row of gems: the other's stacks on the left, the hero's on the right.
    fn trade_window(&mut self, pen: &mut Pen, hero: &Hero) {
        const GAP: f32 = 16.0;
        const TOP: f32 = 60.0;
        const RIGHT: f32 = GRID_AT.x + TRADE_GRID.x + GAP;
        const FOOT: f32 = TOP + TRADE_GRID.y;
        const SIZE: Vec2 = Vec2::new(RIGHT + TRADE_GRID.x + GRID_AT.x, FOOT + 106.0);
        const COIN: Vec2 = Vec2::new(38.0, 19.0);
        let Some(t) = &mut self.trade else { return };
        let settled = t.settled();
        if !settled && !t.pending_silver && t.agreed {
            t.pending_silver = true;
            self.trade_acts.push(TradeAct::Silver(t.silver));
        }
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
        self.titled_panel(pen, "0-137", (at, SIZE), title, false);
        self.text(pen, "137-1146", &name);
        if let Some(at) = self.at("137-1149") {
            let at = at - Vec2::Y;
            pen.text(&self.font, &level.to_string(), at, PX, MSG_BODY);
            let side = Vec2::X * (RIGHT - GRID_AT.x);
            let own = hero.level.to_string();
            pen.text(&self.font, &own, at + side, PX, MSG_BODY);
        }
        if let Some(at) = self.at("137-1146") {
            let at = at + Vec2::X * (RIGHT - GRID_AT.x);
            pen.text(&self.font, &hero.name, at, PX, WHITE);
        }
        for key in ["137-1140", "137-1141"] {
            let Some(grid) = self.at(key) else { continue };
            self.touch(key, grid, TRADE_GRID, false);
            self.item_grid(pen, grid, net::TRADE_COLUMNS, net::TRADE_ROWS);
            for (cell, stack) in self.trade_items(key) {
                let pos = grid + cell_pos(cell, net::TRADE_COLUMNS) * GRID;
                self.grid_item(pen, stack, pos, true, false);
            }
        }
        if let Some(from @ Spot::Bag(slot)) = self.drag
            && !agreed
            && !self.offered(slot)
            && self.hit(self.mouse) == Some("137-1141")
            && let (Some((cell, fits)), Some(stack)) = (self.trade_drop(from), self.inv.get(from))
            && let Some(grid) = self.at("137-1141")
        {
            Self::cell_preview(pen, grid, net::TRADE_COLUMNS, cell, stack.id, fits);
        }
        for key in ["137-1142", "137-1570"] {
            let Some(field) = self.at(key) else { continue };
            pen.fill(field, self.size(key), arena::CARD);
            pen.outline(field, self.size(key), arena::CARD_EDGE);
            Self::art(pen, "silver", field - Vec2::X * (COIN.x + 4.0), COIN);
        }
        if let Some(field) = self.at("137-1142") {
            let at = field + Vec2::new(4.0, 3.0);
            pen.text(&self.font, &their_silver, at, PX, WHITE);
        }
        let focused = self.chat_focus == ChatFocus::TradeSilver;
        self.draw_field(pen, "137-1570", Some(&silver_input), focused);
        let (word, color) = if they_agreed {
            ("trade_agreed", kit::rgb(0x5f, 0xd8, 0xa8))
        } else {
            ("trade_waiting", subclass::GREY)
        };
        let word_at = at + Vec2::new(GRID_AT.x + COIN.x + 8.0, FOOT + 40.0);
        pen.text(&self.font, data::text(word), word_at, PX, color);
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
                agreed || !settled,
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
            self.word_button(pen, key, place, data::text(word), look);
        }
        self.close_button(pen, "137-1138", at + close_pos(SIZE.x));
    }

    /// A question over `window`, answered by `keys`.
    fn confirm(&mut self, pen: &mut Pen, window: &str, ask: &str, keys: [&str; 2]) {
        let Some(origin) = self.at(window) else {
            return;
        };
        self.question(pen, origin + self.size(window) / 2.0, ask, keys);
    }

    /// A question round `center`, answered by `keys`.
    fn question(&mut self, pen: &mut Pen, center: Vec2, ask: &str, keys: [&str; 2]) {
        let mut question = Question::new(&self.font, ask, center, 14.);
        question.at = self.layout_window("0-452", question.at.floor(), question.size);
        question.draw(pen, &self.font);
        self.touch("0-452", question.at, question.size, false);
        self.yes_or_no(pen, question.foot(), keys);
    }

    /// Yes and No, side by side with their feet's middle at `at`.
    fn yes_or_no(&mut self, pen: &mut Pen, at: Vec2, keys: [&str; 2]) {
        for (key, (place, word)) in keys.into_iter().zip(Question::answers_at(at, 1.0)) {
            self.word_button(pen, key, place, word, Look::Up);
        }
    }

    pub fn open_shop(&mut self, npc: u32, name: String, items: Vec<u32>, profession: Profession) {
        let opened = self.npc_opens_bag();
        self.close_bank();
        (self.bless, self.breed) = (None, None);
        let shop = ShopUi {
            name,
            ..ShopUi::new(npc, items, profession, self.wearer.2)
        };
        let mall = shop.mall;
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
            if mall {
                shop.size = mall::size();
            }
        }
        self.shop = Some(shop);
        if !mall {
            self.bag = true;
            self.shop_bag = opened;
        }
    }

    /// Says in the language set now what the open windows keep the names of, `keeper` naming
    /// a shop's.
    pub fn relang(&mut self, keeper: impl Fn(u32) -> Option<String>) {
        crate::skill::relang(&mut self.magics);
        self.relang_path();
        if let Some(shop) = &mut self.shop
            && let Some(name) = keeper(shop.npc)
        {
            shop.name = name;
        }
    }

    /// Whether the shop or bank about to open counts as opening the bag: one already open
    /// passes on its claim.
    fn npc_opens_bag(&mut self) -> bool {
        let opened = if self.shop_open() || self.booth.is_some() || self.trade.is_some() {
            self.shop_bag
        } else {
            !self.bag
        };
        self.shop_bag = false;
        opened
    }

    pub(super) fn release_shop_bag(&mut self) {
        if !self.shop_open()
            && self.booth.is_none()
            && self.trade.is_none()
            && std::mem::take(&mut self.shop_bag)
        {
            self.bag = false;
        }
    }

    pub fn close_shop(&mut self) {
        self.close_bank();
        if self.shop.take().is_some() | self.bless.take().is_some() | self.breed.take().is_some() {
            self.release_shop_bag();
        }
    }

    pub fn shop_open(&self) -> bool {
        self.bank.is_some() || self.shop.is_some() || self.bless.is_some() || self.breed.is_some()
    }

    /// One swipe to the side turns one page, however long it runs on.
    pub fn swipe_shop(&mut self, steps: f32) -> bool {
        let now = self.clock;
        if let Some(shop) = self.shop.as_mut().filter(|s| now - s.swiped < SWIPE_MS) {
            shop.wheel = 0.0;
            return self.layer_at(self.mouse) == Some("0-152");
        }
        let page = |ui: &Self| ui.shop.as_ref().map(|s| (s.page, s.trying));
        let was = page(self);
        let over = self.scroll_shop(steps);
        if page(self) != was
            && let Some(shop) = &mut self.shop
        {
            shop.swiped = now;
        }
        over
    }

    pub fn scroll_shop(&mut self, steps: f32) -> bool {
        if self.layer_at(self.mouse) != Some("0-152") {
            return false;
        }
        if self.down.is_none()
            && !self.dragging()
            && let Some(shop) = &mut self.shop
        {
            if steps * shop.wheel < 0.0 {
                shop.wheel = 0.0;
            }
            shop.wheel += steps;
            if shop.wheel.abs() >= 1.0 {
                let key = if shop.wheel > 0.0 {
                    "152-1550"
                } else {
                    "152-1551"
                };
                shop.wheel = 0.0;
                match shop.trying {
                    Some(_) => self.try_beside(if key == "152-1551" { 1 } else { -1 }),
                    None => {
                        self.activate(key);
                    }
                }
            }
        }
        true
    }

    fn shop_window(&mut self, pen: &mut Pen) {
        let Some(shop) = &self.shop else { return };
        if shop.mall {
            return self.mall_window(pen);
        }
        let Some(at) = self.at("0-152") else { return };
        let size = self.size("0-152");
        let name = shop.name.clone();
        self.titled_panel(pen, "0-152", (at, size), &name, false);
        let Some(shop) = &self.shop else { return };
        let (page, selling, count) = (shop.page, shop.selling, shop.pages.len());
        let top = shop.top();
        if shop.tabs.len() > 1 {
            let count = shop.tabs.len();
            let per_row = if count > 5 { count.div_ceil(2) } else { count };
            for (row, tabs) in shop.tabs.chunks(per_row).enumerate() {
                let step = (SHOP_COLS as f32 * GRID / tabs.len() as f32).floor();
                let left = ((size.x - step * tabs.len() as f32) / 2.0).round();
                let mut pos = at + Vec2::new(left, 32.0 + row as f32 * 26.0);
                for (col, &tab) in tabs.iter().enumerate() {
                    let key = format!("shop_tab {}", row * per_row + col);
                    let look = if tab == shop.tab {
                        Look::On
                    } else {
                        Look::held(self.held(&key))
                    };
                    let button = self.pill.show(pen, pos, step - 2.0, tab.label(), look);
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
        self.item_grid(pen, grid, SHOP_COLS, SHOP_ROWS);
        for (cell, idx, id) in items {
            let pos = grid + cell_pos(cell, SHOP_COLS) * GRID;
            self.touch(format!("shop {idx}"), pos, footprint(id), false);
            let stack = [id, rules::gear::bundle(id), 0].into();
            self.grid_item(pen, stack, pos, false, false);
        }
        if count > 1 {
            let label = format!("{} / {count}", page + 1);
            let x = 75.0 - (self.font.width(&label, PX) / 2.0).round();
            let pos = at + Vec2::new(x, top + SHOP_ROWS as f32 * GRID + 10.0);
            pen.text(&self.font, &label, pos, PX, WHITE);
        }
        for (key, section, shown) in [
            ("152-1550", "button203", page > 0),
            ("152-1551", "button204", page + 1 < count),
        ] {
            if shown && let Some(at) = self.at(key) {
                self.picture_icon(pen, key, section, at, self.size(key));
            }
        }
        for (key, word, held) in [
            ("152-1553", "shop_sell", selling),
            ("152-1104", "shop_close", false),
        ] {
            let Some(at) = self.at(key) else { continue };
            let look = if held { Look::On } else { Look::Up };
            let place = (at, arena::SMALL);
            self.word_button(pen, key, place, data::text(word), look);
        }
    }

    pub fn open_npc_dialog(&mut self, dialog: net::NpcDialog) {
        let input = dialog.input.as_ref();
        let limit = input.map_or(0, |i| usize::from(i.max_len.max(1)));
        self.npc_dialog = Some(NpcDialogUi {
            dialog,
            input: TextInput::new(limit),
        });
    }

    fn shop_item(&self, key: &str) -> Option<u32> {
        let i = index::<usize>(key, "shop ")?;
        self.shop.as_ref()?.items.get(i).copied()
    }

    /// What the shop sells under the mouse, unless something is dragged there.
    fn hovered_goods(&self) -> Option<u32> {
        self.shop.as_ref().filter(|_| !self.dragging())?;
        self.shop_item(self.hit(self.mouse)?)
    }

    /// What the open shop takes in honor for `item`; none where all looks are sold.
    fn honor_price(&self, item: &Item) -> u32 {
        match self.shop.as_ref().is_some_and(|s| s.mall) {
            true => 0,
            false => item.honor,
        }
    }

    fn affords(&self, item: u32) -> bool {
        if let Some(shop) = self.shop.as_ref().filter(|s| s.mall) {
            let price = (data::get().item(item)).and_then(|i| looks::cost(i, shop.lent));
            return price.is_some_and(|price| self.silver >= price.silver());
        }
        (data::get().item(item)).is_some_and(|i| match self.honor_price(i) {
            0 => self.silver >= i.price,
            honor => self.honor >= honor,
        })
    }

    /// The garment or weapon look under the mouse in a shop, to see on the hero of `body`.
    pub fn tried_look(&self, body: u32) -> Option<(looks::Part, u32)> {
        let asked = self.buying.map(|(item, ..)| item);
        let id = asked.or_else(|| match &self.shop {
            Some(shop) if shop.mall => shop.trying,
            _ => self.hovered_goods(),
        })?;
        let part = looks::Part::of(id)?;
        rules::gear::cut_for(id, body).then_some((part, id))
    }

    /// A dye awaiting confirmation takes precedence over what the mouse passes over.
    pub fn tried_hair(&self, hair: u32) -> Option<u32> {
        let hair = rules::hero::Look::resolved_hair(hair);
        let dye = (self.dyeing.map(|(_, stack)| stack.id)).or_else(|| self.hovered_goods());
        if let Some(color) = dye.and_then(rules::hero::Look::dye_color) {
            return Some(color * 100 + hair % 100);
        }
        Some(hair / 100 * 100 + self.hovered_hair()?)
    }

    /// The barber's hair style under the mouse.
    fn hovered_hair(&self) -> Option<u32> {
        let id: u8 = index(self.hit(self.mouse)?, "npc option ")?;
        let options = &self.npc_dialog.as_ref()?.dialog.options;
        let text = &options.iter().find(|o| o.id == id)?.text;
        match text.with[..] {
            [net::Arg::Number(style)] if text.key == "barber_style_n" => Some(style),
            _ => None,
        }
    }

    pub fn close_npc_dialog(&mut self) {
        self.npc_dialog = None;
        self.lose_focus(ChatFocus::NpcInput);
    }

    fn submit_npc_input(&mut self) {
        let answer = self.npc_dialog.take();
        self.lose_focus(ChatFocus::NpcInput);
        let answer = answer.and_then(|d| Some((d.dialog.input?.id, d.input.text)));
        self.npc_replies.extend(answer);
    }

    /// `CDlgTask` (window 173, `Dialog23`): 544 px wide, top-centered, portrait at (10, 12) 64×64
    /// (the client's, at 30, stands in the middle of a short window), yellow text at x=84 (wrap 420), 2-column white/red-hover links at x=22 and x=282 from y≥104.
    fn npc_dialog_window(&mut self, pen: &mut Pen) {
        let Some(dlg) = &self.npc_dialog else { return };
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

        let face = (dlg.dialog.face.map(|face| format!("art/npc_{face}.png")))
            .filter(|path| pen.gfx.texture_size(path).is_some());
        let text_x = if face.is_some() { TEXT_X } else { LINK_X[0] };
        let text_w = TEXT_W + TEXT_X - text_x;

        let mut text_lines = Vec::new();
        for line in &dlg.dialog.text {
            text_lines.extend(self.font.wrap(&line.say(), text_w, PX).iter().cloned());
        }
        // `CDlgTask::InitTaskDialog` clamps to y >= 104 (0x68) before the first link or input,
        // regardless of whether a face is shown.
        let mut y = TEXT_Y + text_lines.len() as f32 * CHAT_LINE;
        if !dlg.dialog.options.is_empty() || dlg.dialog.input.is_some() {
            y = y.max(LINKS_MIN_Y);
        }

        // Each link's number, place, size and lines.
        let mut links = Vec::with_capacity(dlg.dialog.options.len());
        for pair in dlg.dialog.options.chunks(2) {
            let mut row_h = 0.0f32;
            for (x, opt) in LINK_X.into_iter().zip(pair) {
                let lines = self.font.wrap(&opt.text.say(), LINK_W, PX);
                let widths = lines.iter().map(|l| self.font.width(l, PX));
                let width = widths.fold(0.0, f32::max).clamp(24.0, LINK_W);
                let size = Vec2::new(width, lines.len().max(1) as f32 * CHAT_LINE);
                row_h = row_h.max(size.y);
                links.push((opt.id, Vec2::new(x, y), size, lines));
            }
            y += row_h + 1.0;
        }

        let input_meta = dlg.dialog.input.as_ref().map(|i| {
            let width = W - 2.0 * LINK_X[0] - 8.0 - 150.0 - 6.0 - 20.0;
            let prompt = self.font.wrap(&i.prompt.say(), width, PX);
            (prompt, dlg.input.clone())
        });
        let input_y = y + 4.0;
        if let Some((rows, _)) = &input_meta {
            y += 28.0 + rows.len().saturating_sub(1) as f32 * CHAT_LINE;
        }
        let h = y + BOTTOM_PAD;
        let origin = Vec2::new((self.screen.x - W) * 0.5, 0.0);
        let prev = pen.f.set_snap_origin(origin);

        if let Some(path) = self.picture("dialog23", 0) {
            // Keep the ends of CDlgTask's 544×200 source rectangle at their native size.
            for (src, dst, height) in [(0., 0., 40.), (40., 40., h - 80.), (160., h - 40., 40.)] {
                let source = Vec2::new(W, if src == 40. { 120. } else { 40. });
                let (at, size) = (origin + Vec2::Y * dst, Vec2::new(W, height));
                self.part(pen, path, (Vec2::Y * src, source), at, size, WHITE);
            }
        }
        self.touch("0-173", origin, Vec2::new(W, h), false);

        if let Some(path) = face {
            pen.f.sprite(&path, origin + FACE_POS, FACE_SIZE);
        }

        self.close_button(pen, "173-1180", origin + close_pos(W));

        for (i, line) in text_lines.iter().enumerate() {
            let pos = origin + Vec2::new(text_x, TEXT_Y + i as f32 * CHAT_LINE);
            pen.text(&self.font, line, pos, PX, MSG_BODY);
        }

        for (id, pos, size, lines) in links {
            let at = origin + pos;
            let hovered = kit::inside(self.mouse, at, size);
            let color = if hovered { RED } else { WHITE };
            for (i, line) in lines.iter().enumerate() {
                let at = at + Vec2::Y * (i as f32 * CHAT_LINE);
                pen.text(&self.font, line, at, PX, color);
            }
            self.touch(format!("npc option {id}"), at, size, true);
        }

        if let Some((prompt, input)) = input_meta {
            let mut field_at = origin + Vec2::new(LINK_X[0], input_y);
            for (index, line) in prompt.iter().enumerate() {
                let at = origin + Vec2::new(LINK_X[0], input_y + index as f32 * CHAT_LINE);
                pen.text(&self.font, line, at + Vec2::Y * 2.0, PX, WHITE);
                let gap = if line.is_empty() { 0.0 } else { 8.0 };
                field_at = at + Vec2::X * (self.font.width(line, PX) + gap);
            }
            let field_size = Vec2::new(150.0, 20.0);
            pen.inset(field_at, field_size);
            self.touch("173-1093", field_at, field_size, false);
            let line = (field_at + Vec2::Y, field_size - Vec2::Y * 4.0);
            let focused = self.chat_focus == ChatFocus::NpcInput;
            self.type_field(pen, line, true, &input, focused);
            let button_at = field_at + Vec2::X * (field_size.x + 6.0);
            self.picture_icon(pen, "173-1549", "button230", button_at, Vec2::splat(20.0));
            let middle = field_at + Vec2::new(field_size.x + 15.5, 9.5);
            let ok = data::text("create_ok");
            self.heading(pen, ok, middle, (15.0, 9.0), arena::GOLD);
        }
        pen.f.restore_snap_origin(prev);
    }

    pub fn team_roster(&mut self, roster: Vec<net::TeamMember>, rules: net::TeamRules, me: u32) {
        self.team_self = me;
        self.team_rules = rules;
        self.team_settings &= !roster.is_empty();
        self.team = roster;
        self.team_selected = self.team_selected.filter(|&id| self.teammate(id));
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

    pub fn team_request(&mut self, id: u32, name: &str, role: net::Role, invite: bool) {
        self.team_request_gone(id);
        if self.pm.is_blacklisted(name) {
            return;
        }
        let name = role.tagged(name);
        self.team_requests.push(TeamRequest { id, name, invite });
        self.calls = self.calls.or(Some(UserAttentionType::Informational));
    }

    pub fn team_request_gone(&mut self, id: u32) {
        self.team_requests.retain(|request| request.id != id);
    }

    pub fn marry_request(&mut self, from: u32, name: &str, role: net::Role) {
        if self.pm.is_blacklisted(name) {
            return;
        }
        self.marry_request_gone(from);
        self.marry_requests.push((from, role.tagged(name)));
        self.calls = self.calls.or(Some(UserAttentionType::Informational));
    }

    /// Hero `name`, shown as `tagged`, asks to trade.
    pub fn trade_request(&mut self, from: u32, name: &str, tagged: String) {
        if !self.pm.is_blacklisted(name) {
            self.trade_request_gone(from);
            self.trade_requests.push((from, tagged));
            self.calls = self.calls.or(Some(UserAttentionType::Informational));
        }
    }

    pub fn trade_request_gone(&mut self, from: u32) {
        self.trade_requests.retain(|&(id, _)| id != from);
    }

    pub fn marry_request_gone(&mut self, from: u32) {
        self.marry_requests.retain(|&(id, _)| id != from);
    }

    fn team_is_leader(&self) -> bool {
        self.team.first().is_some_and(|p| p.id == self.team_self)
    }

    /// What `name` asks, with Yes and No under it.
    fn ask(&mut self, pen: &mut Pen, name: &str, words: &str) {
        let Some(at) = self.at("0-456") else { return };
        let size = self.size("0-456");
        self.window(pen, at, size);
        self.touch("0-456", at, size, false);
        let middle = at + Vec2::new(size.x / 2.0, 16.0);
        self.heading(pen, name, middle, (size.x - 40.0, 14.0), arena::GOLD);
        let px = self.font.fit(words, size.x - 30.0, PX);
        let x = ((size.x - self.font.width(words, px)) / 2.0).round();
        pen.text(&self.font, words, at + Vec2::new(x, 41.0), px, WHITE);
        let foot = at + Vec2::new(size.x / 2.0, size.y - 19.0);
        self.yes_or_no(pen, foot, ["456-1665", "456-1664"]);
    }

    fn team_window(&mut self, pen: &mut Pen) {
        if self.team_open {
            if let Some(at) = self.at("0-141") {
                let size = self.size("0-141");
                self.window(pen, at, size);
                self.touch("0-141", at, size, false);
            }
            for i in 0..5 {
                if let Some(at) = self.at(&format!("141-{}", 1643 + i)) {
                    Self::art(pen, "portrait_small", at - 1.0, Vec2::splat(49.0));
                }
            }
            let members = self.team.clone();
            let leader = self.team_is_leader();
            let mut hovered = None;
            for (i, member) in members.iter().enumerate() {
                let key = format!("141-{}", 1643 + i);
                let Some(at) = self.at(&key) else { continue };
                let size = self.size(&key);
                let path = profile::face(member.body, member.face);
                pen.picture(&path, at, size);
                if i == 0 {
                    self.pic_of(pen, "teamleaderflag", 0, at);
                }
                if let Some(life) = self.team_life(member.id) {
                    let bar = at + Vec2::new(1.0, size.y - 5.0);
                    let full = Vec2::new(size.x - 2.0, 4.0);
                    pen.fill(bar - 1.0, full + 2.0, [0.0, 0.0, 0.0, 0.85]);
                    pen.fill(bar, Vec2::new(full.x * life, full.y), LIFE);
                }
                if self.team_selected == Some(member.id) {
                    pen.outline(at, size, MSG_BODY);
                }
                self.touch(key, at, size, true);
                if kit::inside(self.mouse, at, size) {
                    hovered = Some((&member.name, at, size));
                }
            }
            // Over the portraits beside it.
            if let Some((name, at, size)) = hovered {
                let label = Vec2::new(self.font.width(name, PX).ceil() + 8.0, PX + 8.0);
                let mut pos = at + Vec2::new(size.x + 4.0, (size.y - label.y) / 2.0);
                if pos.x + label.x > self.screen.x {
                    pos.x = at.x - label.x - 4.0;
                }
                pen.inset(pos, label);
                pen.text(&self.font, name, pos + 4.0, PX, WHITE);
            }
            let (first, second) = match (members.is_empty(), leader) {
                (true, _) => ("team_create", Some("team_join")),
                (_, true) => ("team_ask", Some("team_dismiss")),
                _ => ("team_leave", None),
            };
            let other = |id| id != members[0].id;
            let kick = leader && self.team_selected.is_some_and(other);
            let asking = |invite| self.picking_team == Some(invite);
            for (key, word, on) in [
                ("141-1640", Some(first), asking(true)),
                ("141-1641", second, asking(false)),
                (
                    "141-1648",
                    (!members.is_empty()).then_some("team_options"),
                    self.team_settings,
                ),
                ("141-1649", kick.then_some("team_kick"), false),
            ] {
                let (Some(at), Some(word)) = (self.at(key), word) else {
                    continue;
                };
                let look = if on { Look::On } else { Look::Up };
                let place = (at, arena::SMALL);
                self.word_button(pen, key, place, data::text(word), look);
            }
            if !members.is_empty() && self.team_settings {
                for (key, word, on) in [
                    ("268-1650", "team_closed", !self.team_rules.recruiting),
                    ("268-1651", "team_silver", self.team_rules.silver),
                    ("268-1652", "team_items", self.team_rules.items),
                ] {
                    let Some(at) = self.at(key) else { continue };
                    pen.fill(at, TEAM_RULE, SMALL_WINDOW);
                    pen.outline(at, TEAM_RULE, kit::BRASS_DARK);
                    let tick = at + Vec2::new(5.0, 5.5);
                    let size = Vec2::splat(14.0);
                    if on {
                        Self::art(pen, "tick", tick, size);
                    } else {
                        Self::well(pen, tick, size);
                    }
                    let word = data::text(word);
                    let px = self.font.fit(word, TEAM_RULE.x - 28.0, PX);
                    let words = at + Vec2::new(24.0, ((TEAM_RULE.y - px) / 2.0).floor());
                    let color = if leader {
                        kit::CREAM
                    } else {
                        [0.72, 0.70, 0.65, 1.0]
                    };
                    pen.text(&self.font, word, words, px, color);
                    self.touch(key, at, TEAM_RULE, leader);
                }
            }
            self.close_control(pen, "141-1642");
        }
        // It may have been moved, or the shop left, before the answer.
        let shop = self.shop.as_ref().map(|s| s.npc);
        self.losing.take_if(|(slot, stack, to)| {
            self.inv.bag[*slot] != Some(*stack) || to.is_some() && *to != shop
        });
        self.dyeing
            .take_if(|(slot, stack)| self.inv.bag[*slot] != Some(*stack));
        self.buying.take_if(|(_, npc, _)| Some(*npc) != shop);
        let asked = if let Some((_, stack, shop)) = &self.losing {
            let ask = match shop {
                Some(_) => "ask_sell",
                None if stack.bound => "ask_discard",
                None => "ask_drop",
            };
            Some((stack_name(*stack), ask))
        } else if let Some((_, stack)) = &self.dyeing {
            let ask = match stack.lease {
                Some(_) => "ask_keep_lent",
                None if rules::gear::is_look(stack.id) => "ask_keep",
                None => "ask_dye",
            };
            Some((stack_name(*stack), ask))
        } else if let Some((item, ..)) = self.buying {
            let honor = data::get()
                .item(item)
                .is_some_and(|i| self.honor_price(i) > 0);
            let ask = if honor { "ask_buy_honor" } else { "ask_buy" };
            Some((stack_name(Stack::new(item, 1)), ask))
        } else if let Some((_, name)) = self.marry_requests.first() {
            Some((name.clone(), "marry_request"))
        } else if let Some((_, name)) = self.trade_requests.first() {
            Some((name.clone(), "trade_request"))
        } else {
            let request = self.team_requests.first();
            request.map(|r| {
                (
                    r.name.clone(),
                    if r.invite {
                        "team_invite"
                    } else {
                        "team_apply"
                    },
                )
            })
        };
        if let Some((name, key)) = asked {
            let mall = self.shop.as_ref().is_some_and(|s| s.mall);
            let of = if let Some((_, Stack { lease, .. })) = self.dyeing {
                lease.map_or(String::new(), mall::lease_left)
            } else if let Some((item, _, lent)) = self.buying.filter(|_| mall) {
                let price = (data::get().item(item)).and_then(|i| looks::cost(i, lent));
                price.map_or(String::new(), |price| data::number(price.silver()))
            } else {
                let cost = self.buying.and_then(|(item, ..)| data::get().item(item));
                cost.map_or(String::new(), |item| {
                    data::number(match self.honor_price(item) {
                        0 => item.price,
                        honor => honor,
                    })
                })
            };
            self.ask(pen, &name, &data::text(key).replace("%s", &of));
        }
    }

    /// What is still on the screen flashes when said again, wherever it stands.
    fn log(&mut self, message: ChatMessage) {
        let mut shown = self.chat_messages.iter_mut().rev();
        if let Some(old) = shown.find(|m| m.on_screen && m.said == message) {
            (old.at, old.again) = (None, true);
            return;
        }
        self.chat_messages.push(Logged {
            said: message,
            at: None,
            again: false,
            on_screen: true,
        });
        let old = self.chat_messages.len().saturating_sub(CHAT_MAX_MESSAGES);
        self.chat_messages.drain(..old);
        self.chat_scroll = 0;
        self.chat_cache = None;
    }

    /// Overhead speech bubble (`CSayHello::ShowWords`, `ani/common.ani` `[Dialog]`), `head` on
    /// screen. Within 100 px of a screen side it opens away from it, else the way the hero faces;
    /// it stays on screen and shows only the lines that fit in it.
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
        let pen = &mut Pen::new(gfx, f, dpi);
        let Some((text, since)) = bubble else { return };
        if now - *since > BUBBLE_MS || self.dialog_bubble.len() < 2 {
            return;
        }
        // `CSayHello::ShowWords` opens `DialogL` (to the right) for directions 1 to 4.
        let right_side = head.x < 100.0 || (head.x <= screen.x - 100.0 && (dir + 7) % 8 <= 3);
        let (corner, tail) = (12.0, 68.0);
        let (frame, dx, near, far) = if right_side {
            (0, 0.0, tail, corner)
        } else {
            (1, BUBBLE_LEFT_X, corner, tail)
        };
        let path = &self.dialog_bubble[frame];
        if pen.gfx.texture_size(path).is_none() {
            return;
        }
        let lines = self.wrap_rich(text, BUBBLE_WRAP_W);
        let wide = lines.iter().map(|l| self.rich_width(l)).fold(0.0, f32::max);
        // Its box in the art, and what of that isn't stretched: the corners and the tail.
        let (from, to, tail_end) = (Vec2::new(2.0, 3.0), Vec2::new(157.0, 78.0), 94.0);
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
                    pen.f
                        .quad(path, at + Vec2::new(xs[i], ys[j]), size, uv, color);
                }
            }
        }
        for (i, line) in lines.iter().enumerate() {
            let row = Vec2::new(0.0, pen.snap(i as f32 * BUBBLE_LINE));
            self.rich_line(pen, line, at + BUBBLE_TEXT_PAD + row, MSG_BODY);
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

    /// A line of pieces, black-shadowed, inline emotions sized and centred within `CHAT_LINE`;
    /// `alpha` of it, its words `light` as bright.
    fn rich(&self, pen: &mut Pen, pieces: &[Piece], mut at: Vec2, (alpha, light): (f32, f32)) {
        let light = light.powf(2.2);
        for p in pieces {
            match p {
                Piece::Text([r, g, b, a], text) => {
                    let drop = at + pen.f.hairline();
                    pen.text(&self.font, text, drop, PX, [0.0, 0.0, 0.0, alpha]);
                    let color = [r * light, g * light, b * light, a * alpha];
                    pen.text(&self.font, text, at, PX, color);
                }
                Piece::Emotion(n) => self.emotion_sized(pen, *n, at, INLINE_EMOTION, alpha),
            }
            at.x += self.piece_width(p);
        }
    }

    /// The same of one colour, each letter by itself.
    fn rich_line(&self, pen: &mut Pen, text: &str, mut at: Vec2, color: [f32; 4]) {
        let mut buf = [0u8; 4];
        for c in text.chars() {
            if let Some(n) = self.emote_index(c) {
                self.emotion_sized(pen, n, at, INLINE_EMOTION, 1.0);
                at.x += INLINE_EMOTION;
            } else {
                let c = c.encode_utf8(&mut buf);
                pen.shaded(&self.font, c, at, pen.f.hairline(), PX, color);
                at.x += self.font.width(c, PX);
            }
        }
    }

    fn emotion(&self, pen: &mut Pen, n: usize, at: Vec2) {
        self.emotion_sized(pen, n, at, EMOTION, 1.0);
    }

    fn emotion_sized(&self, pen: &mut Pen, n: usize, at: Vec2, size: f32, alpha: f32) {
        let frames = self.emotions.get(n);
        if let Some(path) = frames.and_then(|f| anim_frame(pen.gfx, f, self.clock, 300)) {
            let uv = [0.0, 0.0, EMOTION / 32.0, EMOTION / 32.0];
            pen.f
                .quad(path, at, Vec2::splat(size), uv, [1.0, 1.0, 1.0, alpha]);
        }
    }

    fn action_panel(&mut self, pen: &mut Pen, panel: ActionPanel) {
        let Some(at) = self.at("0-367") else { return };
        let body = at + Vec2::Y * EMOTE_TAB.y;
        let size = EMOTE_PAGE + 2.0 * EMOTE_PAD;
        let pages = [
            ("367-2475", "act_actions", ActionPanel::Actions),
            ("367-2476", "act_emotions", ActionPanel::Emoticons),
            ("367-2718", "act_dances", ActionPanel::Dances),
        ];
        for (i, (key, word, page)) in pages.into_iter().enumerate() {
            let step = (size.x - EMOTE_TAB.x) / 2.0;
            let at = at + Vec2::X * (i as f32 * step);
            let (ground, edge, ink) = if page == panel {
                (EMOTE_GROUND, kit::BRASS, arena::GOLD)
            } else {
                (EMOTE_BEHIND, kit::BRASS_DARK, kit::BRASS)
            };
            pen.fill(at, EMOTE_TAB, ground);
            pen.outline(at, EMOTE_TAB, edge);
            let room = (EMOTE_TAB.x - 12.0, 14.0);
            self.heading(pen, data::text(word), at + EMOTE_TAB / 2.0, room, ink);
            self.touch(key, at, EMOTE_TAB, true);
        }
        pen.fill(body, size, EMOTE_GROUND);
        pen.outline(body, size, kit::BRASS_DARK);
        self.touch("0-367", body, size, false);

        let (n, columns, cell, gap) = match panel {
            ActionPanel::Actions => (ACTIONS.len(), 5, Vec2::new(60.0, 57.0), 9.0),
            ActionPanel::Emoticons => (self.emotions.len(), 12, Vec2::new(28.0, 23.0), 0.0),
            ActionPanel::Dances => {
                let n = self.subclasses.dances().count();
                (n, 7, Vec2::splat(35.0), 13.0)
            }
        };
        let step = cell + gap;
        let middle = body + size / 2.0;
        let rows = n.div_ceil(columns);
        for i in 0..n {
            // Each row is centred, the last too.
            let row = i / columns;
            let across = columns.min(n - row * columns);
            let place = Vec2::new((i % columns) as f32, row as f32);
            let whole = step * Vec2::new(across as f32, rows as f32) - gap;
            let at = (middle - whole / 2.0 + step * place).floor();
            match panel {
                ActionPanel::Actions => {
                    let (key, word, _) = ACTIONS[i];
                    let word = (data::text(word), arena::GOLD);
                    self.art_button(pen, key, "menu_empty", (at, cell), word);
                }
                ActionPanel::Dances => {
                    let Some(dance) = self.subclasses.dances().nth(i) else {
                        return;
                    };
                    let key = format!("421-{}", DANCE_KEY + i);
                    let section = format!("action_dance{}btn", dance.action);
                    // The button begins 2 px into its picture.
                    let held = self.held(&key) as usize;
                    self.pic_of(pen, &section, held, at - Vec2::X * 2.0);
                    self.touch(key, at, cell, true);
                }
                ActionPanel::Emoticons => {
                    self.emotion(pen, i, at + ((cell - EMOTION) / 2.0).floor());
                    self.touch(format!("emotion {i}"), at, cell, true);
                }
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
        let over = kit::inside(self.mouse, at, size);
        if over {
            self.chat_scroll = self.chat_scroll.saturating_add_signed(delta as isize);
            self.chat_scrolled = self.clock;
        }
        over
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
    fn frame(&self, pen: &mut Pen, at: Vec2, size: Vec2) {
        let Some(path) = self.picture("smallwindow_smallwindowbg", 0) else {
            return;
        };
        let Some(tex) = pen.gfx.texture_size(path) else {
            return;
        };
        let (c, e) = (FRAME_CORNER, FRAME_EDGE);
        let far = FRAME_CONTENT - c;
        let mut part = |pos: Vec2, size: Vec2, from: Vec2| {
            let (a, b) = (from / tex, (from + size) / tex);
            pen.f
                .quad(path, at + pos, size, [a.x, a.y, b.x, b.y], WHITE);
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
                let (to, of) = (across * (size - e), across * (FRAME_CONTENT - e));
                part(axis * from + to, band, axis * c + of);
                from += len;
            }
        }
    }

    /// A small window: the border on its dark blue.
    pub(crate) fn small_window(&self, pen: &mut Pen, at: Vec2, size: Vec2) {
        self.window(pen, at, size);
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
        self.touch("gm", at, size, false);
    }

    fn close_control(&mut self, pen: &mut Pen, key: &str) {
        if let Some(at) = self.at(key) {
            self.close_button(pen, key, at);
        }
    }

    fn close_button(&mut self, pen: &mut Pen, key: &str, at: Vec2) {
        if self.on_page {
            return;
        }
        self.pic_of(pen, "public_closesignbtn", self.held(key) as usize, at);
        let (at, size) = close_target(at, CLOSE_SIZE);
        self.touch(key, at, size, true);
    }

    fn touch_icon(&mut self, key: &str, at: Vec2, size: Vec2) {
        let target = size.max(Vec2::splat(28.0));
        self.touch(key, at - (target - size) / 2.0, target, true);
    }

    fn picture_icon(&mut self, pen: &mut Pen, key: &str, section: &str, at: Vec2, size: Vec2) {
        self.pic_of(pen, section, self.held(key) as usize, at);
        self.touch_icon(key, at, size);
    }

    fn picture_button(
        &mut self,
        pen: &mut Pen,
        key: &str,
        section: &str,
        at: Vec2,
        size: Vec2,
        on: bool,
    ) {
        self.pic_of(pen, section, on as usize, at);
        self.touch(key, at, size, true);
    }

    /// The minimap frame's top left and outer size on screen.
    fn minimap_outer(&self, world: &World) -> (Vec2, Vec2) {
        let (_, bg_size) = world_rect(world);
        let inner_size = (bg_size * (MINIMAP_MAX / bg_size.max_element()))
            .round()
            .clamp(Vec2::splat(64.0), Vec2::splat(MINIMAP_MAX));
        let outer_size = inner_size + 2.0 * FRAME_EDGE;
        let outer_pos = Vec2::new(
            self.screen.x - outer_size.x - MINIMAP_MARGIN,
            MINIMAP_MARGIN,
        );
        (outer_pos, outer_size)
    }

    fn minimap(
        &mut self,
        pen: &mut Pen,
        run: bool,
        world: &World,
        hero_pos: Vec2,
        hero_route: &[Vec2],
    ) {
        let (bg_min, bg_size) = world_rect(world);
        let (outer_pos, outer_size) = self.minimap_outer(world);
        let inner_pos = outer_pos + FRAME_EDGE;
        let inner_size = outer_size - 2.0 * FRAME_EDGE;

        // Walk/Run (Check40, 38 × 37) sits tightly beside the minimap when it's shown, and at the
        // top-right corner when M hides it.
        let right = if self.minimap_open {
            outer_pos.x - 6.0
        } else {
            self.screen.x - MINIMAP_MARGIN
        };
        let at = Vec2::new(right - 38.0, MINIMAP_MARGIN + 2.0);
        if self.minimap_open {
            pen.shadow(|pen| self.frame(pen, outer_pos, outer_size));
        }
        pen.deep_shadow(|pen| self.pic_of(pen, "check40", run as usize, at));
        self.picture_button(pen, "579-4167", "check40", at, Vec2::new(38.0, 37.0), run);
        let word = data::text(if run { "gait_run" } else { "gait_walk" });
        self.heading(pen, word, at + Vec2::new(19.0, 29.0), (40.0, 14.0), GAIT);
        self.path_button(pen, right);
        if !self.minimap_open {
            return;
        }

        self.touch("minimap-frame", outer_pos, outer_size, false);
        self.touch("minimap", inner_pos, inner_size, false);

        // Cover the inner rect with no gaps; inner_size already matches bg_size's aspect ratio.
        let base_scale = (inner_size.x / bg_size.x).max(inner_size.y / bg_size.y);
        let zoom = MINIMAP_MAX_SCALE.powf(self.minimap_zoom as f32 / MINIMAP_MAX_ZOOM as f32);
        let scale = base_scale * zoom;
        let view = inner_size / scale;
        // Round the hero, but not past the map's edges; a map smaller than the view, in its middle.
        let spare = bg_size - view;
        let followed = (hero_pos - view / 2.0).clamp(bg_min, bg_min + spare.max(Vec2::ZERO));
        let origin = Vec2::select(spare.cmple(Vec2::ZERO), bg_min + spare / 2.0, followed);
        self.minimap_view = MapView {
            at: inner_pos,
            size: inner_size,
            origin,
            scale,
        };
        self.draw_map(pen, self.minimap_view, world, hero_pos, hero_route);
        self.frame(pen, outer_pos, outer_size);

        // Original client overlays the magnifying-glass buttons (0-1199 / 0-1200) inside the top-right.
        for (key, section, dx) in [
            ("minimap-in", "button00", -42.0),
            ("minimap-out", "button01", -22.0),
        ] {
            let at = inner_pos + Vec2::new(inner_size.x + dx, 4.0);
            self.pic_of(pen, section, self.held(key) as usize, at);
            // Split the two-pixel gap between the magnifiers.
            let left = if key == "minimap-in" { 5.0 } else { 1.0 };
            self.touch(key, at - Vec2::new(left, 4.0), Vec2::new(24.0, 28.0), true);
        }
    }

    /// The whole map, framed, as large as the screen holds and in its middle.
    fn big_map(&mut self, pen: &mut Pen, world: &World, hero_pos: Vec2, hero_route: &[Vec2]) {
        let view = big_map_view(self.screen, world_rect(world));
        self.big_map_view = view;
        let (outer_pos, outer_size) = (view.at - FRAME_EDGE, view.size + 2.0 * FRAME_EDGE);
        pen.shadow(|pen| self.frame(pen, outer_pos, outer_size));
        self.touch("minimap-frame", outer_pos, outer_size, false);
        self.touch("big-map", view.at, view.size, false);
        self.draw_map(pen, view, world, hero_pos, hero_route);
        self.landmarks(pen, view, world);
        self.frame(pen, outer_pos, outer_size);
    }

    /// The big map's marks, and over each its name; one that would cover another before it
    /// shows under the mouse.
    fn landmarks(&self, pen: &mut Pen, view: MapView, world: &World) {
        const EDGE: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
        let marks = path::landmarks(world.id);
        let spot = |cell: data::Cell| view.to_screen(world.cell_to_world(cell.into())).round();
        for &(_, color, cell) in &marks {
            pen.fill(spot(cell) - 3.0, Vec2::splat(6.0), EDGE);
            pen.fill(spot(cell) - 2.0, Vec2::splat(4.0), color);
        }
        let bosses = (self.bosses.iter()).map(|(name, at)| (name.clone(), BOSS, *at));
        let places = marks.into_iter().map(|(name, color, cell)| {
            let at = world.cell_to_world(cell.into());
            (name, color, at)
        });
        // Keep landmark names clear of the minimap, Walk/Run and Pathfinding drawn over the map.
        let (outer_pos, outer_size) = self.minimap_outer(world);
        let right = if self.minimap_open {
            outer_pos.x - 6.0
        } else {
            self.screen.x - MINIMAP_MARGIN
        };
        let mut taken: Vec<(Vec2, Vec2)> = vec![(
            Vec2::new(right - 38.0, MINIMAP_MARGIN + 2.0),
            Vec2::new(right, MINIMAP_MARGIN + 45.0),
        )];
        if self.path.anywhere {
            let at = Vec2::new(right - path::BUTTON.x, MINIMAP_MARGIN + 43.0);
            taken.push((at, at + path::BUTTON));
        }
        if self.minimap_open {
            taken.push((outer_pos, outer_pos + outer_size));
        }
        let hud_taken = taken.len();
        let hud_left = right
            - if self.path.anywhere {
                path::BUTTON.x
            } else {
                38.0
            };
        let hud_bottom = if self.minimap_open {
            outer_pos.y + outer_size.y
        } else if self.path.anywhere {
            MINIMAP_MARGIN + 43.0 + path::BUTTON.y
        } else {
            MINIMAP_MARGIN + 45.0
        };
        let mut pointed = None;
        let mut nearest = 8.0;
        for (name, color, at) in bosses.chain(places) {
            let gate = color == path::GATE;
            let (font, px) = if gate {
                (&self.title, 16.0)
            } else {
                (&self.font, 12.0)
            };
            let spot = view.to_screen(at).round();
            let size = Vec2::new(font.width(&name, px), px);
            let room = (view.at + view.size - size - 4.0).max(view.at + 4.0);
            // Over its mark, or under or beside it where another name or HUD control is.
            let mut ways = vec![
                spot + Vec2::new(-size.x / 2.0, -size.y - 5.0),
                spot + Vec2::new(-size.x / 2.0, 4.0),
                spot + Vec2::new(6.0, -size.y / 2.0),
                spot + Vec2::new(-size.x - 6.0, -size.y / 2.0),
                spot + Vec2::new(-size.x - 6.0, 4.0),
                spot + Vec2::new(-size.x - 6.0, -size.y - 5.0),
            ];
            if spot.x >= hud_left - 40.0 && spot.y <= hud_bottom + 20.0 {
                if self.minimap_open {
                    ways.push(Vec2::new(outer_pos.x - size.x - 6.0, spot.y - size.y / 2.0));
                }
                ways.push(Vec2::new(hud_left - size.x - 6.0, spot.y - size.y / 2.0));
            }
            for way in &mut ways {
                *way = way.round().clamp(view.at + 4.0, room);
            }
            let bounds = |at: Vec2| (at - 2.0, at + size + Vec2::new(2.0, 3.0));
            let clears = |at: &Vec2, boxes: &[(Vec2, Vec2)]| {
                let (from, to) = bounds(*at);
                boxes
                    .iter()
                    .all(|&(a, b)| !(from.cmplt(b).all() && to.cmpgt(a).all()))
            };
            let Some(&at) = ways.iter().find(|at| clears(at, &taken)) else {
                let at = ways
                    .iter()
                    .copied()
                    .find(|at| clears(at, &taken[..hud_taken]))
                    .unwrap_or(ways[0]);
                if spot.distance(self.mouse) < nearest {
                    nearest = spot.distance(self.mouse);
                    pointed = Some((name, font, px, at, size, color));
                }
                continue;
            };
            taken.push(bounds(at));
            pen.ringed(font, &name, at, px, color, EDGE);
        }
        if let Some((name, font, px, at, size, color)) = pointed {
            let plate = size + Vec2::new(8.0, 5.0);
            pen.fill(at - Vec2::new(4.0, 2.0), plate, [0.0, 0.0, 0.0, 0.85]);
            pen.ringed(font, &name, at, px, color, EDGE);
        }
    }

    /// The map's ground, the hero's route, its steed and the hero in `view`, cut to its box.
    fn draw_map(
        &self,
        pen: &mut Pen,
        view: MapView,
        world: &World,
        hero_pos: Vec2,
        hero_route: &[Vec2],
    ) {
        let (inner_pos, inner_size) = (view.at, view.size);
        let inner_max = inner_pos + inner_size;
        let (bg_min, bg_size) = world_rect(world);
        pen.fill(inner_pos, inner_size, [0.04, 0.06, 0.09, 0.85]);
        let draw_clipped = |pen: &mut Pen, path: &str, p0: Vec2, size: Vec2| {
            let c0 = p0.max(inner_pos);
            let c1 = (p0 + size).min(inner_max);
            if c0.x < c1.x && c0.y < c1.y {
                let uv = [
                    (c0.x - p0.x) / size.x,
                    (c0.y - p0.y) / size.y,
                    (c1.x - p0.x) / size.x,
                    (c1.y - p0.y) / size.y,
                ];
                pen.f.quad(path, c0, c1 - c0, uv, WHITE);
            }
        };

        // A square dot `r` round its middle, on a dark one, unless it would touch the box's edge.
        let mark = |pen: &mut Pen, p: Vec2, r: f32, shade: f32, color: [f32; 4]| {
            if p.cmpge(inner_pos + r).all() && p.cmple(inner_max - r).all() {
                let at = p.round() - r;
                pen.fill(at - 1.0, Vec2::splat(2.0 * r + 2.0), [0.0, 0.0, 0.0, shade]);
                pen.fill(at, Vec2::splat(2.0 * r), color);
            }
        };

        if pen.gfx.has("minimap") {
            draw_clipped(pen, "minimap", view.to_screen(bg_min), bg_size * view.scale);
        }

        if let Some(&goal) = hero_route.last() {
            // A dot every 4 px back from the goal, so they stay put as the hero walks.
            let back = hero_route.iter().rev().copied().chain([hero_pos]);
            let corners: Vec<Vec2> = back.map(|p| view.to_screen(p)).collect();
            let mut gap = 0.0;
            for pair in corners.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                let len = a.distance(b);
                while gap <= len {
                    let p = a.lerp(b, gap / len.max(1e-3));
                    mark(pen, p, 1.0, 0.5, [1.0, 0.88, 0.25, 0.95]);
                    gap += 4.0;
                }
                gap -= len;
            }
            mark(pen, view.to_screen(goal), 2.0, 0.8, [1.0, 0.35, 0.15, 1.0]);
        }

        for mate in &self.team_states {
            if mate.map == world.id && mate.id != self.team_self {
                let at = world.cell_to_world(mate.cell.into());
                mark(pen, view.to_screen(at), 3.0, 0.8, TEAMMATE);
            }
        }

        for (_, at) in &self.bosses {
            mark(pen, view.to_screen(*at), 4.0, 1.0, BOSS);
        }

        if let Some((at, since)) = self.glint {
            let left = 1.0 - ((self.clock - since) / GLINT_MS) as f32;
            if left > 0.0 {
                let r = if (self.clock - since) % 500.0 < 250.0 {
                    3.0
                } else {
                    2.0
                };
                mark(pen, view.to_screen(at), r, left, [1.0, 0.95, 0.6, left]);
            }
        }

        if let Some(path) = self.hero_icon.as_deref()
            && let Some(size) = pen.gfx.texture_size(path)
        {
            let big = view == self.big_map_view;
            let size = if big { size * 2.0 } else { size };
            let at = (view.to_screen(hero_pos) - size / 2.0).round();
            draw_clipped(pen, path, at, size);
        }
    }

    /// The character page: `Dialog7`'s lines and its box, with the tree's points.
    fn role(&mut self, pen: &mut Pen, hero: &Hero) {
        let Some(at) = self.at("0-132") else { return };
        let right = at.x + self.size("0-132").x - 12.0;
        let level = hero.level.to_string();
        let exp = if hero.at_max_level() {
            data::text("level_max").to_string()
        } else {
            exp_percent(hero)
        };
        let pk = hero.infamy.points.to_string();
        let floor = match hero.tower.won {
            0 => "—".to_string(),
            won => floor_name(won),
        };
        let lines = [
            ("role_name", hero.name.as_str()),
            ("role_level", &level),
            ("role_exp", &exp),
            ("role_class", self.profession_name(hero.profession)),
            ("role_pk", &pk),
            ("role_spouse", hero.spouse.as_deref().unwrap_or("—")),
            ("role_title", self.nobility.title(hero.body <= 2)),
            ("role_tower", &floor),
        ];
        for (i, (label, value)) in lines.into_iter().enumerate() {
            let at = at + Vec2::new(12.0, 14.0 + i as f32 * 26.0);
            kit::line(pen, &self.font, at, right, data::text(label), value);
        }
        self.flag_line(pen, hero, at + Vec2::new(12.0, 14.0 + 8.0 * 26.0), right);
        // Where the attribute points were: the passive tree's.
        let (box_at, room) = (at + Vec2::new(8.0, 248.0), right - at.x - 4.0);
        pen.inset(box_at, Vec2::new(room, 36.0));
        let left = hero.tree.left(hero.profession.0, hero.level).to_string();
        let (p, right) = (box_at + Vec2::new(10.0, 12.0), box_at.x + room - 10.0);
        kit::line(pen, &self.font, p, right, data::text("tree_points"), &left);
    }

    fn attributes(&mut self, pen: &mut Pen, stats: &Stats) {
        let Some(at) = self.at("0-451") else { return };
        let size = Vec2::new(PANEL_SIZE.x, ATTR_H);
        self.window(pen, at, size);
        for y in ATTR_RULES {
            let rule = Vec2::new(size.x - 22.0, 1.0);
            let (at, size) = pen.f.snap_rect(at + Vec2::new(11.0, y), rule);
            pen.fill(at, size, RULE);
        }
        self.touch("0-451", at, self.size("0-451"), false);
        self.close_control(pen, "451-1180");
        let n = |v: u32| data::number(v);
        let gifts = rules::hero::gifts(&self.subclasses, &self.held_tree, self.worn_items());
        let gift = |g| percent(gifts[g] as f32);
        let attack = format!("{}-{}", n(stats.min_attack), n(stats.max_attack));
        let life = [("stat_hp", n(stats.max_hp)), ("stat_mp", n(stats.max_mp))];
        let fight = [
            ("stat_attack", attack),
            ("stat_defense", n(stats.defense)),
            ("stat_magic_attack", n(stats.magic_attack)),
            ("stat_magic_defense", n(stats.magic_defense)),
            ("stat_dodge", data::tenths(stats.dodge as f32 / 10.0)),
            ("stat_accuracy", gift(Gift::Accuracy)),
            ("stat_critical", gift(Gift::CriticalStrike)),
            ("stat_magic_critical", gift(Gift::SkillCriticalStrike)),
            ("stat_immunity", gift(Gift::Immunity)),
            ("stat_penetration", gift(Gift::Penetration)),
            ("stat_breakthrough", gift(Gift::Breakthrough)),
            ("stat_block", gift(Gift::Block)),
            ("stat_detoxication", gift(Gift::Detoxication)),
            ("stat_life_leech", gift(Gift::LifeLeech)),
        ];
        let magic = gift(Gift::MagicDamageReduction);
        let spared = [
            ("stat_damage_reduction", gift(Gift::DamageReduction)),
            ("stat_magic_damage_reduction", magic),
        ];
        let right = at.x + 204.0 - 14.0;
        for (key, lines) in [
            ("451-3038", &life[..]),
            ("451-3039", &fight),
            ("451-3040", &spared),
        ] {
            let Some(at) = self.at(key) else { continue };
            for (i, (label, value)) in lines.iter().enumerate() {
                let at = at + Vec2::Y * (i as f32 * LINE);
                kit::line(pen, &self.font, at, right, data::text(label), value);
            }
        }
    }

    /// A window of ours, the blue one's frame round its plain ground, at any size.
    fn window(&self, pen: &mut Pen, at: Vec2, size: Vec2) {
        Self::draw_window(pen, at, size);
    }

    pub(crate) fn draw_window(pen: &mut Pen, at: Vec2, size: Vec2) {
        Self::draw_window_scaled(pen, at, size, 1.0);
    }

    pub(crate) fn draw_window_scaled(pen: &mut Pen, at: Vec2, size: Vec2, scale: f32) {
        pen.shadow(|pen| Self::window_art(pen, at, size, scale));
        Self::window_art(pen, at, size, scale);
    }

    fn window_art(pen: &mut Pen, at: Vec2, size: Vec2, scale: f32) {
        if pen.gfx.texture_size(PANEL).is_none() {
            return;
        }
        let mut quad = |pos: Vec2, size: Vec2, from: Vec2, span: Vec2| {
            let (a, b) = (from / PANEL_SIZE, (from + span) / PANEL_SIZE);
            pen.f
                .quad(PANEL, at + pos, size, [a.x, a.y, b.x, b.y], WHITE);
        };
        let [src_l, src_t, src_r, src_b] = PANEL_CORNER;
        let [left, top, right, bottom] = PANEL_CORNER.map(|v| v * scale);
        let edge = PANEL_EDGE * scale;
        let far = size - Vec2::new(right, bottom);
        let from_far = PANEL_SIZE - Vec2::new(src_r, src_b);
        let near = Vec2::new(left, top);
        let from_near = Vec2::new(src_l, src_t);
        let middle = far - near;
        let ground = size - 2.0 * edge;
        quad(Vec2::splat(edge), ground, from_near, from_far - from_near);
        for (y, v, h, sh) in [(0.0, 0.0, top, src_t), (far.y, from_far.y, bottom, src_b)] {
            for (x, u, w, sw) in [(0.0, 0.0, left, src_l), (far.x, from_far.x, right, src_r)] {
                quad(
                    Vec2::new(x, y),
                    Vec2::new(w, h),
                    Vec2::new(u, v),
                    Vec2::new(sw, sh),
                );
            }
        }
        // Whole turns, each a little longer or shorter so they fill the edge.
        let turns = (middle / (PANEL_TURN * scale)).round().max(Vec2::ONE);
        let turn = middle / turns;
        for i in 0..turns.x as u32 {
            let x = left + i as f32 * turn.x;
            for (y, v, h, sh) in [(0.0, 0.0, top, src_t), (far.y, from_far.y, bottom, src_b)] {
                let (from, span) = (Vec2::new(PANEL_FROM.x, v), Vec2::new(PANEL_TURN.x, sh));
                quad(Vec2::new(x, y), Vec2::new(turn.x, h), from, span);
            }
        }
        let mut done = 0.0;
        while done < turns.y {
            let n = PANEL_TURNS.min(turns.y - done);
            let y = top + done * turn.y;
            for (x, u, w, sw) in [(0.0, 0.0, left, src_l), (far.x, from_far.x, right, src_r)] {
                let (from, span) = (Vec2::new(u, PANEL_FROM.y), Vec2::new(sw, n * PANEL_TURN.y));
                quad(Vec2::new(x, y), Vec2::new(w, n * turn.y), from, span);
            }
            done += n;
        }
    }

    /// The character window and the title on its plate.
    fn sheet_window(&self, pen: &mut Pen, at: Vec2, title: &str) {
        if pen.gfx.texture_size(SHEET).is_none() {
            return;
        }
        pen.shadow(|pen| _ = pen.picture(SHEET, at, SHEET_SIZE));
        pen.picture(SHEET, at, SHEET_SIZE);
        let (plate, room) = SHEET_PLATE;
        let px = self.title.fit(title, room.x, 13.0);
        let middle = at + plate + room / 2.0;
        let at = middle - self.title.ink_center(title, px, pen.dpi);
        pen.text(&self.title, title, pen.f.snap_point(at), px, kit::BRASS);
    }

    /// Items on display use their own models when available, otherwise their cropped icons.
    fn load_meshes(&mut self, gfx: &mut Gfx, models: (&Vfs, &RoleDb)) {
        let inv = self.inv.bag.iter().chain(&self.inv.worn);
        let inv = inv.chain(&self.inv.alt).flatten().map(|s| s.id);
        let bank = self.bank.iter().flat_map(|b| &b.data.tabs[b.tab].slots);
        let seen = self.view_equip.iter().flat_map(|v| &v.inv.worn);
        let offered = self.trade.iter().flat_map(|t| &t.theirs);
        let goods = self.shop.iter().flat_map(|shop| {
            let page = shop.pages[shop.page].iter();
            page.map(|&(_, idx)| shop.items[idx])
                .chain(shop.mall_goods())
        });
        let ids: Vec<u32> = inv
            .chain(bank.flatten().map(|s| s[0]))
            .chain(seen.flatten().map(|s| s.id))
            .chain(offered.map(|(_, s)| s.id))
            .chain(goods)
            .chain(self.breed_previews().into_iter().flatten().map(|s| s.id))
            .filter(|id| !self.item_meshes.contains_key(id))
            .collect();
        for id in ids {
            // A garment shows its own icon; only one the client has none for, its model.
            let iconed = looks::Part::of(id) == Some(looks::Part::Garment)
                && self.icons.len_of(&format!("item{id}")) > 0;
            let mesh = (!iconed).then(|| ItemMesh::load(models.0, models.1, id));
            let mesh = mesh.flatten();
            if mesh.is_none()
                && let Some(path) = self.icon(id).map(str::to_owned)
            {
                let vfs = models.0;
                let crop = |path: &String| {
                    let img = vfs.picture(path)?;
                    Some((opaque_bounds(&img), opaque_share(&img)))
                };
                self.icon_crops
                    .entry(path)
                    .or_insert_with_key(|path| crop(path).unwrap_or((kit::WHOLE, 1.0)));
            }
            self.item_meshes.insert(id, mesh);
            let Some((_, _, ani)) = quality(id) else {
                continue;
            };
            let shape = rules::gear::size(id);
            for (i, path) in self.slot_fx.get(ani).into_iter().flatten().enumerate() {
                if self.glows.insert((ani, shape, i))
                    && let Some(img) = models.0.picture(path)
                {
                    gfx.upload(&glow_key(ani, shape, i), &quality_glow(&img, shape));
                }
            }
        }
    }

    /// Dialog12's first slot is 40 × 40 at (28, 28). Compress the bevel to a
    /// hairline and stretch only the blue interior across a multi-cell item.
    fn item_wells(&self, pen: &mut Pen, boxes: impl IntoIterator<Item = (Vec2, Vec2)>) {
        let ani = self.controls.get("0-153").and_then(|c| c.ani.as_deref());
        let Some(path) = ani.and_then(|a| self.picture(a, 0)) else {
            return;
        };
        let Some(tex) = pen.gfx.texture_size(path) else {
            return;
        };
        let line = pen.f.hairline();
        let cuts = |len: f32| {
            [
                (0.0, line, 28.0, 32.0),
                (line, len - 2.0 * line, 32.0, 64.0),
                (len - line, line, 64.0, 68.0),
            ]
        };
        for (at, size) in boxes {
            for (y, h, v0, v1) in cuts(size.y) {
                for (x, w, u0, u1) in cuts(size.x) {
                    let uv = [u0 / tex.x, v0 / tex.y, u1 / tex.x, v1 / tex.y];
                    let at = at + Vec2::new(x, y);
                    pen.f.quad(path, at, Vec2::new(w, h), uv, WHITE);
                }
            }
        }
    }

    fn item_well(&self, pen: &mut Pen, at: Vec2, size: Vec2) {
        self.item_wells(pen, [(at, size)]);
    }

    fn drop_preview(pen: &mut Pen, at: Vec2, size: Vec2, color: [f32; 4]) {
        let (at, size) = grid_rect(pen.f, at, size);
        pen.fill(at, size, color);
        let [r, g, b, _] = color;
        pen.outline(at, size, [r, g, b, 1.0]);
    }

    fn draw_level_orb(&self, pen: &mut Pen, at: Vec2, level: u32) {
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
            pen.picture(&path, pos, size);
            pos.x += step;
        }
    }

    fn draw_sheet(&mut self, pen: &mut Pen, hero: &Hero, stats: &Stats) {
        let Some(page) = self.sheet else { return };
        if let Some(at) = self.at("0-131") {
            let title = match page {
                Page::Role => "page_role",
                Page::Equipment => "page_equipment",
                Page::Alternate => "page_alternate",
            };
            self.sheet_window(pen, at, data::text(title));
            self.touch("0-131", at, self.size("0-131"), false);
            self.draw_level_orb(pen, at, hero.level);
        }
        for (key, section, on) in [
            ("131-1504", "check61", page == Page::Role),
            ("131-1506", "check64", page == Page::Equipment),
            ("131-1030", "swapuse_standbybtn", page == Page::Alternate),
            ("131-1028", "check65", self.tree.is_some()),
            ("131-3009", "fitwork_queryfitworkbtn", self.subclass),
        ] {
            self.control_as(pen, key, Some(section), on);
        }
        self.close_control(pen, "131-1027");
        if self.attributes_open && page != Page::Role {
            self.attributes(pen, stats);
        }
        match page {
            Page::Role => self.role(pen, hero),
            Page::Equipment => self.equipment(pen, hero, false),
            Page::Alternate => self.equipment(pen, hero, true),
        }
    }

    /// An equipment page: a slot for each piece of the main set, or of the alternate set with
    /// the button that switches sets, as big as it is in the bag.
    fn equipment(&mut self, pen: &mut Pen, hero: &Hero, alt: bool) {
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
            self.touch(format!("gear-slot {i}"), pos, size, false);
            let stack = self.inv.get(spot).filter(|_| self.drag != Some(spot));
            let item = stack.map(|s| (s, self.gear_cell(i, spot, s.id)));
            let (pos, size) = self.gear_slot(pen, i, page, "gear", item);
            let mut next = self.inv;
            if let Some(from) = self.drag
                && let Some(stack) = self.inv.get(from)
                && (from == spot || next.swap(hero.profession, hero.level, hero.body, from, spot))
            {
                if self.gear_slot_index_at(self.mouse) == Some(i) {
                    let cell = self.grid_cell_at(stack.id, pos, DOLL_GRID, w as usize, h as usize);
                    let (pos, size) = gear_box(pen, i, pos, stack.id, cell);
                    Self::drop_preview(pen, pos, size, FITS);
                } else if from != spot {
                    Self::drop_preview(pen, pos, size, FITS);
                }
            }
        }
        if !alt {
            let place = (page + CLOSET, Vec2::new(106.0, kit::PILL_H));
            let word = data::text("wardrobe");
            self.word_button(pen, "wardrobe", place, word, Look::Up);
        }
        if alt {
            // `CDlgSubWeapon::OnRefreshWindow`: the picture by the set worn.
            let section = if self.inv.alt_on {
                "swapuse_swapmainsbtn"
            } else {
                "swapuse_usemainsbtn"
            };
            self.button(pen, "428-1681", section);
        }
    }

    /// Slot `i` of `DOLL` with what's in it, at its cell, as a control of `kind`: gives the slot's
    /// place.
    fn gear_slot(
        &mut self,
        pen: &mut Pen,
        i: usize,
        page: Vec2,
        kind: &str,
        item: Option<(Stack, (usize, usize))>,
    ) -> (Vec2, Vec2) {
        let (gear, [x, y, w, h]) = DOLL[i];
        let line = pen.f.hairline();
        let (pos, size) = pen
            .f
            .snap_rect(page + Vec2::new(x, y), Vec2::new(w, h) * DOLL_GRID);
        let inner = size - line;
        pen.fill(pos, size, BLACK);
        self.item_well(pen, pos, inner);
        for (cells, along, bar) in [
            (w, Vec2::X, Vec2::new(line, inner.y)),
            (h, Vec2::Y, Vec2::new(inner.x, line)),
        ] {
            for cell in 1..cells as usize {
                let at = pen.f.snap_point(pos + along * cell as f32 * DOLL_GRID) - along * line;
                pen.fill(at, bar, [0., 0., 0., 0.65]);
            }
        }
        if let Some((stack, cell)) = item {
            let (at, area) = gear_box(pen, i, pos, stack.id, cell);
            self.touch(format!("{kind} {i}"), at, area, false);
            self.item_well(pen, at, area - line);
            let hovered = !self.dragging() && self.over(at, area);
            self.framed_item(pen, stack, at, area - line, hovered);
        } else {
            engraving(pen, gear, pos, inner);
        }
        (pos, size)
    }

    fn item_grid(&self, pen: &mut Pen, grid: Vec2, columns: usize, rows: usize) {
        let size = Vec2::new(columns as f32, rows as f32) * GRID;
        let line = pen.f.hairline();
        let (at, size) = pen.f.snap_rect(grid, size);
        pen.fill(at - line, size + line, BLACK);
        let boxes: Vec<_> = (0..columns * rows)
            .map(|cell| grid + cell_pos(cell, columns) * GRID)
            .map(|pos| grid_rect(pen.f, pos, Vec2::splat(GRID)))
            .collect();
        self.item_wells(pen, boxes);
    }

    /// An item in a grid. It lights up under the mouse unless it's `still`; `locked`, it's shaded.
    fn grid_item(&mut self, pen: &mut Pen, stack: Stack, pos: Vec2, still: bool, locked: bool) {
        let size = footprint(stack.id);
        let hovered = !still && !self.dragging() && self.over(pos, size);
        let (pos, size) = grid_rect(pen.f, pos, size);
        self.item_well(pen, pos, size);
        let (profession, level, body) = self.wearer;
        let fits = |gear| {
            rules::gear::can_equip(profession, level, stack.id, gear)
                && rules::gear::cut_for(stack.id, body)
        };
        self.framed_item(pen, stack, pos, size, hovered);
        if Gear::of(stack.id).is_some_and(|gear| !fits(gear)) {
            pen.fill(pos, size, UNFIT);
        }
        if locked {
            pen.fill(pos, size, [0.0, 0.0, 0.0, 0.45]);
            pen.outline(pos, size, kit::BRASS);
        }
    }

    /// Where in a grid what is dragged would go.
    fn cell_preview(pen: &mut Pen, grid: Vec2, columns: usize, cell: usize, id: u32, fits: bool) {
        let color = if fits { FITS } else { BLOCKED };
        let pos = grid + cell_pos(cell, columns) * GRID;
        Self::drop_preview(pen, pos, footprint(id), color);
    }

    /// The item on the mouse, wherever it is from.
    fn dragged(&self) -> Option<Stack> {
        (self.booth_drag().or_else(|| self.bank_drag()))
            .or_else(|| self.drag.and_then(|spot| self.inv.get(spot)))
    }

    /// What is dragged out of the bag.
    fn bag_drag(&self) -> Option<Stack> {
        match self.drag {
            Some(Spot::Bag(i)) => self.inv.bag[i],
            _ => None,
        }
    }

    fn framed_item(&mut self, pen: &mut Pen, stack: Stack, pos: Vec2, size: Vec2, hovered: bool) {
        let mut rim = quality(stack.id).map_or([0.14, 0.23, 0.29, 1.0], |(_, color, _)| color);
        if hovered {
            rim = kit::BRASS;
            pen.fill(pos, size, [1.0, 0.74, 0.32, 0.12]);
        }
        self.item_cell(pen, stack, pos, size);
        pen.outline(pos, size, rim);
    }

    /// The bag: its grid, the items over it, and the silver.
    fn bag_window(&mut self, pen: &mut Pen, hero: &Hero) {
        let Some(at) = self.at("0-153") else { return };
        let size = self.size("0-153");
        self.window(pen, at, size);
        self.touch("0-153", at, size, false);
        self.close_button(pen, "153-close", at + CLOSE_INSET);

        let grid = at + GRID_AT;
        self.grid_at = grid;
        self.item_grid(pen, grid, COLUMNS, ROWS_BAG);
        for cell in 0..BAG {
            let pos = grid + cell_pos(cell, COLUMNS) * GRID;
            self.touch(format!("bag {cell}"), pos, Vec2::splat(GRID), false);
        }
        for i in 0..BAG {
            let Some(stack) = self.inv.bag[i] else {
                continue;
            };
            if self.drag == Some(Spot::Bag(i)) {
                continue;
            }
            let pos = grid + cell_pos(i, COLUMNS) * GRID;
            let locked = self.reserved(i) || self.blessing(i) || self.breeding(i);
            self.grid_item(pen, stack, pos, false, locked);
        }
        if let Some(stack) = self.dragged()
            && self.hit(self.mouse).is_some_and(|k| k.starts_with("bag "))
        {
            let cell = self.drop_cell(stack.id);
            let skip = match self.drag {
                Some(Spot::Bag(i)) => Some(i),
                _ => None,
            };
            let can_swap = |from| {
                let mut next = self.inv;
                let to = Spot::Bag(cell);
                next.swap(hero.profession, hero.level, hero.body, from, to)
            };
            let color = match self.inv.under(cell, stack.id, skip).as_deref() {
                Some([]) => FITS,
                Some([_]) if self.drag.is_some_and(can_swap) => SWAPS,
                _ => BLOCKED,
            };
            let pos = grid + cell_pos(cell, COLUMNS) * GRID;
            Self::drop_preview(pen, pos, footprint(stack.id), color);
        }
        let line = grid + Vec2::new(0.0, ROWS_BAG as f32 * GRID + 10.0);
        Self::art(pen, "silver", line, Vec2::new(38.0, 19.0));
        let amount = data::number(self.silver);
        let at = line + Vec2::new(44.0, 3.0);
        pen.text(&self.font, &amount, at, PX, WHITE);
        if self.on_page {
            return;
        }
        let right = line + Vec2::new(COLUMNS as f32 * GRID - arena::SMALL.x, -2.0);
        let in_use = self.bag_in_use();
        let look = if in_use { Look::Off } else { Look::Up };
        let place = (right, arena::SMALL);
        self.word_button(pen, "bag-tidy", place, data::text("bag_tidy"), look);
    }

    /// Whether another window counts on where things in the bag lie.
    fn bag_in_use(&self) -> bool {
        (0..BAG).any(|i| self.reserved(i) || self.blessing(i) || self.breeding(i))
    }

    /// An item where it lies: in its quality's colour, its picture and count.
    fn item_cell(&mut self, pen: &mut Pen, stack: Stack, at: Vec2, size: Vec2) {
        if let Some((_, _, ani)) = quality(stack.id)
            && let Some(frames) = self.slot_fx.get(ani).filter(|f| !f.is_empty())
        {
            let frame = (self.clock / 100.0) as usize % frames.len();
            let key = glow_key(ani, rules::gear::size(stack.id), frame);
            if pen.gfx.has(&key) {
                let tint = [1.0, 1.0, 1.0, QUALITY_GLOW];
                pen.f.quad(&key, at, size, kit::WHOLE, tint);
            }
        }
        self.item_picture(pen, stack.id, at, size, 0.0);
        self.stack_count(pen, stack, at + size);
        self.lease_label(pen, stack, at, size);
    }

    /// An item's own model as large as fits in the box, or its icon.
    fn item_picture(&self, pen: &mut Pen, id: u32, at: Vec2, size: Vec2, depth: f32) {
        self.item_art(pen, id, at, size, depth);
        self.scroll_label(pen, id, at, size, false);
    }

    fn item_art(&self, pen: &mut Pen, id: u32, at: Vec2, size: Vec2, depth: f32) {
        let wide = size.cmpgt(Vec2::splat(1.5 * GRID));
        let pad = if wide.any() {
            Vec2::select(wide, Vec2::splat(WIDE_PAD), Vec2::splat(NARROW_PAD))
        } else {
            Vec2::splat(CELL_PAD)
        };
        if let Some(Some(mesh)) = self.item_meshes.get(&id) {
            let mut shown = self.shown_items.borrow_mut();
            let look = *pen.gfx.look();
            // One dragged is at a new place each frame.
            if shown.0 != Some(look) || shown.1.len() > 128 {
                *shown = (Some(look), HashMap::new());
            }
            let key = (id, [at.x, at.y, size.x, size.y].map(f32::to_bits));
            let built = shown.1.entry(key).or_insert_with(|| {
                let mut b = RoleMesh::default();
                mesh.build(
                    at + pad,
                    size - 2.0 * pad,
                    |part| ease(id, part),
                    &look,
                    &mut b,
                );
                b
            });
            for b in &built.batches {
                pen.gfx.texture_size(&b.texture);
            }
            pen.f.figure(built, depth);
            return;
        }
        let Some(path) = self.icon(id) else { return };
        let Some(tex) = pen.gfx.texture_size(path) else {
            return;
        };
        let (uv, share) = *self.icon_crops.get(path).unwrap_or(&(kit::WHOLE, 1.0));
        let picture = Vec2::new(uv[2] - uv[0], uv[3] - uv[1]) * tex;
        let room = size - 2.0 * pad;
        if is_arrow(id) {
            // Its icon runs corner to corner of a square; stretched to its 1 × 2 box, it stands
            // nearly upright.
            return pen
                .f
                .quad(path, pen.f.snap_point(at + pad), room, uv, WHITE);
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
        let zoom = if Gear::of(id) == Some(Gear::Body) {
            let cover = share * (tex * fit[long]).element_product() / room.element_product();
            zoom.min((ARMOR_COVER / cover).sqrt())
        } else {
            zoom * ease(id, picture * fit[long] / room)
        };
        let shown = picture * fit[long] * zoom;
        let mut seen = shown;
        seen[long] = shown[long].min(room[long]);
        let pos = pen.f.snap_point(at + (size - seen) / 2.0);
        let kept = seen[long] / shown[long];
        let off = (uv[long + 2] - uv[long]) * (1.0 - kept) / 2.0;
        let (u0, u1) = (uv[long] + off, uv[long + 2] - off);
        // Where it runs off, it fades out over `ICON_FADE` px in 1 px steps.
        let fade = if zoom > 1.0 { ICON_FADE } else { 0.0 };
        let steps = fade as usize;
        let mut band = |from: f32, to: f32, alpha: f32| {
            let (mut p, mut s, mut t) = (pos, seen, uv);
            p[long] += from;
            s[long] = to - from;
            t[long] = u0 + (u1 - u0) * from / seen[long];
            t[long + 2] = u0 + (u1 - u0) * to / seen[long];
            pen.f.quad(path, p, s, t, [1.0, 1.0, 1.0, alpha]);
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
        let gear = DOLL[i].0;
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
        index(key, "gear ").or_else(|| index(key, "gear-slot "))
    }

    fn gear_drop_cell(&self, i: usize, id: u32) -> Option<(usize, usize)> {
        let alt = self.sheet == Some(Page::Alternate);
        let page = self.at(gear_page(alt))?;
        let &(_, [x, y, sw, sh]) = DOLL.get(i)?;
        let (at, w, h) = (page + Vec2::new(x, y), sw as usize, sh as usize);
        Some(self.grid_cell_at(id, at, DOLL_GRID, w, h))
    }

    fn stack_count(&self, pen: &mut Pen, stack: Stack, bottom_right: Vec2) {
        if !is_arrow(stack.id) || stack.amount < 2 {
            return;
        }
        // GridNum and ImageNum use 16 px digit sprites, spaced 8 px at the bottom right.
        let mut at = bottom_right - Vec2::new(10.0, 16.0);
        for digit in stack.amount.to_string().chars().rev() {
            if let Some(path) = self.picture(&format!("main3_num{digit}pic"), 0) {
                self.pic(pen, path, at);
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
        let pen = &mut Pen::new(gfx, f, dpi);
        let ping = ping.map_or("–".into(), |ms| format!("{ms} ms"));
        let mut s = data::text("status_line").to_owned();
        for part in [format!("{},{}", cell.x, cell.y), ping, fps.to_string()] {
            s = s.replacen("%s", &part, 1);
        }
        let at = Vec2::new(5.0, 2.0);
        let strip = 2.0 * at + Vec2::new(self.font.width(&s, PX) + 1.0, PX + 3.0);
        pen.fill(Vec2::ZERO, strip, [0.0, 0.0, 0.0, 0.8]);
        pen.shaded(&self.font, &s, at, 1.0, PX, MSG_BODY);
    }

    pub fn role_name_width(&self, text: &str, px: f32) -> f32 {
        // Measured at one size: a zoom goes through hundreds.
        self.font.width(text, PX) * px / PX
    }

    /// A role's name (`CPlayer::ShowName`), shadowed 1 px down right.
    pub fn role_name(
        &self,
        pen: &mut Pen,
        text: &str,
        color: [f32; 4],
        shadow: [f32; 4],
        at: Vec2,
        px: f32,
    ) {
        if color[..3] == BLACK[..3] {
            // A light edge all round, or a dark wall would hide it.
            pen.ringed(&self.font, text, at, px, color, shadow);
            return;
        }
        let drop = Vec2::splat(pen.f.hairline());
        pen.text(&self.font, text, at + drop, px, shadow);
        pen.text(&self.font, text, at, px, color);
    }

    /// `C2DMapItem::Show`: each item's name centred on its `top` in quality colour
    /// (`CItem::GetTipNameColor`) or `0xffff00`, outlined 1 px in black so every rarity stays
    /// readable on bright floors. One that would lie on another goes over it; the one under the
    /// mouse stands on a plate, over the others. Gives back where each item's name lies.
    pub fn ground_labels(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        mut tags: Vec<(usize, (u32, u32), Vec2, bool)>,
        line: f32,
        dpi: f32,
    ) -> Vec<(usize, Vec2, Vec2)> {
        let pen = &mut Pen::new(gfx, f, dpi);
        tags.sort_by(|a, b| b.2.y.total_cmp(&a.2.y));
        let mut laid: Vec<(usize, Vec2, Vec2)> = Vec::new();
        let mut names = Vec::new();
        for (i, (id, plus), top, lit) in tags {
            let Some(item) = data::get().item(id) else {
                continue;
            };
            let name = match plus {
                0 => item.name.to_string(),
                n => format!("{} +{n}", item.name),
            };
            let width = self.font.width(&name, PX);
            let mut at = Vec2::new(top.x - pen.snap(width / 2.0), top.y);
            let size = Vec2::new(width + 4.0, line);
            while let Some((_, other, _)) = laid.iter().find(|&&(_, other, wide)| {
                at.cmplt(other + wide - 0.01).all() && other.cmplt(at + size - 0.01).all()
            }) {
                at.y = other.y - line;
            }
            laid.push((i, at, size));
            names.push((id, name, at, size, lit));
        }
        names.sort_by_key(|n| n.4);
        for (id, name, at, size, lit) in names {
            let color = quality(id).map_or(MSG_BODY, |(_, color, _)| color);
            if lit {
                let plate = size + Vec2::new(6.0, 5.0);
                pen.fill(at - Vec2::new(5.0, 3.0), plate, [0.0, 0.0, 0.0, 0.7]);
            }
            let px = pen.f.hairline();
            for off in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
                pen.text(&self.font, &name, at + off * px, PX, BLACK);
            }
            pen.text(&self.font, &name, at, PX, color);
        }
        laid
    }

    pub fn over_ui(&self) -> bool {
        self.hit(self.mouse).is_some()
    }

    /// The spell on the skill row or item bar key under the mouse.
    pub fn hovered_spell(&self) -> Option<u32> {
        let key = self.hit(self.mouse)?;
        if let Some(k) = index::<usize>(key, "quick ") {
            return self.quick[k];
        }
        match self.bar.slots[index::<usize>(key, "bar ")?] {
            Some(bar::Quick::Skill(id)) => Some(id),
            _ => None,
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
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
                ("spell" | "choose", id) => id.parse().ok()?,
                _ => return None,
            }
        };
        hero.skills.iter().find(|s| s.id == id).copied()
    }

    /// `CMyShellDlg::ShowMagicTip`: its name, its level line and what it does; the passive
    /// tree raises it.
    fn magic_tip(&self, pen: &mut Pen, skill: Skill, skills: &[Skill]) {
        let form = crate::skill::form(skill.id, self.inv.epic);
        let magic = self.magics.get(&form);
        let Some((magic, rank)) = magic.and_then(|m| Some((m, m.ranks.get(skill.level)?))) else {
            return;
        };
        let level = data::text("skill_level").replace("%s", &(skill.level + 1).to_string());
        let slot = self.hit(self.mouse).and_then(|key| index(key, "quick "));
        let others = slot.map_or(Vec::new(), |k| self.keyed(skills, k));
        let others: Vec<&str> = (others.iter())
            .filter(|&&id| id != skill.id)
            .map(|id| self.magics[id].name.as_str())
            .collect();
        let shares = match others.is_empty() {
            true => String::new(),
            false => data::text("skill_shares").replace("%s", &others.join(", ")),
        };
        let lines = [
            magic.name.clone(),
            level,
            crate::skill::price(magic, rank),
            rank.desc_ex.clone(),
            shares,
        ];
        self.text_tip(pen, &lines);
    }

    /// `CMyShellDlg::ShowMagicTip`'s box: wrapped lines under a yellow name, under the mouse.
    fn over_kills(&self) -> bool {
        let (at, size) = crate::zoomnum::kill_box(self.screen);
        kit::inside(self.mouse, at, size)
    }

    fn text_tip(&self, pen: &mut Pen, lines: &[String]) -> (Vec2, Vec2) {
        let titled = lines.len() > 1;
        let mut rows = Vec::new();
        for (i, line) in lines.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
            let color = if titled && i == 0 { MSG_BODY } else { WHITE };
            let wrapped = self.font.wrap(line, MAGIC_TIP_WRAP, MAGIC_TIP_PX);
            rows.extend(wrapped.iter().cloned().map(|line| (line, color)));
        }
        let widths = (rows.iter()).map(|(line, _)| self.font.width(line, MAGIC_TIP_PX));
        let text_w = widths.fold(0.0, f32::max);
        let size =
            (Vec2::new(text_w, rows.len() as f32 * MAGIC_TIP_LINE) + 2.0 * MAGIC_TIP_PAD).ceil();
        let under = self.mouse.y + 32.0;
        let at = Vec2::new(
            self.mouse.x.min(self.screen.x - size.x).max(0.0),
            if under + size.y <= self.screen.y {
                under
            } else {
                (self.mouse.y - 32.0 - size.y).max(0.0)
            },
        );
        pen.shadow(|pen| pen.fill(at, size, BLACK));
        pen.fill(at, size, TIP_GROUND);
        pen.outline(at, size, MAGIC_TIP_FRAME);
        for (row, (line, color)) in rows.iter().enumerate() {
            let p = at + MAGIC_TIP_PAD + Vec2::Y * (row as f32 * MAGIC_TIP_LINE);
            pen.text(&self.font, line, p, MAGIC_TIP_PX, *color);
        }
        (at, size)
    }

    /// What's held or hovered, over all windows: a tip shows once its pictures are in.
    pub fn overlay(&self, gfx: &mut Gfx, f: &mut Frame, hero: &Hero, dpi: f32) {
        let pen = &mut Pen::new(gfx, f, dpi);
        let window = pen.gfx.begin_window(pen.f, "tip");
        self.held_or_tip(pen, hero);
        pen.gfx.end_window(pen.f, window);
    }

    fn held_or_tip(&self, pen: &mut Pen, hero: &Hero) {
        if let Some(k) = self.bar.held {
            if let Some(quick) = self.shown_quick(k)
                && self.hit(self.mouse) != self.down.as_deref()
            {
                self.quick_art(pen, quick, self.mouse - SKILL_ICON / 2.0, SKILL_ICON);
            }
            return;
        }
        if let Some(stack) = self.dragged() {
            let size = footprint(stack.id);
            let at = pen.f.snap_point(self.mouse - size / 2.0);
            self.item_picture(pen, stack.id, at, size, -DRAGGED_NEARER);
            return;
        }
        if let Some(lines) = self.tree_tip(hero) {
            self.text_tip(pen, &lines);
            return;
        }
        if let Some(skill) = self.spell_under_mouse(hero) {
            self.magic_tip(pen, skill, &hero.skills);
            return;
        }
        let under = self.hit(self.mouse);
        let dance = under
            .and_then(|k| index::<usize>(k, "421-")?.checked_sub(DANCE_KEY))
            .and_then(|i| self.subclasses.dances().nth(i));
        let says = |key: &str, shown: &str| Some(vec![data::text(key).replace("%s", shown)]);
        let words = if let Some(dance) = dance {
            Some(vec![dance.name.clone()])
        } else if let Some(tip) = self.subclass_tip() {
            Some(vec![tip])
        } else {
            match (self.bar_under_mouse(), under) {
                (Some(bar::Quick::Item(id)), _) => {
                    if let Some(item) = data::get().item(id) {
                        let count = self.bagged(id);
                        let color = if count > 0 { MSG_BODY } else { NONE_LEFT };
                        let left = data::text("tip_left").replace("%s", &data::number(count));
                        let left = Some((left, color));
                        self.item_tip(pen, Some(hero), item, [id, 1, 0].into(), left);
                    }
                    return;
                }
                (Some(bar::Quick::SwapGear), _) => says("page_alternate", ""),
                // An empty slot leads there.
                (_, Some(key))
                    if index::<usize>(key, "quick ").is_some_and(|k| self.quick[k].is_none()) =>
                {
                    says("tree_title", "")
                }
                (_, Some("noble-open")) => Some(self.nobility.tip(hero.body <= 2)),
                (_, Some("0-orb")) => {
                    let stats = hero.stats(self.worn_items());
                    let (key, now, most) = if self.mouse.x < self.screen.x / 2.0 {
                        ("tip_life", hero.hp, stats.max_hp)
                    } else {
                        ("tip_mana", hero.mp, stats.max_mp)
                    };
                    says(
                        key,
                        &format!("{} / {}", data::number(now), data::number(most)),
                    )
                }
                (_, None) if self.jar.prey > 0 && self.over_kills() => {
                    Some(vec![quest::jar(self.jar).unwrap_or_default()])
                }
                (_, Some(view::BTN_KEY)) => says("view_equip", ""),
                (_, Some("booth-reopen")) => says("booth_tip_open", ""),
                (_, Some("booth-quit")) => says("booth_tip_end", ""),
                (_, Some("145-1096")) => says("act_tip", ""),
                (_, Some("0-exp")) => {
                    let level = data::text("select_level").replace("%s", &hero.level.to_string());
                    let second = if hero.at_max_level() {
                        data::text("level_max").to_string()
                    } else {
                        data::text("tip_exp").replace("%s", &exp_percent(hero))
                    };
                    Some(vec![level, second])
                }
                (_, Some("arrows")) => {
                    let reserve = self.arrow_reserve(hero);
                    let mut lines = Vec::new();
                    if let Some(worn) = self.inv.arrows() {
                        let name = data::get()
                            .item(worn.id)
                            .map_or("", |item| item.name.as_str());
                        lines.push(format!("{name}: {}", data::number(worn.amount)));
                        if reserve > 0 {
                            lines.push(
                                data::text("tip_arrows_reserve")
                                    .replace("%s", &data::number(reserve)),
                            );
                        }
                    } else if let Some(next) = self.available_arrows(hero, 1) {
                        let name = data::get()
                            .item(next.id)
                            .map_or("", |item| item.name.as_str());
                        lines.push(
                            data::text("tip_arrows_next")
                                .replacen("%s", name, 1)
                                .replacen("%s", &data::number(next.amount), 1),
                        );
                        lines.push(
                            data::text("tip_arrows_reserve").replace("%s", &data::number(reserve)),
                        );
                    } else {
                        lines.push(data::text("need_arrows").to_string());
                    }
                    Some(lines)
                }
                (_, Some("ride")) => {
                    let cap = self.prefs.cap(crate::settings::Action::Ride);
                    let name = data::text("bind_ride");
                    Some(vec![match cap.is_empty() {
                        true => name.into(),
                        false => format!("{name} ({cap})"),
                    }])
                }
                (_, Some("vigor")) => {
                    let vigor = hero.vigor_shown.round() as u32;
                    says("tip_vigor", &format!("{vigor}/{}", hero.max_vigor))
                }
                (_, Some(key)) if let Some(i) = index::<usize>(key, "191-") => {
                    says(&format!("pk_hits_{}", PK_MODES[i].1), "")
                }
                _ => (self.pm_tip().or_else(|| self.broadcast_tip()))
                    .map(|tip| vec![tip])
                    .or_else(|| self.card_tip()),
            }
        };
        if let Some(words) = words {
            self.text_tip(pen, &words);
            return;
        }
        let shop_item = under
            .filter(|_| self.shop.as_ref().is_some_and(|s| !s.mall))
            .and_then(|key| self.shop_item(key))
            .and_then(|id| data::get().item(id));
        let price = |n: u32| {
            let color = if self.silver >= n { MSG_BODY } else { RED };
            let line = data::text("tip_price").replace("%s", &data::number(n));
            (line, color)
        };
        let shown = (self.view_item_under_mouse())
            .or_else(|| self.trade_item_under_mouse())
            .or_else(|| self.bless_item_under_mouse())
            .or_else(|| self.breed_item_under_mouse())
            .or_else(|| self.bank_item().map(|(_, stack)| stack));
        let (stack, price_line) = if let Some((stack, asked)) = self.booth_item_under_mouse() {
            (stack, Some(price(asked)))
        } else if let Some(stack) = shown {
            (stack, None)
        } else if let Some(item) = self.quest_item_under_mouse() {
            ([item, 1, 0].into(), None)
        } else if let Some(item) = shop_item {
            let stack = Stack {
                bound: self.honor_price(item) > 0,
                ..Stack::new(item.id, item.stack)
            };
            let honor = || {
                let color = if self.honor >= item.honor {
                    MSG_BODY
                } else {
                    RED
                };
                let line = data::text("tip_honor").replacen("%s", &data::number(self.honor), 1);
                (line.replacen("%s", &data::number(item.honor), 1), color)
            };
            let cost = match self.honor_price(item) {
                0 => (item.price > 0).then(|| price(item.price)),
                _ => Some(honor()),
            };
            (stack, cost)
        } else {
            let Some(spot) = self.spot_at(self.mouse) else {
                return;
            };
            let Some(stack) = self.inv.get(spot) else {
                return;
            };
            let worth = rules::gear::sale(stack);
            let sellable = matches!(spot, Spot::Bag(_)) && worth > 0 && !stack.bound;
            let sell = (self.shop.as_ref().is_some_and(|s| !s.closet) && sellable)
                .then(|| data::text("tip_sell").replace("%s", &data::number(worth)))
                .map(|line| (line, MSG_BODY));
            (stack, sell)
        };
        if let Some(item) = rules::forge::strong(stack) {
            self.item_tip(pen, Some(hero), item, stack, price_line);
        }
    }

    /// The hero's numbers as it is, and with `stack` put on where a right click sends it; none
    /// for what it wears or can't.
    fn worn_with(
        &self,
        hero: &Hero,
        item: &Item,
        stack: Stack,
    ) -> Option<(rules::hero::Stats, rules::hero::Stats)> {
        let alt = self.sheet == Some(Page::Alternate);
        let mut inv = self.inv;
        inv.alt_on = alt;
        let now = hero.stats(inv.worn_items());
        inv.bag = [None; BAG];
        inv.bag[0] = Some(stack);
        let from = Spot::Bag(0);
        let to = (inv.use_spot(hero.profession, from, alt))
            .filter(|_| !matches!(self.spot_at(self.mouse), Some(Spot::Worn(_) | Spot::Alt(_))))?;
        let level = hero.level.max(item.level);
        inv.swap(hero.profession, level, hero.body, from, to)
            .then(|| (now, hero.stats(inv.worn_items())))
    }

    /// What `hero` is told of an item, or anyone.
    fn item_tip(
        &self,
        pen: &mut Pen,
        hero: Option<&Hero>,
        item: &Item,
        stack: Stack,
        price_line: Option<(String, [f32; 4])>,
    ) -> (Vec2, Vec2) {
        // StrRes.ini's labels, in `[DlgItemTip]`'s order.
        let title_color = quality(item.id).map_or(WHITE, |(_, color, _)| color);
        let worn = hero.and_then(|hero| self.worn_with(hero, item, stack));
        type Stat = fn(&Item) -> f32;
        type Total = fn(&rules::hero::Stats) -> u32;
        let gain = |total: Total| {
            worn.as_ref().map_or(0, |(now, then)| {
                i64::from(total(then)) - i64::from(total(now))
            })
        };
        let meets = |met: bool| if met { WHITE } else { RED };
        let says = |key: &str, shown: &str| data::text(key).replace("%s", shown);
        const CYAN: [f32; 4] = [0.45, 0.85, 1.0, 1.0];
        let mut lines = vec![(stack_name(stack), title_color, 0)];
        if stack.bound {
            lines.push((data::text("tip_bound").into(), WHITE, 0));
        }
        if !item.kind.is_empty() {
            lines.push((item.kind.to_string(), WHITE, 0));
        }
        if let Some(lease) = stack.lease {
            let (key, color) = match lease {
                looks::Lease::Days(_) => ("tip_lease", kit::BRASS),
                looks::Lease::Until(_) => ("tip_lease_runs", RED),
            };
            lines.push((says(key, &mall::lease_left(lease)), color, 0));
        }
        if item.profession != 0 {
            let name = self.profession_name(Profession(item.profession));
            let color = meets(hero.is_none_or(|h| h.profession.meets(item.profession)));
            lines.push((says("tip_class", name), color, 0));
        }
        if item.level > 0 {
            let line = says("tip_level", &item.level.to_string());
            let color = meets(hero.is_none_or(|h| h.level >= item.level));
            lines.push((line, color, 0));
        }
        if let Some(sex) = item.sex {
            let key = match sex {
                data::Sex::Female => "sex_female",
                data::Sex::Male => "sex_male",
            };
            let color = meets(hero.is_none_or(|h| rules::gear::cut_for(item.id, h.body)));
            lines.push((says("tip_sex", data::text(key)), color, 0));
        }
        if item.max_attack > 0.0 {
            let (least, most) = (item.min_attack, item.max_attack);
            let range = format!("{}-{}", data::tenths(least), data::tenths(most));
            let gain = gain(|s| s.min_attack.midpoint(s.max_attack));
            lines.push((says("tip_attack", &range), WHITE, gain));
        }
        let stats: [(&str, Stat, Total); 6] = [
            ("tip_defense", |i| i.defense, |s| s.defense),
            ("tip_magic_attack", |i| i.magic_attack, |s| s.magic_attack),
            (
                "tip_magic_defense",
                |i| i.magic_defense,
                |s| s.magic_defense,
            ),
            ("tip_dodge", |i| i.dodge, |s| s.dodge / 10),
            ("tip_hp", |i| i.hp as f32, |s| s.max_hp),
            ("tip_mp", |i| i.mp as f32, |s| s.max_mp),
        ];
        for (key, stat, total) in stats {
            let (value, gain) = (stat(item), gain(total));
            if value > 0.0 || gain != 0 {
                lines.push((says(key, &data::tenths(value)), WHITE, gain));
            }
        }
        if item.speed > 0 {
            lines.push((says("tip_swing", &data::percent(item.speed)), CYAN, 0));
        }
        if let Some(edge) = item.edge {
            lines.push((rules::edge::says(edge), CYAN, 0));
        }
        let mut horse = |key, shown: String| lines.push((says(key, &shown), CYAN, 0));
        let id = item.id;
        if rules::gear::is_steed(id) {
            horse(
                "tip_speed",
                rules::gear::steed_speed_percent(id).to_string(),
            );
            horse("tip_vigor", rules::gear::steed_max_vigor(id).to_string());
            let lineage = rules::gear::steed_lineage(id);
            let progress = rules::steed::needs(lineage).map_or(String::new(), |needed| {
                let [have, needed] = [stack.progress, needed].map(data::number);
                format!(" ({have} / {needed})")
            });
            horse("tip_lineage", format!("{lineage}{progress}"));
        }
        if rules::gear::is_crop(id) {
            let bonus = rules::gear::crop_lineage_bonus(id);
            if bonus > 0 {
                horse("tip_speed", bonus.to_string());
            }
            horse(
                "tip_vigor",
                format!("+{}", rules::gear::crop_extra_vigor(id)),
            );
        }
        if let Some((_, needed)) = rules::forge::next_grade(id).filter(|_| stack.progress > 0) {
            let balls = format!("{} / {needed}", stack.progress);
            lines.push((says("tip_balls", &balls), WHITE, 0));
        }
        if stack.points > 0
            && let Some(needed) = rules::steed::needs(stack.plus)
        {
            let [have, needed] = [stack.points, needed].map(data::number);
            lines.push((says("tip_points", &format!("{have} / {needed}")), WHITE, 0));
        }
        if stack.bless > 0 {
            let cut = data::percent(stack.bless);
            lines.push((says("tip_bless", &cut), BLESS_TIP, 0));
        }
        lines.extend(price_line.map(|(price, color)| (price, color, 0)));
        if !item.description.is_empty() {
            lines.push((item.description.to_string(), WHITE, 0));
        }
        self.tip(pen, id, &lines)
    }

    /// `CDlgItemTip`, window 447: the icon at (10, 10), 14 px text from (75, 2) wrapped at 165;
    /// as wide as the text plus 75, as tall as it plus 2 but at least 74; half-black in a white
    /// frame (`CDlgItemTip::Show`), 42 px under the mouse (`BackGroundSelfAdaption`).
    fn tip(&self, pen: &mut Pen, id: u32, lines: &[(String, [f32; 4], i64)]) -> (Vec2, Vec2) {
        let change = |gain: i64| match gain {
            0 => String::new(),
            _ => format!("  {gain:+}"),
        };
        let mut rows = Vec::new();
        let mut text_w = 0.0f32;
        for (line, color, gain) in lines {
            let wrapped = self.font.wrap(line, TIP_WRAP, TIP_PX);
            for line in wrapped.iter() {
                let whole = format!("{line}{}", change(*gain));
                text_w = text_w.max(self.font.width(&whole, TIP_PX));
                rows.push((line.clone(), *color, *gain));
            }
        }
        let height = (rows.len() as f32 * TIP_LINE + 8.0).max(84.0);
        let size = Vec2::new((92.0 + text_w).ceil(), height);
        let mut at = self.mouse + Vec2::new(0.0, 42.0);
        if at.x + size.x + 12.0 >= self.screen.x {
            at.x = (self.screen.x - size.x - 12.0).max(1.0);
        }
        if at.y + size.y >= self.screen.y {
            at.y = (self.mouse.y - size.y - 12.0).max(0.0);
        }
        pen.fill(at, size, TIP_GROUND);
        pen.outline(at, size, WHITE);
        self.icon_at(pen, id, at + 10.0, Vec2::splat(64.0), 64.0);
        for (row, (line, color, gain)) in rows.iter().enumerate() {
            let p = at + Vec2::new(82.0, 4.0 + row as f32 * TIP_LINE);
            pen.text(&self.font, line, p, TIP_PX, *color);
            if *gain != 0 {
                let p = p + Vec2::X * self.font.width(line, TIP_PX);
                let color = if *gain > 0 { BETTER } else { WORSE };
                pen.text(&self.font, &change(*gain), p, TIP_PX, color);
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
        (self.inv.bag[i].is_some() && !self.reserved(i)).then_some((i, shop.npc))
    }

    pub fn over_sold(&self) -> bool {
        self.losing.is_none() && self.sold().is_some()
    }

    pub fn over_button(&self) -> bool {
        self.control_at(self.mouse).is_some_and(|control| control.3)
    }

    fn control_at(&self, p: Vec2) -> Option<&(String, Vec2, Vec2, bool)> {
        // While drawing, what another window covers is not under the mouse.
        if self.drawing.is_some() && self.under.is_some() && self.drawing != self.under {
            return None;
        }
        self.control_index(p).map(|i| &self.hot[i])
    }

    /// Makes a place take the mouse, by a control's name; a `button` lights up under it.
    fn touch(&mut self, key: impl Into<String>, at: Vec2, size: Vec2, button: bool) {
        self.hot.push((key.into(), at, size, button));
    }

    /// Whether the mouse is on a control just drawn there.
    fn over(&self, at: Vec2, size: Vec2) -> bool {
        let covered = self.under.is_some() && self.drawing != self.under;
        !covered && !self.aims && kit::inside(self.mouse, at, size)
    }

    fn control_index(&self, p: Vec2) -> Option<usize> {
        if self.aims {
            return None;
        }
        self.hot_at(p)
    }

    fn hot_at(&self, p: Vec2) -> Option<usize> {
        let over = |(_, at, size, _): &(String, Vec2, Vec2, bool)| kit::inside(p, *at, *size);
        self.hot.iter().rposition(over)
    }

    /// The place under `p`: in the bag, the item over the cell, or the empty cell.
    fn spot_at(&self, p: Vec2) -> Option<Spot> {
        let key = self.hit(p)?;
        if let Some(cell) = index(key, "bag ") {
            return Some(Spot::Bag(self.inv.at_cell(cell).unwrap_or(cell)));
        }
        self.doll_spot(index(key, "gear ")?)
    }

    /// The place slot `i` of `DOLL` shows, by the page open.
    fn doll_spot(&self, i: usize) -> Option<Spot> {
        let gear = DOLL.get(i)?.0;
        let alt = self.sheet == Some(Page::Alternate);
        Some(if alt {
            Spot::Alt(gear)
        } else {
            Spot::Worn(gear)
        })
    }

    /// Where the item dragged from `from` would go if let go now.
    fn drop_spot(&self, from: Spot) -> Option<Spot> {
        if self.hit(self.mouse).is_some_and(|k| k.starts_with("bag ")) {
            let stack = self.inv.get(from)?;
            return Some(Spot::Bag(self.drop_cell(stack.id)));
        }
        self.doll_spot(self.gear_slot_index_at(self.mouse)?)
    }

    pub(crate) fn bag_cell_under_cursor(&self) -> Option<usize> {
        index(self.hit(self.mouse)?, "bag ")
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
        if let Some(window) = key.strip_prefix("0-")
            && let Some(group) = self.group(window)
        {
            self.down = Some(key);
            let offset = self.offset(group);
            self.moving = Some((group, self.mouse - offset));
            self.settle = None;
            (self.row_target, self.gliding) = (offset, false);
            return Hit::Handled;
        }
        let keeps = ["145-", "174-", "whisper ", "141-", "268-", "456-"];
        if !keeps.iter().any(|k| key.starts_with(k))
            && !matches!(
                key.as_str(),
                "0-145" | "0-141" | "0-456" | "130-1011" | "bank-rename"
            )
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
        let field = match key.as_str() {
            "137-1570" => Some(ChatFocus::TradeSilver),
            "173-1093" => Some(ChatFocus::NpcInput),
            "145-1542" | "0-145" => Some(ChatFocus::Message),
            _ => None,
        };
        if let Some(field) = field {
            self.chat_focus = field;
            return Hit::Handled;
        }
        if let Some(slot) = self.offer_under_mouse() {
            self.drag = Some(Spot::Bag(slot));
            return Hit::Handled;
        }
        if let Some(point) = self.minimap_point() {
            return Hit::Walk(point, Travel::Run);
        }
        if key == "minimap-frame" {
            return Hit::Handled;
        }
        if let Some(spot) = self.spot_at(self.mouse) {
            if self.sold().is_some() {
                if self.losing.is_none() {
                    self.down = Some(key);
                }
                return Hit::Handled;
            }
            if self.inv.get(spot).is_some() {
                if self.spot_reserved(spot) {
                    self.refuse("item_reserved");
                    return Hit::Handled;
                }
                self.drag = Some(spot);
            }
            return Hit::Handled;
        }
        self.asked = self.asking();
        self.down = Some(key.clone());
        if self.bar_press(&key) {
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
        let moving = self.moving.take_if(|_| !self.together);
        self.pm.moving = None;
        if let Some((group, _)) = moving
            && !ROWS.contains(&group)
        {
            self.place(&[group]);
            return Hit::Handled;
        }
        if let Some(key) = down.as_deref()
            && ["booth-", "bank-", "face-"]
                .iter()
                .any(|k| key.starts_with(k))
        {
            if self.hit(self.mouse) == Some(key) {
                self.window_click(key);
            }
            return Hit::Handled;
        }
        if let Some(key) = down.as_deref().filter(|k| k.starts_with("tree-")) {
            return self.tree_release(key);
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
        if let Some(hit) = self.bar_release(down.as_deref()) {
            return hit;
        }
        if let Some(k) = down.as_deref().and_then(|d| index(d, "quick "))
            && self.hit(self.mouse) == down.as_deref()
        {
            self.chooser = (self.chooser != Some(k)).then_some(k);
            (self.bar.chooser, self.pk_open) = (None, false);
            return Hit::Click;
        }
        if let Some(cell) = down.as_deref().and_then(|d| index(d, "bag ")) {
            if let Some((i, npc)) = self.sold().filter(|s| self.inv.at_cell(cell) == Some(s.0)) {
                self.sell(i, npc);
            }
            return Hit::Click;
        }
        // A button acts when let go on it, so sliding off takes the press back.
        if let Some(key) = down.as_deref()
            && key != "357-1198"
            && self.hit(self.mouse) == Some(key)
        {
            // Another question may have come up under the button.
            if key.starts_with("456-") && self.asked != self.asking() {
                return Hit::Handled;
            }
            return self.activate(key);
        }
        if self.booth_drop() || self.bank_drop() {
            return Hit::Handled;
        }
        let Some(from) = self.drag.take() else {
            return Hit::Handled;
        };
        if let Spot::Bag(i) = from
            && self.offered(i)
        {
            if self.hit(self.mouse) != Some("137-1141") {
                self.trade_acts.push(TradeAct::Take(i));
            }
            return Hit::Handled;
        }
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
        if let Spot::Bag(i) = from
            && self.over_breed()
        {
            self.breed_put(i);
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
            let slot = self.gear_slot_index_at(self.mouse);
            let target_cell = slot
                .zip(self.inv.get(from))
                .and_then(|(i, stack)| self.gear_drop_cell(i, stack.id));
            let moved = from != to;
            if moved && !self.swap(hero, from, to) {
                if let Some(line) = self.hands_refusal(hero, from, to) {
                    self.refuse(line);
                }
                return Hit::Handled;
            }
            if let Some(cell) = target_cell {
                let pos = [cell.0 as u8, cell.1 as u8];
                self.set_gear_cell(to, cell);
                self.item_acts.push(ItemAct::PlaceGear { spot: to, pos });
            }
            let in_bag = matches!((from, to), (Spot::Bag(_), Spot::Bag(_)));
            return if moved && !in_bag {
                Hit::Gear
            } else {
                Hit::Handled
            };
        }
        match from {
            // The bag may have closed under what was held.
            Spot::Bag(i) if self.bag && !self.over_ui() => match self.ask_losing(i, None) {
                true => Hit::DropAsked,
                false => Hit::Drop(i),
            },
            _ => Hit::Handled,
        }
    }

    fn sell(&mut self, slot: usize, npc: u32) {
        if self.shop.as_ref().is_some_and(|s| s.closet) {
            if self.inv.bag[slot].is_some_and(|s| rules::gear::is_look(s.id)) {
                self.keep_look(slot);
            }
            return;
        }
        if self.losing.is_some() {
            return;
        }
        if self.inv.bag[slot].is_some_and(|s| s.bound) {
            self.refuse("bound_sell");
            return;
        }
        let price = self.inv.bag[slot].map_or(0, rules::gear::sale);
        if price == 0 {
            return self.refuse("no_sale");
        }
        if self.silver.checked_add(price).is_none() {
            return self.refuse("silver_full");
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
        let rare = |item: &data::Item| ["rare", "quest"].contains(&item.kind_key.as_str());
        let precious = stack.bound
            || stack.bless > 0
            || quality(stack.id).is_some_and(|_| stack.id % 10 >= 8)
            || data::get().item(stack.id).is_some_and(rare);
        if precious {
            self.losing = Some((slot, stack, shop));
        }
        precious
    }

    /// A right press on a row's grip takes both rows as they stand.
    pub fn press_rows(&mut self) -> bool {
        let grip = self.hit(self.mouse).and_then(|k| k.strip_prefix("0-"));
        let Some(group) = ROWS.into_iter().find(|g| grip == Some(*g)) else {
            return false;
        };
        self.moving = Some((group, self.mouse - self.offset(group)));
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
        if let Some(b) = &mut self.booth {
            b.drag = None;
        }
        self.bar.held = None;
    }

    pub(crate) fn blur_chat(&mut self) {
        self.chat_focus = ChatFocus::None;
    }

    pub(crate) fn drink_potion(&mut self, slot: usize) -> bool {
        if self.reserved(slot) {
            self.refuse("item_reserved");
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
        let Some(idx) = index::<usize>(key, "shop ") else {
            return false;
        };
        let Some(shop) = &mut self.shop else {
            return false;
        };
        // What is bought next must not be sold by the click that takes it.
        shop.selling = false;
        let (npc, item) = (shop.npc, shop.items.get(idx).copied());
        if shop.mall {
            if let Some(item) = item {
                self.mall_choose(item);
            }
            return true;
        }
        match item {
            // Days of silver or weeks of honor: not by a slip of the hand.
            Some(item) if rules::gear::is_look(item) && self.affords(item) => {
                self.buying = Some((item, npc, false));
            }
            _ => (self.shop_acts).extend(item.map(|item| ShopAct::Buy { npc, item })),
        }
        item.is_some()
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
        if rules::gear::is_look(id) {
            self.keep_look(slot);
            return Some(Hit::Click);
        }
        if rules::hero::Look::dye_color(id).is_some() {
            self.dyeing = self.inv.bag[slot].map(|stack| (slot, stack));
            return Some(Hit::Click);
        }
        let item = data::get().item(id)?;
        if item.teleport.is_none() && item.firework.is_empty() {
            return None;
        }
        self.item_acts.push(ItemAct::Use(Spot::Bag(slot)));
        Some(Hit::Click)
    }

    /// Goes to the other set of gear (`CDlgSubWeapon::OnBtnChgEquipMode`).
    fn swap_sets(&mut self) -> Hit {
        if self.inv.away != [false; 2] {
            self.refuse("dagger_away");
            return Hit::Handled;
        }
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
        if let Some(slot) = self.offer_under_mouse() {
            self.trade_acts.push(TradeAct::Take(slot));
            return Hit::Click;
        }
        if let Some(key) = self.hit(self.mouse).map(str::to_owned) {
            if self.try_buy_shop(&key) {
                return Hit::Click;
            }
            if let Some(k) = index(&key, "bar ") {
                return self.use_bar(k);
            }
        }
        let Some(spot) = self.spot_at(self.mouse) else {
            let over = self.over_ui();
            return if over { Hit::Handled } else { Hit::Missed };
        };
        if self.spot_reserved(spot) {
            self.refuse("item_reserved");
            return Hit::Handled;
        }
        let Some(Stack { id, .. }) = self.inv.get(spot) else {
            return Hit::Handled;
        };
        if let Spot::Bag(slot) = spot {
            if self.bless.is_some() && bless::goes_in(id) {
                self.bless_put(slot);
                return Hit::Click;
            }
            if self.breed_takes(id) {
                self.breed_put(slot);
                return Hit::Click;
            }
            if let Some(hit) = self.use_bagged(slot, id) {
                return hit;
            }
        }
        let alt = self.sheet == Some(Page::Alternate);
        let to = self.inv.use_spot(hero.profession, spot, alt);
        match to {
            Some(to) if self.swap(hero, spot, to) => Hit::Gear,
            _ => {
                self.sounds.push("sound/error.wav");
                let hands = to.and_then(|to| self.hands_refusal(hero, spot, to));
                let line = hands.unwrap_or_else(|| match (spot, to) {
                    (Spot::Bag(_), Some(_)) => net::Line::new("cannot_wear"),
                    (Spot::Bag(_), None) => net::Line::new("cannot_use"),
                    _ => self.bag_full_line(id),
                });
                self.refuse(line);
                Hit::Handled
            }
        }
    }

    /// A click on a control of a window with a file of its own; false if it is none's.
    fn window_click(&mut self, key: &str) -> bool {
        match key.split('-').next() {
            Some("noble") => self.noble_click(key),
            Some("gift") => self.gift_click(key),
            Some("booth") => self.booth_click(key),
            Some("broadcast") => self.broadcast_click(key),
            Some("bank") => self.bank_click(key),
            Some("face") => self.face_click(key),
            Some("country") => self.flag_click(key),
            Some("426") => self.bless_click(key),
            Some("breed") => self.breed_click(key),
            _ => return self.arena_click(key),
        }
        true
    }

    /// What clicking a control does; scripts call it by the control's GUI.ini name.
    pub fn activate(&mut self, key: &str) -> Hit {
        if self.window_click(key) {
            return Hit::Click;
        }
        if key.starts_with("path-") {
            return self.path_click(key);
        }
        if let Some(hit) = self.pm_activate(key) {
            return hit;
        }
        if let (Some(k), Some(id)) = (self.chooser, index(key, "choose ")) {
            (self.quick[k], self.choice[k]) = (Some(id), Some(id));
            self.chooser = None;
            self.store_skills();
            return Hit::Click;
        }
        if self.bar_choose(key) {
            return Hit::Click;
        }
        if let Some(id) = index(key, "npc option ") {
            self.close_npc_dialog();
            self.npc_replies.push((id, String::new()));
            return Hit::Click;
        }
        if let Some(shop) = &mut self.shop
            && let Some(idx) = index::<usize>(key, "shop_tab ")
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
        if self.try_buy_shop(key) || self.mall_click(key) || self.subclass_click(key) {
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
            cards::PRAY => return Hit::Spell(crate::skill::BLESS),
            "ride" => return Hit::Ride,
            "152-1104" => self.close_shop(),
            "152-1550" | "152-1551" | "152-1553" if let Some(shop) = &mut self.shop => match key {
                "152-1550" => shop.page = shop.page.saturating_sub(1),
                "152-1551" => shop.page = (shop.page + 1).min(shop.pages.len().max(1) - 1),
                _ => shop.selling = !shop.selling,
            },
            "173-1180" => drop(self.leave_npc()),
            "173-1549" => self.submit_npc_input(),
            "130-1503" => return self.toggle_status(),
            "130-1006" => {
                self.pk_open = !self.pk_open;
                (self.chooser, self.bar.chooser) = (None, None);
            }
            "130-1024" => self.toggle_contacts(),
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
            "137-1145" => self.submit_trade_silver(),
            "137-1139" => {
                if let Some(t) = self.trade.as_ref().filter(|t| !t.agreed && t.settled()) {
                    self.trade_acts.push(TradeAct::Agree(t.revision));
                }
            }
            "137-1571" | "137-1138" => drop(self.leave_trade()),
            "130-1011" | "141-1642" => {
                self.team_open = key == "130-1011" && !self.team_open;
                if !self.team_open {
                    self.picking_team = None;
                    self.team_settings = false;
                }
            }
            "141-1640" | "141-1641" => {
                let invite = key == "141-1640";
                match (self.team.is_empty(), self.team_is_leader(), invite) {
                    (true, _, true) => self.team_acts.push(net::TeamAction::Create),
                    (true, _, false) | (_, true, true) => {
                        self.picking_team = (self.picking_team != Some(invite)).then_some(invite);
                        self.gifts.picking = None;
                    }
                    (_, true, false) => self.team_acts.push(net::TeamAction::Dismiss),
                    (_, false, true) => self.team_acts.push(net::TeamAction::Leave),
                    _ => {}
                }
            }
            "141-1643" | "141-1644" | "141-1645" | "141-1646" | "141-1647" => {
                let index = usize::from(key.as_bytes()[7] - b'3');
                self.team_selected = self.team.get(index).map(|member| member.id);
            }
            "141-1648" if !self.team.is_empty() => self.team_settings = !self.team_settings,
            "268-1650" | "268-1651" | "268-1652" if self.team_settings && self.team_is_leader() => {
                let rule = match key {
                    "268-1650" => net::TeamRule::Recruiting,
                    "268-1651" => net::TeamRule::Silver,
                    _ => net::TeamRule::Items,
                };
                self.team_acts.push(net::TeamAction::Toggle(rule));
            }
            "141-1649" if self.team_is_leader() => {
                let kick = self.team_selected.map(net::TeamAction::Kick);
                self.team_acts.extend(kick);
            }
            "456-1665" | "456-1664" => {
                let yes = key == "456-1665";
                if let Some((slot, stack, shop)) = self.losing.take() {
                    match shop {
                        _ if !yes || self.inv.bag[slot] != Some(stack) => {}
                        Some(npc) => {
                            self.shop_acts.push(ShopAct::Sell { npc, slot });
                            self.sounds.push("sound/Sell.wav");
                        }
                        None => return Hit::DropConfirmed(slot),
                    }
                } else if let Some((slot, stack)) = self.dyeing.take() {
                    let from = Spot::Bag(slot);
                    if yes && self.inv.bag[slot] == Some(stack) {
                        self.item_acts.push(ItemAct::Use(from));
                    }
                } else if let Some((item, npc, lent)) = self.buying.take() {
                    let mall = self.shop.as_ref().is_some_and(|s| s.mall);
                    self.shop_acts.extend(yes.then_some(match mall {
                        true => ShopAct::Look { item, lent },
                        false => ShopAct::Buy { npc, item },
                    }));
                } else if !self.marry_requests.is_empty() {
                    let (id, _) = self.marry_requests.remove(0);
                    self.marry_acts.push((id, yes));
                } else if !self.trade_requests.is_empty() {
                    let (id, _) = self.trade_requests.remove(0);
                    self.trade_acts.push(TradeAct::Reply(id, yes));
                } else if !self.team_requests.is_empty() {
                    let id = self.team_requests.remove(0).id;
                    self.team_acts.push(match yes {
                        true => net::TeamAction::Accept(id),
                        false => net::TeamAction::Decline(id),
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
                let top = self.chat_slider_at().map_or(0.0, |a| a.y);
                self.slider_grab = self.mouse.y - top;
                return Hit::Handled;
            }
            "145-1096" => {
                let closed = self.action_panel.is_none();
                self.action_panel = closed.then_some(ActionPanel::Emoticons);
            }
            "367-2475" => self.action_panel = Some(ActionPanel::Actions),
            "367-2718" => self.action_panel = Some(ActionPanel::Dances),
            other
                if let Some(n) = index::<usize>(other, "421-")
                    .and_then(|n| n.checked_sub(DANCE_KEY))
                    .and_then(|i| self.subclasses.dances().nth(i))
                    .map(|d| d.action) =>
            {
                return Hit::Gesture(n);
            }
            "367-2476" => self.action_panel = Some(ActionPanel::Emoticons),
            "wardrobe" => self.toggle_wardrobe(),
            "131-1504" => self.sheet = Some(Page::Role),
            "131-3009" => self.toggle_subclass(),
            "130-1009" => self.quest = !self.quest,
            "quest-close" => self.quest = false,
            "quest-arena" => {
                self.quest = false;
                self.arena.show(net::ArenaMode::Solo);
            }
            "quest-hunt" | "quest-tower" | "quest-thieves" => {
                return self.day_goal(key).map_or(Hit::Handled, Hit::Travel);
            }
            "quest-go" => return self.quest_goal().map_or(Hit::Handled, Hit::Travel),
            "131-1506" | "131-1030" => {
                let alt = key == "131-1030";
                self.sheet = Some(if alt {
                    Page::Alternate
                } else {
                    Page::Equipment
                });
                self.attributes_open = true;
            }
            "428-1681" => return self.swap_sets(),
            "131-1028" => return self.toggle_tree(),
            k if k.starts_with("tree-") => return self.tree_click(k),
            "131-1027" => self.sheet = None,
            "451-1180" => self.attributes_open = false,
            "bag-tidy" => {
                let tidied = !self.bag_in_use() && self.inv.tidy();
                self.item_acts.extend(tidied.then_some(ItemAct::Tidy));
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
                    let to = self.chat_input.text.strip_prefix('@');
                    if *ch != Channel::Whisper {
                        self.chat_channel = *ch;
                        if let Some(line) = to {
                            let rest = line.split_once(' ').map_or("", |(_, rest)| rest);
                            let rest = rest.to_owned();
                            self.chat_input.set(&rest);
                        }
                    } else if to.is_none() {
                        self.chat_input.home();
                        self.chat_input.insert("@");
                    }
                    self.chat_menu = false;
                    self.chat_focus = ChatFocus::Message;
                }
            }
        }
        Hit::Click
    }
}
