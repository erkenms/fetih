#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

mod air;
mod banners;
#[cfg(target_arch = "wasm32")]
pub mod browser;
mod chasm;
mod create;
mod daggers;
mod editor;
mod effect;
mod fault;
mod gfx;
mod gm;
mod hero;
mod keg;
mod kit;
mod login;
mod monster;
mod notice;
mod online;
mod pad;
mod panel;
mod reach;
mod role;
mod select;
mod settings;
mod skill;
mod snare;
mod sound;
mod speaker;
mod task;
mod text;
mod trip;
mod ui;
mod window;
pub use gfx::Gfx;
pub use ui::profile;
mod world;
mod zoomnum;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

use anyhow::{Context, Result, bail};
use data::{keep_lang, saved_lang, support_dir};
use glam::{IVec2, Mat4, Vec2, Vec3};
use rules::gear::{is_arrow, is_bow};
use tq::{Vfs, cursor::CursorArt};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};
#[cfg(not(target_arch = "wasm32"))]
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

use effect::{ArrowArt, EffectDb};
use gfx::{Camera, Frame};
use hero::{Hero, Travel};
use monster::{Kind, Monster, Poison, Rng};
use net::Displacement;
use notice::{Seen, Who};
use role::{Look, Model, Pose, RoleDb};
use settings::{Action, Binding, Button};
use sound::Sound;
use task::Task;
use ui::{Gear, Hit, PeerEquipView, Stack, Ui};
use wgpu::CurrentSurfaceTexture;
use window::{Event, Pane, typed};
use world::World;
use zoomnum::{KillCount, ZoomNum};

#[derive(Clone, Default)]
struct Args {
    pack: PathBuf,
    shot: Option<PathBuf>,
    frames: Option<PathBuf>,
    /// Adds every texture the shot loaded to this file, a path a line (`pack` bakes the
    /// interface's, `crates/pack/ui.txt`).
    textures: Option<PathBuf>,
    size: (u32, u32),
    script: String,
    zoom: Option<f32>,
    /// A new hero's class; with none, a window shows the hero creation screens.
    profession: Option<String>,
    /// The server played on (`host` or `host:port`).
    server: String,
    name: String,
    /// The website, and the account `--email` and `--password` open with no login screen.
    web: String,
    email: String,
    password: String,
    /// The language played in, over the one kept.
    lang: Option<data::Lang>,
}

fn args() -> Result<Args> {
    let mut a = Args {
        pack: tq::pack_dir(),
        size: (1280, 800),
        server: "127.0.0.1".into(),
        web: "http://127.0.0.1:8080".into(),
        email: std::env::var("FETIH_EMAIL").unwrap_or_default(),
        password: std::env::var("FETIH_PASSWORD").unwrap_or_default(),
        ..Args::default()
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--pack" => a.pack = value()?.into(),
            "--shot" => a.shot = Some(value()?.into()),
            "--frames" => a.frames = Some(value()?.into()),
            "--textures" => a.textures = Some(value()?.into()),
            "--size" => {
                let p = pair(&value()?.replace('x', ","))?;
                a.size = (p.x as u32, p.y as u32);
            }
            "--script" => a.script = value()?,
            "--zoom" => a.zoom = Some(value()?.parse()?),
            "--class" => a.profession = Some(value()?),
            "--server" => a.server = value()?,
            "--name" => a.name = value()?,
            "--web" => a.web = value()?,
            "--email" => a.email = value()?,
            "--password" => a.password = value()?,
            "--lang" => {
                let code = value()?;
                let lang = data::Lang::by_code(&code);
                a.lang = Some(lang.with_context(|| format!("no language {code}"))?);
            }
            other => bail!(
                "unknown flag {other}\nflags: --pack DIR --server HOST[:PORT] --web URL --email EMAIL (or FETIH_EMAIL) --password PW (or FETIH_PASSWORD) --lang en|tr --name NAME --class NAME --shot OUT.png --frames DIR --size WxH --zoom Z --script \"map KEY,X,Y; talk NPC; npc OPT; foe NAME; trader NAME; gift NAME; invite NAME; join NAME; offer SLOT; silver AMOUNT; drop SLOT; give ITEM,AMOUNT,BLESS; pickup X,Y; raise NAME; walk X,Y; run X,Y; jump X,Y; charge X,Y; far-charge X,Y; leap X,Y; turn X,Y; hunt; fight MS[ KEYS]; preset CLASS,0|1|2; slot K,SPELL; hp|mp|exp|xp|level N; say TEXT; type TEXT; wait MS; key o|i|s|m|shift-m|space|a|g|q|w|e|r|d|f|v|1..6|f12|cmd-z|cmd-shift-z|cmd-d|tab|...; hold KEY; press CONTROL; mouse X,Y; pointer X,Y; aim [NAME]; devtext TEXT; scroll LINES; click; rclick; rdown; rup; down; up; esc\""
            ),
        }
    }
    if a.profession.is_some() && a.name.trim().is_empty() {
        bail!("--class requires --name");
    }
    Ok(a)
}

fn pair(s: &str) -> Result<IVec2> {
    let (x, y) = s.split_once(',').context("expected X,Y")?;
    Ok(IVec2::new(x.trim().parse()?, y.trim().parse()?))
}

/// So many of an item, neither blessed nor bound.
fn stack(id: u32, amount: u32) -> Stack {
    Stack::new(id, amount)
}

/// What a skill left on the ground.
/// How a hero throws a rope, and how long a missed one takes to come back.
const ROPE_ACTION: u32 = 401;
const ROPE_BACK_MS: f64 = 260.0;
/// The meshes of a `TraceEffect` point along -X, a role along -Y, in degrees.
const TRACE_TURN: f32 = 90.0;
/// `SpeedRldin.wav`, a pirate's pistol made ready, clicks shut this far in.
const LOADED_MS: f64 = 420.0;

struct Rope {
    by: u32,
    /// The way it was thrown, in cells.
    way: Vec2,
    from: Vec2,
    since: f64,
    /// The monster it holds.
    holds: Option<u32>,
}

struct Placed {
    id: u32,
    by: u32,
    skill: u32,
    /// Where it is, in cells.
    at: Vec2,
    toward: Vec2,
    gear: u32,
    hits: u8,
    since: f64,
    /// A snare's way out of the hand.
    hand: Option<snare::Hand>,
}

impl Placed {
    fn cell(&self) -> IVec2 {
        rules::geo::cell(self.at)
    }

    /// How much of a set snare is seen: one that is not `ours` hides in the ground.
    fn seen(&self, ours: bool, now: f64) -> f32 {
        if ours {
            return 1.0;
        }
        let left = self.since + skill::SNARE_HIDES_MS - now;
        (left / snare::HIDING_MS).clamp(0.0, 1.0) as f32
    }

    /// Where the shields of a wall stand.
    fn shields(&self, world: &World) -> [Vec2; 3] {
        [-1.0, 0.0, 1.0].map(|side| {
            let at = self.at + self.toward.perp() * side * (skill::WALL_HALF - 0.7);
            world.point_at(at)
        })
    }
}

struct Firework {
    effect: &'static str,
    /// Until it is heard.
    sound: Option<&'static str>,
    at: Vec2,
    start: f64,
}

/// How long after one burst of a firework the next goes off.
const BURST_EVERY_MS: f64 = 700.0;

struct GroundItem {
    id: u32,
    type_id: u32,
    plus: u32,
    cell: IVec2,
}

struct Arrow {
    aim: Aim,
    art: ArrowArt,
    from: Vec2,
    origin: Vec2,
    release: f64,
    launched: bool,
    /// A thrown knife, which Kinetic Spark may carry on in Path of Shadow.
    knife: bool,
    /// The dagger it is, drawn as in the hand.
    dagger: Option<u32>,
    /// Action whose hand grip releases this projectile (dual-knife 402 uses the left hand).
    action: u32,
}

struct PendingStrike {
    at: f64,
    target: Target,
    from: Vec2,
    range: i32,
}

use rules::saddle::{ROPE_CELL_MS, ROPE_EVERY_MS, ROPE_HOLDS, ROPE_REACH, ROPE_THROW_MS};
use rules::status::Ult;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Monster(usize),
    Peer(u32),
}

/// The minimap being made.
#[cfg(not(target_arch = "wasm32"))]
type Baking = Receiver<gfx::Levels>;
#[cfg(target_arch = "wasm32")]
type Baking = Receiver<browser::Help>;

/// A role the mouse can point at on the map, by its place in its list this frame.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Unit {
    Hero,
    Peer(usize),
    Npc(usize),
    Monster(usize),
}

impl Target {
    fn point(self, monsters: &[Monster], peers: &[online::Peer]) -> Option<(Vec2, f32)> {
        match self {
            Self::Monster(i) => monsters.get(i).map(|m| (m.pos, m.lift)),
            Self::Peer(id) => peers
                .iter()
                .find(|p| p.id == id)
                .map(|p| (p.hero.pos, p.hero.lift())),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Aim {
    Role(Target),
    /// A point on the ground, in cells.
    Ground(Vec2),
    Hero,
}

impl Aim {
    fn point(
        self,
        world: &World,
        hero: &Hero,
        monsters: &[Monster],
        peers: &[online::Peer],
    ) -> Option<(Vec2, f32)> {
        match self {
            Self::Hero => Some((hero.pos, hero.lift())),
            Self::Ground(at) => Some((
                world.point_at(at),
                world.stacked(at.round().as_ivec2()) as f32,
            )),
            Self::Role(target) => target.point(monsters, peers),
        }
    }

    fn target(self) -> Option<Target> {
        match self {
            Self::Role(target) => Some(target),
            Self::Ground(_) | Self::Hero => None,
        }
    }
}

/// A spell on its way: the caster's motion from `start`, its trace from `start + intone`,
/// what it lands on picked at `land` (`None` is the hero), and struck at `wound`; or an arrow
/// skill's arrows, each striking its target as it lands. The server says what each took.
struct Cast {
    /// Server playback never predicts hits or changes the local hero.
    replay: Option<u32>,
    missed: bool,
    id: u32,
    level: usize,
    aim: Aim,
    from: Vec2,
    lift: f32,
    facing: f32,
    start: f64,
    flight: f64,
    land: f64,
    wound: f64,
    /// How far out its front is, or for thrown blades how long they have flown.
    front: f32,
    targets: Option<Vec<Option<Target>>>,
    /// Whom a line slash strikes, fixed as it's cast as the server fixes them, and how far along.
    line: Vec<(Target, f32)>,
    wounded: bool,
    arrows: Vec<Arrow>,
    /// Whom its `Role3DEffectOfTarget` plays on, from when.
    struck: Vec<(Option<Target>, f64)>,
    /// Set for a bolt, which strikes only the one it flies to.
    bolt: bool,
    /// EagleEye thrusting with a rapier within 2 paces instead of shooting a pistol.
    thrust: bool,
    /// How many more times it lands, a second apart (Dagger Storm, Cannon Barrage, Shuriken Vortex).
    pulses: u32,
    /// When the current pulse began (used to replay Shuriken Vortex's terrain burst each pulse).
    pulse_at: f64,
    /// Optional forced destination cell (Mortal Drag landing cell behind hero, Blade Tempest dash end).
    dest: Option<Vec2>,
    /// Mortal Drag swings its target, or its scythe alone, back from here, off its hero.
    drawn: Option<Vec2>,
}

impl Cast {
    fn ground_age(&self, rank: &skill::Rank, now: f64) -> f64 {
        now - self.start - rank.intone - self.flight
    }

    fn forward_angle(&self) -> f32 {
        // Directional spell meshes point along +X. Roles face along -Y.
        self.facing - 90.0
    }

    /// Turns it `toward` so many radians on the ground.
    fn turn(&mut self, toward: f32) {
        self.facing = 90.0 - toward.to_degrees();
    }

    /// Rotation for a flying `TraceEffect` (`C3DMapEffect` / `C3DTraceEffect`).
    /// The original client sets `dir.fHorizontal + 1.57f` (+90°): trace meshes point along -X.
    fn trace_angle(&self, delta: Vec2) -> f32 {
        let facing = if delta.length_squared() > 1e-4 {
            role::facing(delta)
        } else {
            self.facing
        };
        facing + TRACE_TURN
    }

    /// One that leaves `from`, so high over the ground, and lands at once.
    fn new(id: u32, level: usize, aim: Aim, (from, lift): (Vec2, f32), start: f64) -> Self {
        Self {
            replay: None,
            missed: false,
            id,
            level,
            aim,
            from,
            lift,
            facing: 0.0,
            start,
            flight: 0.0,
            land: start,
            wound: start,
            front: -1.0,
            targets: None,
            wounded: false,
            arrows: Vec::new(),
            struck: Vec::new(),
            bolt: false,
            thrust: false,
            pulses: 1,
            pulse_at: start,
            dest: None,
            drawn: None,
            line: Vec::new(),
        }
    }

    fn has_struck(&self, target: Target) -> bool {
        self.struck.iter().any(|&(t, _)| t == Some(target))
    }

    /// Goes on to its next pulse, `gap` later.
    fn pulse_again(&mut self, gap: f64) {
        self.pulses -= 1;
        self.land += gap;
        self.wound += gap;
    }

    fn strike(&mut self, hits: Vec<Target>, now: f64) {
        self.struck
            .extend(hits.into_iter().map(|target| (Some(target), now)));
    }

    /// It strikes nobody more.
    fn finish(&mut self, now: f64) {
        (self.wounded, self.wound) = (true, now);
    }
}

enum LandingAction {
    Attack,
    Gesture(u32),
}

fn arrow_destination(pos: Vec2, lift: f32) -> Vec2 {
    pos - Vec2::new(0.0, lift + 60.0)
}

impl Arrow {
    fn destination(
        &self,
        world: &World,
        hero: &Hero,
        monsters: &[Monster],
        peers: &[online::Peer],
    ) -> Option<(Vec2, Vec2)> {
        let (pos, lift) = self.aim.point(world, hero, monsters, peers)?;
        let to = if matches!(self.aim, Aim::Ground(_)) {
            pos - Vec2::Y * (lift + 22.0)
        } else {
            arrow_destination(pos, lift)
        };
        Some((pos, to))
    }

    fn flight(&self, to: Vec2, now: f64) -> (Vec2, f32) {
        // S2DBMGetPos flies at 1600 px/s. Give a close throw one full Knifespin cycle.
        let delta = to - self.origin;
        let speed = 1.6;
        let duration = (delta.length() / speed).max(if self.knife { 4.0 * 33.0 } else { 1.0 });
        let progress = ((now - self.release) as f32).max(0.0) / duration;
        (self.origin + delta * progress.min(1.0), progress)
    }
}

/// What's drawn at a place in the scene.
#[derive(Clone, Copy)]
enum Role {
    Hero,
    Monster(usize, usize),
    Peer(usize),
    Npc(usize),
    /// A spawn's figure in the world editor, which monster mesh it is and its cell.
    Figure(usize, IVec2),
}

/// Soft procedural hoof/boot dust puff drawn around mount, dismount, and charge transitions.
struct DustPuff {
    pos: Vec2,
    vel: Vec2,
    start: f64,
    life: f64,
    size0: f32,
    size1: f32,
    alpha: f32,
    ground: f32,
}

const DUST_TEX: &str = "steed dust";
/// How long after the hero gets on or off its steed the server may still say otherwise.
const RIDE_LAG_MS: f64 = 600.0;

/// Uploads a picture `n` texels a side, `paint`ed at each, 0 to 1 across, unless it is there.
fn painted(gfx: &mut Gfx, name: &str, n: u32, paint: impl Fn(Vec2) -> [f32; 4]) {
    if gfx.has(name) {
        return;
    }
    let texel = |i| (Vec2::new((i % n) as f32, (i / n) as f32) + 0.5) / n as f32;
    let picture = tq::tex::Rgba {
        width: n,
        height: n,
        pixels: (0..n * n)
            .flat_map(|i| paint(texel(i)).map(|c| (c * 255.0).round() as u8))
            .collect(),
    };
    gfx.upload(name, &picture);
}

fn ensure_dust_texture(gfx: &mut Gfx) {
    const LOBES: [(f32, f32, f32, f32); 4] = [
        (0.50, 0.50, 0.36, 0.90),
        (0.36, 0.44, 0.24, 0.55),
        (0.64, 0.46, 0.26, 0.50),
        (0.48, 0.62, 0.25, 0.45),
    ];
    painted(gfx, DUST_TEX, 64, |at| {
        let lobe = |(x, y, r, w): (f32, f32, f32, f32)| {
            w * (-at.distance_squared(Vec2::new(x, y)) / (r * r) * 2.2).exp()
        };
        let a = LOBES.map(lobe).into_iter().fold(0.0, f32::max);
        let edge = ((0.5 - at.distance(Vec2::splat(0.5))) / 0.14).clamp(0.0, 1.0);
        let [r, g, b] = [152.0, 128.0, 96.0].map(|c| c / 255.0);
        [r, g, b, a * edge * edge]
    });
}

/// Single sculpted brass ring on the floor showing where a click aims, a drag steers, or a jump lands.
struct ClickMark {
    pos: Vec2,
    ground: f32,
    start: f64,
    /// Where the jump it marks lands, in cells.
    jump: Option<Vec2>,
    landed_at: Option<f64>,
}

/// The board of a booth's number.
const BOOTH_BOARD: &str = "data/interface/Style01/Stall/NumBG.dds";
const CLICK_RING_TEX: &str = "click ring";
/// Radius of the ring center in texture UV space (0..=0.5), leaving margin for its rim and mips.
const CLICK_RING_UV_RADIUS: f32 = 0.40;
/// How early a cooling skill may be asked for.
const EARLY_MS: f64 = 400.0;
const CLICK_WALK_MS: f64 = 520.0;
const CLICK_LAND_MS: f64 = 260.0;
/// Warm Chinese golden brass (#D6A638) in linear RGB for `fs_soft`.
const CLICK_BRASS: [f32; 3] = [0.672, 0.381, 0.040];

/// Which way the vortex has hero `by` face `age` ms after its first throw, in degrees: each
/// throw's way as it throws, a throw each `gap`.
fn vortex_spin(by: u32, age: f64, gap: f64) -> f32 {
    let way = |throw| 90.0 - f64::from(skill::vortex_turn(by, throw).to_degrees());
    let spun = |ms: f64| ms / skill::VORTEX_SPIN_MS * 360.0;
    if age < 0.0 {
        return ((way(0) + spun(age)) % 360.0) as f32;
    }
    let throw = (age / gap) as u32;
    let since = age % gap;
    let off = (way(throw + 1) - way(throw) - spun(gap) + 180.0).rem_euclid(360.0) - 180.0;
    let made_up = ((since - skill::VORTEX_SPIN_MS) / (gap - skill::VORTEX_SPIN_MS)).max(0.0);
    ((way(throw) + spun(since) + off * made_up) % 360.0) as f32
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ensure_click_textures(gfx: &mut Gfx) {
    painted(gfx, CLICK_RING_TEX, 128, |at| {
        let d = (at.distance(Vec2::splat(0.5)) - CLICK_RING_UV_RADIUS).abs();
        let core = smoothstep(0.036, 0.016, d);
        // Deep antique-bronze rim behind the stroke keeps brass legible on bright stone.
        let rim = smoothstep(0.072, 0.030, d) * 0.56;
        let alpha = core + rim * (1.0 - core);
        let lum = if alpha > 0.0 {
            (0.10 + 0.90 * (core / alpha)).powf(1.0 / 2.2)
        } else {
            0.0
        };
        [lum, lum, lum, alpha]
    });
}

/// A picture around `center`, so far each way.
fn quad(center: Vec2, half: Vec2, color: [f32; 4]) -> [gfx::Vertex; 4] {
    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|uv| {
        let at = center + (Vec2::from(uv) * 2.0 - 1.0) * half;
        gfx::Vertex {
            pos: [at.x, at.y, 0.0],
            uv,
            color,
        }
    })
}

fn push_ellipse_quad(verts: &mut Vec<gfx::Vertex>, center: Vec2, rx: f32, a: f32) {
    if a <= 0.01 || rx <= 0.5 {
        return;
    }
    let [r, g, b] = CLICK_BRASS;
    // 2:1 isometric ellipse matching the 64x32 floor diamond.
    let half = Vec2::new(rx, rx * 0.5);
    verts.extend(quad(center, half, [r, g, b, a.min(1.0)]));
}

fn draw_click_marks(
    marks: &[ClickMark],
    drag: Option<(Vec2, f32, bool)>,
    gfx: &mut Gfx,
    f: &mut Frame,
    now: f64,
) {
    ensure_click_textures(gfx);
    let mut rings = Vec::with_capacity((marks.len() + usize::from(drag.is_some())) * 4);
    let ring_scale = 0.5 / CLICK_RING_UV_RADIUS;
    for m in marks {
        let center = m.pos - Vec2::new(0.0, m.ground);
        let age = (now - m.start).max(0.0);
        if m.jump.is_some() {
            if let Some(landed) = m.landed_at {
                let u = ((now - landed) / CLICK_LAND_MS).clamp(0.0, 1.0) as f32;
                let inv = 1.0 - u;
                let r = (26.0 + 10.0 * (1.0 - inv * inv)) * ring_scale;
                push_ellipse_quad(&mut rings, center, r, inv.powf(1.3) * 0.95);
            } else {
                let fade_in = (age as f32 / 60.0).min(1.0);
                let pulse = (age as f32 * 0.008).sin() * 1.4;
                let r = (26.0 + pulse) * ring_scale;
                push_ellipse_quad(&mut rings, center, r, fade_in * 0.98);
            }
        } else {
            let t = (age / CLICK_WALK_MS).clamp(0.0, 1.0) as f32;
            let fade_in = (age as f32 / 50.0).min(1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            let r = (34.0 - 14.0 * ease) * ring_scale;
            push_ellipse_quad(&mut rings, center, r, fade_in * (1.0 - t).powf(1.25));
        }
    }
    if let Some((pos, ground, is_jump)) = drag {
        // Keep a single calm brass ring under the cursor while dragging without spawning a trail.
        let center = pos - Vec2::new(0.0, ground);
        let breath = (now as f32 * 0.008).sin() * 1.3;
        let r = if is_jump { 26.0 } else { 24.0 } + breath;
        push_ellipse_quad(&mut rings, center, r * ring_scale, 0.96);
    }
    f.soft(CLICK_RING_TEX, gfx::Soft::Over, &rings);
}

#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Normal,
    Attack,
    Pickup,
    Button,
    View,
    /// Picking whom to trade with, team up with, or give a flower or another present.
    Trade,
    Invite,
    Flower,
    Kiss,
    /// Over what the shop would buy.
    Sell,
    /// Picking a spell's target: over none it takes, and over one.
    Sight,
    Locked,
}

const POINTERS: usize = Pointer::Locked as usize + 1;

fn cursor_art(vfs: &Vfs) -> [Option<CursorArt>; POINTERS] {
    // Cursor.ini maps the button (12) and view-equipment (20) commands.
    let ini = vfs.read("ini/Cursor.ini").unwrap_or_default();
    let ini_text = String::from_utf8_lossy(&ini);
    let find_cmd = |wanted: &str| {
        ini_text.lines().find_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let (path, mut commands) = (fields.next()?, fields.next()?.split('-'));
            commands.any(|cmd| cmd == wanted).then_some(path.to_owned())
        })
    };
    let button = find_cmd("12");
    let view = find_cmd("20");
    let art = |path: &str| {
        let art = CursorArt::load(vfs, path);
        art.map_err(|e| fault::tell("art_missing", format!("{path}: {e:#}")))
            .ok()
    };
    // As `Pointer` lists them.
    [
        art("Data/Cursor/Normal.ani"),
        art("Data/Cursor/pk.ani"),
        art("Data/Cursor/pickup.ani"),
        art(button.as_deref().unwrap_or("Data/Cursor/Button.cur")),
        art(view.as_deref().unwrap_or("Data/Cursor/Descyr.cur")),
        art("Data/Cursor/Trade.ani"),
        art("Data/Cursor/Invite.ani"),
        art("Data/Cursor/Flower.ani"),
        art("Data/Cursor/Flykiss.ani"),
        art("Data/Cursor/Sell.ani"),
        Some(reach::sight(false)),
        Some(reach::sight(true)),
    ]
}

/// Says the names of maps and places as the hero comes to them (`CGameMap::ProcessRegion`).
struct RegionTitle {
    regions: &'static [data::TitleRegion],
    entered: bool,
    current: Option<&'static str>,
    /// `(region index + place, or None to clear current)` and start timestamp.
    pending: Option<(Option<(usize, &'static str)>, f64)>,
    /// Last time each region actually played (10 min cooldown, `0x927c1` ms).
    shown_at: Vec<Option<f64>>,
    playing: Option<(&'static str, f64)>,
}

impl RegionTitle {
    const DEBOUNCE_MS: f64 = 3001.0;
    const COOLDOWN_MS: f64 = 600_001.0;

    fn new(map: net::MapId) -> Self {
        let regions = map.get().titles.as_slice();
        Self {
            regions,
            entered: true,
            current: None,
            pending: None,
            shown_at: vec![None; regions.len()],
            playing: None,
        }
    }

    fn set_map(&mut self, map: net::MapId) {
        *self = Self::new(map);
    }

    fn rect_at(&self, cell: IVec2, now: f64) -> Option<(usize, &'static str)> {
        let holds = |r: &data::TitleRegion| {
            r.areas.iter().any(|&[[x, y], [right, bottom]]| {
                (x..=right).contains(&cell.x) && (y..=bottom).contains(&cell.y)
            })
        };
        let due = |i: usize| self.shown_at[i].is_none_or(|t| now - t >= Self::COOLDOWN_MS);
        let mut regions = self.regions.iter().enumerate();
        let (i, region) = regions.find(|&(i, r)| holds(r) && due(i))?;
        Some((i, region.place.as_str()))
    }

    fn play(&mut self, (i, name): (usize, &'static str), now: f64) {
        self.current = Some(name);
        self.playing = Some((name, now));
        self.shown_at[i] = Some(now);
    }

    fn update(&mut self, cell: IVec2, now: f64) {
        let target = self.rect_at(cell, now);
        if self.entered {
            self.entered = false;
            if let Some(title) = target {
                self.play(title, now);
            } else if let Some(r) = self.regions.iter().find(|r| r.areas.is_empty()) {
                let name = r.place.as_str();
                self.current = Some(name);
                self.playing = Some((name, now));
            }
            return;
        }
        let target_name = target.map(|(_, n)| n);
        if target_name == self.current {
            self.pending = None;
            return;
        }
        match self.pending {
            Some((p, start)) if p.map(|(_, n)| n) == target_name => {
                if now - start >= Self::DEBOUNCE_MS {
                    self.pending = None;
                    if let Some(title) = p {
                        self.play(title, now);
                    } else {
                        self.current = None;
                    }
                }
            }
            _ => {
                self.pending = Some((target, now));
            }
        }
    }
}

struct Game {
    cursors: [Option<CursorArt>; POINTERS],
    pointer: (Pointer, f64),
    vfs: Arc<Vfs>,
    db: Arc<RoleDb>,
    effects: EffectDb,
    world: World,
    hero: Hero,
    model: Model,
    /// The hero's triangles as last drawn, in world pixels, for mouse hover.
    hero_hull: role::Hull,
    /// The role under the mouse this frame, outlined.
    hovered: Option<Unit>,
    /// Ctrl (or Cmd) is held: a guard may be attacked.
    ctrl: bool,
    /// Ctrl was held when the hero chose whom to swing at, or its spell's aim: guards are fair
    /// game to them.
    meant_guards: bool,
    spell_guards: bool,
    /// The alternate equipment page's figure, in that set alone.
    alt_model: Model,
    /// The viewed player's figure for `CDlgNpcEquip` (`0-258`).
    peer_model: Option<Model>,
    /// The figures of the looks' shop, by what they wear, while it is open.
    dressed: HashMap<u32, Option<Dressed>>,
    ui: Ui,
    settings: settings::Window,
    held: Option<Button>,
    gm: gm::Gm,
    sound: Sound,
    region_title: RegionTitle,
    /// The king that came to the map, and when.
    king: Option<(&'static str, f64)>,
    tower_no_jump: bool,
    map_icons: tq::map::AniTable,
    ground: Vec<GroundItem>,
    /// Where in the world the names of things on the ground lie, by their ids.
    ground_names: Vec<(u32, Vec2, Vec2)>,
    /// When its last shot leaves the barrel.
    shot_at: f64,
    /// Whether the pistol being loaded was heard to be ready.
    loaded_heard: bool,
    /// The keg the hero is attacking.
    keg_target: Option<u32>,
    ropes: Vec<Rope>,
    pickup: Option<u32>,
    /// What the pick-up key last went for.
    picked: Option<u32>,
    /// Empty booth flag we are walking to: `(npc_id, seat_cell)`.
    pending_booth: Option<(u32, IVec2)>,
    kinds: &'static HashMap<String, Kind>,
    monsters: Vec<Monster>,
    rng: Rng,
    /// The monster the hero is after, and any melee blows on their way.
    target: Option<usize>,
    landing_action: Option<LandingAction>,
    strikes: Vec<PendingStrike>,
    arrows: Vec<Arrow>,
    /// Only seen: what they do, the server says.
    others_arrows: Vec<Arrow>,
    /// Arrows the server took for a volley that stay in the quiver until each is loosed.
    held_arrows: Option<Stack>,
    /// Arrow keys held down, and whether they walked the hero last frame.
    arrow_keys: HashSet<KeyCode>,
    keys_walking: bool,
    /// The spell the hero walks within reach of its aim to cast.
    spell: Option<(u32, Aim)>,
    casts: Vec<Cast>,
    shake: f32,
    shake_blur: f32,
    /// The hair the hero tries on, a style of the barber's or a dye.
    tried_hair: Option<u32>,
    /// What a shop sells to be seen in, as it tries that on.
    tried_look: Option<(Gear, u32)>,
    /// How far the world has paled for the dead hero, and when that was so.
    pale: (f32, f64),
    /// Standalone one-shot hit effects (e.g. `hitstar`, `sou_swo_stb`, `RapidReplace`).
    hit_fx: Vec<(Option<Target>, String, f64)>,
    trip: Option<trip::Trip>,
    /// What a present given or got plays over the screen, from when.
    gift_fx: Vec<(String, f64)>,
    fireworks: Vec<Firework>,
    /// When each spell may be cast again (`CoolDown`).
    cooldowns: HashMap<u32, f64>,
    status: rules::status::Status,
    /// Aimed XP skill clicked on `CDlgXp`, waiting for a world click.
    /// The item bar's spell waiting for a click on whom it goes to.
    armed: Option<u32>,
    /// Whom Fatal Strike flashed to of late, and when.
    fatal_struck: Vec<(Target, f64)>,
    fatal_fade: f64,
    fatal_kills: u32,
    /// Afterimages of a hero in Oblivion.
    ghosts: Vec<(role::Pose, f64)>,
    /// Stills of a role: who, the pose, since, how long, and what it is.
    combo_images: Vec<(u32, role::Pose, f64, f64, Still)>,
    last_ghost: f64,
    /// Shadow Step's smoke, where and since when.
    /// Effects that play once on the ground, where and since when.
    /// Traps that caught a foe, or broke down.
    sprung: Vec<snare::Spent>,
    splinters: Vec<(Vec2, f64, keg::Break)>,
    puffs: Vec<(&'static str, Vec2, f64)>,
    placed: Vec<Placed>,
    marks: Vec<reach::Mark>,
    /// On whom fire taoists' flames burn, how many, and until when at most.
    flames: Vec<(u32, net::Target, u32, f64)>,
    buried: Vec<daggers::Buried>,
    daggers: daggers::Models,
    next_swing: f64,
    next_cast: f64,
    /// Asked back to its shadow while its W held it: it goes as soon as it could run.
    steps_back: bool,
    /// Where its Pounce lands, as the client foresaw.
    /// Where its leaps the server has not told of yet land.
    pounced: Vec<Vec2>,
    /// Which hero stabs whom at the end of its leap, by what skill, and when it leapt.
    stabs: Vec<(u32, Target, u32, f64)>,
    /// The spell waits for the hero's hands alone, and an order to go does not call it off.
    spell_stays: bool,
    hunted: u32,
    kills: KillCount,
    minimap: Option<Baking>,
    /// The map that the nearest exit leads to.
    #[cfg(not(target_arch = "wasm32"))]
    ahead: Option<(net::MapId, Task<Result<World>>)>,
    frame: Frame,
    /// Names, bars and bubbles over the scene, at full size.
    ui_frame: Frame,
    /// The windows, at `ui_scale`.
    hud_frame: Frame,
    /// How near the camera is, on its way to the player's own (`Preferences::zoom`), and when it
    /// last moved.
    zoom: f32,
    zoomed: f64,
    /// How far the camera has turned from the hero to frame its match before it begins, 0 to 1,
    /// and the way from the hero to its foes.
    face_off: (f32, Vec2),
    quit: bool,
    /// Back to the first screen, and why, by its key in `text.toml`.
    back: Option<&'static str>,
    /// The first screen's bars over the game as it starts.
    curtain: Option<select::Curtain>,
    front: Option<air::Front>,
    /// The camera from the hero's platform on the first screen to the hero.
    glide: Option<Glide>,
    online: online::Online,
    /// Numbers over the hero: what it took.
    hero_numbers: Vec<ZoomNum>,
    /// Whose next blow the server says is critical, on whom, and when it said so.
    critical: Option<(u32, net::Target, f64)>,
    /// The hero just got on or off its steed: when to go by what the server says of it again,
    /// and whether it has said otherwise since.
    ride_due: Option<(f64, bool)>,
    /// Hoof and boot dust puffs for mounts and dismounts.
    dust: Vec<DustPuff>,
    /// Golden brass floor circle for clicks, drags, and jump landings.
    click_marks: Vec<ClickMark>,
    pending_jump_mark: bool,
    /// Where an item the player is asked about was let go, and the hero's cell then.
    asked_drop: Option<(Vec2, IVec2)>,
    drag_mark: Option<(Vec2, f32, bool)>,
    pad: pad::Pad,
    press_origin: Option<(Vec2, f64)>,
    drag_active: bool,
    /// A spell whose key is held to aim it (`Preferences::hold_aim`), and that key.
    aiming: Option<(u32, Button)>,
    /// The spell whose reach is drawn, whether aimed, and since when.
    reaching: Option<(u32, bool, f64)>,
    /// The key held to go on attacking the nearest foe.
    attack_key: Option<Button>,
    /// The one the hero attacks, and since when.
    marked: Option<(Target, f64)>,
    /// The other hero the hero is fighting, and its blows on their way.
    foe: Option<u32>,
}

fn hit_fx_ms(name: &str) -> f64 {
    match name {
        // Those a present plays on who gives and gets it.
        _ if name.contains("-flower-") || name.starts_with("sen_") || name.starts_with("obt_") => {
            101.0 * 33.0
        }
        _ if name.starts_with("TakeOn") && name.ends_with("Suit") => 121.0 * 33.0,
        _ => 2500.0,
    }
}
/// The interface is `UI_HEIGHT` units tall on any screen, a unit `height / UI_HEIGHT` pixels in
/// twentieths (so a glyph size recurs), so the HUD takes the same share of every screen
/// whatever its pixels or inches.
/// The player's `percent` makes that share smaller or larger. A screen too narrow for that shrinks
/// it to stay `UI_MIN_WIDTH` units wide: narrower, the bottom rows run into the item bar and the
/// steed button.
const UI_HEIGHT: f32 = 1060.0;
const UI_MIN_WIDTH: f32 = 850.0;
/// The world shows `WORLD_HEIGHT` of its pixels top to bottom at zoom 1, on any screen.
const WORLD_HEIGHT: f32 = 900.0;

/// The camera's way from where the hero stood on its platform to the hero: a brief hold as the
/// bars begin to part, then a smooth pan with the hero as big as it stood there, which eases
/// into the player's own zoom as it ends.
struct Glide {
    /// Where the hero stood on the first screen's stage.
    feet: Vec2,
    /// When the bars started to part.
    since: Option<f64>,
    /// How far along the pan and the zoom are, eased.
    done: f32,
    zoomed: f32,
}

const GLIDE_HOLD_MS: f64 = 200.0;
const GLIDE_MS: f64 = 1200.0;
/// The zoom starts as the pan slows, so the two are one move.
const GLIDE_ZOOM_AT_MS: f64 = 950.0;
const GLIDE_ZOOM_MS: f64 = 1300.0;

fn ui_scale((width, height): (u32, u32), percent: u8) -> f32 {
    let tall = (height as f32 / UI_HEIGHT * f32::from(percent) / 5.0).round();
    let wide = (width as f32 / UI_MIN_WIDTH * 20.0).floor();
    tall.min(wide).max(10.0) / 20.0
}

/// Projects a world point to UI units, snapped to physical pixels rather than logical UI units.
/// Rounding `p * scale` and `camera.origin * scale` separately keeps the offset invariant as the
/// pixel-snapped camera scrolls.
pub(crate) fn world_to_ui(p: Vec2, camera: &Camera, dpi: f32) -> Vec2 {
    ((p * camera.scale).round() - (camera.origin * camera.scale).round()) / dpi
}

#[test]
fn the_hud_fits_any_window_the_game_allows() {
    for dpi in [1, 2] {
        for w in (660..2600).step_by(7) {
            for h in (590..1600).step_by(11) {
                let size = (w * dpi, h * dpi);
                // The windows are drawn for a screen 768 tall.
                for (percent, least) in [(100, 1000.0), (120, 768.0)] {
                    let units = Vec2::new(size.0 as f32, size.1 as f32) / ui_scale(size, percent);
                    assert!(
                        units.x >= UI_MIN_WIDTH && units.y >= least,
                        "{w}×{h} at {dpi}×, {percent}%: {units}"
                    );
                }
            }
        }
    }
}
const MELEE_TARGET_RANGE: i32 = 9;
/// The view's offset `age` ms after a skill with `EarthQuakeTimes` is cast: one soft push up
/// and back down, eased so it never jerks. The original's `EarthQuakeEffect.ini` steps (-10, 5,
/// -5, 2 px every 200 ms, again each 500 ms) read as a bounce, so only its first push and
/// direction are kept. `times` (`skills.toml`'s `shake`, set by ear against the cast sound) say
/// when it starts up, drops from the top and is at rest; others push up quickly and ease back.
fn quake(age: f64, times: Option<[f64; 3]>) -> f32 {
    const PUSH: f32 = 6.0;
    let [start, top, end] = times.unwrap_or([0.0, 120.0, 460.0]);
    let ease = |u: f64| (0.5 - 0.5 * (std::f64::consts::PI * u.clamp(0.0, 1.0)).cos()) as f32;
    match age {
        a if a <= start || a >= end => 0.0,
        a if a < top => -PUSH * ease((a - start) / (top - start)),
        a => -PUSH * (1.0 - ease((a - top) / (end - top))),
    }
}

/// Gives the hero `skills`, each on its key.
fn teach(hero: &mut Hero, ui: &mut Ui, skills: Vec<skill::Skill>) {
    hero.skills = skills;
    ui.inv.perseveres = hero.skills.iter().any(|s| s.id == skill::PERSEVERANCE_ID);
    ui.fit_row(&hero.skills);
}

/// The client's files, read over by the pack's upscaled copies, until the game ships with its
/// pack.
fn open_vfs(args: &Args) -> Result<Arc<Vfs>> {
    Ok(Arc::new(Vfs::pack(&args.pack)?))
}

/// Makes the hero `--name` of `--class` (a trojan with none), a small man.
fn make_hero(args: &Args, lobby: online::Lobby) -> Result<online::Entered> {
    let class = args.profession.as_deref().unwrap_or("InternTrojan");
    let profession = data::get()
        .profession_named(class)
        .with_context(|| format!("unknown class {class}"))?;
    let free = lobby.heroes.iter().position(Option::is_none).unwrap_or(0);
    lobby
        .create(&args.name, profession.id, 3, free as u8)?
        .map_err(|(_, why)| anyhow::anyhow!("could not make {}: {why}", args.name))
}

/// Plays `--name` if the account has it, or makes it with `--class`; else gives the lobby back.
fn enter_named(
    args: &Args,
    lobby: online::Lobby,
) -> Result<std::result::Result<online::Entered, online::Lobby>> {
    let name = args.name.trim();
    if name.is_empty() {
        return Ok(Err(lobby));
    }
    if let Some(i) = lobby.platform(name) {
        if lobby.heroes[i].as_ref().unwrap().online {
            return Ok(Err(lobby));
        }
        return match lobby.enter(name, false)? {
            Ok(entered) => Ok(Ok(entered)),
            Err((lobby, why)) if why == "hero_online" => Ok(Err(lobby)),
            Err((_, why)) => bail!("could not play {name}: {why}"),
        };
    }
    if args.profession.is_some() {
        return make_hero(args, lobby).map(Ok);
    }
    Ok(Err(lobby))
}

/// What a hero plays with, read from the game's files.
struct Loaded {
    db: Arc<RoleDb>,
    effects: EffectDb,
    ui: Ui,
    world: World,
    sound: Sound,
    map_icons: tq::map::AniTable,
}

impl Loaded {
    fn new(args: &Args, vfs: &Arc<Vfs>, map: net::MapId) -> Result<Self> {
        let headless = args.shot.is_some() || args.frames.is_some();
        let map_icons = (vfs.read("ani/MapItemIcon.Ani")).context("no ani/MapItemIcon.Ani")?;
        let (db, effects, ui, world, sound, map_icons) = task::scope(|s| {
            let db = s.spawn(|| RoleDb::load(vfs).map(Arc::new));
            let effects = s.spawn(|| EffectDb::load(vfs));
            let ui = s.spawn(|| Ui::new(vfs));
            let sound = s.spawn(|| Sound::load(vfs, map, headless));
            let map_icons = s.spawn(|| tq::map::AniTable::parse(&map_icons));
            let world = World::load(vfs, map);
            (
                db.join().unwrap(),
                effects.join().unwrap(),
                ui.join().unwrap(),
                world,
                sound.join().unwrap(),
                map_icons.join().unwrap(),
            )
        });
        Ok(Self {
            db: db?,
            effects: effects?,
            ui: ui?,
            world: world?,
            sound,
            map_icons,
        })
    }
}

impl Game {
    /// Logs in, making the hero of `--class` if it's new.
    #[cfg(test)]
    fn new(args: &Args) -> Result<Self> {
        let vfs = open_vfs(args)?;
        let lobby = online::Online::login(&args.server, "")?;
        let entered = match enter_named(args, lobby)? {
            Ok(entered) => entered,
            Err(lobby) => make_hero(args, lobby)?,
        };
        Self::enter(args, vfs, entered, None)
    }

    /// Plays the hero the server welcomed, with what was `loaded` for it already.
    fn enter(
        args: &Args,
        vfs: Arc<Vfs>,
        (online, saved, now_ms): (online::Online, net::Hero, u64),
        loaded: Option<Loaded>,
    ) -> Result<Self> {
        let headless = args.shot.is_some() || args.frames.is_some();
        let map = saved.map;
        let loaded = match loaded {
            Some(loaded) => loaded,
            None => Loaded::new(args, &vfs, map)?,
        };
        let Loaded {
            db,
            effects,
            mut ui,
            mut world,
            mut sound,
            map_icons,
        } = loaded;
        if world.id != map {
            world = World::load(&vfs, map)?;
            sound.set_map(map);
        }
        ui.scale = ui_scale(args.size, ui.prefs.interface);
        ui.inv
            .restore(&saved.bag, &saved.worn, &saved.alt, saved.alt_on);
        ui.silver = saved.silver;
        let cell = IVec2::from_array(saved.cell);
        let profession = hero::Profession(saved.profession);
        let mut hero = Hero::new(&world, cell, profession, saved.level);
        hero.subclasses = saved.subclasses.clone();
        hero.tree = saved.tree.clone();
        hero.tower = saved.tower;
        hero.body = saved.body;
        hero.face = saved.face;
        hero.flag = saved.flag.clone();
        hero.hair = saved.hair;
        hero.spouse = saved.spouse.clone();
        let stats = hero.stats(ui.worn_items());
        hero.name = saved.name.clone();
        hero.exp = saved.exp;
        (hero.infamy.points, hero.pk_mode) = (saved.pk_points, saved.pk_mode);
        (hero.hp, hero.mp) = if saved.hp > 0 {
            (saved.hp.min(stats.max_hp), saved.mp.min(stats.max_mp))
        } else {
            (stats.max_hp, stats.max_mp)
        };
        if saved.died_at != 0 {
            let age = now_ms.saturating_sub(saved.died_at);
            let age = age.min(u64::from(net::revive_ms(saved.map))) as f64;
            hero.hp = 0;
            hero.mp = saved.mp.min(stats.max_mp);
            hero.die(-age);
            ui.set_dead(true);
            if age >= hero::GHOST_MS {
                hero.haunt(0.0);
            }
        }
        let skills = saved
            .skills
            .iter()
            .map(|&(id, level)| skill::Skill { id, level })
            .collect();
        teach(&mut hero, &mut ui, skills);
        let look = if hero.ghost {
            Look::ghost(hero.body)
        } else {
            rules::hero::look(&ui.inv, hero.body, hero.hair)
        };
        let model = Model::load(&vfs, &db, &look)?;
        let alternate = rules::hero::look(&ui.inv.alternate(), hero.body, hero.hair);
        let alt_model = Model::load(&vfs, &db, &alternate)?;
        ui.me = hero.name.clone();
        ui.set_self_portrait(hero.body, hero.face);
        if !headless && let Some(dir) = support_dir() {
            ui.bar.keep_in(dir.join("item bars").join(&hero.name));
            ui.keep_places_in(dir.join("places"));
            ui.keep_skills_in(dir.join("skill bars").join(&hero.name));
            ui.keep_pm_in(
                dir.join("blacklists").join(&hero.name),
                dir.join("friends").join(&hero.name),
                dir.join("chat logs").join(&hero.name),
            );
        }
        let mut settings = settings::Window::default();
        if !headless {
            ui.prefs = settings::Preferences::load();
            settings.persist = true;
            sound.levels(&ui.prefs);
        }
        if let Some(zoom) = args.zoom {
            ui.prefs.zoom = zoom;
        }
        let zoom = ui.prefs.zoom;
        let region_title = RegionTitle::new(map);
        let minimap = Some(bake_minimap(&vfs, &world));
        let kinds = &data::get().monsters;
        let mut game = Self {
            cursors: cursor_art(&vfs),
            pointer: (Pointer::Normal, 0.0),
            vfs,
            db,
            effects,
            world,
            hero,
            model,
            hero_hull: role::Hull::default(),
            hovered: None,
            ctrl: false,
            meant_guards: false,
            spell_guards: false,
            alt_model,
            peer_model: None,
            dressed: HashMap::new(),
            ui,
            settings,
            held: None,
            gm: gm::Gm::default(),
            sound,
            region_title,
            king: None,
            tower_no_jump: false,
            map_icons,
            ground: Vec::new(),
            ground_names: Vec::new(),
            shot_at: f64::NEG_INFINITY,
            loaded_heard: false,
            keg_target: None,
            ropes: Vec::new(),
            pickup: None,
            picked: None,
            pending_booth: None,
            kinds,
            monsters: Vec::new(),
            rng: Rng(0x2537),
            target: None,
            landing_action: None,
            strikes: Vec::new(),
            arrows: Vec::new(),
            others_arrows: Vec::new(),
            held_arrows: None,
            arrow_keys: HashSet::new(),
            keys_walking: false,
            spell: None,
            casts: Vec::new(),
            shake: 0.0,
            shake_blur: 0.0,
            tried_hair: None,
            tried_look: None,
            pale: (0.0, 0.0),
            hit_fx: Vec::new(),
            trip: None,
            gift_fx: Vec::new(),
            fireworks: Vec::new(),
            cooldowns: HashMap::new(),
            status: Default::default(),
            armed: None,
            fatal_struck: Vec::new(),
            fatal_fade: 0.0,
            fatal_kills: 0,
            ghosts: Vec::new(),
            combo_images: Vec::new(),
            last_ghost: 0.0,
            marks: Vec::new(),
            flames: Vec::new(),
            sprung: Vec::new(),
            splinters: Vec::new(),
            buried: Vec::new(),
            daggers: Default::default(),
            puffs: Vec::new(),
            placed: Vec::new(),
            next_swing: 0.0,
            next_cast: 0.0,
            steps_back: false,
            pounced: Vec::new(),
            stabs: Vec::new(),
            spell_stays: false,
            hunted: 0,
            kills: KillCount::new(),
            minimap,
            #[cfg(not(target_arch = "wasm32"))]
            ahead: None,
            frame: Frame::default(),
            ui_frame: Frame::default(),
            hud_frame: Frame::default(),
            quit: false,
            back: None,
            curtain: None,
            front: None,
            glide: None,
            zoom,
            zoomed: 0.0,
            face_off: (0.0, Vec2::ZERO),
            online,
            hero_numbers: Vec::new(),
            critical: None,
            dust: Vec::new(),
            ride_due: None,
            click_marks: Vec::new(),
            pending_jump_mark: false,
            asked_drop: None,
            drag_mark: None,
            pad: Default::default(),
            press_origin: None,
            drag_active: false,
            aiming: None,
            reaching: None,
            attack_key: None,
            marked: None,
            foe: None,
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(|| std::sync::LazyLock::force(&air::PAINTED));
        // The hero's first moves, so its first steps don't wait on the disk.
        for action in hero::FIRST_MOVES {
            game.model.frames(&game.vfs, &game.db, action);
        }
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(|| std::sync::LazyLock::force(&reach::PAINTED));
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(hero) = online::model(&game.db, look) {
            let casts = game.ui.magics.values().flat_map(|magic| &magic.ranks);
            let casts = casts.map(|rank| rank.art.action);
            let mut moves: Vec<u32> = online::MOVES.into_iter().chain(casts).collect();
            moves.sort_unstable();
            moves.dedup();
            let shows = (game.ui.magics.values().flat_map(|magic| &magic.ranks))
                .flat_map(|rank| rank.art.effects().map(str::to_owned))
                .collect();
            let effects = game.effects.reader(&game.vfs);
            game.online
                .read_ahead(&game.db, effects, hero, moves, shows);
        }
        Ok(game)
    }

    /// Told to go elsewhere, it drops its spell, but for one that waits only for its hands: that
    /// goes off first.
    fn leave_far_spell(&mut self, now: f64) {
        let Some((id, aim)) = self.spell else { return };
        let near = self.spell_rank(id).is_some_and(|(_, magic, rank)| {
            skill::directional(magic.sort)
                || skill::placed(magic)
                || (self.aim_spot(aim)).is_some_and(|at| self.in_reach(at, rank.distance))
        });
        self.spell_stays =
            near && (now < self.next_cast.max(self.ready_at(id)) || self.hero.busy_in_place());
        if !self.spell_stays {
            self.spell = None;
        }
    }

    /// Lets go of whom and what the hero is after.
    fn leave_be(&mut self) {
        self.keg_target = None;
        self.target = None;
        self.foe = None;
        self.pickup = None;
    }

    /// Drops what the hero was about to do, and its blows and arrows on their way.
    fn drop_orders(&mut self) {
        self.keg_target = None;
        self.target = None;
        self.foe = None;
        self.strikes.clear();
        self.arrows.clear();
        self.held_arrows = None;
        self.spell = None;
        self.landing_action = None;
        self.hit_fx.clear();
        self.combo_images.clear();
        self.puffs.clear();
        self.sprung.clear();
        self.splinters.clear();
        self.marks.clear();
        self.flames.clear();
        self.buried.clear();
        self.pending_jump_mark = false;
        self.drag_mark = None;
        self.press_origin = None;
        self.drag_active = false;
    }

    /// Drops every blow and spell on its way, and the statuses spells gave.
    fn reset_combat(&mut self) {
        self.drop_orders();
        self.casts.clear();
        self.others_arrows.clear();
        self.gift_fx.clear();
        self.fireworks.clear();
        self.aiming = None;
        self.cooldowns.clear();
        self.ui.casts.clear();
        (self.next_swing, self.next_cast) = (0.0, 0.0);
        self.status = Default::default();
        self.armed = None;
        self.fatal_struck.clear();
        (self.fatal_fade, self.fatal_kills) = (0.0, 0);
        self.ghosts.clear();
        self.last_ghost = 0.0;
        let h = &mut self.hero;
        h.effects = Default::default();
        (h.fly_until, h.flurry_until, h.vortex_until) = (0.0, 0.0, 0.0);
        (h.haste_until, h.haste_scale, h.tip) = (0.0, 1.0, None);
    }

    /// Forgets the monsters, and the blows and spells on their way to them; the server shows
    /// those round where the hero now stands.
    fn forget_monsters(&mut self) {
        self.monsters.clear();
        self.marks.clear();
        self.drop_orders();
        self.casts
            .retain(|cast| cast.id == skill::SHURIKEN_VORTEX && !cast.wounded);
        for cast in &mut self.casts {
            cast.struck.clear();
            cast.pulse_at = f64::INFINITY;
        }
    }

    /// The role the mouse points at on the map that `fits`: one whose drawn figure's box holds
    /// `p`, so the mouse needn't find the mesh between legs or arms. One the point is truly on
    /// comes first, then the one whose feet are nearest. Hover, clicks and aimed spells all ask
    /// this.
    fn unit_at(&self, p: Vec2, fits: impl Fn(Unit) -> bool) -> Option<Unit> {
        if let Some(u) = self.pad_unit().filter(|&u| fits(u)) {
            return Some(u);
        }
        let mut best: Option<(Unit, bool, f32)> = None;
        let mut consider = |u: Unit, on: Option<bool>, pos: Vec2| {
            let Some(on) = on else { return };
            let dist = pos.distance_squared(p);
            let better = match best {
                None => true,
                Some((_, best_on, best_dist)) => on
                    .cmp(&best_on)
                    .then_with(|| best_dist.total_cmp(&dist))
                    .is_gt(),
            };
            if better {
                best = Some((u, on, dist));
            }
        };
        if fits(Unit::Hero) {
            consider(Unit::Hero, self.hero_hull.reach(p), self.hero.pos);
        }
        // A controller strikes no hero that it has not chosen.
        if !self.ui.aims {
            for (i, x) in self.online.peers.iter().enumerate() {
                let u = Unit::Peer(i);
                if fits(u) {
                    consider(u, x.hull.reach(p), x.hero.pos);
                }
            }
        }
        for (i, x) in self.online.npcs.iter().enumerate() {
            let u = Unit::Npc(i);
            if fits(u) {
                consider(u, x.reach(p), x.pos);
            }
        }
        for (i, m) in self.monsters.iter().enumerate() {
            if !m.alive() {
                continue;
            }
            let u = Unit::Monster(i);
            if fits(u) {
                consider(u, m.reach(p), m.pos);
            }
        }
        best.map(|(u, ..)| u)
    }

    fn view_equipment(&mut self, view: PeerEquipView) {
        self.peer_model = Model::load(&self.vfs, &self.db, &view.look).ok();
        self.ui.show_view_equip(view);
    }

    /// The other hero under a world point.
    fn peer_at(&self, p: Vec2) -> Option<usize> {
        match self.unit_at(p, |u| matches!(u, Unit::Peer(_)))? {
            Unit::Peer(i) => Some(i),
            _ => None,
        }
    }

    /// The booth a hero sells at.
    fn booth_of(&self, owner: u32) -> Option<usize> {
        let sells = |n: &online::Npc| matches!(n.booth_sign, Some((o, _)) if o == owner);
        self.online.npcs.iter().position(sells)
    }

    /// The booth under `p`, its seller included.
    fn booth_at(&self, p: Vec2) -> Option<usize> {
        let booth = |u| match u {
            Unit::Npc(i) => self.online.npcs[i].booth.is_some().then_some(i),
            Unit::Peer(i) => self.booth_of(self.online.peers[i].id),
            Unit::Hero => self.booth_of(self.online.id),
            Unit::Monster(_) => None,
        };
        self.unit_at(p, |u| booth(u).is_some()).and_then(booth)
    }

    /// Whether Ctrl is held over a guard the hero may attack: the click is for it, not a jump.
    fn guard_at(&self, p: Vec2) -> bool {
        self.ctrl
            && matches!(
                self.unit_at(p, |u| self.clickable(u, true)),
                Some(Unit::Monster(i)) if self.monsters[i].kind.guard
            )
    }

    /// The role under the mouse, where the mouse is on the map.
    fn pointed(&self, camera: &Camera) -> Option<Unit> {
        let p = self.game_mouse(camera)?;
        if self.editing() || self.ui.over_ui() || self.ui.dragging() {
            return None;
        }
        self.unit_at(p, |_| true)
    }

    /// Whether `u` is a foe, outlined red: what the hero's attacks may hit as its PK mode
    /// stands, guards included in free PK mode, held Ctrl or not.
    fn foe(&self, u: Unit) -> bool {
        match u {
            Unit::Hero | Unit::Npc(_) => false,
            Unit::Peer(i) => {
                let peer = &self.online.peers[i];
                !peer.hero.dead() && self.may_attack(peer)
            }
            Unit::Monster(i) => {
                rules::pk::may_attack_monster(self.hero.pk_mode, self.monsters[i].kind.guard, true)
            }
        }
    }

    /// What a click on `u` would do something with, `meant` if Ctrl is held: a hero to
    /// trade with, view, invite, fight or buy from, an NPC, or a monster to fight.
    fn clickable(&self, u: Unit, meant: bool) -> bool {
        match u {
            Unit::Hero => false,
            Unit::Npc(_) => true,
            Unit::Peer(i) => {
                let peer = &self.online.peers[i];
                self.ui.picking_view
                    || self.ui.picking_trader
                    || self.ui.gifts.picking.is_some()
                    || self.ui.picking_team.is_some()
                    || self.hostile(u, meant).is_some()
                    || self.booth_of(peer.id).is_some()
            }
            Unit::Monster(i) => self.may_attack_monster(&self.monsters[i], meant),
        }
    }

    /// While vending, handle flag clicks without walking away from the booth.
    fn open_booth_at(&mut self, p: Vec2) -> bool {
        let Some(n) = self.booth_at(p).map(|i| &self.online.npcs[i]) else {
            return false;
        };
        let Some((owner, _)) = n.booth_sign else {
            return false;
        };
        let id = n.id;
        if owner == self.online.id {
            self.ui.show_booth();
        }
        self.send(net::Up::NpcTalk(id));
        true
    }

    /// A plain click on the map: an armed spell, a monster to fight, else an item to pick up.
    fn click_world(&mut self, p: Vec2, now: f64) -> bool {
        self.meant_guards = self.ctrl;
        self.ui.booth_ask = None;
        if std::mem::take(&mut self.ui.picking_view) {
            match self.unit_at(p, |u| match u {
                Unit::Peer(_) => true,
                Unit::Monster(i) => self.monsters[i].kind.guard,
                _ => false,
            }) {
                Some(Unit::Peer(i)) => self.send(net::Up::ViewEquip {
                    hero: self.online.peers[i].id,
                }),
                Some(Unit::Monster(i)) => {
                    self.view_equipment(PeerEquipView::guard(&self.monsters[i].kind))
                }
                _ => {}
            }
            return true;
        }
        if !self.hero.dead()
            && let Some(invite) = self.ui.picking_team
            && let Some(i) = self.peer_at(p)
        {
            let id = self.online.peers[i].id;
            self.ui.picking_team = None;
            use net::TeamAction::{Invite, Join};
            self.send(net::Up::Team(if invite { Invite(id) } else { Join(id) }));
            return true;
        }
        if !self.hero.dead()
            && self.ui.gifts.picking.is_some()
            && let Some(peer) = self.peer_at(p).map(|i| &self.online.peers[i])
        {
            self.ui.give_picked(peer.id, peer.hero.body);
            return true;
        }
        // By a controller it is no blow instead when it can't be cast.
        if let Some(id) = self.armed.take()
            && (self.aim_spell(id, p, now) || self.ui.aims)
        {
            return true;
        }
        self.landing_action = None;
        self.spell = None;
        self.foe = None;
        self.keg_target = None;
        if self.hero.dead() {
            self.target = None;
            return false;
        }
        if let Some(keg) = self.attackable_keg(p) {
            self.leave_be();
            self.keg_target = Some(keg);
            return true;
        }
        let meant = self.meant_guards;
        let unit = self.unit_at(p, |u| self.clickable(u, meant));
        if let Some(Unit::Peer(i)) = unit {
            let peer = &self.online.peers[i];
            let id = peer.id;
            if std::mem::take(&mut self.ui.picking_trader) {
                self.send(net::Up::TradeAsk { hero: id });
                return true;
            }
            if !peer.hero.dead() && self.may_attack(peer) {
                self.leave_be();
                self.foe = Some(id);
                return true;
            }
            if let Some(booth) = self.booth_of(id) {
                self.leave_be();
                self.send_synced(net::Up::NpcTalk(self.online.npcs[booth].id));
                return true;
            }
        }
        if let Some(Unit::Monster(i)) = unit
            && self.monsters[i].kind.thief
        {
            self.throw_rope(p, now);
            return true;
        }
        if let Some(Unit::Npc(i)) = unit {
            let n = &mut self.online.npcs[i];
            let (id, booth) = (n.id, n.booth.is_some());
            let owner = n.booth_sign.as_ref().map(|(owner, _)| *owner);
            if !booth {
                n.greet(now, self.hero.pos);
            }
            self.leave_be();
            self.pending_booth = None;
            if booth && owner.is_none() {
                self.ui.booth_ask = (!self.hero.flying(now)).then_some(id);
            } else {
                if booth && owner == Some(self.online.id) {
                    self.ui.show_booth();
                }
                self.send_synced(net::Up::NpcTalk(id));
            }
            return true;
        }
        self.pending_booth = None;
        if !self.hero.vortex(now)
            && let Some(Unit::Monster(i)) = unit
        {
            self.target = Some(i);
            self.pickup = None;
            return true;
        }
        self.target = None;
        self.click_ground(p, now)
    }

    /// The server says the hero took `damage`, leaving it `hp`.
    pub(crate) fn struck(
        &mut self,
        (damage, critical, harm): (u32, bool, net::Harm),
        absorbed: u32,
        hp: u32,
        now: f64,
    ) {
        if self.hero.dead() {
            return;
        }
        let lost = self.hero.hp.saturating_sub(hp);
        let mut buffs = self.status.buffs.iter_mut();
        if let Some(debt) = buffs.find(|buff| buff.0 == skill::BLOOD_DEBT) {
            debt.1 += lost;
        }
        self.ui.fought_at = now;
        self.hero.hp = hp;
        if harm == net::Harm::Drain {
            return;
        }
        let dx = zoomnum::aside(&mut self.rng);
        let numbers = &mut self.hero_numbers;
        if let Some(dx) = zoomnum::absorb(numbers, absorbed, damage, dx, now) {
            if harm == net::Harm::Poison {
                let body = monster::HERO_BODY;
                let color = zoomnum::HERO_POISONED;
                zoomnum::poison(numbers, damage, color, body, &mut self.rng, now);
            } else if critical {
                numbers.push(ZoomNum::critical(damage, now));
            } else {
                zoomnum::wound(numbers, damage, dx, zoomnum::HERO_HURT, now);
            }
        }
        if hp > 0 {
            self.hero.flinch(now, &self.db, &mut self.model);
        }
    }

    /// The hero falls: everything it was doing stops.
    fn die(&mut self, now: f64) {
        self.reset_combat();
        self.pickup = None;
        self.hero.die(now);
        self.ui.set_dead(true);
        self.sound
            .action(&self.vfs, self.hero.body, self.model.stance(), 330);
    }

    /// The hero lives again, whole.
    fn revive(&mut self, now: f64) {
        self.hero.revive(now);
        self.ui.set_dead(false);
        let stats = self.hero.stats(self.ui.worn_items());
        (self.hero.hp, self.hero.mp) = (stats.max_hp, stats.max_mp);
        self.refresh_model();
    }

    /// A blow left monster `i` with `hp`. Returns whether it already felt it.
    fn monster_hurt(
        &mut self,
        i: usize,
        hp: u32,
        from: Option<Vec2>,
        mine: bool,
        now: f64,
    ) -> bool {
        let m = &mut self.monsters[i];
        let felt = m.confirm_hurt(now, hp, from, mine, &self.world, &self.vfs, &self.db);
        if hp == 0 && self.target == Some(i) {
            self.target = None;
        }
        felt
    }

    /// The hero's blow is seen to touch monster `i`.
    fn touch(&mut self, i: usize, now: f64) {
        let (m, from) = (&mut self.monsters[i], self.hero.pos);
        if m.feel(now, from, &self.world, &self.vfs, &self.db) {
            self.sound.action(&self.vfs, m.look(), 999, 320);
        }
    }

    fn monster_number(&mut self, i: usize, damage: u32, critical: bool, now: f64) {
        let times = self.monsters[i].blow_times(now);
        self.monster_numbers(i, (damage, critical), times, now);
    }

    /// Shows a blow as one number at each of `times`.
    fn monster_numbers(
        &mut self,
        i: usize,
        (damage, critical): (u32, bool),
        times: Vec<f64>,
        now: f64,
    ) {
        // The words of several critical strikes would lie on each other.
        let hits = if critical { 1 } else { times.len() };
        let parts = zoomnum::split(damage, hits, || self.rng.range(1, 20));
        let times = if parts.len() == 1 { vec![now] } else { times };
        for (value, start) in parts.into_iter().zip(times) {
            let dx = zoomnum::aside(&mut self.rng);
            let number = if critical {
                ZoomNum::critical(value, start)
            } else {
                ZoomNum::new(value, start, dx, zoomnum::BLOW)
            };
            self.monsters[i].numbers.push(number);
        }
    }

    /// Whirlwind Kick: kicks it up for its blows; one that landed this instant shows with them.
    /// Leaves old corpses where they fell, while lifting a target killed by this kick.
    fn knock_up(&mut self, i: usize, cell: IVec2, from: Option<Vec2>, now: f64) {
        if self.monsters[i].alive() || self.monsters[i].just_died(now) {
            self.monsters[i].displace(now, cell, Displacement::Knockup, from, &self.vfs, &self.db);
        }
        let numbers = &mut self.monsters[i].numbers;
        let landed: Vec<ZoomNum> = numbers.extract_if(.., |n| n.start == now).collect();
        for n in landed {
            let times = if self.monsters[i].kicked() {
                self.monsters[i].blow_times(now)
            } else {
                Monster::kick_times(now)
            };
            self.monster_numbers(i, (n.value, n.is_critical()), times, now);
        }
    }

    /// Shows the hero's blow the server dealt: its number, sound and, for a kill, the count.
    /// What it earned comes with the hero's numbers and status.
    fn monster_credit(
        &mut self,
        i: usize,
        (damage, critical): (u32, bool),
        (killed, felt): (bool, bool),
        fatal: bool,
        now: f64,
    ) {
        if fatal {
            self.fatal_fx(i, killed, now);
            // CMsgInteract's Fatal Strike branch picks a glyph from the nine-word table.
            let glyph = skill::FATAL_GLYPHS[self.fatal_kills as usize % skill::FATAL_GLYPHS.len()];
            self.hit_fx
                .push((Some(Target::Monster(i)), glyph.into(), now));
            self.fatal_kills += u32::from(killed);
        }
        if damage > 0 {
            self.monster_number(i, damage, critical, now);
        }
        let look = self.monsters[i].look();
        if killed {
            self.sound.monster_death(&self.vfs, look, now);
        } else if !felt {
            self.sound.action(&self.vfs, look, 999, 320);
        }
        if killed {
            self.hunted += 1;
            if self.ui.jar.prey == 0 {
                self.count_kills(self.hunted, now);
            }
        }
    }

    fn count_kills(&mut self, n: u32, now: f64) {
        if self.kills.set(n, now) {
            self.sound.play(&self.vfs, "sound/KOflash.wav");
        }
    }

    /// Takes on the hero's status as the server keeps it, times on this clock.
    pub(crate) fn apply_status(&mut self, st: &rules::status::Status, now: f64) {
        let h = &mut self.hero;
        (h.fly_until, h.vortex_until) = (st.fly_until, st.vortex_until);
        (h.haste_until, h.haste_scale) = (st.haste_until, st.haste_scale);
        h.flurry_until = st.flurry_until;
        if h.vigor != st.vigor {
            (h.vigor, h.vigor_at) = (st.vigor, now);
        }
        h.winded = st.winded;
        self.status = st.clone();
        self.wield_epic();
        for wait in [1, 2] {
            let ready = st.cooldown(wait).max(st.no_potion_until);
            self.ui.sync_cast(wait, now, ready);
        }
        self.cooldowns = st.cooldowns.iter().copied().collect();
        let ready = self.ready_at(skill::RIDING_ID);
        self.ui.sync_cast(skill::RIDING_ID, now, ready);
        // Only the server says when its shadow went.
        let ready = self.ready_at(skill::SHADOW_STEP);
        if now < ready {
            self.ui.sync_cast(skill::SHADOW_STEP, now, ready);
        }
        if self.status.buff(skill::DASH_ID, now).is_some() {
            let ready = self.ready_at(skill::DASH_ID);
            self.ui.sync_cast(skill::DASH_ID, now, ready);
        }
        // Word of a hero just on or off its steed may be older than that.
        match &mut self.ride_due {
            None => self.follow_ride(now),
            Some((_, otherwise)) => *otherwise = self.hero.mounted != st.mounted,
        }
        self.sync_steed();
    }

    /// Puts the hero on its steed or takes it off, as the server last said.
    fn follow_ride(&mut self, now: f64) {
        if self.hero.mounted != self.status.mounted {
            self.set_mounted(self.status.mounted, now);
        }
    }

    pub(crate) fn sync_steed(&mut self) {
        if self.ui.inv.steed().is_some() {
            self.hero.max_vigor = self.ui.inv.max_vigor();
            self.hero.mount_speed = self.ui.inv.mount_speed(&self.hero.subclasses);
            self.hero.vigor = self.hero.vigor.min(self.hero.max_vigor);
        } else {
            self.hero.mounted = false;
            self.hero.clear_mount_state();
            self.hero.max_vigor = rules::gear::BASE_VIGOR;
            self.hero.mount_speed = 1.0;
        }
    }

    fn peer(&self, id: u32) -> Option<&online::Peer> {
        self.online.peers.iter().find(|p| p.id == id)
    }

    /// The hero a script names, in sight.
    fn peer_named(&self, name: &str) -> Result<&online::Peer> {
        (self.online.peers.iter().find(|p| p.name == name))
            .with_context(|| format!("no hero {name} in sight"))
    }

    fn nearest_monster(&self) -> Option<usize> {
        let far = |i: usize| self.monsters[i].pos.distance_squared(self.hero.pos);
        (0..self.monsters.len())
            .filter(|&i| self.monsters[i].alive())
            .min_by(|&a, &b| far(a).total_cmp(&far(b)))
    }

    fn pvp(&self) -> bool {
        !self.world.id.get().peaceful
    }

    /// Whether the hero's attacks may hit `peer`: where heroes fight, as its PK mode lets it.
    fn may_attack(&self, peer: &online::Peer) -> bool {
        if let Some(foe) = self.ui.arena.foe(peer.id) {
            return foe;
        }
        self.pvp()
            && rules::pk::may_attack(
                self.hero.pk_mode,
                self.ui.teammate(peer.id),
                peer.hero.infamy,
            )
    }

    fn flies(&self, target: Target, now: f64) -> bool {
        matches!(target, Target::Peer(id) if self.peer(id).is_some_and(|p| p.hero.flying(now)))
    }

    /// Where a role stands as drawn, and how high over the ground.
    fn target_point(&self, target: Target) -> Option<(Vec2, f32)> {
        target.point(&self.monsters, &self.online.peers)
    }

    fn target_alive(&self, target: Target) -> bool {
        match target {
            Target::Monster(i) => self.monsters[i].alive(),
            Target::Peer(id) => self.peer(id).is_some_and(|p| !p.hero.dead()),
        }
    }

    /// Where the server has `target`, in cells.
    fn target_spot(&self, target: Target) -> Option<Vec2> {
        match target {
            Target::Monster(i) => Some(self.monsters[i].cell.as_vec2()),
            Target::Peer(id) => self.peer(id).map(|p| {
                let landing = p.hero.jump_dest().filter(|_| p.hero.displaced());
                landing.unwrap_or_else(|| p.hero.footing(&self.world))
            }),
        }
    }

    /// Whether `at` is within `reach` cells of the hero. The way to a foe ends in the middle of
    /// a cell that has it in reach, so there it is, wherever in its own cell the foe stands.
    fn in_reach(&self, at: Vec2, reach: i32) -> bool {
        let here = self.hero.footing(&self.world);
        let middle = here.round();
        rules::geo::within(at, here, reach)
            || here.distance(middle) <= online::SAME
                && rules::geo::within(at.round(), middle, reach)
    }

    /// `u` as a foe the hero may attack now, a guard if `meant`.
    fn hostile(&self, u: Unit, meant: bool) -> Option<Target> {
        match u {
            Unit::Peer(i) => {
                let peer = &self.online.peers[i];
                (!peer.hero.dead() && self.may_attack(peer)).then_some(Target::Peer(peer.id))
            }
            Unit::Monster(i) => {
                let m = &self.monsters[i];
                (m.alive() && self.may_attack_monster(m, meant)).then_some(Target::Monster(i))
            }
            Unit::Hero | Unit::Npc(_) => None,
        }
    }

    /// Every such foe in sight, monsters first.
    fn hostile_units(&self, meant: bool) -> impl Iterator<Item = (Unit, Target)> + '_ {
        let monsters = (0..self.monsters.len()).map(Unit::Monster);
        let units = monsters.chain((0..self.online.peers.len()).map(Unit::Peer));
        units.filter_map(move |u| Some((u, self.hostile(u, meant)?)))
    }

    /// Whether `target` is a living foe the hero may attack now, a guard if `meant`.
    fn target_hostile(&self, target: Target, meant: bool) -> bool {
        match target {
            Target::Monster(i) => self
                .monsters
                .get(i)
                .is_some_and(|m| m.alive() && self.may_attack_monster(m, meant)),
            Target::Peer(id) => self
                .peer(id)
                .is_some_and(|p| !p.hero.dead() && self.may_attack(p)),
        }
    }

    /// The foe under a world point that the hero may attack, guards if `meant`.
    fn hostile_at(&self, p: Vec2, meant: bool) -> Option<Target> {
        let unit = self.unit_at(p, |u| self.hostile(u, meant).is_some())?;
        self.hostile(unit, meant)
    }

    /// The hostile a spell for one role takes at `p`: the one there, else the nearest beside it.
    fn hostile_near(&self, p: Vec2, meant: bool) -> Option<Target> {
        /// World pixels from the mouse to a figure.
        const NEAR: f32 = 32.0;
        let far = |u| match u {
            Unit::Monster(i) => self.monsters[i].distance(p),
            Unit::Peer(i) => self.online.peers[i].hull.distance(p),
            Unit::Hero | Unit::Npc(_) => f32::INFINITY,
        };
        self.hostile_at(p, meant).or_else(|| {
            let foes = self.hostile_units(meant);
            let foes = foes.filter(|(u, _)| !self.ui.aims || !matches!(u, Unit::Peer(_)));
            let foes = foes.map(|(u, t)| (t, far(u)));
            let near = foes.filter(|&(_, far)| far < NEAR);
            near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(t, _)| t)
        })
    }

    /// Whether the hero may attack `m`, a guard if `meant` or already after it.
    fn may_attack_monster(&self, m: &Monster, meant: bool) -> bool {
        let meant = meant || self.online.chasers.contains(&m.id);
        rules::pk::may_attack_monster(self.hero.pk_mode, m.kind.guard, meant)
    }

    fn hostiles(&self, meant: bool) -> impl Iterator<Item = (Target, IVec2, Vec2)> + '_ {
        let foes = self.hostile_units(meant);
        foes.filter_map(|(u, target)| match u {
            Unit::Monster(i) => Some((target, self.monsters[i].cell, self.monsters[i].pos)),
            Unit::Peer(i) => {
                let hero = &self.online.peers[i].hero;
                Some((target, hero.cell, hero.pos))
            }
            Unit::Hero | Unit::Npc(_) => None,
        })
    }

    /// The hostiles where they are drawn, in cells.
    fn spans(&self) -> impl Iterator<Item = (Target, Vec2, Vec2)> + '_ {
        self.hostiles(self.spell_guards).map(|(t, _, pos)| {
            let at = self.world.cell_at(pos);
            (t, at, at)
        })
    }

    fn around(
        &self,
        centre: Vec2,
        reach: i32,
        limit: usize,
        except: Option<Target>,
    ) -> Vec<Target> {
        rules::geo::around(self.spans(), centre, reach, limit, except)
    }

    /// The farthest `from` can go along `dir`, up to `reach` cells, before blocked ground.
    fn walkable_line(&self, from: Vec2, dir: Vec2, reach: f32) -> Vec2 {
        rules::geo::walkable_line(from, dir, reach, |cell| self.world.walkable(cell))
    }

    /// Those in the line `reach` cells long from `from` toward `at`, as they are drawn,
    /// nearest first, with how far along.
    fn in_line(&self, from: Vec2, at: Vec2, reach: f32, width: f32) -> Vec<(Target, f32)> {
        let dir = (at - from).normalize_or_zero();
        rules::geo::in_line(self.spans(), from, dir, reach, width)
    }

    /// What it reaches with a blow, with the tree's range.
    fn attack_range(&self, bow: Option<u32>, ammo: Option<Stack>, reach_bonus: i32) -> i32 {
        let ammo = bow.and(ammo).map(|s| s.id);
        rules::gear::attack_range(self.ui.inv.in_hand(Gear::Right), ammo) + reach_bonus
    }

    fn bow(&self) -> Option<u32> {
        self.ui.inv.bow()
    }

    /// A throwing knife in either hand.
    fn knife(&self) -> Option<u32> {
        self.ui.inv.knife()
    }

    /// The hero of `body` with the look `id`, on a steed if that is what it is for.
    fn look_with(&self, gear: Gear, id: u32, body: u32, mounted: bool) -> Look {
        let mut tmp = self.ui.inv;
        {
            tmp.worn[gear as usize] = Some(Stack::new(id, 1));
            // A look for a weapon that the hero doesn't hold shows on one of its kind.
            if let Some((hand, weapon)) = rules::gear::weapon_under(id, &tmp) {
                tmp.alt_on = false;
                (
                    tmp.worn[Gear::Right as usize],
                    tmp.worn[Gear::Left as usize],
                ) = (None, None);
                tmp.worn[hand as usize] = Some(Stack::new(weapon, 1));
            }
            // And one for a steed, on any.
            if gear == Gear::MountArmor && tmp.steed().is_none() {
                let steed = data::get().items["maroon_steed"];
                tmp.worn[Gear::Steed as usize] = Some(Stack::new(steed, 1));
            }
        }
        let mounted = mounted || gear == Gear::MountArmor;
        rules::hero::effective_look(&tmp, body, self.hero.hair, false, mounted, None)
    }

    fn hero_look(&self) -> Look {
        let (body, mounted) = (self.hero.body, self.hero.mounted);
        let mut look = match self.tried_look {
            Some((gear, id)) => self.look_with(gear, id, body, mounted),
            None => rules::hero::effective_look(
                &self.ui.inv,
                body,
                self.hero.hair,
                self.hero.ghost,
                mounted,
                self.ui.gifts.mine.suit,
            ),
        };
        if let Some(hair) = self.tried_hair {
            // Without its helmet, to be seen.
            look.head = 119_000 + hair;
        }
        look
    }

    /// How a figure of the looks' shop looks: the hero, or its like of the sex a look is cut for.
    fn shop_look(&self, id: u32) -> Option<Look> {
        let body = match self.hero.body {
            body if rules::gear::cut_for(id, body) => body,
            body if body > 2 => body - 2,
            body => body + 2,
        };
        Some(self.look_with(Gear::of(id)?, id, body, false))
    }

    /// Dresses the figures of the looks' shop, one a frame, for the game not to stop.
    fn dress_shop(&mut self, gfx: &mut Gfx) {
        let shown = self.ui.mall_figures();
        if shown.is_empty() {
            self.dressed.clear();
            return;
        }
        let Some(next) = shown.iter().find(|w| !self.dressed.contains_key(&w.id)) else {
            return;
        };
        let model = (self.shop_look(next.id)).context("no such gear");
        let model = model.and_then(|look| Model::load(&self.vfs, &self.db, &look));
        let mut model = match model {
            Ok(model) => model,
            Err(err) => {
                fault::tell("art_missing", format!("look {}: {err:#}", next.id));
                self.dressed.insert(next.id, None);
                return;
            }
        };
        let facing = match Gear::of(next.id) {
            Some(Gear::MountArmor) => 45.0,
            _ => 0.0,
        };
        let frames = model.frames(&self.vfs, &self.db, SHEET_ACTION);
        let pose = Pose {
            scale: 1.0,
            ..Pose::still(Vec2::ZERO, 0.0, facing, (SHEET_ACTION, 0.0))
        };
        let (_, hull) = draw_model_hull(&mut model, &pose, gfx, &mut Frame::default());
        let (min, max) = hull
            .bounds()
            .unwrap_or((Vec2::splat(-50.0), Vec2::splat(50.0)));
        // Antlers and wings are effects; light that spreads further may leave the box.
        let mut glow = Frame::default();
        let effects = &mut self.effects;
        draw_role_effects(&model, &pose, effects, &self.vfs, gfx, &mut glow, 0.0, 0.0);
        let (low, high) = glow.reach();
        let most = (max - min) * 0.3;
        let (min, max) = (min.min(low.max(min - most)), max.max(high.min(max + most)));
        let dressed = Dressed {
            model,
            pose,
            frames,
            middle: (min + max) / 2.0,
            size: max - min,
        };
        self.dressed.insert(next.id, Some(dressed));
    }

    /// Where the hero's name stands: higher if it tries on what a steed looks like.
    fn hero_top(&self) -> Vec2 {
        let tries = matches!(self.tried_look, Some((Gear::MountArmor, _))) && !self.hero.mounted;
        self.hero.bubble_world_pos() - Vec2::new(0.0, if tries { 52.0 } else { 0.0 })
    }

    fn refresh_model(&mut self) {
        self.sync_steed();
        let (body, hair) = (self.hero.body, self.hero.hair);
        let look = self.hero_look();
        if let Err(err) = self.hero.update_model(&mut self.model, &look, &self.db) {
            fault::tell("art_missing", format!("hero: {err:#}"));
        }
        let alternate = rules::hero::look(&self.ui.inv.alternate(), body, hair);
        if self.alt_model.look_key() != alternate {
            match Model::load(&self.vfs, &self.db, &alternate) {
                Ok(loaded) => self.alt_model = loaded,
                Err(err) => fault::tell("art_missing", format!("hero: {err:#}")),
            }
        }
    }

    /// Puts the epic weapon an ultimate lends in the hero's hands, or takes it back.
    fn wield_epic(&mut self) {
        let (epic, away) = (self.status.epic, self.status.away());
        if (self.ui.inv.epic, self.ui.inv.away) != (epic, away) {
            (self.ui.inv.epic, self.ui.inv.away) = (epic, away);
            self.refresh_model();
        }
    }

    /// A knife in hand puts the archer in the assassin's suit.
    fn refresh_shadow(&mut self, now: f64) {
        if self.bow().is_none() && self.hero.fly_until != 0.0 {
            self.hero.fly_until = 0.0;
            self.status.fly_until = 0.0;
            self.status.turn_off(skill::FLY);
        }
        if self.knife().is_none() {
            self.hero.flurry_until = 0.0;
        }
        let look = self.hero_look();
        if self.model.armor() != look.armor || self.model.look() != look.body {
            let shadow = rules::hero::SHADOW_ARMOR;
            if (self.model.armor() == shadow) != (look.armor == shadow) {
                self.hit_fx.push((None, "assassin".into(), now));
                let art = &self.ui.magics[&skill::SHADOW_SKILL].ranks[0].art;
                self.sound.play(&self.vfs, &art.sound);
            }
            self.refresh_model();
        }
    }

    /// What the hero's blows fly from: a bow or a throwing knife.
    fn shooter(&self) -> Option<u32> {
        self.bow().or_else(|| self.knife())
    }

    fn attack_nearest(&mut self, now: f64) -> bool {
        if self.hero.vortex(now) {
            return false;
        }
        let reach_bonus = self.hero.tree.gifts(self.ui.worn_items()).reach();
        let range = if let Some(reach) = self.fatal(now) {
            reach
        } else if let Some(knife) = self.shooter().filter(|&id| !is_bow(id)) {
            self.attack_range(Some(knife), Some(stack(knife, 1)), reach_bonus)
        } else if let Some(bow) = self.bow() {
            let Some(ammo) = self.ui.available_arrows(&self.hero, 1) else {
                return false;
            };
            self.attack_range(Some(bow), Some(ammo), reach_bonus)
        } else {
            self.attack_range(None, None, reach_bonus)
                .max(MELEE_TARGET_RANGE)
        };
        let shoots = self.shooter().is_some() || self.pistol();
        let monsters = (self.monsters.iter().enumerate())
            .filter(|(_, m)| m.alive() && self.may_attack_monster(m, self.meant_guards))
            .map(|(i, m)| (Target::Monster(i), m.cell));
        // Heroes only in a match: elsewhere a blow at one is a crime.
        let foes = (self.online.peers.iter())
            .filter(|p| !p.hero.dead() && self.ui.arena.foe(p.id) == Some(true))
            .filter(|p| shoots || !p.hero.flying(now))
            .map(|p| (Target::Peer(p.id), p.hero.cell));
        let Some((nearest, _)) = monsters
            .chain(foes)
            .filter_map(|(target, cell)| {
                let gap = cell - self.hero.cell;
                (gap.abs().max_element() <= range).then_some((target, gap.length_squared()))
            })
            .min_by_key(|&(_, distance)| distance)
        else {
            return false;
        };
        self.hero.halt();
        self.hero.stop_gesture(now);
        (self.target, self.foe) = match nearest {
            Target::Monster(i) => (Some(i), None),
            Target::Peer(id) => (None, Some(id)),
        };
        self.spell = None;
        self.pickup = None;
        true
    }

    /// A right click over the windows uses an item; elsewhere it takes back what waits for a click.
    fn right_click(&mut self, p: Vec2, now: f64) {
        if std::mem::take(&mut self.ui.picking_view) || self.armed.take().is_some() {
            return;
        }
        let hit = self.ui.use_item(&self.hero);
        if hit != Hit::Missed {
            self.hit(hit, p, now);
        } else {
            self.ui.picking_trader = false;
            self.ui.picking_team = None;
            self.ui.gifts.picking = None;
        }
    }

    fn aim_spell(&mut self, id: u32, p: Vec2, now: f64) -> bool {
        if id == skill::SHADOW_STEP && self.status.shadow(now).is_some() {
            self.leave_far_spell(now);
            return self.step_back(now);
        }
        if self.hero.dead()
            || self.hero.vortex(now)
            || (matches!(id, skill::FATAL_STRIKE | skill::SHURIKEN_VORTEX) && self.hero.flying(now))
        {
            return false;
        }
        if id == skill::PRAY {
            let dead = |&i: &usize| self.online.peers[i].hero.dead();
            if let Some(i) = self.peer_at(p).filter(dead) {
                return self.on_the_dead(id, i, now);
            }
            if self.ui.arena.fighting() {
                self.ui.refuse("soul_held");
                return false;
            }
            // Meant for the fallen beside the pointer, not for herself.
            const NEAR: f32 = 160.0;
            let meant = |p: Vec2, x: &online::Peer| {
                x.hero.dead() && (self.ui.teammate(x.id) || x.hero.pos.distance(p) < NEAR)
            };
            if self
                .unit_at(p, |u| matches!(u, Unit::Hero | Unit::Peer(_)))
                .is_none()
                && self.online.peers.iter().any(|x| meant(p, x))
            {
                self.ui.refuse("need_target");
                return false;
            }
        }
        let on = self
            .status
            .ult
            .filter(|ult| ult.id == id && now < ult.until);
        if id == skill::OBLIVION_ID
            && let Some(ult) = on
        {
            if now >= ult.start + skill::LET_GO_MS && !self.status.held(now) {
                self.send_cast(id, net::Aim::Me);
            }
            return true;
        }
        let Some((skill, magic, rank)) = self.spell_rank(id) else {
            return false;
        };
        let why = self
            .cast_block(skill, magic)
            .or_else(|| self.cast_held(magic, now))
            .or_else(|| (self.hero.mp < rank.mana).then_some("need_mana"))
            .or_else(|| {
                let mine = |p: &Placed| p.skill == id && p.by == self.online.id;
                let none = id == skill::RECALL && !self.placed.iter().any(mine);
                none.then_some("no_knives")
            });
        if let Some(why) = why {
            let need = skill::arrows_per_cast(magic.represent, skill.level);
            self.ui.refuse(match why {
                "need_arrows" if need > 1 => {
                    net::Line::new("need_arrows_n").with(net::Arg::Number(need))
                }
                _ => why.into(),
            });
            return false;
        }
        // One pressed just before it is ready is cast as soon as it is.
        if now + EARLY_MS < self.ready_at(id) {
            return false;
        }
        let meant = self.ctrl;
        let friend = || {
            let peer = &self.online.peers[self.peer_at(p)?];
            let helped = !peer.hero.dead() && !self.ui.arena.opposes(peer.id);
            helped.then_some(Aim::Role(Target::Peer(peer.id)))
        };
        let reaches =
            |&foe: &Target| skill::reaches_up_with(magic, self.hands()) || !self.flies(foe, now);
        let foe = || self.hostile_near(p, meant).filter(reaches);
        let aim = match magic.sort {
            skill::HEAL if magic.target & 2 != 0 => Some(Aim::Hero),
            skill::HEAL => friend().or(Some(Aim::Hero)),
            _ if id == skill::PRAY => friend().or(Some(Aim::Hero)),
            skill::STATUS if skill::for_friends(id) => friend().or(Some(Aim::Hero)),
            skill::FLURRY
            | skill::VORTEX
            | skill::SERENITY
            | skill::SHIELD_BLOCK
            | skill::OBLIVION
            | skill::WHIRLWIND_KICK
            | skill::OWN => Some(Aim::Hero),
            skill::WARCRY_SORT => self
                .hostiles(meant)
                .any(|(foe, _, pos)| {
                    self.rides(foe) && self.in_reach(self.world.cell_at(pos), rank.range)
                })
                .then_some(Aim::Hero),
            skill::ATTACK if id == skill::EAGLE_EYE && self.keg_at(p, true).is_some() => {
                self.keg_at(p, true).map(|keg| Aim::Ground(keg.at))
            }
            skill::SPOOK_SORT => foe().filter(|&foe| self.rides(foe)).map(Aim::Role),
            skill::STATUS if magic.target != 0 => Some(Aim::Hero),
            _ if id == skill::CHALLENGE => Some(
                foe()
                    .filter(|t| matches!(t, Target::Peer(_)))
                    .map_or(Aim::Hero, Aim::Role),
            ),
            _ if id == skill::POISON_STAR => foe()
                .filter(|t| matches!(t, Target::Peer(_)))
                .map(Aim::Role),
            skill::STATUS => foe().map(Aim::Role),
            _ if matches!(id, skill::DEATH_BLOW | skill::BURIED_BLADE) => foe().map(Aim::Role),
            _ if id == skill::POUNCE => (self.pounce_at(p, meant, now))
                .filter(|aim| aim.target().is_none_or(|foe| reaches(&foe))),
            skill::LEAP_KICK => foe().map(Aim::Role).or_else(friend),
            sort if skill::directional(sort) || skill::placed(magic) => {
                Some(Aim::Ground(self.world.cell_at(p)))
            }
            skill::AREA => Some(Aim::Hero),
            skill::ATTACK
            | skill::DASH_HIT
            | skill::STAR_ARROW
            | skill::CRIPPLING_PALM
            | skill::SHADE
            | skill::SKIP
            | skill::BLACKBEARDS_RAGE => foe().map(Aim::Role),
            _ => return false,
        };
        let Some(aim) = aim else {
            let scares = matches!(magic.sort, skill::SPOOK_SORT | skill::WARCRY_SORT);
            let none = if scares { "no_rider" } else { "need_target" };
            self.ui.refuse(self.spared(p).unwrap_or(none));
            return false;
        };
        self.landing_action = None;
        self.pickup = None;
        self.keg_target = None;
        self.spell = Some((id, aim));
        self.spell_stays = false;
        self.spell_guards = meant;
        true
    }

    fn rides(&self, target: Target) -> bool {
        matches!(target, Target::Peer(id) if self.peer(id).is_some_and(|p| p.hero.mounted))
    }

    /// Why the living hero at `p` can't be attacked, by its key in `text.toml`.
    fn spared(&self, p: Vec2) -> Option<&'static str> {
        let peer = &self.online.peers[self.peer_at(p)?];
        if peer.hero.dead() || self.may_attack(peer) || self.ui.arena.foe(peer.id).is_some() {
            return None;
        }
        Some(if self.pvp() {
            "mode_spares"
        } else {
            "safe_here"
        })
    }

    /// Shadow Step again: the hero drops what it does and is back at its shadow.
    fn step_back(&mut self, now: f64) -> bool {
        let (Some((map, shadow)), Some((_, _, rank))) =
            (self.status.shadow(now), self.spell_rank(skill::SHADOW_STEP))
        else {
            return false;
        };
        let cooldown = rank.cooldown;
        let soon = now < self.ready_at(skill::SHADOW_STEP);
        if soon || self.status.held(now) || self.hero.dead() {
            return true;
        }
        // What is thrown with W goes first, as before a run.
        let throws = |id: u32| self.ui.magics[&id].key == Some(1);
        let held = self.casts.iter().any(|cast| {
            let magic = &self.ui.magics[&cast.id];
            let rank = magic.ranks[cast.level].numbers;
            let root = skill::root_ms(cast.id, magic.sort, magic.represent, rank);
            cast.replay.is_none() && throws(cast.id) && now < cast.start + root
        });
        if held || self.spell.is_some_and(|(id, _)| throws(id)) {
            self.steps_back = true;
            return true;
        }
        self.leave_be();
        self.spell = None;
        self.landing_action = None;
        if !self.strikes.is_empty()
            && let Some(action) = self.hero.striking()
        {
            let stance = self.model.stance();
            (self.sound).hush_action(self.hero.body, stance, action, now);
        }
        self.strikes.clear();
        self.let_fall(None, now);
        self.status.drop_shadow();
        self.send_cast(skill::SHADOW_STEP, net::Aim::Ground(shadow.to_array()));
        if map == self.world.id {
            self.leave_shadow(None, shadow, now);
        } else {
            // The server takes it there.
            (self.sound).spell(&self.vfs, skill::STEP_BACK_SOUND, now, false);
        }
        self.cast_done(skill::SHADOW_STEP, skill::CAST_MS, cooldown, now);
        true
    }

    /// What the hero or a `peer` still has in hand goes no further. Only what has struck is heard
    /// to its end.
    fn let_fall(&mut self, peer: Option<u32>, now: f64) {
        let magics = &self.ui.magics;
        self.casts.retain_mut(|cast| {
            let magic = &magics[&cast.id];
            if cast.replay != peer || !skill::in_hand(magic) {
                return true;
            }
            // Once Mortal Drag's scythe is on its way back it comes, but holds nobody.
            let comes = cast.drawn.is_some();
            let art = &magic.ranks[cast.level].art;
            let age = now - cast.start;
            let (cuts, rings) = match cast.id {
                skill::TWOFOLD => ([1.0, 2.0].map(|n| n * skill::TWOFOLD_BEAT_MS), true),
                skill::SUPER_TWOFOLD => (
                    skill::SUPER_TWOFOLD_CUTS,
                    age >= skill::SUPER_TWOFOLD_CLASH_MS,
                ),
                _ if cast.struck.is_empty() => ([f64::INFINITY; 2], false),
                _ => {
                    cast.struck.clear();
                    cast.finish(now);
                    return comes;
                }
            };
            if !rings {
                (self.sound).hush(&art.sound, peer.is_some(), now);
            }
            if age >= cuts[1] {
                return false;
            }
            let at = if age < cuts[0] {
                now
            } else {
                now.max(cast.start + skill::TWOFOLD_HUSH_MS)
            };
            (self.sound).hush(&art.caster_sound, peer.is_some(), at);
            if peer.is_none() {
                let (body, stance) = (self.hero.body, self.model.stance());
                (self.sound).hush_action(body, stance, art.action, at);
            }
            cast.finish(now);
            comes
        });
    }

    /// Shadow Step's ninja, the hero or a `peer`, is back at `at`, in a puff of smoke.
    fn leave_shadow(&mut self, peer: Option<u32>, at: Vec2, now: f64) {
        if peer.is_some() {
            self.let_fall(peer, now);
        }
        let id = peer.unwrap_or(self.online.id);
        self.combo_images
            .retain(|image| image.0 != id || !matches!(image.4, Still::Shadow(_)));
        let hero = match peer {
            Some(id) => self.online.peer_mut(id).map(|p| &mut p.hero),
            None => Some(&mut self.hero),
        };
        let Some(hero) = hero else { return };
        self.puffs.push((SMOKE, hero.pos, now));
        hero.step_back(&self.world, at, now);
        self.puffs.push((SMOKE, hero.pos, now));
        if peer.is_none() {
            self.online.stands(at);
        }
        self.sound
            .spell(&self.vfs, skill::STEP_BACK_SOUND, now, peer.is_some());
    }

    /// Pray for a dead hero within the spell's reach.
    fn on_the_dead(&mut self, id: u32, peer: usize, now: f64) -> bool {
        let target = &self.online.peers[peer];
        if self.hero.dead() || !target.hero.dead() {
            return false;
        }
        let Some((skill, magic, rank)) = self.spell_rank(id) else {
            return false;
        };
        let (mana, action, cooldown) = (rank.mana, rank.art.action, rank.cooldown);
        let root = skill::root_ms(id, magic.sort, magic.represent, rank.numbers);
        let (hero, pos) = (target.id, target.hero.pos);
        let why = if self.hero.mp < mana {
            Some("need_mana")
        } else if !self.in_reach(target.hero.footing(&self.world), rank.distance) {
            Some("need_nearer")
        } else if self.ui.arena.fighting() || target.hero.effects.shackled {
            Some("soul_held")
        } else {
            self.cast_block(skill, magic)
                .or_else(|| self.cast_held(magic, now))
        };
        if let Some(why) = why {
            self.ui.refuse(why);
            return false;
        }
        if now < self.next_cast || now < self.ready_at(id) || self.hero.busy() {
            return false;
        }
        self.hero.mp -= mana;
        self.hero
            .cast(now, pos, action, root, &self.db, &mut self.model);
        self.cast_done(id, root, cooldown, now);
        self.send_cast(id, net::Aim::Role(net::Target::Hero(hero)));
        true
    }

    /// A spell cast at `now`, holding the hero for `root` ms.
    fn chanted(&mut self, now: f64, sort: u32, root: f64) {
        self.next_cast = now + skill::next_cast_ms(sort, root);
        self.next_swing = self.next_swing.max(now + root);
        self.status.cylinder.hold(now, now + root);
        self.ui.fought_at = now;
    }

    /// When a spell, or a potion's kind, may be used again.
    fn ready_at(&self, id: u32) -> f64 {
        self.cooldowns.get(&skill::wait(id)).copied().unwrap_or(0.0)
    }

    /// Holds the hero for `root` ms for spell `id`, cast at `now`, and starts its cooldown.
    fn cast_done(&mut self, id: u32, root: f64, cooldown: f64, now: f64) {
        let sort = self.ui.magics.get(&id).map_or(0, |magic| magic.sort);
        self.chanted(now, sort, root);
        let id = skill::wait(id);
        let cooldown = if self.gm.no_cooldowns { 0.0 } else { cooldown };
        self.cooldowns.insert(id, now + cooldown);
        self.ui.cast(id, now, self.next_cast.max(now + cooldown));
    }

    fn net_aim(&self, aim: Aim) -> Option<net::Aim> {
        match aim {
            Aim::Hero => Some(net::Aim::Me),
            Aim::Ground(at) => Some(net::Aim::Ground(at.to_array())),
            Aim::Role(target) => self.net_target(target).map(net::Aim::Role),
        }
    }

    fn can_cast(&self, known: skill::Skill, magic: &skill::Magic) -> bool {
        self.cast_block(known, magic).is_none()
    }

    /// Why the hero can't cast it as it stands, by its key in `text.toml`.
    fn cast_block(&self, known: skill::Skill, magic: &skill::Magic) -> Option<&'static str> {
        // Passive skills trigger automatically on attacks/hits, never manually cast.
        if magic.passive() {
            return Some("skill_passive");
        }
        if self.world.id.key() == "market" && !magic.market {
            return Some("not_in_market");
        }
        if matches!(magic.sort, skill::SPOOK_SORT | skill::WARCRY_SORT) {
            return (!self.hero.mounted).then_some("need_mounted");
        }
        let arrows = if magic.weapon == 500 {
            skill::arrows_per_cast(magic.represent, known.level)
        } else {
            0
        };
        if !magic.held(self.hands()) {
            return Some("need_weapon");
        }
        if skill::leaves_dagger(known.id) && self.ui.inv.next_dagger().is_none() {
            return Some("need_dagger");
        }
        let quiver = self.ui.available_arrows(&self.hero, arrows);
        let enough = arrows == 0 || quiver.is_some_and(|stack| stack.amount >= arrows);
        (!enough).then_some("need_arrows")
    }

    /// What keeps the hero from casting it for now.
    fn cast_held(&self, magic: &skill::Magic, now: f64) -> Option<&'static str> {
        if self.status.stunned(now) && !skill::frees(magic) {
            return Some("card_stunned");
        }
        (self.status.held(now) && !skill::harmless(magic)).then_some("card_disarmed")
    }

    fn hands(&self) -> impl Iterator<Item = u32> + use<> {
        self.ui.inv.hands()
    }

    /// The hero's spell and its level's numbers, in the form it has now.
    fn spell_rank(&self, id: u32) -> Option<(skill::Skill, &skill::Magic, &skill::Rank)> {
        let skill = *(self.hero.skills.iter()).find(|s| s.id == skill::base(id))?;
        let magic = self.ui.magics.get(&skill::form(id, self.status.epic))?;
        Some((skill, magic, magic.ranks.get(skill.level)?))
    }

    /// Where the server has an aim, in cells.
    fn aim_spot(&self, aim: Aim) -> Option<Vec2> {
        match aim {
            Aim::Role(target) => self.target_spot(target),
            Aim::Ground(at) => Some(at),
            Aim::Hero => Some(self.hero.footing(&self.world)),
        }
    }

    /// Where an aim is as drawn, in cells.
    fn aim_point(&self, aim: Aim) -> Option<Vec2> {
        if let Aim::Ground(at) = aim {
            return Some(at);
        }
        aim.point(&self.world, &self.hero, &self.monsters, &self.online.peers)
            .map(|(pos, _)| self.world.cell_at(pos))
    }

    fn aim_valid(&self, aim: Aim) -> bool {
        match aim {
            Aim::Role(target) => self.target_alive(target),
            Aim::Ground(_) | Aim::Hero => true,
        }
    }

    fn in_fan(&self, origin: Vec2, aim: Vec2, reach: i32, half: f32) -> Vec<Target> {
        rules::geo::in_fan(self.spans(), origin, aim, reach, half)
    }

    /// Casts the chosen spell once its aim is within reach, the hero free and the spell cool.
    fn cast_spell(&mut self, now: f64) {
        let Some((id, mut aim)) = self.spell else {
            return;
        };
        let id = skill::form(id, self.status.epic);
        let mut origin = self.world.cell_at(self.hero.pos);
        let (Some(spot), Some((skill, magic, rank))) = (self.aim_point(aim), self.spell_rank(id))
        else {
            self.spell = None;
            return;
        };
        if skill::directional(magic.sort) {
            if spot == origin {
                self.spell = None;
                return;
            }
            aim = Aim::Ground(spot);
        } else if skill::placed(magic) {
            let mut spot = skill::place(origin, spot, rank.distance);
            if magic.sort == skill::SET {
                spot = skill::set_at(origin, spot, |c| self.world.walkable(c));
            }
            aim = Aim::Ground(spot);
        }
        let (Some(aimed), Some(spot)) = (self.aim_spot(aim), self.aim_point(aim)) else {
            self.spell = None;
            return;
        };
        if !self.aim_valid(aim) || !self.can_cast(skill, magic) {
            self.spell = None;
            return;
        }
        let art = &rank.art;
        let Some((to, _)) = aim.point(&self.world, &self.hero, &self.monsters, &self.online.peers)
        else {
            return;
        };
        let flying = aim.target().is_some_and(|t| self.flies(t, now));
        let thrust = id == skill::EAGLE_EYE
            && skill::eagle_thrust(
                self.hands(),
                origin,
                aimed,
                matches!(aim, Aim::Ground(_)),
                flying,
            );
        let flight = if thrust {
            0.0
        } else {
            rank.flight_ms(magic.represent, to.distance(self.hero.pos))
        };
        let (mut action, mut cooldown) = (art.action, rank.cooldown);
        let mut root = skill::root_ms(id, magic.sort, magic.represent, rank.numbers);
        if magic.sort == skill::VORTEX {
            action = 0;
        }
        if thrust {
            action = rules::gear::thrust(self.model.stance());
        }
        if id == skill::WHIRLWIND_KICK_ID {
            cooldown = cooldown.max(1500.0);
        }
        let reach = if id == skill::EAGLE_EYE {
            skill::eagle_reach(self.hands(), rank.distance)
        } else {
            rank.distance
        };
        let mana = rank.mana;
        let (skill_level, range, times, step_secs) =
            (skill.level, rank.range, rank.times, rank.step_secs);
        let (impact, wound) = skill::impact(id, magic.sort, rank.numbers, flight);
        let duration =
            f64::from(step_secs) * 1000.0 * self.hero.tree.gifts(self.ui.worn_items()).buff_scale();
        let (represent, sort, weapon) = (magic.represent, magic.sort, magic.weapon);
        let any_way = skill::directional(sort) || skill::placed(magic);
        let airborne_fly = id == skill::FLY && self.hero.airborne() && !self.hero.displaced();
        let airborne_throw = id == skill::MORTAL_WOUND && self.hero.airborne();
        let airborne_dash = (matches!(sort, skill::BLADE_TEMPEST | skill::STEP)
            && !self.hero.mounted)
            .then(|| self.hero.below(&self.world))
            .flatten();
        if let Some(at) = airborne_dash {
            origin = at;
        }
        let near = if airborne_throw {
            rules::geo::within(aimed, origin, reach)
        } else {
            self.in_reach(aimed, reach)
        };
        let moving_cast = skill::casts_while_moving(id);
        let busy = if moving_cast {
            self.hero.busy_in_place()
        } else {
            self.hero.busy()
        };
        if (!any_way && !near)
            || (busy && !airborne_throw && !airborne_fly && airborne_dash.is_none())
            || now < self.next_cast
            || self.cast_held(magic, now).is_some()
            || now < self.ready_at(id)
        {
            return;
        }
        // A step that would leave the hero in place isn't spent.
        if matches!(sort, skill::BLADE_TEMPEST | skill::STEP)
            && self.world.dash(origin, spot, reach).0.distance(origin) < skill::LEAST_DASH
        {
            self.spell = None;
            self.ui.refuse("no_way");
            return;
        }
        let sound = if thrust {
            "sound/WildSword.wav".into()
        } else {
            art.caster_sound.clone()
        };
        let release_sound = art.sound.clone();
        let attacker_fx = art.caster_effect.clone();
        self.spell = None;
        if matches!(sort, skill::SPOOK_SORT | skill::WARCRY_SORT) {
            let Some(net_aim) = self.net_aim(aim).filter(|_| self.hero.mounted) else {
                return;
            };
            self.send_cast(id, net_aim);
            // CHero::TryBrowbeatAll / CHero::BrowbeatSingle play emotion 701 (0x2bd) and "ride_suck".
            self.hero
                .cast(now, to, 701, root, &self.db, &mut self.model);
            let or = |own: String, other: &str| if own.is_empty() { other.into() } else { own };
            self.hit_fx.push((None, or(attacker_fx, "ride_suck"), now));
            self.sound.play(&self.vfs, &or(release_sound, &sound));
            self.cast_done(id, root, cooldown, now);
            return;
        }
        if self.hero.mp < mana {
            return;
        }
        if skill::dismounts_on_cast(id, sort) || self.ui.inv.crop().is_none() {
            self.fight_off(now);
        }
        let ranged = matches!(represent, skill::VOLLEY | skill::FAN_ARROWS);
        let mut shots = match (represent, aim.target()) {
            (skill::VOLLEY, Some(target)) => vec![target; skill::volley_shots(skill_level)],
            (skill::FAN_ARROWS, _) if sort == skill::FAN => self.in_fan(origin, spot, reach, 120.0),
            _ => Vec::new(),
        };
        let quiver = match weapon {
            _ if !ranged => None,
            rules::gear::KNIFE => self.knife().map(|id| (id, stack(id, u32::MAX))),
            _ if represent == skill::FAN_ARROWS => {
                let want = shots.len().max(1) as u32;
                self.bow().zip(self.ui.ready_arrows_up_to(&self.hero, want))
            }
            _ => {
                let need = skill::arrows_per_cast(represent, skill_level);
                self.bow().zip(self.ui.ready_arrows(&self.hero, need))
            }
        };
        if ranged {
            let Some((_, ammo)) = quiver else { return };
            if represent == skill::FAN_ARROWS {
                shots.truncate(ammo.amount as usize);
            }
        }
        if represent == skill::STAR_SHOT {
            if self.ui.ready_arrows(&self.hero, 1).is_none() {
                return;
            }
            self.ui.inv.spend_arrow();
        }
        let net_aim = self.net_aim(aim);
        if let Some(at) = airborne_dash {
            self.send_cut_jump(at);
            self.hero.cut_jump(at, now);
        }
        if let Some(net_aim) = net_aim {
            self.send_cast_from(id, net_aim, origin);
        }
        self.hero.mp -= mana;
        // As `fight.rs` has it.
        let until = now + duration;
        let ends = match (id, sort) {
            (_, skill::FLURRY) => {
                self.hero.flurry_until = until;
                Some(until)
            }
            (_, skill::OBLIVION) => {
                (self.hero.haste_until, self.hero.haste_scale) = (until, 1.5);
                self.status.oblivion_until = until;
                self.sound.play(&self.vfs, "sound/wuseng-ballline.wav");
                Some(until)
            }
            (skill::SUPER_CYCLONE, _) => {
                (self.hero.haste_until, self.hero.haste_scale) = (until, 1.5);
                Some(until)
            }
            (skill::SUPERMAN, _) => Some(until),
            (skill::FATAL_STRIKE, _) => {
                self.status.fatal_strike_until = until;
                (self.fatal_kills, self.fatal_fade) = (0, 0.0);
                self.fatal_struck.clear();
                self.status.tripled = 0;
                Some(until)
            }
            (skill::FLY, _) => {
                self.pending_booth = None;
                self.hero.fly_until = until;
                Some(until)
            }
            (_, skill::VORTEX) => {
                let pulses = f64::from(times.max(1)) * f64::from(step_secs.max(1));
                self.hero.stop_gesture(now);
                self.hero.vortex_until = now + pulses * 1000.0;
                self.hit_fx.push((None, "cyclonehand".into(), now));
                Some(self.hero.vortex_until)
            }
            _ => None,
        };
        if let Some(until) = ends {
            let start = now;
            self.status.ult = Some(Ult { id, start, until });
            self.status.epic = rules::gear::epic_family(id);
            self.wield_epic();
        }

        let way = if skill::stabs_back(id) {
            let (hero, peers) = (&self.hero, &self.online.peers);
            let way = daggers::pounce_way(&self.world, hero, &self.monsters, peers, origin, aim);
            self.pounced.extend(way.map(|way| way.0));
            if let Some(foe) = aim.target() {
                let speed = self.hero.tree.gifts(self.ui.worn_items()).swing_scale();
                let (gap, _) = skill::swing_timing(speed, now < self.hero.haste_until);
                self.next_swing = self.next_swing.max(now + skill::POUNCE_LANDS_MS + gap);
                self.leaps_to_back(self.online.id, foe, id, now);
            }
            way
        } else {
            let ground = |c| self.world.what(c);
            let mounted = self.hero.mounted;
            skill::way((sort, reach), (origin, spot), mounted, ground)
        };
        if id == skill::SHADOW_STEP {
            let pose = self.hero.pose(now, &mut self.model, &self.db);
            let pose = over_cell(pose, self.hero.cell, &self.world);
            let still = Still::Shadow(self.hero.leap(now));
            self.puffs.push((SMOKE, raised(&pose), now));
            self.combo_images
                .push((self.online.id, pose, now, duration, still));
            cooldown = skill::STEP_BACK_MS;
            self.status.shadow = Some((self.world.id, origin.to_array()));
            self.status.give_buff(id, 0, until);
        }

        // Compute dash/drag destination before moving hero.
        let hero_start = (self.hero.pos, self.hero.lift());
        let mut dest = None;
        // A cast on the move faces its aim without turning the hero, so take it now.
        let look = moving_cast.then(|| role::facing(to - self.hero.pos));
        let (hero, db) = (&mut self.hero, &self.db);
        let ms = if let Some(way) = way {
            dest = Some(way.0);
            let mut ahead = to;
            if id == skill::FLAME_STEP {
                hero.blink(&self.world, way.0, now);
                self.online.stands(way.0);
                ahead += to - hero_start.0;
            }
            let ms = hero.dash(now, ahead, way, action, db, &mut self.model);
            root = root.max(f64::from(ms));
            hero.whirl = (sort == skill::DRAGON_WHIRL).then_some(now);
            ms
        } else if action == 0 {
            0.0
        } else if moving_cast && hero.is_moving() {
            hero.cast_overlay(now, look.unwrap_or_default(), action, db, &mut self.model)
        } else {
            hero.cast(now, to, action, root, db, &mut self.model)
        };
        // Read the facing only after cast/dash has turned the hero toward the aim; read before,
        // it is the last cast's direction and the effect plays the wrong way.
        let cast_facing = look.unwrap_or_else(|| self.hero.facing());
        if sort == skill::MORTAL_DRAG {
            let far = skill::DRAG_PACES as f32;
            dest = Some(self.walkable_line(origin, origin - spot, far));
        }

        self.cast_done(id, root, cooldown, now);
        if action > 0 {
            self.sound
                .action(&self.vfs, self.hero.body, self.model.stance(), action);
        }
        let begins = if sort == skill::VORTEX {
            "sound/stormbegin.wav"
        } else {
            &sound
        };
        self.sound.play(&self.vfs, begins);
        if id == skill::SUPER_TWOFOLD {
            let clash = &self.ui.magics[&id].ranks[skill_level].art.sound;
            (self.sound).later(&self.vfs, clash, skill::SUPER_TWOFOLD_CLASH_MS, false);
        }

        let land = now + impact;
        let mut arrows = Vec::new();
        if let Some((bow, quiver)) = quiver {
            let volley = represent == skill::VOLLEY;
            let count = shots.len();
            let knife = weapon == rules::gear::KNIFE;
            let draw = match id {
                skill::MORTAL_WOUND if airborne_throw => 0.0,
                skill::MORTAL_WOUND => skill::THROW_MS,
                _ => skill::DRAW_MS,
            };
            let gap = if volley { skill::VOLLEY_GAP_MS } else { 0.0 };
            for (k, &target) in shots.iter().enumerate() {
                let origin = self.projectile_origin(now + draw.min(ms as f64), knife, action);
                let release = now + draw + k as f64 * gap;
                arrows.push(self.arrow(target, (bow, quiver.id), origin, release, action));
            }
            let spent = if represent == skill::FAN_ARROWS {
                count as u32
            } else {
                skill::arrows_per_cast(represent, skill_level)
            };
            if volley && !knife {
                self.loose_held(u32::MAX);
                self.held_arrows = Some(stack(quiver.id, spent));
            } else if !knife {
                for _ in 0..spent {
                    self.ui.inv.spend_arrow();
                }
            }
            if shots.is_empty() {
                self.sound.play(&self.vfs, &release_sound);
            }
        }

        // Blackbeard's Rage chains pistol shots across up to 3..5 targets (`MagicEffect.ini`).
        if sort == skill::BLACKBEARDS_RAGE
            && let Some(first) = aim.target()
        {
            let more = [2, 2, 3, 3, 4][skill_level.min(4)];
            let mut chain = vec![first];
            if let Some(centre) = self.aim_point(aim) {
                chain.extend(self.around(centre, range, more, Some(first)));
            }
            let from = (self.hero.pos, self.hero.lift());
            self.chain_bolts((id, skill_level), from, chain, now);
            return;
        }

        let pulses = match (id, sort) {
            (skill::TWOFOLD | skill::SUPER_TWOFOLD, _) => skill::twofold_blows(id, spot - origin).0,
            (_, skill::DANCE) => times.max(1),
            (_, skill::STORM) => skill::STORM_PULSES,
            (_, skill::VORTEX) => times.max(1),
            _ => 1,
        };
        self.casts.push(Cast {
            facing: cast_facing,
            flight,
            land,
            wound: land + wound,
            targets: ranged.then(Vec::new),
            arrows,
            thrust,
            pulses,
            pulse_at: match sort {
                skill::VORTEX => f64::INFINITY,
                skill::CROSS => land,
                _ => now,
            },
            dest,
            ..Cast::new(id, skill_level, aim, hero_start, now)
        });
    }

    /// Shoots from `from` at the first of `chain`, and on from each to the next as it lands
    /// (representation 109).
    fn chain_bolts(
        &mut self,
        (id, level): (u32, usize),
        mut from: (Vec2, f32),
        chain: Vec<Target>,
        now: f64,
    ) {
        let represent = self.ui.magics[&id].represent;
        let mut start = now;
        for target in chain {
            let Some(at) = self.target_point(target) else {
                continue;
            };
            let delta = at.0 - from.0;
            let rank = &self.ui.magics[&id].ranks[level];
            let flight = rank.flight_ms(represent, delta.length());
            self.casts.push(Cast {
                facing: role::facing(delta),
                flight,
                land: start + flight,
                wound: start + flight,
                bolt: true,
                ..Cast::new(id, level, Aim::Role(target), from, start)
            });
            from = at;
            start += flight;
        }
    }

    /// Kinetic Spark, if it carries a knife that hit on to those near.
    fn spark(&mut self, hit: Target, now: f64) {
        let known = (self.hero.skills.iter())
            .find(|s| self.ui.magics[&s.id].sort == skill::SPARK)
            .and_then(|s| self.spell_rank(s.id));
        let (Some((skill, _, rank)), Some(centre)) = (known, self.aim_point(Aim::Role(hit))) else {
            return;
        };
        let chance = rank.percent;
        let near = self.around(centre, rank.range, rank.times as usize, Some(hit));
        if self.rng.below(100) < chance
            && let Some(from) = self.target_point(hit)
        {
            self.chain_bolts((skill.id, skill.level), from, near, now);
        }
    }

    /// Lets up to `count` held volley arrows leave the quiver.
    fn loose_held(&mut self, count: u32) {
        let Some(held) = &mut self.held_arrows else {
            return;
        };
        for _ in 0..count.min(held.amount) {
            self.ui.inv.spend_arrow();
        }
        held.amount = held.amount.saturating_sub(count);
        if held.amount == 0 {
            self.held_arrows = None;
        }
    }

    /// One the hero is about to shoot or throw with `action`.
    fn arrow(
        &mut self,
        target: Target,
        (weapon, ammo): (u32, u32),
        origin: Vec2,
        release: f64,
        action: u32,
    ) -> Arrow {
        Arrow {
            aim: Aim::Role(target),
            art: self.effects.arrow(weapon, ammo),
            from: self.hero.pos,
            origin,
            release,
            launched: false,
            knife: weapon / 1000 == rules::gear::KNIFE,
            dagger: None,
            action,
        }
    }

    /// Lets an arrow go, from where the hero is by now if it `moved`.
    fn launch(&mut self, arrow: &mut Arrow, moved: bool, now: f64) {
        if moved {
            arrow.origin = self.projectile_origin(now, arrow.knife, arrow.action);
            arrow.from = self.hero.pos;
        }
        arrow.launched = true;
        if let Some(path) = &arrow.art.sound {
            self.sound.impact(&self.vfs, path, now);
        }
    }

    fn projectile_origin(&mut self, at: f64, knife: bool, action: u32) -> Vec2 {
        let pose = self.hero.pose(at, &mut self.model, &self.db);
        // Dual-knife clip 676/402 throws from the left hand; 401 and 403 throw from the right.
        let right = self.ui.inv.worn(Gear::Right);
        let left = !knife
            || (self.model.stance() == 676 && action == 402)
            || right.is_none_or(|id| id / 1000 != rules::gear::KNIFE);
        self.model
            .weapon_grip(&pose, left)
            .unwrap_or_else(|| pose.feet - Vec2::new(0.0, pose.lift + 60.0))
    }

    /// Blade Flurry strikes each as its front gets there.
    fn flurry_hits(&mut self, c: usize, now: f64, reach: i32) {
        let cast = &self.casts[c];
        if cast.wounded {
            return;
        }
        let rank = &self.ui.magics[&cast.id].ranks[cast.level];
        let age = cast.ground_age(rank, now);
        let front = skill::flurry_front(age);
        let back = cast.front;
        if front < 0.0 || front <= back {
            return;
        }
        let from = cast.from;
        let origin = self.world.cell_at(from);
        let hits: Vec<_> = self
            .hostiles(self.spell_guards)
            .filter(|&(hit, _, pos)| {
                let distance = ((pos - from) * Vec2::new(1.0, 2.0)).length();
                rules::geo::within(self.world.cell_at(pos), origin, reach)
                    && back < distance
                    && distance <= front
                    && !cast.has_struck(hit)
            })
            .take(28 - cast.struck.len())
            .map(|(hit, _, _)| hit)
            .collect();
        if back < 0.0 {
            self.sound.impact(&self.vfs, &rank.art.sound, now);
        }
        self.casts[c].front = front;
        self.casts[c].strike(hits, now);
        let reach = rules::geo::front(Vec2::X * rules::geo::edge(reach));
        if front >= reach.min(skill::FLURRY_RADIUS) {
            self.casts[c].finish(now);
        }
    }

    /// The blades cast `c` threw at `pulse_at` strike each they touch, once. Says whether they
    /// are gone.
    fn blade_hits(&mut self, c: usize, now: f64) -> bool {
        let cast = &self.casts[c];
        let magic = &self.ui.magics[&cast.id];
        let (sort, rank) = (magic.sort, &magic.ranks[cast.level]);
        let Some(blades) = skill::blades(sort, rank.distance, rank.range) else {
            return true;
        };
        let blades = blades.back_to((self.hero.pos - cast.from) * GROUND);
        let from = if blades.held() {
            self.hero.pos
        } else {
            cast.from
        };
        let start = cast.pulse_at;
        let (after, age) = (f64::from(cast.front.max(0.0)), now - start);
        let toward = -cast.forward_angle().to_radians();
        let part = start + blades.part(age);
        let met = |hit| (cast.struck.iter()).any(|&(t, at)| t == Some(hit) && at >= part);
        let reaches = skill::reaches_up(magic);
        let count = cast.struck.iter().filter(|s| s.1 >= part).count();
        let mut hits: Vec<_> = (self.hostiles(self.spell_guards))
            .map(|(hit, _, pos)| (hit, (pos - from) * GROUND))
            .filter(|&(hit, off)| {
                (reaches || !self.flies(hit, now))
                    && !met(hit)
                    && blades.touch(toward, off, after, age)
            })
            .collect();
        hits.sort_by(|a, b| a.1.length_squared().total_cmp(&b.1.length_squared()));
        hits.truncate(blades.most().saturating_sub(count));
        let hits = hits.into_iter().map(|(hit, _)| hit).collect();
        self.casts[c].front = age as f32;
        self.casts[c].strike(hits, now);
        age >= blades.ms()
    }

    /// Shuriken Vortex (`6010`): each pulse stops the hero for a moment (`ActOfAttacker=913` under
    /// forced `912` spin) as the shuriken ring goes out, striking targets as it reaches them.
    fn vortex_hits(&mut self, c: usize, now: f64, gap: f64) {
        if self.casts[c].wounded {
            return;
        }
        if self.casts[c].front < 0.0 {
            if now < self.casts[c].land {
                return;
            }
            if !self.hero.vortex(now) {
                self.casts[c].finish(now);
                return;
            }
            if now >= self.casts[c].land + gap {
                let missed = ((now - self.casts[c].land) / gap) as u32;
                let cast = &mut self.casts[c];
                if missed >= cast.pulses {
                    cast.finish(now);
                    return;
                }
                cast.pulses -= missed;
                let skipped = f64::from(missed) * gap;
                cast.land += skipped;
                cast.wound += skipped;
                if cast.land >= self.hero.vortex_until {
                    cast.finish(now);
                    return;
                }
            }
            let cast = &mut self.casts[c];
            let art = &self.ui.magics[&cast.id].ranks[cast.level].art;
            self.sound.play(&self.vfs, &art.caster_sound);
            (cast.from, cast.lift) = (self.hero.pos, self.hero.lift());
            cast.pulse_at = now;
            cast.front = 0.0;
            let throw = self.ui.magics[&cast.id].ranks[cast.level].times.max(1) - cast.pulses;
            cast.turn(skill::vortex_turn(self.online.id, throw));
            cast.struck.retain(|&(_, at)| now - at < 1500.0);
            let (action, from) = (art.action, cast.from);
            let onward = self.hero.onward();
            self.hero.cast(
                now,
                from,
                action,
                skill::VORTEX_HOLD_MS,
                &self.db,
                &mut self.model,
            );
            if let Some((to, travel)) = onward {
                self.hero.travel_to(to, travel);
            }
        }
        if self.blade_hits(c, now) {
            let cast = &mut self.casts[c];
            if cast.pulses > 1 && cast.land + gap < self.hero.vortex_until {
                cast.pulse_again(gap);
                cast.front = -1.0;
            } else {
                cast.finish(now);
            }
        }
    }

    /// FastBlade (`1045`) and ScentSword (`1046`): strike each in the line as it is cast, right as
    /// the art gets to it: FastBlade's beams erupt from the ground, ScentSword's swords drop first.
    fn line_hits(&mut self, c: usize, now: f64, reach: i32) {
        let cast = &self.casts[c];
        if cast.wounded {
            return;
        }
        let Some(aim_c) = self.aim_point(cast.aim) else {
            self.casts[c].finish(now);
            return;
        };
        let (id, level, from, start) = (cast.id, cast.level, cast.from, cast.start);
        let sort = self.ui.magics[&id].sort;
        let rank = &self.ui.magics[&id].ranks[level];
        let art = &rank.art;
        // A skill shot leaves as its chant ends.
        let (leaves, impact_ms, width) = match sort {
            skill::SKILL_SHOT => (cast.land, 0.0, skill::SHOT_WIDTH),
            _ => (start, skill::LINE_IMPACT_MS, skill::LINE_WIDTH),
        };
        let age = now - leaves;
        if age < 0.0 {
            return;
        }
        let start_c = self.world.cell_at(from);
        let reach = reach as f32;
        let front = |along: f32| match sort {
            skill::SKILL_SHOT => f64::from(along) * skill::SHOT_CELL_MS,
            _ => skill::line_front_ms(along, reach),
        };
        if self.casts[c].targets.is_none() {
            let sound = art.sound.clone();
            self.sound.impact(&self.vfs, &sound, now);
            self.casts[c].line = self.in_line(start_c, aim_c, reach, width);
            self.casts[c].targets = Some(Vec::new());
        }
        let cast = &self.casts[c];
        let ready: Vec<_> = (cast.line.iter())
            .filter(|&&(t, along)| age >= front(along) + impact_ms && !cast.has_struck(t))
            .map(|&(t, _)| t)
            .filter(|&t| self.target_hostile(t, self.spell_guards))
            .collect();
        self.casts[c].strike(ready, now);
        if age >= front(reach) + impact_ms + 50.0 {
            self.casts[c].finish(now);
        }
    }

    /// Bloody Scythe and Mortal Drag: puts each hero's blade where it cuts, and swings what a hook
    /// of ours holds.
    fn hold_scythes(&mut self, now: f64) {
        self.hero.tip = None;
        for p in &mut self.online.peers {
            p.hero.tip = None;
        }
        for c in 0..self.casts.len() {
            let cast = &self.casts[c];
            let magic = &self.ui.magics[&cast.id];
            let blades = matches!(magic.sort, skill::REAP | skill::MORTAL_DRAG)
                .then(|| skill::blades(magic.sort, magic.ranks[cast.level].distance, 0))
                .flatten();
            let by = cast.replay.filter(|&id| id != self.online.id);
            let hero = match by {
                Some(id) => self.peer(id).map(|p| &p.hero),
                None => Some(&self.hero),
            };
            let (Some(blades), Some(hero)) = (blades, hero) else {
                continue;
            };
            let at = hero.pos;
            let age = now - cast.start;
            let toward = -cast.forward_angle().to_radians();
            // It comes to its place out of the motion before, and goes on into the one after.
            let ease = |from: f64, ms: f64| smoothstep(0.0, ms as f32, (age - from) as f32);
            let (tip, sure) = match blades {
                skill::Blades::Hook(reach) => {
                    let hooked = cast.struck.first().and_then(|&(target, _)| {
                        let at = |target| Some(self.target_point(target)?.0);
                        Some((target, target.map_or(Some(self.hero.pos), at)?))
                    });
                    let held = hooked.map(|(_, pos)| (pos - at) * GROUND);
                    let out = Vec2::from_angle(toward) * skill::hook_tip(reach, age);
                    let t = (age - skill::DRAG_PULL_MS) / skill::DRAG_SWING_MS;
                    if t < 0.0 {
                        (held.unwrap_or(out), ease(skill::BLADE_FRAME_MS, 60.0))
                    } else {
                        let from = cast.drawn.unwrap_or(held.unwrap_or(out));
                        let back =
                            Vec2::from_angle(toward) * -(skill::DRAG_PACES as f32 * skill::CELL);
                        let moved = hooked.filter(|&(target, _)| match target {
                            Some(Target::Monster(i)) => {
                                let m = &self.monsters[i];
                                m.alive() && !m.kind.immovable()
                            }
                            _ => true,
                        });
                        let first = cast.drawn.is_none();
                        let pull = moved.and_then(|m| m.0);
                        let pull = pull.filter(|_| first && cast.replay.is_none());
                        let dest = cast.dest;
                        self.casts[c].drawn = Some(from);
                        if let (Some(Target::Monster(i)), Some(to)) = (pull, dest) {
                            let (drag, vfs, db) = (Displacement::Drag, &self.vfs, &self.db);
                            let to = rules::geo::cell(to);
                            self.monsters[i].displace(now, to, drag, Some(at), vfs, db);
                        }
                        let end = skill::DRAG_PULL_MS + skill::DRAG_SWING_MS;
                        let tip = moved
                            .filter(|_| t < 1.0)
                            .map(|(_, pos)| (pos - at) * GROUND)
                            .unwrap_or_else(|| skill::swing(from, back, t.min(1.0) as f32));
                        (tip, 1.0 - ease(end, 80.0))
                    }
                }
                _ => {
                    let sure = ease(0.0, 50.0) * (1.0 - ease(blades.ms(), 80.0));
                    (skill::whirl_tip(toward, age), sure)
                }
            };
            if sure > 0.0 {
                let hero = match by {
                    Some(id) => self.online.peer_mut(id).map(|p| &mut p.hero),
                    None => Some(&mut self.hero),
                };
                if let Some(hero) = hero {
                    hero.tip = Some((tip, sure));
                }
            }
        }
    }

    fn spells_land(&mut self, now: f64) {
        self.hold_scythes(now);
        // `CMagicEffect::TryEarthQuake` shakes only the caster's own view.
        let me = self.online.id;
        let shake = |at: f64| -> f32 {
            if !self.ui.prefs.shake {
                return 0.;
            }
            self.casts
                .iter()
                .filter(|c| c.replay.is_none_or(|by| by == me))
                .map(|c| {
                    let magic = &self.ui.magics[&c.id];
                    if magic.ranks[c.level].art.quake > 0 {
                        quake(at - c.start - c.flight, magic.shake)
                    } else {
                        0.0
                    }
                })
                .sum()
        };
        // The vertical blur is the view's travel over one 60 Hz frame.
        let [here, before] = [now, now - 1000.0 / 60.0].map(shake);
        (self.shake, self.shake_blur) = (here, (here - before).abs());
        self.hero.spin = None;
        for c in 0..self.casts.len() {
            let cast = &self.casts[c];
            if let Some(by) = cast.replay {
                let magic = &self.ui.magics[&cast.id];
                let rank = &magic.ranks[cast.level];
                let age = now - cast.start - rank.intone - cast.flight;
                if magic.sort == skill::VORTEX {
                    let gap = f64::from(rank.step_secs.max(1)) * 1000.0;
                    let first = gap * 0.5;
                    if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == by) {
                        p.hero.spin = Some(vortex_spin(by, age - first, gap));
                        if age >= first && age < f64::from(rank.times.max(1)) * gap {
                            let pulse_at = cast.start + first + ((age - first) / gap).floor() * gap;
                            let cast = &mut self.casts[c];
                            if !cast.pulse_at.is_finite() || pulse_at > cast.pulse_at {
                                cast.from = p.hero.pos;
                                cast.lift = p.hero.lift();
                                cast.pulse_at = pulse_at;
                                let throw = ((age - first) / gap) as u32;
                                cast.turn(skill::vortex_turn(by, throw));
                            }
                        }
                    }
                }
                // Arrows not yet released leave from where the archer is now.
                if self.casts[c].arrows.iter().any(|a| now < a.release)
                    && let Some(p) = self.online.peers.iter_mut().find(|p| p.id == by)
                {
                    let pose = p.hero.pose(now, &mut p.model, &self.db);
                    for arrow in self.casts[c].arrows.iter_mut().filter(|a| now < a.release) {
                        let grip = p.model.weapon_grip(&pose, !arrow.knife);
                        (arrow.from, arrow.origin) = (
                            p.hero.pos,
                            grip.unwrap_or(p.hero.pos - Vec2::Y * (pose.lift + 60.0)),
                        );
                    }
                }
                continue;
            }
            if cast.wounded {
                continue;
            }
            let (id, level, aim, from, dest) =
                (cast.id, cast.level, cast.aim, cast.from, cast.dest);
            let (land, wound) = (cast.land, cast.wound);
            let Some(magic) = self.ui.magics.get(&id) else {
                continue;
            };
            let rank = &magic.ranks[level];
            let (sort, power, reach, share) =
                (magic.sort, rank.power, rank.range, rank.weapon_share());
            if sort == skill::VORTEX {
                let gap = f64::from(rank.step_secs.max(1)) * 1000.0;
                let throw = rank.times.max(1) - cast.pulses;
                let age = f64::from(throw) * gap + now - cast.land;
                self.hero.spin = Some(vortex_spin(self.online.id, age, gap));
                self.vortex_hits(c, now, gap);
                continue;
            }
            let blown = [
                skill::WAVE,
                skill::RADIANT_PALM,
                skill::REAP,
                skill::MORTAL_DRAG,
                skill::DRAGON_WHIRL,
                skill::CROSS,
            ];
            if blown.contains(&sort) {
                if now >= self.casts[c].pulse_at {
                    if self.casts[c].front < 0.0 {
                        let sound = rank.art.sound.clone();
                        self.sound.impact(&self.vfs, &sound, now);
                    }
                    if self.blade_hits(c, now) {
                        self.casts[c].finish(now);
                    }
                }
                continue;
            }
            if sort == skill::FLURRY {
                self.flurry_hits(c, now, reach);
                continue;
            }
            // Whom these reach the server says.
            if skill::untold(sort) {
                if now >= land {
                    self.casts[c].finish(now);
                }
                continue;
            }
            if matches!(sort, skill::LINE | skill::SKILL_SHOT) {
                let reach = match sort {
                    skill::SKILL_SHOT => rank.distance,
                    _ => reach.max(4),
                };
                self.line_hits(c, now, reach);
                continue;
            }
            let pulse_delay = rank.trace_delay;
            let (chance, secs, times) = (rank.percent, rank.step_secs, rank.times);
            let step = f64::from(secs) * 1000.0;
            let sound = rank.art.sound.clone();
            let volley = magic.represent == skill::VOLLEY;
            for mut arrow in std::mem::take(&mut self.casts[c].arrows) {
                let Some(target) = arrow.aim.target() else {
                    continue;
                };
                let Some((pos, lift)) = self.target_point(target) else {
                    if volley && !arrow.launched {
                        self.loose_held(1);
                    }
                    continue;
                };
                if now >= arrow.release && !arrow.launched {
                    let moved = id == skill::MORTAL_WOUND || arrow.from != self.hero.pos;
                    if moved {
                        arrow.release = now;
                    }
                    self.launch(&mut arrow, moved, now);
                    if volley {
                        self.loose_held(1);
                    }
                }
                if !arrow.launched || arrow.flight(arrow_destination(pos, lift), now).1 < 1.0 {
                    self.casts[c].arrows.push(arrow);
                    continue;
                }
                if !arrow.knife {
                    self.casts[c].struck.push((Some(target), now));
                }
                self.sound.impact(&self.vfs, &sound, now);
                if arrow.knife && self.target_alive(target) {
                    self.spark(target, now);
                }
            }
            if self.casts[c].targets.is_none() && now >= land {
                let bolt = self.casts[c].bolt;
                let direct = || {
                    let alive = |&target: &Target| self.target_alive(target);
                    aim.target().filter(alive).into_iter().collect()
                };
                let around = |centre| self.around(centre, reach, 28, None);
                let line = |at, reach, width| {
                    let line = self.in_line(self.world.cell_at(from), at, reach, width);
                    line.into_iter().map(|(t, _)| t).collect()
                };
                let struck: Vec<Target> = match (sort, self.aim_point(aim)) {
                    _ if bolt => direct(),
                    (skill::DANCE, Some(aim_c)) => {
                        let wave = times.max(1).saturating_sub(self.casts[c].pulses);
                        let from = self.world.cell_at(from);
                        let dir = (aim_c - from).normalize_or_zero();
                        let middle = skill::dance_wave(from, aim_c, wave);
                        let cut = skill::DANCE_CUT;
                        let mut cut = rules::geo::in_oval(self.spans(), middle, dir, cut);
                        let met = &self.casts[c].struck;
                        cut.retain(|&target| met.iter().all(|&(t, _)| t != Some(target)));
                        cut
                    }
                    (skill::AREA | skill::WHIRLWIND_KICK, _) if aim == Aim::Hero => {
                        around(self.world.cell_at(from))
                    }
                    (
                        skill::AREA | skill::STORM | skill::CHARGING_VORTEX | skill::CANNON_BARRAGE,
                        Some(centre),
                    ) => around(centre),
                    (skill::GALE_BOMB, Some(centre)) => self.around(centre, reach, 3, None),
                    (skill::BLADE_TEMPEST, Some(aim_c)) => {
                        let start = self.world.cell_at(from);
                        let dashed = dest.map_or(0.0, |end| end.distance(start));
                        line(aim_c, dashed + skill::TEMPEST_REACH, skill::TEMPEST_WIDTH)
                    }
                    (skill::FOG, Some(centre)) => {
                        let mut targets = around(centre);
                        targets.retain(|target| {
                            matches!(target, Target::Peer(_)) || self.rng.below(100) < chance
                        });
                        targets
                    }
                    (_, Some(_)) => direct(),
                    _ => Vec::new(),
                };
                let targets: Vec<Option<Target>> = match sort {
                    // One with a reach is for the hero and its team.
                    skill::HEAL | skill::STATUS if reach > 0 => {
                        let centre = self.world.cell_at(from);
                        let mates = self.online.peers.iter().filter(|p| {
                            self.ui.teammate(p.id)
                                && !p.hero.dead()
                                && rules::geo::within(self.world.cell_at(p.hero.pos), centre, reach)
                        });
                        let mates = mates.map(|p| Some(Target::Peer(p.id)));
                        std::iter::once(None).chain(mates).collect()
                    }
                    // It helps the one it is cast on, or the hero.
                    skill::HEAL | skill::SERENITY | skill::STATUS if !bolt => vec![aim.target()],
                    _ if id == skill::PRAY => vec![aim.target()],
                    skill::SHIELD_BLOCK | skill::OBLIVION if !bolt => vec![None],
                    _ => struck.into_iter().map(Some).collect(),
                };
                let twofold = matches!(id, skill::TWOFOLD | skill::SUPER_TWOFOLD);
                let first = !twofold || self.casts[c].struck.is_empty();
                if !self.casts[c].thrust && id != skill::SUPER_TWOFOLD {
                    self.sound.impact(&self.vfs, &sound, now);
                }
                if !self.casts[c].missed && first {
                    // CMagicEffectMultiHit::ProcessTarget replays target hit FX on each blow.
                    let blows = if sort == skill::WHIRLWIND_KICK {
                        Monster::kick_times(land)
                    } else {
                        vec![land]
                    };
                    for at in blows {
                        let struck = targets.iter().map(|&t| (t, at));
                        self.casts[c].struck.extend(struck);
                    }
                }
                self.casts[c].targets = Some(targets);
            }
            if now < wound || !self.casts[c].arrows.is_empty() {
                continue;
            }
            self.casts[c].wounded = true;
            for target in self.casts[c].targets.take().unwrap_or_default() {
                match (target, sort) {
                    (None, skill::STATUS) if id == skill::AZURE_SHIELD => {
                        self.status.cleanse();
                        let shield = self.hero.stats(self.ui.worn_items()).magic(power);
                        self.status.shield(shield, now + step, true, now);
                    }
                    (None, skill::STATUS) if id == skill::ROAR => {
                        let share = share.unwrap_or(power);
                        self.status.give_buff(id, share, now + step);
                    }
                    (None, skill::STATUS | skill::OBLIVION | skill::SHIELD_BLOCK) => {}
                    (None, skill::SERENITY) => self.status.cleanse(),
                    (None, _) if id == skill::PRAY => self.status.give_buff(id, 0, now + step),
                    (None, _) => {
                        let s = self.hero.stats(self.ui.worn_items());
                        self.hero.hp = self.hero.hp.saturating_add(s.magic(power)).min(s.max_hp);
                    }
                    (Some(Target::Peer(peer)), sort) => {
                        if let Some(p) = self.peer(peer)
                            && !p.hero.dead()
                            && sort == skill::BLADE_TEMPEST
                        {
                            self.ready_eagle_eye(now);
                        }
                    }
                    (Some(Target::Monster(i)), sort) if self.monsters[i].alive() => match sort {
                        skill::STATUS => {}
                        skill::FOG => {
                            self.monsters[i].poison = Some(Poison {
                                share: share.unwrap_or(0),
                                every: step,
                                next: now + step,
                                left: times,
                            });
                        }
                        _ => self.apply_post_hit(i, sort, (from, aim), now),
                    },
                    (Some(_), _) => {}
                }
            }
            let cast = &mut self.casts[c];
            if cast.pulses > 1 {
                let gap = match (id, sort) {
                    (skill::TWOFOLD | skill::SUPER_TWOFOLD, _) => {
                        skill::twofold_blows(id, Vec2::ZERO).1
                    }
                    (_, skill::DANCE) => pulse_delay,
                    _ => skill::STORM_PULSE_MS,
                };
                cast.pulse_again(gap);
                cast.targets = None;
                cast.wounded = false;
            }
        }
        // Done once its effects have played, or a while after where they can't be seen.
        self.casts.retain(|c| !c.wounded || now < c.wound + 5000.0);
        let held = |c: &Cast| c.replay.is_none() && c.arrows.iter().any(|a| !a.launched);
        if !self.casts.iter().any(held) {
            self.loose_held(u32::MAX);
        }
        self.hit_fx
            .retain(|(_, name, at)| now < at + hit_fx_ms(name));
        self.fireworks.retain_mut(|burst| {
            if now >= burst.start
                && let Some(sound) = burst.sound.take()
            {
                self.sound.impact(&self.vfs, sound, now);
            }
            let length = self.effects.period(&self.vfs, burst.effect);
            length.is_some_and(|length| now - burst.start < length)
        });
        self.gift_fx.retain(|(name, at)| {
            (self.effects.period(&self.vfs, name)).is_some_and(|period| now < at + period)
        });
    }

    fn ready_eagle_eye(&mut self, now: f64) {
        self.cooldowns.remove(&skill::EAGLE_EYE);
        self.ui.sync_cast(skill::EAGLE_EYE, now, now);
    }

    fn keg_at(&self, p: Vec2, own_only: bool) -> Option<&Placed> {
        self.placed.iter().rev().find(|k| {
            if k.skill != skill::POWDER_KEG || (own_only && k.by != self.online.id) {
                return false;
            }
            let at = self.world.point_at(k.at);
            let at = at - Vec2::Y * self.world.stacked(k.cell()) as f32;
            let d = (p - at) * Vec2::new(1.0, 2.0);
            Vec2::new(d.x, d.y - d.y.clamp(-78.0, 0.0)).length() <= 25.0
        })
    }

    fn can_hit_keg(&self, by: u32) -> bool {
        if by == self.online.id {
            self.pistol()
        } else {
            self.peer(by)
                .is_some_and(|p| !p.hero.dead() && self.may_attack(p))
        }
    }

    fn attackable_keg(&self, p: Vec2) -> Option<u32> {
        self.keg_at(p, false)
            .filter(|k| self.can_hit_keg(k.by))
            .map(|k| k.id)
    }

    /// Keeps each new snare in the hand that sets it until it is let go.
    fn hold_snares(&mut self, now: f64) {
        for placed in &mut self.placed {
            if placed.skill != skill::SNARE || now - placed.since > skill::CAST_MS {
                continue;
            }
            let own = placed.by == self.online.id;
            let (hero, model) = if own {
                (&self.hero, &mut self.model)
            } else if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == placed.by) {
                (&p.hero, &mut p.model)
            } else {
                continue;
            };
            let pose = hero.pose(now, model, &self.db);
            let held = pose.action == hero::PICK && pose.frame < snare::LEAVES;
            if !held && placed.hand.is_some() {
                continue;
            }
            let at = (model.weapon_grip(&pose, false))
                .unwrap_or_else(|| pose.feet - Vec2::Y * (pose.lift + 30.0));
            let ground = Vec2::new(at.x, pose.feet.y);
            if placed.hand.is_none() {
                let way = self.world.point_at(placed.at) - ground;
                let ms = snare::lands_ms(way, held);
                (self.sound).later(&self.vfs, "sound/dropequip.wav", ms, !own);
            }
            placed.hand = Some(snare::Hand {
                ground,
                stacked: pose.ground,
                high: pose.feet.y - pose.ground - at.y,
                since: now,
            });
        }
    }

    /// The trap `spell` is of has caught `foe`.
    fn shut_snare(&mut self, spell: Option<(u32, usize)>, foe: net::Target) {
        if spell.is_some_and(|(id, _)| id == skill::SNARE)
            && let Some(trap) = (self.sprung.iter_mut().rev())
                .find(|s| s.shut.is_some() && s.foe.is_none() && s.broke.is_none())
        {
            trap.foe = Some(foe);
        }
    }

    /// Where the feet of `foe` are or come down, in cells, and whether it is in the air.
    fn feet(&self, foe: net::Target) -> Option<(Vec2, bool)> {
        let hero = match foe {
            net::Target::Monster(id) => {
                let at = self.monsters[self.online.monster(id)?].cell;
                return Some((at.as_vec2(), false));
            }
            net::Target::Hero(id) if id == self.online.id => &self.hero,
            net::Target::Hero(id) => &self.peer(id)?.hero,
        };
        Some(match hero.jump_dest() {
            Some(to) => (to, true),
            None => (hero.footing(&self.world), false),
        })
    }

    /// Spent traps stay shut on whom they caught, then break down.
    fn break_snares(&mut self, now: f64) {
        let mut sprung = std::mem::take(&mut self.sprung);
        sprung.retain(|s| s.broke.is_none_or(|at| now - at < snare::BROKEN_MS));
        for trap in sprung.iter_mut().filter(|s| s.broke.is_none()) {
            if let Some(shut) = trap.shut {
                let feet = trap.foe.and_then(|foe| self.feet(foe));
                if let Some((feet, flying)) = feet.filter(|_| now - shut < snare::CATCH_MS) {
                    trap.to = feet;
                    // It waits for the foot to come down in it.
                    if flying {
                        trap.shut = Some(now);
                    }
                }
                // A body does not struggle.
                trap.still = match trap.foe {
                    Some(net::Target::Monster(id)) => {
                        (self.online.monster(id)).is_none_or(|i| !self.monsters[i].alive())
                    }
                    Some(net::Target::Hero(id)) if id == self.online.id => self.hero.dead(),
                    Some(net::Target::Hero(id)) => self.peer(id).is_none_or(|p| p.hero.dead()),
                    None => true,
                };
                let torn = feet.is_some_and(|(at, _)| at.distance(trap.to) > 0.75);
                if !torn && now < trap.gives {
                    continue;
                }
            }
            trap.broke = Some(now);
            let here = self.world.cell_at(self.hero.pos);
            if rules::geo::within(trap.to, here, 20) {
                self.sound.impact(&self.vfs, "sound/dropequip1.wav", now);
            }
        }
        self.sprung = sprung;
    }

    /// A thing on the ground goes, by what it did if `spent`.
    fn unplaced(&mut self, placed: &Placed, spent: bool, now: f64) {
        match placed.skill {
            skill::SHIELD_WALL => {
                let fading = |at| (SHIELD, at, now - SHIELD_HELD_MS);
                self.puffs.extend(placed.shields(&self.world).map(fading));
            }
            id if skill::leaves_dagger(id) && spent => {
                self.sound.impact(&self.vfs, "sound/twoknife_hit.wav", now);
                let mut hands = self.model.hands();
                if let Some(p) = self.online.peer_mut(placed.by) {
                    hands = p.model.hands();
                    p.hero.twirl = Some((now, hands));
                }
                for gear in hands.into_iter().flatten() {
                    self.know_dagger(gear);
                }
                if placed.by == self.online.id {
                    self.hero.twirl = Some((now, hands));
                    self.cooldowns.remove(&skill::POUNCE);
                    self.ui.sync_cast(skill::POUNCE, now, now);
                }
            }
            // From a foe's eyes it has only hidden.
            skill::SNARE
                if !spent
                    && placed.seen(
                        placed.by == self.online.id || self.ui.teammate(placed.by),
                        now,
                    ) < 1.0 => {}
            skill::SNARE => {
                if spent {
                    self.spawn_dust_burst(self.world.point_at(placed.at), 4, 10.0, now);
                }
                let secs =
                    (self.ui.magics.get(&skill::SNARE)).map_or(0, |m| m.ranks[0].numbers.step_secs);
                self.sprung.push(snare::Spent {
                    at: placed.at,
                    to: placed.at,
                    shut: spent.then_some(now),
                    gives: now + f64::from(secs) * 1000.0 - f64::from(snare::GIVES_MS),
                    foe: None,
                    still: true,
                    broke: None,
                });
            }
            skill::POWDER_KEG if spent => {
                self.splinters.push((placed.at, now, keg::Break::Blast));
                self.sound
                    .impact(&self.vfs, "sound/ShockGrenadeHit.wav", now);
                if placed.by == self.online.id {
                    self.ready_eagle_eye(now);
                }
            }
            _ => {}
        }
    }

    fn apply_post_hit(&mut self, monster: usize, sort: u32, (from, aim): (Vec2, Aim), now: f64) {
        use rules::geo::cell;
        let at = self.monsters[monster].cell.as_vec2();
        match sort {
            skill::WHIRLWIND_KICK | skill::DANCE => {
                self.knock_up(monster, cell(at), Some(from), now)
            }
            skill::GALE_BOMB | skill::DASH_HIT => {
                let here = self.hero.footing(&self.world);
                let (origin, reach, motion, face) = if sort == skill::GALE_BOMB {
                    let origin = (self.aim_spot(aim)).unwrap_or_else(|| self.world.cell_at(from));
                    let centre = self.world.point_at(origin);
                    (origin, 6.0, Displacement::Blast, centre)
                } else {
                    (here, 2.0, Displacement::Knockback, from)
                };
                let on_it = sort == skill::GALE_BOMB && at.distance(origin) < rules::geo::BODY;
                let away = if on_it { at - here } else { at - origin };
                let keg = (self.placed.iter())
                    .filter(|p| p.skill == skill::POWDER_KEG && p.by == self.online.id)
                    .map(|p| p.at)
                    .filter(|keg| {
                        sort == skill::GALE_BOMB && rules::geo::within(*keg, at, skill::KEG_PULL)
                    })
                    .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
                let (way, reach) = keg.map_or((away, reach), |keg| (keg - at, keg.distance(at)));
                let to = cell(self.walkable_line(at, way, reach));
                self.monsters[monster].displace(now, to, motion, Some(face), &self.vfs, &self.db);
            }
            skill::BLADE_TEMPEST => self.ready_eagle_eye(now),
            _ => {}
        }
    }

    /// Fatal Strike on: its reach, if the hero holds what it needs and shoots nothing.
    fn fatal(&self, now: f64) -> Option<i32> {
        if now >= self.status.fatal_strike_until
            || self.hero.flying(now)
            || self.shooter().is_some()
        {
            return None;
        }
        let (_, magic, rank) = self.spell_rank(skill::FATAL_STRIKE)?;
        magic.held(self.hands()).then_some(rank.distance)
    }

    /// The same, if the hero didn't flash to `target` of late.
    fn fatal_strike(&self, target: Target, now: f64) -> Option<i32> {
        let struck = |&(t, at): &_| t == target && now < at + skill::FATAL_STRIKE_AGAIN_MS;
        self.fatal(now)
            .filter(|_| !self.fatal_struck.iter().any(struck) && !self.flies(target, now))
    }

    fn fatal_fx(&mut self, i: usize, killed: bool, now: f64) {
        self.sound.play(&self.vfs, "sound/koattack.wav");
        let death = killed.then_some("endurexpdeath");
        for name in ["endurexpattack"].into_iter().chain(death) {
            self.hit_fx
                .push((Some(Target::Monster(i)), name.into(), now));
        }
    }

    /// Whether a swing still reaches its foe.
    fn lands(&self, strike: &PendingStrike) -> bool {
        let from = self.world.cell_at(strike.from);
        self.target_alive(strike.target)
            && self
                .target_spot(strike.target)
                .is_some_and(|to| rules::geo::within(to, from, strike.range))
    }

    /// Whether it holds a rapier and a pistol: it cuts who is near and shoots the others.
    fn pistol(&self) -> bool {
        self.model.stance() == rules::gear::PISTOL_STANCE
    }

    /// Whether it shoots `target` at `at`: not one its blade reaches, or would a step on.
    fn shoots(&self, target: Target, at: Vec2, blade: i32, now: f64) -> bool {
        let from = self.hero.footing(&self.world);
        let step = from + (at - from).clamp_length_max(1.0);
        let steps =
            rules::geo::within(at, step, blade) && self.world.walkable(rules::geo::cell(step));
        self.pistol() && (self.flies(target, now) || !self.in_reach(at, blade) && !steps)
    }

    fn fly_others_arrows(&mut self, now: f64) {
        for mut arrow in std::mem::take(&mut self.others_arrows) {
            let Some((_, to)) =
                arrow.destination(&self.world, &self.hero, &self.monsters, &self.online.peers)
            else {
                continue;
            };
            if now >= arrow.release && !arrow.launched {
                arrow.launched = true;
                if let Some(sound) = &arrow.art.sound {
                    self.sound.impact(&self.vfs, sound, now);
                }
            }
            if !arrow.launched || arrow.flight(to, now).1 < 1.0 {
                self.others_arrows.push(arrow);
            }
        }
    }

    fn fight(&mut self, now: f64, bow: Option<u32>, ammo: Option<Stack>, range: i32) {
        self.fly_others_arrows(now);
        if self.hero.dead() {
            self.target = None;
            return;
        }
        let due: Vec<_> = self.strikes.extract_if(.., |s| now >= s.at).collect();
        for strike in due {
            if self.lands(&strike)
                && let Target::Monster(i) = strike.target
            {
                self.touch(i, now);
            }
        }
        for strike in &self.strikes {
            if let Some((pos, _)) = strike.target.point(&self.monsters, &self.online.peers) {
                self.hero.follow_foe(now, pos, &self.model);
            }
        }
        for mut arrow in std::mem::take(&mut self.arrows) {
            let Some(target) = arrow.aim.target() else {
                continue;
            };
            let alive = self.target_alive(target);
            let Some((pos, lift)) = self.target_point(target).filter(|_| alive) else {
                continue;
            };
            if now >= arrow.release && !arrow.launched {
                let moved = arrow.from != self.hero.pos;
                self.launch(&mut arrow, moved, now);
            }
            if !arrow.launched || arrow.flight(arrow_destination(pos, lift), now).1 < 1.0 {
                self.arrows.push(arrow);
                continue;
            }
            if let Some(effect) = arrow.art.target_effect {
                self.hit_fx.push((Some(target), effect, now));
            }
            if let Target::Monster(i) = target {
                self.touch(i, now);
            }
            if arrow.knife {
                self.spark(target, now);
            }
        }
        if self.hero.vortex(now) {
            self.target = None;
            self.foe = None;
            return;
        }
        let Some(target) = self.attack_target() else {
            return;
        };
        if let Some(reach) = self.fatal_strike(target, now)
            && let Some(at) = self.target_spot(target)
            && self.in_reach(at, reach)
        {
            if self.hero.airborne()
                || self.status.held(now)
                || now < self.next_swing
                || !self.target_alive(target)
            {
                return;
            }
            let from = self.hero.footing(&self.world);
            let landing = rules::geo::strike_landing(from, at, |c| self.world.walkable(c));
            if landing.is_none() {
                return;
            }
            self.send_swing(target, 0);
            self.fatal_struck
                .retain(|&(t, at)| t != target && now < at + skill::FATAL_STRIKE_AGAIN_MS);
            self.fatal_struck.push((target, now));
            self.next_swing = now + skill::FATAL_STRIKE_GAP_MS;
            return;
        }
        let (Some(at), Some((pos, _))) = (self.target_spot(target), self.target_point(target))
        else {
            return;
        };
        let speed = self.hero.tree.gifts(self.ui.worn_items());
        let blade = self.attack_range(None, None, speed.reach());
        let pistol = self.shoots(target, at, blade, now);
        let range = match self.pistol() && !pistol {
            true => blade,
            false => range,
        };
        if pistol && self.status.cylinder.rounds(now) == 0 {
            return;
        }
        if !self.target_alive(target)
            || !self.in_reach(at, range)
            || self.hero.busy()
            || self.status.held(now)
            || now < self.next_swing
            || (self.spell.is_some() && now >= self.next_cast)
            || (bow.is_some() && ammo.is_none())
            || (bow.is_none() && !pistol && self.flies(target, now))
        {
            return;
        }
        if self.ui.inv.crop().is_none() {
            self.fight_off(now);
        }
        let speed = self.hero.tree.gifts(self.ui.worn_items()).swing_scale();
        let (gap, _) = skill::swing_timing(speed, now < self.hero.haste_until);
        let triple = [skill::TRIPLE_ATTACK, skill::WINDSTORM]
            .into_iter()
            .filter(|_| !pistol && bow.is_none())
            .find(|&id| {
                let known = self.spell_rank(id);
                known.is_some_and(|(_, magic, _)| magic.held(self.hands()))
            })
            .filter(|_| self.status.triples());
        let beats = triple.map(skill::beats);
        let spin = (self.hero.skills.iter())
            .find(|s| self.ui.magics[&s.id].sort == skill::SPIN)
            .map(|s| (s.id, s.level))
            .filter(|(id, _)| self.ui.magics[id].held(self.hands()))
            .filter(|_| self.status.triples());
        let (model, rng) = (&mut self.model, &mut self.rng);
        let (action, hit, free) = self
            .hero
            .attack(now, pos, gap, &self.db, model, rng, pistol, beats);
        self.send_swing(target, action);
        if let Some(spin) = spin {
            let aim = skill::wheel_aim(self.hero.footing(&self.world), at);
            let me = self.online.id;
            self.replay(me, spin, net::Aim::Ground(aim.to_array()), None, now);
        }
        self.next_swing = now + gap;
        self.ui.fought_at = now;
        self.next_cast = self.next_cast.max(now + free);
        if pistol {
            let last = self.fire_pistol(now, gap);
            let release = now + hit;
            self.shot_at = release;
            let origin = self.projectile_origin(release, false, action);
            self.arrows.push(Arrow {
                aim: Aim::Role(target),
                dagger: None,
                art: self.pistol_art(last),
                from: self.hero.pos,
                origin,
                release,
                launched: false,
                knife: false,
                action,
            });
            return;
        }
        self.status.cylinder.hold(now, now + gap);
        if let Some(id) = triple {
            let sound = &self.ui.magics[&id].ranks[0].art.caster_sound;
            self.sound.triple(&self.vfs, sound, hit, false);
        } else {
            self.sound
                .action(&self.vfs, self.hero.body, self.model.stance(), action);
        }
        if let Some((bow, ammo)) = bow.zip(ammo) {
            let knife = !is_arrow(ammo.id);
            if !knife {
                self.ui.inv.spend_arrow();
            }
            let release = now + hit;
            let origin = self.projectile_origin(release, knife, action);
            let arrow = self.arrow(target, (bow, ammo.id), origin, release, action);
            self.arrows.push(arrow);
        } else {
            for beat in [0.0].into_iter().chain(beats.into_iter().flatten()) {
                self.strikes.push(PendingStrike {
                    at: now + hit + beat,
                    target,
                    from: self.hero.pos,
                    range: blade,
                });
            }
        }
    }

    /// The thief or horse that is there for the hero, in sight.
    fn quarry(&self) -> Option<usize> {
        (self.monsters.iter()).position(|m| m.kind.thief && m.alive())
    }

    /// Throws the rope toward `p`.
    fn throw_rope(&mut self, p: Vec2, now: f64) -> bool {
        let held = self.ropes.iter().any(|r| r.holds.is_some());
        if held || self.hero.dead() || self.hero.airborne() || self.status.held(now) {
            return false;
        }
        if now < self.next_cast {
            return false;
        }
        self.leave_be();
        self.next_cast = now + ROPE_EVERY_MS;
        self.send_synced(net::Up::Rope(self.world.cell_at(p).to_array()));
        let (db, model) = (&self.db, &mut self.model);
        self.hero
            .cast(now, p, ROPE_ACTION, ROPE_THROW_MS, db, model);
        self.rope_leaves(self.online.id, self.hero.pos, p, now);
        true
    }

    fn rope_leaves(&mut self, by: u32, from: Vec2, at: Vec2, now: f64) {
        let way = (self.world.cell_at(at) - self.world.cell_at(from)).normalize_or_zero();
        self.ropes.retain(|r| r.by != by);
        self.ropes.push(Rope {
            by,
            way,
            from,
            since: now + ROPE_THROW_MS,
            holds: None,
        });
        self.sound.play(&self.vfs, "sound/handcasting.wav");
    }

    /// The hero's rope takes hold of a monster, or lets go.
    fn roped(&mut self, held: Option<u32>, now: f64) {
        let me = self.online.id;
        match held {
            Some(_) => {
                if let Some(rope) = self.ropes.iter_mut().find(|r| r.by == me) {
                    rope.holds = held;
                }
                self.sound.play(&self.vfs, "sound/dropequip.wav");
            }
            None => self.ropes.retain(|r| r.by != me || now < r.since),
        }
    }

    /// Ropes in the air, and the one that holds: taut when its end is far off.
    fn rope_lines(&self, now: f64) -> Vec<Vec<Vec2>> {
        const HAND: Vec2 = Vec2::new(0.0, -62.0);
        const PARTS: usize = 14;
        let mut lines = Vec::new();
        for rope in &self.ropes {
            let hero = if rope.by == self.online.id {
                &self.hero
            } else if let Some(p) = self.peer(rope.by) {
                &p.hero
            } else {
                continue;
            };
            let hand = hero.pos + HAND;
            let held = rope.holds.and_then(|id| {
                let m = self.monsters.iter().find(|m| m.id == id)?;
                Some(m.pos - Vec2::Y * m.height() * 0.6)
            });
            let age = now - rope.since;
            if held.is_none() && age < 0.0 {
                continue;
            }
            let (end, sag, wide) = match held {
                Some(end) => {
                    let far = (end - hand).length() / (ROPE_HOLDS as f32 * 45.0);
                    (end, 34.0 * (1.0 - far).max(0.0), 13.0)
                }
                None => {
                    let out = f64::from(ROPE_REACH) * ROPE_CELL_MS;
                    let back = ((age - out) / ROPE_BACK_MS).clamp(0.0, 1.0) as f32;
                    if back >= 1.0 {
                        continue;
                    }
                    let gone = (age / ROPE_CELL_MS).min(ROPE_REACH.into()) as f32;
                    let from = self.world.cell_at(rope.from);
                    let tip = self.world.point_at(from + rope.way * gone) - Vec2::Y * 30.0;
                    (tip.lerp(hand, back), 10.0 + 40.0 * back, 26.0)
                }
            };
            let line = (0..=PARTS).map(|k| {
                let t = k as f32 / PARTS as f32;
                hand.lerp(end, t) + Vec2::Y * sag * 4.0 * t * (1.0 - t)
            });
            let noose = (0..=PARTS * 2).map(|k| {
                let turn = k as f32 / (PARTS * 2) as f32 * std::f32::consts::TAU;
                end + Vec2::new(turn.cos(), turn.sin() * 0.5) * wide
            });
            lines.extend([line.collect(), noose.collect()]);
        }
        lines
    }

    fn hit_keg(&mut self, now: f64, id: u32, to: Vec2, bow: Option<(u32, Stack)>) {
        let pistol = self.pistol();
        if self.hero.busy()
            || self.status.held(now)
            || now < self.next_swing.max(self.next_cast)
            || (pistol && self.status.cylinder.rounds(now) == 0)
        {
            return;
        }
        if self.ui.inv.crop().is_none() {
            self.fight_off(now);
        }
        let gifts = self.hero.tree.gifts(self.ui.worn_items());
        let (gap, _) = skill::swing_timing(gifts.swing_scale(), now < self.hero.haste_until);
        let at = self.world.point_at(to);
        let (action, hit, free) = self.hero.attack(
            now,
            at,
            gap,
            &self.db,
            &mut self.model,
            &mut self.rng,
            pistol,
            None,
        );
        if self
            .placed
            .iter()
            .any(|p| p.id == id && p.by == self.online.id)
        {
            self.keg_target = None;
        }
        self.send_synced(net::Up::HitKeg {
            id,
            action,
            from: self.world.cell_at(self.hero.pos).to_array(),
        });
        self.next_swing = now + gap;
        self.next_cast = self.next_cast.max(now + free);
        self.ui.fought_at = now;
        let release = now + hit;
        let (art, knife) = if pistol {
            self.shot_at = release;
            let last = self.fire_pistol(now, gap);
            (self.pistol_art(last), false)
        } else {
            self.status.cylinder.hold(now, now + gap);
            self.sound
                .action(&self.vfs, self.hero.body, self.model.stance(), action);
            let Some((weapon, ammo)) = bow else { return };
            let knife = !is_arrow(ammo.id);
            if !knife {
                self.ui.inv.spend_arrow();
            }
            (self.effects.arrow(weapon, ammo.id), knife)
        };
        let origin = self.projectile_origin(release, knife, action);
        self.others_arrows.push(Arrow {
            dagger: None,
            aim: Aim::Ground(to),
            art,
            from: self.hero.pos,
            origin,
            release,
            launched: false,
            knife,
            action,
        });
    }

    /// Fires a round, the next `gap` ms off. Whether it was the last.
    fn fire_pistol(&mut self, now: f64, gap: f64) -> bool {
        let last = self.status.cylinder.fire(now, gap);
        last
    }

    /// A pistol's shot flies and sounds as EagleEye's.
    fn pistol_art(&self, last: bool) -> ArrowArt {
        let art = &self.ui.magics[&skill::EAGLE_EYE].ranks[0].art;
        ArrowArt {
            model: String::new(),
            trail: Some(art.trace_effect.clone()),
            // As `ActionSound.ini` has it for clip 674/403.
            sound: Some(art.caster_sound.clone()),
            target_effect: None,
            turn: TRACE_TURN,
            bright: last,
        }
    }

    fn attack_target(&self) -> Option<Target> {
        let mode = self.hero.pk_mode;
        let guard = |i: usize| self.monsters.get(i).is_some_and(|m| m.kind.guard);
        let monster =
            (self.target).filter(|&i| rules::pk::may_attack_monster(mode, guard(i), true));
        monster.map(Target::Monster).or_else(|| {
            self.foe
                .filter(|&id| self.peer(id).is_some_and(|p| self.may_attack(p)))
                .map(Target::Peer)
        })
    }

    fn change_map(&mut self, map_id: net::MapId, cell: Option<IVec2>, now: f64) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        let ahead = (self.ahead.take()).filter(|(map, _)| *map == map_id);
        #[cfg(not(target_arch = "wasm32"))]
        let mut world = match ahead.and_then(|(_, world)| world.wait()) {
            Some(world) => world?,
            None => World::load(&self.vfs, map_id)?,
        };
        #[cfg(target_arch = "wasm32")]
        let mut world = World::load(&self.vfs, map_id)?;
        if let Some(cells) = self.online.cells.get(&map_id) {
            for (&cell, &blocked) in cells {
                world.set_blocked(cell, blocked);
            }
        }
        let cell = match cell {
            Some(cell) => {
                anyhow::ensure!(world.tile(cell).is_some(), "Cell is outside map {map_id}");
                let landing = world.nearest_walkable(cell);
                anyhow::ensure!(
                    world.walkable(landing),
                    "No walkable landing cell near {},{}",
                    cell.x,
                    cell.y
                );
                landing
            }
            None => world.entry_cell().context("Map has no walkable cells")?,
        };
        self.hero.teleport(&world, cell.as_vec2(), now);
        self.glide = None;
        let place = |id: data::MapId| id.get().titles.first().map(|t| &t.place);
        // From floor to floor of the tower.
        let same_place = place(map_id).is_some() && place(map_id) == place(self.world.id);
        self.world = world;
        self.ground.clear();
        self.placed.clear();
        self.pickup = None;
        self.click_marks.clear();
        self.aiming = None;
        self.sound.set_map(map_id);
        if !same_place {
            self.region_title.set_map(map_id);
        }
        self.king = None;
        self.tower_no_jump = false;
        self.minimap = Some(bake_minimap(&self.vfs, &self.world));
        self.left_map();
        self.forget_monsters();
        self.gm.editor.enter_map(self.hero.pos);
        self.front = None;
        Ok(())
    }

    /// Loads the map beyond an exit as the hero nears it, beside the game: that takes longer than
    /// a few frames.
    #[cfg(not(target_arch = "wasm32"))]
    fn look_ahead(&mut self) {
        /// A few seconds' run.
        const NEAR: i32 = 30;
        /// Where the map is let go again.
        const GONE: i32 = 45;
        /// How much nearer another exit must be, so that walking between two loads no map twice.
        const NEARER: i32 = 8;
        if self.curtain.as_ref().is_some_and(|c| !c.open()) {
            return;
        }
        let far = |p: &&world::Portal| (p.cell - self.hero.cell).abs().max_element();
        let elsewhere = |p: &&world::Portal| p.dest_map != self.world.id;
        let exits = || self.world.portals.iter().filter(elsewhere);
        let held = self.ahead.as_ref().and_then(|(map, _)| {
            let there = exits().filter(|p| p.dest_map == *map);
            there.map(|p| far(&p)).min().filter(|&far| far <= GONE)
        });
        let near = held.map_or(NEAR, |held| NEAR.min(held - NEARER));
        if let Some(exit) = exits().min_by_key(far).filter(|p| far(p) <= near) {
            let (vfs, map) = (self.vfs.clone(), exit.dest_map);
            self.ahead = Some((map, Task::new(move || World::load_ahead(&vfs, map))));
        } else if held.is_none() {
            self.ahead = None;
        }
    }

    fn update(&mut self, now: f64) {
        #[cfg(not(target_arch = "wasm32"))]
        self.look_ahead();
        self.ui.arena.now = now;
        self.ui.fit_row(&self.hero.skills);
        self.ease_zoom(now);
        let spell = self.aiming.map(|(id, _)| id);
        self.reaching = spell.or_else(|| self.ui.hovered_spell()).map(|id| {
            let key = (id, spell.is_some());
            let last = self.reaching.filter(|&(id, aimed, _)| (id, aimed) == key);
            last.unwrap_or((key.0, key.1, now))
        });
        self.marked = self.attack_target().map(|target| {
            let last = self.marked.filter(|&(last, _)| last == target);
            last.unwrap_or((target, now))
        });
        self.hear_server(now);
        if self.attack_target().is_none() {
            // Who may not be struck any more is not struck by itself once they may be again.
            (self.target, self.foe) = (None, None);
        }
        if std::mem::take(&mut self.steps_back) {
            self.step_back(now);
        }
        self.editor_tick(now);
        let hair = (self.ui.tried_hair(self.hero.hair)).filter(|_| !self.hero.dead());
        let look = (self.ui.tried_look(self.hero.body)).filter(|_| !self.hero.dead());
        if (hair, look) != (self.tried_hair, self.tried_look) {
            (self.tried_hair, self.tried_look) = (hair, look);
            self.refresh_model();
        }
        self.hero_numbers.retain(|n| !n.done(now));
        if let Some(died) = self.hero.died
            && !self.hero.ghost
            && now - died >= hero::GHOST_MS
        {
            self.hero.haunt(now);
            self.refresh_model();
        }
        if self.status.stunned(now) || self.hero.dead() && self.status.shackled(now) {
            self.hero.halt();
        }
        if let Some((_, otherwise)) = self.ride_due.take_if(|(due, _)| now >= *due)
            && otherwise
        {
            self.follow_ride(now);
        }
        let gifts = self.hero.tree.gifts(self.ui.worn_items());
        self.hero.pace = (gifts.pace() * self.status.pace(now)) as f32;
        for m in &mut self.monsters {
            m.update(now, &self.world, &self.vfs, &self.db);
        }
        self.dust.retain(|d| now - d.start < d.life);
        self.refresh_shadow(now);
        // A spell is cast from its distance, bow or not; a knife is its own ammunition.
        let bow = self.shooter().filter(|_| self.spell.is_none());
        let ammo = match bow {
            Some(knife) if !is_bow(knife) => Some(stack(knife, 1)),
            Some(_) if self.attack_target().is_some() || self.keg_target.is_some() => {
                self.ui.ready_arrows(&self.hero, 1)
            }
            _ => self.ui.inv.arrows(),
        };
        let mut range = self.attack_range(bow, ammo, gifts.reach());
        self.ui.cylinder = self
            .pistol()
            .then_some((self.status.cylinder, self.shot_at));
        if self.ui.cylinder.is_some() {
            range = range.max(rules::gear::PISTOL_RANGE + gifts.reach());
        }

        self.ui.rope = self.quarry().is_some();
        let mut chase = None;
        let mut onward = None;
        if let Some((id, aim)) = self.spell {
            let near = |at, reach| {
                if id == skill::MORTAL_WOUND && self.hero.airborne() {
                    rules::geo::within(at, self.world.cell_at(self.hero.pos), reach)
                } else {
                    self.in_reach(at, reach)
                }
            };
            let ready = self.spell_rank(id).filter(|&(skill, magic, rank)| {
                self.can_cast(skill, magic) && self.hero.mp >= rank.mana && now >= self.ready_at(id)
            });
            let reach = ready.map(|(_, magic, rank)| {
                if skill::directional(magic.sort) || skill::placed(magic) {
                    i32::MAX
                } else if id == skill::EAGLE_EYE {
                    skill::eagle_reach(self.hands(), rank.distance)
                } else {
                    rank.distance
                }
            });
            let aimed = self.aim_spot(aim).filter(|_| self.aim_valid(aim));
            match aimed.zip(reach) {
                None => self.spell = None,
                Some((at, reach)) if self.spell_stays && !near(at, reach) => {
                    self.spell = None;
                }
                Some((at, reach)) if !near(at, reach) => {
                    chase = Some((at, reach));
                }
                Some(_) => {
                    let wait_mounted_jump = self.hero.mounted
                        && self.hero.airborne()
                        && self.ui.magics[&id].sort == skill::BLADE_TEMPEST;
                    if now >= self.next_cast && !skill::casts_while_moving(id) && !wait_mounted_jump
                    {
                        onward = self.hero.onward();
                        self.hero.halt();
                    }
                }
            }
        } else if let Some(id) = self.keg_target {
            let keg = self
                .placed
                .iter()
                .find(|k| k.id == id && self.can_hit_keg(k.by));
            if let Some(k) = keg
                && !self.hero.dead()
                && !self.hero.vortex(now)
                && (bow.is_none() || ammo.is_some())
            {
                let at = k.at;
                if self.in_reach(at, range) {
                    self.hero.halt();
                    self.hit_keg(now, id, at, bow.zip(ammo));
                } else {
                    chase = Some((at, range));
                }
            } else {
                self.keg_target = None;
            }
        } else if self.attack_key.is_some()
            && self.attack_target().is_none()
            && !self.hero.busy()
            && !self.hero.dead()
        {
            self.attack_nearest(now);
        } else if !self.hero.vortex(now)
            && let Some(target) = self.attack_target()
            && let Some(at) = self.target_spot(target)
        {
            let blade = self.attack_range(None, None, gifts.reach());
            if self.pistol() && !self.shoots(target, at, blade, now) {
                range = blade;
            }
            if !self.target_alive(target)
                || (bow.is_some() && ammo.is_none() && self.arrows.is_empty())
            {
                self.hero.halt();
                self.target = None;
                self.foe = None;
            } else if self.in_reach(at, self.fatal_strike(target, now).unwrap_or(range)) {
                self.hero.halt();
            } else if bow.is_none() || ammo.is_some() {
                chase = Some((at, range));
            }
        }
        let prev = self.hero.cell;
        let displaced = self.hero.displaced();
        self.go_on(now);
        self.fill_bodies(now);
        self.hero.seed = self.online.id;
        let (world, db) = (&self.world, &self.db);
        if self.status.held(now) {
            self.hero.break_off(now);
        }
        let left = self.hero.strike_again(now, db, &mut self.model);
        self.combo_images
            .extend(left.map(|pose| (self.online.id, pose, now, TRIPLE_IMAGE_MS, Still::Blow)));
        self.hero.cylinder = self.status.cylinder;
        let jumped = (self.hero).update(now, world, chase, db, &mut self.model);
        self.status.cylinder = self.hero.cylinder;
        if let Some(action) = jumped {
            self.sound
                .action(&self.vfs, self.hero.body, self.model.stance(), action);
        }
        trail(
            &mut self.combo_images,
            self.online.id,
            &self.hero,
            &mut self.model,
            &self.db,
            now,
        );
        let jump_dest = self.hero.jump_dest();
        for m in &mut self.click_marks {
            if m.jump.is_some() && m.landed_at.is_none() && jump_dest != m.jump {
                m.landed_at = Some(now);
            }
        }
        if self.pending_jump_mark {
            if jumped == Some(hero::JUMP)
                && let Some(dest) = jump_dest
            {
                self.pending_jump_mark = false;
                let marked = |m: &ClickMark| m.jump == Some(dest) && m.landed_at.is_none();
                if !self.click_marks.iter().any(marked) {
                    self.click_marks.push(ClickMark {
                        pos: self.world.point_at(dest),
                        ground: self.world.stacked(rules::geo::cell(dest)) as f32,
                        start: now,
                        jump: Some(dest),
                        landed_at: None,
                    });
                }
            } else if !self.hero.busy() || self.hero.dead() {
                self.pending_jump_mark = false;
            }
        }
        if let Some((pos, _, false)) = self.drag_mark {
            if !self.drag_active
                && let Some((origin, started)) = self.press_origin
                && (pos.distance(origin) > 12.0 || now - started >= 350.0)
            {
                self.drag_active = true;
            }
        } else {
            self.drag_active = false;
            self.press_origin = None;
        }
        self.click_marks.retain(|m| {
            if m.jump.is_some() {
                m.landed_at.is_none_or(|t| now - t < CLICK_LAND_MS)
            } else {
                now - m.start < CLICK_WALK_MS
            }
        });
        if !self.hero.airborne() && self.hero.wait_dismount {
            self.hero.wait_dismount = false;
            if self.hero.mounted
                && !self.hero.dead()
                && !self.hero.vortex(now)
                && !self.status.stunned(now)
            {
                self.get_off(now);
            }
        }
        if self.hero.cell != prev
            && !displaced
            && let Some(portal) = self.world.portal(prev, self.hero.cell)
        {
            if portal.dest_map == self.world.id {
                // The tower's gate up: the server alone knows whether it opens.
                self.send(net::Up::Portal {
                    map: portal.dest_map,
                    cell: portal.dest_cell.to_array(),
                });
            } else {
                match self.change_map(portal.dest_map, Some(portal.dest_cell), now) {
                    Ok(()) => self.send_portal(),
                    Err(e) => fault::tell("map_failed", format!("{}: {e:#}", portal.dest_map)),
                }
            }
        }
        if let Some((at, range)) = chase
            && !self.hero.busy()
            && !self.in_reach(at, range)
        {
            self.hero.halt();
            self.target = None;
            self.foe = None;
            self.spell = None;
        }
        // Pre-warm the map's music on the hidden warm-up frame so parting never stalls on MP3 I/O.
        if self
            .curtain
            .as_ref()
            .is_none_or(|c| c.open() || c.warming())
        {
            self.sound.update(&self.vfs, self.hero.cell, now);
        }
        if self.curtain.as_ref().is_none_or(select::Curtain::open) {
            if self.front.as_ref().is_none_or(|front| front.passed(now)) {
                self.region_title.update(self.hero.cell, now);
            }
            let arriving = self.front_strength(now);
            let (wind, height, strength) = match self.front.as_ref().map(|front| front.gust) {
                Some(air::Gust::Leaves) => ("sound/wind.wav", sound::GUST, arriving),
                Some(air::Gust::Chasm) => ("sound/Shake.wav", sound::GUST, arriving),
                Some(air::Gust::Feathers | air::Gust::Dragon) => {
                    ("sound/wind.wav", sound::BREEZE, arriving)
                }
                // A hero may arrive in the middle of a storm.
                Some(air::Gust::Sand) | None => {
                    let storm = self.sandstorm(now) * sound::gain_of(sound::STORM - sound::GUST);
                    ("sound/sand.wav", sound::GUST, storm.max(arriving))
                }
            };
            self.sound.wind(&self.vfs, wind, height, strength);
        }
        self.fight(now, bow, ammo, range);
        let ready = self.status.cylinder.loading(now).is_some_and(|(_, t)| {
            t * rules::gear::Cylinder::LOAD_MS >= rules::gear::Cylinder::LOAD_MS - LOADED_MS
        });
        if ready && !self.loaded_heard && self.pistol() && !self.hero.dead() {
            self.sound.play(&self.vfs, "sound/SpeedRldin.wav");
        }
        self.loaded_heard = ready;
        self.cast_spell(now);
        // It casts in its stride, unless the cast dashes.
        if let Some((to, travel)) =
            onward.filter(|_| self.spell.is_none() && self.hero.dash_dest().is_none())
        {
            self.hero.travel_to(to, travel);
        }
        self.stab_backs(now);
        self.spells_land(now);
        if let Some(ult) = self.status.ult.take_if(|ult| now >= ult.until) {
            match ult.id {
                skill::OBLIVION_ID => self.status.oblivion_until = 0.0,
                skill::SHURIKEN_VORTEX => {
                    self.hero.vortex_until = 0.0;
                    let action = self.ui.magics[&ult.id].ranks[0].art.action;
                    let facing = self.hero.facing();
                    (self.hero).play(now, action, facing, &self.db, &mut self.model);
                    self.hit_fx.push((None, "cyclonehandend".into(), now));
                    self.sound.play(&self.vfs, "sound/stormend.wav");
                }
                skill::FATAL_STRIKE => {
                    self.status.fatal_strike_until = 0.0;
                    self.fatal_fade = now;
                    self.hit_fx.push((None, "gainTeleport".into(), now));
                    self.sound.play(&self.vfs, "sound/koend.wav");
                }
                _ => {}
            }
            self.status.epic = None;
            self.wield_epic();
        }
        // CXpDivineIntervention::ProcessRoleMoveEffect: spawn a 650 ms afterimage every 400 ms while moving.
        if now < self.status.oblivion_until
            && self.hero.is_moving()
            && now - self.last_ghost >= 400.0
        {
            self.last_ghost = now;
            let pose = self.hero.pose(now, &mut self.model, &self.db);
            self.ghosts.push((pose, now));
        }
        self.ghosts.retain(|&(_, at)| now - at < 650.0);
        self.strike_marks(now);
        self.hold_snares(now);
        self.break_snares(now);
        self.splinters.retain(|&(_, start, _)| now - start < 1000.0);
        self.puffs.retain(|&(.., at)| now - at < 2000.0);
        self.ropes
            .retain(|r| r.holds.is_some() || now - r.since < 1000.0);
        self.combo_images
            .retain(|(_, _, at, life, _)| now < at + life);
        self.refresh_shadow(now);
        self.notice(now);
        for m in &mut self.monsters {
            if m.poison.is_some() {
                m.poisoned(now);
            }
        }
        if !self.hero.airborne()
            && let Some(action) = self.landing_action.take()
        {
            self.perform_action(action, now);
        }
        if self.kills.update(now) {
            self.sound.play(&self.vfs, "sound/KOflash.wav");
        }
        let vacant = |n: &&online::Npc, id| n.id == id && n.booth_sign.is_none();
        if let Some(id) = self.ui.booth_go.take()
            && !self.hero.flying(now)
            && let Some(n) = self.online.npcs.iter().find(|n| vacant(n, id))
        {
            let seat = n.cell + IVec2::new(2, 0);
            if self.hero.cell == seat {
                self.send_synced(net::Up::NpcTalk(id));
            } else {
                self.pending_booth = Some((id, seat));
                self.hero.walk_to(&self.world, seat);
            }
        }
        if !self.hero.busy()
            && let Some((npc_id, seat)) = self.pending_booth
        {
            self.pending_booth = None;
            if (self.hero.cell - seat).abs().max_element() <= 1 {
                self.send_synced(net::Up::NpcTalk(npc_id));
            }
        }
        if !self.hero.busy()
            && let Some(target) = self.pickup
        {
            self.pickup = None;
            // From beside it when another stands on it, as the server allows.
            let hero = &self.hero;
            let under = |cell: IVec2| {
                let held = (hero.bodies.iter()).any(|b| b.at.round().as_ivec2() == cell);
                held && (cell - hero.cell).abs().max_element() <= 1
            };
            let within = |item: &GroundItem| item.cell == hero.cell || under(item.cell);
            if (self.ground.iter()).any(|item| item.id == target && within(item)) {
                self.send_synced(net::Up::PickUp(target));
            }
        }
        for line in std::mem::take(&mut self.ui.orders) {
            self.order(&line, now);
        }
        self.tell_server();
    }

    /// Heroes with nothing to do look at who is near.
    fn notice(&mut self, now: f64) {
        /// Beyond the screen, in cells.
        const FAR: f32 = 30.0;
        let me = self.online.id;
        let here = self.hero.pos;
        let near = |pos: Vec2| world::cells_between(here, pos) < FAR;
        let spoke = |bubble: &Option<(String, f64)>| bubble.as_ref().map(|&(_, at)| at);
        let mut folk = Vec::new();
        if now >= self.status.invisible_until {
            folk.push(Seen {
                who: Who::Hero(me),
                pos: here,
                spoke: spoke(&self.ui.chat_bubble),
            });
        }
        let peers = (self.online.peers.iter())
            .filter(|p| near(p.hero.pos) && !p.hero.dead() && !p.hero.effects.invisible)
            .map(|p| Seen {
                who: Who::Hero(p.id),
                pos: p.hero.pos,
                spoke: spoke(&p.bubble),
            });
        let monsters = (self.monsters.iter())
            .filter(|m| near(m.pos) && m.alive())
            .map(|m| Seen {
                who: Who::Monster(m.id),
                pos: m.pos,
                spoke: spoke(&m.bubble),
            });
        folk.extend(peers.chain(monsters));
        self.hero.notice(now, me, &folk, &self.db, &mut self.model);
        for p in self.online.peers.iter_mut().filter(|p| near(p.hero.pos)) {
            p.hero.notice(now, p.id, &folk, &self.db, &mut p.model);
        }
    }

    /// The roles the hero walks round, in cells: living monsters, heroes on the ground, and
    /// NPCs the server shows.
    fn fill_bodies(&mut self, now: f64) {
        self.hero.bodies.clear();
        let here = self.world.cell_at(self.hero.pos);
        let monsters = (self.monsters.iter())
            .filter(|m| m.alive())
            .map(|m| (m.pos, false));
        let heroes = (self.online.peers.iter())
            .filter(|p| !p.hero.dead() && !p.hero.airborne() && !p.hero.flying(now))
            .map(|p| (p.hero.pos, true));
        let npcs = (self.online.npcs.iter())
            .filter(|n| !n.editor)
            .map(|n| (n.pos, true));
        self.hero.bodies.extend(
            monsters
                .chain(heroes)
                .chain(npcs)
                .map(|(pos, soft)| world::Body {
                    at: self.world.cell_at(pos),
                    soft,
                })
                .filter(|b| (b.at - here).abs().max_element() < 40.0),
        );
    }

    fn ground_pos(&self, cell: IVec2) -> Vec2 {
        self.world.cell_to_world(cell) - Vec2::new(0.0, self.world.stacked(cell) as f32)
    }

    /// The ground item whose name is there, or the closest within 32 px
    /// (`CMapItemManager::GetFocusItem`).
    fn ground_at(&self, world_pos: Vec2) -> Option<usize> {
        const RADIUS_SQ: f32 = 32.0 * 32.0;
        let named = (self.ground_names.iter())
            .find(|&&(_, at, size)| kit::inside(world_pos, at, size))
            .and_then(|&(id, ..)| self.ground.iter().position(|g| g.id == id));
        if named.is_some() {
            return named;
        }
        self.ground
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let d2 = self.ground_pos(g.cell).distance_squared(world_pos);
                (d2 < RADIUS_SQ).then_some((i, d2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn portal_at(&self, world_pos: Vec2) -> Option<&world::Portal> {
        let cell = self.world.world_to_cell(world_pos);
        self.world
            .portals
            .iter()
            .filter_map(|p| {
                let d2 = self.world.cell_to_world(p.cell).distance_squared(world_pos);
                let near = (cell - p.cell).abs().max_element() <= 1 || d2 <= 56.0 * 56.0;
                near.then_some((p, d2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| p)
    }

    fn drop_item(&mut self, slot: usize, world_pos: Vec2) {
        if self.ui.inv.bag.get(slot).and_then(|s| *s).is_some() {
            self.send_synced(net::Up::Drop {
                slot,
                near: self.world.world_to_cell(world_pos).to_array(),
            });
        }
    }

    fn mark_walk(&mut self, pos: Vec2, now: f64) {
        if self.editing() {
            return;
        }
        let ground = self.world.stacked(self.world.world_to_cell(pos)) as f32;
        self.click_marks.push(ClickMark {
            pos,
            ground,
            start: now,
            jump: None,
            landed_at: None,
        });
        self.press_origin = Some((pos, now));
        self.drag_active = false;
    }

    fn click_ground(&mut self, world_pos: Vec2, now: f64) -> bool {
        let Some(i) = self.ground_at(world_pos) else {
            return false;
        };
        if self.hero.flying(now) {
            self.ui.refuse("flying_pick_up");
            return false;
        }
        self.go_pick_up(i, now);
        true
    }

    /// Goes to the nearest thing on the ground, or past one it stands on and couldn't take.
    fn pick_up_nearest(&mut self, now: f64) -> bool {
        const REACH: i32 = 12;
        if self.hero.flying(now) {
            self.ui.refuse("flying_pick_up");
            return false;
        }
        let away = |g: &GroundItem| (g.cell - self.hero.cell).abs().max_element();
        let nearest = (0..self.ground.len())
            .filter(|&i| away(&self.ground[i]) <= REACH)
            .min_by_key(|&i| {
                let g = &self.ground[i];
                (self.picked == Some(g.id), away(g))
            });
        let Some(i) = nearest.filter(|_| !self.hero.dead()) else {
            return false;
        };
        self.end_trip();
        self.target = None;
        self.landing_action = None;
        self.picked = Some(self.ground[i].id);
        self.go_pick_up(i, now);
        true
    }

    fn go_pick_up(&mut self, i: usize, now: f64) {
        let cell = self.ground[i].cell;
        self.pickup = Some(self.ground[i].id);
        if self.hero.cell != cell {
            self.hero.walk_to(&self.world, cell);
            self.mark_walk(self.world.cell_to_world(cell), now);
        } else {
            self.hero.halt();
        }
    }

    fn ground_item_section(map_icons: &tq::map::AniTable, type_id: u32) -> Option<String> {
        [type_id, 3_000_000 + type_id]
            .map(|id| id.to_string())
            .into_iter()
            .chain(["default".into()])
            .find(|key| map_icons.len_of(key) > 0)
    }

    /// Most `MapItemIcon` sprites are 32×32 and vanish into HD floors; enlarge smaller ones while
    /// leaving 64×64+ ground sprites at their original size.
    fn ground_item_draw_size(size: Vec2) -> Vec2 {
        const MIN_GROUND_ICON: f32 = 52.0;
        let longest = size.x.max(size.y);
        if longest > 0.0 && longest < MIN_GROUND_ICON {
            size * (MIN_GROUND_ICON / longest)
        } else {
            size
        }
    }

    fn draw_knife(
        map_icons: &tq::map::AniTable,
        world: &World,
        gfx: &mut Gfx,
        f: &mut Frame,
        placed: &Placed,
    ) {
        let at = world.point_at(placed.at);
        let at = at - Vec2::new(0.0, world.stacked(placed.cell()) as f32);
        let section = Self::ground_item_section(map_icons, placed.gear);
        if let Some(path) = section.as_ref().and_then(|s| map_icons.get(s, 0))
            && let Some(size) = gfx.texture_size(path)
        {
            let drawn = size * (64.0 / size.x.max(size.y));
            f.sprite(path, (at - drawn / 2.0).round(), drawn);
        }
    }

    fn draw_ground_item(
        map_icons: &tq::map::AniTable,
        effects: &mut effect::EffectDb,
        vfs: &Vfs,
        world: &World,
        gfx: &mut Gfx,
        f: &mut Frame,
        g: &GroundItem,
        now: f64,
    ) {
        let Some(section) = Self::ground_item_section(map_icons, g.type_id) else {
            return;
        };
        let section = section.as_str();
        let len = map_icons.len_of(section);
        let idx = (now as u64 / 100) as usize % len;
        let center = world.cell_to_world(g.cell) - Vec2::new(0.0, world.stacked(g.cell) as f32);
        if let Some(path) = map_icons.get(section, idx)
            && let Some(size) = gfx.texture_size(path)
        {
            let drawn = Self::ground_item_draw_size(size);
            let pos = (center - drawn / 2.0).round();
            f.sprite(path, pos, drawn);
        }
        // `C2DMapItem::C2DMapItem`: every drop plays `ItemFlash` on a staggered loop.
        effects.draw(
            vfs,
            gfx,
            f,
            "ItemFlash",
            center,
            Some(gfx::ground_depth(center, 1.0)),
            now + g.id as f64 * 473.0,
        );
        if len > 1 {
            for i in 0..len {
                if i != idx
                    && let Some(other) = map_icons.get(section, i)
                {
                    gfx.texture_size(other);
                }
            }
        }
    }

    /// Parts the first screen's bars once the game has loaded, and drops them once gone; the
    /// camera glides from the hero's platform once they part.
    fn lift_curtain(&mut self, gfx: &Gfx, now: f64) {
        if let Some(c) = &mut self.curtain
            && !c.update(now, gfx.loading())
        {
            self.curtain = None;
        }
        let open = self.curtain.as_ref().is_none_or(select::Curtain::open);
        if let Some(front) = &mut self.front
            && !front.update(now, gfx.loading())
        {
            self.front = None;
        }
        let Some(g) = &mut self.glide else { return };
        if !open {
            return;
        }
        let since = *g.since.get_or_insert(now);
        let eased = |from: f64, ms: f64| {
            let t = ((now - since - from) / ms).clamp(0.0, 1.0) as f32;
            t * t * t * (t * (6.0 * t - 15.0) + 10.0)
        };
        g.done = eased(GLIDE_HOLD_MS, GLIDE_MS);
        g.zoomed = eased(GLIDE_ZOOM_AT_MS, GLIDE_ZOOM_MS);
        if now - since >= GLIDE_ZOOM_AT_MS + GLIDE_ZOOM_MS {
            self.glide = None;
        }
    }

    /// Draws the first screen's bars over a `viewport`, the camera to show them with.
    fn draw_curtain(&mut self, gfx: &mut Gfx, viewport: (u32, u32), now: f64) -> Option<Camera> {
        Some(self.curtain.as_mut()?.draw(gfx, viewport, now))
    }

    fn ui_camera(&self) -> Camera {
        Camera {
            origin: Vec2::ZERO,
            scale: self.ui.scale,
        }
    }

    /// What a view shows, from the back: the scene and the curtain's by their own `cameras`.
    /// While the bars are shut, only the curtain is drawn so the hidden game layers cost nothing.
    fn layers<'a>(
        &'a self,
        (camera, curtain): &'a (&'a Camera, Option<Camera>),
        ui: &'a Camera,
    ) -> Vec<(&'a Camera, &'a Frame)> {
        if let Some((cam, c)) = curtain.as_ref().zip(self.curtain.as_ref())
            && !c.open()
            && !c.warming()
        {
            return vec![(cam, c.frame())];
        }
        let mut layers = vec![
            (*camera, &self.frame),
            (ui, &self.ui_frame),
            (ui, &self.hud_frame),
        ];
        layers.extend(
            curtain
                .as_ref()
                .zip(self.curtain.as_ref().map(|c| c.frame())),
        );
        layers
    }

    /// Glides to where the wheel asks the camera to be, and keeps that for the next time.
    fn ease_zoom(&mut self, now: f64) {
        let passed = (now - std::mem::replace(&mut self.zoomed, now)) as f32;
        self.frame_foes(now, passed);
        let to = self.ui.prefs.zoom;
        if self.zoom == to {
            return;
        }
        self.zoom *= (to / self.zoom).powf(1.0 - (-passed / 50.0).exp());
        if (self.zoom / to - 1.0).abs() < 0.001 {
            self.zoom = to;
            self.save_settings();
        }
    }

    /// Frames both sides of a match until it's about to begin.
    fn frame_foes(&mut self, now: f64, passed: f32) {
        const BACK_MS: u32 = 900;
        let arena = &self.ui.arena;
        let waits = arena.ready_in(now).is_some_and(|ms| ms > BACK_MS);
        let (turned, way) = &mut self.face_off;
        let to = if waits {
            let (mut sum, mut count) = (Vec2::ZERO, 0u32);
            for p in &self.online.peers {
                if arena.opposes(p.id) {
                    sum += p.hero.pos;
                    count += 1;
                }
            }
            if count > 0 {
                *way = sum / count as f32 - self.hero.pos;
                1.0
            } else {
                0.0
            }
        } else {
            0.0
        };
        *turned += (to - *turned) * (1.0 - (-passed / 200.0).exp());
        if (*turned - to).abs() < 0.001 {
            *turned = to;
        }
    }

    /// Whether the view is growing or shrinking.
    fn zooms(&self) -> bool {
        let turned = self.face_off.0;
        let turns = turned > 0.0 && turned < 1.0;
        !self.editing() && (self.glide.is_some() || turns || self.zoom != self.ui.prefs.zoom)
    }

    fn zoom_by(&mut self, nearer: f32) {
        let zoom = &mut self.ui.prefs.zoom;
        *zoom = (*zoom * (1.0 + nearer)).clamp(settings::FARTHEST, settings::NEAREST);
    }

    fn camera(&self, size: (u32, u32)) -> Camera {
        if self.editing() {
            return self.editor_camera(size);
        }
        // The bars' first look behind them is at the way's end, so what only it shows loads too.
        let cold = self.curtain.as_ref().is_some_and(select::Curtain::cold);
        let glide = self.glide.as_ref().filter(|_| !cold);
        let (stage, _) = create::Creation::view(size);
        let mut scale = self.zoom * size.1 as f32 / WORLD_HEIGHT;
        if let Some(g) = glide {
            let stood = stage.scale * select::HERO_SCALE / role::ROLE_SCALE;
            scale = stood * (scale / stood).powf(g.zoomed);
        }
        let (turned, way) = self.face_off;
        if turned > 0.0 {
            // As near as leaves both sides room to stand in.
            let room = way.abs() + Vec2::new(360.0, 480.0);
            let fits = (Vec2::new(size.0 as f32, size.1 as f32) / room).min_element();
            scale *= (fits / scale).min(1.0).powf(turned);
        }
        let view = Vec2::new(size.0 as f32, size.1 as f32) / scale;
        // `CGameMap::SetViewPos` keeps the view on the ground puzzle, its top-left first.
        let w = &self.world;
        let ground_min = w.tile_origin;
        let ground_max = ground_min + Vec2::new(w.tiles_w as f32, w.tiles_h as f32) * w.tile_px;
        let clamp = |at: Vec2| {
            // Whole pixels, but they would shake a zoom.
            let at = at * scale;
            let at = if self.zooms() { at } else { at.round() };
            at.min(((ground_max - view) * scale).floor())
                .max((ground_min * scale).ceil())
                / scale
        };
        let focus = self.hero.stands_at() + way * turned / 2.0;
        let origin = clamp(focus - Vec2::new(0.0, 50.0 - self.shake) - view / 2.0);
        let Some(g) = glide else {
            return Camera { origin, scale };
        };
        // Pan from where the hero's feet stood on its platform.
        let from_feet = (g.feet - stage.origin) * stage.scale;
        let from = clamp(self.hero.stands_at() - from_feet / scale);
        let origin = clamp(from.lerp(origin, g.done));
        Camera { origin, scale }
    }

    fn set_mouse(&mut self, mouse: Vec2, size: (u32, u32)) {
        self.gm.editor.view = Vec2::new(size.0 as f32, size.1 as f32);
        self.ui.mouse = mouse / self.ui.scale;
    }

    fn game_mouse(&self, camera: &Camera) -> Option<Vec2> {
        (self.ui.mouse.x >= 0.0)
            .then(|| camera.origin + self.ui.mouse * self.ui.scale / camera.scale)
    }

    /// How hard a sandstorm blows here now, 0 to 1.
    fn sandstorm(&self, now: f64) -> f32 {
        match &self.world.id.get().sandstorm {
            Some(storm) if !self.editing() => {
                self.gm.graphics.sand
                    * air::gust(now / 1000.0)
                    * air::exposure(storm, self.hero.cell)
            }
            _ => 0.0,
        }
    }

    /// The hero has flown in on a scroll: in a gust, on a map that has one.
    fn arrive(&mut self, now: f64) {
        // Its name comes up again, also for who flies within one map.
        self.region_title.set_map(self.world.id);
        let map = self.world.id.get();
        let gust = if map.leaves {
            Some(air::Gust::Leaves)
        } else if map.feathers {
            self.sound.play(&self.vfs, "sound/bird.wav");
            Some(air::Gust::Feathers)
        } else if map.dragon {
            self.sound.play(&self.vfs, "sound/dragon.mp3");
            Some(air::Gust::Dragon)
        } else if map.chasm {
            Some(air::Gust::Chasm)
        } else {
            (map.sandstorm.is_some() && self.gm.graphics.sand > 0.0).then_some(air::Gust::Sand)
        };
        self.front = gust.map(|gust| air::Front::new(gust, self.hero.pos, now));
    }

    /// How strong the gust the hero arrives in is now, 0 to 1.
    fn front_strength(&self, now: f64) -> f32 {
        match &self.front {
            Some(front) if !self.editing() => {
                let [gathered, passed] = front.sweep(now);
                gathered * (1.0 - passed)
            }
            _ => 0.0,
        }
    }

    fn build_view(&mut self, gfx: &mut Gfx, camera: &Camera, size: (u32, u32), now: f64) {
        let editing = self.editing();
        let mut look = self.gm.graphics;
        if editing || !self.world.id.get().clouds {
            look.clouds = 0.0;
        }
        look.sand = self.sandstorm(now);
        let pixels = Vec2::new(size.0 as f32, size.1 as f32);
        gfx.set_look(look);
        gfx.now = now;
        gfx.blur = self.shake_blur;
        // The dead see a pale world, and its colour comes back with their life. In a match they
        // watch the others fight on.
        let (to, rate) = match (self.hero.dead(), self.ui.arena.fighting()) {
            (true, false) => (1.0, 0.0025),
            (true, true) => (0.5, 0.0025),
            _ => (0.0, 0.0035),
        };
        let step = (1.0 - (-rate * (now - self.pale.1).max(0.0)).exp()) as f32;
        self.pale = (self.pale.0 + (to - self.pale.0) * step, now);
        gfx.pale = if self.pale.0 < 0.004 {
            0.0
        } else {
            self.pale.0
        };
        gfx.front = None;
        gfx.daylight = None;
        gfx.slabs = None;
        if !editing && let Some(front) = &mut self.front {
            if !front.kept {
                front.kept = true;
                gfx.keep_view();
            }
            gfx.front = Some((front.gust, front.sweep(now))).filter(|(_, [_, gone])| *gone < 1.0);
            if gfx.front.is_some() {
                gfx.slabs = front.slabs(camera, pixels, self.hero.pos, gfx.keeps_view(), now);
            }
        }
        let far = editing && self.gm.editor.far();
        gfx.set_water(self.world.id, || self.world.take_water());
        let w = &self.world;
        let view_max = camera.origin + pixels / camera.scale;
        gfx.water_in_view = !far && w.has_water_in(camera.origin, view_max);
        self.hovered = (!far).then(|| self.pointed(camera)).flatten();
        if far {
            self.draw_overview(gfx, camera);
        } else {
            self.build(gfx, camera, size, now);
        }
        let ui = ui_scale(size, self.ui.prefs.interface);
        self.build_ui(gfx, camera, pixels / ui, ui, now);
    }

    fn build(&mut self, gfx: &mut Gfx, camera: &Camera, size: (u32, u32), now: f64) {
        let view_min = camera.origin;
        let view_max = camera.origin + Vec2::new(size.0 as f32, size.1 as f32) / camera.scale;
        let editing = self.editing();
        let figures = self.editor_figures(camera);
        // Pre-warm equipped projectile textures so the first throw never drops initial frames.
        let shooter = self.shooter();
        let live_mouse = self.game_mouse(camera);
        let hover_keg = live_mouse
            .filter(|_| !self.ui.over_ui() && !editing)
            .and_then(|p| self.keg_at(p, false))
            .map(|k| k.id);
        let reach = self.reach_view(live_mouse, now);
        let standing = self.standing(now);
        let outlined = self
            .hovered
            .filter(|_| {
                !reach
                    .as_ref()
                    .is_some_and(|v| v.aim.is_some() && !v.shape.picks())
            })
            .map(|u| (u, self.foe(u)));
        let marked = self
            .marked
            .filter(|&(target, _)| self.target_alive(target))
            .and_then(|(target, since)| {
                let size = match target {
                    Target::Monster(i) => (self.monsters[i].height() / 95.0).clamp(1.0, 2.0),
                    Target::Peer(_) => 1.0,
                };
                Some((self.aim_point(Aim::Role(target))?, size, since))
            });
        let ropes = self.rope_lines(now);
        let f = &mut self.frame;
        f.clear();
        f.depth_origin = gfx::ground_depth((view_min + view_max) / 2.0, 0.0);
        f.view = Some((view_min, view_max));

        let w = &self.world;
        let tile = Vec2::splat(w.tile_px);
        // `CSceneLayer::Show`: the view moves over each back puzzle by its share, around the
        // map's middle. Its puzzles only cover what a 1024×768 screen sees, so a bigger view
        // sees that much of them, enlarged, as if they were far away.
        let view_mid = (view_min + view_max) / 2.0;
        let view = view_max - view_min;
        let middle = Vec2::new(32.0 * w.width as f32, 16.0 * w.height as f32);
        let enlarge = (view / Vec2::new(1024.0, 768.0)).max_element().max(1.0);
        let seen = view / enlarge;
        let sky = w.id.get().air.as_ref().map(|air| air::Sky {
            air,
            world: w,
            min: view_min,
            max: view_max,
            t: (now / 1000.0 % 100_000.0) as f32,
        });
        let mut daylight = None;
        for back in &w.backs {
            let count = IVec2::new(back.tiles_w, back.tiles_h);
            let size = count.as_vec2() * tile;
            let rolls = back.roll != Vec2::ZERO;
            // By half screen pixels, so that the ground it shows through isn't redrawn each frame.
            let half = 0.5 / f64::from(enlarge * camera.scale);
            let shift = ((back.roll.as_dvec2() * now / half).floor() * half)
                .rem_euclid(size.as_dvec2())
                .as_vec2();
            let origin = back.origin + shift;
            let mut look = middle + (view_mid - middle) * back.follow;
            if !rolls {
                look = look
                    .min(origin + size - seen / 2.0)
                    .max(origin + seen / 2.0);
            }
            let mut t0 = ((look - seen / 2.0 - origin) / tile).floor().as_ivec2();
            let mut t1 = ((look + seen / 2.0 - origin) / tile).ceil().as_ivec2();
            if !rolls {
                t0 = t0.max(IVec2::ZERO);
                t1 = t1.min(count);
            }
            if let Some(sky) = &sky {
                let on_back = |p| view_mid + (origin + p - look) * enlarge;
                daylight = daylight.or_else(|| sky.daylight(on_back));
            }
            for ty in t0.y..t1.y {
                for tx in t0.x..t1.x {
                    let i = IVec2::new(tx, ty).rem_euclid(count);
                    if let Some(path) = &back.tiles[(i.y * count.x + i.x) as usize]
                        && let Some((_, uv)) = gfx.ground_tile(path)
                    {
                        let at = origin + tile * Vec2::new(tx as f32, ty as f32);
                        let pos = view_mid + (at - look) * enlarge;
                        f.quad(path, pos, tile * enlarge + 0.5 / camera.scale, uv, [1.0; 4]);
                    }
                }
            }
        }
        f.end_sky();
        gfx.daylight = daylight;
        if let Some(sky) = &sky {
            air::behind(gfx, f, sky);
        }
        let t0 = ((view_min - w.tile_origin) / tile)
            .floor()
            .as_ivec2()
            .max(IVec2::ZERO);
        let t1 = ((view_max - w.tile_origin) / tile)
            .ceil()
            .as_ivec2()
            .min(IVec2::new(w.tiles_w, w.tiles_h));
        // Tiles load on worker threads, so a tile asked for only once it is in view shows the
        // clear colour for a frame or more. Ask a ring ahead; a cell is twice as wide as tall,
        // so the view crosses tiles twice as fast sideways.
        let r0 = (t0 - IVec2::new(2, 1)).max(IVec2::ZERO);
        let r1 = (t1 + IVec2::new(2, 1)).min(IVec2::new(w.tiles_w, w.tiles_h));
        let mut ground = Vec::new();
        for ty in r0.y..r1.y {
            for tx in r0.x..r1.x {
                if let Some(path) = &w.tiles[(ty * w.tiles_w + tx) as usize]
                    && let Some((_, uv)) = gfx.ground_tile(path)
                    && (t0.x..t1.x).contains(&tx)
                    && (t0.y..t1.y).contains(&ty)
                {
                    let at = w.tile_origin + tile * Vec2::new(tx as f32, ty as f32);
                    ground.push((path.as_str(), at, tile, uv));
                }
            }
        }
        for &(path, at, size, uv) in &ground {
            f.quad(path, at, size + 0.5 / camera.scale, uv, [1.0; 4]);
        }

        if w.id.key() == "subclass_center" && w.id.get().art == "forum" {
            banners::draw(w, &self.vfs, gfx, f);
        }
        f.end_ground();
        // Roles' shadows fall on the ground only, not on far back layers seen through it.
        if w.backs.is_empty() {
            let corners = [
                view_min,
                Vec2::new(view_max.x, view_min.y),
                view_max,
                Vec2::new(view_min.x, view_max.y),
            ];
            f.soft("white", gfx::Soft::Ground, &air::quad(corners, [1.0; 4]));
        } else {
            for &(path, at, size, uv) in &ground {
                f.soft(
                    path,
                    gfx::Soft::Ground,
                    &air::tile_quad(air::rect(at, size), uv, [1.0; 4]),
                );
            }
        }

        let shown_drag = self
            .drag_mark
            .filter(|&(_, _, is_jump)| is_jump || self.drag_active)
            .map(|(fallback_pos, fallback_ground, is_jump)| {
                // Reproject using the current frame's camera so the ring never lags behind the cursor
                // while the hero runs or the camera scrolls.
                match live_mouse {
                    Some(p) => (
                        p,
                        self.world.stacked(self.world.world_to_cell(p)) as f32,
                        is_jump,
                    ),
                    None => (fallback_pos, fallback_ground, is_jump),
                }
            });
        let margin = Vec2::splat(800.0);
        let mut visible_idx = Vec::new();
        w.sprites_in(view_min - margin, view_max, &mut visible_idx);
        let visible: Vec<&world::Sprite> = visible_idx.iter().map(|&i| &w.sprites[i]).collect();
        let mut visible_eff_idx = Vec::new();
        w.effects_in(view_min - margin, view_max + margin, &mut visible_eff_idx);
        let visible_effects: Vec<&world::MapEffect> =
            visible_eff_idx.iter().map(|&i| &w.effects[i]).collect();
        let hero_cell = self.hero.visual_cell(w);
        // The hero, the monsters and other heroes in view, each with the part whose base it
        // stands on.
        let in_view = |p: Vec2| {
            p.cmpge(view_min - margin / 4.0).all() && p.cmple(view_max + margin / 2.0).all()
        };
        let mut roles: Vec<(IVec2, Role)> = vec![(hero_cell, Role::Hero)];
        // Share only exact poses within this frame. Position is applied during upload.
        let mut unique = HashMap::new();
        let mut jobs = Vec::new();
        let mut stands = Vec::new();
        for (i, m) in self.monsters.iter_mut().enumerate() {
            if editing || !m.shown(now) || !in_view(m.pos) {
                continue;
            }
            let mut pose = m.pose(now, &self.vfs, &self.db);
            // Every hull is let go before its mesh is built again, and comes back as that is drawn.
            m.set_hull(role::Hull::default());
            let at = w.world_to_cell(m.pos);
            let stand = m.drawn_at(now);
            let key = (
                m.kind.npc,
                m.kind.look,
                m.kind.size,
                pose.action,
                pose.frame.to_bits(),
                pose.facing_deg.to_bits(),
                pose.lift.to_bits(),
                pose.ground.to_bits(),
                pose.fade
                    .map(|(action, frame, w)| (action, frame.to_bits(), w.to_bits())),
            );
            let slot = *unique.entry(key).or_insert_with(|| {
                let slot = jobs.len();
                pose.feet = Vec2::ZERO;
                jobs.push((m, pose));
                slot
            });
            stands.push((slot, stand));
            roles.push((at, Role::Monster(i, slot)));
        }
        for (kind, m) in &mut self.gm.editor.figures {
            let mut cells = figures.iter().filter(|f| f.0 == *kind).peekable();
            if cells.peek().is_none() {
                continue;
            }
            let pose = Pose {
                feet: Vec2::ZERO,
                ground: 0.0,
                ..m.pose(now, &self.vfs, &self.db)
            };
            let slot = jobs.len();
            jobs.push((m, pose));
            roles.extend(cells.map(|&(_, cell)| (cell, Role::Figure(slot, cell))));
        }
        let look = *gfx.look();
        let monster_slots = jobs.len();
        f.monsters.resize_with(monster_slots, Default::default);
        f.monsters.iter_mut().for_each(|m| m.stands.clear());
        for (slot, at) in stands {
            f.monsters[slot].stands.push(at);
        }
        let mut figures: Vec<_> = jobs
            .into_iter()
            .zip(&mut f.monsters)
            .map(|((m, pose), mesh)| (m.model(), pose, Some(mesh)))
            .collect();
        let peer_fig_start = figures.len();
        let (peer_count, npc_count) = (self.online.peers.len(), self.online.npcs.len());
        let mut peer_indices = Vec::new();
        for (i, p) in self.online.peers.iter_mut().enumerate() {
            p.model.ready = None;
            if in_view(p.hero.pos) {
                p.hull.clear();
                roles.push((p.hero.visual_cell(w), Role::Peer(i)));
                let (model, pose) = p.hero.draw_pose(now, &mut p.model, &self.db, w);
                peer_indices.push(i);
                figures.push((model, pose, None));
            }
        }
        let npc_fig_start = figures.len();
        let mut npc_indices = Vec::new();
        for (i, n) in self.online.npcs.iter_mut().enumerate() {
            n.model.ready = None;
            if in_view(n.pos) {
                n.hull.clear();
                roles.push((n.cell, Role::Npc(i)));
                let pose = n.pose(now, &self.db);
                npc_indices.push(i);
                figures.push((&mut n.model, pose, None));
            }
        }
        let mut warmed_slots = vec![false; monster_slots];
        in_threads(&mut figures, |(model, pose, monster)| {
            if let Some(monster) = monster {
                let views = monster.stands.drain(..);
                let views = views.map(|at| (view_min - at, view_max - at)).collect();
                build_monster(model, pose, &look, monster, views);
                return;
            }
            model.rebuild(pose, &look, Some((view_min, view_max)));
            model.ready = Some(pose.feet);
        });
        let mut peer_poses: Vec<Option<Pose>> =
            std::iter::repeat_with(|| None).take(peer_count).collect();
        let mut npc_poses: Vec<Option<Pose>> =
            std::iter::repeat_with(|| None).take(npc_count).collect();
        let mut fig_iter = figures.into_iter().skip(peer_fig_start);
        for i in peer_indices {
            peer_poses[i] = fig_iter.next().map(|(_, pose, _)| pose);
        }
        debug_assert_eq!(
            peer_fig_start + peer_poses.iter().filter(|p| p.is_some()).count(),
            npc_fig_start
        );
        for i in npc_indices {
            npc_poses[i] = fig_iter.next().map(|(_, pose, _)| pose);
        }
        let visible_parts: Vec<usize> = visible
            .iter()
            .enumerate()
            .filter_map(|(i, s)| (s.part && !s.deck).then_some(i))
            .collect();
        let find_part = |c: IVec2| {
            visible_parts
                .iter()
                .copied()
                .find(|&i| visible[i].base.contains(c))
        };
        let is_stable = w.id.key() == "stable";
        let hosts: Vec<Option<usize>> = roles
            .iter()
            .map(|&(c, role)| {
                // The near stalls share long fence sprites. Draw each horse
                // just after its fence, even at the sprite's left end.
                if is_stable && c.y == 34 && matches!(role, Role::Npc(_)) {
                    return visible
                        .iter()
                        .position(|s| s.base.contains(IVec2::new(c.x, 32)));
                }
                find_part(c)
            })
            .collect();
        let item_margin = Vec2::splat(64.0);
        let mut hosted_items: Vec<(usize, &GroundItem)> = Vec::new();
        let mut hero_items: Vec<&GroundItem> = Vec::new();
        let mut free_items: Vec<&GroundItem> = Vec::new();
        for g in &self.ground {
            let p = w.cell_to_world(g.cell) - Vec2::new(0.0, w.stacked(g.cell) as f32);
            if !(p.cmpge(view_min - item_margin).all() && p.cmple(view_max + item_margin).all()) {
                continue;
            }
            if let Some(h) = find_part(g.cell) {
                hosted_items.push((h, g));
            } else if g.cell == hero_cell {
                hero_items.push(g);
            } else {
                free_items.push(g);
            }
        }
        let mut bases: Vec<world::Base> = visible.iter().map(|s| s.base).collect();
        let eff_start = bases.len();
        bases.extend(visible_effects.iter().map(|e| e.base));
        let item_start = bases.len();
        bases.extend(
            free_items
                .iter()
                .map(|g| world::Base::new(g.cell.x, g.cell.y, (1, 1))),
        );
        if let Some(shooter) = shooter {
            let ammo = if is_bow(shooter) {
                self.ui.inv.arrows().map_or(1050000, |s| s.id)
            } else {
                shooter
            };
            let art = self.effects.arrow(shooter, ammo);
            self.effects.prepare(gfx, &art.model);
            if let Some(trail) = &art.trail {
                self.effects.prepare(gfx, trail);
            }
            if let Some(target_fx) = &art.target_effect {
                self.effects.prepare(gfx, target_fx);
            }
        }
        let flying = self
            .arrows
            .iter()
            .chain(&self.others_arrows)
            .chain(self.casts.iter().flat_map(|c| &c.arrows));
        for arrow in flying.clone().filter(|arrow| !arrow.launched) {
            self.effects.prepare(gfx, &arrow.art.model);
            if let Some(trail) = &arrow.art.trail {
                self.effects.prepare(gfx, trail);
            }
        }
        enum DrawExtra<'a> {
            Arrow(&'a Arrow, Vec2, f32, f32),
            Storm(&'a str, Vec2, f64),
            Ground(&'a str, Vec2, f32, f64, f32),
            Placed(&'a Placed),
            Snare(snare::Shown),
            Flame(Vec2, u32, f64),
            Crack(Vec2, u32, f64),
            Wood(Vec2, f32, keg::Break),
        }
        let extra_start = bases.len();
        let mut extras: Vec<DrawExtra<'_>> = Vec::new();
        for arrow in flying {
            if !arrow.launched || now < arrow.release {
                continue;
            }
            let Some((target, to)) =
                arrow.destination(&self.world, &self.hero, &self.monsters, &self.online.peers)
            else {
                continue;
            };
            let (pos, progress) = arrow.flight(to, now);
            if progress >= 1.0 {
                continue;
            }
            let ground = arrow.from.lerp(target, progress.min(1.0));
            let cell = w.world_to_cell(ground);
            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
            extras.push(DrawExtra::Arrow(
                arrow,
                pos,
                role::facing(to - arrow.origin) + arrow.art.turn,
                gfx::ground_depth(ground, ground.y - pos.y),
            ));
        }
        let mut cast_fx = Vec::new();
        let mut traces = Vec::new();
        // Ground effects with the cell they stand on, to draw after the roles they wrap.
        let mut wraps: Vec<(usize, IVec2, i32)> = Vec::new();
        for trap in &self.sprung {
            let at = trap.lies(now);
            let cell = rules::geo::cell(at);
            let stacked = w.stacked(cell) as f32;
            extras.push(DrawExtra::Snare(trap.shown(w.point_at(at), stacked, now)));
            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
        }
        for &(at, since, burst) in &self.splinters {
            let cell = rules::geo::cell(at);
            let at = w.point_at(at) - Vec2::Y * w.stacked(cell) as f32;
            wraps.push((bases.len(), cell, WRAP_CELLS));
            extras.push(DrawExtra::Wood(at, (now - since) as f32, burst));
            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
        }
        for &(name, at, since) in &self.puffs {
            let cell = w.world_to_cell(at);
            let at = at - Vec2::Y * w.stacked(cell) as f32;
            wraps.push((bases.len(), cell, WRAP_CELLS));
            let depth = gfx::ground_depth(at, 0.0);
            extras.push(DrawExtra::Ground(name, at, 0.0, now - since, depth));
            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
        }
        for placed in &self.placed {
            if placed.skill == skill::SHIELD_WALL {
                let age = (now - placed.since).min(SHIELD_HELD_MS);
                for pos in placed.shields(w) {
                    let cell = w.world_to_cell(pos);
                    let at = pos - Vec2::Y * w.stacked(cell) as f32;
                    wraps.push((bases.len(), cell, 1));
                    let depth = gfx::ground_depth(pos, 0.0);
                    extras.push(DrawExtra::Ground(SHIELD, at, 0.0, age, depth));
                    bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                }
            } else if placed.skill == skill::FIRE_WALL {
                let count = placed.toward.length().round().max(1.0) as u32;
                for i in 0..=count {
                    let at = placed.at + placed.toward * i as f32 / count as f32;
                    let cell = at.round().as_ivec2();
                    extras.push(DrawExtra::Flame(w.point_at(at), i, now - placed.since));
                    bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                }
            } else if !skill::wets(placed.skill) {
                let mut cell = placed.cell();
                extras.push(if placed.skill == skill::SNARE {
                    let (to, stacked) = (w.point_at(placed.at), w.stacked(cell) as f32);
                    let ours = placed.by == self.online.id || self.ui.teammate(placed.by);
                    let shown = snare::Shown {
                        seen: placed.seen(ours, now),
                        ..snare::Shown::new(to, stacked, placed.since, placed.hand, now)
                    };
                    cell = w.world_to_cell(shown.ground);
                    DrawExtra::Snare(shown)
                } else {
                    DrawExtra::Placed(placed)
                });
                bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
            }
        }
        for cast in &self.casts {
            let Some(magic) = self.ui.magics.get(&cast.id) else {
                continue;
            };
            let rank = &magic.ranks[cast.level];
            let art = &rank.art;
            // Warm upcoming trace/terrain/target textures while intone/flight runs.
            let extra = if cast.thrust {
                ["Rab_Est_att", "Rab_Est_acc"]
            } else {
                ["", ""]
            };
            for name in [
                art.trace_effect.as_str(),
                art.target_effect.as_str(),
                art.caster_special.as_str(),
                extra[0],
                extra[1],
            ]
            .into_iter()
            .chain(art.terrain_units.iter().map(|u| u.name.as_str()))
            {
                if !name.is_empty() {
                    self.effects.prepare(gfx, name);
                }
            }
            let age = now - cast.start;
            if age < 0.0 {
                continue;
            }
            let caster = cast
                .replay
                .filter(|&id| id != self.online.id)
                .map(Target::Peer);
            let Some((target, lift)) =
                cast.aim
                    .point(&self.world, &self.hero, &self.monsters, &self.online.peers)
            else {
                continue;
            };
            let to = target - Vec2::new(0.0, lift);
            let intone_ms = rank.intone;
            if cast.id == skill::FLAME_STEP {
                // The ground it left burns on, a ring of fire for each time it hits.
                let cell = w.world_to_cell(cast.from);
                for ring in 0..rank.times {
                    let age = age - f64::from(ring) * 1000.0;
                    if (0.0..1500.0).contains(&age) {
                        wraps.push((bases.len(), cell, WRAP_CELLS));
                        extras.push(DrawExtra::Storm(FLAMES, cast.from, age));
                        bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                    }
                }
            }
            if cast.id == skill::EARTH_SPLITTER {
                let (from, aim) = (w.cell_at(cast.from), w.cell_at(target));
                let dir = (aim - from).normalize_or_zero();
                let age = age - skill::LINE_IMPACT_MS;
                let length = rank.range as f32;
                let count = length.ceil() as u32;
                for i in 0..count {
                    let along = 1.0 + (length - 1.0) * i as f32 / (count - 1) as f32;
                    let pos = w.point_at(from + dir * along);
                    let age = age - f64::from(i) * 40.0;
                    if (0.0..skill::ERUPTS_MS + CRACK_LASTS_MS).contains(&age) {
                        let cell = w.world_to_cell(pos);
                        extras.push(DrawExtra::Crack(pos, i, age));
                        bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                    }
                }
            }
            if !cast.bolt {
                if magic.sort != skill::STORM && (age < intone_ms || intone_ms == 0.0) {
                    cast_fx.push((
                        caster,
                        art.intone_effect.as_str(),
                        0.0,
                        age,
                        intone_ms > 0.0,
                        0.0,
                        1.0,
                    ));
                }
                let reach = match (cast.id, magic.sort) {
                    (skill::TWOFOLD | skill::SUPER_TWOFOLD, _) | (_, skill::RADIANT_PALM) => {
                        Some((cast.forward_angle(), cast.from, cast.lift))
                    }
                    // Ia_cast plants the dagger at the center of the storm, on a bridge too.
                    (_, skill::STORM) => Some((0.0, target, lift)),
                    (skill::TIDE, _) => Some((cast.forward_angle(), cast.from, cast.lift)),
                    // They break out of the ground it cast on.
                    (_, skill::AREA | skill::WHIRLWIND_KICK) if cast.aim == Aim::Hero => {
                        Some((0.0, cast.from, cast.lift))
                    }
                    _ => None,
                };
                if let Some((angle, from, lift)) = reach {
                    let effect = if magic.sort == skill::STORM {
                        art.intone_effect.as_str()
                    } else {
                        art.caster_effect.as_str()
                    };
                    // It reaches the targets, so it is laid as a ground effect to meet them in depth.
                    let cell = w.world_to_cell(from);
                    let at = from - Vec2::new(0.0, lift);
                    wraps.push((bases.len(), cell, WRAP_CELLS));
                    extras.push(DrawExtra::Ground(
                        effect,
                        at,
                        angle,
                        age,
                        gfx::ground_depth(from, lift),
                    ));
                    bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                } else {
                    let (effect, angle, fade) = match magic.sort {
                        // Rab_Est_att is attached to the dashing role (`CRole::AddBodyEffect` with `(dir + 6) % 8`).
                        skill::BLADE_TEMPEST if !art.caster_special.is_empty() => {
                            (art.caster_special.as_str(), cast.facing, 0.0)
                        }
                        _ if cast.thrust => ("Rab_Est_att", cast.facing, 0.0),
                        // Its light turns with the blade.
                        skill::REAP => (art.caster_effect.as_str(), cast.facing, 0.0),
                        _ => (art.caster_effect.as_str(), 0.0, 0.0),
                    };
                    let wide = if magic.sort == skill::DRAGON_WHIRL {
                        rank.range as f32 / effect::SPIN_LIGHT
                    } else {
                        1.0
                    };
                    cast_fx.push((caster, effect, angle, age, false, fade, wide));
                }
            }
            let lead = if magic.represent == skill::THROWN {
                rank.trace_delay
            } else {
                0.0
            };
            if magic.sort == skill::CROSS {
                let weapon = match caster {
                    None => self.model.right_id(),
                    Some(Target::Peer(id)) => self
                        .online
                        .peers
                        .iter()
                        .find(|p| p.id == id)
                        .and_then(|p| p.model.right_id()),
                    _ => None,
                }
                .unwrap_or(614010);
                let models = self.effects.cross_swords(weapon);
                let elapsed = age - intone_ms - rank.trace_delay;
                if let Some(blades) = skill::blades(magic.sort, rank.distance, rank.range)
                    && elapsed < blades.ms()
                {
                    for model in models {
                        self.effects.prepare(gfx, model);
                    }
                    if elapsed >= 0.0 {
                        let (caster_pos, caster_lift) = match caster {
                            None => (self.hero.pos, self.hero.lift()),
                            Some(Target::Peer(id)) => self
                                .online
                                .peers
                                .iter()
                                .find(|p| p.id == id)
                                .map_or((cast.from, cast.lift), |p| (p.hero.pos, p.hero.lift())),
                            _ => (cast.from, cast.lift),
                        };
                        let toward = -cast.forward_angle().to_radians();
                        let reach = skill::cross_reach(rank.distance) as f32 * skill::CELL;
                        let end = Vec2::from_angle(toward) * reach;
                        let home = (caster_pos - cast.from) * GROUND;
                        let off = skill::cross_at(end, home, elapsed);
                        let t = (elapsed / blades.ms()) as f32;
                        let lift = cast.lift + (caster_lift - cast.lift) * (t * 2.0 - 1.0).max(0.0);
                        let at = cast.from + off / GROUND - Vec2::Y * (lift + 60.0);
                        let facing = role::facing(if t < 0.5 { end } else { home - end } / GROUND);
                        for model in models {
                            traces.push((
                                std::borrow::Cow::Owned(model.clone()),
                                at,
                                facing,
                                elapsed,
                            ));
                        }
                    }
                }
            }
            let flown = age - intone_ms - lead;
            if !cast.thrust
                && !art.trace_effect.is_empty()
                && flown >= 0.0
                && flown < cast.flight - lead
            {
                let (mut high, low) = art.trace_heights;
                if high == 0.0 && magic.represent == skill::LIGHT_CHAIN {
                    high = low;
                }
                let from = cast.from - Vec2::new(0.0, cast.lift + high);
                let to = to - Vec2::new(0.0, low);
                let progress = rank.progress(magic.represent, flown, cast.flight - lead);
                let mut at = from.lerp(to, progress);
                if art.trace_parabola {
                    let peak = (from.distance(to) * 0.35).clamp(45.0, 140.0);
                    at.y -= peak * (std::f32::consts::PI * progress.clamp(0.0, 1.0)).sin();
                }
                traces.push((
                    std::borrow::Cow::Borrowed(art.trace_effect.as_str()),
                    at,
                    cast.trace_angle(to - from),
                    flown,
                ));
            }
            let landed = now - cast.start - intone_ms - cast.flight;
            let terrain =
                if cast.missed && !art.miss.is_empty() && !matches!(magic.sort, skill::STATUS) {
                    &art.miss
                } else {
                    &art.terrain_units
                };
            if !terrain.is_empty() && landed >= 0.0 {
                if magic.sort == skill::DANCE {
                    self.effects.prepare(gfx, "Evendanceapp");
                    let gap = rank.trace_delay.max(1.0);
                    let (from, aim) = (w.cell_at(cast.from), w.cell_at(target));
                    let waves = rank.times.max(1);
                    let facing = cast.forward_angle();
                    let mut lay = |name, pos: Vec2, age: f64| {
                        if age >= 0.0 {
                            let cell = w.world_to_cell(pos);
                            extras.push(DrawExtra::Ground(
                                name,
                                pos,
                                facing,
                                age,
                                gfx::ground_depth(pos, 0.0),
                            ));
                            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                        }
                    };
                    for wave in 0..waves {
                        let pos = w.point_at(skill::dance_wave(from, aim, wave));
                        let warn_age = landed - f64::from(wave) * gap;
                        if (0.0..gap).contains(&warn_age) {
                            lay("Evendanceapp", pos, warn_age);
                        }
                        let burst_age = landed - f64::from(wave + 1) * gap;
                        if burst_age >= 0.0 {
                            for unit in terrain {
                                lay(&unit.name, pos, burst_age - unit.delay_ms);
                            }
                        }
                    }
                } else if magic.sort == skill::STORM {
                    if landed < f64::from(skill::STORM_PULSES) * skill::STORM_PULSE_MS
                        && let Aim::Ground(at) = cast.aim
                    {
                        let cell = at.round().as_ivec2();
                        wraps.push((bases.len(), cell, WRAP_CELLS));
                        extras.push(DrawExtra::Storm(art.terrain_effect(), to, landed));
                        bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                    }
                } else {
                    let origin = cast.from - Vec2::new(0.0, cast.lift);
                    let base_age = if magic.sort == skill::VORTEX {
                        now - cast.pulse_at
                    } else {
                        landed
                    };
                    // Thrown blades fly past roles all the way.
                    let wrap = match magic.sort {
                        skill::WAVE => rank.distance,
                        skill::VORTEX => rank.range,
                        skill::SPIN => rank.distance,
                        _ => WRAP_CELLS,
                    };
                    let mut lay = |name, pos: Vec2, facing: f32, age: f64| {
                        if age >= 0.0 {
                            let cell = w.world_to_cell(pos);
                            wraps.push((bases.len(), cell, wrap));
                            extras.push(DrawExtra::Ground(
                                name,
                                pos,
                                facing,
                                age,
                                gfx::ground_depth(pos, 0.0),
                            ));
                            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                        }
                    };
                    if magic.sort == skill::LINE {
                        // A line slash lies along its exact way as far as it hits: its farthest
                        // unit's art every `LINE_SPACING` out, each as the front gets there, and
                        // its flowers as laid. The art is flat, so it faces the viewer: FastBlade's
                        // beams stand upright, ScentSword's swords lean `\` and flip to lean across.
                        let dir = (w.cell_at(target) - w.cell_at(cast.from)).normalize_or_zero();
                        let reach = rank.range.max(4) as f32;
                        let far = terrain
                            .iter()
                            .filter(|u| !u.flower())
                            .map(|u| u.offset.x.abs())
                            .fold(0.0, f32::max)
                            .max(1.0);
                        let way = rules::geo::screen(dir);
                        let across = if way.y.abs() * 20.0 < way.x.abs() {
                            way.x > 0.0
                        } else {
                            way.x * way.y < 0.0
                        };
                        let facing = if cast.id == skill::SCENT_SWORD && !across {
                            180.0
                        } else {
                            0.0
                        };
                        for unit in terrain.iter().filter(|u| u.flower()) {
                            let along = unit.offset.x.abs() / far * reach;
                            lay(
                                &unit.name,
                                origin + rules::geo::screen(dir * along),
                                0.0,
                                base_age - unit.delay_ms,
                            );
                        }
                        if let Some(unit) = terrain
                            .iter()
                            .filter(|u| !u.flower())
                            .max_by(|a, b| a.offset.x.abs().total_cmp(&b.offset.x.abs()))
                        {
                            let n = (reach / skill::LINE_SPACING).round().max(1.0) as usize;
                            for k in 1..=n {
                                let along = reach * k as f32 / n as f32;
                                let age = base_age - skill::line_front_ms(along, reach);
                                let age = if cast.id == skill::SCENT_SWORD && age >= 0.0 {
                                    age * skill::SWORD_PACE + skill::SWORD_SKIP_MS
                                } else {
                                    age
                                };
                                lay(
                                    &unit.name,
                                    origin + rules::geo::screen(dir * along),
                                    facing,
                                    age,
                                );
                            }
                        }
                    } else {
                        // Shuriken Vortex replays cyclonehandattack.tme at the hero each pulse;
                        // directional TME (`S2DR45VP`) projects unit.offset.x along the aim vector,
                        // and `CTerainEffectUnit::Process` turns every unit the attacker's way.
                        let step = art.dir_terrain.then(|| {
                            (
                                s2dr45vp_step(target - cast.from) / 32.0,
                                cast.forward_angle(),
                            )
                        });
                        for unit in terrain {
                            let (pos, facing) = if let Some((per, angle)) = step {
                                (origin + per * unit.offset.x.abs(), angle)
                            } else {
                                let (anchor, angle) =
                                    if matches!(magic.sort, skill::VORTEX | skill::SPIN) {
                                        (origin, cast.forward_angle())
                                    } else {
                                        (to, 0.0)
                                    };
                                let off = Vec2::new(unit.offset.x, unit.offset.y * 0.5);
                                (anchor + off, angle)
                            };
                            lay(&unit.name, pos, facing, base_age - unit.delay_ms);
                        }
                    }
                }
            }
            if magic.sort == skill::SKILL_SHOT {
                // Its art is the client's tornado on whom it hit; here it goes the way itself.
                let along = (landed / skill::SHOT_CELL_MS) as f32;
                let reach = rank.distance as f32;
                if (0.0..reach).contains(&along) {
                    let dir = (w.cell_at(target) - w.cell_at(cast.from)).normalize_or_zero();
                    let pos = cast.from + rules::geo::screen(dir * along);
                    let cell = w.world_to_cell(pos);
                    wraps.push((bases.len(), cell, WRAP_CELLS));
                    extras.push(DrawExtra::Ground(
                        art.target_effect.as_str(),
                        pos,
                        0.0,
                        landed,
                        gfx::ground_depth(pos, 0.0),
                    ));
                    bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                }
                continue;
            }
            for &(target, at) in &cast.struck {
                // CMagicEffectBase::ProcessRole3DEffectOfTarget adds body FX without a turn.
                let hit = if cast.thrust {
                    "Rab_Est_acc"
                } else {
                    art.target_effect.as_str()
                };
                cast_fx.push((target, hit, 0.0, now - at, false, 0.0, 1.0));
            }
        }
        let extra_end = extra_start + extras.len();
        let (fx, vfs, icons) = (&mut self.effects, &self.vfs, &self.map_icons);
        for (target, name, at) in &self.hit_fx {
            cast_fx.push((*target, name.as_str(), 0.0, now - *at, false, 0.0, 1.0));
        }
        if let Some(trip) = &self.trip {
            cast_fx.push((None, trip::UNDERWAY, 0.0, now - trip.since, true, 0.0, 1.0));
        }
        // Where each role is drawn: right after its host part, or at its own base.
        let mut slots = Vec::with_capacity(roles.len());
        for (&(c, _), host) in roles.iter().zip(&hosts) {
            slots.push(host.unwrap_or_else(|| {
                bases.push(world::Base::new(c.x, c.y, (1, 1)));
                bases.len() - 1
            }));
        }
        let mut role_head = vec![usize::MAX; bases.len()];
        let mut role_next = vec![usize::MAX; roles.len()];
        for (r, &slot) in slots.iter().enumerate().rev() {
            role_next[r] = role_head[slot];
            role_head[slot] = r;
        }
        let mut order = world::order(&bases);
        let deck = |i: usize| visible.get(i).is_some_and(|s| s.deck);
        order.sort_by_key(|&i| !deck(i));
        let decks = order.partition_point(|&i| deck(i));
        // Some of a gate's pictures have their base beside the way through, not before it.
        for (&slot, &(c, _)) in slots.iter().zip(&roles) {
            let Some([a, b]) = w.gate_at(c).filter(|_| slot >= visible.len()) else {
                continue;
            };
            let wall = |i: usize| visible.get(i).is_some_and(|s| s.base.of_gate(a, b));
            let from = order.iter().position(|&i| i == slot);
            let to = order[decks..]
                .iter()
                .position(|&i| wall(i))
                .map(|i| i + decks);
            if let Some((from, to)) = from.zip(to).filter(|(from, to)| to < from) {
                order[to..=from].rotate_right(1);
            }
        }
        // One who jumps over a wall goes before it only once clear of it.
        for (&slot, &(_, role)) in slots.iter().zip(&roles) {
            let hero = match role {
                Role::Hero => &self.hero,
                Role::Peer(i) => &self.online.peers[i].hero,
                _ => continue,
            };
            if slot < visible.len() {
                continue;
            }
            for (sprite, behind) in hero.sides(now) {
                let Some(sprite) = w.sprites.get(sprite) else {
                    continue;
                };
                let wall = |&i: &usize| visible.get(i).is_some_and(|s| std::ptr::eq(*s, sprite));
                let at = order.iter().position(|&i| i == slot);
                let Some((at, wall)) = at.zip(order.iter().position(wall)) else {
                    continue;
                };
                if behind && wall < at {
                    order[wall..=at].rotate_right(1);
                } else if !behind && at < wall {
                    order[at..=wall].rotate_left(1);
                }
            }
        }
        if !wraps.is_empty() {
            let role_cells: Vec<(usize, IVec2)> = slots
                .iter()
                .zip(&roles)
                .map(|(&slot, &(c, _))| (slot, c))
                .collect();
            wrap_roles(&mut order, &wraps, &role_cells);
        }
        let outline = |f: &mut gfx::Frame, first, unit| {
            if let Some((hovered, foe)) = outlined
                && hovered == unit
            {
                f.outline(first, foe);
            }
        };
        let reflect = gfx.water_in_view && look.water > 0.0;
        let reflect_role = |f: &mut gfx::Frame, first, feet: Vec2| {
            if reflect && w.has_water_in(feet - Vec2::X * 48.0, feet + Vec2::new(48.0, 250.0)) {
                f.reflect_role(first, feet.y + gfx::BANK);
            }
        };
        // Draw occupied booth carpets underneath heroes and NPC flags.
        for n in &mut self.online.npcs {
            let ground = n.ground;
            if let Some((carpet, pos, hull)) = &mut n.carpet {
                let pose = Pose::still(*pos, ground, 225.0, (role::NPC_STANDBY, 0.0));
                hull.clear();
                *hull = draw_model_hull(carpet, &pose, gfx, f).1;
            }
        }
        for (n, i) in order.into_iter().enumerate() {
            if n == decks {
                if !editing && (!self.click_marks.is_empty() || shown_drag.is_some()) {
                    draw_click_marks(&self.click_marks, shown_drag, gfx, f, now);
                }
                if !editing && let Some((at, size, since)) = marked {
                    reach::mark(gfx, f, &self.world, (at, size), since, now);
                }
                if !editing {
                    draw_water(&self.placed, &self.world, gfx, f, now);
                    reach::standing(gfx, f, &self.world, &standing, now);
                    reach::marks(gfx, f, &self.world, &self.marks, false, now);
                }
                if !editing && let Some(view) = &reach {
                    view.draw(gfx, f, &self.world, 1.0, now);
                }
            }
            if let Some(s) = visible.get(i) {
                let at = if s.frames.len() > 1 && s.interval > 0 {
                    (now / s.interval as f64) as usize % s.frames.len()
                } else {
                    0
                };
                if let Some(size) = gfx.texture_size(&s.frames[at]) {
                    if (s.pos + size).cmpgt(view_min).all() {
                        let texture = &s.frames[at];
                        let mut quads = 1;
                        let mut feet = size.y;
                        if let Some(plant) = s.plant {
                            feet = plant.root.y.min(size.y);
                            quads = plant.sway(f, texture, s.pos, size, now / 1000.0, look.sand);
                        } else if texture == "data/map/mapobj/1-plain/plain/tomb02.dds" {
                            // The stray first row bleeds into the transparent gap when upscaled.
                            let trim = Vec2::Y * 4.0;
                            f.quad(
                                texture,
                                s.pos + trim,
                                size - trim,
                                [0.0, trim.y / size.y, 1.0, 1.0],
                                [1.0; 4],
                            );
                        } else {
                            // These decks end where the next begins, and both soft edges let
                            // the water through. Carry the two beams 1 pixel past the joint.
                            let joint = match texture.rsplit('/').next() {
                                Some("wbridge01.dds") => 446.0,
                                Some("wbridge03.dds") => 462.0,
                                _ => 0.0,
                            };
                            if joint > 0.0 {
                                for (top, bottom) in [(199.0, 222.0), (249.0, 284.0)] {
                                    f.quad(
                                        texture,
                                        s.pos + Vec2::new(joint - 1.0, top),
                                        Vec2::new(2.0, bottom - top),
                                        [
                                            (joint - 2.0) / size.x,
                                            top / size.y,
                                            (joint - 1.0) / size.x,
                                            bottom / size.y,
                                        ],
                                        [1.0; 4],
                                    );
                                }
                            }
                            f.sprite(texture, s.pos, size);
                        }
                        if reflect
                            && w.has_water_in(
                                s.pos + Vec2::Y * feet,
                                s.pos + Vec2::new(size.x, feet + feet.min(235.0)),
                            )
                        {
                            f.reflect_sprite(s.pos.y + feet, quads);
                        }
                        if s.deck && !w.backs.is_empty() {
                            let all = [0.0, 0.0, 1.0, 1.0];
                            let quad = air::tile_quad(air::rect(s.pos, size), all, [1.0; 4]);
                            f.soft(texture, gfx::Soft::Ground, &quad);
                        }
                    }
                    if s.frames.len() > 1 {
                        for (idx, other) in s.frames.iter().enumerate() {
                            if idx != at {
                                gfx.texture_size(other);
                            }
                        }
                    }
                }
                if !hosted_items.is_empty() {
                    for &(_, g) in hosted_items.iter().filter(|(host, _)| *host == i) {
                        Self::draw_ground_item(icons, fx, vfs, w, gfx, f, g, now);
                    }
                }
            } else if i >= eff_start && i < item_start {
                let e = visible_effects[i - eff_start];
                // The LoveStone draws it, round itself.
                if e.name == online::LOVE_STONE_FLYING {
                    continue;
                }
                let first = f.cut();
                fx.draw(vfs, gfx, f, &e.name, e.pos, None, now);
                // The Job Center pillar is painted into the ground. Its left edge
                // is 43 pixels right of the portal and leans 1 pixel per 25 down.
                if e.name == "Exit"
                    && w.id.get().art == "n-newplain"
                    && e.pos == w.cell_to_world(IVec2::new(273, 286))
                {
                    f.clip_effect(first, |p| 43.0 - (p - e.pos).dot(Vec2::new(1.0, 0.04)));
                }
            } else if i >= item_start && i < extra_start {
                let g = free_items[i - item_start];
                Self::draw_ground_item(icons, fx, vfs, w, gfx, f, g, now);
            } else if i >= extra_start && i < extra_end {
                match &extras[i - extra_start] {
                    DrawExtra::Arrow(arrow, pos, angle, depth) => {
                        let age = now - arrow.release;
                        if let Some(gear) = arrow.dagger {
                            let dagger = (&self.daggers, gear);
                            daggers::draw_thrown(dagger, gfx, f, *pos, *depth, age);
                            continue;
                        }
                        let trail = arrow.art.trail.as_deref();
                        let glow = trail.filter(|_| arrow.art.bright);
                        // ProcessArrow creates a small C3DMapSimpleObj, drawn at 65%.
                        for (name, wide) in std::iter::once(arrow.art.model.as_str())
                            .chain(trail)
                            .map(|name| (name, Vec3::ONE))
                            .chain(glow.map(|name| (name, Vec3::new(1.5, 3.0, 3.0))))
                        {
                            fx.draw_attached(
                                vfs,
                                gfx,
                                f,
                                name,
                                wide,
                                Mat4::IDENTITY,
                                *angle,
                                *pos,
                                0.65,
                                Some(*depth),
                                age,
                            );
                        }
                    }
                    DrawExtra::Storm(name, pos, age) => {
                        fx.draw(
                            vfs,
                            gfx,
                            f,
                            name,
                            *pos,
                            Some(gfx::ground_depth(*pos, 0.0)),
                            *age,
                        );
                    }
                    DrawExtra::Ground(name, pos, facing, age, depth) => {
                        fx.draw_once(
                            vfs,
                            gfx,
                            f,
                            name,
                            *pos,
                            *facing,
                            Some(*depth),
                            *age,
                            0.0,
                            1.0,
                        );
                    }
                    DrawExtra::Snare(shown) => {
                        let first = f.marks().0;
                        snare::draw(gfx, f, shown);
                        reflect_role(f, first, shown.ground - Vec2::Y * shown.stacked);
                    }
                    DrawExtra::Placed(p) if p.skill == skill::POWDER_KEG => {
                        let ground = w.point_at(p.at);
                        let at = ground - Vec2::Y * w.stacked(p.cell()) as f32;
                        let first = f.marks().0;
                        keg::draw(gfx, f, at, ground, (now - p.since) as f32);
                        reflect_role(f, first, at);
                        if hover_keg == Some(p.id) {
                            f.outline(first, p.by != self.online.id);
                        }
                    }
                    DrawExtra::Placed(p) if skill::leaves_dagger(p.skill) => {
                        daggers::draw_fallen(&self.daggers, gfx, f, w, p, now);
                    }
                    DrawExtra::Placed(placed) => {
                        Self::draw_knife(icons, w, gfx, f, placed);
                    }
                    DrawExtra::Wood(at, age, burst) => {
                        if matches!(burst, keg::Break::Blast) {
                            fx.draw_parts(
                                vfs,
                                gfx,
                                f,
                                "pro_tir_assflo",
                                Vec3::ONE,
                                Mat4::IDENTITY,
                                0.0,
                                *at,
                                0.52,
                                Some(gfx::ground_depth(*at, 0.0)),
                                f64::from(*age),
                                false,
                                0.0,
                                0.78,
                            );
                        }
                        keg::splinters(gfx, f, *at, *age, *burst);
                    }
                    DrawExtra::Crack(pos, i, age) => draw_crack(gfx, f, *pos, *i, *age),
                    DrawExtra::Flame(pos, i, age) => {
                        // It grows from its middle and dies down.
                        let rank = data::get().skill_of(skill::FIRE_WALL).map(|s| &s.ranks[0]);
                        let left = f64::from(rank.map_or(0, |r| r.times)) * 1000.0 - age;
                        let grown = (age / 250.0).min(left / 400.0).clamp(0.0, 1.0) as f32;
                        let at = *pos - Vec2::Y * 42.0 * grown;
                        let depth = gfx::ground_depth(*pos, 0.0);
                        draw_flame(gfx, f, at, 62.0 * grown, depth, i * 5, now);
                    }
                }
            }
            let mut r = role_head[i];
            while r != usize::MAX {
                let (_, role) = roles[r];
                r = role_next[r];
                match role {
                    Role::Hero | Role::Peer(_) => {
                        let (unit, numbers) = match role {
                            Role::Peer(i) => (Unit::Peer(i), &self.online.peers[i].numbers),
                            _ => (Unit::Hero, &self.hero_numbers),
                        };
                        let flare = zoomnum::flare(numbers, now);
                        let (id, hero, model, effects, target_filter, hull_out) = match role {
                            Role::Hero => {
                                for g in &hero_items {
                                    Self::draw_ground_item(icons, fx, vfs, w, gfx, f, g, now);
                                }
                                let mut eff = net::Effects::at(&self.status, now);
                                eff.ult = self.status.ult.map(|ult| ult.id);
                                eff.shackled &= self.hero.dead();
                                (
                                    self.online.id,
                                    &mut self.hero,
                                    &mut self.model,
                                    eff,
                                    None,
                                    &mut self.hero_hull,
                                )
                            }
                            Role::Peer(i) => {
                                let p = &mut self.online.peers[i];
                                let eff = p.hero.effects;
                                (
                                    p.id,
                                    &mut p.hero,
                                    &mut p.model,
                                    eff,
                                    Some(Target::Peer(p.id)),
                                    &mut p.hull,
                                )
                            }
                            _ => unreachable!(),
                        };
                        let dead = hero.dead();
                        let sunlit = w.gate_at(hero.visual_cell(w)).is_none();
                        let shown = hero.shown(now);
                        let (model, mut pose) = match role {
                            Role::Peer(i) => {
                                (hero.drawn_model(now, model), peer_poses[i].take().unwrap())
                            }
                            _ => hero.draw_pose(now, model, &self.db, w),
                        };
                        hull_out.clear();
                        let first = f.counts().0;
                        f.glow = flare;
                        let layer = if effects.invisible {
                            draw_model_alpha(model, &pose, gfx, f, 0.45, sunlit)
                        } else {
                            let alpha = if effects.protected { 0.7 } else { 1.0 };
                            let tint = [1.0, 1.0, 1.0, alpha * shown];
                            let (layer, built) =
                                draw_model_with(model, &pose, gfx, f, tint, sunlit);
                            *hull_out = built;
                            layer
                        };
                        outline(f, first, unit);
                        reflect_role(f, first, pose.feet);
                        if pose.mount_offset.is_some() {
                            pose.lift = model.last_rider_lift();
                        }
                        draw_role_effects(model, &pose, fx, vfs, gfx, f, layer, now);
                        draw_combo(&self.combo_images, id, model, gfx, f, now);
                        if matches!(role, Role::Hero) {
                            // Oblivion moving afterimage ghosts (`CPlayer::AddImage`, 650 ms fade).
                            for (pose, at_t) in &self.ghosts {
                                let alpha =
                                    (0.42 * (1.0 - (now - *at_t) / 650.0)).clamp(0.0, 0.42) as f32;
                                if alpha > 0.01 {
                                    let tint = [1.0, 1.0, 1.0, alpha];
                                    let depth = ready_model(model, pose, gfx, tint, false);
                                    f.figure(&model.mesh, depth);
                                }
                            }
                        }
                        let at = hero.stands_at() - Vec2::new(0.0, hero.lift());
                        let depth = Some(layer);
                        if let Some(name) = effects.ult.and_then(skill::ult_effect) {
                            fx.draw(vfs, gfx, f, name, at, depth, now);
                        }
                        draw_status(fx, vfs, gfx, f, at, layer, effects, now);
                        if !dead {
                            let on = net::Target::Hero(id);
                            let burns = flames_on(&self.flames, self.online.id, on, now);
                            draw_flames(gfx, f, at, layer, burns, now);
                            let back = (at - Vec2::Y * 62.0, hero.facing());
                            for _ in self.buried.iter().filter(|b| b.on == on) {
                                daggers::draw_buried(&self.daggers, gfx, f, back, layer, now);
                            }
                        }
                        if let Some((began, hands)) = hero.twirl {
                            let lights = daggers::lights(&self.daggers, hands);
                            let (front, age) = (hero.facing(), now - began);
                            fx.draw_twirl(gfx, f, at, front, layer, age, lights);
                        }
                        if !cast_fx.is_empty() {
                            for (_, name, angle, age, repeat, fade, wide) in
                                cast_fx.iter().filter(|fx| fx.0 == target_filter)
                            {
                                if *repeat {
                                    fx.draw_attached(
                                        vfs,
                                        gfx,
                                        f,
                                        name,
                                        Vec3::ONE,
                                        Mat4::IDENTITY,
                                        *angle,
                                        at,
                                        1.0,
                                        depth,
                                        *age,
                                    );
                                } else {
                                    fx.draw_once(
                                        vfs,
                                        gfx,
                                        f,
                                        name,
                                        at,
                                        *angle,
                                        Some(layer),
                                        *age,
                                        *fade,
                                        *wide,
                                    );
                                }
                            }
                        }
                    }
                    Role::Monster(i, slot) => {
                        let m = &mut self.monsters[i];
                        let pos = m.drawn_at(now);
                        let layer = gfx::ground_depth(pos, m.lift);
                        let model = &f.monsters[slot];
                        m.set_hull(role::Hull::from(Arc::clone(&model.mesh)).at(pos));
                        let pad = Vec2::new(1.0, 0.5) * (look.soft_shadows * gfx::SHADOW_RADIUS);
                        if (model.max + pos + pad).cmpge(view_min).all()
                            && (model.min + pos - pad).cmple(view_max).all()
                        {
                            if !warmed_slots[slot] {
                                warmed_slots[slot] = true;
                                for b in &model.mesh.batches {
                                    gfx.texture_size(&b.texture);
                                }
                            }
                            let first = f.counts().0;
                            f.glow = m.flare(now);
                            f.monster(slot, pos, layer);
                            outline(f, first, Unit::Monster(i));
                            reflect_role(f, first, pos);
                        }
                        let at = m.pos - Vec2::new(0.0, m.lift + m.hover());
                        if !cast_fx.is_empty() {
                            for (_, name, angle, age, _, fade, wide) in
                                cast_fx.iter().filter(|fx| fx.0 == Some(Target::Monster(i)))
                            {
                                if skill::FATAL_GLYPHS.contains(name) {
                                    fx.draw_screen(
                                        vfs,
                                        gfx,
                                        f,
                                        name,
                                        at,
                                        1.0 / camera.scale,
                                        *age,
                                        false,
                                    );
                                } else {
                                    fx.draw_once(
                                        vfs,
                                        gfx,
                                        f,
                                        name,
                                        at,
                                        *angle,
                                        Some(layer),
                                        *age,
                                        *fade,
                                        *wide,
                                    );
                                }
                            }
                        }
                        let body = m.body_anchor();
                        if m.poison.is_some() {
                            fx.draw(
                                vfs,
                                gfx,
                                f,
                                "poisonstate",
                                body,
                                Some(gfx::ground_depth(m.pos, m.pos.y - body.y)),
                                now,
                            );
                        }
                        if m.alive() {
                            let on = net::Target::Monster(m.id);
                            let burns = flames_on(&self.flames, self.online.id, on, now);
                            // Out of a big one's thick body.
                            let front = layer - (m.height() - 100.0).max(0.0);
                            draw_flames(gfx, f, body, front, burns, now);
                            for _ in self.buried.iter().filter(|b| b.on == on) {
                                let back = (at - Vec2::Y * m.height() * 0.75, m.facing());
                                daggers::draw_buried(&self.daggers, gfx, f, back, front, now);
                            }
                        } else if self
                            .marks
                            .iter()
                            .any(|mark| mark.monster == m.id && mark.blow.falls && !mark.over())
                        {
                            draw_flames(gfx, f, at + Vec2::Y * 26.0, layer, 1, now);
                        }
                        if m.alive() && now < m.dared_until {
                            fx.draw(vfs, gfx, f, "halo_jin_cyc", at, Some(layer), now);
                        }
                    }
                    Role::Figure(slot, cell) => {
                        let pos = w.cell_to_world(cell);
                        let at = pos - Vec2::Y * w.stacked(cell) as f32;
                        for b in &f.monsters[slot].mesh.batches {
                            gfx.texture_size(&b.texture);
                        }
                        f.monster(slot, at, gfx::ground_depth(pos, 0.0));
                    }
                    Role::Npc(i) => {
                        let n = &mut self.online.npcs[i];
                        let pose = npc_poses[i].take().unwrap();
                        let first = f.counts().0;
                        let (layer, h) = draw_model_hull(&mut n.model, &pose, gfx, f);
                        match outlined {
                            Some((Unit::Npc(hovered), foe))
                                if hovered == i && n.booth.is_some() =>
                            {
                                f.outline_with(first, foe, BOOTH_BOARD, n.board(), layer);
                            }
                            _ => outline(f, first, Unit::Npc(i)),
                        }
                        reflect_role(f, first, n.pos);
                        n.hull = h;
                        if let Some((name, pace)) = n.effect() {
                            let at = n.pos - Vec2::new(0.0, n.ground);
                            fx.draw(vfs, gfx, f, name, at, Some(layer), now * pace);
                        }
                        if let Some(start) = n.shadow_at {
                            fx.draw_once(
                                vfs,
                                gfx,
                                f,
                                "assassin",
                                n.pos - Vec2::new(0.0, n.ground),
                                0.0,
                                Some(layer),
                                now - start,
                                skill::SHADOW_FADE_MS,
                                1.0,
                            );
                        }
                    }
                }
            }
        }
        // Again through the roofs and trees over it.
        if !editing && let Some(view) = reach.as_ref().filter(|view| view.aim.is_some()) {
            view.draw(gfx, f, &self.world, 0.3, now);
        }
        if !editing {
            reach::marks(gfx, f, &self.world, &self.marks, true, now);
        }
        draw_ropes(f, &ropes);
        if !self.dust.is_empty() {
            ensure_dust_texture(gfx);
            // On sand its brown would look like stains.
            let sand = self.world.id.get().sandstorm.is_some();
            let pale = if sand { 1.4 } else { 1.0 };
            for d in &self.dust {
                let t = ((now - d.start) / d.life).clamp(0.0, 1.0) as f32;
                let inv = 1.0 - t;
                let size = d.size0 + (d.size1 - d.size0) * (1.0 - inv * inv);
                let alpha = d.alpha * (t * 5.0).min(1.0) * inv * inv;
                if alpha <= 0.01 {
                    continue;
                }
                let p = d.pos + d.vel * ((now - d.start) as f32 * 0.001)
                    - Vec2::new(0.0, d.ground + size * 0.2);
                let half = Vec2::new(0.5, 0.325) * size;
                let verts = quad(p, half, [pale, pale, pale, alpha]);
                let depth = gfx::ground_depth(d.pos, d.ground) - 18.0;
                f.effect(
                    DUST_TEX,
                    gfx::Blend::Over,
                    true,
                    Some(depth),
                    &verts,
                    &[0, 1, 2, 0, 2, 3],
                );
            }
        }
        for (name, pos, angle, age) in &traces {
            fx.draw_attached(
                vfs,
                gfx,
                f,
                name.as_ref(),
                Vec3::ONE,
                Mat4::IDENTITY,
                *angle,
                *pos,
                1.0,
                None,
                *age,
            );
        }
        for burst in self.fireworks.iter().filter(|burst| now >= burst.start) {
            let (name, at, age) = (burst.effect, burst.at, now - burst.start);
            fx.draw_once(vfs, gfx, f, name, at, 0.0, None, age, 0.0, 1.0);
        }
        if let Some(sky) = &sky {
            air::before(f, sky);
        }
        let sand = gfx.look().sand.max(match gfx.front {
            Some((air::Gust::Sand, [come, gone])) => come * (1.0 - gone),
            _ => 0.0,
        });
        air::sand(gfx, f, (view_min, view_max), now / 1000.0, sand, |p| {
            self.world.dry(p)
        });
        let screen_center =
            camera.origin + Vec2::new(size.0 as f32, size.1 as f32) / (2.0 * camera.scale);
        // `endurexpscreen/1.c3` is a 1024×768 quad (shown 1.21× by its motion) that the client
        // drew 1:1 on a 1024×768 screen; cover any screen the same way, whatever the zoom.
        let cover = (size.0 as f32 / 1024.0).max(size.1 as f32 / 768.0) / camera.scale;
        let own = 1.0 / camera.scale;
        // Name, middle, scale, age and whether it repeats.
        let mut over: Vec<(&str, Vec2, f32, f64, bool)> = Vec::new();
        // CHero::ReplaceStatus uses screen-fixed Ninja effects, separate from the role aura.
        if self.hero.vortex(now) {
            over.push(("cyclonehanddart", screen_center, cover, now, true));
        } else if now < self.status.fatal_strike_until {
            let digit = skill::FATAL_DIGITS[self.fatal_kills.min(9) as usize];
            over.push(("endurexpscreen", screen_center, cover, now, true));
            over.push((digit, screen_center, own, now, true));
        } else if self.fatal_fade > 0.0 && now - self.fatal_fade < 2500.0 {
            let age = now - self.fatal_fade;
            over.push(("a-endurexpdisappear", screen_center, own, age, false));
        }
        for (effect, start) in &self.gift_fx {
            // The flowers are offset to the middle from the top left, the gifts' light isn't.
            let from = if effect == "dot_cha_lig" {
                screen_center
            } else {
                camera.origin
            };
            over.push((effect, from, cover, now - start, false));
        }
        for (name, at, scale, age, repeat) in over {
            fx.draw_screen(vfs, gfx, f, name, at, scale, age, repeat);
        }
        // `CPlayer::Show` hands `CZoomNum` a point 100 px over the feet, and it draws 3D quads
        // there in the scene, so the zoom sizes them with everything else.
        let over = |pos: Vec2, lift: f32| pos - Vec2::new(0.0, lift + zoomnum::ABOVE_FEET);
        let monsters = (self.monsters.iter_mut()).map(|m| (&mut m.numbers, over(m.pos, m.lift)));
        let peers = (self.online.peers.iter_mut())
            .map(|p| (&mut p.numbers, over(p.hero.stands_at(), p.hero.lift())));
        let hero = over(self.hero.stands_at(), self.hero.lift());
        let hero = (&mut self.hero_numbers, hero);
        let mut placed: Vec<_> = monsters.chain([hero]).chain(peers).collect();
        zoomnum::lay(&mut placed, now);
        for (numbers, at) in placed {
            for n in numbers {
                n.draw(&mut self.effects, vfs, gfx, f, at, now);
            }
        }
    }

    /// The windows, the figure on the equipment page, then the tip.
    fn build_ui(&mut self, gfx: &mut Gfx, camera: &Camera, screen: Vec2, dpi: f32, now: f64) {
        gfx.set_clock(now);
        if let Some(rx) = &self.minimap {
            if let Ok(img) = rx.try_recv() {
                #[cfg(target_arch = "wasm32")]
                let img = img.picture().map(|img| gfx::Levels::rgba(&img));
                #[cfg(not(target_arch = "wasm32"))]
                let img = Some(img);
                match img {
                    Some(img) => gfx.upload_levels("minimap", &img),
                    None => gfx.remove("minimap"),
                }
                self.minimap = None;
            } else if gfx.has("minimap") {
                gfx.remove("minimap");
            }
        }
        if self.editing() {
            self.ui.clear(&mut self.hud_frame, screen, dpi);
            self.ui_frame.clear();
            (self.ui_frame.snap, self.ui_frame.sliding) = (dpi, false);
            self.draw_editor(gfx, camera, screen, dpi);
            self.build_gm(gfx, screen, dpi, now);
            return;
        }
        self.ui.me.clone_from(&self.hero.name);
        self.ui.moderates = self.online.role.moderates();
        self.ui.me_role = net::shown_role(self.online.role, self.online.shows_role);
        self.ui.set_self_portrait(self.hero.body, self.hero.face);
        // On a floor of the tower, all: its halls lie out of sight.
        self.ui.bosses.clear();
        for m in &self.monsters {
            if (m.kind.boss || m.kind.of_tower()) && m.alive() {
                self.ui.bosses.push((m.kind.name.clone(), m.pos));
            }
        }
        let hide_tags = self.front_strength(now) > 0.1;
        self.ui.lacks.clear();
        for skill in &self.hero.skills {
            let Some((known, magic, rank)) = self.spell_rank(skill.id) else {
                continue;
            };
            let lack = if self.hero.dead() || self.cast_block(known, magic).is_some() {
                ui::Lack::Means
            } else if self.hero.mp < rank.mana {
                ui::Lack::Mana
            } else {
                continue;
            };
            self.ui.lacks.insert(skill.id, lack);
        }
        self.dress_shop(gfx);
        let sliding = self.zooms();
        self.ui.again = self.again();
        let f = &mut self.hud_frame;
        let (vfs, db, effects) = (&self.vfs, &self.db, &mut self.effects);
        let (model, alt_model, peer_model) =
            (&mut self.model, &mut self.alt_model, &mut self.peer_model);
        self.ui.pierced = self.status.buff(skill::GAPING_WOUNDS, now).is_some();
        let struck = self.status.buff(skill::OBLIVION_ID, now);
        self.ui.lets_go = struck.is_some_and(|struck| struck > 0);
        self.ui.parried = self.status.buff(skill::DASH_ID, now).is_some();
        let gifts = self.hero.tree.gifts(self.ui.worn_items());
        let cards = (!self.hero.dead()).then(|| {
            let mut cards = ui::cards::of(&self.status, now);
            cards.extend(ui::cards::gifts(&self.status, &gifts, self.hero.mp, now));
            cards
        });
        let shield = self.status.barrier(now).filter(|_| !self.hero.dead());
        let shield = shield.unwrap_or(0);
        let figure = |gfx: &mut Gfx,
                      f: &mut Frame,
                      effects: &mut effect::EffectDb,
                      feet: Vec2,
                      alt: bool| {
            let model = if alt { alt_model } else { model };
            sheet_figure(model, vfs, db, effects, gfx, f, feet, now);
        };
        let view_figure =
            |gfx: &mut Gfx, f: &mut Frame, effects: &mut effect::EffectDb, feet: Vec2| {
                if let Some(model) = peer_model.as_mut() {
                    sheet_figure(model, vfs, db, effects, gfx, f, feet, now);
                }
            };
        let all = &mut self.dressed;
        let dressed =
            |gfx: &mut Gfx, f: &mut Frame, effects: &mut effect::EffectDb, worn: &ui::Worn| {
                if let Some(Some(figure)) = all.get_mut(&worn.id) {
                    figure.draw(worn, vfs, effects, gfx, f, now);
                }
            };
        self.ui.build(
            gfx,
            f,
            screen,
            dpi,
            now,
            &self.world,
            &self.hero,
            cards,
            shield,
            effects,
            (&self.vfs, &self.db),
            figure,
            view_figure,
            dressed,
        );
        self.ui_frame.clear();
        self.ui_frame.sliding = sliding;
        self.ui_frame.snap = if sliding { 0.0 } else { dpi };
        if let Some(front) = &self.front {
            front.draw(gfx, &mut self.ui_frame, screen, dpi, now);
        }
        let to_screen = |p: Vec2| {
            if sliding {
                (p - camera.origin) * camera.scale / dpi
            } else {
                world_to_ui(p, camera, dpi)
            }
        };
        let whole = |v: f32| if sliding { v } else { v.round() };
        let snap = |v: f32| whole(v) / dpi;
        let line = snap(text::PX * dpi);
        // What hangs over a head grows as one when the camera nears, but slower than the figure.
        let near = (camera.scale * WORLD_HEIGHT / (screen.y * dpi)).max(1.0);
        let grown = near.sqrt();
        let hang = ui::tag::Scale {
            grown,
            dpi,
            sliding,
        };
        let on_screen = |head: Vec2| {
            head.x >= -100.0
                && head.x <= screen.x + 100.0
                && head.y >= 0.0
                && head.y <= screen.y + 40.0
        };
        if let Some((at, size)) = self.settings.bounds(screen) {
            self.ui.cover(at, size);
        }
        if !self.hero.dead() {
            let window = gfx.begin_window(f, "booth buttons");
            self.ui.booth_buttons(gfx, f);
            gfx.end_window(f, window);
        }
        self.ui.overlay(gfx, f, &self.hero, dpi);
        let world_mouse = camera.origin + self.ui.mouse * dpi / camera.scale;
        let free = self.ui.mouse.x >= 0.0 && !self.ui.over_ui() && !self.ui.dragging();
        let hovered_ground = free.then(|| self.ground_at(world_mouse)).flatten();
        let hovered_ground = if self.ui.aims {
            self.pad_item()
        } else {
            hovered_ground
        };
        // `C2DMapItem::Show`: name centred above the item, which the zoom moves but doesn't size.
        if !hide_tags {
            for keg in self.placed.iter().filter(|k| k.skill == skill::POWDER_KEG) {
                let at = self.world.point_at(keg.at);
                let rise = keg::lift((now - keg.since) as f32);
                let head =
                    to_screen(at - Vec2::Y * (self.world.stacked(keg.cell()) as f32 + 69.0 + rise));
                if !on_screen(head) {
                    continue;
                }
                let (step, high) = (hang.px(12.0), hang.px(4.0));
                let width = step * f32::from(skill::KEG_HITS);
                let corner = head - Vec2::X * (width / 2.0);
                let pixel = 1.0 / dpi;
                kit::fill(
                    &mut self.ui_frame,
                    corner - Vec2::splat(pixel),
                    Vec2::new(width + pixel, high + 2.0 * pixel),
                    argb(0xe0100907),
                );
                let color = if keg.by == self.online.id || self.ui.teammate(keg.by) {
                    0xff389ced
                } else {
                    0xffcb281e
                };
                for i in 0..keg.hits {
                    kit::fill(
                        &mut self.ui_frame,
                        corner + Vec2::X * (step * f32::from(i)),
                        Vec2::new(step - pixel, high),
                        argb(color),
                    );
                }
            }
            let tag = |i: usize| {
                let g = &self.ground[i];
                let icon_h = Self::ground_item_section(&self.map_icons, g.type_id)
                    .and_then(|s| self.map_icons.get(&s, 0))
                    .and_then(|p| gfx.texture_size(p))
                    .map_or(52.0, |sz| Self::ground_item_draw_size(sz).y);
                let anchor = self.world.cell_to_world(g.cell)
                    - Vec2::new(0.0, self.world.stacked(g.cell) as f32 + icon_h * 0.5);
                let head = to_screen(anchor);
                let top = Vec2::new(head.x, head.y - line);
                on_screen(head).then_some((i, (g.type_id, g.plus), top, hovered_ground == Some(i)))
            };
            let tags = (0..self.ground.len()).filter_map(tag).collect();
            let names = (self.ui).ground_labels(gfx, &mut self.ui_frame, tags, line, dpi);
            let to_world = |p: Vec2| camera.origin + p * dpi / camera.scale;
            self.ground_names = (names.into_iter())
                .map(|(i, at, size)| {
                    let id = self.ground[i].id;
                    (id, to_world(at), size * dpi / camera.scale)
                })
                .collect();
        } else {
            self.ground_names.clear();
        }
        let hovered_role = self.hovered;
        type Rect2 = (Vec2, Vec2);
        let hits = |r: Rect2, boxes: &[Rect2]| {
            boxes
                .iter()
                .any(|&(a, b)| r.0.x < b.x && a.x < r.1.x && r.0.y < b.y && a.y < r.1.y)
        };
        let pad = |a: Vec2, b: Vec2| (a - Vec2::new(4.0, 2.0), b + Vec2::new(4.0, 2.0));
        let join = |a: Rect2, b: Rect2| (a.0.min(b.0), a.1.max(b.1));
        let monster_tag = |m: &Monster| {
            // Over the figure's own top rather than `CPlayer::ShowLife`'s zoom height, which
            // lands in tall models and floats over small ones.
            let head = to_screen(m.pos - Vec2::new(0.0, m.lift + m.height()));
            let head = head - Vec2::Y * (m.risen * hang.grown);
            let tag = self.ui.monster_tag(hang, m.kind.might(), head);
            let half = snap(self.ui.role_name_width(&m.kind.name, hang.px(text::PX)) * dpi / 2.0);
            let name = (
                Vec2::new(tag.top.x - half, tag.top.y),
                Vec2::new(tag.top.x + half, tag.top.y + hang.px(text::PX)),
            );
            (head, tag, name)
        };
        let role_name =
            |gfx: &mut Gfx, f: &mut Frame, name: &str, [color, shadow]: [u32; 2], top: Vec2| {
                let px = hang.px(text::PX);
                let half = snap(self.ui.role_name_width(name, px) * dpi / 2.0);
                let at = top - Vec2::X * half;
                let pen = &mut kit::Pen::new(gfx, f, dpi);
                (self.ui).role_name(pen, name, argb(color), argb(shadow), at, px);
            };
        let draw_monster_tag = |gfx: &mut Gfx,
                                ui_frame: &mut gfx::Frame,
                                m: &Monster,
                                tag: &ui::tag::MonsterTag,
                                show_name: bool| {
            let life = [m.hp as f32, m.life_shown, m.kind.life as f32];
            (self.ui).monster_life(gfx, ui_frame, hang, &m.kind, tag, life, now);
            if !show_name || m.kind.boss {
                return;
            }
            // `CPlayer::ShowName`: coloured by level against the hero's; a name too dark to read
            // gets a 0xaaaaaa shadow.
            let (hero, lv) = (self.hero.level, m.kind.level);
            let color = if lv >= hero + 5 {
                0xff000000
            } else if lv > hero {
                0xffff0000
            } else if hero < lv + 5 {
                0xffffffff
            } else {
                0xff00ff00
            };
            let shadow = if lv >= hero + 5 {
                0xffaaaaaa
            } else {
                0xff000000
            };
            role_name(gfx, ui_frame, &m.kind.name, [color, shadow], tag.top);
        };
        let tagged = self.ui.me_role.tagged(&self.hero.name);
        let vigor_shown = self.hero.vigor_bar(now);
        let own_life = || {
            let stats = self.hero.stats(self.ui.worn_items());
            let max = stats.max_hp.max(1);
            ui::tag::Life {
                max,
                life: self.hero.hp as f32 / max as f32,
                shield: shield as f32 / max as f32,
                mana: self.hero.mp as f32 / stats.max_mp.max(1) as f32,
                vigor: (vigor_shown > 0.0).then(|| {
                    let (ratio, color) = ui::vigor(&self.hero);
                    (ratio, color, vigor_shown)
                }),
            }
        };
        let top = self.hero_top();
        let hero_tag = |u: Unit| {
            let (hero, name, face, foe, noble, flower) = match u {
                Unit::Peer(i) => {
                    let p = &self.online.peers[i];
                    let foe = self.ui.arena.opposes(p.id);
                    let title = p.title.into();
                    (&p.hero, &p.hero.name, p.face, foe, title, p.flower_mark)
                }
                Unit::Hero => {
                    let (h, title) = (&self.hero, self.ui.nobility.tier());
                    (h, &tagged, h.face, false, title, self.ui.gifts.mark)
                }
                _ => return None,
            };
            let flag = match u {
                Unit::Peer(i) => &self.online.peers[i].flag,
                _ => &hero.flag,
            };
            let life = || match u {
                Unit::Peer(_) => {
                    let of = &hero.effects;
                    let share = |percent: u8| f32::from(percent) / 100.0;
                    ui::tag::Life {
                        max: of.max_life.max(1),
                        life: share(of.life),
                        shield: share(of.shield),
                        mana: share(of.mana),
                        vigor: None,
                    }
                }
                _ => own_life(),
            };
            let tag = ui::tag::HeroTag {
                name,
                colors: if foe {
                    [0xffff4040, 0xff000000]
                } else {
                    name_colors(hero.infamy, now)
                },
                flag: flag.as_deref(),
                noble: (noble, rules::hero::Look::is_female(hero.body)),
                flower,
                face: (hovered_role == Some(u)).then_some((hero.body, face)),
                ours: match u {
                    Unit::Peer(i) => self.ui.teammate(self.online.peers[i].id),
                    _ => true,
                },
                life: (!hero.dead()).then(life),
            };
            let head = to_screen(match u {
                Unit::Hero => top,
                _ => hero.bubble_world_pos(),
            });
            on_screen(head).then_some((tag, head))
        };
        let hero_box = |u: Unit| {
            let (tag, head) = hero_tag(u)?;
            let (a, b) = self.ui.hero_box(hang, &tag, head);
            Some(pad(a, b))
        };
        let draw_hero_tag = |gfx: &mut Gfx, ui_frame: &mut gfx::Frame, u: Unit| {
            if let Some((tag, head)) = hero_tag(u) {
                (self.ui).hero_tag(gfx, ui_frame, hang, &tag, head, true, now);
            }
        };
        // Names are always on by default (like `CPlayer::s_bShowName`).
        if !hide_tags {
            let own_box = hero_box(Unit::Hero);
            let mut protected: Vec<Rect2> = own_box.into_iter().collect();
            if let Some(u @ Unit::Peer(_)) = hovered_role {
                protected.extend(hero_box(u));
            }
            let mut order: Vec<usize> = (0..self.monsters.len())
                .filter(|&i| {
                    let m = &self.monsters[i];
                    m.alive() && on_screen(to_screen(m.pos - Vec2::new(0.0, m.lift + m.height())))
                })
                .collect();
            // Every one shows: a boss and a leader at their heads, then the nearer before the
            // farther, which goes up over what it would lie on. One already up comes down only
            // when it is clearly nearer, or two side by side would change places all the time.
            let grand = |i: usize| self.monsters[i].kind.might();
            let near = |i: usize| {
                let m = &self.monsters[i];
                m.pos.y - m.risen * 0.5
            };
            order.sort_by(|&a, &b| (grand(b).cmp(&grand(a))).then(near(b).total_cmp(&near(a))));
            let named = self.ui.prefs.monsters;
            let mut laid: Vec<Rect2> = (0..self.online.peers.len())
                .filter_map(|i| hero_box(Unit::Peer(i)))
                .chain(own_box)
                .collect();
            let mut rises = Vec::with_capacity(order.len());
            for &i in &order {
                let m = &self.monsters[i];
                let (_, tag, name) = monster_tag(m);
                let whole = if named && !m.kind.boss {
                    join(tag.frame, name)
                } else {
                    tag.frame
                };
                let down = Vec2::Y * (m.risen * hang.grown);
                let own = (whole.0 + down, whole.1 + down);
                let aside = if m.risen > 0.0 { 8.0 } else { 2.0 };
                let rise = ui::tag::rise(hang, own, aside, &laid);
                laid.push((own.0 - Vec2::Y * rise, own.1 - Vec2::Y * rise));
                rises.push((i, rise / hang.grown));
            }
            // The farther first, so that the nearer lies over it.
            for &i in order.iter().rev() {
                let m = &self.monsters[i];
                if hovered_role != Some(Unit::Monster(i)) {
                    draw_monster_tag(gfx, &mut self.ui_frame, m, &monster_tag(m).1, named);
                }
            }
            for (i, rise) in rises {
                let m = &mut self.monsters[i];
                if m.rise.replace(rise).is_none() {
                    m.risen = rise;
                }
            }
            // Booths show their number.
            for n in &self.online.npcs {
                if let Some(num) = n.booth {
                    // Original Conquer booth signboard (`CPlayer::ShowBoothNumber`, `ini/booth.ini`).
                    let (at, size) = n.board();
                    let at = to_screen(at);
                    let s = camera.scale / dpi;
                    if on_screen(at) && gfx.texture_size(BOOTH_BOARD).is_some() {
                        let size = size * s;
                        (self.ui_frame).quad(BOOTH_BOARD, at, size, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
                        let digits = num.to_string();
                        let (x, y) = match digits.len() {
                            1 => (13.0, 12.0),
                            count => (18.0 - 6.0 * count as f32, 15.0),
                        };
                        for (k, digit) in digits.chars().enumerate() {
                            let path = format!("data/interface/Style01/Stall/{digit}.dds");
                            if gfx.texture_size(&path).is_some() {
                                let step = Vec2::new(12.0, -5.0) * k as f32;
                                let to = at + (Vec2::new(x, y) + step) * s;
                                let size = Vec2::new(16.0, 32.0) * s;
                                (self.ui_frame).quad(
                                    &path,
                                    to,
                                    size,
                                    [0.0, 0.0, 1.0, 1.0],
                                    [1.0; 4],
                                );
                            }
                        }
                    }
                }
            }
            // The nearer over the farther, and every life, even where a name would lie on the
            // player's own.
            let mut order: Vec<usize> = (0..self.online.peers.len())
                .filter(|&i| hovered_role != Some(Unit::Peer(i)))
                .collect();
            let peers = &self.online.peers;
            order.sort_by(|&a, &b| peers[a].hero.pos.y.total_cmp(&peers[b].hero.pos.y));
            for u in order.into_iter().map(Unit::Peer) {
                let Some((mut tag, head)) = hero_tag(u) else {
                    continue;
                };
                let covers = |tag: &ui::tag::HeroTag| {
                    let (a, b) = self.ui.hero_box(hang, tag, head);
                    hits(pad(a, b), &protected)
                };
                if covers(&tag) {
                    (tag.noble.0, tag.flower) = (0, None);
                }
                let named = self.ui.prefs.players && !covers(&tag);
                (self.ui).hero_tag(gfx, &mut self.ui_frame, hang, &tag, head, named, now);
            }
            if hovered_role != Some(Unit::Hero) {
                draw_hero_tag(gfx, &mut self.ui_frame, Unit::Hero);
            }
            // NPC names always show above their heads in yellow, over the heroes' own.
            for n in self.online.npcs.iter().filter(|n| n.booth.is_none()) {
                let head = to_screen(n.pos - Vec2::new(0.0, n.ground + n.height));
                if on_screen(head) {
                    let yellow = [0xffffff00, 0xff000000];
                    let top = Vec2::new(head.x, hang.name_top(head.y, 4.0));
                    role_name(gfx, &mut self.ui_frame, &n.name, yellow, top);
                }
            }
            let king = self
                .king
                .filter(|(_, since)| now - since < ui::path::TITLE_MS);
            if let Some((name, since)) = king {
                self.ui
                    .place_title(gfx, &mut self.ui_frame, name, now - since, true, dpi);
            } else if let Some((place, start)) = self.region_title.playing {
                let name = data::text(&format!("place_{place}"));
                self.ui
                    .place_title(gfx, &mut self.ui_frame, name, now - start, false, dpi);
            }
            match hovered_role {
                Some(Unit::Monster(i)) if self.monsters[i].alive() => {
                    let m = &self.monsters[i];
                    let (head, tag, _) = monster_tag(m);
                    if on_screen(head) {
                        draw_monster_tag(gfx, &mut self.ui_frame, m, &tag, self.ui.prefs.monsters);
                    }
                }
                Some(Unit::Monster(_)) | None => {}
                Some(u) => draw_hero_tag(gfx, &mut self.ui_frame, u),
            }
            // Over every name and bar.
            let hero_top = |at: Vec2| self.ui.hero_top(hang, to_screen(at));
            let hero = &self.hero;
            let hero = (!hero.dead()).then(|| (&self.ui.chat_bubble, hero_top(top), hero.dir()));
            let peers = (self.online.peers.iter())
                .filter(|p| !p.hero.dead())
                .map(|p| (&p.bubble, hero_top(p.hero.bubble_world_pos()), p.hero.dir()));
            let monsters = (self.monsters.iter())
                .filter(|m| m.alive())
                .map(|m| (&m.bubble, monster_tag(m).1.top, m.dir()));
            let speakers = hero.into_iter().chain(peers).chain(monsters);
            for (bubble, top, dir) in speakers {
                self.ui.speech_bubble(
                    gfx,
                    &mut self.ui_frame,
                    bubble.as_ref(),
                    top + Vec2::Y * (4.0 + text::PX),
                    dir,
                    screen,
                    dpi,
                    now,
                );
            }
        }
        let window = gfx.begin_window(&self.hud_frame, "refusal");
        self.ui.refusal(gfx, &mut self.hud_frame, dpi);
        gfx.end_window(&mut self.hud_frame, window);
        if let Some(left) = self.ui.arena.ready_in(now) {
            let at = self.ui.screen * Vec2::new(0.5, 0.3);
            zoomnum::count_in(&self.effects, gfx, &mut self.hud_frame, at, left);
        }
        // The fallen are out until the match is over.
        if let Some(left) = self.hero.revive_ms(self.world.id, now)
            && !self.ui.arena.fighting()
        {
            let left = left.max((self.status.shackled_until - now) as u32);
            let window = gfx.begin_window(&self.hud_frame, "revival");
            self.ui
                .revival(gfx, &mut self.hud_frame, &self.effects, left, dpi, now);
            gfx.end_window(&mut self.hud_frame, window);
        } else if !self.hero.dead() && self.ui.prefs.kills && !self.ui.booth_active() {
            self.kills
                .draw(&self.effects, gfx, &mut self.ui_frame, screen, now);
        }
        if self.ui.prefs.status {
            self.ui.status_line(
                gfx,
                &mut self.ui_frame,
                self.world.world_to_cell(self.hero.pos),
                self.online.ping,
                self.gm.frames.0,
                dpi,
            );
        }
        self.draw_editor(gfx, camera, screen, dpi);
        self.build_gm(gfx, screen, dpi, now);
        self.draw_settings(gfx, screen, dpi);
        self.draw_pad(gfx, screen, dpi);
    }

    /// The pointer while a click picks a hero.
    fn picking(&self) -> Option<Pointer> {
        if self.ui.picking_view {
            return Some(Pointer::View);
        }
        if self.ui.picking_trader {
            return Some(Pointer::Trade);
        }
        if self.ui.picking_team.is_some() {
            return Some(Pointer::Invite);
        }
        let present = self
            .ui
            .gifts
            .picking?
            .and_then(|id| data::get().item(id)?.present);
        // The day's free one goes to the other sex.
        let flower = present.map_or(self.hero.body > 2, |p| p.kind.for_woman());
        Some(if flower {
            Pointer::Flower
        } else {
            Pointer::Kiss
        })
    }

    fn pointer_frame(&mut self, camera: &Camera, now: f64) -> Option<(usize, usize)> {
        let world_mouse = self.game_mouse(camera)?;
        let mouse = self.ui.mouse;
        let button = |on| if on { Pointer::Button } else { Pointer::Normal };
        let kind = if !self.editing() && self.settings.over(mouse) {
            button(self.settings.over_control(mouse))
        } else if self.gm.open && (self.editing() || self.gm.board.over(mouse)) {
            button(self.gm.board.over_control(mouse) || self.editing() && self.editor_over())
        } else if self.ui.dragging() {
            Pointer::Normal
        } else if let Some(kind) = self.picking()
            && !self.ui.over_ui()
        {
            kind
        } else if self.ui.over_sold() {
            Pointer::Sell
        } else if self.ui.over_button() {
            Pointer::Button
        } else if self.ui.over_ui() {
            Pointer::Normal
        } else if let Some((id, _)) = self.aiming {
            if !self.reach_shape(id).is_some_and(reach::Shape::picks) {
                Pointer::Normal
            } else if self.picks_near(id, world_mouse, now) {
                Pointer::Locked
            } else {
                Pointer::Sight
            }
        } else if self.attackable_keg(world_mouse).is_some() {
            Pointer::Locked
        } else if let Some(u) = self.unit_at(world_mouse, |u| self.clickable(u, self.ctrl)) {
            let fights = self.hostile(u, self.ctrl).is_some();
            if fights {
                Pointer::Attack
            } else {
                Pointer::Button
            }
        } else if self.ground_at(world_mouse).is_some() {
            Pointer::Pickup
        } else if self.portal_at(world_mouse).is_some() {
            Pointer::Button
        } else {
            Pointer::Normal
        };
        if kind != self.pointer.0 {
            self.pointer = (kind, now);
        }
        let drawn = self.cursors[kind as usize].is_some();
        let kind = if drawn { kind } else { Pointer::Normal };
        let art = self.cursors[kind as usize].as_ref()?;
        Some((kind as usize, art.frame_at(now - self.pointer.1)))
    }

    fn hit(&mut self, hit: Hit, world_mouse: Vec2, now: f64) {
        match hit {
            Hit::Settings => self.toggle_settings(),
            Hit::Click => self.sound.click(&self.vfs),
            Hit::ToggleRun => {
                self.hero.run = !self.hero.run;
                self.sound.click(&self.vfs);
            }
            Hit::Gear => {
                self.refresh_model();
                let stats = self.hero.stats(self.ui.worn_items());
                self.hero.clamp_vitals(&stats);
            }
            Hit::Gesture(action) => {
                self.perform_action(LandingAction::Gesture(action), now);
            }
            Hit::PkMode(mode) => {
                self.sound.click(&self.vfs);
                self.hero.pk_mode = mode;
                self.send(net::Up::PkMode(mode));
            }
            Hit::Spell(skill::BLESS) => self.pray(now),
            Hit::Spell(id) => {
                self.sound.click(&self.vfs);
                if self.ui.magics.get(&id).map(|m| m.sort) == Some(skill::WARCRY_SORT) {
                    self.aim_spell(id, self.hero.pos, now);
                } else {
                    self.armed = Some(id);
                }
            }
            Hit::Ride => self.ride(now),
            Hit::Potion(slot) => {
                let id = self.ui.inv.bag[slot].map_or(0, |s| s.id);
                let wait = rules::gear::potion_cooldown(id);
                let (hp, mp) = rules::gear::potion(id).unwrap_or_default();
                let stats = self.hero.stats(self.ui.worn_items());
                let full = (hp == 0 || self.hero.hp >= stats.max_hp)
                    && (mp == 0 || self.hero.mp >= stats.max_mp);
                if self.hero.dead() || self.hero.hp == 0 {
                    self.ui.refuse("dead_cant");
                } else if now < self.status.no_potion_until {
                    self.ui.refuse("potion_barred");
                } else if full {
                    self.ui.refuse("potion_unneeded");
                } else if now >= self.ready_at(wait) && self.ui.drink_potion(slot) {
                    self.sound.play(&self.vfs, "sound/Eat.wav");
                    let ready = now + rules::gear::POTION_COOLDOWN_MS;
                    self.cooldowns.insert(wait, ready);
                    self.ui.cast(wait, now, ready);
                }
            }
            Hit::Travel(goal) => {
                self.sound.click(&self.vfs);
                self.set_out(goal, now);
            }
            Hit::Walk(pos, travel) => {
                self.end_trip();
                self.leave_be();
                self.leave_far_spell(now);
                self.landing_action = None;
                self.pending_jump_mark = false;
                let travel = if self.tower_no_jump && travel == Travel::Leap {
                    Travel::Run
                } else {
                    travel
                };
                self.hero.travel_to(pos, travel);
                self.mark_walk(pos, now);
            }
            Hit::Drop(slot) => self.drop_item(slot, world_mouse),
            Hit::DropAsked => {
                let cell = self.world.world_to_cell(self.hero.pos);
                self.asked_drop = Some((world_mouse, cell));
            }
            Hit::DropConfirmed(slot) => {
                let cell = self.world.world_to_cell(self.hero.pos);
                let at = match self.asked_drop.take() {
                    Some((at, from)) if from == cell => at,
                    _ => self.hero.pos,
                };
                self.drop_item(slot, at);
            }
            Hit::Revive => {
                self.sound.click(&self.vfs);
                self.send(net::Up::Revive);
            }
            Hit::Quit => self.quit = true,
            Hit::SwitchHero => self.back = Some(""),
            Hit::Missed | Hit::Handled => {}
        }
    }

    pub(crate) fn spawn_dust_burst(&mut self, pos: Vec2, count: usize, spread: f32, now: f64) {
        let ground = self.world.stacked(self.world.world_to_cell(pos)) as f32;
        for k in 0..count {
            let phase = self.rng.below(10_000) as f32 / 10_000.0;
            let angle = (k as f32 / count.max(1) as f32 + phase * 0.35) * std::f32::consts::TAU;
            let dir = Vec2::new(angle.cos(), angle.sin() * 0.6);
            let r = (0.55 + phase * 0.65) * spread;
            let speed = 46.0 + phase * 52.0;
            self.dust.push(DustPuff {
                pos: pos + dir * r,
                vel: dir * speed - Vec2::new(0.0, 14.0 + phase * 18.0),
                start: now,
                life: 540.0 + f64::from(phase) * 360.0,
                size0: 26.0 + phase * 14.0,
                size1: 68.0 + phase * 28.0,
                alpha: 0.72 + phase * 0.16,
                ground,
            });
        }
    }

    fn set_mounted(&mut self, on: bool, now: f64) {
        let (count, delay) = if on { (5, 310.0) } else { (4, 430.0) };
        self.spawn_dust_burst(self.hero.pos, count, 32.0, now + delay);
        self.hero.show_mounted(on, now, &self.world);
        self.refresh_model();
        self.sound.play(&self.vfs, "sound/Rpet_up_down.wav");
    }

    /// The hero's own blow or spell takes it off its steed.
    fn fight_off(&mut self, now: f64) {
        if !self.hero.mounted {
            return;
        }
        self.set_mounted(false, now);
        self.ride_due = Some((now + RIDE_LAG_MS, false));
        let until = now + rules::gear::FOUGHT_OFF_MS;
        self.cooldowns.insert(skill::RIDING_ID, until);
        self.ui.cast(skill::RIDING_ID, now, until);
    }

    /// Gets on the steed or off it, going on where the hero was going. In mid-air, getting off
    /// waits for touchdown.
    fn ride(&mut self, now: f64) {
        if self.hero.dead()
            || self.hero.spinning(now)
            || self.hero.flying(now)
            || self.status.stunned(now)
        {
            return;
        }
        if self.hero.mounted {
            if self.hero.airborne() {
                self.hero.wait_dismount = !self.hero.wait_dismount;
            } else {
                self.get_off(now);
            }
            return;
        }
        if self.ui.inv.steed().is_none() {
            self.ui.refuse("need_steed");
            return;
        }
        if now < self.ready_at(skill::RIDING_ID) {
            return;
        }
        let mana = self
            .spell_rank(skill::RIDING_ID)
            .map_or(0, |(_, _, rank)| rank.mana);
        if self.hero.mp < mana {
            self.ui.refuse("need_mana");
            return;
        }
        self.hero.mp -= mana;
        self.hero.stop_gesture(now);
        // The next blow would throw it off again.
        if self.ui.inv.crop().is_none() {
            self.target = None;
            self.foe = None;
            self.spell = None;
        }
        self.send_cast(skill::RIDING_ID, net::Aim::Me);
        self.ride_due = Some((now + RIDE_LAG_MS, false));
        self.set_mounted(true, now);
    }

    fn get_off(&mut self, now: f64) {
        self.send(net::Up::Dismount);
        self.ride_due = Some((now + RIDE_LAG_MS, false));
        self.set_mounted(false, now);
    }

    /// Prays for Lucky Time in the pose the hero holds, or sits down to; again, it stands up.
    fn pray(&mut self, now: f64) {
        if self.hero.dead() || self.hero.spinning(now) || self.status.stunned(now) {
            return;
        }
        if self.status.luck.prays() {
            self.hero.stop_gesture(now);
            return;
        }
        if self.hero.posture() == 0 && !self.gesture(hero::SIT, now) {
            return;
        }
        self.send_cast(skill::BLESS, net::Aim::Me);
        let sound = &self.ui.magics[&skill::BLESS].ranks[0].art.caster_sound;
        self.sound.play(&self.vfs, sound);
    }

    fn gesture(&mut self, action: u32, now: f64) -> bool {
        if !self.hero.gesture(action, now, &self.db, &mut self.model) {
            return false;
        }
        self.leave_be();
        self.sound
            .action(&self.vfs, self.hero.body, self.model.stance(), action);
        if action == hero::COOL {
            self.hit_fx.push((None, "cool".into(), now));
        }
        true
    }

    fn perform_action(&mut self, action: LandingAction, now: f64) -> bool {
        if matches!(action, LandingAction::Attack) {
            self.meant_guards = self.ctrl;
        }
        if self.hero.vortex(now)
            || (self.hero.flying(now) && matches!(action, LandingAction::Gesture(_)))
        {
            return false;
        }
        if self.hero.airborne() {
            self.hero.halt();
            self.leave_be();
            self.landing_action = Some(action);
            return true;
        }
        match action {
            LandingAction::Attack => {
                let found = self.attack_nearest(now);
                if !found {
                    let quiver = self.ui.available_arrows(&self.hero, 1);
                    let bare = self.bow().is_some() && quiver.is_none();
                    self.ui.refuse(if bare { "need_arrows" } else { "no_foe" });
                }
                found
            }
            LandingAction::Gesture(action) => self.gesture(action, now),
        }
    }

    /// Walks, or charges if mounted, the way the held arrow keys point while no text field
    /// has them, and stops where it is once they're let go.
    fn steer_by_keys(&mut self, charge: bool) -> bool {
        let step =
            arrow_step(&self.arrow_keys).filter(|_| !self.ui.chat_focused() && !self.editing());
        let Some(step) = step else {
            if std::mem::take(&mut self.keys_walking) {
                self.hero.halt();
            }
            return false;
        };
        self.walk_toward(rules::geo::screen(step.as_vec2() * KEY_LEAD), charge);
        self.keys_walking = true;
        true
    }

    /// Drops whatever the hero was at, and walks it on by `lead` world pixels.
    fn walk_toward(&mut self, lead: Vec2, charge: bool) {
        self.leave_be();
        self.spell = None;
        self.landing_action = None;
        let to = self.hero.pos + lead;
        if charge && self.hero.mounted {
            self.hero.charge_to_point(to);
        } else {
            self.hero.walk_to_point(to);
        }
    }

    fn is_skill(&self, action: Action) -> bool {
        match action {
            Action::Skill(_) => true,
            Action::Item(k) => matches!(self.ui.bar.slots[k], Some(ui::bar::Quick::Skill(_))),
            _ => false,
        }
    }

    fn resolve(&self, b: Binding) -> Option<Action> {
        self.ui.prefs.action(b).or_else(|| {
            let action = self.ui.prefs.action(b.plain())?;
            (b.shift()
                || matches!(action, Action::Step(_))
                || (b.ctrl() && action == Action::Ride)
                || (b.ctrl() && (action == Action::Attack || self.is_skill(action)))
                || (b.alt() && self.is_skill(action)))
            .then_some(action)
        })
    }

    /// Whether spell `id` cast now ends what it began, which needs no aim.
    fn goes_back(&self, id: u32, now: f64) -> bool {
        self.again()
            .iter()
            .any(|&(again, _, until)| again == id && now < until)
    }

    /// A spell's key pressed with the mouse at `p`: held till it is let go if it is to be, else cast.
    fn spell_key(&mut self, id: u32, button: Button, p: Vec2, now: f64) -> bool {
        if self.ui.prefs.hold_aim && !self.goes_back(id, now) {
            self.aiming = Some((id, button));
            return false;
        }
        self.aim_spell(id, p, now) && !skill::casts_while_moving(id)
    }

    /// The held spell's key let go: it is cast where the mouse is.
    fn cast_aimed(&mut self, button: Button, mouse: Option<Vec2>, now: f64) {
        if let Some((id, held)) = self.aiming
            && held == button
        {
            self.aiming = None;
            match mouse {
                Some(p) if id == ROPE => _ = self.throw_rope(p, now),
                Some(p) => _ = self.aim_spell(id, p, now),
                None => {}
            }
        }
    }

    fn reach_shape(&self, id: u32) -> Option<reach::Shape> {
        let (_, magic, rank) = self.spell_rank(id)?;
        if id == skill::EAGLE_EYE {
            return Some(reach::Shape::Target(skill::eagle_reach(
                self.hands(),
                rank.distance,
            )));
        }
        reach::shape(magic, rank)
    }

    /// The role at `p` a spell for one role would take.
    fn picked(&self, id: u32, p: Vec2) -> Option<Target> {
        let (_, magic, _) = self.spell_rank(id)?;
        let peer = |fits: &dyn Fn(&online::Peer) -> bool| {
            let peer = &self.online.peers[self.peer_at(p)?];
            fits(peer).then_some(Target::Peer(peer.id))
        };
        if id == skill::PRAY {
            return peer(&|_| true);
        }
        match magic.sort {
            _ if id == skill::POISON_STAR => self
                .hostile_near(p, self.ctrl)
                .filter(|t| matches!(t, Target::Peer(_))),
            skill::HEAL => peer(&|p| !p.hero.dead()),
            skill::SPOOK_SORT => (self.hostile_near(p, self.ctrl)).filter(|&foe| self.rides(foe)),
            skill::STATUS if skill::for_friends(id) => peer(&|p| !p.hero.dead()),
            skill::LEAP_KICK if id != skill::DEATH_BLOW && !skill::stabs_back(id) => {
                (self.hostile_near(p, self.ctrl)).or_else(|| peer(&|p| !p.hero.dead()))
            }
            _ => self.hostile_near(p, self.ctrl),
        }
    }

    /// Whether spell `id` takes someone at `p` from where the hero stands.
    fn picks_near(&self, id: u32, p: Vec2, now: f64) -> bool {
        let hero = self.world.cell_at(self.hero.pos);
        let rank = self.spell_rank(id).map(|(_, _, rank)| {
            if id == skill::EAGLE_EYE {
                skill::eagle_reach(self.hands(), rank.distance)
            } else {
                rank.distance
            }
        });
        let at = self.picked_at(id, p, now);
        at.zip(rank)
            .is_some_and(|(at, reach)| rules::geo::within(at, hero, reach))
    }

    /// Where the one it would take stands, or the hero's own keg for Eagle Eye.
    fn picked_at(&self, id: u32, p: Vec2, now: f64) -> Option<Vec2> {
        let keg = (id == skill::EAGLE_EYE)
            .then(|| self.keg_at(p, true))
            .flatten();
        keg.map(|keg| keg.at).or_else(|| {
            let aim = match id {
                skill::POUNCE => self.pounce_at(p, self.ctrl, now),
                _ => self.picked(id, p).map(Aim::Role),
            };
            self.aim_point(aim?)
        })
    }

    /// The traps, kegs, walls and wards about.
    fn standing(&self, now: f64) -> Vec<reach::Standing> {
        let shown = self.placed.iter().filter_map(|placed| {
            let own = placed.by == self.online.id;
            if skill::leaves_dagger(placed.skill) {
                return Some(reach::Standing {
                    at: placed.at,
                    radius: Some(rules::geo::edge(skill::DAGGER_REACH)),
                    toward: Vec2::ZERO,
                    ours: own || self.ui.teammate(placed.by),
                    ward: false,
                    keg: None,
                    left: 1.0,
                    seen: 1.0,
                });
            }
            let magic = self.ui.magics.get(&placed.skill)?;
            let level = self.spell_rank(placed.skill).filter(|_| own);
            let level = level.map_or(0, |(skill, ..)| skill.level);
            let rank = magic.ranks.get(level)?;
            let (radius, secs) = match placed.skill {
                skill::SHIELD_WALL => (None, rank.step_secs),
                skill::FIRE_WALL => (Some(rules::geo::edge(0)), rank.times),
                skill::SNARE => (Some(skill::SNARE_REACH), rank.times),
                skill::POWDER_KEG | skill::HEALING_RAIN | skill::TIDE => {
                    (Some(rules::geo::edge(rank.range)), rank.times)
                }
                _ => return None,
            };
            let gone = (now - placed.since) / (f64::from(secs.max(1)) * 1000.0);
            let ours = own || self.ui.teammate(placed.by);
            Some(reach::Standing {
                at: placed.at,
                seen: match placed.skill {
                    skill::SNARE => placed.seen(ours, now),
                    _ => 1.0,
                },
                radius,
                toward: placed.toward,
                ours,
                ward: false,
                keg: (placed.skill == skill::POWDER_KEG).then_some(placed.by),
                left: if own || placed.skill == skill::POWDER_KEG {
                    1.0 - gone.clamp(0.0, 1.0) as f32
                } else {
                    1.0
                },
            })
        });
        let wards = self.monsters.iter().filter(|m| m.alive());
        let wards = wards.filter_map(|m| {
            Some(reach::Standing {
                at: self.world.cell_at(m.pos),
                radius: Some(rules::geo::edge(m.kind.ward?)),
                toward: Vec2::ZERO,
                ours: false,
                ward: true,
                keg: None,
                left: 1.0,
                seen: 1.0,
            })
        });
        shown.chain(wards).collect()
    }

    /// The reach to draw: the spell aimed, else the one whose key is under the mouse.
    fn reach_view(&self, mouse: Option<Vec2>, now: f64) -> Option<reach::View> {
        let (id, mouse) = match self.aiming {
            Some((id, _)) => (id, Some(mouse?)),
            None => (self.ui.hovered_spell()?, None),
        };
        if self.goes_back(id, now) {
            return None;
        }
        let shape = self.reach_shape(id)?;
        let (skill, magic, rank) = self.spell_rank(id)?;
        let target = mouse
            .filter(|_| shape.picks())
            .and_then(|p| self.picked_at(id, p, now));
        Some(reach::View {
            shape,
            hero: self.world.cell_at(self.hero.pos),
            aim: target.or_else(|| Some(self.world.cell_at(mouse?))),
            target,
            ready: mouse.is_none()
                || self.cast_block(skill, magic).is_none()
                    && self.hero.mp >= rank.mana
                    && !self.status.held(now)
                    && now + EARLY_MS >= self.ready_at(id),
            sort: magic.sort,
            foes: if mouse.is_some() && (skill::directional(magic.sort) || skill::placed(magic)) {
                self.hostiles(self.ctrl)
                    .map(|(_, _, pos)| self.world.cell_at(pos))
                    .collect()
            } else {
                Vec::new()
            },
            rooted: if mouse.is_some() && matches!(shape, reach::Shape::Hook(_)) {
                (self.monsters.iter().filter(|m| m.kind.immovable()))
                    .map(|m| self.world.cell_at(m.pos))
                    .collect()
            } else {
                Vec::new()
            },
            mounted: self.hero.mounted && self.ui.inv.crop().is_some(),
            max_hits: (magic.represent == skill::FAN_ARROWS).then(|| {
                self.ui
                    .available_arrows_up_to(&self.hero, u32::MAX)
                    .map_or(0, |s| s.amount as usize)
            }),
            since: self.reaching?.2,
        })
    }

    fn release_button(&mut self, button: Button) {
        if self.held == Some(button) {
            self.held = None;
        }
        self.attack_key.take_if(|key| *key == button);
        self.arrow_keys
            .retain(|&dir| !self.ui.prefs.uses(Action::Step(dir), button));
        if self.ui.prefs.uses(Action::BigMap, button) {
            self.ui.show_big_map(false)
        }
    }

    fn press_binding(&mut self, b: Binding, mouse: Option<Vec2>, now: f64) {
        let Some(action) = self.resolve(b) else {
            return;
        };
        self.attack_key = (action == Action::Attack).then_some(b.button);
        if self.run_action(action, b.button, mouse, now) && !self.is_skill(action) {
            self.held = None;
        }
    }

    /// One who spins, flies, or stands on slick tower ice can't jump: it walks there.
    fn afoot(&self, action: Action, now: f64) -> Action {
        if action == Action::Jump
            && (self.hero.spinning(now) || self.hero.flying(now) || self.tower_no_jump)
        {
            Action::Move
        } else {
            action
        }
    }

    fn steer_to(&mut self, action: Action, pos: Vec2) {
        self.pending_jump_mark = action == Action::Jump;
        match action {
            Action::Jump => self.hero.jump_to(self.world.cell_at(pos)),
            Action::Turn => self.hero.turn_to(pos),
            Action::Charge if self.hero.mounted => self.hero.charge_to_point(pos),
            _ => self.hero.walk_to_point(pos),
        }
    }

    fn steer(&mut self, mods: ModifiersState, mouse: Option<Vec2>, now: f64) {
        if self.steer_by_keys(mods.alt_key()) {
            self.drag_mark = None;
            return;
        }
        if let (Some(button), Some(pos)) = (self.held, mouse)
            && !self.editing()
            && let Some(action) = self.resolve(Binding::new(button, mods))
            && action != Action::Turn
        {
            let action = self.afoot(action, now);
            let jump = action == Action::Jump;
            if !jump && !matches!(action, Action::Move | Action::Charge) {
                self.drag_mark = None;
                return;
            }
            let ground = self.world.stacked(self.world.world_to_cell(pos)) as f32;
            self.drag_mark = Some((pos, ground, jump));
            if jump && (self.hero.airborne() || self.hero.busy_in_place()) {
                self.hero.clear_walk_order();
                return;
            }
            if jump && self.hero.busy() && !self.hero.has_walk_order() {
                return;
            }
            self.steer_to(action, pos);
        } else {
            self.drag_mark = None;
        }
    }

    #[cfg(test)]
    fn shortcut(&mut self, key: KeyCode, mouse: Option<Vec2>, now: f64) -> bool {
        let button = Button::Key(key);
        self.resolve(Binding::new(button, ModifiersState::empty()))
            .is_some_and(|a| self.run_action(a, button, mouse, now))
    }

    fn run_action(
        &mut self,
        action: Action,
        button: Button,
        mouse: Option<Vec2>,
        now: f64,
    ) -> bool {
        use Action::*;
        if self.ui.shortcuts_blocked() {
            return false;
        }
        if self.hero.dead()
            && !matches!(action, Inventory | Character | Map | BigMap | Settings)
            && !matches!(action, Move | Jump | Turn | Charge | Step(_))
            && !matches!(action, Tree | UnreadPm)
        {
            self.ui.refuse("dead_cant");
            return false;
        }
        if matches!(action, Move | Jump | Charge | Step(_) | Attack | Sit) {
            self.end_trip();
        }
        let hit = match action {
            Settings => Hit::Settings,
            Inventory => self.ui.activate("130-1007"),
            Trade => self.ui.activate("130-1010"),
            Character => self.ui.toggle_status(),
            Map => self.ui.toggle_minimap(),
            BigMap => {
                self.ui.show_big_map(true);
                return false;
            }
            Path => self.ui.toggle_path(),
            Tree => self.ui.toggle_tree(),
            UnreadPm => {
                self.ui.open_unread_pm(now);
                return false;
            }
            // The server closes the booth on any step, so while vending only Quit Booth ends it.
            Step(dir) => {
                if !self.ui.booth_active() {
                    self.arrow_keys.insert(dir);
                }
                return false;
            }
            Move | Jump | Turn | Charge if self.ui.booth_active() => {
                return action == Move && mouse.is_some_and(|pos| self.open_booth_at(pos));
            }
            Move | Jump | Turn | Charge => {
                let Some(pos) = mouse else { return false };
                if action == Turn
                    && let Some(i) = self.peer_at(pos)
                {
                    let p = &self.online.peers[i];
                    let (level, body) = (p.hero.level, p.hero.body);
                    (self.ui).open_pm_with(p.id, &p.name, level, body, p.face, p.title);
                    return true;
                }
                if (action == Move || action == Charge && !self.hero.mounted || self.guard_at(pos))
                    && self.click_world(pos, now)
                {
                    return true;
                }
                self.end_trip();
                self.leave_be();
                self.leave_far_spell(now);
                self.landing_action = None;
                self.held = Some(button);
                let action = self.afoot(action, now);
                self.steer_to(action, pos);
                if matches!(action, Move | Charge) {
                    self.mark_walk(pos, now);
                }
                return false;
            }
            Sit => return self.perform_action(LandingAction::Gesture(hero::SIT), now),
            Attack => return self.perform_action(LandingAction::Attack, now),
            PickUp => return self.pick_up_nearest(now),
            Skill(0) if self.ui.rope && self.ui.prefs.hold_aim => {
                self.aiming = Some((ROPE, button));
                return false;
            }
            Skill(0) if self.ui.rope => {
                return mouse.is_some_and(|p| self.throw_rope(p, now));
            }
            Skill(k) => {
                let (Some(id), Some(p)) = (self.ui.quick[k], mouse) else {
                    return false;
                };
                return self.spell_key(id, button, p, now);
            }
            Ride => Hit::Ride,
            Item(k) => {
                if let Some(ui::bar::Quick::Skill(id)) = self.ui.bar.slots[k] {
                    return mouse.is_some_and(|p| self.spell_key(id, button, p, now));
                }
                self.ui.use_bar(k)
            }
        };
        self.hit(hit, Vec2::ZERO, now);
        false
    }

    fn mouse_press(
        &mut self,
        button: MouseButton,
        mods: ModifiersState,
        mouse: Option<Vec2>,
        now: f64,
    ) {
        let binding = Binding::new(Button::Mouse(button), mods);
        if self.settings_press(binding, now) {
            return;
        }
        if button == MouseButton::Left {
            if self.gm_press(mods.shift_key(), now) {
                self.held = None;
                return;
            }
            let Some(pos) = mouse else { return };
            let hit = self.ui.press();
            if hit != Hit::Missed {
                let hit = match hit {
                    Hit::Walk(p, _) if mods.control_key() || mods.super_key() => {
                        Hit::Walk(p, Travel::Leap)
                    }
                    Hit::Walk(p, _) if mods.alt_key() && self.hero.mounted => {
                        Hit::Walk(p, Travel::Charge)
                    }
                    hit => hit,
                };
                self.hit(hit, pos, now);
                return;
            }
        } else {
            if self.gm_grab() {
                return;
            }
            if button == MouseButton::Right {
                if self.aiming.take().is_some() {
                    return;
                }
                if self.ui.press_rows() || self.ui.tree_right() {
                    return;
                }
                if self.ui.over_ui() || self.picking().is_some() || self.armed.is_some() {
                    if let Some(pos) = mouse {
                        self.right_click(pos, now)
                    }
                    return;
                }
            }
        }
        self.press_binding(binding, mouse, now);
    }

    fn mouse_release(&mut self, button: MouseButton, mouse: Option<Vec2>, now: f64) {
        self.cast_aimed(Button::Mouse(button), mouse, now);
        self.release_button(Button::Mouse(button));
        if button == MouseButton::Left {
            if self.settings_release() || self.gm_release(mouse, now) {
                return;
            }
            if let Some(pos) = mouse {
                let hit = self.ui.release(&self.hero);
                self.hit(hit, pos, now);
            } else {
                self.ui.cancel_pointer()
            }
        } else {
            self.gm_let_go();
            if button == MouseButton::Right {
                self.ui.release_rows();
            }
        }
    }
}

/// Cells ahead of the hero that held arrow keys walk it toward.
const KEY_LEAD: f32 = 2.0;

/// The cell step the held arrow keys point along on screen: one key alone straight up, down
/// or sideways, two together between them, so each of the 8 facings has its keys.
fn arrow_step(keys: &HashSet<KeyCode>) -> Option<IVec2> {
    let step: IVec2 = keys
        .iter()
        .map(|key| match key {
            KeyCode::ArrowUp => IVec2::new(-1, -1),
            KeyCode::ArrowDown => IVec2::new(1, 1),
            KeyCode::ArrowLeft => IVec2::new(-1, 1),
            KeyCode::ArrowRight => IVec2::new(1, -1),
            _ => IVec2::ZERO,
        })
        .sum();
    (step != IVec2::ZERO).then(|| step.clamp(IVec2::NEG_ONE, IVec2::ONE))
}

#[test]
fn arrow_keys_point_the_hero_eight_ways() {
    use KeyCode::{ArrowDown as D, ArrowLeft as L, ArrowRight as R, ArrowUp as U};
    let pairs = [
        [U, U],
        [U, R],
        [R, R],
        [D, R],
        [D, D],
        [D, L],
        [L, L],
        [U, L],
    ];
    let mut dirs: Vec<u8> = (pairs.iter())
        .map(|keys| {
            let step = arrow_step(&keys.iter().copied().collect()).unwrap();
            assert_eq!(step.abs().max_element(), 1, "{keys:?} steps one cell");
            let way = rules::geo::screen(step.as_vec2());
            role::dir(role::facing(way))
        })
        .collect();
    let up = rules::geo::screen(arrow_step(&[U].into()).unwrap().as_vec2());
    assert!(up.x == 0.0 && up.y < 0.0, "up walks straight up the screen");
    let right = rules::geo::screen(arrow_step(&[R].into()).unwrap().as_vec2());
    assert!(
        right.y == 0.0 && right.x > 0.0,
        "right walks straight across"
    );
    dirs.sort();
    assert_eq!(
        dirs,
        [0, 1, 2, 3, 4, 5, 6, 7],
        "each key or pair faces its own way"
    );
    assert_eq!(arrow_step(&[U, D].into()), None, "opposite keys cancel");
    assert_eq!(arrow_step(&[U, D, R].into()), arrow_step(&[R].into()));
    assert_eq!(arrow_step(&HashSet::new()), None);
}

/// `CPlayer::ShowName`'s colours for a hero's name and its shadow: black from `pk::BLACK` PK
/// points, red from `pk::RED`, else white; a blue name turns blue every other 100 ms. A name
/// too dark to read gets a 0xaaaaaa shadow.
fn name_colors(infamy: net::Infamy, now: f64) -> [u32; 2] {
    let color = if infamy.crime && (now / 100.0) as u64 % 2 == 1 {
        0xff0000ff
    } else if infamy.black() {
        return [0xff000000, 0xffaaaaaa];
    } else if infamy.red() {
        0xffff0000
    } else {
        0xffffffff
    };
    [color, 0xff000000]
}

/// A client colour, `0xAARRGGBB`.
fn argb(c: u32) -> [f32; 4] {
    let ch = |s: u32| ((c >> s) & 0xff) as f32 / 255.0;
    [ch(16), ch(8), ch(0), ch(24)]
}

/// The whole map small, for the minimap.
#[cfg(target_arch = "wasm32")]
fn minimap(vfs: &Vfs, world: &World) -> tq::tex::Rgba {
    let (w, h, bridges) = (world.tiles_w, world.tiles_h, world.minimap_bridges());
    world::bake_minimap(vfs, w, h, &world.tiles, world.tile_px, &bridges)
}

#[cfg(target_arch = "wasm32")]
fn bake_minimap(_: &Arc<Vfs>, world: &World) -> Baking {
    browser::map_picture("small", world.id)
}

#[cfg(not(target_arch = "wasm32"))]
fn bake_minimap(vfs: &Arc<Vfs>, world: &World) -> Baking {
    let (tx, rx) = std::sync::mpsc::channel();
    let (vfs, tw, th, tiles, tile_px, bridges) = (
        vfs.clone(),
        world.tiles_w,
        world.tiles_h,
        world.tiles.clone(),
        world.tile_px,
        world.minimap_bridges(),
    );
    std::thread::spawn(move || {
        let small = world::bake_minimap(&vfs, tw, th, &tiles, tile_px, &bridges);
        let _ = tx.send(gfx::Levels::rgba(&small));
    });
    rx
}

fn build_monster(
    model: &mut Model,
    pose: &Pose,
    look: &gfx::Graphics,
    out: &mut gfx::MonsterMesh,
    views: Vec<(Vec2, Vec2)>,
) {
    let mesh = gfx::anew(&mut out.mesh);
    mesh.views = views;
    model.build(pose, look, mesh);
    (out.min, out.max) = gfx::around(&out.mesh.vertices);
}

/// Does each job, many at once when there are enough to be worth it.
fn in_threads<T: Send>(jobs: &mut [T], work: impl Fn(&mut T) + Sync) {
    if jobs.len() < 6 {
        jobs.iter_mut().for_each(work);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        jobs.par_iter_mut().for_each(&work);
    }
    #[cfg(target_arch = "wasm32")]
    jobs.iter_mut().for_each(work);
}

fn draw_status(
    db: &mut EffectDb,
    vfs: &Vfs,
    gfx: &mut Gfx,
    f: &mut Frame,
    at: Vec2,
    depth: f32,
    effects: net::Effects,
    now: f64,
) {
    for (active, name) in [
        (effects.poisoned, "poisonstate"),
        (effects.stunned, "Status_Stop_cyc"),
        (effects.disarmed, "chaos_cyc"),
        (effects.barrier, "sscs_htsd_cyc"),
        (effects.dared, "halo_jin_cyc"),
        (effects.debt, "halo_huo_cyc"),
        (effects.warded, "halo_mu_cyc"),
        (effects.shackled, "wssfs_cyc"),
        (effects.prays, "LuckDiffuse"),
        (effects.blessed, "LuckAbsorb"),
    ] {
        if active {
            db.draw(vfs, gfx, f, name, at, Some(depth), now);
        }
    }
}

fn draw_ropes(f: &mut Frame, lines: &[Vec<Vec2>]) {
    for (thick, color) in [
        (2.6, [0.12, 0.07, 0.03, 0.9]),
        (1.4, [0.62, 0.45, 0.24, 1.0]),
    ] {
        for pair in lines.iter().flat_map(|line| line.windows(2)) {
            let side = (pair[1] - pair[0]).perp().normalize_or_zero() * thick;
            let ends = [
                pair[0] - side,
                pair[1] - side,
                pair[1] + side,
                pair[0] + side,
            ];
            f.quad_points("white", ends, kit::WHOLE, color);
        }
    }
}

fn project_prop(at: Vec2, p: Vec3) -> [f32; 3] {
    let (sin, cos) = std::f32::consts::FRAC_PI_6.sin_cos();
    [
        at.x + p.x,
        at.y + p.y * sin - p.z * cos,
        -p.y * cos - p.z * sin,
    ]
}

fn ground_prop(
    mesh: &mut gfx::RoleMesh,
    art: &str,
    at: Vec2,
    soft: bool,
    pose: impl Fn(Vec3) -> Vec3,
) {
    let solid = mesh.vertices.iter().all(|v| v.color[3] >= 1.0);
    mesh.close(art, 0, solid, false);
    let count = mesh.vertices.len();
    let first = mesh.indices.len();
    let mut lo = Vec2::INFINITY;
    let mut hi = Vec2::NEG_INFINITY;
    for i in 0..count {
        let mut v = mesh.vertices[i];
        let p = pose(Vec3::from(v.pos));
        mesh.vertices[i].pos = project_prop(at, p);
        let shadow = p.truncate() + role::SHADOW_LIGHT.truncate() * (p.z / role::SHADOW_LIGHT.z);
        v.pos = project_prop(at, shadow.extend(0.0));
        v.color = [p.z / 220.0, 0., 0., v.color[3]];
        let xy = Vec2::new(v.pos[0], v.pos[1]);
        lo = lo.min(xy);
        hi = hi.max(xy);
        mesh.vertices.push(v);
    }
    mesh.indices.extend_from_within(..first);
    for i in &mut mesh.indices[first..] {
        *i += count as u32;
    }
    mesh.close(art, first, true, true);
    if soft {
        mesh.shadow_bounds = Some((lo, hi));
    }
}

/// Rain and Tide lie on the ground: AzureShield's water in a round with a soft edge, and on rain
/// the splashes of the original's water halo.
fn draw_water(placed: &[Placed], world: &World, gfx: &mut Gfx, f: &mut Frame, now: f64) {
    const WATER: &str = "c3/effect/other/sscs_htsd_app/13.dds";
    const SPLASH: &str = "c3/effect/other/halo_shui_fir/3.dds";
    const SIDES: u32 = 32;
    gfx.texture_size(WATER);
    gfx.texture_size(SPLASH);
    for it in placed.iter().filter(|it| skill::wets(it.skill)) {
        let Some(rank) = data::get().skill_of(it.skill).map(|s| &s.ranks[0]) else {
            continue;
        };
        let age = (now - it.since) / 1000.0;
        let left = f64::from(rank.times) - age;
        let strength = (age / 0.4).min(left / 0.8).clamp(0.0, 1.0) as f32;
        let drift = Vec2::new(0.03, 0.017) * (now / 1000.0) as f32;
        let middle = it.at + it.toward / 2.0;
        let vertex = |at: Vec2, alpha: f32| {
            let pos = world.point_at(at);
            gfx::Vertex {
                pos: [pos.x, pos.y, 0.0],
                uv: (pos / Vec2::new(420.0, 210.0) + drift).to_array(),
                color: [1.0, 1.0, 1.0, alpha * strength],
            }
        };
        let radius = rank.range as f32 + 0.5;
        let mut verts = vec![vertex(middle, 0.42)];
        let mut tris = Vec::new();
        for i in 0..SIDES {
            let turn = i as f32 / SIDES as f32 * std::f32::consts::TAU;
            // Its edge laps in and out.
            let lap = 1.0 + 0.03 * (turn * 5.0 + (now / 700.0) as f32).sin();
            let out = Vec2::from_angle(turn) * radius * lap;
            let end = middle + it.toward / 2.0 * if out.dot(it.toward) < 0.0 { -1.0 } else { 1.0 };
            verts.push(vertex(end + out * 0.8, 0.42));
            verts.push(vertex(end + out, 0.0));
            let (a, b) = (1 + i * 2, 1 + (i + 1) % SIDES * 2);
            tris.extend([0, a, b, a, a + 1, b + 1, a, b + 1, b]);
        }
        f.effect(WATER, gfx::Blend::Over, false, None, &verts, &tris);
        if it.skill != skill::HEALING_RAIN {
            continue;
        }
        const DROPS: usize = 14;
        let mut splash_verts = [gfx::Vertex {
            pos: [0.0; 3],
            uv: [0.0; 2],
            color: [0.0; 4],
        }; DROPS * 4];
        let mut splash_tris = [0u32; DROPS * 6];
        for drop in 0..DROPS as u32 {
            const LASTS: f64 = 640.0;
            let beat = now / LASTS + f64::from(drop) * 0.37;
            let seed = (beat as u64 * 31 + u64::from(drop)) as f32;
            let out = Vec2::from_angle(seed * 2.4) * (seed * 0.618).fract().sqrt();
            let at = world.point_at(middle + out * (radius - 1.0));
            let cell = (beat.fract() * 16.0) as u32;
            let from = Vec2::new((cell % 4) as f32, (cell / 4) as f32);
            let mut q = quad(
                at - Vec2::Y * 8.0,
                Vec2::splat(30.0),
                [1.0, 1.0, 1.0, strength],
            );
            for v in &mut q {
                v.uv = ((from + Vec2::from(v.uv)) / 4.0).to_array();
            }
            let v0 = drop as usize * 4;
            splash_verts[v0..v0 + 4].copy_from_slice(&q);
            let b = v0 as u32;
            let t0 = drop as usize * 6;
            splash_tris[t0..t0 + 6].copy_from_slice(&[b, b + 1, b + 2, b, b + 2, b + 3]);
        }
        f.effect(
            SPLASH,
            gfx::Blend::Over,
            true,
            None,
            &splash_verts,
            &splash_tris,
        );
    }
}

/// How many flames to show on `on`: hero `me`'s own, or else the most of another's.
fn flames_on(flames: &[(u32, net::Target, u32, f64)], me: u32, on: net::Target, now: f64) -> u32 {
    let here = || flames.iter().filter(|f| f.1 == on && f.2 > 0 && now < f.3);
    let own = here().find(|f| f.0 == me);
    own.or_else(|| here().max_by_key(|f| f.2))
        .map_or(0, |f| f.2)
}

/// How long a crack still shows after it broke open.
const CRACK_LASTS_MS: f64 = 900.0;

/// The `i`th crack of an Earth Splitter, `age` ms old: it opens, and then throws up stones and
/// dust. The pictures are of the client's EarthDrop.
fn draw_crack(gfx: &mut Gfx, f: &mut Frame, at: Vec2, i: u32, age: f64) {
    const CRACK: &str = "c3/effect/other/rockdownatt/1.dds";
    const STONE: &str = "c3/effect/other/rockdownatt/2.dds";
    const DUST: &str = "c3/effect/other/rockdownatt/3.dds";
    let tris = [0, 1, 2, 0, 2, 3];
    let mut draw = |sheet, at, half, turn: f32, alpha: f32, cell: Option<u32>, depth| {
        gfx.texture_size(sheet);
        let mut verts = quad(at, half, [1.0, 1.0, 1.0, alpha]);
        for v in &mut verts {
            let off = Vec2::from_angle(turn).rotate(Vec2::new(v.pos[0], v.pos[1]) - at);
            (v.pos[0], v.pos[1]) = (at.x + off.x, at.y + off.y);
            if let Some(cell) = cell {
                let from = Vec2::new((cell % 4) as f32, (cell / 4) as f32);
                v.uv = ((from + Vec2::from(v.uv)) / 4.0).to_array();
            }
        }
        f.effect(sheet, gfx::Blend::Over, true, Some(depth), &verts, &tris);
    };
    let ground = gfx::ground_depth(at, 0.0);
    let left = skill::ERUPTS_MS + CRACK_LASTS_MS - age;
    let open = (age / 120.0).min(1.0) as f32;
    let flat = Vec2::new(78.0, 39.0) * (0.6 + 0.4 * open);
    let alpha = 0.7 * open * (left / 500.0).min(1.0) as f32;
    draw(CRACK, at, flat, 0.0, alpha, None, ground);
    let age = age - skill::ERUPTS_MS;
    if age < 0.0 {
        return;
    }
    let cell = (age / 45.0) as u32;
    if cell < 16 {
        let half = Vec2::splat(75.0);
        draw(
            DUST,
            at - Vec2::Y * 45.0,
            half,
            0.0,
            1.0,
            Some(cell),
            ground - 20.0,
        );
    }
    let secs = (age / 1000.0) as f32;
    for k in 0..3 {
        let seed = (i * 3 + k) as f32;
        let side = (seed * 2.4).sin();
        let up = (330.0 + 110.0 * (seed * 1.7).cos()) * secs - 520.0 * secs * secs;
        if up >= 0.0 {
            let at = at + Vec2::new(side * 110.0 * secs, (seed * 3.1).cos() * 10.0 - up);
            let half = Vec2::splat(11.0 + 5.0 * (seed * 5.3).sin().abs());
            draw(
                STONE,
                at,
                half,
                seed + side * 9.0 * secs,
                1.0,
                None,
                ground - 30.0,
            );
        }
    }
}

/// `count` small flames side by side on a body, to be counted.
fn draw_flames(gfx: &mut Gfx, f: &mut Frame, feet: Vec2, depth: f32, count: u32, now: f64) {
    for i in 0..count {
        let x = (i as f32 - (count - 1) as f32 / 2.0) * 30.0;
        let at = feet + Vec2::new(x, -52.0);
        draw_flame(gfx, f, at, 26.0, depth - 60.0, i * 5, now);
    }
}

/// A flame of `FLAMES`' ring about `at`, `half` as large, `ahead` of others by so many pictures.
fn draw_flame(gfx: &mut Gfx, f: &mut Frame, at: Vec2, half: f32, depth: f32, ahead: u32, now: f64) {
    const SHEET: &str = "c3/effect/fire4/1.dds";
    // Its last 8 of 16 pictures, 4 a row, are a grown flame.
    const GROWN: u32 = 8;
    gfx.texture_size(SHEET);
    // There and back again, so that it never jumps.
    let turn = ((now / 70.0) as u32 + ahead) % (2 * GROWN - 2);
    let cell = GROWN + turn.min(2 * GROWN - 2 - turn);
    let from = Vec2::new((cell % 4) as f32, (cell / 4) as f32);
    let mut verts = quad(at, Vec2::splat(half), [1.0; 4]);
    for v in &mut verts {
        v.uv = ((from + Vec2::from(v.uv)) / 4.0).to_array();
    }
    let tris = [0, 1, 2, 0, 2, 3];
    f.effect(SHEET, gfx::Blend::Over, true, Some(depth), &verts, &tris);
}

/// A way on the screen to one on the ground, as long down it as across.
const GROUND: Vec2 = Vec2::new(1.0, 2.0);

/// How far most ground effects reach, for `wrap_roles`.
const WRAP_CELLS: i32 = 6;

/// Ground effects write no depth, so each moves after the last role within its cells of it:
/// that role's body then hides what is behind it and leaves what is in front.
fn wrap_roles(order: &mut [usize], effects: &[(usize, IVec2, i32)], roles: &[(usize, IVec2)]) {
    let mut pos = vec![usize::MAX; order.len()];
    for (idx, &base) in order.iter().enumerate() {
        pos[base] = idx;
    }
    for &(effect, cell, cells) in effects {
        let from = pos[effect];
        if from == usize::MAX {
            continue;
        }
        let last = roles
            .iter()
            .filter(|(_, c)| (*c - cell).abs().max_element() <= cells)
            .map(|&(slot, _)| pos[slot])
            .filter(|&p| p != usize::MAX)
            .max();
        if let Some(to) = last.filter(|&to| to > from) {
            order[from..=to].rotate_left(1);
            for (k, &base) in order[from..=to].iter().enumerate() {
                pos[base] = from + k;
            }
        }
    }
}

/// What Flame Step leaves burning.
const FLAMES: &str = "fire4";
const SMOKE: &str = "replaceappear";
/// The rope's id among spells held to aim.
const ROPE: u32 = 0;
/// A Shield Wall's shields, held before they flare up.
const SHIELD: &str = "zs_dpgd_dong";
const SHIELD_HELD_MS: f64 = 85.0;
/// How long the still of each of three blows fades (`TraceEffectAliveTime`).
const TRIPLE_IMAGE_MS: f64 = 300.0;
/// How long a step's trail fades, and how far apart its stills are.
const TRAIL_MS: f64 = 340.0;
const TRAIL_GAP_MS: f64 = 38.0;

/// What a still among `combo_images` is.
#[derive(Clone, Copy)]
enum Still {
    Blow,
    FatalStrike,
    /// What Shadow Step leaves where it set off, to go back to, and the jump it finishes.
    Shadow(Option<hero::Leap>),
    /// What it leaves on its way.
    Trail,
}

/// `pose`, if it is in the air, over the ground of `cell`, where its shadow comes down.
fn over_cell(mut pose: Pose, cell: IVec2, world: &World) -> Pose {
    if pose.lift > pose.ground {
        if world.world_to_cell(pose.feet) != cell {
            pose.feet = world.cell_to_world(cell);
        }
        pose.ground = pose.lift.min(world.stacked(cell) as f32);
    }
    pose
}

/// The feet of `pose`, as high as they are over the ground.
fn raised(pose: &Pose) -> Vec2 {
    pose.feet - Vec2::Y * (pose.lift - pose.ground)
}

/// Leaves a still behind role `id` now and then while it is in a Shadow Step.
fn trail(
    images: &mut Vec<(u32, Pose, f64, f64, Still)>,
    id: u32,
    hero: &Hero,
    model: &mut Model,
    db: &role::RoleDb,
    now: f64,
) {
    let fresh = |i: &(u32, _, f64, _, Still)| {
        i.0 == id && matches!(i.4, Still::Trail | Still::Shadow(_)) && now - i.2 < TRAIL_GAP_MS
    };
    if hero.shadow_dashes(now) && !images.iter().any(fresh) {
        images.push((id, hero.pose(now, model, db), now, TRAIL_MS, Still::Trail));
    }
}

fn draw_combo(
    images: &[(u32, Pose, f64, f64, Still)],
    id: u32,
    model: &mut Model,
    gfx: &mut Gfx,
    f: &mut Frame,
    now: f64,
) {
    for (_, pose, start, lifetime, still) in images.iter().filter(|i| i.0 == id) {
        let age = now - start;
        if age < 0.0 || age >= *lifetime {
            continue;
        }
        // `CPlayer::ShowImage`: a Fatal Strike's still keeps `info.ini` [KOImage] Alpha=90 and
        // halves green; the rest fade.
        let left = (1.0 - age / lifetime) as f32;
        let tint = match still {
            Still::FatalStrike => [1.0, 0.5, 1.0, 0.9],
            Still::Blow => [1.0, 1.0, 1.0, 0.42 * left],
            Still::Shadow(_) => {
                let there = (age / 150.0).min((lifetime - age) / 500.0).min(1.0);
                [1.0, 1.0, 1.0, 0.95 * there as f32]
            }
            Still::Trail => [1.0, 1.0, 1.0, 0.55 * left],
        };
        let landing = match still {
            Still::Shadow(Some(leap)) => Some(leap.pose(pose, age)),
            _ => None,
        };
        let pose = landing.as_ref().unwrap_or(pose);
        let shadow = matches!(still, Still::Shadow(_));
        let trail = matches!(still, Still::Trail);
        let from = f.marks();
        let depth = ready_model(model, pose, gfx, tint, shadow);
        f.figure(&model.mesh, depth);
        if shadow || trail {
            // The way it came never covers the one who runs.
            let back = if trail { 400.0 } else { 0.0 };
            f.shade(from, pose.feet.y - pose.lift, back, now);
        }
    }
}

/// Builds the model's mesh as it is to be drawn, and says how far off.
fn ready_model(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    tint: [f32; 4],
    keep_shadow: bool,
) -> f32 {
    if model.ready.take_if(|feet| *feet == pose.feet).is_none() {
        model.rebuild(pose, gfx.look(), None);
    }
    if !keep_shadow || tint != [1.0; 4] {
        let mesh = Arc::get_mut(&mut model.mesh).expect("built for this");
        if !keep_shadow {
            mesh.batches.retain(|b| !b.shadow);
            mesh.shadow_bounds = None;
        }
        if tint != [1.0; 4] {
            for b in &mut mesh.batches {
                if !b.shadow {
                    b.opaque = 0;
                }
            }
            for v in &mut mesh.vertices {
                for (c, t) in v.color.iter_mut().zip(tint) {
                    *c *= t;
                }
            }
        }
    }
    for b in &model.mesh.batches {
        gfx.texture_size(&b.texture);
    }
    gfx::ground_depth(pose.feet, pose.lift)
}

fn draw_model_with(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
    tint: [f32; 4],
    keep_shadow: bool,
) -> (f32, role::Hull) {
    let depth = ready_model(model, pose, gfx, tint, keep_shadow);
    f.whole_figure(&model.mesh, depth);
    (depth, Arc::clone(&model.mesh).into())
}

fn draw_model_hull(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
) -> (f32, role::Hull) {
    draw_model_with(model, pose, gfx, f, [1.0; 4], true)
}

fn draw_model_alpha(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
    alpha: f32,
    keep_shadow: bool,
) -> f32 {
    draw_model_with(model, pose, gfx, f, [1.0, 1.0, 1.0, alpha], keep_shadow).0
}

fn draw_role_effects(
    model: &Model,
    pose: &Pose,
    effects: &mut EffectDb,
    vfs: &Vfs,
    gfx: &mut Gfx,
    f: &mut Frame,
    depth: f32,
    now: f64,
) {
    let origin = Vec2::new(pose.feet.x, pose.feet.y - pose.lift);
    for (part, id) in model.glow_parts(pose) {
        let Some(id) = id else { continue };
        effects.draw_role_effects(
            vfs,
            gfx,
            f,
            (model.look(), pose.action, id),
            part,
            |p, dummy| model.part_matrix(p, dummy),
            pose.facing_deg,
            origin,
            pose.scale,
            Some(depth),
            now,
        );
    }
}

/// A figure of the looks' shop.
struct Dressed {
    model: Model,
    pose: Pose,
    frames: u32,
    /// Its picture's, at the pose's scale.
    middle: Vec2,
    size: Vec2,
}

impl Dressed {
    fn draw(
        &mut self,
        worn: &ui::Worn,
        vfs: &Vfs,
        effects: &mut EffectDb,
        gfx: &mut Gfx,
        f: &mut Frame,
        now: f64,
    ) {
        /// As large as its art stays sharp.
        const MOST: f32 = 1.3;
        let scale = (worn.size / self.size).min_element().min(MOST);
        let ms = role::stand_frame_ms(self.frames, f32::from(SHEET_FRAME_MS));
        let pose = Pose {
            scale,
            feet: worn.at + worn.size / 2.0 - self.middle * scale,
            frame: match worn.large {
                true => (now as f32 / ms) % self.frames as f32,
                false => 0.0,
            },
            ..self.pose
        };
        let layer = draw_model_alpha(&mut self.model, &pose, gfx, f, 1.0, false);
        draw_role_effects(&self.model, &pose, effects, vfs, gfx, f, layer, now);
    }
}

const SHEET_ACTION: u32 = 100;
const SHEET_FRAME_MS: u16 = 66;

fn sheet_figure(
    model: &mut Model,
    vfs: &Vfs,
    db: &RoleDb,
    effects: &mut EffectDb,
    gfx: &mut Gfx,
    f: &mut Frame,
    feet: Vec2,
    now: f64,
) {
    let frames = model.frames(vfs, db, SHEET_ACTION);
    let ms = role::stand_frame_ms(frames, f32::from(SHEET_FRAME_MS));
    let frame = (now as f32 / ms) % frames as f32;
    let pose = Pose {
        scale: 1.0,
        ..Pose::still(feet, 0.0, 0.0, (SHEET_ACTION, frame))
    };
    let layer = draw_model_alpha(model, &pose, gfx, f, 1.0, false);
    draw_role_effects(model, &pose, effects, vfs, gfx, f, layer, now);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> Result<()> {
    let args = args()?;
    if args.shot.is_some() || args.frames.is_some() {
        if online::on_this_machine(&args.web) {
            fault::to(&args.web);
        }
        return play(args);
    }
    #[cfg(target_os = "macos")]
    launch_macos_bundle()?;
    let since = Instant::now();
    fault::to(&args.web);
    fault::tell_last();
    let told = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        told(info);
        let trace = std::backtrace::Backtrace::force_capture();
        fault::note_crash(&format!("{info}\n{trace}"));
    }));
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(args)));
    match ended {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(e)) => {
            let why = format!("{e:?}");
            eprintln!("{why}");
            fault::note_crash(&why);
        }
        Err(_) => {}
    }
    fault::end(since)
}

#[cfg(not(target_arch = "wasm32"))]
fn play(mut args: Args) -> Result<()> {
    let headless_run = args.shot.is_some() || args.frames.is_some();
    let vfs = open_vfs(&args)?;
    // Scripted runs neither read nor keep the remembered account and language.
    if let Some(lang) = args.lang.or_else(|| saved_lang().filter(|_| !headless_run)) {
        data::set_lang(lang);
    }
    let mut front = Front::new(&args, vfs.clone(), !headless_run)?;
    let mut entered = None;
    if let Some(lobby) = front.lobby.take() {
        match enter_named(&args, lobby)? {
            Ok(e) => entered = Some(e),
            Err(lobby) => {
                let platform = lobby.platform(args.name.trim());
                front.lobby = Some(lobby);
                if let Some(i) = platform {
                    front.select().ask_replace(i);
                } else if !args.name.trim().is_empty() {
                    front.make(&args.name, 0.0)?;
                }
            }
        }
    }
    if headless_run {
        let mut game = match entered {
            Some(entered) => Some(Game::enter(&args, vfs, entered, None)?),
            None => headless_front(&mut args, &mut front)?,
        };
        while let Some(playing) = &mut game {
            args.script = headless(&args, playing)?;
            let Some(why) = playing.back else { break };
            front.back(why)?;
            game = headless_front(&mut args, &mut front)?;
        }
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};

        // Winit builds the About, Hide, and Quit labels from NSProcessInfo.
        unsafe { NSProcessInfo::processInfo().setProcessName(&NSString::from_str(data::APP_NAME)) };
    }
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut playing = None;
    if let Some(entered) = entered {
        front.select = None;
        let game = Game::enter(&args, vfs.clone(), entered, None)?;
        playing = Some(Box::new(App::new(game, None)));
    }
    let cursors = cursor_art(&vfs);
    let mut launcher = Launcher::new(vfs, front, cursors, playing);
    event_loop.run_app(&mut launcher)?;
    launcher.broke.map_or(Ok(()), Err)
}

/// The account the client remembers: its e-mail, and a login that stands in for its password.
#[derive(Default)]
struct Saved {
    email: String,
    session: Option<String>,
}

impl Saved {
    fn file() -> Option<PathBuf> {
        Some(support_dir()?.join("account"))
    }

    fn load() -> Self {
        let text = (Self::file().and_then(|f| data::files::read(&f))).unwrap_or_default();
        let mut lines = text.lines();
        Self {
            email: lines.next().unwrap_or_default().to_string(),
            session: lines.next().filter(|s| !s.is_empty()).map(str::to_string),
        }
    }

    /// Only the player may read it: the login opens the account.
    fn store(&self) {
        let Some(file) = Self::file() else { return };
        let session = self.session.as_deref().unwrap_or("");
        let text = format!("{}\n{session}\n", self.email);
        if let Err(e) = data::files::write_secret(&file, &text) {
            fault::tell("cant_save", format!("account: {e}"));
        }
    }
}

/// What a screen's player decided.
enum Decided {
    Select(select::Outcome),
    Create(create::Outcome),
}

/// The server's answer to a hero chosen or made, with the game loaded if it plays.
enum Answer {
    Plays(Box<Game>),
    Refused(online::Lobby, String),
    Dropped(anyhow::Error),
    Broken(anyhow::Error),
}

type Enter = Box<
    dyn FnOnce(
            online::Lobby,
        ) -> Result<std::result::Result<online::Entered, (online::Lobby, String)>>
        + Send,
>;

/// The account's heroes, by a login.
fn join(web: &str, server: &str, session: &str) -> Result<online::Lobby> {
    online::Online::login(server, &online::ticket_by(web, session)?)
}

/// The screens before the game, and the connection they lead to.
struct Front {
    /// The first screen: signing in, then choosing a hero; it goes over the game as it
    /// starts.
    select: Option<Box<select::Select>>,
    /// The hero creation screens, over the first one.
    create: Option<Box<create::Creation>>,
    lobby: Option<online::Lobby>,
    /// The hero going in: the server's answer and the game, loading behind the screens.
    entering: Option<Task<Answer>>,
    /// A try for the lost server, and when the next one is due.
    again: Option<Task<Result<online::Lobby>>>,
    retry: Option<Instant>,
    /// A login in the browser, for as long as it is wanted.
    browser: Option<(Arc<()>, Task<Result<online::Signed>>)>,
    /// It has just come: the game's window is wanted again.
    called: bool,
    args: Args,
    /// The website's login for this sign-in: kept in `saved` while "Save Account" is on, else
    /// ended when the screens are done.
    session: Option<String>,
    saved: Saved,
    /// Whether `saved` lives in a file.
    keep: bool,
    /// The player set how loud the music is.
    turned: bool,
    pad: pad::FrontPad,
    vfs: Arc<Vfs>,
}

impl Front {
    /// Signs in with `--email` and `--password`, else with the remembered login, else waits
    /// for the player to.
    fn new(args: &Args, vfs: Arc<Vfs>, keep: bool) -> Result<Self> {
        let saved = keep.then(Saved::load).unwrap_or_default();
        let by_password = !args.email.is_empty() && !args.password.is_empty();
        // The website and the server answer while the screen loads.
        let joining = saved
            .session
            .clone()
            .filter(|_| !by_password)
            .map(|session| {
                let (web, server) = (args.web.clone(), args.server.clone());
                Task::new(move || join(&web, &server, &session))
            });
        let select = select::Select::new(vfs.clone(), &saved.email, "", 0.0)?;
        let mut front = Self {
            select: Some(Box::new(select)),
            create: None,
            lobby: None,
            entering: None,
            again: None,
            retry: None,
            browser: None,
            called: false,
            args: args.clone(),
            session: None,
            saved,
            keep,
            turned: false,
            pad: Default::default(),
            vfs,
        };
        front.show_music();
        if by_password {
            let (ticket, session) =
                online::ticket(&args.web, &args.email, &args.password, true, false)?;
            front.session = session;
            front.saved = Saved {
                email: args.email.clone(),
                session: None,
            };
            front.sign_in(&ticket, &args.email, false, 0.0)?;
        } else if let Some(lobby) = joining.and_then(Task::wait) {
            front.joined(lobby, 0.0);
        }
        Ok(front)
    }

    fn select(&mut self) -> &mut select::Select {
        self.select
            .as_mut()
            .expect("the first screen lasts until the game")
    }

    fn show_music(&mut self) {
        if self.keep {
            self.select().panel.music = settings::Preferences::load().music;
        }
    }

    /// The first screen again after play, saying `why`.
    fn back(&mut self, why: &str) -> Result<()> {
        let select = select::Select::new(self.vfs.clone(), &self.saved.email, "", 0.0)?;
        self.pad = Default::default();
        self.select = Some(Box::new(select));
        self.show_music();
        if why == "lost_server" {
            self.lost();
            return Ok(());
        }
        self.resume(0.);
        if !why.is_empty() && self.lobby.is_some() {
            self.select().panel.refused(why);
        }
        Ok(())
    }

    /// The server went: the first screen waits for it.
    fn lost(&mut self) {
        let again = self.login().map(|_| "reconnecting");
        self.sign_out(again.unwrap_or("cant_connect"));
        self.reconnect();
    }

    fn login(&self) -> Option<String> {
        self.session.clone().or_else(|| self.saved.session.clone())
    }

    /// Tries the login every few seconds, until the server is back or the player signs in.
    fn reconnect(&mut self) {
        let Some(session) = self.login() else {
            return;
        };
        let (web, server) = (self.args.web.clone(), self.args.server.clone());
        self.again = Some(Task::new(move || join(&web, &server, &session)));
    }

    fn reconnected(&mut self, now: f64) {
        if self.retry.take_if(|at| *at <= Instant::now()).is_some() {
            self.reconnect();
        }
        let Some(tried) = self.again.as_mut().and_then(Task::done) else {
            return;
        };
        self.again = None;
        match tried {
            Ok(lobby) => self.joined(Ok(lobby), now),
            Err(e) if e.to_string() == "cant_connect" => {
                self.retry = Some(Instant::now() + std::time::Duration::from_secs(3));
            }
            // The website's or the server's own no.
            Err(_) => self.resume(now),
        }
    }

    /// Reuse the current login, or the saved one at startup.
    fn resume(&mut self, now: f64) {
        let Some(session) = self.login() else {
            return;
        };
        self.joined(join(&self.args.web, &self.args.server, &session), now);
    }

    /// What came of the login, the current or the saved one.
    fn joined(&mut self, lobby: Result<online::Lobby>, now: f64) {
        match lobby {
            Ok(lobby) => {
                self.session = self.login();
                let (email, keep) = (self.saved.email.clone(), self.saved.session.is_some());
                self.enter_lobby(lobby, &email, keep, now);
            }
            Err(e) => {
                let why = e.to_string();
                // The website no longer knows it: the password is wanted again.
                if why == "session_ended" {
                    self.session = None;
                    self.saved.session = None;
                    self.keep();
                }
                self.sign_out(&why);
            }
        }
    }

    fn sign_in(&mut self, ticket: &str, email: &str, remember: bool, now: f64) -> Result<()> {
        let lobby = online::Online::login(&self.args.server, ticket)?;
        self.enter_lobby(lobby, email, remember, now);
        Ok(())
    }

    /// What came of a new login: into the lobby, or why not.
    fn signed(
        &mut self,
        signed: Result<(String, Option<String>)>,
        email: String,
        remember: bool,
        now: f64,
    ) {
        let signed = signed.and_then(|(ticket, session)| {
            self.session = session;
            self.sign_in(&ticket, &email, remember, now)
        });
        match signed {
            Ok(()) => {
                self.saved = Saved {
                    email,
                    session: self.session.clone().filter(|_| remember),
                };
                self.keep();
            }
            Err(e) => {
                self.forget();
                self.select().panel.refused(&e.to_string());
            }
        }
    }

    fn enter_lobby(&mut self, lobby: online::Lobby, email: &str, remember: bool, now: f64) {
        (self.again, self.retry, self.browser) = (None, None, None);
        let (heroes, slots) = (lobby.heroes.clone(), lobby.slots);
        self.select().sign_in(email, remember, heroes, slots, now);
        self.lobby = Some(lobby);
    }

    fn sign_out(&mut self, note: &str) {
        self.lobby = None;
        self.create = None;
        self.select().sign_out(note);
    }

    /// Ends this sign-in's login on the website.
    fn forget(&mut self) {
        if let Some(session) = self.session.take() {
            let _ = online::forget(&self.args.web, &session);
        }
    }

    fn forget_unsaved(&mut self) {
        // In a browser it is the website's too, and the browser knows how long it lasts.
        if cfg!(target_arch = "wasm32") {
            return;
        }
        if !self.keep || self.session != self.saved.session {
            self.forget();
        }
    }

    fn keep(&self) {
        if self.keep {
            self.saved.store();
        }
    }

    /// Opens the creation screens with `name` typed.
    fn make(&mut self, name: &str, now: f64) -> Result<()> {
        self.create = Some(Box::new(create::Creation::new(&self.vfs, name, now)?));
        Ok(())
    }

    /// Whether a button was clicked, for its sound.
    fn take_clicked(&mut self) -> bool {
        match &mut self.create {
            Some(s) => std::mem::take(&mut s.clicked),
            // Gone over the game once it starts.
            None => self.select.as_mut().is_some_and(|s| s.take_clicked()),
        }
    }

    /// The game, once loaded for the hero going in.
    fn update(&mut self, now: f64) -> Result<Option<Game>> {
        if let Some(s) = &mut self.create {
            let decided = s.update(now).map(Decided::Create);
            self.decide(decided, now)?;
        }
        self.reconnected(now);
        self.hear_lobby();
        let came = self.browser.as_mut().and_then(|(_, task)| task.done());
        if let Some(came) = came {
            (self.browser, self.called) = (None, true);
            match came {
                Ok((ticket, session, email)) => {
                    let remember = self.select().panel.remembers();
                    self.signed(Ok((ticket, Some(session))), email, remember, now);
                }
                Err(e) => self.select().panel.refused(&e.to_string()),
            }
        }
        self.entered(now)
    }

    /// The heroes change as they come and go in another client; one held stays in the hand.
    fn hear_lobby(&mut self) {
        let held = self.select.as_ref().is_none_or(|s| s.holds());
        let Some(lobby) = self.lobby.as_mut().filter(|_| !held) else {
            return;
        };
        match lobby.news() {
            Ok(Some(heroes)) => self.select().renew(heroes),
            Ok(None) => {}
            Err(e) => {
                fault::tell("lost_server", format!("choosing a hero: {e:#}"));
                self.lost();
            }
        }
    }

    fn mouse_move(&mut self, p: Vec2, now: f64) {
        match &mut self.create {
            Some(s) => s.mouse_move(p, now),
            None => self.select().mouse_move(p, now),
        }
        self.slide();
    }

    /// The music follows its slider while it is held.
    fn slide(&mut self) {
        let Some(select) = &mut self.select else {
            return;
        };
        if let Some(music) = select.panel.slide() {
            self.play_at(music);
        }
    }

    fn play_at(&mut self, music: u8) {
        if self.keep {
            let mut prefs = settings::Preferences::load();
            prefs.music = music;
            prefs.save();
            self.turned = true;
        }
    }

    fn mouse_down(&mut self, now: f64) {
        match &mut self.create {
            Some(s) => s.mouse_down(),
            None => self.select().mouse_down(now),
        }
        self.slide();
    }

    fn mouse_up(&mut self, now: f64) -> Result<()> {
        let decided = match &mut self.create {
            Some(s) => s.mouse_up(now).map(Decided::Create),
            None => self.select().mouse_up(now).map(Decided::Select),
        };
        self.decide(decided, now)
    }

    fn right_down(&mut self, now: f64) {
        if self.create.is_none() {
            self.select().right_down(now);
        }
    }

    fn scroll(&mut self, dx: f32, now: f64) {
        if let Some(s) = &mut self.create {
            s.scroll(dx, now);
        }
    }

    fn key(&mut self, code: KeyCode, text: Option<&str>, now: f64) -> Result<()> {
        let decided = match &mut self.create {
            Some(s) => s.key(code, text, now).map(Decided::Create),
            None => self.select().key(code, text, now).map(Decided::Select),
        };
        self.decide(decided, now)
    }

    fn draw(&mut self, gfx: &mut Gfx, f: &mut Frame, span: [f32; 2], dpi: f32, now: f64) {
        match &mut self.create {
            Some(s) => s.draw(gfx, f, span, dpi, now),
            None => self.select().draw(gfx, f, span, dpi, now),
        }
    }

    /// Acts on what the player decided. Only a broken screen is an error; what the website
    /// or the server refuse, the screens say.
    fn decide(&mut self, decided: Option<Decided>, now: f64) -> Result<()> {
        use Decided::{Create, Select};
        use select::Outcome::*;
        let Some(decided) = decided else {
            return Ok(());
        };
        match decided {
            Select(SignIn {
                email,
                password,
                remember,
            }) => {
                // Always a login to keep, so "Save Account" can still be turned on.
                let signed = online::ticket(&self.args.web, &email, &password, true, remember);
                self.signed(signed, email, remember, now);
            }
            #[cfg(not(target_arch = "wasm32"))]
            Select(Browser) => {
                let (wanted, web) = (Arc::new(()), self.args.web.clone());
                let weak = Arc::downgrade(&wanted);
                let task = Task::new(move || online::by_browser(&web, &weak));
                self.browser = Some((wanted, task));
            }
            #[cfg(target_arch = "wasm32")]
            Select(Browser) => {}
            Select(Remember(on)) => {
                #[cfg(target_arch = "wasm32")]
                if let Some(session) = &self.session {
                    let _ = online::save(&self.args.web, session, on);
                }
                self.saved.session = self.session.clone().filter(|_| on);
                self.keep();
            }
            Select(Music(music)) => self.play_at(music),
            Select(Language(lang)) => {
                data::set_lang(lang);
                if self.keep {
                    keep_lang();
                }
            }
            Select(Register) => browse(&format!(
                "{}/register?lang={}",
                self.args.web,
                data::lang().code()
            )),
            Select(Forgot) => browse(&format!(
                "{}/forgot-password?lang={}",
                self.args.web,
                data::lang().code()
            )),
            Select(SignOut) => {
                self.forget();
                self.saved = Saved {
                    email: self.select().panel.email().into(),
                    session: None,
                };
                self.keep();
                self.sign_out("");
            }
            Select(Enter(name, replace)) => {
                let heroes = self.lobby.iter().flat_map(|l| l.heroes.iter().flatten());
                let map = heroes.filter(|h| h.name == name).map(|h| h.map).next();
                self.go_in(map, Box::new(move |lobby| lobby.enter(&name, replace)));
            }
            Select(select::Outcome::Create) => self.make("", now)?,
            Select(Swap(a, b)) => {
                if let Some(lobby) = &mut self.lobby
                    && let Err(e) = lobby.swap(a, b)
                {
                    fault::tell("lost_server", format!("moving a hero: {e:#}"));
                }
            }
            Select(Leave(name, leaves)) => {
                let Some(lobby) = &mut self.lobby else {
                    return Ok(());
                };
                if let Err(e) = lobby.leave(&name, leaves) {
                    self.dropped(&e, now);
                }
            }
            Create(create::Outcome::Make {
                name,
                profession,
                body,
            }) => {
                let platform = self.select().empty_chosen() as u8;
                self.go_in(
                    None,
                    Box::new(move |lobby| lobby.create(&name, profession, body, platform)),
                );
            }
            Create(create::Outcome::Quit) => self.create = None,
        }
        Ok(())
    }

    /// Asks the server in, and loads the game if it lets the hero in, away from the screens. The
    /// hero was last on `map`, or is new.
    fn go_in(&mut self, map: Option<net::MapId>, enter: Enter) {
        let Some(lobby) = self.lobby.take() else {
            return;
        };
        let (args, vfs) = (self.args.clone(), self.vfs.clone());
        self.entering = Some(Task::new(move || {
            // A browser fetches it all first, which may take minutes: the hero is not yet in the
            // world, and the server waits.
            let map = map.unwrap_or(data::get().home().map);
            let loaded = cfg!(target_arch = "wasm32").then(|| Loaded::new(&args, &vfs, map));
            let loaded = match loaded.transpose() {
                Ok(loaded) => loaded,
                Err(e) => return Answer::Broken(e),
            };
            match enter(lobby) {
                Ok(Ok(entered)) => match Game::enter(&args, vfs, entered, loaded) {
                    Ok(game) => Answer::Plays(Box::new(game)),
                    Err(e) => Answer::Broken(e),
                },
                Ok(Err((lobby, why))) => Answer::Refused(lobby, why),
                Err(e) => Answer::Dropped(e),
            }
        }));
    }

    /// The connection dropped: signs in again, or signs out.
    fn dropped(&mut self, e: &anyhow::Error, now: f64) {
        fault::tell("lost_server", format!("{e:#}"));
        self.forget_unsaved();
        self.sign_out("cant_connect");
        self.resume(now);
    }

    /// The server's answer once it came: the game, its first screen over it, or why not on
    /// the screen the hero came from. A dropped connection signs in again, or signs out.
    fn entered(&mut self, now: f64) -> Result<Option<Game>> {
        let Some(answer) = self.entering.as_mut().and_then(Task::done) else {
            return Ok(None);
        };
        self.entering = None;
        match answer {
            Answer::Plays(mut game) => {
                // A hero made: its bars close over the first screen.
                if self.create.take().is_some() {
                    self.select().close(now);
                }
                let select = self.select.take().expect("the first screen");
                game.glide = select.platform().map(|feet| Glide {
                    feet,
                    since: None,
                    done: 0.0,
                    zoomed: 0.0,
                });
                game.curtain = Some(select::Curtain::new(select, now));
                return Ok(Some(*game));
            }
            Answer::Refused(lobby, why) => {
                self.lobby = Some(lobby);
                match &mut self.create {
                    Some(s) => s.refused(&why),
                    None => self.select().refused(&why, now),
                }
            }
            Answer::Dropped(e) => self.dropped(&e, now),
            Answer::Broken(e) => return Err(e),
        }
        Ok(None)
    }
}

impl Drop for Front {
    /// An unsaved login lasts until the client closes.
    fn drop(&mut self) {
        self.forget_unsaved();
    }
}

/// Opens a page in the player's browser.
#[cfg(target_arch = "wasm32")]
fn browse(url: &str) {
    browser::tell("open", url);
}

#[cfg(not(target_arch = "wasm32"))]
fn browse(url: &str) {
    let mut open = if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else if cfg!(windows) {
        let mut open = std::process::Command::new("rundll32");
        open.arg("url.dll,FileProtocolHandler");
        open
    } else {
        std::process::Command::new("xdg-open")
    };
    if let Err(e) = open.arg(url).spawn() {
        fault::tell("cant_browse", e);
    }
}

fn title(vfs: &Arc<Vfs>) -> Task<Sound> {
    let vfs = vfs.clone();
    Task::new(move || Sound::title(&vfs))
}

/// Whether `event` shows the player's hands on the mouse, last at `mouse`, or on the keyboard: a
/// mouse that a table's shaking moves is in no hand.
fn takes_over(event: &Event, mouse: Vec2) -> bool {
    match event {
        Event::CursorMoved(to) => mouse.x >= 0.0 && to.distance(mouse) > 6.0,
        Event::MouseInput { state, .. } => *state == ElementState::Pressed,
        Event::MouseWheel(_) | Event::PinchGesture(_) => true,
        Event::Key(press) => press.down,
        _ => false,
    }
}

struct Launcher {
    playing: Option<Box<App>>,
    vfs: Arc<Vfs>,
    front: Front,
    /// The title's music, which goes on under the bars into the game.
    sound: Option<Sound>,
    /// It, starting beside the window: opening the speakers takes a while.
    title: Option<Task<Sound>>,
    cursors: [Option<CursorArt>; POINTERS],
    state: Option<WindowState>,
    start: Instant,
    frame: Frame,
    /// The pointer, in pixels.
    mouse: Vec2,
    mods: ModifiersState,
    quit: bool,
    /// Why it ends, if not because the player wants it.
    #[cfg(not(target_arch = "wasm32"))]
    broke: Option<anyhow::Error>,
}

impl Launcher {
    fn new(
        vfs: Arc<Vfs>,
        front: Front,
        cursors: [Option<CursorArt>; POINTERS],
        playing: Option<Box<App>>,
    ) -> Self {
        Self {
            title: playing.is_none().then(|| title(&vfs)),
            sound: None,
            playing,
            cursors,
            vfs,
            front,
            state: None,
            start: Instant::now(),
            frame: Frame::default(),
            mouse: Vec2::ZERO,
            mods: ModifiersState::empty(),
            quit: false,
            #[cfg(not(target_arch = "wasm32"))]
            broke: None,
        }
    }

    /// Puts the first screen on its window.
    fn show_on(&mut self, s: WindowState) {
        s.pane.point(Some((0, 0)));
        self.state = Some(s);
        self.start = Instant::now();
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Back to the first screen once the game asks for it.
    fn leave_play(&mut self) {
        let Some(app) = &mut self.playing else { return };
        self.quit |= app.quit;
        let Some(why) = app.game.back else { return };
        self.state = app.state.take();
        self.mouse = app.mouse.max(Vec2::ZERO);
        self.playing = None;
        if let Err(e) = self.front.back(why) {
            return self.fail(e);
        }
        self.title = Some(title(&self.vfs));
        self.start = Instant::now();
    }

    /// The controller's part of a frame.
    fn pad(&mut self, now: f64) -> Result<()> {
        let Some(s) = &mut self.state else {
            return Ok(());
        };
        let input = s.pads.poll(!s.pane.has_focus());
        s.show_cursor(!input.on);
        self.front.pad_frame(input, now)
    }

    /// The mouse or the keyboard is used again.
    fn put_pad_down(&mut self, now: f64) {
        if self.state.as_mut().is_some_and(|s| s.pads.rest())
            && let Err(e) = self.pad(now)
        {
            fault::tell("pad_failed", format!("{e:#}"));
        }
    }

    /// Where the pointer is on the stage.
    fn stage_mouse(&self) -> Vec2 {
        let Some(s) = &self.state else {
            return Vec2::splat(-1.0);
        };
        let (camera, _) = create::Creation::view((s.config.width, s.config.height));
        camera.origin + self.mouse / camera.scale
    }

    /// Whether another window is in front.
    fn away(&self) -> bool {
        self.state.as_ref().is_some_and(|s| !s.pane.has_focus())
    }

    /// The title's music as loud as the player's settings have it.
    fn hush(&mut self, away: bool) {
        if let Some(sound) = &mut self.sound {
            sound.set_away(away, &settings::Preferences::load());
        }
    }

    /// Plays a click, and gives back the game once a hero plays, the first screen over it.
    fn step(&mut self, step: Result<Option<Game>>) -> Option<App> {
        if self.front.take_clicked()
            && let Some(sound) = &mut self.sound
        {
            sound.click(&self.vfs);
        }
        if std::mem::take(&mut self.front.turned) {
            self.hush(self.away());
        }
        match step {
            Ok(None) => None,
            Ok(Some(mut game)) => {
                game.sound.set_away(self.away(), &game.ui.prefs);
                if let Some(curtain) = &mut game.curtain {
                    let late = || self.title.take()?.wait();
                    curtain.title = self.sound.take().or_else(late);
                }
                let mut app = App::new(game, self.state.take());
                if app.state.as_ref().is_some_and(|s| s.pads.on()) {
                    app.mouse = self.mouse;
                }
                Some(app)
            }
            Err(e) => {
                self.fail(e);
                None
            }
        }
    }

    /// Ends the game, and the player is told that it did.
    #[cfg(target_arch = "wasm32")]
    fn fail(&mut self, e: anyhow::Error) {
        panic!("{e:#}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fail(&mut self, e: anyhow::Error) {
        self.broke = Some(e);
        self.quit = true;
    }

    fn redraw(&mut self) -> Option<App> {
        let now = self.now();
        if let Some(sound) = self.title.as_mut().and_then(Task::done) {
            (self.title, self.sound) = (None, Some(sound));
            self.hush(self.away());
        }
        let step = self.pad(now).and_then(|()| self.front.update(now));
        if let Some(app) = self.step(step) {
            return Some(app);
        }
        let s = self.state.as_mut()?;
        #[cfg(not(target_arch = "wasm32"))]
        if std::mem::take(&mut self.front.called) {
            s.pane.to_front();
        }
        let out = s.canvas()?;
        s.gfx.receive();
        let size = (s.config.width, s.config.height);
        let (camera, span) = create::Creation::view(size);
        self.front
            .draw(&mut s.gfx, &mut self.frame, span, camera.scale, now);
        self.front
            .draw_pad(&mut s.gfx, &mut self.frame, &self.cursors, camera.scale);
        let view = out.texture.create_view(&gfx::shown_as());
        let none = Frame::default();
        s.gfx
            .render(&view, size, &[(&camera, &none), (&camera, &self.frame)]);
        out.present();
        None
    }

    fn front_event(&mut self, event: Event) -> Option<App> {
        let now = self.now();
        if self.state.as_ref().is_some_and(|s| s.pads.on()) {
            if !takes_over(&event, self.mouse) {
                if matches!(event, Event::CursorMoved(_)) {
                    return None;
                }
            } else {
                self.put_pad_down(now);
            }
        }
        match event {
            Event::CloseRequested => self.quit = true,
            Event::Resized(size) => {
                if let Some(s) = &mut self.state {
                    s.resize(size);
                }
            }
            Event::CursorMoved(at) => {
                self.mouse = at;
                let p = self.stage_mouse();
                self.front.mouse_move(p, now);
            }
            Event::MouseInput {
                state,
                button: MouseButton::Left,
            } => {
                if state == ElementState::Pressed {
                    self.front.mouse_down(now);
                } else {
                    let step = self.front.mouse_up(now).map(|()| None);
                    return self.step(step);
                }
            }
            Event::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
            } => self.front.right_down(now),
            Event::MouseWheel(delta) => {
                let dx = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x + y) * 40.0,
                    MouseScrollDelta::PixelDelta(p) => {
                        let size = |s: &WindowState| (s.config.width, s.config.height);
                        let scale = |s| create::Creation::view(size(s)).0.scale;
                        (p.x + p.y) as f32 / self.state.as_ref().map_or(1.0, scale)
                    }
                };
                self.front.scroll(dx, now);
            }
            Event::Focused(on) => self.hush(!on),
            Event::ModifiersChanged(mods) => self.mods = mods,
            Event::Key(press) if press.down => {
                if let Some(code) = press.code {
                    use KeyCode::{Enter, Escape, NumpadEnter};
                    if press.repeat && matches!(code, Enter | NumpadEnter | Escape) {
                        return None;
                    }
                    let text = typed(&press, self.mods);
                    let step = self.front.key(code, text.as_deref(), now);
                    return self.step(step.map(|()| None));
                }
            }
            Event::RedrawRequested => return self.redraw(),
            _ => {}
        }
        None
    }

    fn event(&mut self, event: Event) {
        if let Some(app) = &mut self.playing {
            app.event(event);
            self.leave_play();
        } else if let Some(mut app) = self.front_event(event) {
            if let Some(s) = &app.state {
                s.pane.point(None);
                app.game.ui.prefs.fullscreen = s.pane.full();
                app.game.gm.set_adapter(&s.adapter);
            }
            self.playing = Some(Box::new(app));
        }
    }

    /// Between events: when it wants the next picture; none for at once.
    fn idle(&mut self) -> Option<Instant> {
        if let Some(app) = &mut self.playing {
            let due = app.idle();
            self.leave_play();
            due
        } else {
            self.state.as_ref().and_then(WindowState::due)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl ApplicationHandler for Launcher {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(app) = &mut self.playing {
            if app.state.is_none() {
                match open_window(el, self.vfs.clone(), &self.cursors) {
                    Ok(state) => app.show_on(state),
                    Err(e) => self.fail(e),
                }
            }
        } else if self.state.is_none() {
            match open_window(el, self.vfs.clone(), &self.cursors) {
                Ok(state) => self.show_on(state),
                Err(e) => self.fail(e),
            }
        }
        if self.quit {
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        if let Some(event) = Event::of(event) {
            self.event(event);
        }
        if self.quit {
            el.exit();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let due = self.idle();
        if self.quit {
            el.exit();
        }
        if let Some(due) = due {
            el.set_control_flow(ControlFlow::WaitUntil(due));
            return;
        }
        el.set_control_flow(ControlFlow::Poll);
        let app = self.playing.as_ref().and_then(|app| app.state.as_ref());
        if let Some(s) = app.or(self.state.as_ref()) {
            s.pane.window.request_redraw();
        }
    }
}

/// What draws without a window.
fn offscreen(vfs: &Arc<Vfs>) -> Result<(Gfx, wgpu::Adapter)> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).context("no GPU")?;
    let (device, queue) = gfx::device(&adapter)?;
    Ok((Gfx::new(device, queue, vfs.clone()), adapter))
}

/// A key by the name scripts give it.
fn named_key(name: &str) -> Option<KeyCode> {
    Some(match name {
        "space" => KeyCode::Space,
        "f12" => KeyCode::F12,
        "cmd-z" | "cmd-shift-z" => KeyCode::KeyZ,
        "cmd-d" => KeyCode::KeyD,
        "tab" => KeyCode::Tab,
        "home" => KeyCode::Home,
        "delete" => KeyCode::Delete,
        "back" => KeyCode::Backspace,
        "plus" => KeyCode::Equal,
        "minus" => KeyCode::Minus,
        "enter" => KeyCode::Enter,
        "up" => KeyCode::ArrowUp,
        "down" => KeyCode::ArrowDown,
        "left" => KeyCode::ArrowLeft,
        "right" => KeyCode::ArrowRight,
        _ => return settings::script_key(name),
    })
}

/// Runs the screens before the game without a window, by the script's first commands (`wait
/// MS`, `pointer X,Y` on the 1024 × 768 stage, `down`, `up`, `click`, `rclick`, `type TEXT`, `key
/// enter|esc|back|tab|left|right`); the rest is for the game. `None` if the script ends
/// before a hero plays.
fn headless_front(args: &mut Args, front: &mut Front) -> Result<Option<Game>> {
    let (mut gfx, _) = offscreen(&front.vfs)?;
    let mut frame = Frame::default();
    let commands = args.script.split(';').map(str::trim);
    let commands = commands.filter(|c| !c.is_empty()).map(str::to_string);
    let mut commands: Vec<String> = commands.rev().collect();
    let (camera, span) = create::Creation::view(args.size);
    let dt = 1000.0 / 60.0;
    let (mut now, mut wait_until, mut index) = (0.0f64, 0.0, 0);
    let cursors = cursor_art(&front.vfs);
    let mut pads = pad::Pads::default();
    let shoot = |gfx: &mut Gfx, front: &mut Front, frame: &mut Frame, now, settle: bool| {
        let start = Instant::now();
        loop {
            gfx.receive();
            front.draw(gfx, frame, span, camera.scale, now);
            front.draw_pad(gfx, frame, &cursors, camera.scale);
            if !settle || gfx.loading() == 0 || start.elapsed().as_secs() > 5 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // The screens are an interface layer over an empty world.
        let none = Frame::default();
        gfx.screenshot(args.size, &[(&camera, &none), (&camera, &*frame)])
    };
    loop {
        front.pad_frame(pads.poll(false), now)?;
        let step = front.update(now)?;
        let waiting = front.entering.is_some();
        if now >= wait_until && step.is_none() && !waiting {
            let Some(command) = commands.pop() else {
                if let Some(out) = &args.shot {
                    shoot(&mut gfx, front, &mut frame, now, true)?.save(out)?;
                    println!("{}", out.display());
                }
                return Ok(None);
            };
            let (name, rest) = command.split_once(' ').unwrap_or((&command, ""));
            match name {
                "wait" => wait_until = now + rest.parse::<u32>()? as f64,
                "pad" => pads.script(rest)?,
                "pointer" | "mouse" => front.mouse_move(pair(rest)?.as_vec2(), now),
                "scroll" => front.scroll(rest.parse::<f32>()? * 40., now),
                "esc" => front.key(KeyCode::Escape, None, now)?,
                "down" => front.mouse_down(now),
                "up" => front.mouse_up(now)?,
                "rclick" => front.right_down(now),
                "click" => {
                    front.mouse_down(now);
                    front.mouse_up(now)?;
                }
                "type" => front.key(KeyCode::KeyA, Some(rest), now)?,
                "key" => {
                    let key = match rest {
                        "esc" => KeyCode::Escape,
                        _ => named_key(rest).with_context(|| format!("unknown key {rest}"))?,
                    };
                    front.key(key, None, now)?;
                }
                other => bail!("{other} before a hero plays"),
            }
        }
        if let Some(game) = step {
            commands.reverse();
            args.script = commands.join(";");
            return Ok(Some(game));
        }
        if let Some(dir) = &args.frames {
            std::fs::create_dir_all(dir)?;
            let img = shoot(&mut gfx, front, &mut frame, now, index == 0)?;
            img.save(dir.join(format!("front{index:05}.png")))?;
            index += 1;
        }
        // The server and the loading take real time.
        if front.again.is_some() || front.entering.is_some() || front.browser.is_some() {
            std::thread::sleep(std::time::Duration::from_secs_f64(dt / 1000.0));
        }
        now += dt;
        if now > 600_000.0 {
            bail!("script did not reach the game");
        }
    }
}
#[cfg(target_os = "macos")]
fn launch_macos_bundle() -> Result<()> {
    use std::os::unix::{fs::symlink, process::CommandExt};

    let executable = std::env::current_exe()?;
    let app = executable.ancestors().nth(3);
    if app.and_then(|app| app.extension()) == Some("app".as_ref()) {
        return Ok(());
    }

    // Launch Services takes the Dock and Cmd-Tab name from the enclosing app bundle.
    let contents = executable
        .parent()
        .context("client executable has no parent directory")?
        .join(format!("{}.app/Contents", data::APP_NAME));
    let binaries = contents.join("MacOS");
    std::fs::create_dir_all(&binaries)?;
    let pid = std::process::id();
    let plist = contents.join(format!("Info.{pid}.plist"));
    std::fs::write(&plist, include_bytes!("../Info.plist"))?;
    std::fs::rename(plist, contents.join("Info.plist"))?;

    // Mission Control and Finder draw the bundle's icon file, not the one set at run time.
    let resources = contents.join("Resources");
    let path = resources.join("icon.icns");
    let png = tq::pack_dir().join("icon.png");
    let written = |p: &std::path::Path| std::fs::metadata(p)?.modified();
    let fresh = matches!((written(&path), written(&png)), (Ok(icns), Ok(png)) if icns > png);
    if !fresh && let Ok(png) = std::fs::read(png) {
        std::fs::create_dir_all(&resources)?;
        let icns = icns(&png)?;
        if std::fs::read(&path).ok().as_deref() != Some(icns.as_slice()) {
            let temporary = resources.join(format!("icon.{pid}.icns"));
            std::fs::write(&temporary, icns)?;
            std::fs::rename(temporary, &path)?;
            // A newer bundle date makes macOS read the icon again.
            if let Some(app) = contents.parent()
                && let Ok(app) = std::fs::File::open(app)
            {
                app.set_modified(std::time::SystemTime::now()).ok();
            }
        }
    }

    let link = binaries.join(format!("client.{pid}"));
    let bundled = binaries.join("client");
    symlink(executable, &link)?;
    std::fs::rename(link, &bundled)?;
    Err(std::process::Command::new(bundled)
        .args(std::env::args_os().skip(1))
        .exec())
    .context("launch Fetih Online.app")
}

/// An Apple icon file holding `png` at every size a Mac draws an app icon at.
#[cfg(any(target_os = "macos", test))]
fn icns(png: &[u8]) -> Result<Vec<u8>> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)?;
    let mut body = Vec::new();
    for (kind, size) in [
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic07", 128),
        (b"ic13", 256),
        (b"ic08", 256),
        (b"ic14", 512),
        (b"ic09", 512),
    ] {
        let mut entry = Vec::new();
        let shrunk = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
        let mut to = std::io::Cursor::new(&mut entry);
        shrunk.write_to(&mut to, image::ImageFormat::Png)?;
        body.extend_from_slice(kind);
        body.extend_from_slice(&(entry.len() as u32 + 8).to_be_bytes());
        body.extend_from_slice(&entry);
    }
    let mut icns = b"icns".to_vec();
    icns.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    icns.extend_from_slice(&body);
    Ok(icns)
}

#[test]
fn the_camera_glides_to_the_zoom_asked_for() {
    let Some(mut game) = alone() else { return };
    game.update(0.0);
    assert_eq!(game.zoom, settings::USUAL);
    game.ui.prefs.zoom = 2.0;
    let mut last = game.zoom;
    for i in 1..=60 {
        game.update(i as f64 * 1000.0 / 60.0);
        assert!(game.zoom >= last && game.zoom <= 2.0);
        assert!(i > 1 || game.zoom < 1.5);
        last = game.zoom;
    }
    assert_eq!(last, 2.0);
}

#[test]
fn the_icon_file_holds_every_size_macos_asks_for() {
    let mut png = Vec::new();
    image::DynamicImage::new_rgba8(400, 400)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let icns = icns(&png).unwrap();
    assert_eq!(&icns[..4], b"icns");
    assert_eq!(
        u32::from_be_bytes(icns[4..8].try_into().unwrap()) as usize,
        icns.len()
    );
    let mut sizes = Vec::new();
    let mut at = 8;
    while at < icns.len() {
        let len = u32::from_be_bytes(icns[at + 4..at + 8].try_into().unwrap()) as usize;
        let entry = image::load_from_memory(&icns[at + 8..at + len]).unwrap();
        let kind = std::str::from_utf8(&icns[at..at + 4]).unwrap();
        sizes.push(format!("{kind} {}x{}", entry.width(), entry.height()));
        at += len;
    }
    assert_eq!(at, icns.len());
    let wanted = "ic11 32x32, ic12 64x64, ic07 128x128, ic13 256x256, ic08 256x256, \
        ic14 512x512, ic09 512x512";
    assert_eq!(sizes.join(", "), wanted);
}

fn headless(args: &Args, game: &mut Game) -> Result<String> {
    let (mut gfx, adapter) = offscreen(&game.vfs)?;
    game.gm.set_adapter(&adapter);
    let mut commands: Vec<(String, String, Vec<i32>)> = (args.script.split(';').map(str::trim))
        .filter(|c| !c.is_empty())
        .map(|c| {
            let (name, rest) = c.split_once(char::is_whitespace).unwrap_or((c, ""));
            let rest = rest.trim();
            let nums = rest.split(',').filter_map(|n| n.trim().parse().ok());
            (name.into(), rest.into(), nums.collect())
        })
        .collect();
    commands.reverse();
    let shifted = |name: &str| match name.strip_prefix("shift-") {
        Some(bare) => (bare.to_string(), ModifiersState::SHIFT),
        None => (name.to_string(), ModifiersState::empty()),
    };
    let dt = 1000.0 / 144.0;
    let mut now = 0.0f64;
    let mut wait_until = 0.0;
    let mut fight_since = None;
    let mut index = 0;
    let mut show_cursor = false;
    let mut mouse = Vec2::ZERO;
    let mut pads = pad::Pads::default();
    let started = std::time::Instant::now();
    if let Some(dir) = &args.frames {
        std::fs::create_dir_all(dir)?;
    }
    while !game.quit && game.back.is_none() {
        let still = game.curtain.is_none() && !game.hero.busy() && game.casts.is_empty();
        let fights = game.target.is_some() || game.spell.is_some();
        let idle = still && !fights && game.strikes.is_empty() && game.arrows.is_empty();
        if now >= wait_until && commands.is_empty() {
            game.held = None;
            if idle {
                break;
            }
        }
        // The player's own hands need not wait for the hero.
        let input_command = commands.last().is_some_and(|(name, _, _)| {
            let hands =
                "fight mouse pointer aim click ctrl-click down up key hold devtext wait scroll pad";
            hands.split(' ').any(|hand| hand == name)
        });
        if now >= wait_until
            && (input_command || idle)
            && let Some((name, text, n)) = commands.pop()
        {
            let target = IVec2::new(*n.first().unwrap_or(&0), *n.get(1).unwrap_or(&0));
            let camera = game.camera(args.size);
            game.set_mouse(mouse, args.size);
            match name.as_str() {
                "pad" => pads.script(&text)?,
                "walk" | "run" => {
                    game.hero.run = name == "run";
                    game.hero.walk_to(&game.world, target);
                }
                "jump" => game.hero.jump_to(target.as_vec2()),
                "charge" => game.hero.charge_to_point(game.world.cell_to_world(target)),
                "leap" => (game.hero).travel_to(game.world.cell_to_world(target), Travel::Leap),
                "far-charge" => {
                    (game.hero).travel_to(game.world.cell_to_world(target), Travel::Charge);
                }
                "esc" => {
                    if (game.editing() || !game.settings.escape())
                        && !game.gm_key(Some(KeyCode::Escape), None, false, false, false, now)
                    {
                        game.ui.escape();
                    }
                }
                "turn" => game.hero.turn_to(game.world.cell_to_world(target)),
                "key" if text == "shift-m" => {
                    // Held until a later `key m`, so `--shot` sees it.
                    game.press_binding(
                        Binding::new(Button::Key(KeyCode::KeyM), ModifiersState::SHIFT),
                        game.game_mouse(&camera),
                        now,
                    );
                }
                "key" => {
                    let name = text.as_str();
                    let (bare, mods) = shifted(name);
                    let key =
                        named_key(&bare).with_context(|| format!("unknown shortcut {name}"))?;
                    let binding = Binding::new(Button::Key(key), mods);
                    let taken = (!game.editing() && game.capture_binding(binding))
                        || game.gm_key(
                            Some(key),
                            None,
                            name.starts_with("cmd-"),
                            name == "cmd-shift-z",
                            false,
                            now,
                        );
                    game.gm.editor.key_up(key);
                    if taken {
                        game.held = None;
                    } else {
                        game.press_binding(binding, game.game_mouse(&camera), now);
                    }
                    game.cast_aimed(binding.button, game.game_mouse(&camera), now);
                    game.release_button(binding.button);
                }
                // A key held down to the end, so `--shot` sees what it aims.
                "hold" => {
                    let (bare, mods) = shifted(&text);
                    let key = settings::script_key(&bare)
                        .with_context(|| format!("unknown shortcut {text}"))?;
                    game.ui.prefs.hold_aim = true;
                    let binding = Binding::new(Button::Key(key), mods);
                    game.press_binding(binding, game.game_mouse(&camera), now);
                }
                "slot" => {
                    let (k, id) = (target.x as usize, target.y as u32);
                    game.ui.choice[k] = Some(id);
                }
                "press" => {
                    let hit = game.ui.activate(&text);
                    game.hit(hit, Vec2::ZERO, now);
                }
                "say" => {
                    game.ui.focus_chat();
                    game.ui.chat_text(&text);
                    game.ui.submit_chat(&game.hero.name, now);
                }
                "type" => {
                    if !game.ui.chat_focused() {
                        game.ui.focus_chat();
                    }
                    game.ui.chat_text(&text);
                }
                "devtext" => {
                    let typed = game.gm_key(None, Some(&text), false, false, false, now);
                    anyhow::ensure!(typed, "No focused field");
                }
                "mouse" | "pointer" => {
                    let scale = if name == "mouse" { game.ui.scale } else { 1.0 };
                    mouse = target.as_vec2() * scale;
                    game.set_mouse(mouse, args.size);
                    game.gm_move();
                    game.settings_move();
                    show_cursor = true;
                    game.build_view(&mut gfx, &camera, args.size, now);
                    game.pointer_frame(&camera, now);
                }
                // At the nearest monster, or at the hero named.
                "aim" => {
                    let body = if text.is_empty() {
                        game.nearest_monster().map(|i| {
                            let m = &game.monsters[i];
                            m.pos - Vec2::new(0.0, m.lift + m.height() / 2.0)
                        })
                    } else {
                        let hero = &game.peer_named(&text)?.hero;
                        Some((hero.pos + hero.bubble_world_pos()) / 2.0)
                    };
                    if let Some(body) = body {
                        mouse = (body - camera.origin) * camera.scale;
                        game.set_mouse(mouse, args.size);
                        show_cursor = true;
                        // Drawn, the monster has the shape a key's spell finds it by.
                        game.build_view(&mut gfx, &camera, args.size, now);
                    }
                }
                // Wheel movement in lines (up is positive).
                "scroll" => {
                    let lines = target.x as f32;
                    if !game.gm_scroll(lines, None, false)
                        && !game.ui.scroll_shop(lines)
                        && !game.ui.scroll_tree(lines)
                    {
                        game.zoom_by(lines * 0.1);
                    }
                }
                "rdown" => {
                    game.ui.press_rows();
                }
                "rup" => game.ui.release_rows(),
                "rclick" | "down" | "up" | "click" | "ctrl-click" => {
                    let world_mouse = game.game_mouse(&camera);
                    game.build_view(&mut gfx, &camera, args.size, now);
                    let (button, mods) = match name.as_str() {
                        "rclick" => (MouseButton::Right, ModifiersState::empty()),
                        "ctrl-click" => (MouseButton::Left, ModifiersState::CONTROL),
                        _ => (MouseButton::Left, ModifiersState::empty()),
                    };
                    if name != "up" {
                        game.mouse_press(button, mods, world_mouse, now);
                    }
                    if name != "down" {
                        game.build_view(&mut gfx, &camera, args.size, now);
                        game.mouse_release(button, world_mouse, now);
                    }
                    if show_cursor {
                        game.pointer_frame(&camera, now);
                    }
                }
                // A game master's orders: the server makes the hero so.
                "hp" | "mp" | "exp" | "level" => {
                    let (profession, mut level, mut exp, mut hp, mut mp) = game.become_as_is();
                    let value = target.x.max(0) as u64;
                    match name.as_str() {
                        "hp" => hp = value as u32,
                        "mp" => mp = value as u32,
                        "exp" => exp = exp.saturating_add(value),
                        _ => {
                            level = (value as u32).max(1);
                            if game.ui.worn_items().any(|item| item.level > level) {
                                bail!("remove equipment that requires a higher level first");
                            }
                            (hp, mp) = (u32::MAX, u32::MAX);
                        }
                    }
                    game.send_become(profession, level, exp, hp, mp);
                }
                "hunt" => {
                    game.spell = None;
                    game.target = game.nearest_monster();
                }
                // For so long after the thief or horse in sight, with the rope.
                "rope" => {
                    let since = *fight_since.get_or_insert(now);
                    let caught = game.quarry().is_none() && now - since > 3000.0;
                    if now - since > text.parse()? || caught {
                        println!("roped for {:.1} s, caught {caught}", (now - since) / 1000.0);
                        fight_since = None;
                        continue;
                    }
                    if let Some(i) = game.quarry() {
                        let m = &game.monsters[i];
                        let (cell, at) = (m.cell, m.pos);
                        let far = (cell - game.hero.cell).abs().max_element();
                        let held = game.ropes.iter().any(|r| r.holds.is_some());
                        if held || far > 8 {
                            if !game.hero.is_moving() {
                                game.hero.walk_to(&game.world, cell);
                            }
                        } else {
                            let to = game.world.cell_to_world(cell);
                            let way = to - at;
                            let ahead = way.clamp_length_max(150.0);
                            game.throw_rope(at + ahead, now);
                        }
                    }
                    commands.push((name, text, n));
                    commands.push(("wait".into(), String::new(), vec![60]));
                }
                // For so long against all that is near: plain blows, or with KEYS in turn, stepping
                // out of marks and, when hurt, out of the crowd.
                "fight" => {
                    let mut words = text.split(' ');
                    let most: f64 = words.next().unwrap_or_default().parse()?;
                    let mut keys: Vec<&str> = words.collect();
                    let since = *fight_since.get_or_insert(now);
                    let cell = game.hero.cell;
                    let near = |c: IVec2, far: i32| {
                        let foes = game.monsters.iter().filter(|m| m.alive() && !m.kind.guard);
                        foes.filter(|m| (m.cell - c).abs().max_element() <= far)
                            .count()
                    };
                    let full = game.hero.stats(game.ui.worn_items()).max_hp.max(1);
                    let life = game.hero.hp * 100 / full;
                    let spent = now - since;
                    if near(cell, 30) == 0 || game.hero.dead() || spent > most {
                        println!(
                            "fought {:.1} s, life {life}%, foes {}",
                            spent / 1000.0,
                            near(cell, 30)
                        );
                        fight_since = None;
                        (game.target, game.spell) = (None, None);
                        continue;
                    }
                    let marked = |c: IVec2| {
                        // Nobody sees a mark at once.
                        let seen = |m: &&reach::Mark| !m.over() && now - m.since > 300.0;
                        let mut ahead = game.marks.iter().filter(seen);
                        ahead.any(|m| rules::geo::in_area(m.blow.area, m.at, m.toward, c.as_vec2()))
                    };
                    let frail = game.hero.profession.0 >= 100;
                    let crowd = if frail { 0 } else { 1 };
                    let flees = marked(cell) || (frail || life < 50) && near(cell, 2) > crowd;
                    if !keys.is_empty() && flees && !game.hero.airborne() {
                        let (far, least) = if game.tower_no_jump { (5, 2) } else { (8, 4) };
                        let to = (-far..=far)
                            .flat_map(|x| (-far..=far).map(move |y| cell + IVec2::new(x, y)))
                            .filter(|&c| (c - cell).abs().max_element() >= least)
                            .filter(|&c| game.world.walkable(c) && !marked(c))
                            .min_by_key(|&c| (near(c, 3), (c - cell).length_squared()));
                        if let Some(to) = to {
                            (game.target, game.spell) = (None, None);
                            if game.tower_no_jump {
                                game.hero.walk_to(&game.world, to);
                            } else {
                                game.hero.jump_to(to.as_vec2());
                            }
                        }
                    } else if game.target.is_none()
                        && game.spell.is_none()
                        && !(frail && !keys.is_empty())
                    {
                        // First who keeps the others alive.
                        let foes = || game.monsters.iter().filter(|m| m.alive());
                        let keeps = |m: &Monster| {
                            m.kind.ward.is_some()
                                || foes().any(|o| {
                                    o.kind.key != m.kind.key
                                        && o.kind.raised_by.as_ref() == Some(&m.kind.key)
                                })
                        };
                        let away = |m: &Monster| rules::geo::paces(m.cell, cell);
                        let keeper = (0..game.monsters.len())
                            .filter(|&i| {
                                let m = &game.monsters[i];
                                m.alive() && away(m) < 16 && keeps(m)
                            })
                            .min_by_key(|&i| away(&game.monsters[i]));
                        game.target = keeper.or_else(|| game.nearest_monster());
                    }
                    let key = (!keys.is_empty()).then(|| keys.remove(0).to_string());
                    let turned = keys
                        .iter()
                        .copied()
                        .chain(key.as_deref())
                        .collect::<Vec<_>>();
                    let again = format!("{most} {}", turned.join(" "))
                        .trim_end()
                        .to_string();
                    commands.push((name, again, n));
                    commands.push(("wait".into(), String::new(), vec![120]));
                    if let Some(key) = key {
                        commands.push(("key".into(), key, Vec::new()));
                        commands.push(("aim".into(), String::new(), Vec::new()));
                    }
                }
                "wait" => wait_until = now + n.first().copied().unwrap_or(0) as f64,
                "map" => {
                    let key = text.split(',').next().unwrap_or_default();
                    let map = key.parse().map_err(anyhow::Error::msg)?;
                    game.change_map(map, Some(target), now)?;
                    game.send_teleport();
                }
                "talk" => {
                    let called = |n: &online::Npc| {
                        n.name == text
                            || n.id.to_string() == text
                            || n.booth.is_some_and(|b| format!("booth_{b}") == text)
                    };
                    let i = (game.online.npcs.iter().position(called))
                        .with_context(|| format!("no NPC {text} in sight"))?;
                    let id = game.online.npcs[i].id;
                    if game.online.npcs[i].booth.is_none() {
                        game.online.npcs[i].greet(now, game.hero.pos);
                    }
                    game.send_synced(net::Up::NpcTalk(id));
                }
                "npc" => {
                    let opt = n.first().copied().unwrap_or(net::CLOSE_OPTION as i32) as u8;
                    game.ui.activate(&format!("npc option {opt}"));
                }
                // As clicking another hero: to fight it, or after the Trade/View button.
                "foe" | "trader" | "viewer" | "invite" | "join" | "gift" => {
                    let peer = game.peer_named(&text)?;
                    let (id, body) = (peer.id, peer.hero.body);
                    match name.as_str() {
                        "foe" => game.foe = Some(id),
                        "gift" => game.ui.give_picked(id, body),
                        "invite" => game.send(net::Up::Team(net::TeamAction::Invite(id))),
                        "join" => game.send(net::Up::Team(net::TeamAction::Join(id))),
                        "viewer" => game.send(net::Up::ViewEquip { hero: id }),
                        _ => game.send(net::Up::TradeAsk { hero: id }),
                    }
                }
                "offer" => game.ui.offer_first(target.x as usize),
                "silver" => {
                    let amount = text.parse().context("invalid silver amount")?;
                    game.ui.trade_acts.push(ui::TradeAct::Silver(amount));
                }
                "drop" => game.drop_item(target.x as usize, game.hero.pos),
                "give" => game.send_command(net::Command::Give([
                    target.x as u32,
                    target.y.max(1) as u32,
                    n.get(2).map_or(0, |&b| b as u32),
                ])),
                "pickup" => {
                    let found = game.click_ground(game.ground_pos(target), now);
                    anyhow::ensure!(found, "no ground item at {target}");
                }
                // Prays for the dead hero named.
                "raise" => {
                    let id = game.peer_named(&text)?.id;
                    let peer = game.online.peers.iter().position(|p| p.id == id);
                    let casts = game.on_the_dead(skill::PRAY, peer.unwrap(), now);
                    anyhow::ensure!(casts, "can't {name} {text}");
                }
                "preset" => {
                    let preset = [gm::Preset::Starter, gm::Preset::Skilled, gm::Preset::Maxed];
                    let class = usize::try_from(target.x)
                        .ok()
                        .filter(|&i| i < gm::CLASS_COUNT)
                        .context("unknown preset class")?;
                    game.become_class(class, preset[target.y.clamp(0, 2) as usize]);
                }
                other => bail!("unknown script command {other}"),
            }
        }
        let pointer = game.pad_frame(&pads.poll(false), args.size, now);
        if let Some(pointer) = pointer {
            mouse = pointer;
            show_cursor = false;
        }
        game.set_mouse(mouse, args.size);
        if pointer.is_none() {
            let to = game.game_mouse(&game.camera(args.size));
            game.steer(ModifiersState::empty(), to, now);
        }
        game.update(now);
        gfx.receive();
        if pointer.is_some() {
            // It goes by what is drawn.
            game.build_view(&mut gfx, &game.camera(args.size), args.size, now);
        }
        game.lift_curtain(&gfx, now);
        game.gm.count_frame(now);
        if let Some(dir) = &args.frames {
            let img = settle(&mut gfx, game, args.size, now, show_cursor)?;
            img.save(dir.join(format!("{index:05}.png")))?;
            index += 1;
        }
        now += dt;
        // The server keeps real time, so the script does.
        let ahead = now - started.elapsed().as_secs_f64() * 1000.0;
        if ahead > 0.0 {
            std::thread::sleep(std::time::Duration::from_secs_f64(ahead / 1000.0));
        }
        if now > 600_000.0 {
            bail!("script did not finish");
        }
    }
    if let Some(out) = &args.shot {
        settle(&mut gfx, game, args.size, now, show_cursor)?.save(out)?;
        if let Some(list) = &args.textures {
            let mut options = std::fs::OpenOptions::new();
            let mut file = options.create(true).append(true).open(list)?;
            for path in gfx.loaded() {
                std::io::Write::write_fmt(&mut file, format_args!("{path}\n"))?;
            }
        }
        let (out, map) = (out.display(), game.world.id);
        let at = game.world.cell_at(game.hero.pos);
        println!("{out} on map {map} at cell {:.2},{:.2}", at.x, at.y);
    }
    commands.reverse();
    let left = (commands.iter()).map(|(name, rest, _)| format!("{name} {rest}"));
    Ok(left.collect::<Vec<_>>().join(";"))
}

/// Renders once every texture the view needs has loaded.
fn settle(
    gfx: &mut Gfx,
    game: &mut Game,
    size: (u32, u32),
    now: f64,
    show_cursor: bool,
) -> Result<image::RgbaImage> {
    let camera = game.camera(size);
    let start = Instant::now();
    loop {
        gfx.receive();
        game.build_view(gfx, &camera, size, now);
        if gfx.loading() == 0 && game.minimap.is_none() && !game.gm.editor.baking()
            || start.elapsed().as_secs() > 5
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    game.build_view(gfx, &camera, size, now);
    let cameras = (&camera, game.draw_curtain(gfx, size, now));
    let ui = game.ui_camera();
    let mut image = gfx.screenshot(size, &game.layers(&cameras, &ui))?;
    if show_cursor && let Some((kind, index)) = game.pointer_frame(&camera, now) {
        let frame = &game.cursors[kind].as_ref().unwrap().frames[index];
        let pos = (game.ui.mouse * game.ui.scale).round();
        image::imageops::overlay(
            &mut image,
            &frame.image,
            pos.x as i64 - i64::from(frame.hotspot[0]),
            pos.y as i64 - i64::from(frame.hotspot[1]),
        );
    }
    Ok(image)
}

/// The game's window, maximized, and what draws into it.
#[cfg(not(target_arch = "wasm32"))]
fn open_window(
    el: &ActiveEventLoop,
    vfs: Arc<Vfs>,
    cursor_art: &[Option<CursorArt>; POINTERS],
) -> Result<WindowState> {
    let attributes = Window::default_attributes()
        .with_title(data::APP_NAME)
        .with_inner_size(winit::dpi::LogicalSize::new(1280, 800))
        .with_min_inner_size(winit::dpi::LogicalSize::new(660, 590))
        .with_maximized(true)
        .with_fullscreen(
            settings::Preferences::load()
                .fullscreen
                .then_some(winit::window::Fullscreen::Borderless(None)),
        );
    // On a Mac the Dock and Cmd-Tab draw the bundle's icon (`launch_macos_bundle`).
    #[cfg(not(target_os = "macos"))]
    let icon = std::fs::read(vfs.root.join("icon.png")).ok();
    #[cfg(not(target_os = "macos"))]
    let attributes = if let Some(image) =
        icon.and_then(|png| image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok())
    {
        let make_icon = |size| {
            let pixels = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
            winit::window::Icon::from_rgba(pixels.into_rgba8().into_raw(), size, size)
                .expect("window icon")
        };
        #[cfg(target_os = "windows")]
        {
            use winit::platform::windows::WindowAttributesExtWindows;

            attributes
                .with_window_icon(Some(make_icon(32)))
                .with_taskbar_icon(Some(make_icon(256)))
        }
        #[cfg(not(target_os = "windows"))]
        attributes.with_window_icon(Some(make_icon(128)))
    } else {
        attributes
    };
    let window = Arc::new(el.create_window(attributes).expect("window"));
    let instance = wgpu::Instance::default();
    let surface = instance.create_surface(window.clone()).context("no GPU")?;
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
    }))
    .context("no GPU")?;
    let _ = fault::GPU.set(adapter.get_info().name);
    let (device, queue) = gfx::device(&adapter).context("no GPU")?;
    let size = window.inner_size();
    let pane = Pane::new(el, window, cursor_art);
    let made = (surface, adapter, device, queue);
    WindowState::new(pane, made, (size.width, size.height), vfs)
}

struct WindowState {
    adapter: wgpu::Adapter,
    cursor: Option<(usize, usize)>,
    /// The system's pointer is out of sight while a controller moves the game's own.
    hidden: bool,
    pads: pad::Pads,
    pane: Pane,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gfx: Gfx,
    /// When to draw next.
    due: Instant,
}

impl WindowState {
    fn new(
        pane: Pane,
        (surface, adapter, device, queue): (
            wgpu::Surface<'static>,
            wgpu::Adapter,
            wgpu::Device,
            wgpu::Queue,
        ),
        (width, height): (u32, u32),
        vfs: Arc<Vfs>,
    ) -> Result<Self> {
        let caps = surface.get_capabilities(&adapter);
        let (format, view_formats) = gfx::surface_format(&caps)?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats,
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        Ok(Self {
            cursor: None,
            hidden: false,
            pads: pad::Pads::new(),
            pane,
            surface,
            config,
            due: Instant::now(),
            gfx: Gfx::new(device, queue, vfs),
            adapter,
        })
    }

    fn resize(&mut self, size: glam::UVec2) {
        // macOS reports a passing size far past any texture while it goes full screen.
        let max = self.gfx.device.limits().max_texture_dimension_2d;
        self.config.width = size.x.clamp(1, max);
        self.config.height = size.y.clamp(1, max);
        self.surface.configure(&self.gfx.device, &self.config);
    }

    /// What to draw on, once the display is ready for it; `None` while it shows nothing, as when
    /// it sleeps.
    fn canvas(&mut self) -> Option<wgpu::SurfaceTexture> {
        use CurrentSurfaceTexture::*;
        let mut out = self.surface.get_current_texture();
        if matches!(out, Outdated | Lost | Validation) {
            self.surface.configure(&self.gfx.device, &self.config);
            out = self.surface.get_current_texture();
        }
        let out = match out {
            Success(out) | Suboptimal(out) => Some(out),
            _ => None,
        };
        // Behind another window it needs no more than 30 pictures a second.
        self.due = Instant::now();
        if out.is_none() || !self.pane.has_focus() {
            self.due += std::time::Duration::from_millis(33);
        }
        out
    }

    fn show_cursor(&mut self, shown: bool) {
        if self.hidden == shown {
            self.hidden = !shown;
            self.pane.show_cursor(shown);
        }
    }

    /// When to draw the next picture; none for at once.
    fn due(&self) -> Option<Instant> {
        (self.due > Instant::now()).then_some(self.due)
    }
}

struct App {
    game: Game,
    state: Option<WindowState>,
    occluded: bool,
    occluded_next: Instant,
    start: Instant,
    mouse: Vec2,
    mods: ModifiersState,
    quit: bool,
}

impl App {
    fn new(game: Game, state: Option<WindowState>) -> Self {
        Self {
            game,
            state,
            occluded: false,
            occluded_next: Instant::now(),
            start: Instant::now(),
            mouse: Vec2::ZERO,
            mods: ModifiersState::empty(),
            quit: false,
        }
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn cursor_world(&self) -> Option<Vec2> {
        let s = self.state.as_ref()?;
        let size = (s.config.width, s.config.height);
        let camera = self.game.camera(size);
        (self.mouse.x >= 0.0).then(|| camera.origin + self.mouse / camera.scale)
    }

    fn place_mouse(&mut self) {
        if let Some(s) = &self.state {
            let size = (s.config.width, s.config.height);
            self.game.set_mouse(self.mouse, size);
        }
    }

    /// The controller's part of a frame; where its pointer is while the player's hands are on it.
    fn pad(&mut self, now: f64) -> Option<Vec2> {
        let s = self.state.as_mut()?;
        let input = s.pads.poll(self.occluded || !s.pane.has_focus());
        let size = (s.config.width, s.config.height);
        let full = self.game.ui.prefs.fullscreen;
        let pointer = self.game.pad_frame(&input, size, now);
        s.show_cursor(pointer.is_none());
        if self.game.ui.prefs.fullscreen != full {
            s.pane.fill_screen(!full);
        }
        let hard = std::mem::take(&mut self.game.pad.rumble);
        if hard > 0.0 && pointer.is_some() && self.game.ui.prefs.rumble {
            s.pads.rumble(hard);
        }
        pointer
    }

    fn let_go(&mut self) {
        self.mouse = -Vec2::ONE;
        self.game.held = None;
        self.game.settings_release();
        self.game.ui.cancel_pointer();
    }

    /// Keys let go while another app has focus never reach this one.
    fn lose_focus(&mut self) {
        self.let_go();
        self.mods = ModifiersState::empty();
        self.game.ctrl = false;
        self.game.settings.cancel();
        self.game.arrow_keys.clear();
        self.game.aiming = None;
        self.game.pad_away();
        self.game.ui.show_big_map(false);
        self.game.gm_let_go();
    }
}

impl App {
    #[cfg(not(target_arch = "wasm32"))]
    fn show_on(&mut self, state: WindowState) {
        self.game.gm.set_adapter(&state.adapter);
        self.state = Some(state);
    }

    fn event(&mut self, event: Event) {
        let shut = self.game.curtain.as_ref().is_some_and(|c| !c.open());
        // Keys let go behind the curtain still count, or the hero walks on after it lifts.
        let moves = matches!(event, Event::CursorMoved(_));
        let takes_over = takes_over(&event, self.mouse);
        if shut && takes_over && !moves {
            return;
        }
        if self.state.as_ref().is_some_and(|s| s.pads.on()) {
            if takes_over && self.state.as_mut().is_some_and(|s| s.pads.rest()) {
                self.pad(self.now());
            } else if let Event::CursorMoved(at) = event {
                // Where it lies is known from now on.
                if self.mouse.x < 0.0 {
                    self.mouse = at;
                }
                return;
            } else if matches!(event, Event::CursorLeft) {
                return;
            }
        }
        match event {
            Event::CloseRequested => self.quit = true,
            Event::Resized(size) => {
                if let Some(s) = &mut self.state {
                    self.game.ui.prefs.fullscreen = s.pane.full();
                    s.resize(size);
                }
            }
            Event::ModifiersChanged(m) => {
                self.mods = m;
                self.game.ctrl = self.mods.control_key() || self.mods.super_key();
            }
            Event::CursorMoved(at) => {
                self.mouse = at;
                self.place_mouse();
                self.game.gm_move();
                self.game.settings_move();
            }
            Event::CursorLeft => self.let_go(),
            Event::Focused(on) => {
                let title = self.game.curtain.as_mut().and_then(|c| c.title.as_mut());
                for sound in title.into_iter().chain([&mut self.game.sound]) {
                    sound.set_away(!on, &self.game.ui.prefs);
                }
                if !on {
                    self.lose_focus();
                }
            }
            Event::MouseInput { state, button } => {
                self.place_mouse();
                let mouse = self.cursor_world();
                let now = self.now();
                if state == ElementState::Pressed {
                    let full = self.game.ui.prefs.fullscreen;
                    self.game.mouse_press(button, self.mods, mouse, now);
                    if self.game.ui.prefs.fullscreen != full
                        && let Some(s) = &self.state
                    {
                        s.pane.fill_screen(!full);
                    }
                } else {
                    self.game.mouse_release(button, mouse, now);
                }
            }
            Event::PinchGesture(delta) => {
                let factor = (delta as f32).exp();
                let mouse = self.game.ui.mouse;
                if self.game.editing() {
                    self.game.editor_zoom(factor, true);
                } else if !self.game.settings.over(mouse)
                    && !(self.game.gm.open && self.game.gm.board.over(mouse))
                {
                    self.game.ui.zoom_tree(factor);
                }
            }
            Event::MouseWheel(delta) => {
                if !self.game.editing() && self.game.settings.over(self.game.ui.mouse) {
                    return;
                }
                let (notches, pixels, lines, steps, nearer) = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (y, None, y.signum(), y, y * 0.1),
                    MouseScrollDelta::PixelDelta(p) => {
                        let by = Vec2::new(p.x as f32, p.y as f32);
                        let y = by.y;
                        (y / 20.0, Some(by), (y / 20.0).round(), y / 40.0, y * 0.002)
                    }
                };
                let zoom = self.mods.super_key() || self.mods.control_key();
                if self.game.gm_scroll(notches, pixels, zoom)
                    || self.cursor_world().is_none()
                    || self.game.ui.scroll_shop(steps)
                    || self.game.ui.scroll_tree(steps)
                    || lines != 0.0 && self.game.ui.scroll_chat(lines as i32)
                {
                    return;
                }
                self.game.zoom_by(nearer);
            }
            Event::Key(press) if press.down => {
                let code = press.code;
                if !self.game.editing()
                    && !self.game.ui.chat_focused()
                    && self.game.gm.board.focus.is_none()
                    && let Some(k) = code
                {
                    let binding = Binding::new(Button::Key(k), self.mods);
                    if !press.repeat && !self.mods.super_key() && self.game.capture_binding(binding)
                    {
                        return;
                    }
                    if k == KeyCode::Escape && self.game.settings.open {
                        if !press.repeat {
                            self.game.settings_release();
                            self.game.settings.escape();
                        }
                        return;
                    }
                }
                if code == Some(KeyCode::KeyI) && self.mods.super_key() && self.mods.alt_key() {
                    if !press.repeat {
                        self.game.toggle_gm();
                    }
                    self.game.held = None;
                    self.game.attack_key = None;
                    return;
                }
                let select = self.mods.control_key() || self.mods.super_key();
                let writing = self.game.ui.chat_focused() || self.game.gm.board.focus.is_some();
                let text = writing.then(|| typed(&press, self.mods)).flatten();
                let (typed, shift, now) = (text.as_deref(), self.mods.shift_key(), self.now());
                if (self.game).gm_key(code, typed, select, shift, press.repeat, now) {
                    self.game.held = None;
                    return;
                }
                if self.game.ui.chat_focused() {
                    if let Some(code) = code {
                        if self.game.ui.chat_key(code, &self.game.hero.name, now) {
                            self.game.sound.click(&self.game.vfs);
                        }
                        use KeyCode::*;
                        if matches!(
                            code,
                            Escape | Enter | NumpadEnter | Tab | Backspace | Delete
                        ) || matches!(code, ArrowLeft | ArrowRight | Home | End)
                        {
                            return;
                        }
                    }
                    if let Some(t) = text {
                        self.game.ui.chat_text(&t);
                    }
                } else if !press.repeat {
                    match code {
                        Some(KeyCode::Escape) => {
                            if self.game.aiming.take().is_none() {
                                self.game.ui.escape()
                            }
                        }
                        Some(KeyCode::Enter | KeyCode::NumpadEnter) => {
                            self.game.ui.enter();
                        }
                        Some(code) if !self.mods.super_key() => {
                            let b = Binding::new(Button::Key(code), self.mods);
                            self.game.press_binding(b, self.cursor_world(), self.now());
                        }
                        _ => {}
                    }
                }
            }
            Event::Key(press) => {
                if let Some(code) = press.code {
                    self.game.gm.editor.key_up(code);
                    let (mouse, now) = (self.cursor_world(), self.now());
                    self.game.cast_aimed(Button::Key(code), mouse, now);
                    self.game.release_button(Button::Key(code));
                }
            }
            Event::Occluded(hidden) => self.occluded = hidden,
            Event::RedrawRequested if !self.occluded => self.redraw(),
            _ => {}
        }
        self.quit |= self.game.quit;
    }

    /// Between events: when it wants the next picture, or its next step unseen; none for at once.
    fn idle(&mut self) -> Option<Instant> {
        if let (Some(call), Some(s)) = (self.game.ui.calls.take(), &self.state)
            && !s.pane.has_focus()
        {
            s.pane.call(call);
        }
        if self.occluded {
            // Keep the simulation and connection live without acquiring a drawable.
            let instant = Instant::now();
            if instant >= self.occluded_next {
                let now = self.now();
                self.pad(now);
                self.game.update(now);
                self.quit |= self.game.quit;
                self.occluded_next = instant + std::time::Duration::from_millis(16);
            }
            Some(self.occluded_next)
        } else {
            self.state.as_ref().and_then(WindowState::due)
        }
    }
}

impl App {
    fn redraw(&mut self) {
        let Some(s) = &mut self.state else { return };
        let mode = if self.game.gm.graphics.vsync {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::AutoNoVsync
        };
        if s.config.present_mode != mode {
            s.config.present_mode = mode;
            s.surface.configure(&s.gfx.device, &s.config);
        }
        // Waiting for the drawable first keeps `now` in step with the display.
        let Some(out) = s.canvas() else {
            let now = self.now();
            self.pad(now);
            self.game.update(now);
            return;
        };
        let now = self.now();
        let pointer = self.pad(now);
        if pointer.is_none() {
            self.game.steer(self.mods, self.cursor_world(), now);
        }
        self.game.update(now);
        let Some(s) = &mut self.state else { return };
        s.gfx.receive();
        self.game.lift_curtain(&s.gfx, now);
        let size = (s.config.width, s.config.height);
        self.game.set_mouse(pointer.unwrap_or(self.mouse), size);
        let camera = self.game.camera(size);
        let build = self
            .game
            .curtain
            .as_mut()
            .is_none_or(|c| c.needs_warm(s.gfx.loading()));
        if build {
            self.game.build_view(&mut s.gfx, &camera, size, now);
        }
        let cursor = self.game.pointer_frame(&camera, now);
        if s.cursor != cursor {
            s.pane.point(cursor);
            s.cursor = cursor;
        }
        let view = out.texture.create_view(&gfx::shown_as());
        let cameras = (&camera, self.game.draw_curtain(&mut s.gfx, size, now));
        let ui = self.game.ui_camera();
        s.gfx.render(&view, size, &self.game.layers(&cameras, &ui));
        out.present();
        self.game.gm.count_frame(now);
    }
}

/// A server for a test: welcomes the hero where heroes start, says `then`, and closes the
/// connection if `close`, else listens to it until the game goes.
#[cfg(test)]
fn test_server(then: Vec<net::Down>, close: bool) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let (s, _) = listener.accept().unwrap();
        let (mut r, mut w, _) = net::link::accept(s.try_clone().unwrap(), s, |_| {
            Ok(Some(net::link::ticket_key("")))
        })
        .unwrap()
        .unwrap();
        let _: net::Up = net::recv(&mut r).unwrap();
        let brief = net::Brief {
            leaves: None,
            online: false,
            name: "Hero".into(),
            profession: 100,
            level: 1,
            look: rules::hero::look(&Default::default(), 3, 0),
            map: data::MapId::by_key("twin_city").unwrap(),
        };
        let roster = net::Down::Roster {
            heroes: vec![Some(brief)],
            slots: 3,
        };
        net::send(&mut w, &roster).unwrap();
        let _: net::Up = net::recv(&mut r).unwrap();
        let hero = net::Hero {
            face: 0,
            flag: None,
            hair: 0,
            last_booth: Vec::new(),
            worn_pos: Vec::new(),
            alt_pos: Vec::new(),
            donated: 0,
            gift_day: 0,
            tower: Default::default(),
            tower_at: 0,
            horses: 0,
            jar: Default::default(),
            errand: 0,
            honor_spent: 0,
            market_from: None,
            bank: Default::default(),
            name: "Hero".into(),
            role: net::Role::GameMaster,
            profession: 100,
            body: 3,
            spouse: None,
            level: 1,
            exp: 0,
            map: data::get().home().map,
            cell: data::get().home().at,
            hp: 0,
            mp: 0,
            silver: 0,
            died_at: 0,
            shackled_until: 0,
            protected_until: 0,
            pk_points: 0,
            pk_mode: Default::default(),
            bag: Vec::new(),
            worn: Vec::new(),
            alt: Vec::new(),
            alt_on: false,
            skills: skill::class_skills(100)
                .into_iter()
                .map(|id| (id, 0))
                .chain(rules::skill::starter())
                .collect(),
            subclasses: Default::default(),
            tree: Default::default(),
        };
        let welcome = net::Down::Welcome {
            id: 1,
            hero: Box::new(hero),
            now_ms: 0,
        };
        let entered = net::Down::Entered(data::get().home().map);
        for msg in [welcome, entered].into_iter().chain(then) {
            net::send(&mut w, &msg).unwrap();
        }
        while !close && net::recv::<net::Up>(&mut r).is_ok() {}
    });
    addr
}

#[cfg(test)]
fn test_game_on(server: String) -> Option<Game> {
    let pack = tq::pack_dir();
    if !pack.exists() {
        return None;
    }
    let args = Args {
        pack,
        shot: Some(PathBuf::new()),
        size: (960, 600),
        server,
        name: "Hero".into(),
        ..Args::default()
    };
    Some(Game::new(&args).unwrap())
}

/// A game on a quiet server, with nobody near the hero.
#[cfg(test)]
fn alone() -> Option<Game> {
    test_game_on(test_server(Vec::new(), false))
}

/// The same with eight monsters round the hero where the server puts the
/// start's, each 4 to 12 cells off and reachable.
#[cfg(test)]
fn test_game() -> Option<Game> {
    let mut game = alone()?;
    let centre = game.hero.cell;
    let names = ["pheasant", "turtledove", "robin", "apparition"];
    for (id, name) in (1..).zip(names.iter().cycle().take(8)) {
        let kind = &game.kinds[*name];
        for _ in 0..30 {
            let mut away = || game.rng.below(25) as i32 - 12;
            let off = IVec2::new(away(), away());
            let cell = centre + off;
            if off.abs().max_element() < 4
                || !game.world.walkable(cell)
                || game.monsters.iter().any(|m| m.cell == cell)
                || game.world.path(centre, cell).last() != Some(&cell)
            {
                continue;
            }
            let mut m = Monster::new(&game.vfs, &game.db, &game.world, kind, cell).unwrap();
            m.id = id;
            game.monsters.push(m);
            break;
        }
    }
    Some(game)
}

/// The same, played by a class with its skills learned.
#[cfg(test)]
fn skilled(class: usize) -> Option<Game> {
    let mut game = test_game()?;
    game.become_class(class, gm::Preset::Skilled);
    Some(game)
}

/// The same, played by a class with all it can have.
#[cfg(test)]
fn maxed(class: usize) -> Option<Game> {
    let mut game = test_game()?;
    game.become_class(class, gm::Preset::Maxed);
    Some(game)
}

/// The clip and frame the hero is drawn in.
#[cfg(test)]
fn motion(g: &mut Game, now: f64) -> (u32, f32) {
    let pose = g.hero.pose(now, &mut g.model, &g.db);
    (pose.action, pose.frame)
}

/// Moves the hero alone on to `now`.
#[cfg(test)]
fn stride(g: &mut Game, now: f64) {
    let _ = (g.hero).update(now, &g.world, None, &g.db, &mut g.model);
}

#[cfg(test)]
fn head_for(g: &mut Game, to: Vec2, charge: bool) {
    match charge {
        true => g.hero.charge_to_point(to),
        false => g.hero.walk_to_point(to),
    }
}

/// The farthest cell in a row to the right, fewer than `cells` off, that a walk gets to.
#[cfg(test)]
fn eastward(g: &Game, cells: i32) -> IVec2 {
    (1..cells)
        .map(|x| g.hero.cell + IVec2::new(x, 0))
        .take_while(|&c| g.world.walkable(c))
        .last()
        .unwrap()
}

#[test]
fn losing_focus_lets_go_of_held_modifiers() {
    let Some(game) = test_game() else { return };
    let mut app = App::new(game, None);
    app.mods = ModifiersState::SHIFT | ModifiersState::ALT | ModifiersState::SUPER;
    app.game.held = Some(Button::Mouse(MouseButton::Left));
    app.lose_focus();
    assert!(app.mods.is_empty());
    assert!(app.game.held.is_none());
}

#[test]
fn a_run_bonus_covers_more_ground_and_never_jumps_the_stride() {
    let Some(mut g) = test_game() else { return };
    g.hero.run = true;
    g.hero.walk_to_point(g.hero.pos + Vec2::X * 500.0);
    let mut frame = 0.0;
    for (i, bonus) in [1.0, 1.0, 1.1, 1.25, 1.25, 1.0].into_iter().enumerate() {
        let now = i as f64 * 25.0;
        g.hero.movement.run_bonus = 1.0;
        let plain = g.hero.cells_per_ms(now, &g.db, &mut g.model);
        g.hero.movement.run_bonus = bonus;
        let rate = g.hero.cells_per_ms(now, &g.db, &mut g.model);
        assert!((rate / plain - bonus).abs() < 0.001);
        stride(&mut g, now);
        let next = g.hero.pose(now, &mut g.model, &g.db).frame;
        assert!((0.0..1.5).contains(&(next - frame)), "{frame} to {next}");
        frame = next;
    }
    assert!(frame > 0.0);
}

#[test]
fn switching_gaits_changes_the_clip_mid_stride() {
    let Some(mut g) = test_game() else { return };
    let to = eastward(&g, 12);
    g.hero.walk_to(&g.world, to);
    for (now, run, first) in [(0.0, false, 110), (16.0, true, 120), (32.0, false, 110)] {
        g.hero.run = run;
        stride(&mut g, now);
        let action = g.hero.pose(now, &mut g.model, &g.db).action;
        let clips = [first, first + 1];
        assert!(clips.contains(&action), "action {action} at {now}");
    }
}

#[test]
fn held_arrow_keys_walk_the_hero_and_letting_go_stops_it() {
    let Some(mut g) = alone() else { return };
    // Somewhere with neither a wall nor a ledge on the way.
    let open = (0..400)
        .map(|i| g.hero.cell + IVec2::new(i % 20 - 10, i / 20 - 10))
        .find(|&c| {
            let p = g.world.cell_to_world(c);
            g.world.walkable(c) && g.world.clear_walk(false, p, p + Vec2::X * 400.0)
        })
        .unwrap();
    g.hero.blink(&g.world, open.as_vec2(), 0.0);
    let from = g.hero.pos;
    g.arrow_keys.insert(KeyCode::ArrowRight);
    let mut t = 0.0;
    for _ in 0..30 {
        g.steer_by_keys(false);
        g.update(t);
        t += 16.0;
    }
    let way = g.hero.pos - from;
    assert!(way.x > 0.0 && way.y.abs() < 1.0, "walked {way}");
    g.arrow_keys.clear();
    g.steer_by_keys(false);
    let stopped = g.hero.pos;
    for _ in 0..30 {
        g.steer_by_keys(false);
        g.update(t);
        t += 16.0;
    }
    assert!(g.hero.pos.distance(stopped) < 1.0, "walked on, let go");
    g.arrow_keys.insert(KeyCode::ArrowUp);
    g.ui.focus_chat();
    assert!(!g.steer_by_keys(false), "they walk in a text field");
}

#[test]
fn walking_changes_foot_each_step() {
    let Some(mut game) = alone() else { return };
    game.hero.run = false;
    let to = eastward(&game, 12);
    assert!((to - game.hero.cell).x >= 4);
    game.hero.walk_to(&game.world, to);
    let mut actions = Vec::new();
    for t in (0..4000).step_by(16) {
        game.update(f64::from(t));
        actions.push(motion(&mut game, f64::from(t)).0);
    }
    let feet = [110, 111];
    assert!(
        feet.iter().all(|foot| actions.contains(foot)),
        "{actions:?}"
    );
}

#[test]
fn mounted_bonuses_split_between_stride_and_cadence() {
    let Some(mut g) = test_game() else { return };
    let to = g.hero.pos + Vec2::X * 500.0;
    for (preset, speed, cadence) in [
        (gm::Preset::Starter, 1.25, 1.10),
        (gm::Preset::Maxed, 1.50, 1.20),
    ] {
        g.become_class(0, preset);
        g.hero.mounted = true;
        g.hero.run = true;
        g.hero.vigor = g.hero.max_vigor;
        g.refresh_model();
        g.hero.walk_to_point(to);
        assert_eq!(g.hero.speed_mult(0.0), speed);
        let gallop = g.hero.cells_per_ms(0.0, &g.db, &mut g.model);
        assert!((g.hero.step_frame_ms(0.0) - g.hero.movement.frame_ms / cadence).abs() < 0.001);
        g.hero.charge_to_point(to);
        assert!(g.hero.charging());
        assert!((g.hero.step_frame_ms(0.0) - g.hero.movement.frame_ms / cadence).abs() < 0.001);
        assert_eq!(g.hero.cells_per_ms(0.0, &g.db, &mut g.model), 2.0 * gallop);
    }
}

#[test]
fn a_held_charge_covers_twice_a_gallop() {
    let Some(mut game) = test_game() else { return };
    let to = eastward(&game, 30);
    assert!((to - game.hero.cell).x >= 12);
    let to = game.world.cell_to_world(to);
    let mut gone = |charge: bool| {
        let g = &mut game;
        let start = g.hero.cell;
        g.hero.blink(&g.world, start.as_vec2(), 0.0);
        g.hero.mounted = true;
        let from = g.hero.pos;
        for t in (0..=400).step_by(16) {
            head_for(g, to, charge);
            stride(g, f64::from(t));
        }
        let d = g.hero.pos.distance(from);
        g.hero.blink(&g.world, start.as_vec2(), 0.0);
        d
    };
    let (gallop, charge) = (gone(false), gone(true));
    let times = charge / gallop;
    assert!((times - 2.0).abs() < 0.2, "{times} times a gallop");
    game.hero.mounted = true;
    game.hero.travel_to(to, Travel::Charge);
    stride(&mut game, 16.0);
    assert!(game.hero.charging(), "a far trip charges the whole way");
    // It charges till nothing is left, then gallops on.
    (game.hero.vigor, game.hero.max_vigor) = (3, 1000);
    game.hero.charge_to_point(to);
    assert!(game.hero.charging());
    game.hero.spend_vigor(1);
    assert!(game.hero.winded && !game.hero.charging());
    game.hero.run = true;
    assert!(game.hero.running() && game.hero.speed_mult(16.0) >= 1.0);
}

#[test]
fn a_steed_jumps_at_its_riders_pace_however_winded() {
    let Some(mut game) = test_game() else { return };
    let start = game.hero.cell;
    let Some(to) = (2..6).map(|x| start + IVec2::new(x, 0)).rfind(|&c| {
        game.world.jump_target(false, start.as_vec2(), c.as_vec2()) == Some(c.as_vec2())
    }) else {
        return;
    };
    let mut jump_ms = |mounted: bool, vigor: u32| {
        let g = &mut game;
        g.hero.blink(&g.world, start.as_vec2(), 0.0);
        (g.hero.mounted, g.hero.run) = (mounted, true);
        (g.hero.vigor, g.hero.winded) = (vigor, vigor == 0);
        g.hero.jump_to(to.as_vec2());
        (0..200).map(|t| f64::from(t * 16)).find(|&t| {
            stride(g, t);
            g.hero.cell == to
        })
    };
    let afoot = jump_ms(false, 0).expect("jumps on foot");
    assert_eq!(jump_ms(true, 1000), Some(afoot));
    assert_eq!(jump_ms(true, 0), Some(afoot));
}

#[test]
fn riding_starts_and_ends_at_once_and_on_the_run() {
    let Some(mut game) = alone() else { return };
    game.hit(Hit::Ride, Vec2::ZERO, 0.0);
    assert!(!game.hero.mounted, "no steed, no ride");
    wear(&mut game, Gear::Steed, 300000);
    game.hero.mp = 1000;
    let goal = game.hero.cell + IVec2::new(0, 6);
    game.hero.walk_to(&game.world, goal);
    assert!(game.hero.busy());
    assert!(!game.shortcut(KeyCode::KeyG, None, 0.0));
    assert!(game.hero.mounted && game.hero.busy());
}

#[test]
fn one_key_gets_on_and_off_the_steed() {
    let Some(mut game) = alone() else { return };
    wear(&mut game, Gear::Steed, 300172);
    game.hero.mp = 1000;
    let start = IVec2::new(300, 290);
    game.hero.blink(&game.world, start.as_vec2(), 0.0);
    let press = |game: &mut Game, mods, now| {
        game.press_binding(Binding::new(Button::Key(KeyCode::KeyG), mods), None, now);
    };
    let plain = ModifiersState::empty();
    press(&mut game, plain, 0.0);
    assert!(game.hero.mounted);

    // Off, nothing keeps the hero from getting straight back on.
    press(&mut game, plain, 100.0);
    assert!(!game.hero.mounted);
    assert!(!game.cooldowns.contains_key(&skill::RIDING_ID));

    // Wherever it got off, the hero is on it at once and stays where it is.
    for (away, mods) in [(2, plain), (10, ModifiersState::SHIFT)] {
        let cell = start + IVec2::new(away, 0);
        game.hero.blink(&game.world, cell.as_vec2(), 200.0);
        press(&mut game, mods, 250.0);
        assert!(game.hero.mounted && game.hero.mounting());
        assert_eq!(game.hero.cell, cell);
        press(&mut game, plain, 300.0);
        assert!(!game.hero.mounted);
    }

    // Locked, the key does nothing, then or once the lock ends.
    game.cooldowns.insert(skill::RIDING_ID, 1000.0);
    press(&mut game, plain, 900.0);
    assert!(!game.hero.mounted);
    game.update(1100.0);
    assert!(!game.hero.mounted);
    press(&mut game, plain, 1200.0);
    assert!(game.hero.mounted);

    // It costs 100 mana to call, and nothing to send off.
    press(&mut game, plain, 1300.0);
    for (mana, left, comes) in [(99, 99, false), (100, 0, true)] {
        game.hero.mp = mana;
        press(&mut game, plain, 1400.0);
        assert_eq!((game.hero.mounted, game.hero.mp), (comes, left));
    }
    press(&mut game, plain, 1500.0);
    assert!(!game.hero.mounted);
}

#[test]
fn late_word_of_the_steed_never_undoes_the_key() {
    let Some(mut game) = alone() else { return };
    wear(&mut game, Gear::Steed, 300172);
    let on = rules::status::Status {
        mounted: true,
        ..rules::status::Status::default()
    };
    game.apply_status(&on, 0.0);
    assert!(game.hero.mounted);
    game.ride(100.0);
    assert!(!game.hero.mounted);
    // Sent before the server heard of it.
    game.apply_status(&on, 150.0);
    assert!(!game.hero.mounted);
    game.apply_status(&rules::status::Status::default(), 200.0);
    game.update(100.0 + RIDE_LAG_MS);
    assert!(!game.hero.mounted);
    // The server won't have it: the hero is put back.
    game.apply_status(&on, 1000.0);
    game.ride(1100.0);
    game.apply_status(&on, 1200.0);
    game.update(1100.0 + RIDE_LAG_MS);
    assert!(game.hero.mounted);
}

#[test]
fn ctrl_g_rides_while_holding_jump_and_resumes_full_jumps() {
    let Some(mut game) = alone() else { return };
    wear(&mut game, Gear::Steed, 300172);
    game.hero.mp = 1000;
    game.hero.vigor = 1000;
    let start = IVec2::new(300, 290);
    game.hero.blink(&game.world, start.as_vec2(), 0.0);
    let dir = rules::geo::screen(Vec2::new(16.0, 0.0));
    let mods = ModifiersState::CONTROL;

    // Hold Ctrl+Left jump, then press G with Ctrl still held to mount mid-air.
    game.mouse_press(MouseButton::Left, mods, Some(game.hero.pos + dir), 0.0);
    game.update(0.0);
    assert!(game.hero.airborne());
    let end = game.hero.jump_dest().map(rules::geo::cell);
    assert_eq!(end, Some(start + IVec2::new(16, 0)));

    game.press_binding(Binding::new(Button::Key(KeyCode::KeyG), mods), None, 200.0);
    game.release_button(Button::Key(KeyCode::KeyG));
    assert!(game.hero.mounted, "Ctrl+G must mount while holding jump");
    assert_eq!(game.held, Some(Button::Mouse(MouseButton::Left)));

    // Brief Ctrl release while holding Left must not trap the hero in a walk once Ctrl returns.
    game.steer(ModifiersState::empty(), Some(game.hero.pos + dir), 200.0);
    assert!(game.hero.has_walk_order());
    game.steer(mods, Some(game.hero.pos + dir), 200.0);
    assert!(!game.hero.has_walk_order());

    // Continue holding Ctrl+Left past landing: next jump still launches right at touchdown.
    let second = (1..=160).find_map(|k| {
        let now = 200.0 + f64::from(k) * 16.0;
        game.steer(mods, Some(game.hero.pos + dir), now);
        game.update(now);
        let dest = game.hero.jump_dest()?;
        (game.hero.cell != start).then_some((game.hero.cell, dest))
    });
    let (from, to) = second.expect("should immediately chain next jump");
    assert_eq!(from, start + IVec2::new(16, 0));
    assert!(to.distance(from.as_vec2()) >= 12.0);
}

#[test]
fn floor_click_marks_walk_and_jump_landings() {
    let Some(mut game) = alone() else { return };
    let start = game.hero.cell;
    let walk_to = game.world.cell_to_world(start + IVec2::new(3, 0));
    let plain = ModifiersState::empty();
    game.mouse_press(MouseButton::Left, plain, Some(walk_to), 0.0);
    assert_eq!(game.click_marks.len(), 1);
    assert_eq!(game.click_marks[0].jump, None);
    assert_eq!(game.click_marks[0].pos, walk_to);

    // Holding still briefly does not activate the drag ring (no pop-in on slow clicks).
    game.steer(plain, Some(walk_to + Vec2::X * 4.0), 150.0);
    game.update(150.0);
    assert_eq!(game.click_marks.len(), 1);
    assert!(!game.drag_active);

    // Dragging past the threshold activates the single live brass ring without emitting a trail.
    let dragged = walk_to + Vec2::X * 80.0;
    game.steer(plain, Some(dragged), 160.0);
    game.update(160.0);
    assert_eq!(game.click_marks.len(), 1);
    assert!(game.drag_active);
    let mark = game.drag_mark.map(|(at, _, jump)| (at, jump));
    assert_eq!(mark, Some((dragged, false)));
    game.mouse_release(MouseButton::Left, Some(dragged), 170.0);
    game.steer(plain, Some(dragged), 200.0);
    game.update(CLICK_WALK_MS + 200.0);
    assert!(game.click_marks.is_empty());
    assert!(game.drag_mark.is_none());

    // Rapid clicks keep all active rings visible until each fades out.
    let p2 = walk_to + Vec2::new(60.0, 20.0);
    let p3 = walk_to + Vec2::new(110.0, -10.0);
    game.mouse_press(MouseButton::Left, plain, Some(p2), 170.0);
    game.mouse_release(MouseButton::Left, Some(p2), 180.0);
    game.mouse_press(MouseButton::Left, plain, Some(p3), 240.0);
    game.mouse_release(MouseButton::Left, Some(p3), 250.0);
    game.update(260.0);
    assert_eq!(game.click_marks.len(), 2);
    game.update(CLICK_WALK_MS + 300.0);
    assert!(game.click_marks.is_empty());
    assert!(game.drag_mark.is_none());

    // Ctrl+Click places a jump landing mark on the resolved landing cell and fades it after touchdown.
    let here = game.hero.cell;
    let far = game.world.cell_to_world(here + IVec2::new(16, 0));
    let t0 = CLICK_WALK_MS + 310.0;
    game.mouse_press(MouseButton::Left, ModifiersState::CONTROL, Some(far), t0);
    game.update(t0);
    let dest = game.hero.jump_dest().expect("hero should be jumping");
    assert_eq!(game.click_marks.len(), 1);
    assert_eq!(game.click_marks[0].jump, Some(dest));
    assert_eq!(game.click_marks[0].pos, game.world.point_at(dest));
    assert_eq!(game.click_marks[0].landed_at, None);

    let mut steps = (1..=200).map(|k| t0 + f64::from(k) * 16.0);
    let landed = steps.find(|&now| {
        game.update(now);
        let landed = game.hero.jump_dest().is_none();
        assert!(landed || game.click_marks[0].landed_at.is_none());
        landed
    });
    let landed_at = landed.expect("hero should land");
    assert!(game.click_marks[0].landed_at.is_some());
    game.update(landed_at + CLICK_LAND_MS + 1.0);
    assert!(game.click_marks.is_empty());
}

#[test]
fn dismounting_in_mid_air_waits_for_touchdown_and_toggles_cleanly() {
    let Some(mut game) = alone() else { return };
    wear(&mut game, Gear::Steed, 300000);
    game.hero.mp = 1000;
    game.hero.vigor = 1000;
    game.hit(Hit::Ride, Vec2::ZERO, 0.0);
    assert!(game.hero.mounted);

    let origin = game.hero.cell;
    let landing = origin + IVec2::new(7, 0);
    assert_eq!(
        game.world
            .jump_target(false, origin.as_vec2(), landing.as_vec2()),
        Some(landing.as_vec2())
    );
    game.hero.jump_to(landing.as_vec2());
    game.update(0.0);
    assert!(game.hero.airborne());

    // First G mid-air queues dismount; hero stays mounted until touchdown.
    assert!(!game.shortcut(KeyCode::KeyG, None, 100.0));
    assert!(game.hero.mounted && game.hero.wait_dismount);
    game.update(200.0);
    assert!(game.hero.airborne() && game.hero.mounted);

    // Second G mid-air cancels the queued dismount.
    assert!(!game.shortcut(KeyCode::KeyG, None, 210.0));
    assert!(game.hero.mounted && !game.hero.wait_dismount);
    game.update(2000.0);
    assert!(!game.hero.airborne() && game.hero.cell == landing);
    assert!(game.hero.mounted, "toggled G must keep the hero mounted");

    // Jump again and queue dismount once: dismounts right at touchdown.
    let next = landing + IVec2::new(7, 0);
    game.hero.jump_to(next.as_vec2());
    game.update(2000.0);
    assert!(game.hero.airborne());
    assert!(!game.shortcut(KeyCode::KeyG, None, 2100.0));
    assert!(game.hero.mounted && game.hero.wait_dismount);
    game.update(4000.0);
    assert!(!game.hero.airborne() && game.hero.cell == next);
    assert!(!game.hero.mounted && !game.hero.wait_dismount);
}

#[test]
fn a_mounted_hero_sits_only() {
    let Some(mut game) = test_game() else { return };
    game.hero.mounted = true;
    assert!(!game.gesture(270, 0.0));
    assert!(game.gesture(hero::SIT, 0.0));
    assert_eq!(game.hero.posture(), hero::SIT);
}

#[test]
fn sit_persists_until_the_attack_shortcut_picks_a_live_target_within_nine_paces() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[(1, 0), (10, 0), (9, 0), (8, 0)]);
    game.monsters[0].hp = 0;
    game.monsters[2].hp = 0;
    game.monsters[3].hp = 0;

    game.ui.focus_chat();
    assert!(!game.shortcut(KeyCode::Space, None, 0.0));
    game.ui.chat_key(KeyCode::Escape, &game.hero.name, 0.0);
    assert!(game.shortcut(KeyCode::Space, None, 0.0));
    game.update(2000.0);
    assert_eq!(motion(&mut game, 2000.0).0, hero::SIT);
    assert!(!game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert!(game.target.is_none());

    game.monsters[2].hp = 1;
    assert!(game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert_eq!(game.target, Some(2));
    assert_ne!(motion(&mut game, 2000.0).0, hero::SIT);
    game.monsters[3].hp = 1;
    assert!(game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert_eq!(game.target, Some(3));
}

#[test]
fn airborne_attack_selects_from_the_landing_cell_with_current_monster_positions() {
    let Some(mut game) = test_game() else { return };
    let origin = game.hero.cell;
    let landing = origin + IVec2::new(7, 0);
    assert_eq!(
        game.world
            .jump_target(false, origin.as_vec2(), landing.as_vec2()),
        Some(landing.as_vec2())
    );
    game.hero.jump_to(landing.as_vec2());
    game.update(0.0);
    assert!(game.hero.airborne());
    assert_eq!(game.hero.cell, origin);

    place(&mut game, &[(0, 1), (7, 0), (7, 1), (7, 2)]);
    for monster in &mut game.monsters {
        monster.hp = 100;
        monster.hurt(1.0, 1, None, &game.world, &game.vfs, &game.db);
    }
    assert!(game.shortcut(KeyCode::KeyA, None, 1.0));
    assert!(game.target.is_none());
    game.monsters[1].cell = origin;
    game.monsters[1].pos = game.world.cell_to_world(origin);
    game.monsters[2].hp = 0;

    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
    assert_eq!(game.target, Some(3));
}

#[test]
fn airborne_space_sits_at_touchdown_and_replaces_the_queued_attack() {
    let Some(mut game) = test_game() else { return };
    let landing = game.hero.cell + IVec2::new(7, 0);
    game.hero.jump_to(landing.as_vec2());
    game.update(0.0);
    assert!(game.hero.airborne());
    assert!(game.shortcut(KeyCode::KeyA, None, 1.0));
    assert!(game.shortcut(KeyCode::Space, None, 2.0));
    game.update(10.0);
    assert!(game.hero.airborne());
    assert_ne!(motion(&mut game, 10.0).0, hero::SIT);

    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
    assert!(game.target.is_none());
    let pose = game.hero.pose(2000.0, &mut game.model, &game.db);
    assert_eq!((pose.action, pose.frame), (hero::SIT, 0.0));
}

#[test]
fn melee_strike_misses_a_monster_that_moves_out_of_reach() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[(0, 1)]);
    assert!(game.shortcut(KeyCode::KeyA, None, 0.0));
    game.update(0.0);
    let impact = game.strikes[0].at;

    assert!(game.lands(&game.strikes[0]));
    let monster = &mut game.monsters[0];
    monster.cell += IVec2::Y * 5;
    monster.pos = game.world.cell_to_world(monster.cell);
    assert!(!game.lands(&game.strikes[0]));
    game.update(impact);
    assert!(game.strikes.is_empty());
}

#[test]
fn last_arrow_hits_after_flight_and_the_bow_stops_when_empty() {
    let Some(mut game) = test_game() else { return };
    game.hero.profession = game.ui.profession("InternArcher").unwrap();
    let bow = 500209;
    let ammo = stack(1050000, 1);
    wear(&mut game, Gear::Right, bow);
    game.ui.inv.bag = [None; ui::BAG];
    game.ui.inv.bag[0] = Some(ammo);
    game.model = Model::load(&game.vfs, &game.db, &rules::hero::look(&game.ui.inv, 3, 0)).unwrap();

    let origin = game.hero.cell;
    let target = 0;
    assert_eq!(game.attack_range(Some(bow), Some(ammo), 0), 23);
    place(&mut game, &[(24, 0)]);
    assert!(!game.shortcut(KeyCode::KeyA, None, 0.0));
    assert_eq!(game.ui.inv.bag[0], Some(ammo));
    assert!(game.ui.inv.arrows().is_none());

    place(&mut game, &[(23, 0)]);
    assert!(game.shortcut(KeyCode::KeyA, None, 0.0));
    assert_eq!(game.target, Some(target));
    game.update(0.0);
    let arrow = game.arrows.first().unwrap();
    assert_eq!(arrow.release, skill::DRAW_MS);
    assert_eq!(arrow.art.trail.as_deref(), Some("arrow500209"));
    let pose = game.hero.pose(arrow.release, &mut game.model, &game.db);
    let to = arrow_destination(game.monsters[target].pos, game.monsters[target].lift);
    let grip = game.model.weapon_grip(&pose, true);
    assert_eq!(Some(arrow.flight(to, arrow.release).0), grip);
    assert_eq!(game.hero.cell, origin);
    assert!(game.ui.inv.bag[0].is_none() && game.ui.inv.arrows().is_none());

    game.update(skill::DRAW_MS);
    assert!(game.arrows.first().unwrap().launched);

    game.update(2000.0);
    assert!(game.arrows.is_empty());
    game.update(2010.0);
    assert!(game.target.is_none() && game.strikes.is_empty() && game.arrows.is_empty());
    assert_eq!(game.hero.cell, origin);
}

#[test]
fn a_skill_key_casts_its_slot_on_the_monster_under_the_mouse() {
    let Some(mut game) = skilled(2) else { return };
    let id = game.ui.quick[0].unwrap();
    assert_eq!(game.ui.magics[&id].sort, skill::ATTACK);
    let i = game.monsters.iter().position(|m| m.alive()).unwrap();
    let body = game.monsters[i].pos
        - Vec2::new(0.0, game.monsters[i].lift + game.monsters[i].height() / 2.0);
    shape(&mut game, i, body);

    assert!(!game.shortcut(KeyCode::KeyQ, None, 0.0));
    assert!(!game.shortcut(KeyCode::KeyQ, Some(body + Vec2::splat(500.0)), 0.0));
    assert!(game.spell.is_none());
    assert!(game.shortcut(KeyCode::KeyQ, Some(body), 0.0));
    assert!(game.spell == Some((id, Aim::Role(Target::Monster(i)))));
}

#[cfg(test)]
fn learn(game: &mut Game, class: &str) {
    game.hero.profession = game.ui.profession(class).unwrap();
    let skills = skill::class_skills(game.hero.profession.0)
        .into_iter()
        .map(|id| skill::Skill { id, level: 0 })
        .collect();
    teach(&mut game.hero, &mut game.ui, skills);
}

#[cfg(test)]
fn archer(game: &mut Game, arrows: u32) {
    learn(game, "InternArcher");
    wear(game, Gear::Right, 500209);
    game.ui.inv.worn[Gear::Left as usize] = Some(stack(1050000, arrows));
    game.model = Model::load(&game.vfs, &game.db, &rules::hero::look(&game.ui.inv, 3, 0)).unwrap();
}

#[cfg(test)]
fn place(game: &mut Game, offsets: &[(i32, i32)]) {
    game.monsters.truncate(offsets.len());
    for (m, &off) in game.monsters.iter_mut().zip(offsets) {
        m.cell = game.hero.cell + IVec2::from(off);
        m.pos = game.world.cell_to_world(m.cell);
    }
}

/// Gives a monster the shape the mouse finds it by, as drawing it does.
#[cfg(test)]
fn shape(game: &mut Game, monster: usize, at: Vec2) {
    game.monsters[monster].set_hull(vec![[
        at - Vec2::splat(20.0),
        at + Vec2::new(20.0, -20.0),
        at + Vec2::new(0.0, 20.0),
    ]]);
}

#[cfg(test)]
fn wear(game: &mut Game, at: Gear, id: u32) {
    game.ui.inv.worn[at as usize] = Some(stack(id, 1));
}

/// Moves the weapon a class's hero carries second into its hands.
#[cfg(test)]
fn draw_second(game: &mut Game) {
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.ui.inv.worn[Gear::Right as usize] = game.ui.inv.bag[0].take();
    game.refresh_model();
}

/// Those a spell has struck, once its blow has landed.
#[cfg(test)]
fn landed(game: &Game, id: u32) -> Vec<usize> {
    let done = game.casts.iter().all(|c| c.id != id || c.wounded);
    if done { struck(game, id) } else { Vec::new() }
}

/// The monsters a spell's casts have struck so far, each once.
#[cfg(test)]
fn struck(game: &Game, id: u32) -> Vec<usize> {
    let mut struck: Vec<usize> = (game.casts.iter().filter(|c| c.id == id))
        .flat_map(|c| &c.struck)
        .filter_map(|(target, _)| match target {
            Some(Target::Monster(i)) => Some(*i),
            _ => None,
        })
        .collect();
    struck.sort();
    struck.dedup();
    struck
}

/// Updates every `step` ms from `from` to `to`, both too.
#[cfg(test)]
fn run_on(game: &mut Game, from: f64, to: f64, step: f64) {
    for k in 0..=((to - from) / step) as u32 {
        game.update(from + f64::from(k) * step);
    }
}

/// Where the mouse points at a cell so far from the hero.
#[cfg(test)]
fn off(game: &Game, x: i32, y: i32) -> Vec2 {
    game.world.cell_to_world(game.hero.cell + IVec2::new(x, y))
}

/// The ground so many cells from the hero, for a spell to be aimed at.
#[cfg(test)]
fn ground(game: &Game, x: i32, y: i32) -> Aim {
    Aim::Ground((game.hero.cell + IVec2::new(x, y)).as_vec2())
}

#[test]
fn rapid_fire_looses_two_arrows_a_gap_apart() {
    let Some(mut game) = test_game() else { return };
    archer(&mut game, 5);
    place(&mut game, &[(5, 0)]);
    game.spell = Some((8000, Aim::Role(Target::Monster(0))));
    game.update(0.0);
    let releases: Vec<f64> = game.casts[0].arrows.iter().map(|a| a.release).collect();
    let first = skill::DRAW_MS;
    assert_eq!(releases, [first, first + skill::VOLLEY_GAP_MS]);
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 5);
    game.update(first + 50.0);
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 4);
    // The second arrow leaves from where the archer has stepped to.
    game.hero.cell += IVec2::new(0, 2);
    game.hero.pos = game.world.cell_to_world(game.hero.cell);
    game.update(1000.0);
    assert_eq!(game.casts[0].arrows.last().unwrap().from, game.hero.pos);
    run_on(&mut game, 1100.0, 3900.0, 100.0);
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 3);
    assert!(game.casts.iter().all(|c| c.arrows.is_empty()));
    assert_eq!(game.casts[0].struck.len(), 2);
}

#[test]
fn scatter_shoots_the_nearest_in_its_fan_it_has_arrows_for() {
    for (arrows, shot, left) in [(20, vec![1, 0], Some(18)), (1, vec![1], None)] {
        let Some(mut game) = test_game() else { return };
        archer(&mut game, arrows);
        // The third is behind, and the last too far.
        place(&mut game, &[(6, 0), (4, 3), (-5, 0), (20, 0)]);
        game.spell = Some((8001, ground(&game, 8, 0)));
        game.update(0.0);
        let shots: Vec<_> = game.casts[0]
            .arrows
            .iter()
            .map(|a| a.aim.target().unwrap())
            .collect();
        let foes: Vec<_> = shot.into_iter().map(Target::Monster).collect();
        assert_eq!(shots, foes);
        assert_eq!(game.ui.inv.arrows().map(|a| a.amount), left);
    }
}

/// It hung the game: a hero shot at may leave sight before the arrow lands.
#[test]
fn an_arrow_whose_target_is_gone_goes_too() {
    let Some(mut game) = test_game() else { return };
    archer(&mut game, 5);
    place(&mut game, &[(6, 0)]);
    game.spell = Some((8001, ground(&game, 6, 0)));
    game.update(0.0);
    assert_eq!(game.casts[0].arrows.len(), 1);
    game.monsters.clear();
    game.spells_land(10.0);
    assert!(game.casts[0].arrows.is_empty());
}

#[test]
fn toxic_fog_poisons_around_its_cell_until_it_wears_off() {
    let Some(mut game) = test_game() else { return };
    learn(&mut game, "InternNinja");
    wear(&mut game, Gear::Right, 410309);
    place(&mut game, &[(6, 0), (6, 4), (6, 5), (-6, 0)]);
    let at = off(&game, 6, 0);
    // Twofold Blades wants a katana; the fog nothing.
    shape(&mut game, 0, at);
    assert!(!game.aim_spell(6000, at, 0.0));
    wear(&mut game, Gear::Right, 601309);
    assert!(!game.aim_spell(6000, at, 0.0));
    wear(&mut game, Gear::Left, 601309);
    assert!(game.aim_spell(6000, at, 0.0));
    assert!(game.aim_spell(6001, at, 0.0));
    // A seed whose roll lands the fog.
    game.rng = Rng(1);
    game.update(0.0);
    game.update(5000.0);
    assert!(game.monsters[2].poison.is_none() && game.monsters[3].poison.is_none());
    let i = (0..2)
        .find(|&i| game.monsters[i].poison.is_some())
        .expect("the fog lands with this seed");
    run_on(&mut game, 8000.0, 92_000.0, 3000.0);
    assert!(game.monsters[i].poison.is_none());
}

#[test]
fn archer_throws_the_knife_before_transforming() {
    let Some(mut game) = skilled(2) else { return };
    draw_second(&mut game);
    place(&mut game, &[(6, 0)]);
    let from = game.hero.cell;
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    let arrow = game.arrows.first().unwrap();
    assert!(arrow.knife);
    assert!(arrow.origin.is_finite());
    let first = arrow.release;
    assert_eq!(game.model.armor(), rules::hero::SHADOW_ARMOR);

    game.update(first);
    assert!(game.arrows[0].launched);
    game.update(1000.0);
    assert!(game.arrows.iter().all(|a| a.release > first), "it landed");
    assert_eq!(game.hero.cell, from);
}

#[test]
fn a_knife_in_hand_puts_on_the_suit_and_its_skills() {
    let Some(mut game) = skilled(2) else { return };
    draw_second(&mut game);
    place(&mut game, &[(6, 0), (6, 2), (-6, 0)]);
    let at = off(&game, 6, 0);
    shape(&mut game, 0, at);

    game.update(0.0);
    game.update(1000.0);
    assert_eq!(game.model.armor(), rules::hero::SHADOW_ARMOR);
    assert!(!game.aim_spell(8001, at, 1000.0));

    // A plain blow throws the knife from 6 cells, as far as it reaches.
    game.target = Some(0);
    game.update(2000.0);
    let knife = game.arrows.first().unwrap();
    assert!(knife.knife);
    game.target = None;
    run_on(&mut game, 2100.0, 4900.0, 100.0);
    assert!(game.arrows.is_empty());

    // Dagger Storm lands four times, a second apart, on those around its cell.
    game.spell = Some((11600, ground(&game, 6, 1)));
    run_on(&mut game, 10_000.0, 15_000.0, 100.0);
    assert_eq!(game.casts.last().unwrap().struck.len(), 8);
    assert_eq!(landed(&game, 11600), [0, 1]);

    // The knife out of hand ends the form.
    game.ui.inv.worn[Gear::Right as usize] = None;
    game.update(20_000.0);
    assert_ne!(game.model.armor(), rules::hero::SHADOW_ARMOR);
    assert_eq!(game.model.armor(), game.hero_look().armor);
}

#[test]
fn mortal_wound_releases_from_the_moving_hero_during_a_jump() {
    let Some(mut game) = skilled(2) else { return };
    draw_second(&mut game);
    place(&mut game, &[(-6, 0)]);
    let landing = game.hero.cell + IVec2::new(7, 0);
    game.hero.jump_to(landing.as_vec2());
    game.update(0.0);
    game.spell = Some((skill::MORTAL_WOUND, Aim::Role(Target::Monster(0))));
    game.update(200.0);
    assert!(game.hero.airborne() && game.hero.lift() > 0.0);
    let first = &game.casts.last().unwrap().arrows[0];
    assert!(first.launched && first.release == 200.0);
    assert_eq!(first.from, game.hero.pos);
    assert!(first.origin.y < first.from.y - game.hero.lift());

    game.update(350.0);
    let mut casts = game.casts.iter();
    let cast = casts.find(|c| c.id == skill::MORTAL_WOUND).unwrap();
    let second = cast.arrows.last().unwrap();
    assert!(second.launched && second.release == 350.0);
    assert_eq!(second.from, game.hero.pos);
    assert!(second.origin.y < second.from.y - game.hero.lift());
    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
}

#[test]
fn twofold_blades_is_cast_in_its_super_form_with_epic_weapons() {
    let Some(mut game) = maxed(3) else { return };
    let start = 1000.0;
    assert!(game.aim_spell(skill::FATAL_STRIKE, game.hero.pos, start));
    game.update(start);
    game.update(start + 1900.0);
    place(&mut game, &[(4, 0)]);
    let now = start + 2000.0;
    game.spell = Some((skill::TWOFOLD, Aim::Role(Target::Monster(0))));
    game.update(now);
    assert!(game.casts.iter().any(|c| c.id == skill::SUPER_TWOFOLD));
    assert!(game.cooldowns[&skill::TWOFOLD] > now);
    assert!(!game.cooldowns.contains_key(&skill::SUPER_TWOFOLD));
    // Beyond three paces only its first cut strikes.
    assert_eq!(game.casts.last().unwrap().pulses, 1);
    assert_eq!(
        skill::twofold_blows(skill::SUPER_TWOFOLD, Vec2::X * 3.0).0,
        2
    );
}

#[test]
fn thunder_and_twofold_use_their_own_hit_timing_and_facing() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[(2, 0)]);
    let toward_target = role::facing(game.monsters[0].pos - game.hero.pos);
    game.spell = Some((1000, Aim::Role(Target::Monster(0))));
    game.cast_spell(0.0);
    assert_eq!(game.hero.facing(), toward_target);
    game.spells_land(315.0);
    assert!(landed(&game, 1000).is_empty());
    game.spells_land(316.0);
    assert_eq!(landed(&game, 1000), [0]);

    game.become_class(3, gm::Preset::Skilled);
    game.spell = Some((skill::TWOFOLD, Aim::Role(Target::Monster(0))));
    let start = 2000.0;
    let beat = skill::TWOFOLD_BEAT_MS;
    game.update(start);
    assert_eq!(game.hero.facing(), toward_target);
    for (at, left) in [(beat - 1.0, 2), (beat, 1), (2.0 * beat - 1.0, 1)] {
        game.update(start + at);
        let cast = game.casts.last().unwrap();
        assert_eq!((cast.pulses, cast.wounded), (left, false), "at {at}");
    }
    game.update(start + 2.0 * beat);
    assert_eq!(landed(&game, skill::TWOFOLD), [0]);
    assert_eq!(game.casts.last().unwrap().struck.len(), 1);
}

#[test]
fn shadow_suit_stays_the_same_and_wave_follows_aim_from_the_caster() {
    let Some(mut game) = skilled(2) else { return };
    draw_second(&mut game);
    let armour = game.model.armor();
    let cell = game.hero.cell;
    for level in [1, 130] {
        game.hero.level = level;
        game.update(1000.0);
        assert_eq!(game.model.armor(), 899_050);
    }
    place(&mut game, &[(4, 0), (14, 0), (-6, 0), (8, 10), (3, 9)]);
    let cursor = game.world.cell_to_world(cell + IVec2::new(20, 0));
    assert!(game.aim_spell(11650, cursor, 2000.0));
    game.update(2000.0);
    assert_eq!(game.hero.cell, cell);
    assert_eq!(game.casts.last().unwrap().from, game.hero.pos);
    assert!(struck(&game, 11650).is_empty());
    game.update(2250.0);
    let first = (Some(Target::Monster(0)), 2250.0);
    assert_eq!(game.casts.last().unwrap().struck, [first]);
    game.update(2600.0);
    assert_eq!(struck(&game, 11650), [0, 1, 3]);

    assert!(game.aim_spell(11610, game.hero.pos, 3300.0));
    game.update(3300.0);
    assert!(game.hero.flurry_until > 3300.0);
    assert!(!struck(&game, 11610).contains(&2));
    game.update(3650.0);
    assert!(struck(&game, 11610).contains(&2));

    assert_eq!(game.model.armor(), armour);
}

#[test]
fn kinetic_spark_carries_a_knife_on_to_four_near_monsters() {
    let Some(mut game) = skilled(2) else { return };
    place(&mut game, &[0, 1, 2, 3, 4, 5].map(|k| (6, k - 2)));
    game.monsters[5].cell += IVec2::new(9, 0);
    for _ in 0..100 {
        game.spark(Target::Monster(0), 0.0);
        if !game.casts.is_empty() {
            break;
        }
    }
    let id = game.casts[0].id;
    assert_eq!(game.casts.len(), 4);
    let mut aims = game.casts.iter().map(|c| c.aim);
    assert!(aims.all(|aim| !matches!(aim, Aim::Role(Target::Monster(0 | 5)))));
    let mut hops = game.casts.windows(2);
    assert!(hops.all(|pair| pair[1].start == pair[0].land));
    run_on(&mut game, 100.0, 3000.0, 100.0);
    assert_eq!(landed(&game, id), [1, 2, 3, 4]);
}

#[test]
fn ninja_bloody_scythe_and_mortal_drag_require_scythe_and_drag_target_behind() {
    let Some(mut game) = skilled(3) else { return };
    place(&mut game, &[(4, 0), (3, 0), (9, 0)]);
    let at0 = game.monsters[0].pos;
    shape(&mut game, 0, at0);

    // Katanas equipped: Scythe skills must be rejected.
    assert!(!game.aim_spell(11170, at0, 0.0));
    assert!(!game.aim_spell(11180, at0, 0.0));

    // Equip the Ninja Scythe (511) from bag[0].
    draw_second(&mut game);
    assert_eq!(game.ui.inv.worn(Gear::Right).unwrap() / 1000, 511);
    game.refresh_model();

    // Bloody Scythe comes from behind, and cuts those ahead only as its blade gets there.
    let origin = game.hero.cell;
    let ahead = Aim::Ground((origin + IVec2::new(5, 0)).as_vec2());
    game.spell = Some((11170, ahead));
    game.update(0.0);
    game.update(66.0);
    assert!(landed(&game, 11170).is_empty());
    game.update(300.0);
    assert_eq!(landed(&game, 11170), [0, 1]);

    // Mortal Drag hooks the first it touches, and swings it behind the hero.
    game.spell = Some((11180, ahead));
    game.update(2000.0);
    let swung = 2000.0 + skill::DRAG_PULL_MS;
    run_on(&mut game, 2000.0, swung + 100.0, 16.0);
    assert_eq!(landed(&game, 11180), [1]);
    assert!(game.monsters[1].lift > 0.0, "target should arc during drag");
    run_on(&mut game, swung + 100.0, swung + skill::DRAG_SWING_MS, 16.0);
    let landed = game.monsters[1].cell;
    assert!(landed.x < origin.x, "{landed} is not behind {origin}");
    // Still on 6 s cooldown right after cast.
    game.spell = Some((11180, ahead));
    game.update(4000.0);
    assert!(game.casts.iter().all(|c| c.id != 11180 || c.start < 3000.0));
}

#[test]
fn ninja_bloody_scythe_casts_while_moving_and_charging() {
    let Some(mut game) = skilled(3) else { return };
    draw_second(&mut game);
    assert_eq!(game.ui.inv.worn(Gear::Right).unwrap() / 1000, 511);
    // Equip a Riding Crop (203009) so mounted combat stays mounted.
    wear(&mut game, Gear::Crop, 203009);
    game.hero.mounted = true;
    game.hero.run = true;
    game.hero.vigor = 1000;
    game.hero.max_vigor = 1000;
    game.refresh_model();

    let start = game.hero.cell;
    let to = game.world.cell_to_world(start + IVec2::new(10, 0));
    game.hero.charge_to_point(to);
    game.update(0.0);
    game.update(50.0);
    assert!(game.hero.mounted && game.hero.is_moving() && game.hero.charging());

    let pos_before = game.hero.pos;
    let aim_east = pos_before + Vec2::new(200.0, 0.0);
    assert!(game.aim_spell(skill::BLOODY_SCYTHE, aim_east, 50.0));
    game.update(100.0);
    assert_eq!(game.casts.len(), 1);
    assert!(game.hero.mounted && game.hero.is_moving() && game.hero.charging());
    // The charge goes down and right; the cast faces the mouse, a little up from where it has
    // got to by then.
    let off = |a: f32, b: f32| ((a - b + 180.0).rem_euclid(360.0) - 180.0).abs();
    let east_facing = game.casts[0].facing;
    let (east, ahead) = (role::facing(Vec2::X), role::facing(to - pos_before));
    let to_mouse = off(east_facing, east) < off(east_facing, ahead);
    assert!(to_mouse, "it faces {east_facing}");
    game.update(150.0);
    assert!(game.hero.pos.distance(pos_before) > 1.0, "it goes on");

    // Once it is ready again, aim West with the mouse without moving West first.
    run_on(&mut game, 150.0, 4200.0, 50.0);
    let aim_west = game.hero.pos + Vec2::new(-200.0, 0.0);
    assert!(game.aim_spell(skill::BLOODY_SCYTHE, aim_west, 4200.0));
    game.update(4250.0);
    let turned = off(east_facing, game.casts.last().unwrap().facing);
    assert!(turned > 90.0, "turned {turned}");
}

#[test]
fn a_monks_palm_strikes_ahead_and_its_kick_all_round() {
    let Some(mut game) = skilled(4) else { return };
    place(&mut game, &[(2, 0), (-2, 0), (6, 0)]);
    let aim = game.hero.cell + IVec2::new(4, 0);
    game.spell = Some((10381, Aim::Ground(aim.as_vec2())));
    game.update(0.0);
    game.update(249.0);
    assert!(landed(&game, 10381).is_empty());
    game.update(250.0);
    assert_eq!(landed(&game, 10381), [0]);

    game.spell = Some((skill::WHIRLWIND_KICK_ID, Aim::Hero));
    game.update(1500.0);
    game.update(1800.0);
    assert_eq!(landed(&game, skill::WHIRLWIND_KICK_ID), [0, 1]);
    game.update(1950.0);
    assert!(game.monsters[0].lift > 0.0, "it kicks them off the ground");
    // Not again before its cooldown.
    game.spell = Some((skill::WHIRLWIND_KICK_ID, Aim::Hero));
    game.update(2500.0);
    let mut casts = game.casts.iter();
    assert!(casts.all(|c| c.id != skill::WHIRLWIND_KICK_ID || c.start < 2000.0));
}

#[test]
fn blade_tempest_readies_eagle_eye() {
    let Some(mut game) = skilled(5) else { return };
    let origin = game.hero.cell;
    place(&mut game, &[(3, 0), (6, 0), (15, 0)]);
    game.cooldowns.insert(skill::EAGLE_EYE, 99_999.0);
    game.spell = Some((11110, Aim::Ground((origin + IVec2::new(8, 0)).as_vec2())));
    game.update(0.0);
    game.update(300.0);
    assert!(game.hero.cell.x > origin.x);
    assert_eq!(landed(&game, 11110), [0, 1]);
    assert_eq!(game.cooldowns.get(&skill::EAGLE_EYE), None);

    // A shot alone does not.
    game.spell = Some((skill::EAGLE_EYE, Aim::Role(Target::Monster(0))));
    game.update(1500.0);
    game.update(2500.0);
    assert_eq!(landed(&game, skill::EAGLE_EYE), [0]);
    assert!(game.cooldowns.contains_key(&skill::EAGLE_EYE));
}

#[test]
fn gale_bomb_throws_back_those_it_hits() {
    let Some(mut game) = skilled(5) else { return };
    place(&mut game, &[(4, 0), (14, 0)]);
    let before = [0, 1].map(|i| game.monsters[i].cell);
    game.spell = Some((11070, ground(&game, 3, 0)));
    run_on(&mut game, 0.0, 2400.0, 100.0);
    assert_eq!(landed(&game, 11070), [0]);
    assert!(game.monsters[0].cell.x > before[0].x);
    assert_eq!(game.monsters[1].cell, before[1]);
}

#[test]
fn cannon_barrage_strikes_once_around_its_spot() {
    let Some(mut game) = skilled(5) else { return };
    place(&mut game, &[(4, 0), (4, 1)]);
    let barrage = skill::CANNON_BARRAGE_ID;
    let start = 1000.0;
    let aim = off(&game, 4, 0);
    assert!(game.aim_spell(barrage, aim, start));
    run_on(&mut game, start, start + 1900.0, 100.0);
    assert_eq!(landed(&game, barrage), [0, 1]);
    assert!(!game.aim_spell(barrage, aim, start + 5000.0), "too soon");
}

#[test]
fn blackbeards_rage_leaps_on_to_everyone_near() {
    let Some(mut game) = maxed(5) else { return };
    let pistol = (data::get().all_items()).find(|i| i.id / 1000 == 612);
    wear(&mut game, Gear::Right, pistol.unwrap().id);
    place(&mut game, &[(4, 0), (5, 1), (5, -1), (6, 0), (6, 1)]);
    let start = 1000.0;
    game.spell = Some((skill::BLACKBEARDS_RAGE_ID, Aim::Role(Target::Monster(0))));
    run_on(&mut game, start, start + 2900.0, 100.0);
    assert_eq!(landed(&game, skill::BLACKBEARDS_RAGE_ID), [0, 1, 2, 3, 4]);
}

#[test]
fn failed_skill_cast_does_not_interrupt_walking() {
    let Some(mut game) = skilled(5) else { return };
    let dest = game.hero.cell + IVec2::new(10, 0);
    let aim = game.world.cell_to_world(dest);
    game.hero.walk_to(&game.world, dest);
    game.update(0.0);
    assert!(game.hero.busy(), "hero should be walking");

    // Spamming a skill on cooldown must NOT halt movement.
    game.cooldowns.insert(11110, 5000.0);
    assert!(!game.aim_spell(11110, aim, 150.0));
    game.update(200.0);
    assert!(game.hero.busy() && game.spell.is_none());
}

#[test]
fn blocked_blade_tempest_still_faces_cursor() {
    let Some(mut game) = skilled(5) else { return };
    let east = off(&game, 6, 0);
    let west = off(&game, -6, 0);
    let [facing_east, facing_west] = [(0.0, east), (500.0, west)].map(|(now, aim)| {
        let (hero, db) = (&mut game.hero, &game.db);
        hero.dash(
            now,
            aim,
            (hero.cell.as_vec2(), None),
            928,
            db,
            &mut game.model,
        );
        hero.facing()
    });
    let expected_west = role::facing(west - game.hero.pos);
    let wrong = (facing_west - expected_west).abs();
    assert!(wrong < 1e-3, "{wrong} degrees off the cursor");
    assert!((facing_west - facing_east).abs() > 1.0);
}

#[test]
fn directional_skill_effect_faces_this_cast_not_the_last() {
    let Some(mut game) = skilled(5) else { return };
    let mut now = 0.0;
    let mut facings = Vec::new();
    for step in [IVec2::new(6, 0), IVec2::new(0, -6), IVec2::new(-6, 0)] {
        let aim = game.world.cell_to_world(game.hero.cell + step);
        let expected = role::facing(aim - game.hero.pos);
        game.cooldowns.clear();
        game.next_cast = 0.0;
        assert!(game.aim_spell(11110, aim, now));
        game.update(now + 50.0);
        let facing = game.casts.last().expect("Blade Tempest cast").facing;
        assert!((facing - expected).abs() < 1.0, "{facing}, not {expected}");
        facings.push(facing);
        run_on(&mut game, now + 150.0, now + 2050.0, 100.0);
        now += 2500.0;
    }
    assert!((facings[0] - facings[1]).abs() > 1.0 && (facings[1] - facings[2]).abs() > 1.0);
}

#[test]
fn cyclone_quickens_jumps_too() {
    let Some(mut game) = skilled(0) else { return };
    let home = game.hero.cell;
    let jump = |game: &mut Game, to: IVec2, start: f64| {
        game.hero.jump_to(to.as_vec2());
        let mut now = start;
        game.update(now);
        assert!(game.hero.airborne());
        while game.hero.airborne() && now < start + 2000.0 {
            now += 16.0;
            game.update(now);
        }
        now - start
    };
    let plain = jump(&mut game, home + IVec2::new(7, 0), 2000.0);
    assert!(game.aim_spell(skill::SUPER_CYCLONE, game.hero.pos, 4500.0));
    game.update(4500.0);
    game.update(6000.0);
    let hasty = jump(&mut game, home, 6016.0);
    assert!(hasty < plain * 0.7, "{hasty} ms against {plain}");
}

/// `CPhysics::S2DR45VP(dir, pos)`: projects along the isometric aim vector (scale 16..32 per 32 px).
fn s2dr45vp_step(delta: Vec2) -> Vec2 {
    if delta == Vec2::ZERO {
        return Vec2::new(32.0, 0.0);
    }
    let ratio = (delta.x / delta.y).abs().min(2.0);
    delta.normalize() * (16.0 + 8.0 * ratio)
}

#[test]
fn losing_the_server_leads_back_to_the_first_screen() {
    let Some(mut game) = test_game_on(test_server(Vec::new(), true)) else {
        return;
    };
    for now in [1.0, 2.0] {
        std::thread::sleep(std::time::Duration::from_millis(100));
        game.update(now);
    }
    assert_eq!(game.back, Some("lost_server"));
    assert!(!game.quit);
}

#[test]
fn the_dead_lie_three_seconds_then_walk_as_ghosts_and_rise_whole_twenty_seconds_on() {
    let Some(mut game) = test_game() else { return };
    game.target = Some(0);
    game.hero.run = false;
    let walk = game.hero.cells_per_ms(0.0, &game.db, &mut game.model);
    game.hero.run = true;
    // The server says when the hero falls.
    game.die(1000.0);
    game.update(1000.0);
    assert!(game.hero.dead() && !game.hero.ghost && game.target.is_none());
    assert!(!game.aim_spell(1000, game.monsters[0].pos, 1100.0));
    assert_eq!(game.hero.revive_ms(game.world.id, 1000.0), None);
    let ghost = 1000.0 + hero::GHOST_MS;
    game.update(ghost);
    assert!(game.hero.ghost && game.model.look() == 98);
    assert!(!game.hero.running());
    game.hero.pace = 1.5;
    let speed = game.hero.cells_per_ms(ghost, &game.db, &mut game.model);
    assert!((speed / walk - 1.0).abs() < 0.001);
    let from = game.hero.cell;
    let to = game
        .world
        .jump_target(false, from.as_vec2(), (from + IVec2::X * 5).as_vec2())
        .unwrap();
    game.hero.jump_to(to);
    game.update(ghost + 16.0);
    assert_eq!(game.hero.jump_dest(), None);
    assert_eq!(game.hero.cell, from);
    assert_eq!(game.hero.revive_ms(game.world.id, ghost), Some(20_000));
    game.hero.travel_to(game.world.point_at(to), Travel::Leap);
    for i in 1..=15 {
        game.update(ghost + 16.0 + i as f64 * 16.0);
        assert_eq!(game.hero.jump_dest(), None);
    }
    assert_eq!((game.hero.cell - from).abs().max_element(), 1);
    let ready = 1000.0 + f64::from(net::revive_ms(game.world.id));
    assert_eq!(game.hero.revive_ms(game.world.id, ready - 1.0), Some(1));
    game.update(ready);
    assert_eq!(game.hero.revive_ms(game.world.id, ready), Some(0));
    game.hit(Hit::Revive, game.hero.pos, 25_000.0);
    // Where and when the dead rise is the server's to say.
    assert!(game.hero.dead());
    game.revive(25_000.0);
    let stats = game.hero.stats(game.ui.worn_items());
    assert!(!game.hero.dead() && game.hero.revive_ms(game.world.id, 25_000.0).is_none());
    assert!(game.hero.hp == stats.max_hp && game.model.look() != 98);
}

#[test]
fn a_held_attack_key_goes_on_to_the_next_foe() {
    let Some(mut game) = maxed(0) else { return };
    place(&mut game, &[(1, 0), (2, 0)]);
    let key = Button::Key(KeyCode::KeyA);
    game.press_binding(Binding::new(key, ModifiersState::empty()), None, 0.0);
    assert_eq!(game.target, Some(0));
    game.monsters[0].hp = 0;
    game.target = None;
    run_on(&mut game, 50.0, 1950.0, 50.0);
    assert_eq!(game.target, Some(1));
    game.release_button(key);
    game.target = None;
    game.update(2100.0);
    assert_eq!(game.target, None);
}

#[test]
fn a_jump_in_the_vortex_walks() {
    let Some(mut game) = maxed(3) else { return };
    place(&mut game, &[]);
    let (start, mods) = (game.hero.cell, ModifiersState::CONTROL);
    let to = game.world.cell_to_world(start + IVec2::new(8, 0));
    let off = game.world.cell_to_world(start + IVec2::new(4, 0));
    game.hero.vortex_until = 1000.0;
    game.mouse_press(MouseButton::Left, mods, Some(to), 0.0);
    assert!(!game.pending_jump_mark && game.click_marks.len() == 1);
    for k in 1..60 {
        let now = f64::from(k) * 16.0;
        game.steer(mods, Some(to), now);
        game.update(now);
        assert!(!game.hero.airborne());
    }
    assert!(game.hero.pos.distance(to) < off.distance(to));
    // Held on past its end, it jumps again.
    let jumps = (0..60).any(|k| {
        let now = 1000.0 + f64::from(k) * 16.0;
        game.steer(mods, Some(off), now);
        game.update(now);
        game.hero.airborne()
    });
    assert!(jumps);
}

#[test]
fn the_vortex_throws_each_second_as_it_walks_and_none_after_its_end() {
    let Some(mut game) = maxed(3) else { return };
    place(&mut game, &[(3, 0)]);
    assert!(game.aim_spell(skill::SHURIKEN_VORTEX, game.hero.pos, 1000.0));
    game.update(1000.0);
    let end = game.hero.vortex_until;
    assert_eq!(end, 9000.0);

    // It neither swings nor jumps meanwhile, but walks on as it throws.
    assert!(!game.attack_nearest(1000.0));
    let from = game.hero.cell;
    game.hero.jump_to((from + IVec2::new(4, 0)).as_vec2());
    game.update(1100.0);
    assert!(!game.hero.airborne() && game.hero.cell == from);
    let to = from + IVec2::new(2, 0);
    assert!(game.world.walkable(to));
    game.update(1350.0);
    game.hero.walk_to(&game.world, to);
    run_on(&mut game, 1400.0, 1450.0, 50.0);
    assert!(game.hero.is_moving());
    // It stands a moment as it throws, then goes on where it was going.
    run_on(&mut game, 1500.0, 1500.0, 50.0);
    let vortex = skill::SHURIKEN_VORTEX;
    assert!(struck(&game, vortex).is_empty(), "they are on their way");
    let stood = game.hero.pos;
    run_on(&mut game, 1550.0, 1750.0, 50.0);
    assert!(game.hero.pos == stood && game.hero.cell != to);
    run_on(&mut game, 1800.0, 2250.0, 50.0);
    assert_eq!(struck(&game, vortex), [0]);
    assert_eq!(game.hero.cell, to);

    run_on(&mut game, 3000.0, 8500.0, 500.0);
    let last = game.casts[0].pulse_at;
    game.update(end);
    assert!(!game.hero.vortex(end));
    assert_eq!(game.casts[0].pulse_at, last);
}

#[test]
fn fatal_strike_flashes_to_each_foe_once_in_five_seconds() {
    let Some(mut game) = maxed(3) else { return };
    let start = 1000.0;
    assert!(game.aim_spell(skill::FATAL_STRIKE, game.hero.pos, start));
    game.update(start);
    game.update(start + 1900.0);
    place(&mut game, &[(15, 0)]);
    let far = game.monsters[0].cell;
    assert!(game.world.walkable(far));
    game.target = Some(0);
    let foe = Target::Monster(0);
    assert!(game.fatal_strike(foe, start + 2000.0).is_some());
    game.update(start + 2000.0);
    // The server says where it lands.
    let from = game.hero.cell;
    let landing =
        rules::geo::strike_landing(from.as_vec2(), far.as_vec2(), |c| game.world.walkable(c));
    assert_eq!(landing, Some((far - IVec2::X).as_vec2()));
    game.fatal_attack(game.online.id, landing.unwrap(), 0.0, start + 2000.0);
    assert_eq!(game.hero.cell, far - IVec2::X);
    assert!(game.fatal_strike(foe, start + 6900.0).is_none());
    assert!(game.fatal_strike(foe, start + 7100.0).is_some());
    let other = Target::Monster(1);
    assert!(game.fatal_strike(other, start + 2100.0).is_some());

    // Its weapon is epic for as long.
    assert!(game.ui.inv.epic.is_some());
    game.update(start + 60_000.0);
    assert!(game.fatal_strike(foe, start + 60_000.0).is_none());
}

#[test]
fn walks_at_any_pace_keep_off_blocked_cells() {
    let Some(game) = test_game() else { return };
    let w = &game.world;
    for (a, b) in [((600, 600), (300, 278)), ((300, 278), (600, 600))] {
        let from = w.cell_to_world(IVec2::from(a));
        let route: std::collections::VecDeque<Vec2> = w
            .travel(false, from, w.cell_to_world(IVec2::from(b)), &[])
            .into();
        for k in 1..100 {
            let (mut pos, mut route, mut leg) = (from, route.clone(), (Vec2::NAN, Vec2::NAN));
            let step = k as f32 * 0.0013;
            while !route.is_empty() {
                world::advance(&mut pos, &mut leg, &mut route, step);
                let on = w.world_to_cell(pos);
                assert!(w.walkable(on), "{a:?} at {step} a frame");
            }
        }
    }
}

#[test]
fn held_walks_round_the_shrine_never_stand_in_it() {
    let Some(mut game) = test_game() else { return };
    let g = &mut game;
    // Twin City's shrine fills 306–307, 342–346; the server turned back a steed cutting its corner.
    let start = IVec2::new(305, 343);
    for k in 0..16 {
        let a = k as f32 * std::f32::consts::TAU / 16.0;
        let d = Vec2::new(a.cos(), a.sin()) * 10.0;
        let off = Vec2::new(32.0 * (d.x - d.y), 16.0 * (d.x + d.y));
        for (mounted, run, charge, follow) in [
            (false, false, false, true),
            (false, true, false, false),
            (true, true, false, true),
            (true, true, true, false),
        ] {
            g.hero.blink(&g.world, start.as_vec2(), 0.0);
            (g.hero.mounted, g.hero.run, g.hero.vigor, g.hero.max_vigor) =
                (mounted, run, 1000, 1000);
            let fixed = g.hero.pos + off;
            for t in (0..=2500).step_by(16) {
                let to = if follow { g.hero.pos + off } else { fixed };
                head_for(g, to, charge);
                stride(g, f64::from(t));
                let on = g.hero.cell;
                assert!(g.world.walkable(on), "toward {k}/16 at {t} ms on {on}");
            }
        }
    }
}

#[test]
fn trace_angle_aligns_minus_x_nose_with_flight_direction() {
    let cast = Cast {
        facing: role::facing(Vec2::X),
        ..Cast::new(skill::EAGLE_EYE, 0, Aim::Hero, (Vec2::ZERO, 0.0), 0.0)
    };
    let tilt = Mat4::from_rotation_x((-30.0f32).to_radians());
    for eighth in 0..8 {
        let delta = Vec2::from_angle(eighth as f32 * std::f32::consts::FRAC_PI_4);
        let angle = cast.trace_angle(delta);
        let q = (tilt * Mat4::from_rotation_z(angle.to_radians())).transform_point3(Vec3::NEG_X);
        let projected = Vec2::new(q.x, q.z).normalize();
        assert!(
            projected.dot(delta) > 0.999,
            "{delta} at {angle} goes {projected}"
        );
    }
    assert_eq!(cast.trace_angle(Vec2::ZERO), cast.facing + 90.0);
}

#[cfg(test)]
fn wield(game: &mut Game, id: u32) {
    game.ui.inv.worn[Gear::Right as usize] = Some(stack(id, 1));
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.model = Model::load(&game.vfs, &game.db, &rules::hero::look(&game.ui.inv, 3, 0)).unwrap();
}

#[test]
fn a_swing_lets_go_once_it_is_through_and_flows_into_the_next() {
    let Some(mut game) = test_game() else { return };
    // A spear, whose long swings the clip alone would land after the blow.
    wield(&mut game, 560009);
    place(&mut game, &[(3, 0)]);
    let origin = game.hero.pos;
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    assert_eq!(game.hero.pos, origin, "it reaches from where it stands");

    // Left alone, it swings again as soon as it may.
    game.update(skill::BLOW_MS);
    assert!(game.strikes.is_empty() && game.hero.busy());
    let free = game.next_cast;
    assert!(free > skill::BLOW_MS);
    game.update(free);
    assert!(!game.hero.busy());
    game.update(skill::SWING_MS - 10.0);
    assert!(game.strikes.is_empty());
    game.update(skill::SWING_MS);
    assert_eq!(game.strikes.len(), 1);

    // Told to walk mid-swing, it hits first and leaves once its blade is through.
    game.target = None;
    let away = game.hero.cell - IVec2::new(4, 0);
    game.hero.walk_to(&game.world, away);
    game.update(skill::SWING_MS + skill::BLOW_MS);
    assert!(game.hero.pos == origin && !game.hero.is_moving() && game.strikes.is_empty());
    game.update(skill::SWING_MS + free);
    assert!(game.hero.is_moving());
}

#[test]
fn a_swing_is_drawn_touching_as_its_blow_lands_at_any_speed() {
    let Some(mut game) = test_game() else { return };
    for weapon in [510009, 511009, 560009, 420009, 601009] {
        wield(&mut game, weapon);
        for action in 401..=403 {
            let stroke = game.model.stroke(action);
            for (gap, far) in [skill::SWING_MS, 700.0, 600.0]
                .into_iter()
                .flat_map(|gap| [1.0, 2.0, 3.5].map(|far| (gap, far)))
            {
                let (hero, db) = (&mut game.hero, &game.db);
                let (hit, _) = hero.swing(0.0, action, (0.0, far), gap, db, &mut game.model);
                assert_eq!(hit, stroke.meet(far, gap).ms);
                let frame = hero.pose(hit, &mut game.model, db).frame;
                assert!((frame - stroke.meet(far, gap).frame).abs() < 0.01);
                let frames = game.model.frames(&db.vfs, db, action) as f32;
                let end = hero.pose(gap, &mut game.model, db).frame;
                // A quick one goes over into the next before its end.
                let ends = end >= frames - 0.01 || gap < skill::SWING_MS;
                assert!(ends, "{weapon} {action} ends by the next");
            }
        }
    }
}

#[test]
fn each_class_is_held_by_a_swing_as_long_as_the_server_takes_to_land_it() {
    let Some(mut game) = test_game() else { return };
    let held =
        |g: &mut Game| (g.hero).swing(0.0, 401, (0.0, 2.0), skill::SWING_MS, &g.db, &mut g.model);
    for class in 0..gm::CLASS_COUNT {
        game.become_class(class, gm::Preset::Skilled);
        let hit = match (game.bow(), game.knife()) {
            (Some(_), _) => skill::DRAW_MS,
            (_, Some(_)) => skill::THROW_MS,
            _ => game.model.stroke(401).meet(2.0, skill::SWING_MS).ms,
        };
        assert_eq!(held(&mut game).0, hit, "class {class}");
    }
    // A throwing knife alone and one in each hand.
    for left in [None, Some(613009)] {
        wield(&mut game, 613009);
        game.ui.inv.worn[Gear::Left as usize] = left.map(|id| stack(id, 1));
        game.refresh_model();
        assert_eq!(held(&mut game).0, skill::THROW_MS, "{left:?}");
    }
}

#[test]
fn a_struck_hero_strikes_back_at_once() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[(1, 0)]);
    game.update(0.0);
    game.struck((1, false, false), 0, 100, 10.0);
    assert!(game.attack_nearest(10.0));
    game.update(10.0);
    assert_eq!(game.strikes.len(), 1);
    // Nor does a blow break a swing.
    game.struck((1, false, false), 0, 99, 50.0);
    let pose = game.hero.pose(60.0, &mut game.model, &game.db);
    assert_eq!(pose.action, 401);
}

#[test]
fn a_spell_is_cast_in_stride_and_between_blows() {
    let Some(mut game) = skilled(0) else { return };
    let hercules = data::get().skills["hercules"].kind;
    place(&mut game, &[(1, 0)]);
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    assert!(game.aim_spell(hercules, game.hero.pos, 10.0));
    game.update(skill::BLOW_MS);
    assert!(game.casts.is_empty(), "the blow lands first");
    game.update(game.next_cast);
    assert_eq!(game.casts.len(), 1);
    // It goes back to its foe, its blows no later for the spell.
    game.update(skill::SWING_MS);
    assert_eq!(game.strikes.len(), 1);

    // On its way somewhere, it casts and goes on.
    let now = 15_000.0;
    game.target = None;
    game.monsters.clear();
    game.casts.clear();
    game.strikes.clear();
    let to = game.hero.cell + IVec2::new(10, 0);
    game.hero.walk_to(&game.world, to);
    game.update(now);
    game.update(now + 50.0);
    assert!(game.hero.is_moving());
    assert!(game.aim_spell(hercules, game.hero.pos, now + 50.0));
    game.update(now + 100.0);
    assert!(game.casts.len() == 1 && !game.hero.is_moving());
    game.update(now + 100.0 + skill::CAST_MS);
    assert!(game.hero.is_moving());
    let on = now + 100.0 + skill::CAST_MS;
    run_on(&mut game, on + 20.0, on + 3980.0, 20.0);
    assert_eq!(game.hero.cell, to);
}

#[test]
fn blade_tempest_breaks_off_a_jump_and_dashes_from_the_air() {
    let Some(mut game) = skilled(5) else { return };
    game.monsters.clear();
    let from = game.hero.cell;
    let to = from + IVec2::new(6, 0);
    assert!(game.world.can_jump(false, from.as_vec2(), to.as_vec2()));
    game.hero.jump_to(to.as_vec2());
    game.update(0.0);
    run_on(&mut game, 20.0, 400.0, 20.0);
    assert!(game.hero.airborne() && game.hero.lift() > 0.0);
    let (pos, lift) = (game.hero.pos, game.hero.lift());
    let over = game.hero.below(&game.world).unwrap();
    assert!(over != from.as_vec2() && over != to.as_vec2());
    // Back the way it came.
    game.spell = Some((11110, Aim::Ground(over - Vec2::new(0.0, 6.0))));
    game.update(400.0);
    assert!(!game.hero.airborne());
    let end = game.hero.dash_dest().expect("it dashes at once");
    assert!((end.x - over.x).abs() < 0.01, "from under it");
    let end = rules::geo::cell(end);
    game.update(410.0);
    assert!(game.hero.pos.distance(pos) < 64.0, "it doesn't snap");
    assert!(game.hero.lift() > lift * 0.5, "it comes down as it goes");
    run_on(&mut game, 420.0, 1200.0, 20.0);
    assert_eq!(game.hero.cell, end);
    assert_eq!(game.hero.lift(), game.world.stacked(end) as f32);
}

#[test]
fn blade_tempest_cancels_a_walk_in_progress() {
    let Some(mut game) = skilled(5) else { return };
    game.monsters.clear();
    let blade_tempest = data::get().skills["blade_tempest"].kind;
    let start = game.hero.cell;
    let walk_to = start + IVec2::new(10, 0);
    game.hero.walk_to(&game.world, walk_to);
    game.update(0.0);
    game.update(50.0);
    assert!(game.hero.is_moving());
    let aim = off(&game, 0, 6);
    assert!(game.aim_spell(blade_tempest, aim, 50.0));
    game.update(100.0);
    let end = rules::geo::cell(game.hero.dash_dest().expect("it dashes"));
    run_on(&mut game, 120.0, 900.0, 20.0);
    assert_eq!(game.hero.cell, end);
    assert!(!game.hero.is_moving(), "it stops there");
}
