mod air;
mod banners;
mod create;
mod editor;
mod effect;
mod gfx;
mod gm;
mod hero;
mod kit;
mod login;
mod monster;
mod online;
mod panel;
mod reach;
mod role;
mod select;
mod settings;
mod skill;
mod sound;
mod text;
mod ui;
pub use ui::profile;
mod world;
mod zoomnum;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use glam::{IVec2, Mat4, Vec2, Vec3};
use rules::gear::{is_arrow, is_bow};
use tq::{Vfs, cursor::CursorArt};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{CursorIcon, CustomCursor, Window, WindowId};

use effect::{ArrowArt, EffectDb};
use gfx::{Camera, Frame, Gfx};
use hero::{Hero, Travel};
use monster::{Kind, Monster, Poison, Rng};
use net::Displacement;
use role::{Look, Model, Pose, RoleDb};
use settings::{Action, Binding, Button};
use sound::Sound;
use ui::{Gear, Hit, Stack, Ui};
use world::World;
use zoomnum::{KillCount, ZoomNum};

const APP_NAME: &str = "Fetih Online";
const PACK_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/pack");

#[derive(Clone)]
struct Args {
    client: PathBuf,
    shot: Option<PathBuf>,
    frames: Option<PathBuf>,
    /// Adds every texture the shot loaded to this file, a path a line (`pack` bakes the
    /// interface's, `assets/ui.txt`).
    textures: Option<PathBuf>,
    hd: bool,
    size: (u32, u32),
    script: String,
    zoom: f32,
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
        client: tq::client_dir(),
        shot: None,
        frames: None,
        textures: None,
        hd: true,
        size: (1280, 800),
        script: String::new(),
        zoom: 1.0,
        profession: None,
        server: "127.0.0.1".into(),
        name: String::new(),
        web: "http://127.0.0.1:8080".into(),
        email: std::env::var("FETIH_EMAIL").unwrap_or_default(),
        password: std::env::var("FETIH_PASSWORD").unwrap_or_default(),
        lang: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--client" => a.client = value()?.into(),
            "--shot" => a.shot = Some(value()?.into()),
            "--frames" => a.frames = Some(value()?.into()),
            "--textures" => a.textures = Some(value()?.into()),
            "--no-hd" => a.hd = false,
            "--size" => {
                let p = pair(&value()?.replace('x', ","))?;
                a.size = (p.x as u32, p.y as u32);
            }
            "--script" => a.script = value()?,
            "--zoom" => a.zoom = value()?.parse()?,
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
                "unknown flag {other}\nflags: --client DIR --server HOST[:PORT] --web URL --email EMAIL (or FETIH_EMAIL) --password PW (or FETIH_PASSWORD) --lang en|tr --name NAME --class NAME --shot OUT.png --frames DIR --no-hd --size WxH --zoom Z --script \"map KEY,X,Y; talk NPC; npc OPT; foe NAME; trader NAME; gift NAME; invite NAME; join NAME; offer SLOT; silver AMOUNT; drop SLOT; give ITEM,AMOUNT; pickup X,Y; raise NAME; shackle NAME; walk X,Y; run X,Y; jump X,Y; charge X,Y; far-charge X,Y; leap X,Y; turn X,Y; hunt; preset CLASS,0|1|2; slot K,SPELL; hp|mp|exp|xp|level N; say TEXT; type TEXT; wait MS; key o|i|s|m|shift-m|space|a|g|q|w|e|r|t|1..6|f12|cmd-z|cmd-shift-z|cmd-d|tab|...; hold KEY; press CONTROL; mouse X,Y; pointer X,Y; aim [NAME]; devtext TEXT; scroll LINES; click; rclick; rdown; rup; down; up; esc\""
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

struct GroundItem {
    id: u32,
    type_id: u32,
    cell: IVec2,
}

struct Arrow {
    target: Target,
    damage: u32,
    art: ArrowArt,
    from: Vec2,
    origin: Vec2,
    release: f64,
    launched: bool,
    /// A thrown knife, which Kinetic Spark may carry on in Path of Shadow.
    knife: bool,
    /// Action whose hand grip releases this projectile (dual-knife 402 uses the left hand).
    action: u32,
}

struct PendingStrike {
    at: f64,
    target: Target,
    from: Vec2,
    range: i32,
}

use rules::status::ActiveXp;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Monster(usize),
    Peer(u32),
}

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
    Cell(IVec2),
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
            Self::Cell(cell) => Some((world.cell_to_world(cell), world.stacked(cell) as f32)),
            Self::Role(target) => target.point(monsters, peers),
        }
    }

    fn target(self) -> Option<Target> {
        match self {
            Self::Role(target) => Some(target),
            Self::Cell(_) | Self::Hero => None,
        }
    }
}

/// A spell on its way: the caster's motion from `start`, its trace from `start + intone`,
/// what it lands on picked at `land` (`None` is the hero), and hurt or healed at `wound`; or
/// an arrow skill's arrows, each hurting its target as it lands.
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
    front: f32,
    targets: Option<Vec<Option<Target>>>,
    /// Whom a line slash strikes, fixed as it's cast as the server fixes them, and how far along.
    line: Vec<(Target, f32)>,
    wounded: bool,
    arrows: Vec<Arrow>,
    /// Whom its `Role3DEffectOfTarget` plays on, from when.
    struck: Vec<(Option<Target>, f64)>,
    /// What it hurts by, when that's settled as it's cast (a spark's share of its knife).
    damage: Option<u32>,
    /// How many more times it lands, a second apart (Dagger Storm, Cannon Barrage, Shuriken Vortex).
    pulses: u32,
    /// When the current pulse began (used to replay Shuriken Vortex's terrain burst each pulse).
    pulse_at: f64,
    /// Optional forced destination cell (Mortal Drag landing cell behind hero, Blade Tempest dash end).
    dest: Option<IVec2>,
    /// Whether Mortal Drag has hooked and started dragging its target.
    dragged: bool,
}

impl Cast {
    fn ground_age(&self, art: &skill::Art, now: f64) -> f64 {
        now - self.start - art.intone_ms - self.flight
    }

    fn forward_angle(&self) -> f32 {
        // Directional spell meshes point along +X. Roles face along -Y.
        self.facing - 90.0
    }

    /// Rotation for a flying `TraceEffect` (`C3DMapEffect` / `C3DTraceEffect`).
    /// The original client sets `dir.fHorizontal + 1.57f` (+90°): trace meshes point along -X.
    fn trace_angle(&self, delta: Vec2) -> f32 {
        let facing = if delta.length_squared() > 1e-4 {
            role::facing(delta)
        } else {
            self.facing
        };
        facing + 90.0
    }

    #[allow(clippy::too_many_arguments)]
    fn bolt(
        id: u32,
        level: usize,
        target: Target,
        from: Vec2,
        lift: f32,
        delta: Vec2,
        start: f64,
        flight: f64,
        damage: u32,
    ) -> Self {
        Self {
            replay: None,
            missed: false,
            id,
            level,
            aim: Aim::Role(target),
            from,
            lift,
            facing: role::facing(delta),
            start,
            flight,
            land: start + flight,
            wound: start + flight,
            front: -1.0,
            targets: None,
            wounded: false,
            arrows: Vec::new(),
            struck: Vec::new(),
            damage: Some(damage),
            pulses: 1,
            pulse_at: start,
            dest: None,
            dragged: false,
            line: Vec::new(),
        }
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
    Steed(usize),
    /// A spawn's figure in the world editor, which monster mesh it is and its cell.
    Figure(usize, IVec2),
    Decoy(usize),
    Counter(usize),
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

fn ensure_dust_texture(gfx: &mut Gfx) {
    if gfx.has(DUST_TEX) {
        return;
    }
    let n = 64u32;
    let mut pixels = vec![0u8; (n * n * 4) as usize];
    let lobes = [
        (0.50_f32, 0.50_f32, 0.36_f32, 0.90_f32),
        (0.36, 0.44, 0.24, 0.55),
        (0.64, 0.46, 0.26, 0.50),
        (0.48, 0.62, 0.25, 0.45),
    ];
    for y in 0..n {
        for x in 0..n {
            let u = (x as f32 + 0.5) / n as f32;
            let v = (y as f32 + 0.5) / n as f32;
            let mut a = 0.0_f32;
            for &(cx, cy, r, w) in &lobes {
                let d2 = ((u - cx) * (u - cx) + (v - cy) * (v - cy)) / (r * r);
                a = a.max(w * (-d2 * 2.2).exp());
            }
            let edge = ((0.5 - (u - 0.5).hypot(v - 0.5)) / 0.14).clamp(0.0, 1.0);
            let alpha = (a * edge * edge).clamp(0.0, 1.0);
            let i = ((y * n + x) * 4) as usize;
            pixels[i] = 152;
            pixels[i + 1] = 128;
            pixels[i + 2] = 96;
            pixels[i + 3] = (alpha * 255.0) as u8;
        }
    }
    gfx.upload(
        DUST_TEX,
        &tq::tex::Rgba {
            width: n,
            height: n,
            pixels,
        },
    );
}

/// Single sculpted brass ring on the floor showing where a click aims, a drag steers, or a jump lands.
struct ClickMark {
    pos: Vec2,
    ground: f32,
    start: f64,
    jump_cell: Option<IVec2>,
    landed_at: Option<f64>,
}

const CLICK_RING_TEX: &str = "click ring";
/// Radius of the ring center in texture UV space (0..=0.5), leaving margin for its rim and mips.
const CLICK_RING_UV_RADIUS: f32 = 0.40;
const CLICK_WALK_MS: f64 = 520.0;
const CLICK_LAND_MS: f64 = 260.0;
/// Warm Chinese golden brass (#D6A638) in linear RGB for `fs_soft`.
const CLICK_BRASS: [f32; 3] = [0.672, 0.381, 0.040];

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ensure_click_textures(gfx: &mut Gfx) {
    if gfx.has(CLICK_RING_TEX) {
        return;
    }
    let n = 128u32;
    let mut pixels = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let u = (x as f32 + 0.5) / n as f32;
            let v = (y as f32 + 0.5) / n as f32;
            let d = ((u - 0.5).hypot(v - 0.5) - CLICK_RING_UV_RADIUS).abs();
            let core = smoothstep(0.036, 0.016, d);
            // Deep antique-bronze rim behind the stroke keeps brass legible on bright stone.
            let rim = smoothstep(0.072, 0.030, d) * 0.56;
            let alpha = core + rim * (1.0 - core);
            let lum = if alpha > 0.0 {
                (0.10 + 0.90 * (core / alpha)).powf(1.0 / 2.2)
            } else {
                0.0
            };
            let byte = (lum * 255.0).round() as u8;
            let i = ((y * n + x) * 4) as usize;
            pixels[i] = byte;
            pixels[i + 1] = byte;
            pixels[i + 2] = byte;
            pixels[i + 3] = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    gfx.upload(
        CLICK_RING_TEX,
        &tq::tex::Rgba {
            width: n,
            height: n,
            pixels,
        },
    );
}

fn push_ellipse_quad(verts: &mut Vec<gfx::Vertex>, center: Vec2, rx: f32, a: f32) {
    if a <= 0.01 || rx <= 0.5 {
        return;
    }
    // 2:1 isometric ellipse matching the 64x32 floor diamond.
    let ry = rx * 0.5;
    let c = [CLICK_BRASS[0], CLICK_BRASS[1], CLICK_BRASS[2], a.clamp(0.0, 1.0)];
    verts.extend([
        gfx::Vertex {
            pos: [center.x - rx, center.y - ry, 0.0],
            uv: [0.0, 0.0],
            color: c,
        },
        gfx::Vertex {
            pos: [center.x + rx, center.y - ry, 0.0],
            uv: [1.0, 0.0],
            color: c,
        },
        gfx::Vertex {
            pos: [center.x + rx, center.y + ry, 0.0],
            uv: [1.0, 1.0],
            color: c,
        },
        gfx::Vertex {
            pos: [center.x - rx, center.y + ry, 0.0],
            uv: [0.0, 1.0],
            color: c,
        },
    ]);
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
        if m.jump_cell.is_some() {
            if let Some(landed) = m.landed_at {
                let u = ((now - landed) / CLICK_LAND_MS).clamp(0.0, 1.0) as f32;
                let inv = 1.0 - u;
                let r = (26.0 + 10.0 * (1.0 - inv * inv)) * ring_scale;
                push_ellipse_quad(&mut rings, center, r, inv.powf(1.3) * 0.95);
            } else {
                let fade_in = (age as f32 / 60.0).min(1.0);
                let pulse = (age as f32 * 0.008).sin() * 1.4;
                push_ellipse_quad(&mut rings, center, (26.0 + pulse) * ring_scale, fade_in * 0.98);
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

struct Counter {
    by: u32,
    start: f64,
    decoy: Model,
    origin: Pose,
    behind: Vec2,
    facing: f32,
    switch: f32,
    strike: f32,
    end: f32,
    fall: f32,
    gone: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Normal,
    Attack,
    Pickup,
    Button,
    View,
}

fn cursor_art(vfs: &Vfs) -> [Option<CursorArt>; 5] {
    // Cursor.ini maps the button (12) and view-equipment (20) commands.
    let ini = vfs.read("ini/Cursor.ini").unwrap_or_default();
    let ini_text = String::from_utf8_lossy(&ini);
    let find_cmd = |wanted: &str| {
        ini_text.lines().find_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            let path = fields.next()?;
            fields
                .next()?
                .split('-')
                .any(|cmd| cmd == wanted)
                .then_some(path.to_owned())
        })
    };
    let button = find_cmd("12");
    let view = find_cmd("20");
    [
        "Data/Cursor/Normal.ani",
        "Data/Cursor/pk.ani",
        "Data/Cursor/pickup.ani",
        button.as_deref().unwrap_or("Data/Cursor/Button.cur"),
        view.as_deref().unwrap_or("Data/Cursor/Descyr.cur"),
    ]
    .map(|path| {
        CursorArt::load(vfs, path)
            .map_err(|err| eprintln!("{path}: {err:#}"))
            .ok()
    })
}

/// Plays the original `region.ini` 3D map and area entrance title effects (`CGameMap::ProcessRegion`).
struct RegionTitle {
    regions: &'static [data::TitleRegion],
    entered: bool,
    current: Option<&'static str>,
    /// `(region index + effect name, or None to clear current)` and start timestamp.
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
        self.regions.iter().enumerate().find_map(|(i, r)| {
            if r.areas.is_empty() {
                return None;
            }
            let inside = r.areas.iter().any(|&[[x, y], [right, bottom]]| {
                x <= cell.x && cell.x <= right && y <= cell.y && cell.y <= bottom
            });
            if !inside {
                return None;
            }
            if self.shown_at[i].is_some_and(|t| now - t < Self::COOLDOWN_MS) {
                return None;
            }
            Some((i, r.effect.as_str()))
        })
    }

    fn update(&mut self, cell: IVec2, now: f64) {
        let target = self.rect_at(cell, now);
        if self.entered {
            self.entered = false;
            if let Some(hit) = target {
                self.pending = Some((Some(hit), now));
            } else if let Some(r) = self.regions.iter().find(|r| r.areas.is_empty()) {
                let name = r.effect.as_str();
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
                    if let Some((i, name)) = p {
                        self.current = Some(name);
                        self.playing = Some((name, now));
                        self.shown_at[i] = Some(now);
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
    cursors: [Option<CursorArt>; 5],
    pointer: (Pointer, f64),
    vfs: Arc<Vfs>,
    db: RoleDb,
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
    peer_model: Option<(u32, Model)>,
    ui: Ui,
    settings: settings::Window,
    held: Option<Button>,
    gm: gm::Gm,
    sound: Sound,
    region_title: RegionTitle,
    map_icons: tq::map::AniTable,
    ground: Vec<GroundItem>,
    pickup: Option<u32>,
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
    /// Arrows the server took for a volley that stay in the quiver until each is loosed.
    held_arrows: Option<Stack>,
    /// Arrow keys held down, and whether they walked the hero last frame.
    arrow_keys: HashSet<KeyCode>,
    keys_walking: bool,
    /// The spell the hero walks within reach of its aim to cast.
    spell: Option<(u32, Aim)>,
    /// Mouse world position for self-centered skills that face the cursor (BloodyScythe).
    spell_look: Option<Vec2>,
    casts: Vec<Cast>,
    shake: f32,
    shake_blur: f32,
    /// Standalone one-shot hit effects (e.g. `hitstar`, `sou_swo_stb`, `RapidReplace`).
    hit_fx: Vec<(Option<Target>, String, f64)>,
    /// What a present given or got plays over the screen, from when.
    gift_fx: Vec<(String, f64)>,
    /// When each spell may be cast again (`CoolDown`).
    cooldowns: HashMap<u32, f64>,
    status: rules::status::Status,
    /// Aimed XP skill clicked on `CDlgXp`, waiting for a world click.
    armed_xp: Option<u32>,
    counters: Vec<Counter>,
    fatal_fade: f64,
    fatal_kills: u32,
    /// Oblivion (`10390`, `CXpDivineIntervention`) visuals: start, last bead, fade-out, and ghosts.
    oblivion_start: f64,
    oblivion_last_bead: f64,
    oblivion_fade: f64,
    ghosts: Vec<(role::Pose, f64)>,
    /// Stills of a role: who, the pose, since, how long, and whether it is a Fatal Strike's.
    combo_images: Vec<(u32, role::Pose, f64, f64, bool)>,
    last_ghost: f64,
    next_swing: f64,
    next_cast: f64,
    hunted: u32,
    kills: KillCount,
    minimap: Option<Receiver<tq::tex::Rgba>>,
    frame: Frame,
    /// Names, bars and bubbles over the scene, at full size.
    ui_frame: Frame,
    /// The windows, at `ui_scale`.
    hud_frame: Frame,
    zoom: f32,
    quit: bool,
    switch_hero: bool,
    /// The first screen's bars over the game as it starts.
    curtain: Option<select::Curtain>,
    front: Option<air::Front>,
    /// The camera from the hero's platform on the first screen to the hero.
    glide: Option<Glide>,
    online: online::Online,
    /// Numbers over the hero: what it took.
    hero_numbers: Vec<ZoomNum>,
    /// Hoof and boot dust puffs for mounts, dismounts, vaults, and recall charges.
    dust: Vec<DustPuff>,
    dust_at: f64,
    /// Golden brass floor circle for clicks, drags, and jump landings.
    click_marks: Vec<ClickMark>,
    pending_jump_mark: Option<Vec2>,
    drag_mark: Option<(Vec2, f32, bool)>,
    press_origin: Option<(Vec2, f64)>,
    drag_active: bool,
    /// A spell whose key is held to aim it (`Preferences::hold_aim`), and that key.
    aiming: Option<(u32, Button)>,
    /// The other hero the hero is fighting, and its blows on their way.
    foe: Option<u32>,
}

use skill::RAISING;
/// Soul Shackle's cast and miss effects in `MagicEffect.ini`.
const SHACKLE_CAST: &str = "wssfs_fire";
const SHACKLE_MISS: &str = "poisonmiss";
/// `CPlayer::ReplaceStatus` plays this when status 111 turns on. `intrao` has no effect definition.
const SHACKLE_HIT: &str = "wssfs_app";
/// `statuseffect.ini`: status 111 loops this effect at the role's position via `CRole::AddEffect`.
const SHACKLED: &str = "wssfs_cyc";

fn hit_fx_ms(name: &str) -> f64 {
    match name {
        SHACKLE_CAST => 101.0 * 33.0,
        SHACKLE_HIT => 81.0 * 33.0,
        // Those a present plays on who gives and gets it.
        _ if name.contains("-flower-") || name.starts_with("sen_") || name.starts_with("obt_") => {
            101.0 * 33.0
        }
        _ => 2500.0,
    }
}
/// The interface is `UI_HEIGHT` units tall on any screen, a unit `height / UI_HEIGHT` pixels in
/// twentieths (so a glyph size recurs), so the HUD takes the same share of every screen
/// whatever its pixels or inches.
/// A screen too narrow for that shrinks it to stay `UI_MIN_WIDTH` units wide: narrower, the
/// bottom rows run into the item bar and the steed button.
const UI_HEIGHT: f32 = 1060.0;
const UI_MIN_WIDTH: f32 = 850.0;
/// The world shows `WORLD_HEIGHT` of its pixels top to bottom at zoom 1, on any screen.
const WORLD_HEIGHT: f32 = 900.0;

/// The camera's way from where the hero stood on its platform, as big as it was there, to the
/// hero: a hold as the bars part, then the glide.
struct Glide {
    /// Where the hero stood on the first screen's stage.
    feet: Vec2,
    /// When the bars started to part.
    since: Option<f64>,
    /// How far along, eased.
    done: f32,
}

const GLIDE_HOLD_MS: f64 = 600.0;
const GLIDE_MS: f64 = 1600.0;

fn ui_scale((width, height): (u32, u32)) -> f32 {
    let tall = (height as f32 / UI_HEIGHT * 20.0).round();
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
                let units = Vec2::new(size.0 as f32, size.1 as f32) / ui_scale(size);
                assert!(
                    units.x >= UI_MIN_WIDTH && units.y >= 1000.0,
                    "{w}×{h} at {dpi}×: {units}"
                );
            }
        }
    }
}

#[test]
fn world_labels_stay_locked_to_physical_pixels_while_the_camera_moves() {
    let sizes = [
        (1024, 768),
        (1280, 800),
        (1470, 919),
        (1920, 1080),
        (2560, 1600),
        (2940, 1912),
        (3840, 2160),
    ];
    let anchors = [
        Vec2::new(4123.5, 2987.25),
        Vec2::new(1024.0, 768.5),
        Vec2::new(8319.125, 5112.75),
    ];
    for size in sizes {
        let dpi = ui_scale(size);
        let line = (text::PX * dpi).round() / dpi;
        let drop = dpi.round().max(1.0) / dpi;
        for zoom in [0.75f32, 1.0, 1.25, 1.5] {
            let scale = zoom * size.1 as f32 / WORLD_HEIGHT;
            for anchor in anchors {
                let mut prev_label_px: Option<Vec2> = None;
                let mut prev_shadow_gap: Option<f32> = None;
                for step in 0..80 {
                    // Pixel-snapped camera origin stepping by 1 physical pixel per frame.
                    let origin_px = Vec2::new(1500.0 + step as f32, 900.0 + step as f32);
                    let camera = Camera {
                        origin: origin_px / scale,
                        scale,
                    };
                    let head_ui = world_to_ui(anchor, &camera, dpi);
                    let top_ui = Vec2::new(head_ui.x, head_ui.y - line);
                    // Simulate `Font::draw`'s baseline and X placement in physical pixels.
                    let label_px = Vec2::new((top_ui.x * dpi).round(), (top_ui.y * dpi).round());
                    let shadow_y = ((top_ui.y + drop) * dpi).round();
                    let world_px = (anchor - camera.origin) * camera.scale;
                    let expected_top = world_px - Vec2::new(0.0, (text::PX * dpi).round());
                    assert!(
                        (label_px - expected_top).abs().max_element() <= 0.51,
                        "label drifted at {size:?} dpi={dpi} zoom={zoom} step={step}"
                    );

                    if let Some(prev) = prev_label_px {
                        assert_eq!(
                            label_px - prev,
                            Vec2::NEG_ONE,
                            "label jittered at {size:?} dpi={dpi} zoom={zoom} step={step}: {prev} -> {label_px}"
                        );
                    }
                    prev_label_px = Some(label_px);

                    let gap = shadow_y - label_px.y;
                    if let Some(prev_gap) = prev_shadow_gap {
                        assert_eq!(
                            gap, prev_gap,
                            "shadow gap wobbled at {size:?} dpi={dpi} zoom={zoom} step={step}"
                        );
                    }
                    prev_shadow_gap = Some(gap);
                }
            }
        }
    }
}
const MELEE_TARGET_RANGE: i32 = 6;
/// How far off a line skill's aim is sent, so its way is exact to half a degree.
const AIM_CELLS: f32 = 64.0;

/// Skills aimed as a way from the hero, sent as a far cell along it.
fn is_line(sort: u32) -> bool {
    matches!(
        sort,
        skill::LINE | skill::CROSS | skill::DANCE | skill::RADIANT_PALM
    )
}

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

/// Gives the hero `skills`, each active non-XP skill the row takes put in the first free slot as
/// `CHero::AddMagic` does.
fn teach(hero: &mut Hero, ui: &mut Ui, skills: Vec<skill::Skill>) {
    hero.skills = skills;
    ui.inv.perseveres = hero.skills.iter().any(|s| s.id == skill::PERSEVERANCE_ID);
    let mut slotted = hero
        .skills
        .iter()
        .filter(|s| ui.slottable(s.id) && ui.magics[&s.id].tab != skill::Tab::Xp)
        .map(|s| s.id);
    ui.quick = std::array::from_fn(|_| slotted.next());
}

/// The client's files, read over by the pack's upscaled copies, until the game ships with its
/// pack.
fn open_vfs(args: &Args) -> Result<Arc<Vfs>> {
    Ok(Arc::new(
        Vfs::open(&args.client)?.with_pack(Path::new(PACK_DIR)),
    ))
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
    if lobby
        .heroes
        .iter()
        .flatten()
        .any(|h| h.name.to_lowercase() == name.to_lowercase())
    {
        return lobby
            .enter(name)?
            .map(Ok)
            .map_err(|(_, why)| anyhow::anyhow!("could not play {name}: {why}"));
    }
    if args.profession.is_some() {
        return make_hero(args, lobby).map(Ok);
    }
    Ok(Err(lobby))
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
        Self::enter(args, vfs, entered)
    }

    /// Plays the hero the server welcomed.
    fn enter(
        args: &Args,
        vfs: Arc<Vfs>,
        (online, saved, now_ms): (online::Online, net::Hero, u64),
    ) -> Result<Self> {
        let db = RoleDb::load(&vfs)?;
        let effects = EffectDb::load(&vfs)?;
        let mut ui = Ui::new(&vfs)?;
        ui.scale = ui_scale(args.size);
        ui.inv
            .restore(&saved.bag, &saved.worn, &saved.alt, saved.alt_on);
        ui.silver = saved.silver;
        let map = saved.map;
        let world = World::load(&vfs, map)?;
        let cell = IVec2::from_array(saved.cell);
        let mut hero = Hero::new(
            &world,
            cell,
            hero::Profession(saved.profession),
            saved.level,
        );
        hero.subclasses = saved.subclasses.clone();
        hero.tree = saved.tree.clone();
        hero.body = saved.body;
        hero.face = saved.face;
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
            let age = now_ms
                .saturating_sub(saved.died_at)
                .min(u64::from(net::REVIVE_MS)) as f64;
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
        let alt_model = Model::load(
            &vfs,
            &db,
            &rules::hero::look(&ui.inv.alternate(), hero.body, hero.hair),
        )?;
        let headless = args.shot.is_some() || args.frames.is_some();
        ui.me = hero.name.clone();
        ui.set_self_portrait(hero.body, hero.face);
        if !headless && let Some(dir) = support_dir() {
            ui.bar.keep_in(dir.join("item bars").join(&hero.name));
            ui.keep_pm_in(
                dir.join("blacklists").join(&hero.name),
                dir.join("chat logs").join(&hero.name),
            );
        }
        let mut sound = Sound::load(&vfs, map, headless);
        let mut settings = settings::Window::default();
        if !headless {
            ui.prefs = settings::Preferences::load();
            settings.persist = true;
            sound.levels(&ui.prefs);
        }
        let region_title = RegionTitle::new(map);
        let map_icons = tq::map::AniTable::parse(
            &vfs.read("ani/MapItemIcon.Ani")
                .context("no ani/MapItemIcon.Ani")?,
        );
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
            ui,
            settings,
            held: None,
            gm: gm::Gm::default(),
            sound,
            region_title,
            map_icons,
            ground: Vec::new(),
            pickup: None,
            pending_booth: None,
            kinds,
            monsters: Vec::new(),
            rng: Rng(0x2537),
            target: None,
            landing_action: None,
            strikes: Vec::new(),
            arrows: Vec::new(),
            held_arrows: None,
            arrow_keys: HashSet::new(),
            keys_walking: false,
            spell: None,
            spell_look: None,
            casts: Vec::new(),
            shake: 0.0,
            shake_blur: 0.0,
            hit_fx: Vec::new(),
            gift_fx: Vec::new(),
            cooldowns: HashMap::new(),
            status: rules::status::Status {
                shackled_until: saved.shackled_until.saturating_sub(now_ms) as f64,
                ..Default::default()
            },
            armed_xp: None,
            counters: Vec::new(),
            fatal_fade: 0.0,
            fatal_kills: 0,
            oblivion_start: 0.0,
            oblivion_last_bead: 0.0,
            oblivion_fade: 0.0,
            ghosts: Vec::new(),
            combo_images: Vec::new(),
            last_ghost: 0.0,
            next_swing: 0.0,
            next_cast: 0.0,
            hunted: 0,
            kills: KillCount::new(),
            minimap,
            frame: Frame::default(),
            ui_frame: Frame::default(),
            hud_frame: Frame::default(),
            quit: false,
            switch_hero: false,
            curtain: None,
            front: None,
            glide: None,
            zoom: args.zoom,
            online,
            hero_numbers: Vec::new(),
            dust: Vec::new(),
            dust_at: 0.0,
            click_marks: Vec::new(),
            pending_jump_mark: None,
            drag_mark: None,
            press_origin: None,
            drag_active: false,
            aiming: None,
            foe: None,
        };
        game.gm.graphics.hd = args.hd;
        // The hero's first moves, so its first steps don't wait on the disk.
        for action in hero::FIRST_MOVES {
            game.model.frames(&game.vfs, &game.db, action);
        }
        Ok(game)
    }

    /// Drops every blow and spell on its way, and the statuses spells gave.
    fn reset_combat(&mut self) {
        self.target = None;
        self.foe = None;
        self.strikes.clear();
        self.arrows.clear();
        self.held_arrows = None;
        self.spell = None;
        self.landing_action = None;
        self.casts.clear();
        self.hit_fx.clear();
        self.gift_fx.clear();
        self.counters.clear();
        self.pending_jump_mark = None;
        self.drag_mark = None;
        self.press_origin = None;
        self.drag_active = false;
        self.aiming = None;
        self.cooldowns.clear();
        self.ui.casts.clear();
        (self.next_swing, self.next_cast) = (0.0, 0.0);
        self.status = Default::default();
        self.armed_xp = None;
        self.hero.effects = Default::default();
        self.fatal_fade = 0.0;
        self.fatal_kills = 0;
        self.oblivion_start = 0.0;
        self.oblivion_last_bead = 0.0;
        self.oblivion_fade = 0.0;
        self.ghosts.clear();
        self.combo_images.clear();
        self.last_ghost = 0.0;
        self.hero.xp = 0;
        self.hero.xp_ready_until = 0.0;
        self.hero.fly_until = 0.0;
        self.hero.flurry_until = 0.0;
        self.hero.vortex_until = 0.0;
        self.hero.defensive_stance = None;
        self.hero.haste_until = 0.0;
        self.hero.haste_scale = 1.0;
        self.hero.r_weapon_scale = 1.0;
    }

    /// Forgets the monsters, and the blows and spells on their way to them; the server shows
    /// those round where the hero now stands.
    fn forget_monsters(&mut self) {
        self.monsters.clear();
        self.target = None;
        self.foe = None;
        self.landing_action = None;
        self.strikes.clear();
        self.arrows.clear();
        self.held_arrows = None;
        self.spell = None;
        self.casts
            .retain(|cast| cast.id == skill::SHURIKEN_VORTEX && !cast.wounded);
        for cast in &mut self.casts {
            cast.struck.clear();
            cast.pulse_at = f64::INFINITY;
        }
        self.hit_fx.clear();
        self.counters.clear();
        self.pending_jump_mark = None;
        self.drag_mark = None;
        self.press_origin = None;
        self.drag_active = false;
        self.combo_images.clear();
    }

    /// The role the mouse points at on the map that `fits`: one whose drawn figure's box holds
    /// `p`, so the mouse needn't find the mesh between legs or arms. One the point is truly on
    /// comes first, then the one whose feet are nearest. Hover, clicks and aimed spells all ask
    /// this.
    fn unit_at(&self, p: Vec2, fits: impl Fn(Unit) -> bool) -> Option<Unit> {
        let hero = std::iter::once((Unit::Hero, self.hero_hull.reach(p), self.hero.pos));
        let peers = (self.online.peers.iter().enumerate())
            .map(|(i, x)| (Unit::Peer(i), x.hull.reach(p), x.hero.pos));
        let npcs =
            (self.online.npcs.iter().enumerate()).map(|(i, x)| (Unit::Npc(i), x.reach(p), x.pos));
        let monsters = (self.monsters.iter().enumerate())
            .filter(|(_, m)| m.alive())
            .map(|(i, m)| (Unit::Monster(i), m.reach(p), m.pos));
        hero.chain(peers)
            .chain(npcs)
            .chain(monsters)
            .filter_map(|(u, on, pos)| Some((u, on?, pos.distance_squared(p))))
            .filter(|&(u, ..)| fits(u))
            .min_by(|a, b| b.1.cmp(&a.1).then(a.2.total_cmp(&b.2)))
            .map(|(u, ..)| u)
    }

    /// The other hero under a world point.
    fn peer_at(&self, p: Vec2) -> Option<usize> {
        match self.unit_at(p, |u| matches!(u, Unit::Peer(_)))? {
            Unit::Peer(i) => Some(i),
            _ => None,
        }
    }

    /// The booth under `p`, its seller included.
    fn booth_at(&self, p: Vec2) -> Option<usize> {
        let sells = |id| {
            (self.online.npcs.iter()).position(|n| matches!(n.booth_sign, Some((o, _)) if o == id))
        };
        let booth = |u| match u {
            Unit::Npc(i) => self.online.npcs[i].booth.is_some().then_some(i),
            Unit::Peer(i) => sells(self.online.peers[i].id),
            Unit::Hero => sells(self.online.id),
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
            Unit::Peer(i) => self.may_attack(&self.online.peers[i]),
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
                    || !peer.hero.dead() && self.may_attack(peer)
                    || (self.online.npcs.iter())
                        .any(|n| n.booth_sign.as_ref().is_some_and(|(o, _)| *o == peer.id))
            }
            Unit::Monster(i) => self.may_attack_monster(&self.monsters[i], meant),
        }
    }

    /// Vending, a click opens the occupied booth under it, ours too, without a step.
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

    /// A plain click on the map: armed XP skill, a monster to fight, else an item to pick up.
    fn click_world(&mut self, p: Vec2, now: f64) -> bool {
        self.meant_guards = self.ctrl;
        self.ui.booth_ask = None;
        if std::mem::take(&mut self.ui.picking_view) {
            if let Some(peer) = self.peer_at(p).map(|i| &self.online.peers[i]) {
                self.send(net::Up::ViewEquip { hero: peer.id });
            }
            return true;
        }
        if !self.hero.dead()
            && let Some(invite) = self.ui.picking_team
            && let Some(i) = self.peer_at(p)
        {
            let id = self.online.peers[i].id;
            self.ui.picking_team = None;
            self.send(net::Up::Team(if invite {
                net::TeamAction::Invite(id)
            } else {
                net::TeamAction::Join(id)
            }));
            return true;
        }
        if !self.hero.dead()
            && self.ui.gifts.picking.is_some()
            && let Some(peer) = self.peer_at(p).map(|i| &self.online.peers[i])
        {
            self.ui.give_picked(peer.id, peer.hero.body);
            return true;
        }
        if let Some(id) = self.armed_xp.take()
            && self.aim_spell(id, p, now)
        {
            return true;
        }
        if self.continued_xp(now) == Some(skill::BLACKBEARDS_RAGE_ID)
            && self.hostile_at(p, self.ctrl).is_some()
            && self.aim_spell(skill::BLACKBEARDS_RAGE_ID, p, now)
        {
            return true;
        }
        self.landing_action = None;
        self.spell = None;
        self.foe = None;
        if self.hero.dead() {
            self.target = None;
            return false;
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
                self.target = None;
                self.pickup = None;
                self.foe = Some(id);
                return true;
            }
            if let Some(npc_id) = self
                .online
                .npcs
                .iter()
                .find(|n| n.booth_sign.as_ref().is_some_and(|(o, _)| *o == id))
                .map(|n| n.id)
            {
                self.target = None;
                self.pickup = None;
                self.send_synced(net::Up::NpcTalk(npc_id));
                return true;
            }
        }
        if let Some(Unit::Npc(i)) = unit {
            let id = self.online.npcs[i].id;
            let is_booth = self.online.npcs[i].booth.is_some();
            let occupied = self.online.npcs[i].booth_sign.is_some();
            if !is_booth {
                self.online.npcs[i].greet(now, self.hero.pos);
            }
            self.target = None;
            self.pickup = None;
            self.pending_booth = None;
            if is_booth && !occupied {
                self.ui.booth_ask = Some(id);
            } else {
                if is_booth
                    && self.online.npcs[i]
                        .booth_sign
                        .as_ref()
                        .is_some_and(|(o, _)| *o == self.online.id)
                {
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

    /// A blow lands on the hero.
    /// The server says the hero took `damage`, leaving it `hp`.
    pub(crate) fn struck(&mut self, damage: u32, hp: u32, now: f64) {
        if self.hero.dead() {
            return;
        }
        self.hero.hp = hp;
        let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
        self.hero_numbers.push(ZoomNum {
            value: damage,
            start: now,
            dx,
            color: [1.0; 3],
        });
        if hp > 0 {
            self.hero.flinch(now, &self.vfs, &self.db, &mut self.model);
        }
    }

    /// The hero falls: everything it was doing stops.
    fn die(&mut self, now: f64) {
        self.reset_combat();
        self.pickup = None;
        self.hero.die(now);
        self.ui.set_dead(true);
        self.sound.action(&self.vfs, 3, self.model.stance(), 330);
    }

    /// The hero lives again, whole.
    fn revive(&mut self, now: f64) {
        self.status.shackled_until = 0.0;
        self.hero.revive(now);
        self.ui.set_dead(false);
        let stats = self.hero.stats(self.ui.worn_items());
        (self.hero.hp, self.hero.mp) = (stats.max_hp, stats.max_mp);
        self.refresh_model();
    }

    fn hit_monster(&mut self, i: usize, damage: u32, from: Option<Vec2>, _now: f64) {
        if self.monsters[i].alive() {
            self.monster_blow(i, damage, from, false, _now);
        }
    }

    /// A blow the hero's client foresees; the server tells what it did.
    fn monster_blow(&mut self, _i: usize, damage: u32, from: Option<Vec2>, fatal: bool, _now: f64) {
        let _ = (damage, from, fatal);
        #[cfg(test)]
        let i = _i;
        // Combat timing fixtures supply their own monsters without server messages.
        #[cfg(test)]
        if !self.online.knows_monster(self.monsters[i].id) {
            let hp = self.monsters[i].hp.saturating_sub(damage);
            self.monster_hurt(i, hp, from, _now);
            self.monster_credit(i, damage, hp == 0, fatal, _now);
        }
    }

    fn monster_hurt(&mut self, i: usize, hp: u32, from: Option<Vec2>, now: f64) {
        self.monsters[i].confirm_hurt(now, hp, from, &self.world, &self.vfs, &self.db);
        if hp == 0 && self.target == Some(i) {
            self.target = None;
        }
    }

    fn monster_number(&mut self, i: usize, damage: u32, now: f64) {
        let times = self.monsters[i].blow_times(now);
        self.monster_numbers(i, damage, times, now);
    }

    /// Shows a blow as one number at each of `times`.
    fn monster_numbers(&mut self, i: usize, damage: u32, times: Vec<f64>, now: f64) {
        let parts = zoomnum::split(damage, times.len(), || self.rng.range(1, 20));
        let times = if parts.len() == 1 { vec![now] } else { times };
        for (value, start) in parts.into_iter().zip(times) {
            let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
            self.monsters[i].numbers.push(ZoomNum {
                value,
                start,
                dx,
                color: zoomnum::HERO_BLOW,
            });
        }
    }

    /// Whirlwind Kick: kicks it up for its blows; one that landed this instant shows with them.
    /// Leaves old corpses where they fell, while lifting a target killed by this kick.
    fn knock_up(&mut self, i: usize, cell: IVec2, from: Option<Vec2>, now: f64) {
        if self.monsters[i].alive() || self.monsters[i].just_died(now) {
            self.monsters[i].displace(now, cell, Displacement::Knockup, from, &self.vfs, &self.db);
        }
        let numbers = &mut self.monsters[i].numbers;
        let landed: Vec<u32> = numbers
            .iter()
            .filter(|n| n.start == now)
            .map(|n| n.value)
            .collect();
        numbers.retain(|n| n.start != now);
        for value in landed {
            let times = if self.monsters[i].kicked() {
                self.monsters[i].blow_times(now)
            } else {
                Monster::kick_times(now)
            };
            self.monster_numbers(i, value, times, now);
        }
    }

    /// Shows the hero's blow the server dealt: its number, sound and, for a kill, the count.
    /// What it earned comes with the hero's numbers and status.
    fn monster_credit(&mut self, i: usize, damage: u32, killed: bool, fatal: bool, now: f64) {
        if fatal {
            self.fatal_fx(i, killed, now);
            // CMsgInteract's Fatal Strike branch picks a glyph from the nine-word table.
            let glyph = skill::FATAL_GLYPHS[self.fatal_kills as usize % skill::FATAL_GLYPHS.len()];
            self.hit_fx
                .push((Some(Target::Monster(i)), glyph.into(), now));
            self.fatal_kills += u32::from(killed);
        }
        self.monster_number(i, damage, now);
        let m = &self.monsters[i];
        self.sound
            .action(&self.vfs, m.look(), 999, if killed { 330 } else { 320 });
        if killed {
            self.hunted += 1;
            if self.kills.set(self.hunted, now) {
                self.sound.play(&self.vfs, "sound/KOflash.wav");
            }
        }
    }

    /// Takes on the hero's status as the server keeps it, times on this clock.
    pub(crate) fn apply_status(&mut self, st: &rules::status::Status, now: f64) {
        if st.oblivion_beads > self.status.oblivion_beads && st.oblivion_until > 0.0 {
            self.oblivion_last_bead = now;
            self.sound.play(&self.vfs, "sound/wuseng-ballin.wav");
        }
        if self.status.oblivion_until > 0.0 && st.oblivion_until == 0.0 {
            if self.status.oblivion_beads + 1 >= skill::OBLIVION_BEADS {
                self.sound.play(&self.vfs, "sound/wuseng-whitelight.wav");
            }
            self.oblivion_fade = now;
        }
        let h = &mut self.hero;
        h.sync_xp(st.xp, st.xp_ready_until, now);
        (h.fly_until, h.vortex_until, h.haste_until, h.haste_scale) = (
            st.fly_until,
            st.vortex_until,
            st.haste_until,
            st.haste_scale,
        );
        (h.flurry_until, h.defensive_stance) = (st.flurry_until, st.defensive_stance);
        let mounted_changed = h.mounted != st.mounted;
        let was_mounted = h.mounted;
        let knocked_off = !st.mounted && was_mounted;
        h.mounted = st.mounted;
        if st.mounted && !was_mounted {
            if h.airborne() {
                h.begin_air_mount(now, &self.world);
            }
        } else if knocked_off {
            h.begin_dismount_hop(now);
            h.clear_mount_state();
        } else if !st.mounted {
            h.clear_mount_state();
        }
        if h.vigor != st.vigor {
            (h.vigor, h.vigor_at) = (st.vigor, now);
        }
        let transformed = self.status.shadow != st.shadow;
        self.status = st.clone();
        self.hero.effects.clones = st.clones;
        self.cooldowns = st.cooldowns.iter().copied().collect();
        let riding_ready = self.cooldowns.get(&skill::RIDING_ID).copied().unwrap_or(0.0);
        self.ui.sync_cast(skill::RIDING_ID, now, riding_ready);
        self.sync_steed();
        if knocked_off {
            self.steed_leaves(now);
        }
        if transformed || mounted_changed {
            self.refresh_model();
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
            self.hero.max_vigor = 1000;
            self.hero.mount_speed = 1.0;
        }
    }

    /// Pirate passive Black Spot (11120): chance to mark a struck monster for 8 s when holding a pistol.
    fn try_black_spot(&mut self, monster: usize, now: f64, guaranteed: bool) {
        if !self.monsters[monster].alive() {
            return;
        }
        let Some((_, magic, rank)) = self.spell_rank(skill::BLACK_SPOT_ID) else {
            return;
        };
        if !guaranteed && !magic.held(self.hands()) {
            return;
        }
        let (chance, secs) = (rank.percent, rank.step_secs);
        if guaranteed || self.rng.below(100) < chance {
            self.monsters[monster].black_spot_until = now + f64::from(secs) * 1000.0;
        }
    }

    fn peer(&self, id: u32) -> Option<&online::Peer> {
        self.online.peers.iter().find(|p| p.id == id)
    }

    fn pvp(&self) -> bool {
        !self.world.id.get().peaceful
    }

    /// Whether the hero's attacks may hit `peer`: where heroes fight, as its PK mode lets it.
    fn may_attack(&self, peer: &online::Peer) -> bool {
        self.pvp()
            && rules::pk::may_attack(
                self.hero.pk_mode,
                self.ui.teammate(peer.id),
                peer.hero.infamy,
            )
    }

    fn target_alive(&self, target: Target) -> bool {
        match target {
            Target::Monster(i) => self.monsters[i].alive(),
            Target::Peer(id) => self.peer(id).is_some_and(|p| !p.hero.dead()),
        }
    }

    fn target_cell(&self, target: Target) -> Option<IVec2> {
        match target {
            Target::Monster(i) => Some(self.monsters[i].cell),
            Target::Peer(id) => self.peer(id).map(|p| {
                p.hero
                    .displaced()
                    .then(|| p.hero.jump_dest())
                    .flatten()
                    .unwrap_or(p.hero.cell)
            }),
        }
    }

    /// The foe under a world point that the hero may attack, guards if `meant`.
    fn hostile_at(&self, p: Vec2, meant: bool) -> Option<Target> {
        let hostile = |u| match u {
            Unit::Peer(i) => {
                let peer = &self.online.peers[i];
                (!peer.hero.dead() && self.may_attack(peer)).then_some(Target::Peer(peer.id))
            }
            Unit::Monster(i) => self
                .may_attack_monster(&self.monsters[i], meant)
                .then_some(Target::Monster(i)),
            Unit::Hero | Unit::Npc(_) => None,
        };
        self.unit_at(p, |u| hostile(u).is_some()).and_then(hostile)
    }

    /// Whether the hero may attack `m`, a guard if `meant` or already after it.
    fn may_attack_monster(&self, m: &Monster, meant: bool) -> bool {
        let meant = meant || self.online.chasers.contains(&m.id);
        rules::pk::may_attack_monster(self.hero.pk_mode, m.kind.guard, meant)
    }

    fn hostiles(&self) -> impl Iterator<Item = (Target, IVec2, Vec2)> + '_ {
        self.monsters
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive() && self.may_attack_monster(m, self.spell_guards))
            .map(|(i, m)| (Target::Monster(i), m.cell, m.pos))
            .chain(
                self.online
                    .peers
                    .iter()
                    .filter(|p| !p.hero.dead() && self.may_attack(p))
                    .map(|p| (Target::Peer(p.id), p.hero.cell, p.hero.pos)),
            )
    }

    fn around(
        &self,
        centre: IVec2,
        reach: i32,
        limit: usize,
        except: Option<Target>,
    ) -> Vec<Target> {
        rules::geo::around(
            self.hostiles().map(|(t, cell, _)| (t, cell)),
            centre,
            reach,
            limit,
            except,
        )
    }

    /// Walks cell-by-cell from `from` along `dir` up to `steps` cells, stopping before blocked ground.
    fn walkable_line(&self, from: IVec2, dir: Vec2, steps: i32) -> IVec2 {
        rules::geo::walkable_line(from, dir, steps, |cell| self.world.walkable(cell))
    }

    /// Those in the line `reach` cells long from `from` toward `at`, as they are drawn,
    /// nearest first, with how far along.
    fn in_line(&self, from: Vec2, at: IVec2, reach: f32, width: f32) -> Vec<(Target, f32)> {
        let dir = (at.as_vec2() - from).normalize_or_zero();
        let spans = self.hostiles().map(|(t, _, pos)| {
            let at = self.world.cell_at(pos);
            (t, at, at)
        });
        rules::geo::in_line(spans, from, dir, reach, width)
    }

    /// What it reaches with a blow, with the tree's reach or, shooting, its range.
    fn attack_range(&self, bow: Option<u32>, ammo: Option<Stack>) -> i32 {
        let ammo = bow.and(ammo).map(|s| s.id);
        rules::gear::attack_range(self.ui.inv.worn(Gear::Right), ammo)
            + self.hero.tree.reach(self.ui.worn_items(), ammo.is_some())
    }

    fn bow(&self) -> Option<u32> {
        self.ui.inv.bow()
    }

    /// A throwing knife in either hand.
    fn knife(&self) -> Option<u32> {
        self.ui.inv.knife()
    }

    fn hero_look(&self) -> Look {
        rules::hero::effective_look(
            &self.ui.inv,
            self.hero.body,
            self.hero.hair,
            self.hero.ghost,
            self.status.shadow,
            self.hero.mounted,
        )
    }

    fn refresh_model(&mut self) {
        self.sync_steed();
        match Model::load(&self.vfs, &self.db, &self.hero_look()) {
            Ok(model) => self.model = model,
            Err(err) => eprintln!("hero appearance: {err:#}"),
        }
        match Model::load(
            &self.vfs,
            &self.db,
            &rules::hero::look(&self.ui.inv.alternate(), self.hero.body, self.hero.hair),
        ) {
            Ok(model) => self.alt_model = model,
            Err(err) => eprintln!("alternate set appearance: {err:#}"),
        }
    }

    fn refresh_shadow(&mut self) {
        if self.status.shadow && self.knife().is_none() {
            self.status.leave_shadow();
            self.hero.flurry_until = 0.0;
        }
        let look = self.hero_look();
        if self.model.armor() != look.armor || self.model.look() != look.body {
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
        let blackbeard = (self.continued_xp(now) == Some(skill::BLACKBEARDS_RAGE_ID))
            .then(|| self.spell_rank(skill::BLACKBEARDS_RAGE_ID))
            .flatten()
            .filter(|&(skill, magic, _)| self.can_cast(skill, magic))
            .map(|(_, _, rank)| rank.distance);
        let range = if let Some((reach, _)) = self.fatal_strike(now) {
            reach
        } else if let Some(reach) = blackbeard {
            reach
        } else if let Some(knife) = self.shooter().filter(|&id| !is_bow(id)) {
            self.attack_range(
                Some(knife),
                Some(Stack {
                    id: knife,
                    amount: 1,
                }),
            )
        } else if let Some(bow) = self.bow() {
            let Some(ammo) = self.ui.available_arrows(&self.hero) else {
                return false;
            };
            self.attack_range(Some(bow), Some(ammo))
        } else {
            self.attack_range(None, None).max(MELEE_TARGET_RANGE)
        };
        let Some((i, _)) = self
            .monsters
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive() && self.may_attack_monster(m, self.meant_guards))
            .filter_map(|(i, m)| {
                let gap = m.cell - self.hero.cell;
                (gap.abs().max_element() <= range).then_some((i, gap.length_squared()))
            })
            .min_by_key(|&(_, distance)| distance)
        else {
            return false;
        };
        self.hero.halt();
        self.hero.stop_gesture(now);
        if blackbeard.is_some() {
            self.target = None;
            self.foe = None;
            self.pickup = None;
            self.spell = Some((skill::BLACKBEARDS_RAGE_ID, Aim::Role(Target::Monster(i))));
            return true;
        }
        self.target = Some(i);
        self.foe = None;
        self.spell = None;
        self.pickup = None;
        true
    }

    /// Active Continued XP skill (`CHero::GetContinuedXpId`): Cannon Barrage or Blackbeard's Rage.
    fn continued_xp(&self, now: f64) -> Option<u32> {
        self.status.continued_xp(now)
    }

    fn xp_castable(&self, id: u32, magic: &skill::Magic, now: f64) -> bool {
        magic.tab != skill::Tab::Xp || self.hero.xp_ready(now) || self.continued_xp(now) == Some(id)
    }

    /// A right click: an item's use over the windows, or the active Continued XP skill on the world.
    fn right_click(&mut self, p: Vec2, now: f64) {
        if std::mem::take(&mut self.ui.picking_view) {
            return;
        }
        let hit = self.ui.use_item(&self.hero);
        if hit != Hit::Missed {
            self.hit(hit, p, now);
        } else if self.ui.gifts.picking.take().is_some() {
        } else if let Some(id) = self.continued_xp(now) {
            self.aim_spell(id, p, now);
        }
    }

    fn aim_spell(&mut self, id: u32, p: Vec2, now: f64) -> bool {
        if self.hero.dead()
            || self.hero.vortex(now)
            || (matches!(id, skill::FATAL_STRIKE | skill::SHURIKEN_VORTEX) && self.hero.flying(now))
        {
            return false;
        }
        if RAISING.contains(&id) || id == skill::SOUL_SHACKLE {
            return self
                .peer_at(p)
                .is_some_and(|i| self.on_the_dead(id, i, now));
        }
        let Some((skill, magic, rank)) = self.spell_rank(id) else {
            return false;
        };
        if !self.can_cast(skill, magic)
            || !self.xp_castable(id, magic, now)
            || self.hero.mp < rank.mana
            || self.status.held(now)
            || now < self.cooldowns.get(&id).copied().unwrap_or(0.0)
        {
            return false;
        }
        let friendly = || self.peer_at(p).map(|i| &self.online.peers[i]);
        let meant = self.ctrl;
        let aim = match magic.sort {
            skill::HEAL if magic.target & 2 != 0 => Aim::Hero,
            skill::HEAL => friendly()
                .filter(|p| !p.hero.dead())
                .map_or(Aim::Hero, |p| Aim::Role(Target::Peer(p.id))),
            skill::TRANQUILITY => friendly().map_or(Aim::Hero, |p| Aim::Role(Target::Peer(p.id))),
            skill::SPARK
            | skill::ROAR_SORT
            | skill::COUNTER_KILL
            | skill::FLURRY
            | skill::MEDITATE
            | skill::VORTEX
            | skill::SERENITY
            | skill::COMPASSION
            | skill::AURA
            | skill::SHIELD_BLOCK
            | skill::OBLIVION
            | skill::WHIRLWIND_KICK
            | skill::DEFENDER
            | skill::CLONE
            | skill::WARCRY_SORT => Aim::Hero,
            skill::SPOOK_SORT => {
                let Some(peer) = friendly().filter(|p| !p.hero.dead()) else {
                    return false;
                };
                Aim::Role(Target::Peer(peer.id))
            }
            sort if sort == skill::DISPEL || (sort == skill::STATUS && skill::for_friends(id)) => {
                friendly()
                    .filter(|p| !p.hero.dead())
                    .map_or(Aim::Hero, |p| Aim::Role(Target::Peer(p.id)))
            }
            skill::DISPEL_FLY | skill::STATUS
                if id == skill::POISON_STAR || id == skill::ARCHER_BANE =>
            {
                let Some(target @ Target::Peer(_)) = self.hostile_at(p, meant) else {
                    return false;
                };
                Aim::Role(target)
            }
            skill::STATUS if magic.target == 0 => match self.hostile_at(p, meant) {
                Some(target) => Aim::Role(target),
                None => return false,
            },
            skill::STATUS => Aim::Hero,
            sort if is_line(sort) => {
                if self.world.tile(self.world.world_to_cell(p)).is_none() {
                    return false;
                }
                // A role is aimed at as it is when cast; the ground from where the hero lands.
                match self.hostile_at(p, meant) {
                    Some(target) => Aim::Role(target),
                    None => match self.far_cell(self.hero.landing(), p) {
                        Some(cell) => Aim::Cell(cell),
                        None => return false,
                    },
                }
            }
            skill::WAVE | skill::KRAKENS_REVENGE | skill::BLADE_TEMPEST => {
                if let Some(target) = self.hostile_at(p, meant) {
                    Aim::Role(target)
                } else {
                    let cell = self.world.world_to_cell(p);
                    if self.world.tile(cell).is_none() {
                        return false;
                    }
                    Aim::Cell(cell)
                }
            }
            skill::FAN
            | skill::FOG
            | skill::STORM
            | skill::CHARGING_VORTEX
            | skill::SCURVY_BOMB
            | skill::GALE_BOMB
            | skill::DRAGON_WHIRL
            | skill::CANNON_BARRAGE => {
                let ground = self.world.world_to_cell(p);
                let cell = match magic.sort {
                    skill::FAN => self
                        .hostile_at(p, meant)
                        .and_then(|target| self.target_cell(target))
                        .unwrap_or(ground),
                    _ => ground,
                };
                if self.world.tile(cell).is_none() {
                    return false;
                }
                Aim::Cell(cell)
            }
            skill::AREA if magic.target & skill::AT_CELL != 0 => {
                Aim::Cell(self.world.world_to_cell(p))
            }
            skill::AREA => Aim::Hero,
            skill::ATTACK
            | skill::SHADE
            | skill::DISPEL_FLY
            | skill::DASH_HIT
            | skill::MORTAL_DRAG
            | skill::STAR_ARROW
            | skill::CRIPPLING_PALM
            | skill::BLACKBEARDS_RAGE => match self.hostile_at(p, meant) {
                Some(target) => Aim::Role(target),
                None => return false,
            },
            _ => return false,
        };
        self.landing_action = None;
        self.pickup = None;
        self.spell = Some((id, aim));
        self.spell_guards = meant;
        self.spell_look = (id == skill::BLOODY_SCYTHE && p != self.hero.pos).then_some(p);
        true
    }

    /// Revive, Pray or Soul Shackle on a dead hero within the spell's reach; the
    /// shackle only where heroes may fight.
    fn on_the_dead(&mut self, id: u32, peer: usize, now: f64) -> bool {
        let target = &self.online.peers[peer];
        if self.hero.dead() || !target.hero.dead() {
            return false;
        }
        let Some((skill, magic, rank)) = self.spell_rank(id) else {
            return false;
        };
        let (mana, reach, action, root, cooldown) = (
            rank.mana,
            rank.distance,
            rank.art.action,
            skill::root_ms(id, magic.sort, magic.represent, rank.numbers),
            rank.cooldown,
        );
        let shackle = id == skill::SOUL_SHACKLE;
        if shackle && !self.may_attack(target) {
            return false;
        }
        if !self.can_cast(skill, magic)
            || now < self.next_cast
            || self.status.held(now)
            || now < self.cooldowns.get(&id).copied().unwrap_or(0.0)
            || (magic.tab == skill::Tab::Xp && !self.hero.xp_ready(now))
            || self.hero.mp < mana
            || self.hero.busy()
        {
            return false;
        }
        let xp = magic.tab == skill::Tab::Xp;
        let (hero, pos, cell) = (target.id, target.hero.pos, target.hero.cell);
        if (cell - self.hero.cell).abs().max_element() > reach {
            return false;
        }
        self.hero.mp -= mana;
        if xp {
            self.hero.consume_xp(now);
        }
        self.hero
            .cast(now, pos, action, root, &self.vfs, &self.db, &mut self.model);
        if shackle {
            self.hit_fx.push((None, SHACKLE_CAST.into(), now));
        }
        self.chanted(now, root);
        self.cooldowns.insert(id, now + cooldown);
        self.ui.cast(id, now, self.next_cast.max(now + cooldown));
        self.send_cast(id, net::Aim::Role(net::Target::Hero(hero)));
        true
    }

    /// A spell cast at `now`, holding the hero for `root` ms.
    fn chanted(&mut self, now: f64, root: f64) {
        self.next_cast = now + root.max(skill::SWING_MS);
        self.next_swing = self.next_swing.max(now + root);
    }

    fn can_cast(&self, known: skill::Skill, magic: &skill::Magic) -> bool {
        // Passive skills trigger automatically on attacks/hits, never manually cast.
        if magic.passive() || (self.world.id.key() == "market" && !magic.market) {
            return false;
        }
        if matches!(magic.sort, skill::SPOOK_SORT | skill::WARCRY_SORT) {
            return self.hero.mounted;
        }
        let arrows = if magic.weapon == 500 {
            skill::arrows_per_cast(magic.represent, known.level)
        } else {
            0
        };
        let form = match magic.needs_status {
            skill::SHADOW => self.status.shadow,
            _ => !(self.status.shadow && magic.weapon == 500),
        };
        form && magic.held(self.hands())
            && (arrows == 0
                || self
                    .ui
                    .available_arrows(&self.hero)
                    .is_some_and(|stack| stack.amount >= arrows))
    }

    fn hands(&self) -> impl Iterator<Item = u32> + use<> {
        self.ui.inv.hands()
    }

    /// The hero's spell and its level's numbers.
    fn spell_rank(&self, id: u32) -> Option<(skill::Skill, &skill::Magic, &skill::Rank)> {
        let skill = *self.hero.skills.iter().find(|s| s.id == id)?;
        let magic = self.ui.magics.get(&id)?;
        Some((skill, magic, magic.ranks.get(skill.level)?))
    }

    /// The exact way from `from` to a world point, as a far cell.
    fn far_cell(&self, from: IVec2, toward: Vec2) -> Option<IVec2> {
        let dir = (self.world.cell_at(toward) - from.as_vec2()).normalize_or_zero();
        (dir != Vec2::ZERO).then(|| from + (dir * AIM_CELLS).round().as_ivec2())
    }

    fn aim_cell(&self, aim: Aim) -> Option<IVec2> {
        match aim {
            Aim::Role(target) => self.target_cell(target),
            Aim::Cell(cell) => Some(cell),
            Aim::Hero => Some(self.hero.cell),
        }
    }

    fn aim_valid(&self, aim: Aim) -> bool {
        match aim {
            Aim::Role(Target::Peer(id))
                if self
                    .spell
                    .is_some_and(|(id, _)| id == skill::TRANQUILITY_ID) =>
            {
                self.peer(id).is_some()
            }
            Aim::Role(target) => self.target_alive(target),
            Aim::Cell(_) | Aim::Hero => true,
        }
    }

    fn blow(&mut self, mut share: u32, target: Target, now: f64) -> u32 {
        let s = self.hero.stats(self.ui.worn_items());
        if let Some((charge, until)) = self.status.charged.take()
            && now < until
        {
            share += charge - 100;
        }
        let mut damage = self.rng.range(s.min_attack, s.max_attack) as u64 * u64::from(share) / 100;
        if let Some((xp, _)) = self.status.xp_buff.filter(|&(_, until)| now < until) {
            let xp = match (target, self.status.active_xp.map(|xp| xp.id)) {
                (Target::Peer(_), Some(skill::SUPERMAN)) => 190,
                _ => xp,
            };
            damage = damage * u64::from(xp) / 100;
        }
        let crit = self
            .status
            .aura
            .filter(|&id| id == skill::TYRANT_AURA)
            .and_then(|id| self.spell_rank(id))
            .map_or(0, |(_, _, rank)| rank.power);
        if crit > 0 && self.rng.below(100) < crit {
            damage = damage * 3 / 2;
        }
        damage.max(1) as u32
    }

    fn in_fan(&self, origin: IVec2, aim: IVec2, reach: i32, half: f32) -> Vec<Target> {
        rules::geo::in_fan(
            self.hostiles().map(|(t, cell, _)| (t, cell)),
            origin,
            aim,
            reach,
            half,
        )
    }

    /// Casts the chosen spell once its aim is within reach, the hero free and the spell cool.
    fn cast_spell(&mut self, now: f64) {
        let Some((id, mut aim)) = self.spell else {
            return;
        };
        if let Aim::Role(target) = aim
            && self
                .spell_rank(id)
                .is_some_and(|(_, magic, _)| is_line(magic.sort))
        {
            let far = target
                .point(&self.monsters, &self.online.peers)
                .and_then(|(pos, _)| self.far_cell(self.hero.cell, pos));
            let Some(cell) = far else {
                self.spell = None;
                return;
            };
            aim = Aim::Cell(cell);
        }
        let (Some(cell), Some((skill, magic, rank))) = (self.aim_cell(aim), self.spell_rank(id))
        else {
            self.spell = None;
            return;
        };
        if !self.aim_valid(aim) || !self.can_cast(skill, magic) || !self.xp_castable(id, magic, now)
        {
            self.spell = None;
            return;
        }
        let art = &rank.art;
        let Some((to, _)) = aim.point(&self.world, &self.hero, &self.monsters, &self.online.peers)
        else {
            return;
        };
        let flight = art.flight_ms(magic.represent, to.distance(self.hero.pos));
        let (mut action, mut cooldown) = (art.action, art.cooldown);
        let mut root = skill::root_ms(id, magic.sort, magic.represent, rank.numbers);
        if magic.sort == skill::VORTEX {
            action = 0;
        }
        if id == skill::WHIRLWIND_KICK_ID {
            cooldown = cooldown.max(1500.0);
        }
        let (reach, mana, share) = (rank.distance, rank.mana, rank.weapon_share().unwrap_or(100));
        let (skill_level, range, times, step_secs) =
            (skill.level, rank.range, rank.times, rank.step_secs);
        let (impact, wound) = skill::impact(id, magic.sort, rank.numbers, flight);
        let is_xp = magic.tab == skill::Tab::Xp;
        let duration = (rank.step_secs as f64 * 1000.0).max(if is_xp { 20_000.0 } else { 0.0 });
        let (represent, sort, weapon) = (magic.represent, magic.sort, magic.weapon);
        let direction_only = skill::directional(sort);
        let airborne_throw = id == skill::MORTAL_WOUND && self.hero.airborne();
        let airborne_dash = (sort == skill::BLADE_TEMPEST && !self.hero.mounted)
            .then(|| self.hero.below(&self.world))
            .flatten();
        let origin_cell = if airborne_throw {
            self.hero.visual_cell(&self.world)
        } else {
            self.hero.cell
        };
        let moving_cast = skill::casts_while_moving(id);
        let busy = if moving_cast {
            self.hero.busy_in_place()
        } else {
            self.hero.busy()
        };
        if (!direction_only && (cell - origin_cell).abs().max_element() > reach)
            || (busy && !airborne_throw && airborne_dash.is_none())
            || now < self.next_cast
            || self.status.held(now)
            || now < self.cooldowns.get(&id).copied().unwrap_or(0.0)
        {
            return;
        }
        let sound = art.caster_sound.clone();
        let release_sound = art.sound.clone();
        let attacker_fx = art.caster_effect.clone();
        self.spell = None;
        let cast_to = self
            .spell_look
            .take()
            .filter(|_| id == skill::BLOODY_SCYTHE)
            .unwrap_or(to);
        if matches!(sort, skill::SPOOK_SORT | skill::WARCRY_SORT) {
            if !self.hero.mounted {
                return;
            }
            let Some(net_aim) = (match aim {
                Aim::Hero => Some(net::Aim::Me),
                Aim::Role(target) => self.net_target(target).map(net::Aim::Role),
                Aim::Cell(_) => None,
            }) else {
                return;
            };
            self.send_cast(id, net_aim);
            // CHero::TryBrowbeatAll / CHero::BrowbeatSingle play emotion 701 (0x2bd) and "ride_suck".
            self.hero
                .cast(now, to, 701, root, &self.vfs, &self.db, &mut self.model);
            self.chanted(now, root);
            let fx = if !attacker_fx.is_empty() {
                attacker_fx
            } else {
                "ride_suck".to_string()
            };
            self.hit_fx.push((None, fx, now));
            self.sound.play(
                &self.vfs,
                if !release_sound.is_empty() {
                    &release_sound
                } else {
                    &sound
                },
            );
            self.ui.cast(id, now, self.next_cast.max(now + cooldown));
            self.cooldowns.insert(id, now + cooldown);
            return;
        }
        if self.hero.mp < mana {
            return;
        }
        if (skill::dismounts_on_cast(id, sort) || self.ui.inv.crop().is_none()) && self.hero.mounted
        {
            self.steed_leaves(now);
            self.hero.mounted = false;
            self.hero.begin_dismount_hop(now);
            self.hero.clear_mount_state();
            let until = now + rules::gear::RIDING_COOLDOWN_MS;
            self.cooldowns.insert(skill::RIDING_ID, until);
            self.ui.cast(skill::RIDING_ID, now, until);
            self.refresh_model();
        }
        let ranged = matches!(represent, skill::VOLLEY | skill::FAN_ARROWS);
        let mut shots = match (represent, aim.target()) {
            (skill::VOLLEY, Some(target)) => vec![target; skill::volley_shots(skill_level)],
            (skill::FAN_ARROWS, _) if sort == skill::FAN => {
                self.in_fan(self.hero.cell, cell, reach, 120.0)
            }
            _ => Vec::new(),
        };
        let quiver = match weapon {
            _ if !ranged => None,
            rules::gear::KNIFE => self.knife().map(|id| {
                (
                    id,
                    Stack {
                        id,
                        amount: u32::MAX,
                    },
                )
            }),
            _ => self.bow().zip(self.ui.ready_arrows(&self.hero)),
        };
        if ranged {
            let Some((_, ammo)) = quiver else { return };
            if represent == skill::FAN_ARROWS {
                shots.truncate(ammo.amount as usize);
            }
        }
        if represent == skill::STAR_SHOT {
            if self.ui.ready_arrows(&self.hero).is_none() {
                return;
            }
            self.ui.inv.spend_arrow();
        }
        let net_aim = match aim {
            Aim::Hero => Some(net::Aim::Me),
            Aim::Cell(cell) => Some(net::Aim::Cell(cell.to_array())),
            Aim::Role(target) => self.net_target(target).map(net::Aim::Role),
        };
        if let Some(cell) = airborne_dash {
            self.send_cut_jump(cell);
            self.hero.cut_jump(cell, now);
        }
        if let Some(net_aim) = net_aim {
            self.send_cast(id, net_aim);
        }
        self.hero.mp -= mana;
        let continued = self.continued_xp(now) == Some(id);
        if is_xp && !continued {
            self.hero.consume_xp(now);
            self.armed_xp = None;
        }
        let xp_total = match (id, sort) {
            (_, skill::CANNON_BARRAGE | skill::BLACKBEARDS_RAGE) if !continued => Some(duration),
            (_, skill::FLURRY) => {
                self.hero.flurry_until = now + duration;
                Some(duration)
            }
            (_, skill::OBLIVION) => {
                (self.hero.haste_until, self.hero.haste_scale) = (now + duration, 1.5);
                self.status.xp_buff = Some((200, now + duration));
                (
                    self.oblivion_start,
                    self.status.oblivion_until,
                    self.status.oblivion_beads,
                ) = (now, now + duration, 0);
                (self.oblivion_last_bead, self.oblivion_fade) = (0.0, 0.0);
                self.sound.play(&self.vfs, "sound/wuseng-ballline.wav");
                Some(duration)
            }
            (skill::CYCLONE | skill::SUPER_CYCLONE, _) => {
                (self.hero.haste_until, self.hero.haste_scale) = (now + duration, 2.0);
                Some(duration)
            }
            // Superman: 10x physical damage on monsters while XP status lasts.
            (skill::SUPERMAN, _) => {
                self.status.xp_buff = Some((1000, now + duration));
                Some(duration)
            }
            (skill::FATAL_STRIKE, _) => {
                (
                    self.status.fatal_strike_until,
                    self.fatal_kills,
                    self.fatal_fade,
                ) = (now + duration, 0, 0.0);
                Some(duration)
            }
            (skill::ELEMENTARY_FLY | skill::FLY, _) => {
                let fly_ms = duration.max(40_000.0);
                self.hero.fly_until = now + fly_ms;
                is_xp.then_some(fly_ms)
            }
            (skill::ACCURACY, _) => Some(duration),
            (skill::SHIELD | skill::IRON_SHIRT, _) => {
                self.status.xp_defense = Some((share, now + duration));
                Some(duration)
            }
            (_, skill::VORTEX) => {
                let vortex_ms = f64::from(times.max(1)) * (f64::from(step_secs.max(1)) * 1000.0);
                self.hero.stop_gesture(now);
                self.hero.vortex_until = now + vortex_ms;
                self.hit_fx.push((None, "cyclonehand".into(), now));
                Some(vortex_ms)
            }
            _ => None,
        };
        if let Some(total) = xp_total {
            self.status.active_xp = Some(ActiveXp::new(id, now, total));
        }
        self.cooldowns.insert(id, now + cooldown);
        if id == skill::DEFENSIVE_STANCE
            && self
                .hero
                .defensive_stance
                .take()
                .is_some_and(|(_, until)| now < until)
        {
            return;
        }

        // Compute dash/drag destination before moving hero.
        let hero_start_pos = self.hero.pos;
        let hero_start_lift = self.hero.lift();
        let mut dest = None;
        // A moving BloodyScythe faces the cursor without turning the hero, so take its aim now.
        let look = (id == skill::BLOODY_SCYTHE && cast_to != self.hero.pos)
            .then(|| role::facing(cast_to - self.hero.pos));
        let ms = if matches!(sort, skill::BLADE_TEMPEST | skill::DRAGON_WHIRL) {
            let dash = self.world.dash(sort, self.hero.cell, cell);
            dest = Some(dash.0);
            let ms = self
                .hero
                .dash(now, to, dash, action, &self.vfs, &self.db, &mut self.model);
            root = root.max(f64::from(ms));
            ms
        } else if moving_cast && self.hero.is_moving() {
            if action > 0 {
                self.hero
                    .cast_overlay(now, action, &self.vfs, &self.db, &mut self.model)
            } else {
                0.0
            }
        } else if action > 0 {
            self.hero
                .cast(now, cast_to, action, root, &self.vfs, &self.db, &mut self.model)
        } else {
            0.0
        };
        // Read the facing only after cast/dash has turned the hero toward the aim; read before,
        // it is the last cast's direction and the effect plays the wrong way.
        let cast_facing = look.unwrap_or_else(|| self.hero.facing());
        if sort == skill::MORTAL_DRAG {
            // Swing target up to 6 paces behind the Ninja.
            let back = (self.hero.cell - cell).as_vec2();
            dest = Some(self.walkable_line(self.hero.cell, back, 6));
        }

        self.chanted(now, root);
        if action > 0 {
            self.sound.action(&self.vfs, 3, self.model.stance(), action);
        }
        self.sound.play(
            &self.vfs,
            if sort == skill::VORTEX {
                "sound/stormbegin.wav"
            } else {
                &sound
            },
        );
        self.ui.cast(id, now, self.next_cast.max(now + cooldown));

        let land = now + impact;
        let mut arrows = Vec::new();
        if let Some((bow, quiver)) = quiver {
            let volley = represent == skill::VOLLEY;
            // A volley shares one blow; a fan's arrows each strike their own.
            let whole = shots
                .first()
                .filter(|_| volley)
                .map_or(0, |&target| self.blow(share, target, now));
            let count = shots.len();
            let knife = weapon == rules::gear::KNIFE;
            let art = self.effects.arrow(bow, quiver.id);
            for (k, &target) in shots.iter().enumerate() {
                let damage = match volley {
                    true => whole / count as u32 + if k == 0 { whole % count as u32 } else { 0 },
                    false => self.blow(share, target, now),
                };
                let draw = if id == skill::MORTAL_WOUND {
                    if airborne_throw { 0.0 } else { skill::THROW_MS }
                } else {
                    skill::DRAW_MS
                };
                let release = now
                    + draw
                    + if volley {
                        k as f64 * skill::VOLLEY_GAP_MS
                    } else {
                        0.0
                    };
                let origin = self.projectile_origin(now + draw.min(ms as f64), knife, action);
                arrows.push(Arrow {
                    target,
                    damage: damage.max(1),
                    art: art.clone(),
                    from: self.hero.pos,
                    origin,
                    release,
                    launched: false,
                    knife,
                    action,
                });
            }
            let spent = if represent == skill::FAN_ARROWS {
                count as u32
            } else {
                skill::arrows_per_cast(represent, skill_level)
            };
            if volley && !knife {
                self.loose_held(u32::MAX);
                self.held_arrows = Some(Stack {
                    id: quiver.id,
                    amount: spent,
                });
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
            let rank_idx = skill_level.min(4);
            let count = [3, 3, 4, 4, 5][rank_idx];
            let monster_share = [40, 44, 48, 54, 60][rank_idx];
            self.chain_bolts(id, skill_level, first, monster_share, range, count, now);
            return;
        }

        let pulses = match (id, sort) {
            (skill::TWOFOLD, _) => 2,
            (_, skill::DANCE) => times.max(1),
            (_, skill::STORM) => skill::STORM_PULSES,
            (_, skill::VORTEX) => times.max(1),
            _ => 1,
        };
        self.casts.push(Cast {
            replay: None,
            missed: false,
            id,
            level: skill_level,
            aim,
            from: hero_start_pos,
            lift: hero_start_lift,
            facing: cast_facing,
            start: now,
            flight,
            land,
            wound: land + wound,
            front: -1.0,
            targets: ranged.then(Vec::new),
            wounded: false,
            arrows,
            struck: Vec::new(),
            damage: None,
            pulses,
            pulse_at: if sort == skill::VORTEX {
                f64::INFINITY
            } else {
                now
            },
            dest,
            dragged: false,
            line: Vec::new(),
        });
    }

    /// Representation 109 (Blackbeard's Rage): chains shots from hero through `first` and up to `count - 1` nearby targets.
    #[allow(clippy::too_many_arguments)]
    fn chain_bolts(
        &mut self,
        id: u32,
        level: usize,
        first: Target,
        share: u32,
        reach: i32,
        count: usize,
        now: f64,
    ) {
        let Some(centre) = self.target_cell(first) else {
            return;
        };
        let mut chain = vec![first];
        chain.extend(self.around(centre, reach, count.saturating_sub(1), Some(first)));
        let mut from = self.hero.pos;
        let mut lift = self.hero.lift();
        let mut start = now;
        for target in chain {
            let Some((pos, height)) = target.point(&self.monsters, &self.online.peers) else {
                continue;
            };
            let delta = pos - from;
            let flight = self.ui.magics[&id].ranks[level]
                .art
                .flight_ms(skill::LIGHT_CHAIN, delta.length());
            let share = if matches!(target, Target::Peer(_)) {
                [20, 22, 24, 27, 30][level.min(4)]
            } else {
                share
            };
            let damage = self.blow(share, target, now);
            self.casts.push(Cast::bolt(
                id, level, target, from, lift, delta, start, flight, damage,
            ));
            from = pos;
            lift = height;
            start += flight;
        }
    }

    /// Representation 109 starts each trace at the previous target after the last trace lands.
    fn spark(&mut self, hit: Target, damage: u32, now: f64) {
        let Some(id) = self.status.spark else { return };
        let Some((skill, magic, rank)) = self.spell_rank(id) else {
            return;
        };
        let (chance, reach, count) = (rank.percent, rank.range, rank.times as usize);
        let represent = magic.represent;
        let Some(centre) = self.target_cell(hit) else {
            return;
        };
        let near = self.around(centre, reach, count, Some(hit));
        if self.rng.below(100) >= chance {
            return;
        }
        let art = &self.ui.magics[&id].ranks[skill.level].art;
        let mut source = hit;
        let mut start = now;
        let mut damage = damage as u64;
        for target in near {
            let Some((from, lift)) = source.point(&self.monsters, &self.online.peers) else {
                break;
            };
            let Some((pos, _)) = target.point(&self.monsters, &self.online.peers) else {
                continue;
            };
            let delta = pos - from;
            let flight = art.flight_ms(represent, delta.length());
            damage = (damage * 80 / 100).max(1);
            self.casts.push(Cast::bolt(
                id,
                skill.level,
                target,
                from,
                lift,
                delta,
                start,
                flight,
                damage as u32,
            ));
            source = target;
            start += flight;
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

    fn projectile_origin(&mut self, at: f64, knife: bool, action: u32) -> Vec2 {
        let pose = self.hero.pose(at, &mut self.model, &self.vfs, &self.db);
        // Dual-knife clip 676/402 throws from the left hand; 401 and 403 throw from the right.
        let left = !knife
            || (self.model.stance() == 676 && action == 402)
            || !self
                .ui
                .inv
                .worn(Gear::Right)
                .is_some_and(|id| id / 1000 == rules::gear::KNIFE);
        self.model
            .weapon_grip(&pose, left)
            .unwrap_or_else(|| pose.feet - Vec2::new(0.0, pose.lift + 60.0))
    }

    fn expanding_hits(&mut self, c: usize, now: f64, reach: i32, share: u32, wave: bool) {
        let cast = &self.casts[c];
        if cast.wounded {
            return;
        }
        let art = &self.ui.magics[&cast.id].ranks[cast.level].art;
        let age = cast.ground_age(art, now);
        let front = if wave {
            skill::wave_front(age)
        } else {
            skill::flurry_front(age)
        };
        let back = cast.front;
        if front < 0.0 || (!wave && front <= back) {
            return;
        }
        let from = cast.from;
        let origin = self.world.world_to_cell(from);
        let forward = Vec2::from_angle(-cast.forward_angle().to_radians());
        // Keep the length of a visible blade behind the leading edge for targets stepping in.
        let trailing = if wave && back >= 0.0 {
            back - 48.0
        } else {
            back
        };
        let leading = if wave { front + 24.0 } else { front };
        let hits: Vec<_> = self
            .hostiles()
            .filter(|&(hit, cell, pos)| {
                let delta = (pos - from) * Vec2::new(1.0, 2.0);
                let distance = delta.length();
                (cell - origin).abs().max_element() <= reach
                    && trailing < distance
                    && distance <= leading
                    && (!wave || forward.dot(delta) >= distance * 0.5)
                    && !cast.struck.iter().any(|&(target, _)| target == Some(hit))
            })
            .take(28 - cast.struck.len())
            .map(|(hit, _, _)| hit)
            .collect();
        if back < 0.0 {
            self.sound.impact(&self.vfs, &art.sound, now);
        }
        self.casts[c].front = front;
        for target in hits {
            let damage = self.blow(share, target, now);
            if let Target::Monster(i) = target {
                self.hit_monster(i, damage, Some(from), now);
            }
            self.casts[c].struck.push((Some(target), now));
        }
        // The far corner of a square of tiles is 64 world pixels per tile away.
        let reach = 64.0 * reach as f32;
        if (wave && age >= skill::WAVE_MS) || (!wave && front >= reach.min(skill::FLURRY_RADIUS)) {
            self.casts[c].wounded = true;
            self.casts[c].wound = now;
        }
    }

    /// Shuriken Vortex (`6010`): each pulse stops the hero (`ActOfAttacker=913` under forced `912`
    /// spin) while the shuriken ring goes out, striking targets as it reaches them.
    fn vortex_hits(&mut self, c: usize, now: f64, reach: i32, share: u32, gap: f64) {
        if self.casts[c].wounded {
            return;
        }
        if self.casts[c].front < 0.0 {
            if now < self.casts[c].land {
                return;
            }
            if !self.hero.vortex(now) {
                self.casts[c].wounded = true;
                self.casts[c].wound = now;
                return;
            }
            if now >= self.casts[c].land + gap {
                let missed = ((now - self.casts[c].land) / gap) as u32;
                let cast = &mut self.casts[c];
                if missed >= cast.pulses {
                    cast.wounded = true;
                    cast.wound = now;
                    return;
                }
                cast.pulses -= missed;
                let skipped = f64::from(missed) * gap;
                cast.land += skipped;
                cast.wound += skipped;
                if cast.land >= self.hero.vortex_until {
                    cast.wounded = true;
                    cast.wound = now;
                    return;
                }
            }
            let (id, level) = (self.casts[c].id, self.casts[c].level);
            let art = &self.ui.magics[&id].ranks[level].art;
            let (action, caster_sound) = (art.action, art.caster_sound.clone());
            let (from, lift) = (self.hero.pos, self.hero.lift());
            let cast = &mut self.casts[c];
            cast.from = from;
            cast.lift = lift;
            cast.pulse_at = now;
            cast.front = 0.0;
            cast.struck.retain(|&(_, at)| now - at < 1500.0);
            self.sound.play(&self.vfs, &caster_sound);
            if action > 0 {
                let onward = self.hero.onward();
                self.hero.cast(
                    now,
                    from,
                    action,
                    skill::VORTEX_MS,
                    &self.vfs,
                    &self.db,
                    &mut self.model,
                );
                if let Some((to, travel)) = onward {
                    self.hero.travel_to(to, travel);
                }
            }
        }
        let pulse_at = self.casts[c].pulse_at;
        let age = now - pulse_at;
        let done = age >= skill::VORTEX_MS;
        let front = if done {
            f32::INFINITY
        } else {
            skill::vortex_front(age)
        };
        let back = self.casts[c].front;
        if front > back {
            let from = self.casts[c].from;
            let origin = self.world.world_to_cell(from);
            let struck_now = self.casts[c]
                .struck
                .iter()
                .filter(|&&(_, at)| at >= pulse_at)
                .count();
            let hits: Vec<_> = self.hostiles()
                .filter(|&(hit, cell, pos)| {
                    !matches!(hit, Target::Peer(id) if self.peer(id).is_some_and(|p| p.hero.flying(now)))
                        && (cell - origin).abs().max_element() <= reach
                        && ((pos - from) * Vec2::new(1.0, 2.0)).length() <= front
                        && !self.casts[c].struck.iter().any(|&(target, at)| target == Some(hit) && at >= pulse_at)
                })
                .take(28usize.saturating_sub(struck_now))
                .map(|(hit, _, _)| hit)
                .collect();
            self.casts[c].front = front;
            for target in hits {
                if let Target::Monster(i) = target {
                    let damage = self.blow(share, target, now);
                    self.hit_monster(i, damage, Some(from), now);
                }
                self.casts[c].struck.push((Some(target), now));
            }
        }
        if done {
            let cast = &mut self.casts[c];
            if cast.pulses > 1 && cast.land + gap < self.hero.vortex_until {
                cast.pulses -= 1;
                cast.land += gap;
                cast.wound += gap;
                cast.front = -1.0;
            } else {
                cast.wounded = true;
                cast.wound = now;
            }
        }
    }

    /// FastBlade (`1045`) and ScentSword (`1046`): strike each in the line as it is cast, right as
    /// the art gets to it: FastBlade's beams erupt from the ground, ScentSword's swords drop first.
    fn line_hits(&mut self, c: usize, now: f64, reach: i32, share: u32) {
        let cast = &self.casts[c];
        if cast.wounded {
            return;
        }
        let Some(aim_c) = self.aim_cell(cast.aim) else {
            self.casts[c].wounded = true;
            self.casts[c].wound = now;
            return;
        };
        let (id, level, from, start) = (cast.id, cast.level, cast.from, cast.start);
        let age = now - start;
        let art = &self.ui.magics[&id].ranks[level].art;
        let cross = self.ui.magics[&id].sort == skill::CROSS;
        let impact_ms = if cross {
            art.trace_delay
        } else {
            skill::LINE_IMPACT_MS
        };
        let start_c = self.world.cell_at(from);
        let dir = (aim_c.as_vec2() - start_c).normalize_or_zero();
        let reach = reach as f32;
        let front = |along: f32| {
            if cross {
                f64::from(rules::geo::screen(dir * along).length()) / skill::CROSS_PIXELS_PER_MS
            } else {
                skill::line_front_ms(along, reach)
            }
        };
        if self.casts[c].targets.is_none() {
            let sound = art.sound.clone();
            self.sound.impact(&self.vfs, &sound, now);
            let width = if cross {
                self.ui.magics[&id].ranks[level].range as f32
            } else {
                skill::LINE_WIDTH
            };
            self.casts[c].line = self.in_line(start_c, aim_c, reach, width);
            self.casts[c].targets = Some(Vec::new());
        }
        let ready: Vec<_> = self.casts[c]
            .line
            .iter()
            .filter(|&&(t, along)| {
                age >= front(along) + impact_ms
                    && !self.casts[c].struck.iter().any(|&(s, _)| s == Some(t))
            })
            .map(|&(t, _)| t)
            .filter(|&t| self.hostiles().any(|(h, ..)| h == t))
            .collect();
        for target in ready {
            let damage = self.blow(share, target, now);
            if let Target::Monster(i) = target {
                self.hit_monster(i, damage, Some(from), now);
            }
            self.casts[c].struck.push((Some(target), now));
        }
        if age >= front(reach) + impact_ms + 50.0 {
            self.casts[c].wounded = true;
            self.casts[c].wound = now;
        }
    }

    fn spells_land(&mut self, now: f64) {
        self.hero.r_weapon_scale = 1.0;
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
                    let rank = &self.ui.magics[&c.id].ranks[c.level];
                    if rank.art.quake > 0 {
                        quake(at - c.start - c.flight, rank.art.shake)
                    } else {
                        0.0
                    }
                })
                .sum()
        };
        // The vertical blur is the view's travel over one 60 Hz frame.
        (self.shake, self.shake_blur) =
            (shake(now), (shake(now) - shake(now - 1000.0 / 60.0)).abs());
        for c in 0..self.casts.len() {
            let cast = &self.casts[c];
            let rank = &self.ui.magics[&cast.id].ranks[cast.level];
            let age = now - cast.start - rank.art.intone_ms - cast.flight;
            if let Some(by) = cast.replay {
                if self.ui.magics[&cast.id].sort == skill::VORTEX {
                    let gap = f64::from(rank.step_secs.max(1)) * 1000.0;
                    let first = gap * 0.5;
                    let total = f64::from(rank.times.max(1)) * gap;
                    if age >= first
                        && age < total
                        && let Some(p) = self.online.peers.iter().find(|p| p.id == by)
                    {
                        let idx = ((age - first) / gap)
                            .floor()
                            .min(f64::from(rank.times.max(1) - 1));
                        let pulse_at = cast.start + first + idx * gap;
                        let cast = &mut self.casts[c];
                        if !cast.pulse_at.is_finite() || pulse_at > cast.pulse_at {
                            cast.from = p.hero.pos;
                            cast.lift = p.hero.lift();
                            cast.pulse_at = pulse_at;
                        }
                    }
                }
                // Arrows not yet released leave from where the archer is now.
                if self.casts[c].arrows.iter().any(|a| now < a.release)
                    && let Some(p) = self.online.peers.iter_mut().find(|p| p.id == by)
                {
                    let pose = p.hero.pose(now, &mut p.model, &self.vfs, &self.db);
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
            let Cast {
                id,
                level,
                aim,
                land,
                wound,
                from,
                start,
                dest,
                dragged,
                ..
            } = self.casts[c];
            let Some(magic) = self.ui.magics.get(&id) else {
                continue;
            };
            let rank = &magic.ranks[level];
            let (sort, power, reach, mut share, status) = (
                magic.sort,
                rank.power,
                rank.range,
                rank.weapon_share(),
                magic.status,
            );
            if sort == skill::DANCE {
                share = Some(skill::dance_share(level, self.casts[c].pulses));
            }
            if id == skill::SUPER_TWOFOLD
                && self.aim_cell(aim).is_some_and(|cell| {
                    (cell - self.world.world_to_cell(from)).abs().max_element() <= 3
                })
            {
                share = Some(rank.close_share);
            }
            if sort == skill::VORTEX {
                let gap = f64::from(rank.step_secs.max(1)) * 1000.0;
                self.vortex_hits(c, now, reach, share.unwrap_or(100), gap);
                continue;
            }
            if matches!(sort, skill::WAVE | skill::FLURRY) {
                // Blistering Wave uses the fan's casting distance plus two tiles.
                let reach = if sort == skill::WAVE {
                    rank.distance + 2
                } else {
                    reach
                };
                self.expanding_hits(c, now, reach, share.unwrap_or(100), sort == skill::WAVE);
                continue;
            }
            if matches!(sort, skill::LINE | skill::CROSS) {
                self.line_hits(
                    c,
                    now,
                    if sort == skill::CROSS {
                        skill::cross_reach(rank.numbers)
                    } else {
                        reach.max(4)
                    },
                    share.unwrap_or(100),
                );
                continue;
            }
            // Mortal Drag (11180): elongate scythe during thrust/swing, hook target at frame 17, drag behind caster by frame 26.
            if sort == skill::MORTAL_DRAG {
                let age = now - start;
                if let Some(target) = aim.target()
                    && let Some(cell) = self.target_cell(target)
                {
                    if (7.0 * 33.0..skill::DRAG_HOOK_MS + skill::DRAG_SWING_MS).contains(&age) {
                        // CMagicEffectHook::ProcessActOfAttacker sets M[3][3] = min(250, 5000 / dist_sq) / 100.
                        let dist_sq = (cell - self.world.world_to_cell(from))
                            .length_squared()
                            .max(1);
                        let pct = (5000 / dist_sq).clamp(40, 250) as f32;
                        self.hero.r_weapon_scale = 100.0 / pct;
                    }
                    if !dragged && age >= skill::DRAG_HOOK_MS {
                        self.casts[c].dragged = true;
                        if let Target::Monster(i) = target
                            && self.monsters[i].alive()
                            && let Some(landing) = dest
                        {
                            self.monsters[i].displace(
                                now,
                                landing,
                                Displacement::Drag,
                                Some(from),
                                &self.vfs,
                                &self.db,
                            );
                        }
                    }
                }
            }
            let rank = &self.ui.magics[&id].ranks[level];
            let turn_target = share.is_some() || !rank.art.trace_effect.is_empty();
            let pulse_delay = rank.art.trace_delay;
            let (chance, secs, times, distance) =
                (rank.percent, rank.step_secs, rank.times, rank.distance);
            let step = f64::from(secs) * 1000.0;
            let sound = rank.art.sound.clone();
            let volley = self.ui.magics[&id].represent == skill::VOLLEY;
            let mut k = 0;
            while k < self.casts[c].arrows.len() {
                let arrow = &self.casts[c].arrows[k];
                if !arrow.launched
                    && now >= arrow.release
                    && (id == skill::MORTAL_WOUND || arrow.from != self.hero.pos)
                {
                    let (knife, act) = (arrow.knife, arrow.action);
                    let origin = self.projectile_origin(now, knife, act);
                    let arrow = &mut self.casts[c].arrows[k];
                    arrow.origin = origin;
                    arrow.from = self.hero.pos;
                    arrow.release = now;
                }
                let target = self.casts[c].arrows[k].target;
                let Some((pos, lift)) = target.point(&self.monsters, &self.online.peers) else {
                    if volley && !self.casts[c].arrows.remove(k).launched {
                        self.loose_held(1);
                    }
                    continue;
                };
                let arrow = &mut self.casts[c].arrows[k];
                if now >= arrow.release && !arrow.launched {
                    arrow.launched = true;
                    if let Some(path) = &arrow.art.sound {
                        self.sound.play(&self.vfs, path);
                    }
                    if volley {
                        self.loose_held(1);
                    }
                }
                let arrow = &self.casts[c].arrows[k];
                if arrow.launched && arrow.flight(arrow_destination(pos, lift), now).1 >= 1.0 {
                    let arrow = self.casts[c].arrows.remove(k);
                    let alive = self.target_alive(arrow.target);
                    if alive && let Target::Monster(i) = arrow.target {
                        self.hit_monster(i, arrow.damage, Some(arrow.from), now);
                    }
                    if !arrow.knife {
                        self.casts[c].struck.push((Some(arrow.target), now));
                    }
                    self.sound.impact(&self.vfs, &sound, now);
                    if arrow.knife && alive {
                        self.spark(arrow.target, arrow.damage, now);
                    }
                    continue;
                }
                k += 1;
            }
            if self.casts[c].targets.is_none() && now >= land {
                let settled = self.casts[c].damage.is_some();
                let direct = || {
                    aim.target()
                        .filter(|&target| self.target_alive(target))
                        .into_iter()
                        .map(Some)
                        .collect()
                };
                let support = || match aim.target() {
                    Some(target) => vec![Some(target)],
                    None => vec![None],
                };
                let around = |centre, limit| {
                    self.around(centre, reach, limit, None)
                        .into_iter()
                        .map(Some)
                        .collect()
                };
                let targets = match (sort, self.aim_cell(aim)) {
                    _ if settled => direct(),
                    (skill::HEAL, _) if matches!(id, skill::HEALING_RAIN | skill::NECTAR) => {
                        self.team_spell_targets(aim, distance)
                    }
                    (skill::COMPASSION, _) => self.team_spell_targets(Aim::Hero, reach),
                    (skill::ROAR_SORT, _) => self
                        .team_spell_targets(Aim::Hero, i32::MAX)
                        .into_iter()
                        .flatten()
                        .map(Some)
                        .collect(),
                    (
                        skill::HEAL
                        | skill::SERENITY
                        | skill::TRANQUILITY
                        | skill::STATUS
                        | skill::DISPEL,
                        _,
                    ) => support(),
                    (
                        skill::SPARK
                        | skill::MEDITATE
                        | skill::AURA
                        | skill::DEFENDER
                        | skill::CLONE
                        | skill::SHIELD_BLOCK
                        | skill::OBLIVION
                        | skill::COUNTER_KILL,
                        _,
                    ) => vec![None],
                    (skill::DANCE, Some(aim_c)) => {
                        let wave = times.max(1).saturating_sub(self.casts[c].pulses);
                        around(
                            skill::dance_wave_cell(
                                self.world.world_to_cell(from),
                                aim_c,
                                wave,
                                reach,
                            ),
                            28,
                        )
                    }
                    (skill::DANCE, None) => around(self.world.world_to_cell(from), 28),
                    (skill::AREA | skill::WHIRLWIND_KICK, _) if aim == Aim::Hero => {
                        let centre = if id == skill::BLOODY_SCYTHE {
                            self.hero.cell
                        } else {
                            self.world.world_to_cell(from)
                        };
                        around(centre, 28)
                    }
                    (
                        skill::AREA
                        | skill::STORM
                        | skill::CHARGING_VORTEX
                        | skill::CANNON_BARRAGE
                        | skill::SCURVY_BOMB,
                        Some(centre),
                    ) => around(centre, 28),
                    (skill::DRAGON_WHIRL, Some(centre)) => around(dest.unwrap_or(centre), 28),
                    (skill::GALE_BOMB, Some(centre)) => around(centre, 3),
                    (skill::KRAKENS_REVENGE, Some(centre)) => {
                        around(centre, [3, 3, 4, 4, 5][level.min(4)])
                    }
                    (skill::RADIANT_PALM, Some(aim_c)) => self
                        .in_line(
                            self.world.cell_at(from),
                            aim_c,
                            distance.max(4) as f32,
                            skill::LINE_WIDTH,
                        )
                        .into_iter()
                        .map(|(t, _)| Some(t))
                        .collect(),
                    (skill::BLADE_TEMPEST, Some(aim_c)) => {
                        let start = self.world.cell_at(from);
                        let dashed = dest.map_or(0.0, |end| (end.as_vec2() - start).length());
                        self.in_line(
                            start,
                            aim_c,
                            dashed + skill::TEMPEST_REACH,
                            skill::TEMPEST_WIDTH,
                        )
                        .into_iter()
                        .map(|(t, _)| Some(t))
                        .collect()
                    }
                    (skill::FOG, Some(centre)) => self
                        .around(centre, reach, 28, None)
                        .into_iter()
                        .filter(|target| {
                            matches!(target, Target::Peer(_)) || self.rng.below(100) < chance
                        })
                        .map(Some)
                        .collect(),
                    (_, Some(_)) => direct(),
                    _ => Vec::new(),
                };
                self.sound.impact(&self.vfs, &sound, now);
                if !self.casts[c].missed
                    && !matches!(sort, skill::AURA | skill::DEFENDER | skill::COUNTER_KILL)
                    && (id != skill::TWOFOLD || self.casts[c].pulses == 2)
                {
                    if sort == skill::WHIRLWIND_KICK {
                        // CMagicEffectMultiHit::ProcessTarget replays target hit FX on each blow.
                        for at in Monster::kick_times(land) {
                            self.casts[c]
                                .struck
                                .extend(targets.iter().map(|&t| (t, at)));
                        }
                    } else {
                        self.casts[c]
                            .struck
                            .extend(targets.iter().map(|&t| (t, land)));
                    }
                }
                self.casts[c].targets = Some(targets);
            }
            if self.casts[c].wounded || now < wound || !self.casts[c].arrows.is_empty() {
                continue;
            }
            self.casts[c].wounded = true;
            if id == skill::SHADOW_SKILL && self.knife().is_some() {
                self.status.shadow = !self.status.shadow;
                self.status.spark = None;
                self.status.charged = None;
                self.hero.flurry_until = 0.0;
            }
            let set = self.casts[c].damage;
            for target in self.casts[c].targets.clone().unwrap_or_default() {
                match (target, sort) {
                    (None, skill::STATUS) if status == skill::CHARGE => {
                        if let Some(share) = share {
                            self.status.charged = Some((share, now + step));
                        }
                    }
                    (None, skill::STATUS) if id == skill::REFLECT_ID => {
                        self.status.reflect = share.map(|share| (share, now + step));
                    }
                    (None, skill::STATUS) if id == skill::AZURE_SHIELD => {
                        self.status.barrier = Some((power, now + step));
                    }
                    (None, skill::STATUS) if id == skill::INVISIBILITY => {
                        self.status.invisible_until = now + step.max(20_000.0);
                    }
                    (None, skill::STATUS) if id == skill::DEFENSIVE_STANCE => {
                        if self.ui.inv.shield().is_some() {
                            self.hero.defensive_stance = share.map(|power| (power, now + step));
                        }
                    }
                    (None, skill::SHIELD_BLOCK) => {
                        self.status.shield_block = Some((power, now + step))
                    }
                    (
                        None,
                        skill::DEFENDER
                        | skill::CLONE
                        | skill::STATUS
                        | skill::OBLIVION
                        | skill::ROAR_SORT,
                    ) => {}
                    (None, skill::AURA) => {
                        self.status.aura = if self.status.aura == Some(id) {
                            None
                        } else {
                            Some(id)
                        };
                    }
                    (
                        None,
                        skill::SERENITY | skill::TRANQUILITY | skill::COMPASSION | skill::DISPEL,
                    ) => self.status.cleanse(),
                    (None, skill::COUNTER_KILL) => {
                        self.status.counter_kill = !self.status.counter_kill
                    }
                    (None, skill::SPARK) => {
                        self.status.spark = if self.status.spark.is_some() {
                            None
                        } else {
                            Some(id)
                        }
                    }
                    (None, skill::MEDITATE) => {
                        let max = self.hero.stats(self.ui.worn_items()).max_mp;
                        self.hero.mp = (self.hero.mp + power).min(max);
                    }
                    (None, _) => {
                        let max = self.hero.stats(self.ui.worn_items()).max_hp;
                        self.hero.hp = self.hero.hp.saturating_add(power).min(max);
                    }
                    (Some(Target::Peer(peer)), sort) => {
                        if let Some(p) = self.peer(peer)
                            && !p.hero.dead()
                        {
                            if sort == skill::BLADE_TEMPEST {
                                self.cooldowns.remove(&skill::EAGLE_EYE);
                            } else if id == skill::EAGLE_EYE && p.hero.effects.marked {
                                self.adrenaline_rush(now);
                            }
                        }
                    }
                    (Some(Target::Monster(i)), sort) if self.monsters[i].alive() => match sort {
                        skill::STATUS => {}
                        skill::FOG => {
                            let share = share.unwrap_or(0);
                            self.monsters[i].poison = Some(Poison {
                                share,
                                every: step,
                                next: now + step,
                                left: times,
                            });
                        }
                        skill::KRAKENS_REVENGE => {
                            self.monsters[i].black_spot_until = now + step.max(8000.0);
                        }
                        _ => {
                            let had_black_spot = now < self.monsters[i].black_spot_until;
                            let damage = match (set, sort, share) {
                                (Some(damage), _, _) => damage,
                                (_, skill::CANNON_BARRAGE, Some(share)) => {
                                    let share = if self.monsters[i].kind.boss {
                                        100
                                    } else {
                                        share
                                    };
                                    self.blow(share, Target::Monster(i), now)
                                }
                                (_, skill::DISPEL_FLY | skill::SHADE, Some(share)) => {
                                    ((self.monsters[i].hp as u64 * u64::from(share)) / 100).max(1)
                                        as u32
                                }
                                (_, _, Some(share)) => self.blow(share, Target::Monster(i), now),
                                _ => (self.hero.stats(self.ui.worn_items()).magic_attack + power)
                                    .max(1),
                            };
                            self.hit_monster(i, damage, turn_target.then_some(from), now);
                            self.apply_post_hit(i, (id, sort), (from, aim), had_black_spot, now);
                        }
                    },
                    (Some(_), _) => {}
                }
            }
            let cast = &mut self.casts[c];
            if cast.pulses > 1 {
                let gap = match (id, sort) {
                    (skill::TWOFOLD, _) => skill::TWOFOLD_BEAT_MS,
                    (_, skill::DANCE) => pulse_delay,
                    _ => skill::STORM_PULSE_MS,
                };
                cast.pulses -= 1;
                cast.land += gap;
                cast.wound += gap;
                cast.targets = None;
                cast.wounded = false;
            }
        }
        // Done once its effects have played, or a while after where they can't be seen.
        self.casts.retain(|c| !c.wounded || now < c.wound + 5000.0);
        if !self
            .casts
            .iter()
            .any(|c| c.replay.is_none() && c.arrows.iter().any(|a| !a.launched))
        {
            self.loose_held(u32::MAX);
        }
        self.hit_fx
            .retain(|(_, name, at)| now < at + hit_fx_ms(name));
        self.gift_fx.retain(|(name, at)| {
            (self.effects.period(&self.vfs, name)).is_some_and(|period| now < at + period)
        });
    }

    fn team_spell_targets(&self, aim: Aim, reach: i32) -> Vec<Option<Target>> {
        let primary = aim.target();
        let mut targets = vec![None];
        targets.extend(primary.map(Some));
        targets.extend(
            self.online
                .peers
                .iter()
                .filter(|p| {
                    !p.hero.dead()
                        && self.ui.teammate(p.id)
                        && (p.hero.cell - self.hero.cell).abs().max_element() <= reach
                })
                .map(|p| Target::Peer(p.id))
                .filter(|&peer| Some(peer) != primary)
                .map(Some),
        );
        targets
    }

    fn adrenaline_rush(&mut self, now: f64) {
        self.cooldowns.remove(&skill::EAGLE_EYE);
        if self.spell_rank(skill::ADRENALINE_ID).is_some() {
            self.hit_fx.push((None, "RapidReplace".into(), now));
            self.sound.play(&self.vfs, "sound/SpeedRldin.wav");
        }
    }

    fn apply_post_hit(
        &mut self,
        monster: usize,
        (id, sort): (u32, u32),
        (from, aim): (Vec2, Aim),
        had_black_spot: bool,
        now: f64,
    ) {
        let cell = self.monsters[monster].cell;
        match sort {
            skill::WHIRLWIND_KICK | skill::DANCE => self.knock_up(monster, cell, Some(from), now),
            skill::GALE_BOMB | skill::DASH_HIT => {
                let origin = if sort == skill::GALE_BOMB {
                    self.aim_cell(aim)
                        .unwrap_or_else(|| self.world.world_to_cell(from))
                } else {
                    self.hero.cell
                };
                let away = if cell == origin {
                    cell - self.hero.cell
                } else {
                    cell - origin
                };
                let (steps, motion, face) = if sort == skill::GALE_BOMB {
                    (6, Displacement::Blast, self.world.cell_to_world(origin))
                } else {
                    (2, Displacement::Knockback, from)
                };
                let to = self.walkable_line(cell, away.as_vec2(), steps);
                self.monsters[monster].displace(now, to, motion, Some(face), &self.vfs, &self.db);
            }
            skill::BLADE_TEMPEST => {
                self.try_black_spot(monster, now, true);
                self.cooldowns.remove(&skill::EAGLE_EYE);
            }
            _ if id == skill::EAGLE_EYE && had_black_spot => self.adrenaline_rush(now),
            _ => self.try_black_spot(monster, now, false),
        }
    }

    fn fatal_strike(&self, now: f64) -> Option<(i32, u32)> {
        if now >= self.status.fatal_strike_until
            || self.hero.flying(now)
            || self.shooter().is_some()
        {
            return None;
        }
        let (_, magic, rank) = self.spell_rank(skill::FATAL_STRIKE)?;
        magic
            .held(self.hands())
            .then_some((rank.distance, rank.weapon_share()?))
    }

    fn fatal_fx(&mut self, i: usize, killed: bool, now: f64) {
        self.sound.play(&self.vfs, "sound/koattack.wav");
        self.hit_fx
            .push((Some(Target::Monster(i)), "endurexpattack".into(), now));
        if killed {
            self.hit_fx
                .push((Some(Target::Monster(i)), "endurexpdeath".into(), now));
        }
    }

    fn fight(&mut self, now: f64, bow: Option<u32>, ammo: Option<Stack>, range: i32) {
        if self.hero.dead() {
            self.target = None;
            return;
        }
        let mut s = 0;
        while s < self.strikes.len() {
            if now >= self.strikes[s].at {
                let strike = self.strikes.remove(s);
                let cell = self.world.world_to_cell(strike.from);
                if self.target_alive(strike.target)
                    && self
                        .target_cell(strike.target)
                        .is_some_and(|to| (to - cell).abs().max_element() <= strike.range)
                {
                    let damage = self.blow(100, strike.target, now);
                    if let Target::Monster(i) = strike.target {
                        self.hit_monster(i, damage, Some(strike.from), now);
                        self.try_black_spot(i, now, false);
                    }
                }
                continue;
            }
            s += 1;
        }
        let mut k = 0;
        while k < self.arrows.len() {
            let &Arrow {
                target,
                launched,
                release,
                from,
                knife,
                action,
                ..
            } = &self.arrows[k];
            let Some((pos, lift)) = target
                .point(&self.monsters, &self.online.peers)
                .filter(|_| self.target_alive(target))
            else {
                self.arrows.remove(k);
                continue;
            };
            if now < release {
                k += 1;
                continue;
            }
            if !launched {
                if from != self.hero.pos {
                    let origin = self.projectile_origin(now, knife, action);
                    let arrow = &mut self.arrows[k];
                    (arrow.origin, arrow.from) = (origin, self.hero.pos);
                }
                self.arrows[k].launched = true;
                if let Some(path) = &self.arrows[k].art.sound {
                    self.sound.play(&self.vfs, path);
                }
            }
            if self.arrows[k].flight(arrow_destination(pos, lift), now).1 < 1.0 {
                k += 1;
                continue;
            }
            let arrow = self.arrows.remove(k);
            if let Target::Monster(i) = arrow.target {
                self.hit_monster(i, arrow.damage, Some(arrow.from), now);
            }
            if let Some(effect) = arrow.art.target_effect {
                self.hit_fx.push((Some(arrow.target), effect, now));
            }
            if arrow.knife {
                self.spark(arrow.target, arrow.damage, now);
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
        if let Target::Monster(i) = target
            && let Some((reach, share)) = self.fatal_strike(now)
        {
            if self.hero.airborne() || now < self.next_swing {
                return;
            }
            self.target = None;
            let (cell, kind) = (self.monsters[i].cell, &self.monsters[i].kind);
            let landing = if kind.immovable() {
                Some(self.hero.cell)
            } else {
                rules::geo::strike_landing(self.hero.cell, cell, |c| self.world.walkable(c))
            };
            if landing.is_none()
                || !self.monsters[i].alive()
                || (cell - self.hero.cell).abs().max_element() > reach
            {
                return;
            }
            let from = self.hero.pos;
            self.send_swing(target, 0);
            #[cfg(test)]
            if !self.online.knows_monster(self.monsters[i].id) {
                self.fatal_attack(
                    self.online.id,
                    landing.unwrap(),
                    rules::geo::facing(self.hero.cell, cell),
                    now,
                );
            }
            let damage = self.blow(share, target, now);
            self.monster_blow(i, damage, Some(from), true, now);
            self.next_swing = now + skill::FATAL_STRIKE_GAP_MS;
            return;
        }
        let (Some(cell), Some((pos, _))) = (
            self.target_cell(target),
            target.point(&self.monsters, &self.online.peers),
        ) else {
            return;
        };
        if !self.target_alive(target)
            || (cell - self.hero.cell).abs().max_element() > range
            || self.hero.busy()
            || self.status.held(now)
            || now < self.next_swing
            || (self.spell.is_some() && now >= self.next_cast)
            || (bow.is_some() && ammo.is_none())
        {
            return;
        }
        if self.hero.mounted && self.ui.inv.crop().is_none() {
            self.steed_leaves(now);
            self.hero.mounted = false;
            self.hero.begin_dismount_hop(now);
            self.hero.clear_mount_state();
            let until = now + rules::gear::RIDING_COOLDOWN_MS;
            self.cooldowns.insert(skill::RIDING_ID, until);
            self.ui.cast(skill::RIDING_ID, now, until);
            self.refresh_model();
        }
        let haste = if now < self.hero.haste_until {
            skill::HASTE_SWING_SCALE
        } else {
            1.0
        };
        let gap = skill::SWING_MS * haste * self.hero.tree.swing_scale(self.ui.worn_items());
        let (action, hit) = self.hero.attack(
            now,
            pos,
            gap,
            &self.vfs,
            &self.db,
            &mut self.model,
            &mut self.rng,
        );
        self.send_swing(target, action);
        self.next_swing = now + gap;
        self.next_cast = self.next_cast.max(now + hit);
        self.sound.action(&self.vfs, 3, self.model.stance(), action);
        if let Some((bow, ammo)) = bow.zip(ammo) {
            let damage = self.blow(100, target, now);
            let knife = !is_arrow(ammo.id);
            if !knife {
                self.ui.inv.spend_arrow();
            }
            let release = now + hit;
            let origin = self.projectile_origin(release, knife, action);
            self.arrows.push(Arrow {
                target,
                damage,
                art: self.effects.arrow(bow, ammo.id),
                from: self.hero.pos,
                origin,
                release,
                launched: false,
                knife,
                action,
            });
        } else {
            self.strikes.push(PendingStrike {
                at: now + hit,
                target,
                from: self.hero.pos,
                range,
            });
        }
    }

    fn attack_target(&self) -> Option<Target> {
        self.target.map(Target::Monster).or_else(|| {
            self.foe
                .filter(|&id| self.peer(id).is_some_and(|p| self.may_attack(p)))
                .map(Target::Peer)
        })
    }

    fn change_map(&mut self, map_id: net::MapId, cell: Option<IVec2>, now: f64) -> Result<()> {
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
        self.hero.teleport(&world, cell, now);
        self.glide = None;
        self.world = world;
        self.ground.clear();
        self.pickup = None;
        self.click_marks.clear();
        self.pending_jump_mark = None;
        self.drag_mark = None;
        self.press_origin = None;
        self.drag_active = false;
        self.aiming = None;
        self.sound.set_map(map_id);
        self.region_title.set_map(map_id);
        self.minimap = Some(bake_minimap(&self.vfs, &self.world));
        self.left_map();
        self.forget_monsters();
        self.gm.editor.enter_map(self.hero.pos);
        self.arrive(now);
        Ok(())
    }

    fn update(&mut self, now: f64) {
        self.hear_server(now);
        self.editor_tick(now);
        self.hero_numbers.retain(|n| !n.done(now));
        if let Some(died) = self.hero.died {
            if !self.hero.ghost && now - died >= hero::GHOST_MS {
                self.hero.haunt(now);
                self.refresh_model();
            }
            if now < self.status.shackled_until {
                self.hero.halt();
            }
        }
        if self.status.stunned(now) {
            self.hero.halt();
        }
        self.hero.pace = (self.hero.tree.pace(self.ui.worn_items()) * self.status.slow(now)) as f32;
        for m in &mut self.monsters {
            m.update(now, &self.world, &self.vfs, &self.db);
        }
        let dt_steed = if self.dust_at == 0.0 {
            16.0
        } else {
            (now - self.dust_at).clamp(0.0, 100.0) as f32
        };
        self.dust_at = now;
        let mut charge_dust = Vec::new();
        for s in &mut self.online.steeds {
            s.update(now, dt_steed);
            if s.charging && s.jump.is_none() && now - s.last_dust >= 85.0 {
                s.last_dust = now;
                let rad = s.visual_facing.to_radians();
                let back = Vec2::new(-rad.sin(), rad.cos()) * 22.0;
                charge_dust.push(s.pos + back);
            }
        }
        self.ui.steed_mark = self
            .online
            .steeds
            .iter()
            .find(|s| s.owner == self.online.id)
            .map(|s| s.pos);
        for pos in charge_dust {
            self.spawn_dust_burst(pos, 2, 16.0, now);
        }
        self.dust.retain(|d| now - d.start < d.life);
        self.refresh_shadow();
        if self
            .hero
            .defensive_stance
            .is_some_and(|(_, until)| now >= until || self.ui.inv.shield().is_none())
        {
            self.hero.defensive_stance = None;
        }
        // A spell is cast from its distance, bow or not; a knife is its own ammunition.
        let bow = self.shooter().filter(|_| self.spell.is_none());
        let ammo = match bow {
            Some(knife) if !is_bow(knife) => Some(Stack {
                id: knife,
                amount: 1,
            }),
            Some(_) if self.attack_target().is_some() => self.ui.ready_arrows(&self.hero),
            _ => self.ui.inv.arrows(),
        };
        let range = self.attack_range(bow, ammo);
        let mut chase = None;
        let mut onward = None;
        if let Some((id, aim)) = self.spell {
            let source = if id == skill::MORTAL_WOUND && self.hero.airborne() {
                self.hero.visual_cell(&self.world)
            } else {
                self.hero.cell
            };
            let ready = self.spell_rank(id).is_some_and(|(skill, magic, rank)| {
                self.can_cast(skill, magic)
                    && self.xp_castable(id, magic, now)
                    && self.hero.mp >= rank.mana
                    && now >= self.cooldowns.get(&id).copied().unwrap_or(0.0)
            });
            match (
                ready,
                self.aim_cell(aim),
                self.spell_rank(id).map(|(_, magic, rank)| {
                    if skill::directional(magic.sort) {
                        i32::MAX
                    } else {
                        rank.distance
                    }
                }),
            ) {
                (false, _, _) => self.spell = None,
                (true, Some(cell), Some(reach))
                    if self.aim_valid(aim) && (cell - source).abs().max_element() > reach =>
                {
                    chase = Some((cell, reach));
                }
                (true, Some(_), Some(_)) if self.aim_valid(aim) => {
                    let wait_mounted_jump = self.hero.mounted
                        && self.hero.airborne()
                        && self
                            .spell_rank(id)
                            .is_some_and(|(_, magic, _)| magic.sort == skill::BLADE_TEMPEST);
                    if now >= self.next_cast && !skill::casts_while_moving(id) && !wait_mounted_jump {
                        onward = self.hero.onward();
                        self.hero.halt();
                    }
                }
                _ => self.spell = None,
            }
        } else if !self.hero.vortex(now)
            && let Some(target) = self.attack_target()
            && let Some(cell) = self.target_cell(target)
        {
            let dist = (cell - self.hero.cell).abs().max_element();
            if !self.target_alive(target)
                || (bow.is_some() && ammo.is_none() && self.arrows.is_empty())
            {
                self.hero.halt();
                self.target = None;
                self.foe = None;
            } else if let Target::Monster(_) = target
                && let Some((reach, _)) = self.fatal_strike(now)
            {
                self.hero.halt();
                if dist > reach {
                    self.target = None;
                }
            } else if dist <= range {
                self.hero.halt();
            } else if bow.is_none() || ammo.is_some() {
                chase = Some((cell, range));
            }
        }
        let prev = self.hero.cell;
        let displaced = self.hero.displaced();
        self.hero.bodies = self.bodies(now);
        self.hero.seed = self.online.id;
        let jumped = self.hero.update(
            now,
            &self.world,
            chase,
            &self.vfs,
            &self.db,
            &mut self.model,
        );
        if let Some(action) = jumped {
            self.sound.action(&self.vfs, 3, self.model.stance(), action);
        }
        let jump_dest = self.hero.jump_dest();
        for m in &mut self.click_marks {
            if let Some(cell) = m.jump_cell
                && m.landed_at.is_none()
                && jump_dest != Some(cell)
            {
                m.landed_at = Some(now);
            }
        }
        if let Some(aim) = self.pending_jump_mark {
            if jumped == Some(hero::JUMP)
                && let Some(dest) = jump_dest
            {
                self.pending_jump_mark = None;
                if !self
                    .click_marks
                    .iter()
                    .any(|m| m.jump_cell == Some(dest) && m.landed_at.is_none())
                {
                    let pos = if self.world.world_to_cell(aim) == dest {
                        aim
                    } else {
                        self.world.cell_to_world(dest)
                    };
                    self.click_marks.push(ClickMark {
                        pos,
                        ground: self.world.stacked(dest) as f32,
                        start: now,
                        jump_cell: Some(dest),
                        landed_at: None,
                    });
                }
            } else if !self.hero.busy() || self.hero.dead() {
                self.pending_jump_mark = None;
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
            if m.jump_cell.is_some() {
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
                && !self.status.held(now)
            {
                self.dismount_now(now);
            }
        }
        if self.hero.cell != prev
            && !displaced
            && let Some(portal) = self.world.portal(prev, self.hero.cell)
        {
            match self.change_map(portal.dest_map, Some(portal.dest_cell), now) {
                Ok(()) => self.send_portal(),
                Err(e) => eprintln!("portal to map {} failed: {e}", portal.dest_map),
            }
        }
        if let Some((cell, range)) = chase
            && !self.hero.busy()
            && (cell - self.hero.cell).abs().max_element() > range
        {
            self.hero.halt();
            self.target = None;
            self.foe = None;
            self.spell = None;
        }
        // The game's music starts as the bars part.
        if self.curtain.as_ref().is_none_or(select::Curtain::open) {
            self.sound.update(&self.vfs, self.hero.cell, now);
            self.region_title.update(self.hero.cell, now);
            let arriving = self.front_strength(now);
            let (wind, strength) = match &self.front {
                Some(front) if front.gust != air::Gust::Sand => ("sound/wind.wav", arriving),
                _ => ("sound/sand.wav", self.sandstorm(now).max(arriving)),
            };
            self.sound.wind(&self.vfs, wind, strength);
        }
        self.fight(now, bow, ammo, range);
        self.cast_spell(now);
        // It casts in its stride, unless the cast dashes.
        if let Some((to, travel)) =
            onward.filter(|_| self.spell.is_none() && self.hero.dash_dest().is_none())
        {
            self.hero.travel_to(to, travel);
        }
        self.spells_land(now);
        if self.status.active_xp.is_some_and(|xp| now >= xp.until) {
            if let Some(xp) = self.status.active_xp {
                if xp.id == skill::OBLIVION_ID {
                    self.oblivion_fade = now;
                    self.status.oblivion_until = 0.0;
                } else if xp.id == skill::SHURIKEN_VORTEX {
                    self.hero.vortex_until = 0.0;
                    let action = self.ui.magics[&xp.id].ranks[0].art.action;
                    self.hero.play(
                        now,
                        action,
                        self.hero.facing(),
                        &self.vfs,
                        &self.db,
                        &mut self.model,
                    );
                    self.hit_fx.push((None, "cyclonehandend".into(), now));
                    self.sound.play(&self.vfs, "sound/stormend.wav");
                } else if xp.id == skill::FATAL_STRIKE {
                    self.status.fatal_strike_until = 0.0;
                    self.fatal_fade = now;
                    self.hit_fx.push((None, "gainTeleport".into(), now));
                    self.sound.play(&self.vfs, "sound/koend.wav");
                }
                if self.armed_xp == Some(xp.id) {
                    self.armed_xp = None;
                }
            }
            self.status.active_xp = None;
        }
        // CXpDivineIntervention::ProcessRoleMoveEffect: spawn a 650 ms afterimage every 400 ms while moving.
        if now < self.status.oblivion_until
            && self.hero.is_moving()
            && now - self.last_ghost >= 400.0
        {
            self.last_ghost = now;
            let pose = self.hero.pose(now, &mut self.model, &self.vfs, &self.db);
            self.ghosts.push((pose, now));
        }
        self.ghosts.retain(|&(_, at)| now - at < 650.0);
        self.counters.retain(|c| c.frame(now) < c.end.max(c.gone));
        self.combo_images
            .retain(|(_, _, at, life, _)| now < at + life);
        self.refresh_shadow();
        for i in 0..self.monsters.len() {
            if let Some(taken) = self.monsters[i].poisoned(now) {
                let _ = taken;
                #[cfg(test)]
                if !self.online.knows_monster(self.monsters[i].id) {
                    self.monsters[i].hp -= taken;
                    self.monster_number(i, taken, now);
                }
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
        if let Some(id) = self.ui.booth_go.take()
            && let Some(n) = self
                .online
                .npcs
                .iter()
                .find(|n| n.id == id && n.booth_sign.is_none())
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
            let under = |cell: IVec2| {
                let held = self
                    .hero
                    .bodies
                    .iter()
                    .any(|b| b.at.round().as_ivec2() == cell);
                held && (cell - self.hero.cell).abs().max_element() <= 1
            };
            if self
                .ground
                .iter()
                .any(|item| item.id == target && (item.cell == self.hero.cell || under(item.cell)))
            {
                self.send_synced(net::Up::PickUp(target));
            }
        }
        self.tell_server();
    }

    /// The roles the hero walks round, in cells: living monsters, heroes on the ground, and
    /// NPCs the server shows.
    fn bodies(&self, now: f64) -> Vec<world::Body> {
        let at = |p| self.world.cell_at(p);
        let near = |b: &world::Body| (b.at - at(self.hero.pos)).abs().max_element() < 40.0;
        let monsters = self
            .monsters
            .iter()
            .filter(|m| m.alive())
            .map(|m| world::Body {
                at: at(m.pos),
                soft: false,
            });
        let heroes = self
            .online
            .peers
            .iter()
            .filter(|p| !p.hero.dead() && !p.hero.airborne() && !p.hero.flying(now))
            .map(|p| world::Body {
                at: at(p.hero.pos),
                soft: true,
            });
        let npcs = self
            .online
            .npcs
            .iter()
            .filter(|n| !n.editor)
            .map(|n| world::Body {
                at: at(n.pos),
                soft: true,
            });
        monsters.chain(heroes).chain(npcs).filter(near).collect()
    }

    fn ground_pos(&self, cell: IVec2) -> Vec2 {
        self.world.cell_to_world(cell) - Vec2::new(0.0, self.world.stacked(cell) as f32)
    }

    /// Closest ground item within 32 px (`CMapItemManager::GetFocusItem`).
    fn ground_at(&self, world_pos: Vec2) -> Option<usize> {
        const RADIUS_SQ: f32 = 32.0 * 32.0;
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
            jump_cell: None,
            landed_at: None,
        });
        self.press_origin = Some((pos, now));
        self.drag_active = false;
    }

    fn click_ground(&mut self, world_pos: Vec2, now: f64) -> bool {
        let Some(i) = self.ground_at(world_pos) else {
            return false;
        };
        let cell = self.ground[i].cell;
        self.pickup = Some(self.ground[i].id);
        if self.hero.cell != cell {
            self.hero.walk_to(&self.world, cell);
            self.mark_walk(self.world.cell_to_world(cell), now);
        } else {
            self.hero.halt();
        }
        true
    }

    fn ground_item_section<'a>(
        map_icons: &'a tq::map::AniTable,
        key1: &'a str,
        key2: &'a str,
    ) -> Option<&'a str> {
        if map_icons.len_of(key1) > 0 {
            Some(key1)
        } else if map_icons.len_of(key2) > 0 {
            Some(key2)
        } else if map_icons.len_of("default") > 0 {
            Some("default")
        } else {
            None
        }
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

    #[allow(clippy::too_many_arguments)]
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
        let key1 = g.type_id.to_string();
        let key2 = (3_000_000 + g.type_id).to_string();
        let Some(section) = Self::ground_item_section(map_icons, &key1, &key2) else {
            return;
        };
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
        for i in 0..len {
            if let Some(other) = map_icons.get(section, i) {
                gfx.texture_size(other);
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
        let t = ((now - since - GLIDE_HOLD_MS) / GLIDE_MS).clamp(0.0, 1.0) as f32;
        g.done = t * t * t * (t * (6.0 * t - 15.0) + 10.0);
        if t >= 1.0 {
            self.glide = None;
        }
    }

    /// Draws the first screen's bars over a `viewport`, the camera to show them with.
    fn draw_curtain(&mut self, gfx: &mut Gfx, viewport: (u32, u32), now: f64) -> Option<Camera> {
        Some(self.curtain.as_mut()?.draw(gfx, viewport, now))
    }

    fn camera(&self, size: (u32, u32)) -> Camera {
        if self.editing() {
            return self.editor_camera(size);
        }
        let scale = self.zoom * size.1 as f32 / WORLD_HEIGHT;
        let view = Vec2::new(size.0 as f32, size.1 as f32) / scale;
        // `CGameMap::SetViewPos` keeps the view on the ground puzzle, its top-left first.
        let w = &self.world;
        let ground_min = w.tile_origin;
        let ground_max = ground_min + Vec2::new(w.tiles_w as f32, w.tiles_h as f32) * w.tile_px;
        let origin = ((self.hero.pos - Vec2::new(0.0, 50.0 - self.shake) - view / 2.0) * scale)
            .round()
            .min(((ground_max - view) * scale).floor())
            .max((ground_min * scale).ceil())
            / scale;
        let Some(g) = &self.glide else {
            return Camera { origin, scale };
        };
        // From the hero's feet on the platform, at the size the first screen drew it.
        let (stage, _) = create::Creation::view(size);
        let from = (
            (g.feet - stage.origin) * stage.scale,
            stage.scale * create::STAGE.y / WORLD_HEIGHT,
        );
        let to = ((self.hero.pos - origin) * scale, scale);
        let feet = from.0.lerp(to.0, g.done);
        let scale = from.1 + (to.1 - from.1) * g.done;
        let origin = ((self.hero.pos * scale - feet).round()) / scale;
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

    /// The hero has come from afar: in a gust, on a map that has one.
    fn arrive(&mut self, now: f64) {
        let map = self.world.id.get();
        let gust = if map.leaves {
            Some(air::Gust::Leaves)
        } else if map.feathers {
            self.sound.play(&self.vfs, "sound/bird.wav");
            Some(air::Gust::Feathers)
        } else {
            (map.sandstorm.is_some() && self.gm.graphics.sand > 0.0).then_some(air::Gust::Sand)
        };
        self.front = gust.map(|gust| air::Front::new(gust, now));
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
        gfx.set_look(look);
        gfx.now = now;
        gfx.blur = self.shake_blur;
        gfx.front = None;
        if !editing && let Some(front) = &mut self.front {
            if !front.kept {
                front.kept = true;
                gfx.keep_view();
            }
            gfx.front = Some((front.gust, front.sweep(now))).filter(|(_, [_, gone])| *gone < 1.0);
        }
        let pixels = Vec2::new(size.0 as f32, size.1 as f32);
        let far = editing && self.gm.editor.far();
        let w = &self.world;
        gfx.set_water(w.id, (w.width as u32, w.height as u32), || w.water_mask());
        let view_max = camera.origin + pixels / camera.scale;
        gfx.water_in_view = !far && w.has_water_in(camera.origin, view_max);
        self.hovered = (!far).then(|| self.pointed(camera)).flatten();
        if far {
            self.draw_overview(gfx, camera);
        } else {
            self.build(gfx, camera, size, now);
        }
        let ui = ui_scale(size);
        self.build_ui(gfx, camera, pixels / ui, ui, now);
    }

    fn build(&mut self, gfx: &mut Gfx, camera: &Camera, size: (u32, u32), now: f64) {
        let view_min = camera.origin;
        let view_max = camera.origin + Vec2::new(size.0 as f32, size.1 as f32) / camera.scale;
        let editing = self.editing();
        let figures = self.editor_figures(camera);
        // Pre-warm equipped projectile textures so the first throw never drops initial frames.
        let shooter = self.shooter();
        let outline = self.hovered.map(|u| (u, self.foe(u)));
        let live_mouse = self.game_mouse(camera);
        let reach = self.reach_view(live_mouse);
        let f = &mut self.frame;
        f.clear();
        f.depth_origin = gfx::ground_depth((view_min + view_max) / 2.0, 0.0);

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
        let air = w.id.get().air.as_ref();
        let mut back_tiles = Vec::new();
        let mut sun = None;
        for back in &w.backs {
            let count = IVec2::new(back.tiles_w, back.tiles_h);
            let size = count.as_vec2() * tile;
            let rolls = back.roll != Vec2::ZERO;
            let shift = (back.roll.as_dvec2() * now)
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
            // Far up the light from the puzzle's middle, so its light holds still on the art.
            if let Some(air) = air {
                let down = Vec2::from_array(air.sun).normalize_or(Vec2::Y);
                let source = origin + size / 2.0 - down * size.y * 0.9;
                sun.get_or_insert(view_mid + (source - look) * enlarge);
            }
            // Light streams in from just past the view, so the air looks a tile further.
            let (mut r0, mut r1) = (t0 - 1, t1 + 1);
            if !rolls {
                r0 = r0.max(IVec2::ZERO);
                r1 = r1.min(count);
            }
            for ty in r0.y..r1.y {
                for tx in r0.x..r1.x {
                    let i = IVec2::new(tx, ty).rem_euclid(count);
                    if let Some(path) = &back.tiles[(i.y * count.x + i.x) as usize]
                        && let Some((_, uv)) = gfx.ground_tile(path)
                    {
                        let at = origin + tile * Vec2::new(tx as f32, ty as f32);
                        let pos = view_mid + (at - look) * enlarge;
                        let seen = (t0.x..t1.x).contains(&tx) && (t0.y..t1.y).contains(&ty);
                        if seen {
                            f.quad(path, pos, tile * enlarge + 0.5 / camera.scale, uv, [1.0; 4]);
                        }
                        if air.is_some() {
                            back_tiles.push((path.as_str(), pos, tile * enlarge, uv));
                        }
                    }
                }
            }
        }
        let sky = air.map(|air| air::Sky {
            air,
            glades: air
                .glades
                .iter()
                .map(|&c| w.cell_to_world(IVec2::from_array(c)))
                .collect(),
            min: view_min,
            max: view_max,
            t: (now / 1000.0 % 100_000.0) as f32,
        });
        if let Some(sky) = &sky {
            air::behind(gfx, f, sky, &back_tiles, sun.unwrap_or(view_mid));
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
        if let Some(sky) = &sky {
            air::shade(f, sky.air, &ground);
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
                    Some(p) => (p, self.world.stacked(self.world.world_to_cell(p)) as f32, is_jump),
                    None => (fallback_pos, fallback_ground, is_jump),
                }
            });
        if !editing && (!self.click_marks.is_empty() || shown_drag.is_some()) {
            draw_click_marks(&self.click_marks, shown_drag, gfx, f, now);
        }
        if !editing && let Some(view) = &reach {
            view.draw(gfx, f, &self.world, now);
        }

        let margin = Vec2::splat(800.0);
        let visible: Vec<&world::Sprite> = w
            .sprites
            .iter()
            .filter(|s| s.pos.cmpge(view_min - margin).all() && s.pos.cmple(view_max).all())
            .collect();
        let visible_effects: Vec<&world::MapEffect> = w
            .effects
            .iter()
            .filter(|e| {
                e.pos.cmpge(view_min - margin).all() && e.pos.cmple(view_max + margin).all()
            })
            .collect();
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
        for (i, m) in self.monsters.iter_mut().enumerate() {
            if editing || !m.shown(now) || !in_view(m.pos) {
                continue;
            }
            let mut pose = m.pose(now, &self.vfs, &self.db);
            let at = w.world_to_cell(m.pos);
            let key = (
                m.kind.npc,
                m.kind.look,
                m.kind.size,
                pose.action,
                pose.frame.to_bits(),
                pose.facing_deg.to_bits(),
                pose.lift.to_bits(),
                pose.ground.to_bits(),
            );
            let slot = *unique.entry(key).or_insert_with(|| {
                let slot = jobs.len();
                pose.feet = Vec2::ZERO;
                jobs.push((m, pose));
                slot
            });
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
        prepare_monsters(f, &mut jobs, look);
        for (i, p) in self.online.peers.iter().enumerate() {
            if in_view(p.hero.pos) {
                roles.push((p.hero.visual_cell(w), Role::Peer(i)));
            }
        }
        for (i, n) in self.online.npcs.iter().enumerate() {
            if in_view(n.pos) {
                roles.push((n.cell, Role::Npc(i)));
            }
        }
        for (i, s) in self.online.steeds.iter().enumerate() {
            if in_view(s.pos) {
                roles.push((s.cell, Role::Steed(i)));
            }
        }
        for (i, c) in self.counters.iter().enumerate() {
            let frame = c.frame(now);
            if frame < c.gone {
                roles.push((w.world_to_cell(c.origin.feet), Role::Decoy(i)));
            }
            if frame >= c.switch && frame < c.end {
                roles.push((w.world_to_cell(c.behind), Role::Counter(i)));
            }
        }
        let hosts: Vec<Option<usize>> = roles
            .iter()
            .map(|&(c, role)| {
                // The near stalls share long fence sprites. Draw each horse
                // just after its fence, even at the sprite's left end.
                if w.id.key() == "stable" && c.y == 34 && matches!(role, Role::Npc(_)) {
                    return visible
                        .iter()
                        .position(|s| s.base.contains(IVec2::new(c.x, 32)));
                }
                visible.iter().position(|s| s.part && s.base.contains(c))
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
            if let Some(h) = visible
                .iter()
                .position(|s| s.part && s.base.contains(g.cell))
            {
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
            .chain(self.casts.iter().flat_map(|c| &c.arrows));
        for arrow in flying.clone().filter(|arrow| !arrow.launched) {
            self.effects.prepare(gfx, &arrow.art.model);
            if let Some(trail) = &arrow.art.trail {
                self.effects.prepare(gfx, trail);
            }
        }
        let arrow_draw: Vec<_> = flying
            .filter_map(|arrow| {
                if !arrow.launched || now < arrow.release {
                    return None;
                }
                let (target, lift) = if arrow.target == Target::Peer(self.online.id) {
                    (self.hero.pos, self.hero.lift())
                } else {
                    arrow.target.point(&self.monsters, &self.online.peers)?
                };
                let to = arrow_destination(target, lift);
                let (pos, progress) = arrow.flight(to, now);
                if progress >= 1.0 {
                    return None;
                }
                let ground = arrow.from.lerp(target, progress.min(1.0));
                let cell = w.world_to_cell(ground);
                let slot = bases.len();
                bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                Some((
                    slot,
                    arrow,
                    pos,
                    role::facing(to - arrow.origin),
                    gfx::ground_depth(ground, ground.y - pos.y),
                ))
            })
            .collect();
        let mut cast_fx = Vec::new();
        let mut traces = Vec::new();
        let mut grounds = Vec::new();
        let mut storms = Vec::new();
        // Ground effects with the cell they stand on, to draw after the roles they wrap.
        let mut wraps: Vec<(usize, IVec2)> = Vec::new();
        for cast in &self.casts {
            let Some(magic) = self.ui.magics.get(&cast.id) else {
                continue;
            };
            let art = &magic.ranks[cast.level].art;
            // Warm upcoming trace/terrain/target textures while intone/flight runs.
            for name in [
                art.trace_effect.as_str(),
                art.target_effect.as_str(),
                art.caster_special.as_str(),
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
            let intone_ms = art.intone_ms;
            if cast.damage.is_none() {
                if age < intone_ms || intone_ms == 0.0 {
                    cast_fx.push((
                        caster,
                        art.intone_effect.as_str(),
                        0.0,
                        age,
                        intone_ms > 0.0,
                        0.0,
                    ));
                }
                let reach = match (cast.id, magic.sort) {
                    (skill::TWOFOLD, _) | (_, skill::RADIANT_PALM) => {
                        Some((art.caster_effect.as_str(), cast.forward_angle()))
                    }
                    _ => None,
                };
                if let Some((effect, angle)) = reach {
                    // It reaches the targets, so it is laid as a ground effect to meet them in depth.
                    let cell = w.world_to_cell(cast.from);
                    let at = cast.from - Vec2::new(0.0, cast.lift);
                    wraps.push((bases.len(), cell));
                    grounds.push((
                        bases.len(),
                        effect,
                        at,
                        angle,
                        age,
                        gfx::ground_depth(cast.from, cast.lift),
                    ));
                    bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                } else {
                    let (effect, angle, fade) = match (cast.id, magic.sort) {
                        (skill::SHADOW_SKILL, _) => ("assassin", 0.0, skill::SHADOW_FADE_MS),
                        // Rab_Est_att is attached to the dashing role (`CRole::AddBodyEffect` with `(dir + 6) % 8`).
                        (_, skill::BLADE_TEMPEST) if !art.caster_special.is_empty() => {
                            (art.caster_special.as_str(), cast.facing, 0.0)
                        }
                        (skill::BLOODY_SCYTHE, _) => (art.caster_effect.as_str(), cast.facing, 0.0),
                        _ => (art.caster_effect.as_str(), 0.0, 0.0),
                    };
                    cast_fx.push((caster, effect, angle, age, false, fade));
                }
            }
            let lead = if magic.represent == skill::THROWN {
                art.trace_delay
            } else {
                0.0
            };
            if magic.sort == skill::CROSS {
                let weapon = match caster {
                    None => self.model.right_id,
                    Some(Target::Peer(id)) => self
                        .online
                        .peers
                        .iter()
                        .find(|p| p.id == id)
                        .and_then(|p| p.model.right_id),
                    _ => None,
                }
                .unwrap_or(614010);
                let models = self.effects.cross_swords(weapon);
                let elapsed = age - intone_ms - art.trace_delay;
                let start = w.world_to_cell(cast.from);
                let dir = (w.world_to_cell(target) - start)
                    .as_vec2()
                    .normalize_or_zero();
                let reach = skill::cross_reach(magic.ranks[cast.level].numbers) as f32;
                let end = w.cell_to_world(start + (dir * reach).round().as_ivec2());
                let delta = end - cast.from;
                let leg_len = delta.length().max(1.0);
                let distance = (elapsed * skill::CROSS_PIXELS_PER_MS) as f32;
                if distance < leg_len * 2.0 {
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
                        let (at, facing) = if distance <= leg_len {
                            let u = (distance / leg_len).clamp(0.0, 1.0);
                            (
                                cast.from.lerp(end, u) - Vec2::Y * (cast.lift + 60.0),
                                role::facing(delta),
                            )
                        } else {
                            let u = ((distance - leg_len) / leg_len).clamp(0.0, 1.0);
                            (
                                end.lerp(caster_pos, u) - Vec2::Y * (caster_lift + 60.0),
                                role::facing(caster_pos - end),
                            )
                        };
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
            if !art.trace_effect.is_empty() && flown >= 0.0 && flown < cast.flight - lead {
                let (mut high, low) = art.trace_heights;
                if high == 0.0 && magic.represent == skill::LIGHT_CHAIN {
                    high = low;
                }
                let from = cast.from - Vec2::new(0.0, cast.lift + high);
                let to = to - Vec2::new(0.0, low);
                let progress = art.progress(magic.represent, flown, cast.flight - lead);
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
            let terrain = if cast.missed
                && !art.miss.is_empty()
                && !matches!(magic.sort, skill::STATUS | skill::DISPEL_FLY)
            {
                &art.miss
            } else {
                &art.terrain_units
            };
            if !terrain.is_empty() && landed >= 0.0 {
                if magic.sort == skill::DANCE {
                    self.effects.prepare(gfx, "Evendanceapp");
                    let gap = art.trace_delay.max(1.0);
                    let from_cell = w.world_to_cell(cast.from);
                    let aim_cell = w.world_to_cell(target);
                    let reach = magic.ranks[cast.level].range;
                    let waves = magic.ranks[cast.level].times.max(1);
                    let facing = cast.forward_angle();
                    let mut lay = |name, pos: Vec2, age: f64| {
                        if age >= 0.0 {
                            let cell = w.world_to_cell(pos);
                            grounds.push((
                                bases.len(),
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
                        let cell = skill::dance_wave_cell(from_cell, aim_cell, wave, reach);
                        let pos = w.cell_to_world(cell);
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
                        && let Aim::Cell(cell) = cast.aim
                    {
                        wraps.push((bases.len(), cell));
                        storms.push((bases.len(), art.terrain_effect(), to, landed));
                        bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
                    }
                } else {
                    let origin = cast.from - Vec2::new(0.0, cast.lift);
                    let base_age = if magic.sort == skill::VORTEX {
                        now - cast.pulse_at
                    } else {
                        landed
                    };
                    let mut lay = |name, pos: Vec2, facing: f32, age: f64| {
                        if age >= 0.0 {
                            let cell = w.world_to_cell(pos);
                            wraps.push((bases.len(), cell));
                            grounds.push((
                                bases.len(),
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
                        let reach = magic.ranks[cast.level].range.max(4) as f32;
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
                                let anchor = if magic.sort == skill::VORTEX {
                                    origin
                                } else {
                                    to
                                };
                                (anchor + Vec2::new(unit.offset.x, unit.offset.y * 0.5), 0.0)
                            };
                            lay(&unit.name, pos, facing, base_age - unit.delay_ms);
                        }
                    }
                }
            }
            for &(target, at) in &cast.struck {
                // CMagicEffectBase::ProcessRole3DEffectOfTarget adds body FX without a turn.
                cast_fx.push((
                    target,
                    art.target_effect.as_str(),
                    0.0,
                    now - at,
                    false,
                    0.0,
                ));
            }
        }
        for (target, name, at) in &self.hit_fx {
            cast_fx.push((*target, name.as_str(), 0.0, now - *at, false, 0.0));
        }
        let role_start = bases.len();
        // Where each role is drawn: right after its host part, or at its own base.
        let mut slots = Vec::with_capacity(roles.len());
        for (&(c, _), host) in roles.iter().zip(&hosts) {
            slots.push(host.unwrap_or_else(|| {
                bases.push(world::Base::new(c.x, c.y, (1, 1)));
                bases.len() - 1
            }));
        }
        let mut order = world::order(&bases);
        let role_cells: Vec<(usize, IVec2)> = slots
            .iter()
            .zip(&roles)
            .map(|(&slot, &(c, _))| (slot, c))
            .collect();
        wrap_roles(&mut order, &wraps, &role_cells);
        let outline = |f: &mut gfx::Frame, first, unit| {
            if let Some((hovered, foe)) = outline
                && hovered == unit
            {
                f.outline(first, foe);
            }
        };
        let reflect = gfx.water_in_view && look.water > 0.0;
        let reflect_role = |f: &mut gfx::Frame, first, feet: Vec2| {
            if reflect && w.has_water_in(feet - Vec2::X * 48.0, feet + Vec2::new(48.0, 250.0)) {
                // Painted banks have no altitude. Allow one tile of drop to the surface.
                f.reflect_role(first, feet.y + 32.0);
            }
        };
        // Draw occupied booth carpets underneath heroes and NPC flags.
        for n in &mut self.online.npcs {
            let ground = n.ground;
            if let Some((carpet, pos, hull)) = &mut n.carpet {
                let pose = Pose {
                    feet: *pos,
                    lift: 0.0,
                    ground,
                    facing_deg: 225.0,
                    action: role::NPC_STANDBY,
                    frame: 0.0,
                    scale: role::ROLE_SCALE,
                    r_weapon_scale: 1.0,
                    upper: None,
                    mount: None,
                    mount_blend: None,
                    body_tilt: None,
                    mount_offset: None,
                    fade: None,
                };
                *hull = draw_model_hull(carpet, &pose, gfx, f).1;
            }
        }
        for i in order {
            if let Some(s) = visible.get(i) {
                let at = if s.frames.len() > 1 && s.interval > 0 {
                    (now / s.interval as f64) as usize % s.frames.len()
                } else {
                    0
                };
                if let Some(size) = gfx.texture_size(&s.frames[at]) {
                    if (s.pos + size).cmpgt(view_min).all() {
                        let texture = &s.frames[at];
                        if texture == "data/map/mapobj/1-plain/plain/tomb02.dds" {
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
                            f.sprite(texture, s.pos, size);
                        }
                        if reflect
                            && w.has_water_in(
                                s.pos + Vec2::Y * size.y,
                                s.pos + size + Vec2::Y * size.y.min(235.0),
                            )
                        {
                            f.reflect_sprite(s.pos.y + size.y);
                        }
                    }
                    for other in &s.frames {
                        gfx.texture_size(other);
                    }
                }
                for &(h, g) in &hosted_items {
                    if h == i {
                        Self::draw_ground_item(
                            &self.map_icons,
                            &mut self.effects,
                            &self.vfs,
                            w,
                            gfx,
                            f,
                            g,
                            now,
                        );
                    }
                }
            } else if i >= eff_start && i < item_start {
                let e = visible_effects[i - eff_start];
                let first = f.counts().0;
                self.effects
                    .draw(&self.vfs, gfx, f, &e.name, e.pos, None, now);
                // The Job Center pillar is painted into the ground. Its left edge
                // is 43 pixels right of the portal and leans 1 pixel per 25 down.
                if e.name == "Exit"
                    && w.id.get().art == "n-newplain"
                    && e.pos == w.cell_to_world(IVec2::new(273, 286))
                {
                    f.clip_effect(first, |p| 43.0 - (p - e.pos).dot(Vec2::new(1.0, 0.04)));
                }
            } else if let Some(&(_, arrow, pos, angle, depth)) =
                arrow_draw.iter().find(|a| a.0 == i)
            {
                let age = now - arrow.release;
                for name in
                    std::iter::once(arrow.art.model.as_str()).chain(arrow.art.trail.as_deref())
                {
                    self.effects.draw_attached(
                        // ProcessArrow creates a small C3DMapSimpleObj, drawn at 65%.
                        &self.vfs,
                        gfx,
                        f,
                        name,
                        Vec3::ONE,
                        Mat4::IDENTITY,
                        angle,
                        pos,
                        0.65,
                        Some(depth),
                        age,
                    );
                }
            } else if let Some(&(_, name, pos, age)) = storms.iter().find(|storm| storm.0 == i) {
                self.effects.draw(
                    &self.vfs,
                    gfx,
                    f,
                    name,
                    pos,
                    Some(gfx::ground_depth(pos, 0.0)),
                    age,
                );
            } else if let Some(&(_, name, pos, facing, age, depth)) =
                grounds.iter().find(|g| g.0 == i)
            {
                self.effects
                    .draw_once(&self.vfs, gfx, f, name, pos, facing, Some(depth), age, 0.0);
            } else if i >= item_start && i < role_start {
                Self::draw_ground_item(
                    &self.map_icons,
                    &mut self.effects,
                    &self.vfs,
                    w,
                    gfx,
                    f,
                    free_items[i - item_start],
                    now,
                );
            }
            for (&slot, &(_, role)) in slots.iter().zip(&roles) {
                if slot != i {
                    continue;
                }
                match role {
                    Role::Hero | Role::Peer(_) => {
                        let flowers = match role {
                            Role::Peer(i) => self.online.peers[i].flower_mark,
                            _ => self.ui.gifts.mark,
                        };
                        let (id, hero, model, effects, shackled, target_filter, hull_out, extra_fx) =
                            match role {
                                Role::Hero => {
                                    for g in &hero_items {
                                        Self::draw_ground_item(
                                            &self.map_icons,
                                            &mut self.effects,
                                            &self.vfs,
                                            w,
                                            gfx,
                                            f,
                                            g,
                                            now,
                                        );
                                    }
                                    let mut eff = net::Effects::at(&self.status, now);
                                    eff.xp = self.status.active_xp.map(|xp| xp.id);
                                    (
                                        self.online.id,
                                        &mut self.hero,
                                        &mut self.model,
                                        eff,
                                        self.status.shackled_until,
                                        None,
                                        Some(&mut self.hero_hull),
                                        &[][..],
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
                                        p.shackled,
                                        Some(Target::Peer(p.id)),
                                        Some(&mut p.hull),
                                        p.fx.as_slice(),
                                    )
                                }
                                _ => unreachable!(),
                            };
                        let mut pose = hero.pose(now, model, &self.vfs, &self.db);
                        if !hero.busy() && Counter::substitute(&self.counters, id, &mut pose, now) {
                            draw_combo(&self.combo_images, id, model, gfx, f, now);
                            continue;
                        }
                        draw_clones(w, hero, model, &pose, gfx, f);
                        let first = f.counts().0;
                        let layer = if effects.invisible {
                            if let Some(h) = hull_out {
                                h.clear();
                            }
                            draw_model_alpha(model, &pose, gfx, f, 0.45, true)
                        } else if let Some(h) = hull_out {
                            let (layer, built) = draw_model_hull(model, &pose, gfx, f);
                            *h = built;
                            layer
                        } else {
                            draw_model(model, &pose, gfx, f)
                        };
                        outline(
                            f,
                            first,
                            match role {
                                Role::Peer(i) => Unit::Peer(i),
                                _ => Unit::Hero,
                            },
                        );
                        reflect_role(f, first, pose.feet);
                        let fx_pose = match pose.mount_offset {
                            Some(_) => Pose {
                                lift: model.last_rider_lift(),
                                ..pose
                            },
                            None => Pose { ..pose },
                        };
                        draw_role_effects(
                            model,
                            &fx_pose,
                            &mut self.effects,
                            &self.vfs,
                            gfx,
                            f,
                            layer,
                            now,
                        );
                        draw_combo(&self.combo_images, id, model, gfx, f, now);
                        if matches!(role, Role::Hero) {
                            // Oblivion moving afterimage ghosts (`CPlayer::AddImage`, 650 ms fade).
                            for (pose, at_t) in &self.ghosts {
                                let alpha =
                                    (0.42 * (1.0 - (now - *at_t) / 650.0)).clamp(0.0, 0.42) as f32;
                                if alpha > 0.01 {
                                    draw_model_alpha(model, pose, gfx, f, alpha, false);
                                }
                            }
                        }
                        let at = hero.pos - Vec2::new(0.0, hero.lift());
                        let depth = Some(layer);
                        if effects.defender {
                            self.effects
                                .draw(&self.vfs, gfx, f, "mag_pro_rep", at, depth, now);
                        }
                        hero.set_aura(effects.aura, now);
                        let (shown, spot) = hero.aura();
                        if shown > 0.0
                            && let Some(name) = effects.aura.and_then(skill::aura_effect)
                        {
                            self.effects
                                .draw_faded(&self.vfs, gfx, f, name, spot, depth, now, shown);
                        }
                        if let Some(name) = effects.xp.and_then(skill::xp_status_effect) {
                            self.effects.draw(&self.vfs, gfx, f, name, at, depth, now);
                        }
                        draw_status(
                            &mut self.effects,
                            &self.vfs,
                            gfx,
                            f,
                            at,
                            layer,
                            effects,
                            now,
                        );
                        if let Some(mark) = flowers.filter(|_| !hero.dead() && !effects.invisible) {
                            let name = ui::gifts::charm(mark);
                            self.effects.draw(&self.vfs, gfx, f, name, at, depth, now);
                        }
                        if hero.dead() && now < shackled {
                            self.effects
                                .draw(&self.vfs, gfx, f, SHACKLED, at, depth, now);
                        }
                        for (_, name, angle, age, repeat, fade) in
                            cast_fx.iter().filter(|fx| fx.0 == target_filter)
                        {
                            if *repeat {
                                self.effects.draw_attached(
                                    &self.vfs,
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
                                self.effects.draw_once(
                                    &self.vfs,
                                    gfx,
                                    f,
                                    name,
                                    at,
                                    *angle,
                                    Some(layer),
                                    *age,
                                    *fade,
                                );
                            }
                        }
                        for (name, start) in extra_fx {
                            self.effects.draw_once(
                                &self.vfs,
                                gfx,
                                f,
                                name,
                                at,
                                0.0,
                                Some(layer),
                                now - start,
                                0.0,
                            );
                        }
                    }
                    Role::Monster(i, slot) => {
                        let m = &mut self.monsters[i];
                        let layer = gfx::ground_depth(m.pos, m.lift);
                        let model = &f.monsters[slot];
                        m.set_hull(model.hull.at(m.pos));
                        let pad = Vec2::splat(look.soft_shadows * 12.0);
                        if (model.max + m.pos + pad).cmpge(view_min).all()
                            && (model.min + m.pos - pad).cmple(view_max).all()
                        {
                            for b in &model.mesh.batches {
                                gfx.texture_size(&b.texture);
                            }
                            let first = f.counts().0;
                            f.monster(slot, m.pos, layer);
                            outline(f, first, Unit::Monster(i));
                            reflect_role(f, first, m.pos);
                        }
                        let at = m.pos - Vec2::new(0.0, m.lift + m.hover());
                        for (_, name, angle, age, _, fade) in
                            cast_fx.iter().filter(|fx| fx.0 == Some(Target::Monster(i)))
                        {
                            if skill::FATAL_GLYPHS.contains(name) {
                                self.effects.draw_screen(
                                    &self.vfs,
                                    gfx,
                                    f,
                                    name,
                                    at,
                                    1.0 / camera.scale,
                                    *age,
                                    false,
                                );
                            } else {
                                self.effects.draw_once(
                                    &self.vfs,
                                    gfx,
                                    f,
                                    name,
                                    at,
                                    *angle,
                                    Some(layer),
                                    *age,
                                    *fade,
                                );
                            }
                        }
                        let body = m.body_anchor();
                        if m.poison.is_some() {
                            self.effects.draw(
                                &self.vfs,
                                gfx,
                                f,
                                "poisonstate",
                                body,
                                Some(gfx::ground_depth(m.pos, m.pos.y - body.y)),
                                now,
                            );
                        }
                        if m.alive() && now < m.black_spot_until {
                            self.effects.draw(
                                &self.vfs,
                                gfx,
                                f,
                                "die_paa_ass",
                                at,
                                Some(layer),
                                now,
                            );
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
                    Role::Decoy(i) => {
                        let c = &mut self.counters[i];
                        let age = c.frame(now);
                        let (action, frame) = if age < c.fall {
                            (330, age)
                        } else {
                            (331, age - c.fall)
                        };
                        let pose = Pose {
                            action,
                            frame,
                            scale: 1.,
                            ..c.origin
                        };
                        let layer = draw_model(&mut c.decoy, &pose, gfx, f);
                        let at = pose.feet - Vec2::Y * pose.lift;
                        self.effects.draw_once(
                            &self.vfs,
                            gfx,
                            f,
                            "replaceappear",
                            at,
                            0.,
                            Some(layer),
                            now - c.start,
                            0.,
                        );
                        // ProcessScapegoat shows a single point on the object, never on its owner.
                        let number = ZoomNum {
                            value: 1,
                            color: [1.; 3],
                            start: c.start,
                            dx: 0.,
                        };
                        if !number.done(now) {
                            number.draw(
                                &self.effects,
                                gfx,
                                f,
                                at - Vec2::Y * zoomnum::ABOVE_FEET,
                                now,
                            );
                        }
                    }
                    Role::Counter(i) => {
                        let c = &self.counters[i];
                        let model = if c.by == self.online.id {
                            &mut self.model
                        } else if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == c.by)
                        {
                            &mut p.model
                        } else {
                            continue;
                        };
                        let age = c.frame(now);
                        let (action, frame) = if age < c.strike {
                            (910, age - c.switch)
                        } else {
                            (401, age - c.strike)
                        };
                        let pose = Pose {
                            action,
                            frame,
                            feet: c.behind,
                            facing_deg: c.facing,
                            ..c.origin
                        };
                        draw_model(model, &pose, gfx, f);
                    }
                    Role::Steed(i) => {
                        let s = &mut self.online.steeds[i];
                        let pose = s.pose(now, w, &self.vfs, &self.db);
                        let first = f.counts().0;
                        draw_model_alpha(&mut s.model, &pose, gfx, f, 1.0, true);
                        reflect_role(f, first, s.pos);
                    }
                    Role::Npc(i) => {
                        let n = &mut self.online.npcs[i];
                        let pose = n.pose(now, &self.vfs, &self.db);
                        let first = f.counts().0;
                        let (layer, h) = draw_model_hull(&mut n.model, &pose, gfx, f);
                        outline(f, first, Unit::Npc(i));
                        reflect_role(f, first, n.pos);
                        n.hull = h;
                        if let Some(name) = &n.effect {
                            let at = n.pos - Vec2::new(0.0, n.ground);
                            self.effects
                                .draw(&self.vfs, gfx, f, name, at, Some(layer), now);
                        }
                        if let Some(start) = n.shadow_at {
                            self.effects.draw_once(
                                &self.vfs,
                                gfx,
                                f,
                                "assassin",
                                n.pos - Vec2::new(0.0, n.ground),
                                0.0,
                                Some(layer),
                                now - start,
                                skill::SHADOW_FADE_MS,
                            );
                        }
                    }
                }
            }
        }
        if !self.dust.is_empty() {
            ensure_dust_texture(gfx);
            for d in &self.dust {
                let t = ((now - d.start) / d.life).clamp(0.0, 1.0) as f32;
                let inv = 1.0 - t;
                let size = d.size0 + (d.size1 - d.size0) * (1.0 - inv * inv);
                let alpha = d.alpha * (t * 5.0).min(1.0) * inv * inv;
                if alpha <= 0.01 {
                    continue;
                }
                let p = d.pos + d.vel * ((now - d.start) as f32 * 0.001) - Vec2::new(0.0, d.ground + size * 0.2);
                let half = size * 0.5;
                let c = [1.0, 1.0, 1.0, alpha];
                let verts = [
                    gfx::Vertex { pos: [p.x - half, p.y - half * 0.65, 0.0], uv: [0.0, 0.0], color: c },
                    gfx::Vertex { pos: [p.x + half, p.y - half * 0.65, 0.0], uv: [1.0, 0.0], color: c },
                    gfx::Vertex { pos: [p.x + half, p.y + half * 0.65, 0.0], uv: [1.0, 1.0], color: c },
                    gfx::Vertex { pos: [p.x - half, p.y + half * 0.65, 0.0], uv: [0.0, 1.0], color: c },
                ];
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
            self.effects.draw_attached(
                &self.vfs,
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
        if let Some(sky) = &sky {
            air::before(f, sky);
        }
        let sand = gfx
            .look()
            .sand
            .max(match gfx.front {
                Some((air::Gust::Sand, [come, gone])) => come * (1.0 - gone),
                _ => 0.0,
            });
        air::sand(gfx, f, (view_min, view_max), now / 1000.0, sand, |p| {
            self.world.dry(p)
        });
        // `CXpDivineIntervention`: Monk Oblivion 32 Prayer Beads centered on screen.
        let screen_center =
            camera.origin + Vec2::new(size.0 as f32, size.1 as f32) / (2.0 * camera.scale);
        let bead_scale = if size.0 <= 800 { 0.8 } else { 1.0 };
        // `endurexpscreen/1.c3` is a 1024×768 quad (shown 1.21× by its motion) that the client
        // drew 1:1 on a 1024×768 screen; cover any screen the same way, whatever the zoom.
        let cover = (size.0 as f32 / 1024.0).max(size.1 as f32 / 768.0) / camera.scale;
        // CHero::ReplaceStatus uses screen-fixed Ninja effects, separate from the role aura.
        let overlay = if self.hero.vortex(now) {
            self.effects.draw_screen(
                &self.vfs,
                gfx,
                f,
                "cyclonehanddart",
                screen_center,
                cover,
                now,
                true,
            );
            None
        } else if now < self.status.fatal_strike_until {
            self.effects.draw_screen(
                &self.vfs,
                gfx,
                f,
                "endurexpscreen",
                screen_center,
                cover,
                now,
                true,
            );
            Some((
                skill::FATAL_DIGITS[self.fatal_kills.min(9) as usize],
                true,
                now,
            ))
        } else if self.fatal_fade > 0.0 && now - self.fatal_fade < 2500.0 {
            Some(("a-endurexpdisappear", false, now - self.fatal_fade))
        } else {
            None
        };
        if let Some((name, repeat, age)) = overlay {
            self.effects.draw_screen(
                &self.vfs,
                gfx,
                f,
                name,
                screen_center,
                1.0 / camera.scale,
                age,
                repeat,
            );
        }
        for (effect, start) in &self.gift_fx {
            // The flowers are offset to the middle from the top left, the gifts' light isn't.
            let from = if effect == "dot_cha_lig" {
                screen_center
            } else {
                camera.origin
            };
            self.effects.draw_screen(
                &self.vfs,
                gfx,
                f,
                effect,
                from,
                cover,
                now - start,
                false,
            );
        }
        if let Some((effect, start)) = self.region_title.playing {
            self.effects.draw_screen(
                &self.vfs,
                gfx,
                f,
                effect,
                screen_center,
                1.0 / camera.scale,
                now - start,
                false,
            );
        }
        if now < self.status.oblivion_until {
            let age = now - self.oblivion_start;
            self.effects.draw_once(
                &self.vfs,
                gfx,
                f,
                "wumo_onap",
                screen_center,
                0.0,
                None,
                age,
                0.0,
            );
            self.effects
                .draw(&self.vfs, gfx, f, "wumo_oncyc", screen_center, None, now);
            let burst_y = screen_center.y + 213.0 * bead_scale;
            for k in 1..=self.status.oblivion_beads {
                let x = screen_center.x + oblivion_bead_x(k, bead_scale);
                self.effects.draw(
                    &self.vfs,
                    gfx,
                    f,
                    "wumo_godcyc",
                    Vec2::new(x, burst_y),
                    None,
                    now,
                );
            }
            if self.status.oblivion_beads > 0 && now - self.oblivion_last_bead < 900.0 {
                let x = screen_center.x + oblivion_bead_x(self.status.oblivion_beads, bead_scale);
                self.effects.draw_once(
                    &self.vfs,
                    gfx,
                    f,
                    "wumo_godap",
                    Vec2::new(x, burst_y),
                    0.0,
                    None,
                    now - self.oblivion_last_bead,
                    0.0,
                );
            }
        } else if self.oblivion_fade > 0.0 && now - self.oblivion_fade < 1200.0 {
            self.effects.draw_once(
                &self.vfs,
                gfx,
                f,
                "wumo_ondis",
                screen_center,
                0.0,
                None,
                now - self.oblivion_fade,
                0.0,
            );
        }
        // `CPlayer::Show` hands `CZoomNum` a point 100 px over the feet, and it draws 3D quads
        // there in the scene, so the zoom sizes them with everything else.
        for m in &self.monsters {
            for n in &m.numbers {
                n.draw(
                    &self.effects,
                    gfx,
                    f,
                    m.pos - Vec2::new(0.0, m.lift + zoomnum::ABOVE_FEET),
                    now,
                );
            }
        }
        for n in &self.hero_numbers {
            n.draw(
                &self.effects,
                gfx,
                f,
                self.hero.pos - Vec2::new(0.0, self.hero.lift() + zoomnum::ABOVE_FEET),
                now,
            );
        }
        for p in &self.online.peers {
            for n in &p.numbers {
                n.draw(
                    &self.effects,
                    gfx,
                    f,
                    p.hero.pos - Vec2::new(0.0, p.hero.lift() + zoomnum::ABOVE_FEET),
                    now,
                );
            }
        }
    }

    /// The windows, the figure on the equipment page, then the tip.
    fn build_ui(&mut self, gfx: &mut Gfx, camera: &Camera, screen: Vec2, dpi: f32, now: f64) {
        if let Some(rx) = &self.minimap {
            if let Ok(img) = rx.try_recv() {
                gfx.upload("minimap", &img);
                self.minimap = None;
            } else {
                gfx.remove("minimap");
            }
        }
        if self.editing() {
            self.ui.clear(&mut self.hud_frame, screen, dpi);
            self.ui_frame.clear();
            self.ui_frame.snap = dpi;
            self.draw_editor(gfx, camera, screen, dpi);
            self.build_gm(gfx, screen, dpi, now);
            return;
        }
        let active_xp = self.status.active_xp.filter(|xp| now < xp.until);
        let xp_skills: Vec<u32> = if self.hero.xp_ready(now) {
            self.hero
                .skills
                .iter()
                .filter_map(|&s| {
                    let magic = self.ui.magics.get(&s.id)?;
                    (magic.tab == skill::Tab::Xp && self.can_cast(s, magic)).then_some(s.id)
                })
                .collect()
        } else if let Some(id) = self.continued_xp(now) {
            vec![id]
        } else {
            Vec::new()
        };
        self.ui.me.clone_from(&self.hero.name);
        self.ui.set_self_portrait(self.hero.body, self.hero.face);
        let hide_tags = self.front_strength(now) > 0.1;
        let f = &mut self.hud_frame;
        let (vfs, db, effects) = (&self.vfs, &self.db, &mut self.effects);
        let (model, alt_model, peer_model) =
            (&mut self.model, &mut self.alt_model, &mut self.peer_model);
        let cards = (!self.hero.dead()).then(|| ui::cards::of(&self.status, now));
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
                if let Some((_, model)) = peer_model.as_mut() {
                    sheet_figure(model, vfs, db, effects, gfx, f, feet, now);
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
            active_xp,
            &xp_skills,
            cards,
            effects,
            (&self.vfs, &self.db),
            figure,
            view_figure,
        );
        self.ui_frame.clear();
        self.ui_frame.snap = dpi;
        if let Some(front) = &self.front {
            front.draw(gfx, &mut self.ui_frame, screen, now);
        }
        let to_screen = |p: Vec2| world_to_ui(p, camera, dpi);
        let snap = |v: f32| v.round() / dpi;
        let line = snap(text::PX * dpi);
        if !hide_tags {
            let hero_head = to_screen(self.hero.bubble_world_pos());
            self.ui.speech_bubble(
                gfx,
                &mut self.ui_frame,
                self.ui.chat_bubble.as_ref(),
                hero_head,
                self.hero.dir(),
                screen,
                dpi,
                now,
            );
            for p in &self.online.peers {
                let head = to_screen(p.hero.bubble_world_pos());
                self.ui.speech_bubble(
                    gfx,
                    &mut self.ui_frame,
                    p.bubble.as_ref(),
                    head,
                    p.hero.dir(),
                    screen,
                    dpi,
                    now,
                );
            }
            for m in &self.monsters {
                let head = m.pos - Vec2::new(0.0, m.lift + m.height());
                self.ui.speech_bubble(
                    gfx,
                    &mut self.ui_frame,
                    m.bubble.as_ref(),
                    to_screen(head),
                    m.dir(),
                    screen,
                    dpi,
                    now,
                );
            }
        }
        if let Some((at, size)) = self.settings.bounds(screen) {
            self.ui.cover(at, size);
        }
        self.ui.overlay(gfx, f, &self.hero, dpi);
        let world_mouse = camera.origin + self.ui.mouse * dpi / camera.scale;
        let free = self.ui.mouse.x >= 0.0 && !self.ui.over_ui() && !self.ui.dragging();
        let hovered_ground = free.then(|| self.ground_at(world_mouse)).flatten();
        // `C2DMapItem::Show`: name centred above the item, which the zoom moves but doesn't size.
        // Always shown (like role names) with the hovered item drawn last so it stays readable.
        if !hide_tags {
            let draw_item_tag =
                |gfx: &mut Gfx, ui_frame: &mut gfx::Frame, map_icons: &tq::map::AniTable, ui: &ui::Ui, world: &World, g: &GroundItem| {
                    let key1 = g.type_id.to_string();
                    let key2 = (3_000_000 + g.type_id).to_string();
                    let icon_h = Self::ground_item_section(map_icons, &key1, &key2)
                        .and_then(|s| map_icons.get(s, 0))
                        .and_then(|p| gfx.texture_size(p))
                        .map_or(52.0, |sz| Self::ground_item_draw_size(sz).y);
                    let anchor = world.cell_to_world(g.cell)
                        - Vec2::new(0.0, world.stacked(g.cell) as f32 + icon_h * 0.5);
                    let head = to_screen(anchor);
                    if head.x < -100.0
                        || head.x > screen.x + 100.0
                        || head.y < 0.0
                        || head.y > screen.y + 40.0
                    {
                        return;
                    }
                    let top = Vec2::new(head.x, head.y - line);
                    ui.ground_label(gfx, ui_frame, g.type_id, top, dpi);
                };
            for (i, g) in self.ground.iter().enumerate() {
                if hovered_ground != Some(i) {
                    draw_item_tag(
                        gfx,
                        &mut self.ui_frame,
                        &self.map_icons,
                        &self.ui,
                        &self.world,
                        g,
                    );
                }
            }
            if let Some(i) = hovered_ground {
                draw_item_tag(
                    gfx,
                    &mut self.ui_frame,
                    &self.map_icons,
                    &self.ui,
                    &self.world,
                    &self.ground[i],
                );
            }
        }
        let hovered_role = self.hovered;
        let on_screen = |head: Vec2| {
            head.x >= -100.0
                && head.x <= screen.x + 100.0
                && head.y >= 0.0
                && head.y <= screen.y + 40.0
        };
        let draw_monster_tag = |gfx: &mut Gfx, ui_frame: &mut gfx::Frame, m: &Monster| {
            // Over the figure's own top rather than `CPlayer::ShowLife`'s zoom height, which
            // lands in tall models and floats over small ones: the bar (`ShowLife`'s 50 × 4 px
            // and colours, zoomed), then the name (`ShowName`'s gap: 7 px for monsters, 5 px for
            // guards).
            let head = to_screen(m.pos - Vec2::new(0.0, m.lift + m.height()));
            if !on_screen(head) {
                return;
            }
            let size = (Vec2::new(50.0, 4.0) * camera.scale).round() / dpi;
            let at = Vec2::new(
                head.x - snap(size.x * dpi / 2.0),
                head.y - snap(4.0 * dpi) - size.y,
            );
            kit::fill(gfx, ui_frame, at, size, argb(0x557f7f7f));
            let fill = snap(size.x * dpi * m.hp as f32 / m.kind.life as f32);
            kit::fill(gfx, ui_frame, at, Vec2::new(fill, size.y), argb(0xffb80303));
            if !self.ui.prefs.monsters {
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
            let gap = if m.kind.guard { 5.0 } else { 7.0 };
            let top = Vec2::new(head.x, at.y - snap((gap + text::PX) * dpi));
            self.ui.role_name(
                gfx,
                ui_frame,
                &m.kind.name,
                argb(color),
                argb(shadow),
                top,
                dpi,
            );
        };
        let draw_player_tag = |gfx: &mut Gfx,
                               ui_frame: &mut gfx::Frame,
                               anchor: Vec2,
                               name: &str,
                               infamy: net::Infamy,
                               donated: u64,
                               flowers: Option<net::FlowerMark>| {
            let head = to_screen(anchor);
            if !on_screen(head) {
                return;
            }
            let top = Vec2::new(head.x, head.y - snap(4.0 * dpi) - line);
            let (color, shadow) = name_colors(infamy, now);
            let badge = self.ui.noble_badge(gfx, ui_frame, name, donated, top, dpi);
            if let Some(mark) = flowers {
                self.ui
                    .flower_mark(gfx, ui_frame, name, mark, top, badge, dpi, now);
            }
            self.ui
                .role_name(gfx, ui_frame, name, argb(color), argb(shadow), top, dpi);
        };
        // Names are always on by default (like `CPlayer::s_bShowName`); draw the hovered role last
        // so it stays readable when tags overlap.
        if !hide_tags {
            for (i, m) in self.monsters.iter().enumerate() {
                if m.alive() && !matches!(hovered_role, Some(Unit::Monster(h)) if h == i) {
                    draw_monster_tag(gfx, &mut self.ui_frame, m);
                }
            }
            // NPC names always show above their heads in yellow; booths show their number or hawk.
            for n in &self.online.npcs {
                let (label, color) = if let Some(num) = n.booth {
                    match &n.booth_sign {
                        Some((_, hawk)) if !hawk.is_empty() => (hawk.clone(), argb(0xff00ffff)),
                        Some((owner, _)) => {
                            let owner_name = if *owner == self.online.id {
                                self.hero.name.as_str()
                            } else {
                                self.online
                                    .peers
                                    .iter()
                                    .find(|p| p.id == *owner)
                                    .map_or("", |p| p.name.as_str())
                            };
                            (
                                data::text("booth_title").replace("%s", owner_name),
                                argb(0xffffff00),
                            )
                        }
                        None => (
                            data::text("booth_number").replace("%s", &num.to_string()),
                            argb(0xffe0c070),
                        ),
                    }
                } else {
                    (n.name.clone(), argb(0xffffff00))
                };
                if label.is_empty() {
                    continue;
                }
                if let Some(num) = n.booth {
                    // Original Conquer booth signboard (`CPlayer::ShowBoothNumber`, `ini/booth.ini`).
                    let bg_path = "data/interface/Style01/Stall/NumBG.dds";
                    let at = to_screen(n.pos + Vec2::new(-25.0, -100.0 - n.ground));
                    let s = camera.scale / dpi;
                    if on_screen(at) && gfx.texture_size(bg_path).is_some() {
                        self.ui_frame.quad(
                            bg_path,
                            at,
                            Vec2::new(64.0, 64.0) * s,
                            [0.0, 0.0, 1.0, 1.0],
                            [1.0; 4],
                        );
                        let digits = num.to_string();
                        let count = digits.len() as i32;
                        let step_x = 12.0 * s;
                        let step_y = -5.0 * s;
                        let half = if count == 1 {
                            0
                        } else {
                            let h = (count / 2) * 12;
                            if count % 2 > 0 { h + 6 } else { h }
                        } as f32;
                        let (base_x, base_y) = if count == 1 { (13.0, 12.0) } else { (18.0, 15.0) };
                        let mut dx = at.x + (base_x - half) * s;
                        let mut dy = at.y + base_y * s;
                        for ch in digits.bytes() {
                            if ch.is_ascii_digit() {
                                let dpath =
                                    format!("data/interface/Style01/Stall/{}.dds", ch as char);
                                if gfx.texture_size(&dpath).is_some() {
                                    self.ui_frame.quad(
                                        &dpath,
                                        Vec2::new(dx, dy),
                                        Vec2::new(16.0 * s, 32.0 * s),
                                        [0.0, 0.0, 1.0, 1.0],
                                        [1.0; 4],
                                    );
                                }
                                dx += step_x;
                                dy += step_y;
                            }
                        }
                    }
                    continue;
                }
                let head = to_screen(n.pos - Vec2::new(0.0, n.ground + n.height));
                if on_screen(head) {
                    let top = Vec2::new(head.x, head.y - snap(4.0 * dpi) - line);
                    self.ui.role_name(
                        gfx,
                        &mut self.ui_frame,
                        &label,
                        color,
                        argb(0xff000000),
                        top,
                        dpi,
                    );
                }
            }
            for s in &self.online.steeds {
                let head = to_screen(s.bubble_world_pos(&self.world));
                if on_screen(head) {
                    let top = Vec2::new(head.x, head.y - snap(4.0 * dpi) - line);
                    let label = data::text("steed_tag").replace("%s", &s.name);
                    self.ui.role_name(
                        gfx,
                        &mut self.ui_frame,
                        &label,
                        argb(0xffffe680),
                        argb(0xff000000),
                        top,
                        dpi,
                    );
                }
            }
            for (i, p) in self.online.peers.iter().enumerate() {
                if self.ui.prefs.players && !matches!(hovered_role, Some(Unit::Peer(h)) if h == i) {
                    draw_player_tag(
                        gfx,
                        &mut self.ui_frame,
                        p.hero.bubble_world_pos(),
                        &p.name,
                        p.hero.infamy,
                        p.donated,
                        p.flower_mark,
                    );
                }
            }
            if !matches!(hovered_role, Some(Unit::Hero)) {
                draw_player_tag(
                    gfx,
                    &mut self.ui_frame,
                    self.hero.bubble_world_pos(),
                    &self.hero.name,
                    self.hero.infamy,
                    self.ui.nobility.total,
                    self.ui.gifts.mark,
                );
            }
            match hovered_role {
                Some(Unit::Monster(i)) => {
                    draw_monster_tag(gfx, &mut self.ui_frame, &self.monsters[i]);
                }
                Some(Unit::Peer(i)) => {
                    let p = &self.online.peers[i];
                    let anchor = p.hero.bubble_world_pos();
                    let head = to_screen(anchor);
                    if on_screen(head) {
                        let top = Vec2::new(head.x, head.y - snap(4.0 * dpi) - line);
                        self.ui.role_face(
                            gfx,
                            &mut self.ui_frame,
                            &p.name,
                            p.hero.body,
                            p.face,
                            top,
                            camera.scale,
                            dpi,
                        );
                    }
                    draw_player_tag(
                        gfx,
                        &mut self.ui_frame,
                        anchor,
                        &p.name,
                        p.hero.infamy,
                        p.donated,
                        p.flower_mark,
                    );
                }
                Some(Unit::Hero) => {
                    let anchor = self.hero.bubble_world_pos();
                    let head = to_screen(anchor);
                    if on_screen(head) {
                        let top = Vec2::new(head.x, head.y - snap(4.0 * dpi) - line);
                        self.ui.role_face(
                            gfx,
                            &mut self.ui_frame,
                            &self.hero.name,
                            self.hero.body,
                            self.hero.face,
                            top,
                            camera.scale,
                            dpi,
                        );
                    }
                    draw_player_tag(
                        gfx,
                        &mut self.ui_frame,
                        anchor,
                        &self.hero.name,
                        self.hero.infamy,
                        self.ui.nobility.total,
                        self.ui.gifts.mark,
                    );
                }
                Some(Unit::Npc(_)) | None => {}
            }
        }
        if let Some(left) = self.hero.revive_ms(now) {
            self.ui
                .revival(gfx, &mut self.hud_frame, &self.effects, left);
        } else if !self.hero.dead() {
            self.ui.booth_buttons(gfx, &mut self.hud_frame);
            if self.ui.prefs.kills && !self.ui.booth_active() {
                self.kills
                    .draw(&self.effects, gfx, &mut self.ui_frame, screen, now);
            }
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
    }

    fn pointer_frame(&mut self, camera: &Camera, now: f64) -> Option<(usize, usize)> {
        let world_mouse = self.game_mouse(camera)?;
        let kind = if !self.editing() && self.settings.over(self.ui.mouse) {
            if self.settings.over_control(self.ui.mouse) {
                Pointer::Button
            } else {
                Pointer::Normal
            }
        } else if self.gm.open && (self.editing() || self.gm.board.over(self.ui.mouse)) {
            let mouse = self.ui.mouse;
            if self.gm.board.over_control(mouse) || self.editing() && self.editor_over() {
                Pointer::Button
            } else {
                Pointer::Normal
            }
        } else if self.ui.dragging() {
            Pointer::Normal
        } else if self.ui.picking_view && !self.ui.over_ui() {
            Pointer::View
        } else if self.ui.over_button() {
            Pointer::Button
        } else if self.ui.over_ui() {
            Pointer::Normal
        } else if let Some(u) = self.unit_at(world_mouse, |u| self.clickable(u, self.ctrl)) {
            match u {
                Unit::Monster(_) => Pointer::Attack,
                Unit::Peer(i)
                    if !self.online.peers[i].hero.dead()
                        && self.may_attack(&self.online.peers[i]) =>
                {
                    Pointer::Attack
                }
                _ => Pointer::Button,
            }
        } else if self.ground_at(world_mouse).is_some() {
            Pointer::Pickup
        } else {
            Pointer::Normal
        };
        if kind != self.pointer.0 {
            self.pointer = (kind, now);
        }
        let kind = if self.cursors[kind as usize].is_some() {
            kind
        } else {
            Pointer::Normal
        };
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
            Hit::XpSpell(skill::BLESS) => self.pray(now),
            Hit::XpSpell(id) => {
                self.sound.click(&self.vfs);
                if !self.hero.dead()
                    && matches!(id, skill::CANNON_BARRAGE_ID | skill::BLACKBEARDS_RAGE_ID)
                {
                    if self.continued_xp(now) == Some(id) {
                        self.armed_xp = Some(id);
                    } else if self.hero.xp_ready(now)
                        && let Some((skill, magic, rank)) = self.spell_rank(id)
                        && self.can_cast(skill, magic)
                    {
                        let duration = (rank.step_secs as f64 * 1000.0).max(20_000.0);
                        self.hero.consume_xp(now);
                        self.status.active_xp = Some(ActiveXp::new(id, now, duration));
                        self.armed_xp = Some(id);
                    }
                    return;
                }
                let instant = self.ui.magics.get(&id).is_some_and(|m| {
                    matches!(
                        m.sort,
                        skill::HEAL
                            | skill::SPARK
                            | skill::FLURRY
                            | skill::MEDITATE
                            | skill::VORTEX
                            | skill::OBLIVION
                            | skill::ROAR_SORT
                            | skill::WARCRY_SORT
                    ) || (m.sort == skill::STATUS
                        && m.target != 0
                        && m.target & skill::CORPSE_TARGET == 0)
                        || (m.sort == skill::AREA && m.target & skill::AT_CELL == 0)
                });
                if instant && !RAISING.contains(&id) {
                    self.armed_xp = None;
                    self.aim_spell(id, self.hero.pos, now);
                } else {
                    self.armed_xp = Some(id);
                }
            }
            Hit::Ride => self.ride(now),
            Hit::Potion(slot) => {
                if now >= self.status.no_potion_until
                    && !self.hero.dead()
                    && self.hero.hp > 0
                    && let Some((hp, mp)) = self.ui.drink_potion(slot)
                {
                    let stats = self.hero.stats(self.ui.worn_items());
                    self.hero.hp = self.hero.hp.saturating_add(hp).min(stats.max_hp);
                    self.hero.mp = self.hero.mp.saturating_add(mp).min(stats.max_mp);
                }
            }
            Hit::Walk(pos, travel) => {
                self.pickup = None;
                self.target = None;
                self.foe = None;
                self.spell = None;
                self.landing_action = None;
                self.pending_jump_mark = None;
                self.hero.travel_to(pos, travel);
                self.mark_walk(pos, now);
            }
            Hit::Drop(slot) => self.drop_item(slot, world_mouse),
            Hit::Revive => {
                self.sound.click(&self.vfs);
                self.send(net::Up::Revive);
            }
            Hit::Quit => self.quit = true,
            Hit::SwitchHero => self.switch_hero = true,
            Hit::Missed | Hit::Handled => {}
        }
    }

    fn spawn_dust_burst(&mut self, pos: Vec2, count: usize, spread: f32, now: f64) {
        let ground = self.world.stacked(self.world.world_to_cell(pos)) as f32;
        for k in 0..count {
            let phase = self.rng.below(10_000) as f32 / 10_000.0;
            let angle = (k as f32 / count.max(1) as f32 + phase * 0.35) * std::f32::consts::TAU;
            let dir = Vec2::new(angle.cos(), angle.sin() * 0.6);
            let r = (0.55 + phase * 0.65) * spread.max(32.0);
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

    /// The steed goes the moment its rider leaves it, in a puff of dust.
    fn steed_leaves(&mut self, now: f64) {
        self.spawn_dust_burst(self.hero.pos, 7, 26.0, now);
    }

    /// Gets on the steed or off it, going on where the hero was going.
    /// Dismounting in mid-air waits for touchdown; mounting in mid-air brings the horse along
    /// the ground while the rider drops onto the saddle.
    fn ride(&mut self, now: f64) {
        if self.hero.dead()
            || self.hero.vortex(now)
            || self.hero.flying(now)
            || self.status.held(now)
        {
            return;
        }
        if self.hero.mounted {
            if self.hero.airborne() {
                self.hero.wait_dismount = !self.hero.wait_dismount;
                return;
            }
            self.dismount_now(now);
            return;
        }
        if self.ui.inv.steed().is_none() {
            self.ui.notice("need_steed");
            return;
        }
        if let Some(i) = self
            .online
            .steeds
            .iter()
            .position(|s| s.owner == self.online.id)
        {
            self.hero.stop_gesture(now);
            if self.ui.inv.crop().is_none() {
                self.target = None;
                self.foe = None;
                self.spell = None;
            }
            let dist = (self.online.steeds[i].cell - self.hero.cell)
                .abs()
                .max_element();
            self.send_cast(skill::RIDING_ID, net::Aim::Me);
            if dist <= rules::gear::STEED_VAULT_CELLS {
                let steed = self.online.steeds.remove(i);
                let old_pos = self.hero.pos;
                self.hero.pos = steed.pos;
                self.hero.cell = steed.cell;
                self.hero.wait_dismount = false;
                self.hero.mounted = true;
                self.hero.begin_vault_mount(now, old_pos, steed.facing);
                self.spawn_dust_burst(old_pos, 4, 14.0, now);
                self.spawn_dust_burst(steed.pos, 6, 22.0, now);
                self.sync_steed();
                self.refresh_model();
                self.sound.play(&self.vfs, "sound/Rpet_up_down.wav");
            } else {
                let s = &mut self.online.steeds[i];
                let pos = s.pos;
                s.begin_transition(false, true, now, 10.0, 280.0);
                self.spawn_dust_burst(pos, 6, 28.0, now);
            }
            return;
        }
        if self
            .cooldowns
            .get(&skill::RIDING_ID)
            .is_some_and(|&until| now < until)
        {
            return;
        }
        self.hero.stop_gesture(now);
        // The next blow would throw it off again.
        if self.ui.inv.crop().is_none() {
            self.target = None;
            self.foe = None;
            self.spell = None;
        }
        self.send_cast(skill::RIDING_ID, net::Aim::Me);
        self.hero.wait_dismount = false;
        self.hero.mounted = true;
        if self.hero.airborne() {
            self.hero.begin_air_mount(now, &self.world);
        } else {
            self.spawn_dust_burst(self.hero.pos, 7, 26.0, now);
        }
        self.sync_steed();
        self.refresh_model();
        self.sound.play(&self.vfs, "sound/Rpet_up_down.wav");
    }

    fn dismount_now(&mut self, now: f64) {
        self.send_cast(skill::RIDING_ID, net::Aim::Me);
        self.steed_leaves(now);
        self.hero.mounted = false;
        self.hero.begin_dismount_hop(now);
        self.hero.clear_mount_state();
        let until = now + rules::gear::RIDING_COOLDOWN_MS;
        self.cooldowns.insert(skill::RIDING_ID, until);
        self.ui.cast(skill::RIDING_ID, now, until);
        self.sync_steed();
        self.refresh_model();
        self.sound.play(&self.vfs, "sound/Rpet_up_down.wav");
    }

    /// Dismounts leaving the steed parked on the map, or cancels a recall charge.
    fn park_steed(&mut self, now: f64) {
        if self.hero.dead()
            || self.hero.vortex(now)
            || self.hero.flying(now)
            || self.status.held(now)
        {
            return;
        }
        if self.hero.mounted {
            if self.hero.airborne() {
                return;
            }
            let Some(steed_item) = self.ui.inv.steed() else {
                return;
            };
            self.send(net::Up::ParkSteed {
                facing: self.hero.facing(),
            });
            let mount = rules::gear::steed_mount_id(steed_item);
            self.online.steeds.retain(|s| s.owner != self.online.id);
            if let Some(mut s) = online::Steed::spawn(
                &self.vfs,
                &self.db,
                &self.world,
                self.online.id,
                self.hero.name.clone(),
                mount,
                self.hero.cell,
                self.hero.facing(),
                true,
                now,
            ) {
                s.pos = self.hero.pos;
                s.move_from = self.hero.pos;
                s.move_to = self.hero.pos;
                s.start_sit_from_stand(now);
                self.online.steeds.push(s);
                self.spawn_dust_burst(self.hero.pos, 6, 24.0, now);
            }
            self.hero.mounted = false;
            self.hero.begin_dismount_hop(now);
            self.hero.clear_mount_state();
            self.sync_steed();
            self.refresh_model();
            self.sound.play(&self.vfs, "sound/Rpet_up_down.wav");
            return;
        }
        if let Some(i) = self
            .online
            .steeds
            .iter()
            .position(|s| s.owner == self.online.id && s.charging)
        {
            self.send(net::Up::ParkSteed {
                facing: self.hero.facing(),
            });
            let s = &mut self.online.steeds[i];
            let pos = s.pos;
            s.begin_transition(true, false, now, -9.0, 340.0);
            s.move_ms = 0.0;
            self.spawn_dust_burst(pos, 6, 26.0, now);
        }
    }

    /// Prays for Lucky Time in the pose the hero holds, or sits down to; again, it stands up.
    fn pray(&mut self, now: f64) {
        if self.hero.dead() || self.hero.vortex(now) || self.status.held(now) {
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
        if !self
            .hero
            .gesture(action, now, &self.vfs, &self.db, &mut self.model)
        {
            return false;
        }
        self.target = None;
        self.foe = None;
        self.pickup = None;
        self.sound.action(&self.vfs, 3, self.model.stance(), action);
        true
    }

    fn perform_action(&mut self, action: LandingAction, now: f64) -> bool {
        if matches!(action, LandingAction::Attack) {
            self.meant_guards = self.ctrl;
        }
        if self.hero.vortex(now) {
            return false;
        }
        if self.hero.airborne() {
            self.hero.halt();
            self.target = None;
            self.foe = None;
            self.pickup = None;
            self.landing_action = Some(action);
            return true;
        }
        match action {
            LandingAction::Attack => self.attack_nearest(now),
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
        self.pickup = None;
        self.target = None;
        self.landing_action = None;
        let to = self.hero.pos + rules::geo::screen(step.as_vec2() * KEY_LEAD);
        if charge && self.hero.mounted {
            self.hero.charge_to_point(to);
        } else {
            self.hero.walk_to_point(to);
        }
        self.keys_walking = true;
        true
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

    /// A spell's key pressed with the mouse at `p`: aimed while held if it is to be, else cast.
    fn spell_key(&mut self, id: u32, button: Button, p: Vec2, now: f64) -> bool {
        if self.ui.prefs.hold_aim && self.reach_shape(id).is_some() {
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
            if let Some(p) = mouse {
                self.aim_spell(id, p, now);
            }
        }
    }

    fn reach_shape(&self, id: u32) -> Option<reach::Shape> {
        let (_, magic, rank) = self.spell_rank(id)?;
        reach::shape(id, magic, rank)
    }

    /// The reach to draw: the spell aimed, else the one whose key is under the mouse.
    fn reach_view(&self, mouse: Option<Vec2>) -> Option<reach::View> {
        let (id, aim) = match self.aiming {
            Some((id, _)) => (id, Some(self.world.cell_at(mouse?))),
            None => (self.ui.hovered_spell()?, None),
        };
        Some(reach::View {
            shape: self.reach_shape(id)?,
            hero: self.world.cell_at(self.hero.pos),
            aim,
            lift: self.world.stacked(self.hero.cell) as f32,
        })
    }

    fn release_button(&mut self, button: Button) {
        if self.held == Some(button) {
            self.held = None;
        }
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
        if self.run_action(action, b.button, mouse, now) && !self.is_skill(action) {
            self.held = None;
        }
    }

    fn steer_to(&mut self, action: Action, pos: Vec2) {
        match action {
            Action::Jump => {
                self.hero.jump_to(self.world.world_to_cell(pos));
                self.pending_jump_mark = Some(pos);
            }
            Action::Turn => {
                self.pending_jump_mark = None;
                self.hero.turn_to(pos);
            }
            Action::Charge if self.hero.mounted => {
                self.pending_jump_mark = None;
                self.hero.charge_to_point(pos);
            }
            Action::Move | Action::Charge => {
                self.pending_jump_mark = None;
                self.hero.walk_to_point(pos);
            }
            _ => {}
        }
    }

    fn steer(&mut self, mods: ModifiersState, mouse: Option<Vec2>) {
        if self.steer_by_keys(mods.alt_key()) {
            self.drag_mark = None;
            return;
        }
        if let (Some(button), Some(pos)) = (self.held, mouse)
            && !self.editing()
            && let Some(action) = self.resolve(Binding::new(button, mods))
            && action != Action::Turn
        {
            if action == Action::Jump {
                let ground = self.world.stacked(self.world.world_to_cell(pos)) as f32;
                self.drag_mark = Some((pos, ground, true));
                if self.hero.airborne() || self.hero.busy_in_place() {
                    self.hero.clear_walk_order();
                    return;
                }
                if self.hero.busy() && !self.hero.has_walk_order() {
                    return;
                }
            } else if matches!(action, Action::Move | Action::Charge) {
                let ground = self.world.stacked(self.world.world_to_cell(pos)) as f32;
                self.drag_mark = Some((pos, ground, false));
            } else {
                self.drag_mark = None;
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
        if self.ui.shortcuts_blocked()
            || (self.hero.dead()
                && !matches!(
                    action,
                    Inventory
                        | Character
                        | Map
                        | BigMap
                        | Settings
                        | Move
                        | Jump
                        | Turn
                        | Charge
                        | Step(_)
                ))
        {
            return false;
        }
        let hit = match action {
            Settings => Hit::Settings,
            Inventory => self.ui.activate("130-1007"),
            Character => self.ui.toggle_status(),
            Map => self.ui.toggle_minimap(),
            BigMap => {
                self.ui.show_big_map(true);
                return false;
            }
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
                    let (id, name, level, body, face, spouse, donated) = (
                        p.id,
                        p.name.clone(),
                        p.hero.level,
                        p.hero.body,
                        p.face,
                        p.spouse.clone(),
                        p.donated,
                    );
                    self.ui
                        .open_pm_with(id, &name, level, body, face, spouse, donated);
                    return true;
                }
                if (action == Move || action == Charge && !self.hero.mounted || self.guard_at(pos))
                    && self.click_world(pos, now)
                {
                    return true;
                }
                self.pickup = None;
                self.target = None;
                self.landing_action = None;
                self.held = Some(button);
                self.steer_to(action, pos);
                if matches!(action, Move | Charge) {
                    self.mark_walk(pos, now);
                }
                return false;
            }
            Secondary => {
                if let Some(pos) = mouse {
                    self.right_click(pos, now);
                }
                return false;
            }
            Sit => return self.perform_action(LandingAction::Gesture(hero::SIT), now),
            Attack => return self.perform_action(LandingAction::Attack, now),
            Skill(k) => {
                let (Some(id), Some(p)) = (self.ui.quick[k], mouse) else {
                    return false;
                };
                return self.spell_key(id, button, p, now);
            }
            Ride => Hit::Ride,
            ParkSteed => {
                self.park_steed(now);
                return false;
            }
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
                if self.ui.press_rows() || self.ui.tree_right() {
                    return;
                }
                if self.ui.over_ui() || self.ui.picking_view {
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
    let ways = [
        [U].as_slice(),
        &[U, R],
        &[R],
        &[D, R],
        &[D],
        &[D, L],
        &[L],
        &[U, L],
    ];
    let mut dirs: Vec<u8> = ways
        .iter()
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
        (0..8).collect::<Vec<u8>>(),
        "each key or pair faces its own way"
    );
    assert_eq!(arrow_step(&[U, D].into()), None, "opposite keys cancel");
    assert_eq!(arrow_step(&[U, D, R].into()), arrow_step(&[R].into()));
    assert_eq!(arrow_step(&HashSet::new()), None);
}

/// `CPlayer::ShowName`'s colours for a hero's name and its shadow: black from `pk::BLACK` PK
/// points, red from `pk::RED`, else white; a blue name turns blue every other 100 ms. A name
/// too dark to read gets a 0xaaaaaa shadow.
fn name_colors(infamy: net::Infamy, now: f64) -> (u32, u32) {
    let base = if infamy.black() {
        0xff000000
    } else if infamy.red() {
        0xffff0000
    } else {
        0xffffffff
    };
    let color = if infamy.crime && (now / 100.0) as u64 % 2 == 1 {
        0xff0000ff
    } else {
        base
    };
    (
        color,
        if color == 0xff000000 {
            0xffaaaaaa
        } else {
            0xff000000
        },
    )
}

#[test]
fn hero_names_show_crimes() {
    let white = net::Infamy::default();
    assert_eq!(name_colors(white, 150.0), (0xffffffff, 0xff000000));
    assert_eq!(
        name_colors(
            net::Infamy {
                points: rules::pk::RED,
                crime: false
            },
            0.0
        )
        .0,
        0xffff0000
    );
    assert_eq!(
        name_colors(
            net::Infamy {
                points: rules::pk::BLACK,
                crime: false
            },
            0.0
        ),
        (0xff000000, 0xffaaaaaa)
    );
    let blue = net::Infamy {
        points: 0,
        crime: true,
    };
    assert_eq!(
        [50.0, 150.0, 250.0].map(|t| name_colors(blue, t).0),
        [0xffffffff, 0xff0000ff, 0xffffffff]
    );
}

/// A client colour, `0xAARRGGBB`.
fn argb(c: u32) -> [f32; 4] {
    let ch = |s: u32| ((c >> s) & 0xff) as f32 / 255.0;
    [ch(16), ch(8), ch(0), ch(24)]
}

fn bake_minimap(vfs: &Arc<Vfs>, world: &World) -> Receiver<tq::tex::Rgba> {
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
        let _ = tx.send(world::bake_minimap(
            &vfs, tw, th, &tiles, tile_px, &bridges,
        ));
    });
    rx
}

fn prepare_monsters(f: &mut Frame, jobs: &mut [(&mut Monster, Pose)], look: gfx::Graphics) {
    let meshes = &mut f.monsters;
    meshes.resize_with(jobs.len(), Default::default);

    let prepare = |jobs: &mut [(&mut Monster, Pose)], outputs: &mut [gfx::MonsterMesh]| {
        for ((m, pose), output) in jobs.iter_mut().zip(outputs) {
            let mesh = &mut output.mesh;
            mesh.clear();
            m.model().build(
                pose,
                &look,
                &mut mesh.vertices,
                &mut mesh.indices,
                &mut mesh.batches,
            );
            output.hull = hull(mesh);
            output.min = Vec2::splat(f32::INFINITY);
            output.max = Vec2::splat(f32::NEG_INFINITY);
            for v in &mesh.vertices {
                let p = Vec2::new(v.pos[0], v.pos[1]);
                output.min = output.min.min(p);
                output.max = output.max.max(p);
            }
        }
    };
    if jobs.len() < 6 {
        prepare(jobs, meshes);
    } else {
        let chunk = jobs.len().div_ceil(4);
        std::thread::scope(|scope| {
            let mut groups = jobs.chunks_mut(chunk).zip(meshes.chunks_mut(chunk));
            let (first, output) = groups.next().unwrap();
            for (group, output) in groups {
                scope.spawn(move || prepare(group, output));
            }
            prepare(first, output);
        });
    }
}

/// Picking triangles in the same space as the mesh.
fn hull(f: &gfx::RoleMesh) -> role::Hull {
    let v = &f.vertices;
    let at = |i: u32| Vec2::new(v[i as usize].pos[0], v[i as usize].pos[1]);
    role::Hull::from_tris(
        f.batches
            .iter()
            .filter(|b| !b.shadow)
            .flat_map(|b| {
                f.indices[b.first as usize..(b.first + b.count) as usize]
                    .as_chunks::<3>()
                    .0
            })
            .map(|t| [at(t[0]), at(t[1]), at(t[2])])
            .collect(),
    )
}

impl Counter {
    // CRole::Scapegoat returns to its original spot while the copy attacks.
    fn substitute(counters: &[Self], id: u32, pose: &mut Pose, now: f64) -> bool {
        let Some(c) = counters
            .iter()
            .find(|c| c.by == id && pose.feet == c.origin.feet)
        else {
            return false;
        };
        let age = c.frame(now);
        if (c.switch..c.strike).contains(&age) {
            return true;
        }
        if age < c.switch || (c.strike..c.strike + c.switch).contains(&age) {
            pose.action = 909;
            pose.frame = if age < c.switch { age } else { age - c.strike };
            pose.facing_deg = c.origin.facing_deg;
        }
        false
    }

    fn frame(&self, now: f64) -> f32 {
        (now - self.start) as f32 / 33.
    }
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
        (effects.marked, "die_paa_ass"),
        (effects.stunned, "Status_Stop_cyc"),
        (effects.disarmed, "chaos_cyc"),
        (effects.reflect, "MagicReflect"),
        (effects.barrier, "sscs_htsd_cyc"),
        (effects.prays, "LuckDiffuse"),
        (effects.blessed, "LuckAbsorb"),
    ] {
        if active {
            db.draw(vfs, gfx, f, name, at, Some(depth), now);
        }
    }
}

/// Ground effects write no depth, so each moves after the last role within `WRAP_CELLS` of it:
/// that role's body then hides what is behind it and leaves what is in front.
fn wrap_roles(order: &mut Vec<usize>, effects: &[(usize, IVec2)], roles: &[(usize, IVec2)]) {
    const WRAP_CELLS: i32 = 5;
    for &(effect, cell) in effects {
        let Some(from) = order.iter().position(|&i| i == effect) else {
            continue;
        };
        let last = roles
            .iter()
            .filter(|(_, c)| (*c - cell).abs().max_element() <= WRAP_CELLS)
            .filter_map(|(slot, _)| order.iter().position(|i| i == slot))
            .max();
        if let Some(to) = last.filter(|&to| to > from) {
            order.remove(from);
            order.insert(to, effect);
        }
    }
}

fn draw_combo(
    images: &[(u32, Pose, f64, f64, bool)],
    id: u32,
    model: &mut Model,
    gfx: &mut Gfx,
    f: &mut Frame,
    now: f64,
) {
    for (by, pose, start, lifetime, ko) in images {
        if *by == id && now >= *start && now < start + lifetime {
            // `CPlayer::ShowImage`: a Fatal Strike's still keeps `info.ini` [KOImage] Alpha=90 and
            // halves green; the rest fade.
            let tint = if *ko {
                [1.0, 0.5, 1.0, 0.9]
            } else {
                [
                    1.0,
                    1.0,
                    1.0,
                    0.42 * (1.0 - (now - start) / lifetime) as f32,
                ]
            };
            draw_model_with(model, pose, gfx, f, tint, false, false);
        }
    }
}

fn draw_clones(
    world: &World,
    hero: &Hero,
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
) {
    if hero.dead() || hero.effects.clones == 0 {
        return;
    }
    // CCloneMgr::GetStandPos tries the second ring before the first.
    let cells = [2, 1].into_iter().flat_map(|r| {
        [
            IVec2::new(r, -r),
            IVec2::new(-r, r),
            IVec2::new(r, 0),
            IVec2::new(-r, 0),
            IVec2::new(0, r),
            IVec2::new(0, -r),
            IVec2::splat(r),
            IVec2::splat(-r),
        ]
    });
    for cell in cells
        .map(|d| hero.cell + d)
        .filter(|&c| world.walkable(c))
        .take(hero.effects.clones as usize)
    {
        let feet = pose.feet + world.cell_to_world(cell) - world.cell_to_world(hero.cell);
        draw_model(model, &Pose { feet, ..*pose }, gfx, f);
    }
}

fn draw_model_with(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
    tint: [f32; 4],
    keep_shadow: bool,
    need_hull: bool,
) -> (f32, role::Hull) {
    let look = *gfx.look();
    let v0 = f.role.vertices.len();
    model.build(
        pose,
        &look,
        &mut f.role.vertices,
        &mut f.role.indices,
        &mut f.role.batches,
    );
    if !keep_shadow {
        f.role.batches.retain(|b| !b.shadow);
    }
    if tint != [1.0; 4] {
        for b in &mut f.role.batches {
            if !b.shadow {
                b.opaque = 0;
            }
        }
        for v in &mut f.role.vertices[v0..] {
            for (c, t) in v.color.iter_mut().zip(tint) {
                *c *= t;
            }
        }
    }
    let h = if need_hull {
        hull(&f.role)
    } else {
        role::Hull::default()
    };
    for b in &f.role.batches {
        gfx.texture_size(&b.texture);
    }
    let depth = gfx::ground_depth(pose.feet, pose.lift);
    f.take_role(depth);
    (depth, h)
}

fn draw_model(model: &mut Model, pose: &Pose, gfx: &mut Gfx, f: &mut Frame) -> f32 {
    draw_model_with(model, pose, gfx, f, [1.0; 4], true, false).0
}

fn draw_model_hull(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
) -> (f32, role::Hull) {
    draw_model_with(model, pose, gfx, f, [1.0; 4], true, true)
}

fn draw_model_alpha(
    model: &mut Model,
    pose: &Pose,
    gfx: &mut Gfx,
    f: &mut Frame,
    alpha: f32,
    keep_shadow: bool,
) -> f32 {
    draw_model_with(
        model,
        pose,
        gfx,
        f,
        [1.0, 1.0, 1.0, alpha],
        keep_shadow,
        false,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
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
    for (part, id) in model.glow_parts(pose.action) {
        let Some(id) = id else { continue };
        for eff in effects.role_effects(model.look(), pose.action, id) {
            let (p, dummy) = match &eff.attach {
                Some((p, d)) => (p.as_str(), Some(d.as_str())),
                None => (part, None),
            };
            let parent = model.part_matrix(p, dummy);
            effects.draw_attached(
                vfs,
                gfx,
                f,
                &eff.name,
                eff.scale,
                parent,
                pose.facing_deg,
                origin,
                pose.scale,
                Some(depth),
                now,
            );
        }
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
    let frames = model.frames(vfs, db, SHEET_ACTION) as f32;
    let pose = Pose {
        action: SHEET_ACTION,
        frame: (now as f32 / f32::from(SHEET_FRAME_MS)) % frames,
        facing_deg: 0.0,
        feet,
        lift: 0.0,
        ground: 0.0,
        scale: 1.0,
        r_weapon_scale: 1.0,
        upper: None,
        mount: None,
        mount_blend: None,
        body_tilt: None,
        mount_offset: None,
        fade: None,
    };
    let layer = draw_model_alpha(model, &pose, gfx, f, 1.0, false);
    draw_role_effects(model, &pose, effects, vfs, gfx, f, layer, now);
}

pub fn run() -> Result<()> {
    let args = args()?;
    #[cfg(target_os = "macos")]
    if args.shot.is_none() && args.frames.is_none() {
        launch_macos_bundle()?;
    }
    let mut args = args;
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
                front.lobby = Some(lobby);
                if !args.name.trim().is_empty() {
                    front.make(&args.name, 0.0)?;
                }
            }
        }
    }
    if headless_run {
        let mut game = match entered {
            Some(entered) => Game::enter(&args, vfs, entered)?,
            None => match headless_front(&mut args, front)? {
                Some(game) => game,
                None => return Ok(()),
            },
        };
        return headless(&args, &mut game);
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};

        // Winit builds the About, Hide, and Quit labels from NSProcessInfo.
        unsafe { NSProcessInfo::processInfo().setProcessName(&NSString::from_str(APP_NAME)) };
    }
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let playing = match entered {
        Some(entered) => {
            front.select = None;
            Some(Box::new(App::new(
                Game::enter(&args, vfs.clone(), entered)?,
                None,
            )))
        }
        None => None,
    };
    let mut launcher = Launcher {
        sound: playing.is_none().then(|| Sound::title(&vfs, false)),
        playing,
        cursors: cursor_art(&vfs),
        vfs,
        front,
        state: None,
        start: Instant::now(),
        frame: Frame::default(),
        mouse: Vec2::ZERO,
    };
    event_loop.run_app(&mut launcher)?;
    Ok(())
}

/// The account the client remembers: its e-mail, and a login that stands in for its password.
#[derive(Default)]
struct Saved {
    email: String,
    session: Option<String>,
}

/// The client's own folder: in `Application Support` on a Mac, the configuration folder
/// elsewhere.
fn support_dir() -> Option<PathBuf> {
    let dir = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map_or_else(
            || Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")),
            |d| Some(PathBuf::from(d)),
        )?
    };
    Some(dir.join(APP_NAME))
}

/// The language the player chose, kept beside the account.
fn saved_lang() -> Option<data::Lang> {
    let code = std::fs::read_to_string(support_dir()?.join("language")).ok()?;
    data::Lang::by_code(code.trim())
}

fn keep_lang() {
    let Some(dir) = support_dir() else { return };
    let written = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(dir.join("language"), data::lang().code()));
    if let Err(e) = written {
        eprintln!("keeping the language in {}: {e}", dir.display());
    }
}

impl Saved {
    fn file() -> Option<PathBuf> {
        Some(support_dir()?.join("account"))
    }

    fn load() -> Self {
        let text = Self::file()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .unwrap_or_default();
        let mut lines = text.lines();
        Self {
            email: lines.next().unwrap_or_default().to_string(),
            session: lines.next().filter(|s| !s.is_empty()).map(str::to_string),
        }
    }

    /// Only the player may read it: the login opens the account.
    fn store(&self) {
        let Some(file) = Self::file() else { return };
        let text = format!(
            "{}\n{}\n",
            self.email,
            self.session.as_deref().unwrap_or("")
        );
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| {
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create(true).truncate(true);
                #[cfg(unix)]
                std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
                std::io::Write::write_all(&mut options.open(&file)?, text.as_bytes())
            });
        if let Err(e) = written {
            eprintln!("keeping the account in {}: {e}", file.display());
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

/// The screens before the game, and the connection they lead to.
struct Front {
    web: String,
    server: String,
    /// The first screen: signing in, then choosing a hero; it goes over the game as it
    /// starts.
    select: Option<Box<select::Select>>,
    /// The hero creation screens, over the first one.
    create: Option<Box<create::Creation>>,
    lobby: Option<online::Lobby>,
    /// The hero going in: the server's answer and the game, loading behind the screens.
    entering: Option<std::sync::mpsc::Receiver<Answer>>,
    args: Args,
    /// The website's login for this sign-in: kept in `saved` while "Save Account" is on, else
    /// ended when the screens are done.
    session: Option<String>,
    saved: Saved,
    /// Whether `saved` lives in a file.
    keep: bool,
    vfs: Arc<Vfs>,
}

impl Front {
    /// Signs in with `--email` and `--password`, else with the remembered login, else waits
    /// for the player to.
    fn new(args: &Args, vfs: Arc<Vfs>, keep: bool) -> Result<Self> {
        let saved = if keep {
            Saved::load()
        } else {
            Saved::default()
        };
        let select = select::Select::new(vfs.clone(), &saved.email, "", 0.0)?;
        let mut front = Self {
            web: args.web.clone(),
            server: args.server.clone(),
            select: Some(Box::new(select)),
            create: None,
            lobby: None,
            entering: None,
            args: args.clone(),
            session: None,
            saved,
            keep,
            vfs,
        };
        if !args.email.is_empty() && !args.password.is_empty() {
            let (ticket, session) = online::ticket(&args.web, &args.email, &args.password, keep)?;
            front.session = session;
            front.saved = Saved {
                email: args.email.clone(),
                session: None,
            };
            front.sign_in(&ticket, &args.email, false, 0.0)?;
        } else {
            front.resume(0.0);
        }
        Ok(front)
    }

    fn select(&mut self) -> &mut select::Select {
        self.select
            .as_mut()
            .expect("the first screen lasts until the game")
    }

    fn switch_hero(&mut self) -> Result<()> {
        self.select = Some(Box::new(select::Select::new(
            self.vfs.clone(),
            &self.saved.email,
            "",
            0.,
        )?));
        self.resume(0.);
        Ok(())
    }

    /// Reuse the current login, or the saved one at startup.
    fn resume(&mut self, now: f64) {
        let Some(session) = self.session.clone().or_else(|| self.saved.session.clone()) else {
            return;
        };
        let email = self.saved.email.clone();
        let why = match online::ticket_by(&self.web, &session) {
            Ok(ticket) => match self.sign_in(&ticket, &email, self.saved.session.is_some(), now) {
                Ok(()) => {
                    self.session = Some(session);
                    return;
                }
                Err(e) => e.to_string(),
            },
            Err(e) => {
                // The website no longer knows it: the password is wanted again.
                if e.to_string() == "session_ended" {
                    self.session = None;
                    self.saved.session = None;
                    self.keep();
                }
                e.to_string()
            }
        };
        self.sign_out(&why);
    }

    fn sign_in(&mut self, ticket: &str, email: &str, remember: bool, now: f64) -> Result<()> {
        let lobby = online::Online::login(&self.server, ticket)?;
        let (heroes, slots) = (lobby.heroes.clone(), lobby.slots);
        self.select().sign_in(email, remember, heroes, slots, now);
        self.lobby = Some(lobby);
        Ok(())
    }

    fn sign_out(&mut self, note: &str) {
        self.lobby = None;
        self.create = None;
        self.select().sign_out(note);
    }

    /// Ends this sign-in's login on the website.
    fn forget(&mut self) {
        if let Some(session) = self.session.take() {
            let _ = online::forget(&self.web, &session);
        }
    }

    fn forget_unsaved(&mut self) {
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
        self.entered(now)
    }

    fn mouse_move(&mut self, p: Vec2, now: f64) {
        match &mut self.create {
            Some(s) => s.mouse_move(p, now),
            None => self.select().mouse_move(p, now),
        }
    }

    fn mouse_down(&mut self, now: f64) {
        match &mut self.create {
            Some(s) => s.mouse_down(),
            None => self.select().mouse_down(now),
        }
    }

    fn mouse_up(&mut self, now: f64) -> Result<()> {
        let decided = match &mut self.create {
            Some(s) => s.mouse_up(now).map(Decided::Create),
            None => self.select().mouse_up(now).map(Decided::Select),
        };
        self.decide(decided, now)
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
        let Some(decided) = decided else {
            return Ok(());
        };
        match decided {
            Decided::Select(select::Outcome::SignIn {
                email,
                password,
                remember,
            }) => {
                // Always a login to keep, so "Save Account" can still be turned on.
                let signed = online::ticket(&self.web, &email, &password, true).and_then(
                    |(ticket, session)| {
                        self.session = session;
                        self.sign_in(&ticket, &email, remember, now)
                    },
                );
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
            Decided::Select(select::Outcome::Remember(on)) => {
                self.saved.session = self.session.clone().filter(|_| on);
                self.keep();
            }
            Decided::Select(select::Outcome::Language) => {
                let next = (data::lang() as usize + 1) % data::Lang::ALL.len();
                data::set_lang(data::Lang::ALL[next]);
                if self.keep {
                    keep_lang();
                }
            }
            Decided::Select(select::Outcome::SignOut) => {
                self.forget();
                self.saved.session = None;
                self.keep();
                self.sign_out("");
            }
            Decided::Select(select::Outcome::Enter(name)) => {
                self.go_in(Box::new(move |lobby| lobby.enter(&name)));
            }
            Decided::Select(select::Outcome::Create) => self.make("", now)?,
            Decided::Select(select::Outcome::Swap(a, b)) => {
                if let Some(lobby) = &mut self.lobby
                    && let Err(e) = lobby.swap(a, b)
                {
                    eprintln!("moving a hero: {e:#}");
                }
            }
            Decided::Create(create::Outcome::Make {
                name,
                profession,
                body,
            }) => {
                let platform = self.select().empty_chosen() as u8;
                self.go_in(Box::new(move |lobby| {
                    lobby.create(&name, profession, body, platform)
                }));
            }
            Decided::Create(create::Outcome::Quit) => self.create = None,
        }
        Ok(())
    }

    /// Asks the server in, and loads the game if it lets the hero in, away from the screens.
    fn go_in(&mut self, enter: Enter) {
        let Some(lobby) = self.lobby.take() else {
            return;
        };
        let (args, vfs) = (self.args.clone(), self.vfs.clone());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let answer = match enter(lobby) {
                Ok(Ok(entered)) => match Game::enter(&args, vfs, entered) {
                    Ok(game) => Answer::Plays(Box::new(game)),
                    Err(e) => Answer::Broken(e),
                },
                Ok(Err((lobby, why))) => Answer::Refused(lobby, why),
                Err(e) => Answer::Dropped(e),
            };
            let _ = tx.send(answer);
        });
        self.entering = Some(rx);
    }

    /// The server's answer once it came: the game, its first screen over it, or why not on
    /// the screen the hero came from. A dropped connection signs in again, or signs out.
    fn entered(&mut self, now: f64) -> Result<Option<Game>> {
        let Some(answer) = self.entering.as_ref().and_then(|rx| rx.try_recv().ok()) else {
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
            Answer::Dropped(e) => {
                eprintln!("{e:#}");
                self.forget_unsaved();
                self.sign_out("cant_connect");
                self.resume(now);
            }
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

struct Launcher {
    playing: Option<Box<App>>,
    vfs: Arc<Vfs>,
    front: Front,
    /// The title's music, which goes on under the bars into the game.
    sound: Option<Sound>,
    cursors: [Option<CursorArt>; 5],
    state: Option<WindowState>,
    start: Instant,
    frame: Frame,
    /// The pointer, in pixels.
    mouse: Vec2,
}

impl Launcher {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Where the pointer is on the stage.
    fn stage_mouse(&self) -> Vec2 {
        let Some(s) = &self.state else {
            return Vec2::splat(-1.0);
        };
        let (camera, _) = create::Creation::view((s.config.width, s.config.height));
        camera.origin + self.mouse / camera.scale
    }

    /// Plays a click, and gives back the game once a hero plays, the first screen over it.
    fn step(&mut self, step: Result<Option<Game>>, el: &ActiveEventLoop) -> Option<App> {
        if self.front.take_clicked()
            && let Some(sound) = &mut self.sound
        {
            sound.click(&self.vfs);
        }
        match step {
            Ok(None) => None,
            Ok(Some(mut game)) => {
                if let Some(curtain) = &mut game.curtain {
                    curtain.title = self.sound.take();
                }
                Some(App::new(game, self.state.take()))
            }
            Err(e) => {
                eprintln!("{e:#}");
                el.exit();
                None
            }
        }
    }

    fn redraw(&mut self, el: &ActiveEventLoop) -> Option<App> {
        let now = self.now();
        let step = self.front.update(now);
        if let Some(app) = self.step(step, el) {
            return Some(app);
        }
        let s = self.state.as_mut()?;
        let Ok(out) = s.surface.get_current_texture() else {
            s.surface.configure(&s.gfx.device, &s.config);
            return None;
        };
        s.gfx.receive();
        let size = (s.config.width, s.config.height);
        let (camera, span) = create::Creation::view(size);
        self.front
            .draw(&mut s.gfx, &mut self.frame, span, camera.scale, now);
        let view = out.texture.create_view(&Default::default());
        let none = Frame::default();
        s.gfx
            .render(&view, size, &[(&camera, &none), (&camera, &self.frame)]);
        out.present();
        None
    }

    fn front_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) -> Option<App> {
        let now = self.now();
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(s) = &mut self.state {
                    let max = s.gfx.device.limits().max_texture_dimension_2d;
                    s.config.width = size.width.clamp(1, max);
                    s.config.height = size.height.clamp(1, max);
                    s.surface.configure(&s.gfx.device, &s.config);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = Vec2::new(position.x as f32, position.y as f32);
                let p = self.stage_mouse();
                self.front.mouse_move(p, now);
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    self.front.mouse_down(now);
                } else {
                    let step = self.front.mouse_up(now).map(|()| None);
                    return self.step(step, el);
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let dx = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x + y) * 40.0,
                    MouseScrollDelta::PixelDelta(p) => {
                        let scale = self.state.as_ref().map_or(1.0, |s| {
                            create::Creation::view((s.config.width, s.config.height))
                                .0
                                .scale
                        });
                        (p.x + p.y) as f32 / scale
                    }
                };
                self.front.scroll(dx, now);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    if event.repeat
                        && matches!(
                            code,
                            KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Escape
                        )
                    {
                        return None;
                    }
                    let step = self
                        .front
                        .key(code, event.text.as_deref(), now)
                        .map(|()| None);
                    return self.step(step, el);
                }
            }
            WindowEvent::RedrawRequested => return self.redraw(el),
            _ => {}
        }
        None
    }
}

impl ApplicationHandler for Launcher {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(app) = &mut self.playing {
            app.resumed(el);
        } else if self.state.is_none() {
            let s = open_window(el, self.vfs.clone(), &self.cursors);
            if let Some(cursor) = s.cursors[0].first() {
                s.window.set_cursor(cursor.clone());
            }
            self.state = Some(s);
            self.start = Instant::now();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if let Some(app) = &mut self.playing {
            app.window_event(el, id, event);
            if app.game.switch_hero {
                self.state = app.state.take();
                self.playing = None;
                if let Err(e) = self.front.switch_hero() {
                    eprintln!("{e:#}");
                    el.exit();
                    return;
                }
                self.sound = Some(Sound::title(&self.vfs, false));
                self.start = Instant::now();
            }
        } else if let Some(mut app) = self.front_event(el, event) {
            if let Some(s) = &app.state {
                s.window.set_cursor(CursorIcon::Default);
                app.game.gm.set_adapter(&s.adapter);
            }
            self.playing = Some(Box::new(app));
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(app) = &mut self.playing {
            app.about_to_wait(el);
        } else if let Some(s) = &self.state {
            el.set_control_flow(ControlFlow::Poll);
            s.window.request_redraw();
        }
    }
}

/// Runs the screens before the game without a window, by the script's first commands (`wait
/// MS`, `pointer X,Y` on the 1024 × 768 stage, `down`, `up`, `click`, `type TEXT`, `key
/// enter|esc|back|tab|left|right`); the rest is for the game. `None` if the script ends
/// before a hero plays.
fn headless_front(args: &mut Args, mut front: Front) -> Result<Option<Game>> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).context("no GPU")?;
    let (device, queue) = gfx::device(&adapter)?;
    let mut gfx = Gfx::new(device, queue, front.vfs.clone());
    let mut frame = Frame::default();
    let mut commands: Vec<String> = args
        .script
        .split(';')
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
        .collect();
    commands.reverse();
    let (camera, span) = create::Creation::view(args.size);
    let dt = 1000.0 / 60.0;
    let (mut now, mut wait_until, mut index) = (0.0f64, 0.0, 0);
    let shoot = |gfx: &mut Gfx, front: &mut Front, frame: &mut Frame, now, settle: bool| {
        let start = Instant::now();
        loop {
            gfx.receive();
            front.draw(gfx, frame, span, camera.scale, now);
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
        let step = front.update(now)?;
        let waiting = front.entering.is_some();
        if now >= wait_until && step.is_none() && !waiting {
            let Some(command) = commands.pop() else {
                if let Some(out) = &args.shot {
                    shoot(&mut gfx, &mut front, &mut frame, now, true)?.save(out)?;
                    println!("{}", out.display());
                }
                return Ok(None);
            };
            let (name, rest) = command.split_once(' ').unwrap_or((&command, ""));
            match name {
                "wait" => wait_until = now + rest.parse::<u32>()? as f64,
                "pointer" | "mouse" => front.mouse_move(pair(rest)?.as_vec2(), now),
                "scroll" => front.scroll(rest.parse::<f32>()? * 40., now),
                "esc" => front.key(KeyCode::Escape, None, now)?,
                "down" => front.mouse_down(now),
                "up" => front.mouse_up(now)?,
                "click" => {
                    front.mouse_down(now);
                    front.mouse_up(now)?;
                }
                "type" => front.key(KeyCode::KeyA, Some(rest), now)?,
                "key" => {
                    let key = match rest {
                        "enter" => KeyCode::Enter,
                        "esc" => KeyCode::Escape,
                        "back" => KeyCode::Backspace,
                        "tab" => KeyCode::Tab,
                        "left" => KeyCode::ArrowLeft,
                        "right" => KeyCode::ArrowRight,
                        other => bail!("unknown key {other}"),
                    };
                    front.key(key, None, now)?;
                }
                other => bail!("{other} before a hero plays"),
            }
        }
        match step {
            Some(game) => {
                commands.reverse();
                args.script = commands.join(";");
                return Ok(Some(game));
            }
            None => {}
        }
        if let Some(dir) = &args.frames {
            std::fs::create_dir_all(dir)?;
            let img = shoot(&mut gfx, &mut front, &mut frame, now, index == 0)?;
            img.save(dir.join(format!("front{index:05}.png")))?;
            index += 1;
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
    if executable.ancestors().nth(3).and_then(Path::extension) == Some("app".as_ref()) {
        return Ok(());
    }

    // Launch Services takes the Dock and Cmd-Tab name from the enclosing app bundle.
    let contents = executable
        .parent()
        .context("client executable has no parent directory")?
        .join(format!("{APP_NAME}.app/Contents"));
    let binaries = contents.join("MacOS");
    std::fs::create_dir_all(&binaries)?;
    let pid = std::process::id();
    let plist = contents.join(format!("Info.{pid}.plist"));
    std::fs::write(&plist, include_bytes!("../Info.plist"))?;
    std::fs::rename(plist, contents.join("Info.plist"))?;

    // Mission Control and Finder draw the bundle's icon file, not the one set at run time.
    if let Ok(png) = std::fs::read(Path::new(PACK_DIR).join("icon.png")) {
        let resources = contents.join("Resources");
        std::fs::create_dir_all(&resources)?;
        let path = resources.join("icon.icns");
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
        image
            .resize_exact(size, size, image::imageops::FilterType::Lanczos3)
            .write_to(
                &mut std::io::Cursor::new(&mut entry),
                image::ImageFormat::Png,
            )?;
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
        sizes.push((
            std::str::from_utf8(&icns[at..at + 4]).unwrap(),
            entry.width(),
            entry.height(),
        ));
        at += len;
    }
    assert_eq!(at, icns.len());
    assert_eq!(
        sizes,
        [
            ("ic11", 32, 32),
            ("ic12", 64, 64),
            ("ic07", 128, 128),
            ("ic13", 256, 256),
            ("ic08", 256, 256),
            ("ic14", 512, 512),
            ("ic09", 512, 512),
        ]
    );
}

fn headless(args: &Args, game: &mut Game) -> Result<()> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).context("no GPU")?;
    let (device, queue) = gfx::device(&adapter)?;
    game.gm.set_adapter(&adapter);
    let mut gfx = Gfx::new(device, queue, game.vfs.clone());
    let mut commands: Vec<(String, Option<String>, Vec<i32>)> = args
        .script
        .split(';')
        .filter_map(|c| {
            let trimmed = c.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (name, rest) = match trimmed.split_once(char::is_whitespace) {
                Some((n, r)) => (n.to_string(), Some(r.trim().to_string())),
                None => (trimmed.to_string(), None),
            };
            let nums = rest
                .iter()
                .flat_map(|s| s.split(','))
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            Some((name, rest, nums))
        })
        .collect();
    commands.reverse();
    let dt = 1000.0 / 144.0;
    let mut now = 0.0f64;
    let mut wait_until = 0.0;
    let mut index = 0;
    let mut show_cursor = false;
    let mut mouse = Vec2::ZERO;
    let started = std::time::Instant::now();
    if let Some(dir) = &args.frames {
        std::fs::create_dir_all(dir)?;
    }
    while !game.quit {
        let idle = game.curtain.is_none()
            && !game.hero.busy()
            && game.target.is_none()
            && game.strikes.is_empty()
            && game.arrows.is_empty()
            && game.spell.is_none()
            && game.casts.is_empty();
        if now >= wait_until && commands.is_empty() {
            game.held = None;
            if idle {
                break;
            }
        }
        let input_command = commands.last().is_some_and(|(name, _, _)| {
            matches!(
                name.as_str(),
                "mouse"
                    | "pointer"
                    | "aim"
                    | "devtext"
                    | "click"
                    | "ctrl-click"
                    | "down"
                    | "up"
                    | "key"
                    | "hold"
                    | "wait"
                    | "slot"
                    | "scroll"
            )
        });
        if now >= wait_until
            && (input_command || idle)
            && let Some((name, text, n)) = commands.pop()
        {
            let target = IVec2::new(*n.first().unwrap_or(&0), *n.get(1).unwrap_or(&0));
            let camera = game.camera(args.size);
            game.set_mouse(mouse, args.size);
            match name.as_str() {
                "walk" | "run" => {
                    game.hero.run = name == "run";
                    game.hero.walk_to(&game.world, target);
                }
                "jump" => game.hero.jump_to(target),
                "charge" => game.hero.charge_to_point(game.world.cell_to_world(target)),
                "leap" => game
                    .hero
                    .travel_to(game.world.cell_to_world(target), Travel::Leap),
                "far-charge" => game
                    .hero
                    .travel_to(game.world.cell_to_world(target), Travel::Charge),
                "esc" => {
                    if (game.editing() || !game.settings.escape())
                        && !game.gm_key(Some(KeyCode::Escape), None, false, false, false, now)
                    {
                        game.ui.escape();
                    }
                }
                "turn" => game.hero.turn_to(game.world.cell_to_world(target)),
                "key" if text.as_deref() == Some("shift-m") => {
                    // Held until a later `key m`, so `--shot` sees it.
                    game.press_binding(
                        Binding::new(Button::Key(KeyCode::KeyM), ModifiersState::SHIFT),
                        game.game_mouse(&camera),
                        now,
                    );
                }
                "key" => {
                    let name = text.as_deref().unwrap_or_default();
                    let mods = if name.starts_with("shift-") {
                        ModifiersState::SHIFT
                    } else {
                        ModifiersState::empty()
                    };
                    let bare = name.strip_prefix("shift-").unwrap_or(name);
                    let key = match bare {
                        "space" => KeyCode::Space,
                        "f12" => KeyCode::F12,
                        "cmd-z" | "cmd-shift-z" => KeyCode::KeyZ,
                        "cmd-d" => KeyCode::KeyD,
                        "tab" => KeyCode::Tab,
                        "home" => KeyCode::Home,
                        "delete" => KeyCode::Delete,
                        "plus" => KeyCode::Equal,
                        "minus" => KeyCode::Minus,
                        "enter" => KeyCode::Enter,
                        "up" => KeyCode::ArrowUp,
                        "down" => KeyCode::ArrowDown,
                        "left" => KeyCode::ArrowLeft,
                        "right" => KeyCode::ArrowRight,
                        _ => settings::script_key(bare)
                            .with_context(|| format!("unknown shortcut {name}"))?,
                    };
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
                    let name = text.as_deref().unwrap_or_default();
                    let key = settings::script_key(name)
                        .with_context(|| format!("unknown shortcut {name}"))?;
                    game.ui.prefs.hold_aim = true;
                    let binding = Binding::new(Button::Key(key), ModifiersState::empty());
                    game.press_binding(binding, game.game_mouse(&camera), now);
                }
                "press" => {
                    let key = text.unwrap_or_default();
                    let hit = game.ui.activate(&key);
                    game.hit(hit, Vec2::ZERO, now);
                }
                "say" => {
                    game.ui.focus_chat();
                    game.ui.chat_text(&text.unwrap_or_default());
                    game.ui.submit_chat(&game.hero.name, now);
                }
                "type" => {
                    if !game.ui.chat_focused() {
                        game.ui.focus_chat();
                    }
                    game.ui.chat_text(&text.unwrap_or_default());
                }
                "devtext" => {
                    anyhow::ensure!(
                        game.gm_key(None, text.as_deref(), false, false, false, now),
                        "No focused field"
                    );
                }
                "mouse" | "pointer" => {
                    mouse = if name == "mouse" {
                        target.as_vec2() * game.ui.scale
                    } else {
                        target.as_vec2()
                    };
                    game.set_mouse(mouse, args.size);
                    game.gm_move();
                    game.settings_move();
                    show_cursor = true;
                    game.build_view(&mut gfx, &camera, args.size, now);
                    game.pointer_frame(&camera, now);
                }
                // At the nearest monster, or at the hero named.
                "aim" => {
                    let hero = game.hero.pos;
                    let peer = text
                        .as_deref()
                        .map(|who| {
                            game.online
                                .peers
                                .iter()
                                .find(|p| p.name == who)
                                .map(|p| (p.hero.pos + p.hero.bubble_world_pos()) / 2.0)
                                .with_context(|| format!("no hero {who} in sight"))
                        })
                        .transpose()?;
                    if let Some(body) = peer.or_else(|| {
                        game.monsters
                            .iter()
                            .filter(|m| m.alive())
                            .min_by(|a, b| {
                                a.pos
                                    .distance_squared(hero)
                                    .total_cmp(&b.pos.distance_squared(hero))
                            })
                            .map(|m| m.pos - Vec2::new(0.0, m.lift + m.height() / 2.0))
                    }) {
                        mouse = (body - camera.origin) * camera.scale;
                        game.set_mouse(mouse, args.size);
                        show_cursor = true;
                        // Drawn, the monster has the shape a key's spell finds it by.
                        game.build_view(&mut gfx, &camera, args.size, now);
                    }
                }
                // The wheel over the game master's lists and the editor, in lines (up is positive).
                "scroll" => {
                    game.gm_scroll(target.x as f32, None, false);
                }
                "rdown" => {
                    game.ui.press_rows();
                }
                "rup" => game.ui.release_rows(),
                "rclick" | "down" | "up" | "click" | "ctrl-click" => {
                    let world_mouse = game.game_mouse(&camera);
                    game.build_view(&mut gfx, &camera, args.size, now);
                    let button = if name == "rclick" {
                        MouseButton::Right
                    } else {
                        MouseButton::Left
                    };
                    let mods = if name == "ctrl-click" {
                        ModifiersState::CONTROL
                    } else {
                        ModifiersState::empty()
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
                "hp" | "mp" | "exp" | "xp" | "level" => {
                    let (profession, mut level, mut exp, mut hp, mut mp, mut xp) =
                        game.become_as_is();
                    let value = n
                        .first()
                        .copied()
                        .unwrap_or(match name.as_str() {
                            "xp" => 100,
                            "level" => 1,
                            _ => 0,
                        })
                        .max(0) as u64;
                    match name.as_str() {
                        "hp" => hp = value as u32,
                        "mp" => mp = value as u32,
                        "exp" => exp = exp.saturating_add(value),
                        "xp" => xp = xp.saturating_add(value as u32),
                        _ => {
                            level = (value as u32).max(1);
                            if game.ui.worn_items().any(|item| item.level > level) {
                                bail!("remove equipment that requires a higher level first");
                            }
                            (hp, mp) = (u32::MAX, u32::MAX);
                        }
                    }
                    game.send_become(profession, level, exp, hp, mp, xp);
                }
                "hunt" => {
                    game.spell = None;
                    let hero = game.hero.pos;
                    game.target = (0..game.monsters.len())
                        .filter(|&i| game.monsters[i].alive())
                        .min_by(|&a, &b| {
                            let d = |i: usize| game.monsters[i].pos.distance_squared(hero);
                            d(a).total_cmp(&d(b))
                        });
                }
                "wait" => wait_until = now + n.first().copied().unwrap_or(0) as f64,
                "map" => {
                    let map = text
                        .as_deref()
                        .unwrap_or_default()
                        .split(',')
                        .next()
                        .unwrap_or_default()
                        .parse()
                        .map_err(anyhow::Error::msg)?;
                    game.change_map(map, Some(target), now)?;
                    game.send_teleport();
                }
                "talk" => {
                    let who = text.as_deref().unwrap_or_default();
                    let i = game
                        .online
                        .npcs
                        .iter()
                        .position(|n| {
                            n.name == who
                                || n.id.to_string() == who
                                || n.booth.is_some_and(|b| format!("booth_{b}") == who)
                        })
                        .with_context(|| format!("no NPC {who} in sight"))?;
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
                    let who = text.as_deref().unwrap_or_default();
                    let id = game
                        .online
                        .peers
                        .iter()
                        .find(|p| p.name == who)
                        .map(|p| p.id);
                    let id = id.with_context(|| format!("no hero {who} in sight"))?;
                    match name.as_str() {
                        "foe" => game.foe = Some(id),
                        "gift" => {
                            let peer = game.online.peers.iter().find(|p| p.id == id);
                            let body = peer.map_or(0, |p| p.hero.body);
                            game.ui.give_picked(id, body);
                        }
                        "invite" => game.send(net::Up::Team(net::TeamAction::Invite(id))),
                        "join" => game.send(net::Up::Team(net::TeamAction::Join(id))),
                        "viewer" => game.send(net::Up::ViewEquip { hero: id }),
                        _ => game.send(net::Up::TradeAsk { hero: id }),
                    }
                }
                "offer" => game
                    .ui
                    .trade_acts
                    .push(ui::TradeAct::Offer(target.x as usize)),
                "silver" => {
                    let amount = text
                        .as_deref()
                        .unwrap_or_default()
                        .parse()
                        .context("invalid silver amount")?;
                    game.ui.trade_acts.push(ui::TradeAct::Silver(amount));
                }
                "drop" => game.drop_item(target.x as usize, game.hero.pos),
                "give" => game.send_command(net::Command::Give([
                    target.x as u32,
                    target.y.max(1) as u32,
                ])),
                "pickup" => {
                    anyhow::ensure!(
                        game.click_ground(game.ground_pos(target), now),
                        "no ground item at {target}"
                    );
                }
                // On the dead hero named: Revive when XP is full, else Pray; or Soul Shackle.
                "raise" | "shackle" => {
                    let who = text.as_deref().unwrap_or_default();
                    let peer = game
                        .online
                        .peers
                        .iter()
                        .position(|p| p.name == who)
                        .with_context(|| format!("no hero {who} in sight"))?;
                    let spell = match name.as_str() {
                        "shackle" => skill::SOUL_SHACKLE,
                        _ if game.hero.xp_ready(now) => RAISING[0],
                        _ => RAISING[1],
                    };
                    anyhow::ensure!(game.on_the_dead(spell, peer, now), "can't {name} {who}");
                }
                "preset" => {
                    let preset = [gm::Preset::Starter, gm::Preset::Skilled, gm::Preset::Maxed];
                    let class = usize::try_from(target.x)
                        .ok()
                        .filter(|&i| i < gm::CLASS_COUNT)
                        .context("unknown preset class")?;
                    game.become_class(class, preset[target.y.clamp(0, 2) as usize]);
                }
                "slot" => {
                    if !game.ui.slottable(target.y as u32) {
                        bail!("the skill row does not take {}", target.y);
                    }
                    let slot = game
                        .ui
                        .quick
                        .get_mut(target.x as usize)
                        .context("unknown quick slot")?;
                    *slot = Some(target.y as u32);
                }
                other => bail!("unknown script command {other}"),
            }
        }
        game.set_mouse(mouse, args.size);
        game.steer(
            ModifiersState::empty(),
            game.game_mouse(&game.camera(args.size)),
        );
        game.update(now);
        gfx.receive();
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
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(list)?;
            for path in gfx.loaded() {
                writeln!(file, "{path}")?;
            }
        }
        println!(
            "{} on map {} at cell {},{}",
            out.display(),
            game.world.id,
            game.hero.cell.x,
            game.hero.cell.y
        );
    }
    Ok(())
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
    let ui = Camera {
        origin: Vec2::ZERO,
        scale: ui_scale(size),
    };
    let curtain = game.draw_curtain(gfx, size, now);
    let mut layers = vec![
        (&camera, &game.frame),
        (&ui, &game.ui_frame),
        (&ui, &game.hud_frame),
    ];
    if let (Some(c), Some(f)) = (&curtain, game.curtain.as_ref()) {
        layers.push((c, f.frame()));
    }
    let mut image = gfx.screenshot(size, &layers)?;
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
fn open_window(
    el: &ActiveEventLoop,
    vfs: Arc<Vfs>,
    cursor_art: &[Option<CursorArt>; 5],
) -> WindowState {
    let attributes = Window::default_attributes()
        .with_title(APP_NAME)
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
    let icon = std::fs::read(Path::new(PACK_DIR).join("icon.png")).ok();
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
    let surface = instance.create_surface(window.clone()).expect("surface");
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
    }))
    .expect("adapter");
    let (device, queue) = gfx::device(&adapter).expect("device");
    let size = window.inner_size();
    let caps = surface.get_capabilities(&adapter);
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format: gfx::surface_format(&caps).expect("format"),
        width: size.width.max(1),
        height: size.height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        alpha_mode: caps.alpha_modes[0],
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
    };
    surface.configure(&device, &config);
    let gfx = Gfx::new(device, queue, vfs);
    let cursors = std::array::from_fn(|kind| {
        cursor_art[kind]
            .iter()
            .flat_map(|art| &art.frames)
            .map(|frame| {
                let src = CustomCursor::from_rgba(
                    frame.image.as_raw().clone(),
                    frame.image.width() as u16,
                    frame.image.height() as u16,
                    frame.hotspot[0],
                    frame.hotspot[1],
                )
                .expect("client cursor");
                el.create_custom_cursor(src)
            })
            .collect()
    });
    WindowState {
        cursors,
        cursor: None,
        window,
        surface,
        config,
        gfx,
        adapter,
    }
}

struct WindowState {
    adapter: wgpu::Adapter,
    cursors: [Vec<CustomCursor>; 5],
    cursor: Option<(usize, usize)>,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gfx: Gfx,
}

struct App {
    game: Game,
    state: Option<WindowState>,
    occluded: bool,
    start: Instant,
    mouse: Vec2,
    mods: ModifiersState,
}

impl App {
    fn new(game: Game, state: Option<WindowState>) -> Self {
        Self {
            game,
            state,
            occluded: false,
            start: Instant::now(),
            mouse: Vec2::ZERO,
            mods: ModifiersState::empty(),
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
        self.game.ui.show_big_map(false);
        self.game.gm_let_go();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let state = open_window(el, self.game.vfs.clone(), &self.game.cursors);
        self.game.gm.set_adapter(&state.adapter);
        self.state = Some(state);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let shut = self.game.curtain.as_ref().is_some_and(|c| !c.open());
        // Keys let go behind the curtain still count, or the hero walks on after it lifts.
        let input = match &event {
            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
            WindowEvent::MouseWheel { .. } => true,
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
            _ => false,
        };
        if shut && input {
            return;
        }
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                // macOS reports a passing size far past any texture while it goes full screen.
                if let Some(s) = &mut self.state {
                    self.game.ui.prefs.fullscreen = s.window.fullscreen().is_some();
                    let max = s.gfx.device.limits().max_texture_dimension_2d;
                    s.config.width = size.width.clamp(1, max);
                    s.config.height = size.height.clamp(1, max);
                    s.surface.configure(&s.gfx.device, &s.config);
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.game.ctrl = self.mods.control_key() || self.mods.super_key();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = Vec2::new(position.x as f32, position.y as f32);
                self.place_mouse();
                self.game.gm_move();
                self.game.settings_move();
            }
            WindowEvent::CursorLeft { .. } => self.let_go(),
            WindowEvent::Focused(false) => self.lose_focus(),
            WindowEvent::MouseInput { state, button, .. } => {
                self.place_mouse();
                let mouse = self.cursor_world();
                let now = self.now();
                if state == ElementState::Pressed {
                    let full = self.game.ui.prefs.fullscreen;
                    self.game.mouse_press(button, self.mods, mouse, now);
                    if self.game.ui.prefs.fullscreen != full
                        && let Some(s) = &self.state
                    {
                        s.window.set_fullscreen(
                            (!full).then_some(winit::window::Fullscreen::Borderless(None)),
                        );
                    }
                } else {
                    self.game.mouse_release(button, mouse, now);
                }
            }
            WindowEvent::PinchGesture { delta, .. } if self.game.editing() => {
                self.game.editor_zoom((delta as f32).exp(), true);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if !self.game.editing() && self.game.settings.over(self.game.ui.mouse) {
                    return;
                }
                let (notches, pixels) = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (y, None),
                    MouseScrollDelta::PixelDelta(p) => {
                        let by = Vec2::new(p.x as f32, p.y as f32);
                        (by.y / 20.0, Some(by))
                    }
                };
                let zoom = self.mods.super_key() || self.mods.control_key();
                if self.game.gm_scroll(notches, pixels, zoom) {
                    return;
                }
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y.signum() as i32,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 20.0).round() as i32,
                };
                if self.cursor_world().is_none() {
                    return;
                }
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if self.game.ui.scroll_tree(steps) {
                    return;
                }
                if lines != 0 && self.game.ui.scroll_chat(lines) {
                    return;
                }
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 0.1,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.002,
                };
                self.game.zoom = (self.game.zoom * (1.0 + d)).clamp(0.5, 3.0);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let code = match event.physical_key {
                    PhysicalKey::Code(code) => Some(code),
                    _ => None,
                };
                if !self.game.editing()
                    && !self.game.ui.chat_focused()
                    && self.game.gm.board.focus.is_none()
                    && let Some(k) = code
                {
                    if !event.repeat
                        && !self.mods.super_key()
                        && self
                            .game
                            .capture_binding(Binding::new(Button::Key(k), self.mods))
                    {
                        return;
                    }
                    if k == KeyCode::Escape && self.game.settings.open {
                        if !event.repeat {
                            self.game.settings_release();
                            self.game.settings.escape();
                        }
                        return;
                    }
                }
                if code == Some(KeyCode::KeyI) && self.mods.super_key() && self.mods.alt_key() {
                    if !event.repeat {
                        self.game.toggle_gm();
                    }
                    self.game.held = None;
                    return;
                }
                let select = self.mods.control_key() || self.mods.super_key();
                let text = (!select && !self.mods.alt_key())
                    .then_some(event.text.as_deref())
                    .flatten();
                if self.game.gm_key(
                    code,
                    text,
                    select,
                    self.mods.shift_key(),
                    event.repeat,
                    self.now(),
                ) {
                    self.game.held = None;
                    return;
                }
                if self.game.ui.chat_focused() {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        let now = self.now();
                        if self.game.ui.chat_key(code, &self.game.hero.name, now) {
                            self.game.sound.click(&self.game.vfs);
                        }
                        if matches!(
                            code,
                            KeyCode::Escape
                                | KeyCode::Enter
                                | KeyCode::NumpadEnter
                                | KeyCode::Tab
                                | KeyCode::Backspace
                                | KeyCode::Delete
                                | KeyCode::ArrowLeft
                                | KeyCode::ArrowRight
                                | KeyCode::Home
                                | KeyCode::End
                        ) {
                            return;
                        }
                    }
                    if !self.mods.control_key()
                        && !self.mods.super_key()
                        && !self.mods.alt_key()
                        && let Some(t) = event.text.as_deref()
                    {
                        self.game.ui.chat_text(t);
                    }
                } else if !event.repeat {
                    match event.physical_key {
                        PhysicalKey::Code(KeyCode::Escape) => {
                            if self.game.aiming.take().is_none() {
                                self.game.ui.escape()
                            }
                        }
                        PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => {
                            self.game.ui.enter();
                        }
                        PhysicalKey::Code(code) if !self.mods.super_key() => {
                            let b = Binding::new(Button::Key(code), self.mods);
                            self.game.press_binding(b, self.cursor_world(), self.now());
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.game.gm.editor.key_up(code);
                    let (mouse, now) = (self.cursor_world(), self.now());
                    self.game.cast_aimed(Button::Key(code), mouse, now);
                    self.game.release_button(Button::Key(code));
                }
            }
            WindowEvent::Occluded(hidden) => self.occluded = hidden,
            WindowEvent::RedrawRequested if !self.occluded => self.redraw(),
            _ => {}
        }
        if self.game.quit {
            el.exit();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.occluded {
            // Keep the simulation and connection live without acquiring a drawable.
            self.game.update(self.now());
            if self.game.quit {
                el.exit();
            }
            el.set_control_flow(ControlFlow::wait_duration(
                std::time::Duration::from_millis(16),
            ));
        } else if let Some(s) = &self.state {
            el.set_control_flow(ControlFlow::Poll);
            s.window.request_redraw();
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
        let Ok(out) = s.surface.get_current_texture() else {
            s.surface.configure(&s.gfx.device, &s.config);
            return;
        };
        let now = self.now();
        self.game.steer(self.mods, self.cursor_world());
        self.game.update(now);
        let Some(s) = &mut self.state else { return };
        s.gfx.receive();
        self.game.lift_curtain(&s.gfx, now);
        let size = (s.config.width, s.config.height);
        self.game.set_mouse(self.mouse, size);
        let camera = self.game.camera(size);
        self.game.build_view(&mut s.gfx, &camera, size, now);
        let cursor = self.game.pointer_frame(&camera, now);
        if s.cursor != cursor {
            if let Some((kind, index)) = cursor {
                s.window.set_cursor(s.cursors[kind][index].clone());
            } else {
                s.window.set_cursor(CursorIcon::Default);
            }
            s.cursor = cursor;
        }
        let ui = Camera {
            origin: Vec2::ZERO,
            scale: ui_scale(size),
        };
        let view = out.texture.create_view(&Default::default());
        let curtain = self.game.draw_curtain(&mut s.gfx, size, now);
        let mut layers = vec![
            (&camera, &self.game.frame),
            (&ui, &self.game.ui_frame),
            (&ui, &self.game.hud_frame),
        ];
        if let (Some(c), Some(f)) = (&curtain, self.game.curtain.as_ref()) {
            layers.push((c, f.frame()));
        }
        s.gfx.render(&view, size, &layers);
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
        let (mut s, _) = listener.accept().unwrap();
        let _: net::Up = net::recv(&mut s).unwrap();
        let brief = net::Brief {
            name: "Hero".into(),
            profession: 100,
            level: 1,
            look: rules::hero::look(&Default::default(), 3, 0),
        };
        let roster = net::Down::Roster {
            heroes: vec![Some(brief)],
            slots: 3,
        };
        net::send(&mut s, &roster).unwrap();
        let _: net::Up = net::recv(&mut s).unwrap();
        let hero = net::Hero {
            face: 0,
            hair: 0,
            last_booth: Vec::new(),
            worn_pos: Vec::new(),
            alt_pos: Vec::new(),
            donated: 0,
            gift_day: 0,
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
        for msg in [
            net::Down::Welcome {
                id: 1,
                hero,
                now_ms: 0,
            },
            net::Down::Entered(data::get().home().map),
        ]
        .into_iter()
        .chain(then)
        {
            net::send(&mut s, &msg).unwrap();
        }
        while !close && net::recv::<net::Up>(&mut s).is_ok() {}
    });
    addr
}

#[cfg(test)]
fn test_game_on(server: String) -> Option<Game> {
    let client = tq::client_dir();
    if !client.join("c3.wdf").exists() {
        return None;
    }
    Some(
        Game::new(&Args {
            client,
            shot: Some(PathBuf::new()),
            frames: None,
            textures: None,
            hd: false,
            size: (960, 600),
            script: String::new(),
            zoom: 1.0,
            profession: None,
            server,
            name: "Hero".into(),
            web: String::new(),
            email: String::new(),
            password: String::new(),
            lang: None,
        })
        .unwrap(),
    )
}

#[cfg(test)]
/// A game on a quiet server, with eight monsters round the hero where the server puts the
/// start's, each 4 to 12 cells off and reachable.
fn test_game() -> Option<Game> {
    let mut game = test_game_on(test_server(Vec::new(), false))?;
    let centre = game.hero.cell;
    for (id, name) in (1..).zip(
        ["pheasant", "turtledove", "robin", "apparition"]
            .iter()
            .cycle()
            .take(8),
    ) {
        let kind = &game.kinds[*name];
        for _ in 0..30 {
            let off = IVec2::new(
                game.rng.below(25) as i32 - 12,
                game.rng.below(25) as i32 - 12,
            );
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
fn a_run_bonus_lengthens_the_stride_and_preserves_animation_phase() {
    let Some(mut g) = test_game() else { return };
    let to = (1..12)
        .map(|x| g.hero.cell + IVec2::new(x, 0))
        .take_while(|&c| g.world.walkable(c))
        .last()
        .unwrap();
    g.hero.run = true;
    g.hero.walk_to(&g.world, to);
    let speed = g.hero.cells_per_ms(0.0, &g.vfs, &g.db, &mut g.model);
    for (now, bonus, expected) in [
        (0.0, 1.0, 0.0),
        (50.0, 1.0, 2.0),
        (75.0, 1.1, 3.04),
        (100.0, 1.25, 4.14),
    ] {
        g.hero.movement.run_bonus = bonus;
        g.hero
            .update(now, &g.world, None, &g.vfs, &g.db, &mut g.model);
        let pose = g.hero.pose(now, &mut g.model, &g.vfs, &g.db);
        assert!((pose.frame - expected).abs() < 0.001);
        let rate = g.hero.cells_per_ms(now, &g.vfs, &g.db, &mut g.model);
        assert!((rate / speed - bonus).abs() < 0.001);
    }
}

#[test]
fn switching_gaits_changes_the_clip_mid_stride() {
    let Some(mut g) = test_game() else { return };
    let to = (1..12)
        .map(|x| g.hero.cell + IVec2::new(x, 0))
        .take_while(|&c| g.world.walkable(c))
        .last()
        .unwrap();
    g.hero.walk_to(&g.world, to);
    for (now, run, first) in [(0.0, false, 110), (16.0, true, 120), (32.0, false, 110)] {
        g.hero.run = run;
        g.hero
            .update(now, &g.world, None, &g.vfs, &g.db, &mut g.model);
        let action = g.hero.pose(now, &mut g.model, &g.vfs, &g.db).action;
        assert!(
            (first..=first + 1).contains(&action),
            "action {action} at {now}"
        );
    }
}

#[test]
fn held_arrow_keys_walk_the_hero_and_letting_go_stops_it() {
    let Some(mut g) = test_game() else { return };
    g.monsters.clear();
    let open = (1..8).all(|x| g.world.walkable(g.hero.cell + IVec2::new(x, -x)));
    if !open {
        return;
    }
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
    assert!(
        g.hero.pos.distance(stopped) < 1.0,
        "walked on after letting go"
    );
    g.arrow_keys.insert(KeyCode::ArrowUp);
    g.ui.focus_chat();
    assert!(
        !g.steer_by_keys(false),
        "arrow keys in a text field don't walk"
    );
}

#[test]
fn walking_changes_foot_each_step() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    game.hero.run = false;
    let to = (1..12)
        .map(|x| game.hero.cell + IVec2::new(x, 0))
        .take_while(|&c| game.world.walkable(c))
        .last();
    let Some(to) = to.filter(|c| (*c - game.hero.cell).x >= 4) else {
        return;
    };
    game.hero.walk_to(&game.world, to);
    let mut actions = Vec::new();
    for t in (0..4000).step_by(16) {
        game.update(f64::from(t));
        actions.push(
            game.hero
                .pose(f64::from(t), &mut game.model, &game.vfs, &game.db)
                .action,
        );
    }
    assert!(
        actions.contains(&110) && actions.contains(&111),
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
        let gallop = g.hero.cells_per_ms(0.0, &g.vfs, &g.db, &mut g.model);
        assert!((g.hero.step_frame_ms(0.0) - 25.0 / cadence).abs() < 0.001);
        g.hero.charge_to_point(to);
        assert!(g.hero.charging());
        assert!((g.hero.step_frame_ms(0.0) - 25.0 / cadence).abs() < 0.001);
        assert_eq!(
            g.hero.cells_per_ms(0.0, &g.vfs, &g.db, &mut g.model),
            2.0 * gallop
        );
    }
}

#[test]
fn a_held_charge_covers_twice_a_gallop() {
    let Some(mut game) = test_game() else { return };
    let to = (1..30)
        .map(|x| game.hero.cell + IVec2::new(x, 0))
        .take_while(|&c| game.world.walkable(c))
        .last();
    let Some(to) = to
        .filter(|c| (*c - game.hero.cell).x >= 12)
        .map(|c| game.world.cell_to_world(c))
    else {
        return;
    };
    let mut gone = |charge: bool| {
        let g = &mut game;
        let start = g.hero.cell;
        g.hero.blink(&g.world, start, 0.0);
        g.hero.mounted = true;
        let from = g.hero.pos;
        for t in (0..=400).step_by(16) {
            if charge {
                g.hero.charge_to_point(to)
            } else {
                g.hero.walk_to_point(to)
            }
            g.hero
                .update(f64::from(t), &g.world, None, &g.vfs, &g.db, &mut g.model);
        }
        let d = g.hero.pos.distance(from);
        g.hero.blink(&g.world, start, 0.0);
        d
    };
    let (gallop, charge) = (gone(false), gone(true));
    assert!(
        (charge / gallop - 2.0).abs() < 0.2,
        "gallop {gallop} charge {charge}"
    );
    game.hero.mounted = true;
    game.hero.travel_to(to, Travel::Charge);
    game.hero.update(
        16.0,
        &game.world,
        None,
        &game.vfs,
        &game.db,
        &mut game.model,
    );
    assert!(game.hero.charging(), "a far trip charges the whole way");
    (game.hero.vigor, game.hero.max_vigor) = (99, 1000);
    game.hero.charge_to_point(to);
    assert!(!game.hero.charging(), "no charge under a tenth of vigor");
}

#[test]
fn a_steed_jumps_at_its_riders_pace_while_it_has_the_vigor() {
    let Some(mut game) = test_game() else { return };
    let start = game.hero.cell;
    let Some(to) = (2..6)
        .map(|x| start + IVec2::new(x, 0))
        .rfind(|&c| game.world.jump_target(start, c) == Some(c))
    else {
        return;
    };
    let mut jump_ms = |mounted: bool, vigor: u32| {
        let g = &mut game;
        g.hero.blink(&g.world, start, 0.0);
        (g.hero.mounted, g.hero.run, g.hero.vigor) = (mounted, true, vigor);
        g.hero.jump_to(to);
        (0..200).map(|t| f64::from(t * 16)).find(|&t| {
            g.hero
                .update(t, &g.world, None, &g.vfs, &g.db, &mut g.model);
            g.hero.cell == to
        })
    };
    let afoot = jump_ms(false, 0).expect("jumps on foot");
    assert_eq!(jump_ms(true, 1000), Some(afoot));
    assert_eq!(jump_ms(true, 0), None, "no jump without vigor");
}

#[test]
fn riding_starts_and_ends_at_once_and_on_the_run() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    game.hit(Hit::Ride, Vec2::ZERO, 0.0);
    assert!(!game.hero.mounted, "no steed, no ride");
    game.ui.inv.worn[Gear::Steed as usize] = Some(Stack {
        id: 300000,
        amount: 1,
    });
    let goal = game.hero.cell + IVec2::new(0, 6);
    game.hero.walk_to(&game.world, goal);
    assert!(game.hero.busy());
    assert!(!game.shortcut(KeyCode::KeyG, None, 0.0));
    assert!(game.hero.mounted && game.hero.busy());
    let hit = game.ui.activate("xp 7001");
    game.hit(hit, Vec2::ZERO, 10.0);
    assert!(!game.hero.mounted && game.hero.busy());
    assert!(game.armed_xp.is_none());
}

#[test]
fn park_steed_vault_and_smooth_mount_animations() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    game.ui.inv.worn[Gear::Steed as usize] = Some(Stack {
        id: 300172,
        amount: 1,
    });
    let start = IVec2::new(300, 290);
    game.hero.blink(&game.world, start, 0.0);

    // Shift+G resolves to ParkSteed; G and Ctrl+G resolve to Ride.
    assert_eq!(
        game.resolve(Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::SHIFT)),
        Some(Action::ParkSteed)
    );
    assert_eq!(
        game.resolve(Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty())),
        Some(Action::Ride)
    );
    assert_eq!(
        game.resolve(Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::CONTROL)),
        Some(Action::Ride)
    );

    // Ground mount plays a smooth transition (partial alpha & rising horse) and settles.
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty()),
        None,
        0.0,
    );
    assert!(game.hero.mounted);
    let p0 = game.hero.pose(0.0, &mut game.model, &game.vfs, &game.db);
    let m0 = p0.mount_offset.expect("ground mount transition starts");
    assert!(m0.alpha < 0.1 && p0.mount_blend.is_some());
    game.update(700.0);
    let p1 = game.hero.pose(700.0, &mut game.model, &game.vfs, &game.db);
    assert!(p1.mount_offset.is_none(), "ground mount settles cleanly");

    // Shift+G parks the steed on the map without starting the 60 s riding cooldown.
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::SHIFT),
        None,
        700.0,
    );
    assert!(!game.hero.mounted);
    assert_eq!(game.online.steeds.len(), 1);
    assert!(game.online.steeds[0].sitting && !game.online.steeds[0].charging);
    assert!(!game.cooldowns.contains_key(&skill::RIDING_ID));

    // Close recall (within 3 cells): horse stays planted while rider vaults onto it.
    let steed_pos = game.online.steeds[0].pos;
    game.hero.blink(&game.world, start + IVec2::new(2, 0), 800.0);
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty()),
        None,
        850.0,
    );
    assert!(game.hero.mounted);
    assert!(game.online.steeds.is_empty());
    assert_eq!(game.hero.pos, steed_pos);
    let pv = game.hero.pose(880.0, &mut game.model, &game.vfs, &game.db);
    let mv = pv.mount_offset.expect("vault mount transition starts");
    assert_eq!(mv.alpha, 1.0);
    assert_eq!(mv.feet, Vec2::ZERO);
    assert!(mv.rider_feet.length() > 1.0);

    // Park again and move far away: G starts charging, Shift+G cancels and sits it back down.
    game.update(1500.0);
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::SHIFT),
        None,
        1500.0,
    );
    game.hero.blink(&game.world, start + IVec2::new(10, 0), 1600.0);
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty()),
        None,
        1650.0,
    );
    assert!(!game.hero.mounted);
    assert!(game.online.steeds[0].charging && !game.online.steeds[0].sitting);
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::SHIFT),
        None,
        1700.0,
    );
    assert!(!game.online.steeds[0].charging && game.online.steeds[0].sitting);

    // Dismissing via G sends the steed off, leaving none on the map, and sets the 60 s riding
    // cooldown.
    game.online.steeds.clear();
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty()),
        None,
        1800.0,
    );
    assert!(game.hero.mounted);
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty()),
        None,
        1900.0,
    );
    assert!(!game.hero.mounted);
    assert!(game.online.steeds.is_empty());
    assert!(
        game.cooldowns
            .get(&skill::RIDING_ID)
            .is_some_and(|&until| until >= 1900.0 + rules::gear::RIDING_COOLDOWN_MS - 1.0)
    );
    assert!(
        game.ui.casts.contains_key(&skill::RIDING_ID),
        "riding cooldown overlay must be active"
    );
    // Cannot summon again while on cooldown.
    game.press_binding(
        Binding::new(Button::Key(KeyCode::KeyG), ModifiersState::empty()),
        None,
        2000.0,
    );
    assert!(!game.hero.mounted);
}

#[test]
fn ctrl_g_rides_while_holding_jump_and_resumes_full_jumps() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    game.ui.inv.worn[Gear::Steed as usize] = Some(Stack {
        id: 300172,
        amount: 1,
    });
    game.hero.vigor = 1000;
    let start = IVec2::new(300, 290);
    game.hero.blink(&game.world, start, 0.0);
    let dir = rules::geo::screen(Vec2::new(16.0, 0.0));
    let mods = ModifiersState::CONTROL;

    // Hold Ctrl+Left jump, then press G with Ctrl still held to mount mid-air.
    game.mouse_press(MouseButton::Left, mods, Some(game.hero.pos + dir), 0.0);
    game.update(0.0);
    assert!(game.hero.airborne());
    assert_eq!(game.hero.jump_dest(), Some(start + IVec2::new(16, 0)));

    game.press_binding(Binding::new(Button::Key(KeyCode::KeyG), mods), None, 200.0);
    game.release_button(Button::Key(KeyCode::KeyG));
    assert!(game.hero.mounted, "Ctrl+G must mount while holding jump");
    assert_eq!(game.held, Some(Button::Mouse(MouseButton::Left)));

    // Brief Ctrl release while holding Left must not trap the hero in a walk once Ctrl returns.
    game.steer(ModifiersState::empty(), Some(game.hero.pos + dir));
    assert!(game.hero.has_walk_order());
    game.steer(mods, Some(game.hero.pos + dir));
    assert!(!game.hero.has_walk_order());

    // Continue holding Ctrl+Left past landing: next jump still launches right at touchdown.
    let mut now = 200.0;
    let mut second = None;
    for _ in 0..160 {
        now += 16.0;
        game.steer(mods, Some(game.hero.pos + dir));
        game.update(now);
        if game.hero.cell != start
            && let Some(dest) = game.hero.jump_dest()
        {
            second = Some((game.hero.cell, dest));
            break;
        }
    }
    let (from, to) = second.expect("should immediately chain next jump");
    assert_eq!(from, start + IVec2::new(16, 0));
    assert!((to - from).as_vec2().length() >= 12.0);
}

#[test]
fn floor_click_marks_walk_and_jump_landings() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    let start = game.hero.cell;
    let walk_to = game.world.cell_to_world(start + IVec2::new(3, 0));
    game.mouse_press(MouseButton::Left, ModifiersState::empty(), Some(walk_to), 0.0);
    assert_eq!(game.click_marks.len(), 1);
    assert_eq!(game.click_marks[0].jump_cell, None);
    assert_eq!(game.click_marks[0].pos, walk_to);

    // Holding still briefly does not activate the drag ring (no pop-in on slow clicks).
    game.steer(ModifiersState::empty(), Some(walk_to + Vec2::X * 4.0));
    game.update(150.0);
    assert_eq!(game.click_marks.len(), 1);
    assert!(!game.drag_active);

    // Dragging past the threshold activates the single live brass ring without emitting a trail.
    let dragged = walk_to + Vec2::X * 80.0;
    game.steer(ModifiersState::empty(), Some(dragged));
    game.update(160.0);
    assert_eq!(game.click_marks.len(), 1);
    assert!(game.drag_active);
    assert_eq!(game.drag_mark.map(|(p, _, j)| (p, j)), Some((dragged, false)));
    game.mouse_release(MouseButton::Left, Some(dragged), 170.0);
    game.steer(ModifiersState::empty(), Some(dragged));
    game.update(CLICK_WALK_MS + 200.0);
    assert!(game.click_marks.is_empty());
    assert!(game.drag_mark.is_none());

    // Rapid clicks keep all active rings visible until each fades out.
    let p2 = walk_to + Vec2::new(60.0, 20.0);
    let p3 = walk_to + Vec2::new(110.0, -10.0);
    game.mouse_press(MouseButton::Left, ModifiersState::empty(), Some(p2), 170.0);
    game.mouse_release(MouseButton::Left, Some(p2), 180.0);
    game.mouse_press(MouseButton::Left, ModifiersState::empty(), Some(p3), 240.0);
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
    assert_eq!(game.click_marks[0].jump_cell, Some(dest));
    assert_eq!(game.click_marks[0].pos, game.world.cell_to_world(dest));
    assert_eq!(game.click_marks[0].landed_at, None);

    let mut now = t0;
    let mut landed_at = None;
    for _ in 0..200 {
        now += 16.0;
        game.update(now);
        if game.hero.jump_dest().is_none() {
            landed_at = Some(now);
            break;
        }
        assert_eq!(game.click_marks[0].landed_at, None);
    }
    let landed_at = landed_at.expect("hero should land");
    assert!(game.click_marks[0].landed_at.is_some());
    game.update(landed_at + CLICK_LAND_MS + 1.0);
    assert!(game.click_marks.is_empty());
}

#[test]
fn dismounting_in_mid_air_waits_for_touchdown_and_toggles_cleanly() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    game.ui.inv.worn[Gear::Steed as usize] = Some(Stack {
        id: 300000,
        amount: 1,
    });
    game.hero.vigor = 1000;
    game.hit(Hit::Ride, Vec2::ZERO, 0.0);
    assert!(game.hero.mounted);

    let origin = game.hero.cell;
    let landing = origin + IVec2::new(7, 0);
    assert_eq!(game.world.jump_target(origin, landing), Some(landing));
    game.hero.jump_to(landing);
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
    game.hero.jump_to(next);
    game.update(2000.0);
    assert!(game.hero.airborne());
    assert!(!game.shortcut(KeyCode::KeyG, None, 2100.0));
    assert!(game.hero.mounted && game.hero.wait_dismount);
    game.update(4000.0);
    assert!(!game.hero.airborne() && game.hero.cell == next);
    assert!(!game.hero.mounted && !game.hero.wait_dismount);
}

#[test]
fn mounting_in_mid_air_keeps_horse_grounded_and_drops_rider_to_saddle() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    game.ui.inv.worn[Gear::Steed as usize] = Some(Stack {
        id: 300172,
        amount: 1,
    });
    game.hero.vigor = 1000;
    let origin = game.hero.cell;
    let landing = origin + IVec2::new(7, 0);
    assert_eq!(game.world.jump_target(origin, landing), Some(landing));
    game.hero.jump_to(landing);
    game.update(0.0);
    assert!(game.hero.airborne());

    // Advance near peak of the jump and press G.
    game.update(220.0);
    assert!(game.hero.airborne() && game.hero.lift() > game.world.stacked(origin) as f32);
    assert!(!game.shortcut(KeyCode::KeyG, None, 220.0));
    assert!(game.hero.mounted);

    let pose0 = game
        .hero
        .pose(220.0, &mut game.model, &game.vfs, &game.db);
    let m0 = pose0.mount_offset.expect("air mount starts MountOffset");
    assert!(m0.feet.length() > 50.0, "horse starts behind on ground");
    assert_eq!(m0.horse_lift, 0.0, "horse must stay on the ground");
    assert!(m0.rider_lift > 10.0, "rider starts airborne above horse");
    assert!(m0.unmounted_rider, "rider keeps unmounted jump clip in mid-air");
    assert_eq!(m0.alpha, 0.0);
    assert!(pose0.mount.is_some());

    // Building at fade-in skips opaque mount batches; horse fades in.
    let (mut v, mut i, mut b) = (Vec::new(), Vec::new(), Vec::new());
    game.model
        .build(&pose0, &gfx::Graphics::default(), &mut v, &mut i, &mut b);
    assert!(b.iter().any(|batch| !batch.shadow && batch.opaque == 0));

    // Mid-drop: horse moves closer, fades to full opacity, still grounded.
    game.update(360.0);
    let pose1 = game
        .hero
        .pose(360.0, &mut game.model, &game.vfs, &game.db);
    let m1 = pose1.mount_offset.expect("still dropping");
    assert!(m1.feet.length() < m0.feet.length());
    assert_eq!(m1.alpha, 1.0);
    assert_eq!(m1.horse_lift, 0.0);

    // Touchdown settles with a subtle dip, then clears completely.
    game.update(760.0);
    let pose_settle = game
        .hero
        .pose(760.0, &mut game.model, &game.vfs, &game.db);
    if let Some(ms) = pose_settle.mount_offset {
        assert_eq!(ms.feet, Vec2::ZERO);
        assert!(ms.rider_lift <= 0.0);
    }
    game.update(2000.0);
    let pose_done = game
        .hero
        .pose(2000.0, &mut game.model, &game.vfs, &game.db);
    assert!(!game.hero.airborne() && game.hero.cell == landing);
    assert!(pose_done.mount_offset.is_none());
    assert!(pose_done.mount.is_none());
}

#[test]
fn somersault_classes_keep_exact_mid_air_body_pose_on_air_mount() {
    let Some(mut game) = test_game() else { return };
    game.monsters.clear();
    let cases = [
        ("ninja", 3, 130300, 601309, Some(601309)),
        ("monk", 4, 136299, 610429, Some(610429)),
        ("pirate", 3, 130300, 611309, None),
    ];
    for (name, body, armor, right, left) in cases {
        game.hero.body = body;
        game.hero.mounted = false;
        game.hero.vigor = 1000;
        game.ui.inv.worn[Gear::Body as usize] = Some(Stack {
            id: armor,
            amount: 1,
        });
        game.ui.inv.worn[Gear::Right as usize] = Some(Stack {
            id: right,
            amount: 1,
        });
        game.ui.inv.worn[Gear::Left as usize] = left.map(|id| Stack { id, amount: 1 });
        game.ui.inv.worn[Gear::Steed as usize] = Some(Stack {
            id: 300172,
            amount: 1,
        });
        let origin = IVec2::new(300, 290);
        game.hero.blink(&game.world, origin, 0.0);
        game.refresh_model();
        let landing = origin + IVec2::new(8, 0);
        game.hero.jump_to(landing);
        game.update(0.0);
        game.update(240.0);
        assert!(game.hero.airborne(), "{name}");

        let before_pose = game
            .hero
            .pose(240.0, &mut game.model, &game.vfs, &game.db);
        let (mut bv, mut bi, mut bb) = (Vec::new(), Vec::new(), Vec::new());
        game.model.build(
            &before_pose,
            &gfx::Graphics::default(),
            &mut bv,
            &mut bi,
            &mut bb,
        );
        let before_lit: Vec<_> = bb.iter().filter(|b| !b.shadow).collect();
        let before_lit_min_y = before_lit
            .iter()
            .flat_map(|b| &bi[b.first as usize..(b.first + b.count) as usize])
            .map(|&idx| bv[idx as usize].pos[1])
            .fold(f32::INFINITY, f32::min);
        let before_label_y = game.hero.bubble_world_pos().y;

        assert!(!game.shortcut(KeyCode::KeyG, None, 240.0), "{name}");
        assert!(game.hero.mounted, "{name}");
        let after_pose = game
            .hero
            .pose(240.0, &mut game.model, &game.vfs, &game.db);
        let m = after_pose.mount_offset.expect("air mount offset");
        assert!(m.unmounted_rider, "{name}");
        let (mut av, mut ai, mut ab) = (Vec::new(), Vec::new(), Vec::new());
        game.model.build(
            &after_pose,
            &gfx::Graphics::default(),
            &mut av,
            &mut ai,
            &mut ab,
        );
        let after_label_y = game.hero.bubble_world_pos().y;
        assert!(
            (after_label_y - before_label_y).abs() < 0.01,
            "{name} label moved: {before_label_y} -> {after_label_y}"
        );
        // The mount pushes its batches first; the trailing `before_lit.len()` lit batches are the rider.
        let after_lit: Vec<_> = ab.iter().filter(|b| !b.shadow).collect();
        let rider_batches = &after_lit[after_lit.len() - before_lit.len()..];
        let after_lit_min_y = rider_batches
            .iter()
            .flat_map(|b| &ai[b.first as usize..(b.first + b.count) as usize])
            .map(|&idx| av[idx as usize].pos[1])
            .fold(f32::INFINITY, f32::min);
        assert!(
            (after_lit_min_y - before_lit_min_y).abs() < 0.01,
            "{name} somersault shifted vertically: {before_lit_min_y} -> {after_lit_min_y}"
        );
    }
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
fn sit_persists_until_the_attack_shortcut_picks_a_live_target_within_six_paces() {
    let Some(mut game) = test_game() else { return };
    game.monsters.truncate(4);
    let origin = game.hero.cell;
    for (monster, gap) in game.monsters.iter_mut().zip([1, 7, 6, 5]) {
        monster.cell = origin + IVec2::new(gap, 0);
    }
    game.monsters[0].hp = 0;
    game.monsters[2].hp = 0;
    game.monsters[3].hp = 0;

    game.ui.focus_chat();
    assert!(!game.shortcut(KeyCode::Space, None, 0.0));
    game.ui.chat_key(KeyCode::Escape, &game.hero.name, 0.0);
    assert!(game.shortcut(KeyCode::Space, None, 0.0));
    game.update(2000.0);
    assert_eq!(
        game.hero
            .pose(2000.0, &mut game.model, &game.vfs, &game.db)
            .action,
        hero::SIT
    );
    assert!(!game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert!(game.target.is_none());

    game.monsters[2].hp = 1;
    assert!(game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert_eq!(game.target, Some(2));
    assert_ne!(
        game.hero
            .pose(2000.0, &mut game.model, &game.vfs, &game.db)
            .action,
        hero::SIT
    );
    game.monsters[3].hp = 1;
    assert!(game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert_eq!(game.target, Some(3));
}

#[test]
fn airborne_attack_selects_from_the_landing_cell_with_current_monster_positions() {
    let Some(mut game) = test_game() else { return };
    let origin = game.hero.cell;
    let landing = origin + IVec2::new(7, 0);
    assert_eq!(game.world.jump_target(origin, landing), Some(landing));
    game.hero.jump_to(landing);
    game.update(0.0);
    assert!(game.hero.airborne());
    assert_eq!(game.hero.cell, origin);

    game.monsters.truncate(4);
    for (monster, cell) in game.monsters.iter_mut().zip([
        origin + IVec2::Y,
        landing,
        landing + IVec2::Y,
        landing + IVec2::Y * 2,
    ]) {
        monster.cell = cell;
        monster.pos = game.world.cell_to_world(cell);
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
    game.hero.jump_to(landing);
    game.update(0.0);
    assert!(game.hero.airborne());
    assert!(game.shortcut(KeyCode::KeyA, None, 1.0));
    assert!(game.shortcut(KeyCode::Space, None, 2.0));
    game.update(10.0);
    assert!(game.hero.airborne());
    assert_ne!(
        game.hero
            .pose(10.0, &mut game.model, &game.vfs, &game.db)
            .action,
        hero::SIT
    );

    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
    assert!(game.target.is_none());
    let pose = game.hero.pose(2000.0, &mut game.model, &game.vfs, &game.db);
    assert_eq!((pose.action, pose.frame), (hero::SIT, 0.0));
}

#[test]
fn melee_strike_misses_a_monster_that_moves_out_of_reach() {
    let Some(mut game) = test_game() else { return };
    game.monsters.truncate(1);
    let monster = &mut game.monsters[0];
    monster.cell = game.hero.cell + IVec2::Y;
    monster.pos = game.world.cell_to_world(monster.cell);
    assert!(game.shortcut(KeyCode::KeyA, None, 0.0));
    game.update(0.0);
    let impact = game.strikes[0].at;

    let monster = &mut game.monsters[0];
    let hp = monster.hp;
    monster.cell += IVec2::Y * 5;
    monster.pos = game.world.cell_to_world(monster.cell);
    game.update(impact);
    assert_eq!(game.monsters[0].hp, hp);
    assert!(game.strikes.is_empty());
}

#[test]
fn last_arrow_hits_after_flight_and_the_bow_stops_when_empty() {
    let Some(mut game) = test_game() else { return };
    game.hero.profession = game.ui.profession("InternArcher").unwrap();
    let bow = 500209;
    let ammo = Stack {
        id: 1050000,
        amount: 1,
    };
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack { id: bow, amount: 1 });
    game.ui.inv.bag = [None; ui::BAG];
    game.ui.inv.bag[0] = Some(ammo);
    game.model = Model::load(&game.vfs, &game.db, &rules::hero::look(&game.ui.inv, 3, 0)).unwrap();

    let origin = game.hero.cell;
    let target = 0;
    assert_eq!(game.attack_range(Some(bow), Some(ammo)), 23);
    game.monsters.truncate(1);
    game.monsters[target].cell = origin + IVec2::new(24, 0);
    assert!(!game.shortcut(KeyCode::KeyA, None, 0.0));
    assert_eq!(game.ui.inv.bag[0], Some(ammo));
    assert!(game.ui.inv.arrows().is_none());

    game.monsters[target].cell = origin + IVec2::new(23, 0);
    game.monsters[target].pos = game.world.cell_to_world(game.monsters[target].cell);
    game.monsters[target].hp = 10_000;
    assert!(game.shortcut(KeyCode::KeyA, None, 0.0));
    assert_eq!(game.target, Some(target));
    game.update(0.0);
    let arrow = game.arrows.first().unwrap();
    assert_eq!(arrow.release, skill::DRAW_MS);
    assert_eq!(arrow.art.trail.as_deref(), Some("arrow500209"));
    let pose = game
        .hero
        .pose(arrow.release, &mut game.model, &game.vfs, &game.db);
    let to = arrow_destination(game.monsters[target].pos, game.monsters[target].lift);
    assert_eq!(
        arrow.flight(to, arrow.release).0,
        game.model.weapon_grip(&pose, true).unwrap()
    );
    assert_eq!(game.hero.cell, origin);
    assert!(game.ui.inv.bag[0].is_none() && game.ui.inv.arrows().is_none());

    game.update(skill::DRAW_MS);
    assert!(game.arrows.first().unwrap().launched);
    assert_eq!(game.monsters[target].hp, 10_000);

    game.update(2000.0);
    assert!(game.arrows.is_empty());
    assert!(game.monsters[target].hp < 10_000);
    let hp = game.monsters[target].hp;
    game.update(2010.0);
    assert!(game.target.is_none() && game.strikes.is_empty());
    assert_eq!(game.monsters[target].hp, hp);
    assert_eq!(game.hero.cell, origin);
}

#[test]
fn a_skill_key_casts_its_slot_on_the_monster_under_the_mouse() {
    let Some(mut game) = test_game() else { return };
    let id = game.ui.quick[0].unwrap();
    assert_eq!(game.ui.magics[&id].sort, skill::ATTACK);
    let i = game.monsters.iter().position(|m| m.alive()).unwrap();
    let body = game.monsters[i].pos
        - Vec2::new(0.0, game.monsters[i].lift + game.monsters[i].height() / 2.0);
    // Drawing sets the shape a monster is hit by.
    game.monsters[i].set_hull(vec![[
        body - Vec2::splat(20.0),
        body + Vec2::new(20.0, -20.0),
        body + Vec2::new(0.0, 20.0),
    ]]);

    assert!(!game.shortcut(KeyCode::KeyQ, None, 0.0));
    assert!(!game.shortcut(KeyCode::KeyQ, Some(body + Vec2::splat(500.0)), 0.0));
    assert!(game.spell.is_none());
    assert!(game.shortcut(KeyCode::KeyQ, Some(body), 0.0));
    assert!(
        matches!(game.spell, Some((cast, Aim::Role(Target::Monster(m)))) if cast == id && m == i)
    );
}

#[cfg(test)]
fn archer(game: &mut Game, arrows: u32) {
    game.hero.profession = game.ui.profession("InternArcher").unwrap();
    let skills = skill::class_skills(game.hero.profession.0)
        .into_iter()
        .map(|id| skill::Skill { id, level: 0 })
        .collect();
    teach(&mut game.hero, &mut game.ui, skills);
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack {
        id: 500209,
        amount: 1,
    });
    game.ui.inv.worn[Gear::Left as usize] = Some(Stack {
        id: 1050000,
        amount: arrows,
    });
    game.model = Model::load(&game.vfs, &game.db, &rules::hero::look(&game.ui.inv, 3, 0)).unwrap();
}

#[cfg(test)]
fn place(game: &mut Game, offsets: &[IVec2]) {
    game.monsters.truncate(offsets.len());
    for (m, &off) in game.monsters.iter_mut().zip(offsets) {
        m.cell = game.hero.cell + off;
        m.pos = game.world.cell_to_world(m.cell);
        m.hp = 10_000;
    }
}

#[test]
fn rapid_fire_looses_two_arrows_a_gap_apart_that_share_one_blow() {
    let Some(mut game) = test_game() else { return };
    archer(&mut game, 5);
    place(&mut game, &[IVec2::new(5, 0)]);
    game.spell = Some((8000, Aim::Role(Target::Monster(0))));
    game.update(0.0);
    let releases: Vec<f64> = game.casts[0].arrows.iter().map(|a| a.release).collect();
    let first = skill::DRAW_MS;
    assert_eq!(releases, [first, first + skill::VOLLEY_GAP_MS]);
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 5);
    let dealt: u32 = game.casts[0].arrows.iter().map(|a| a.damage).sum();
    game.update(first + 50.0);
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 4);
    // The second arrow leaves from where the archer has stepped to.
    game.hero.cell += IVec2::new(0, 2);
    game.hero.pos = game.world.cell_to_world(game.hero.cell);
    game.update(1000.0);
    assert_eq!(game.casts[0].arrows.last().unwrap().from, game.hero.pos);
    for t in (11..40).map(|k| k as f64 * 100.0) {
        game.update(t);
    }
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 3);
    assert!(game.casts.iter().all(|c| c.arrows.is_empty()));
    assert_eq!(game.monsters[0].hp, 10_000 - dealt);
}

#[test]
fn scatter_shoots_each_monster_in_its_fan_and_not_behind() {
    let Some(mut game) = test_game() else { return };
    archer(&mut game, 20);
    place(
        &mut game,
        &[
            IVec2::new(6, 0),
            IVec2::new(4, 3),
            IVec2::new(-5, 0),
            IVec2::new(20, 0),
        ],
    );
    let aim = game.hero.cell + IVec2::new(8, 0);
    game.spell = Some((8001, Aim::Cell(aim)));
    game.update(0.0);
    let shots: Vec<_> = game.casts[0].arrows.iter().map(|a| a.target).collect();
    assert_eq!(shots, [Target::Monster(1), Target::Monster(0)]);
    assert_eq!(game.ui.inv.arrows().unwrap().amount, 18);
}

#[test]
fn scatter_shoots_only_the_nearest_it_has_arrows_for() {
    let Some(mut game) = test_game() else { return };
    archer(&mut game, 1);
    place(&mut game, &[IVec2::new(6, 0), IVec2::new(4, 3)]);
    game.spell = Some((8001, Aim::Cell(game.hero.cell + IVec2::new(8, 0))));
    game.update(0.0);
    let shots: Vec<_> = game.casts[0].arrows.iter().map(|a| a.target).collect();
    assert_eq!(shots, [Target::Monster(1)]);
    assert_eq!(game.ui.inv.arrows(), None);
}

#[test]
fn intensify_doubles_the_next_blow_only() {
    let Some(mut game) = test_game() else { return };
    archer(&mut game, 5);
    game.spell = Some((9000, Aim::Hero));
    game.update(0.0);
    assert!(game.status.charged.is_none());
    game.update(5000.0);
    assert_eq!(game.status.charged, Some((200, 65_000.0)));
    game.blow(100, Target::Monster(0), 5000.0);
    assert!(game.status.charged.is_none());
}

#[test]
fn toxic_fog_poisons_around_its_cell_down_to_one_life() {
    let Some(mut game) = test_game() else { return };
    game.hero.profession = game.ui.profession("InternNinja").unwrap();
    let skills = skill::class_skills(game.hero.profession.0)
        .into_iter()
        .map(|id| skill::Skill { id, level: 0 })
        .collect();
    teach(&mut game.hero, &mut game.ui, skills);
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack {
        id: 410309,
        amount: 1,
    });
    place(
        &mut game,
        &[
            IVec2::new(6, 0),
            IVec2::new(6, 4),
            IVec2::new(6, 5),
            IVec2::new(-6, 0),
        ],
    );
    let at = game.world.cell_to_world(game.hero.cell + IVec2::new(6, 0));
    // Twofold Blades wants a katana; the fog nothing.
    game.monsters[0].set_hull(vec![[
        at - Vec2::splat(20.0),
        at + Vec2::new(20.0, -20.0),
        at + Vec2::new(0.0, 20.0),
    ]]);
    assert!(!game.aim_spell(6000, at, 0.0));
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack {
        id: 601309,
        amount: 1,
    });
    assert!(!game.aim_spell(6000, at, 0.0));
    game.ui.inv.worn[Gear::Left as usize] = Some(Stack {
        id: 601309,
        amount: 1,
    });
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
    game.monsters[i].hp = 3;
    for t in 1..30 {
        game.update(5000.0 + t as f64 * 3000.0);
    }
    assert_eq!(game.monsters[i].hp, 1);
    assert!(game.monsters[i].poison.is_none());
}

#[test]
fn archer_throws_the_knife_before_transforming() {
    let Some(mut game) = test_game() else { return };
    game.become_class(2, gm::Preset::Skilled);
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.ui.inv.worn[Gear::Right as usize] = game.ui.inv.bag[0].take();
    game.refresh_model();
    place(&mut game, &[IVec2::new(6, 0)]);
    let from = game.hero.cell;
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    let arrow = game.arrows.first().unwrap();
    assert!(arrow.knife);
    assert!(arrow.origin.is_finite());
    assert!(!game.status.shadow);
    assert!(!game.aim_spell(11660, game.monsters[0].pos, 0.0));

    game.update(1000.0);
    assert!(game.monsters[0].hp < 10_000);
    assert_eq!(game.hero.cell, from);
}

#[test]
fn path_of_shadow_throws_the_knife_and_unlocks_the_assassin_skills() {
    let Some(mut game) = test_game() else { return };
    game.become_class(2, gm::Preset::Skilled);
    let knife = game.ui.inv.bag[0].take();
    game.ui.inv.worn[Gear::Right as usize] = knife;
    game.ui.inv.worn[Gear::Left as usize] = None;
    place(
        &mut game,
        &[IVec2::new(6, 0), IVec2::new(6, 2), IVec2::new(-6, 0)],
    );
    let at = game.world.cell_to_world(game.hero.cell + IVec2::new(6, 0));
    game.monsters[0].set_hull(vec![[
        at - Vec2::splat(20.0),
        at + Vec2::new(20.0, -20.0),
        at + Vec2::new(0.0, 20.0),
    ]]);

    // Out of the form the knife's skills won't go; Path of Shadow puts it on, and a bow's
    // skill stays out.
    assert!(!game.aim_spell(11660, at, 0.0));
    assert!(game.aim_spell(11620, at, 0.0));
    game.update(0.0);
    game.update(1000.0);
    assert!(game.status.shadow);
    assert!(!game.aim_spell(8001, at, 1000.0));

    // A plain blow throws the knife from 6 cells, as far as it reaches.
    game.target = Some(0);
    game.update(2000.0);
    let knife = game.arrows.first().unwrap();
    assert!(knife.knife);
    assert_eq!(knife.art.model, "simpleobj10002");
    assert!(
        game.effects
            .texture(&knife.art.model)
            .is_some_and(|path| game.vfs.exists(path))
    );
    game.target = None;
    for t in 1..30 {
        game.update(2000.0 + t as f64 * 100.0);
    }
    assert!(game.monsters[0].hp < 10_000 && game.arrows.is_empty());

    // Mortal Wound's volley of knives releases at 100 ms (frame 3 hand release) when grounded.
    let hp = game.monsters[0].hp;
    assert!(game.aim_spell(11660, at, 6000.0));
    game.update(6000.0);
    assert_eq!(game.casts.last().unwrap().arrows.len(), 2);
    assert!(
        game.casts
            .last()
            .unwrap()
            .arrows
            .iter()
            .all(|a| a.knife && a.art.model == "simpleobj10002" && a.origin.is_finite())
    );
    let cast = game.casts.last().unwrap();
    assert!(!cast.arrows[0].launched && !cast.arrows[1].launched);
    assert_eq!(cast.arrows[0].release, 6100.0);
    assert_eq!(game.monsters[0].hp, hp);
    game.spells_land(6100.0);
    assert!(
        game.casts.last().unwrap().arrows[0].launched
            && !game.casts.last().unwrap().arrows[1].launched
    );
    game.spells_land(6260.0);
    assert_eq!(game.casts.last().unwrap().arrows.len(), 1);
    assert!(game.casts.last().unwrap().arrows[0].launched);
    let first = game.monsters[0].hp;
    assert!(first < hp);
    game.spells_land(6500.0);
    assert!(game.monsters[0].hp < first);

    // Dagger Storm lands four times, a second apart, on those around its cell.
    let hp = [0, 1, 2].map(|i| game.monsters[i].hp);
    game.spell = Some((11600, Aim::Cell(game.hero.cell + IVec2::new(6, 1))));
    game.update(10_000.0);
    let mut landed = 0;
    for t in 1..60 {
        game.update(10_000.0 + t as f64 * 100.0);
        if t % 10 == 0 {
            landed = game
                .casts
                .iter()
                .filter(|c| c.id == 11600)
                .map(|c| c.struck.len())
                .sum::<usize>();
        }
    }
    assert_eq!(landed, 8);
    assert!(
        game.monsters[0].hp < hp[0] && game.monsters[1].hp < hp[1] && game.monsters[2].hp == hp[2]
    );

    // The knife out of hand ends the form.
    game.ui.inv.worn[Gear::Right as usize] = None;
    game.update(20_000.0);
    assert!(!game.status.shadow);
    assert_eq!(game.model.armor(), game.hero_look().armor);
}

#[test]
fn mortal_wound_releases_from_the_moving_hero_during_a_jump() {
    let Some(mut game) = test_game() else { return };
    game.become_class(2, gm::Preset::Skilled);
    game.ui.inv.worn[Gear::Right as usize] = game.ui.inv.bag[0].take();
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.status.shadow = true;
    place(&mut game, &[IVec2::new(-6, 0)]);
    let landing = game.hero.cell + IVec2::new(7, 0);
    game.hero.jump_to(landing);
    game.update(0.0);
    game.spell = Some((skill::MORTAL_WOUND, Aim::Role(Target::Monster(0))));
    game.update(200.0);
    assert!(game.hero.airborne() && game.hero.lift() > 0.0);
    let first = &game.casts.last().unwrap().arrows[0];
    assert_eq!(
        (first.launched, first.release, first.from),
        (true, 200.0, game.hero.pos)
    );
    assert!(first.origin.y < first.from.y - game.hero.lift());

    game.update(350.0);
    let second = game
        .casts
        .iter()
        .find(|c| c.id == skill::MORTAL_WOUND)
        .unwrap()
        .arrows
        .last()
        .unwrap();
    assert_eq!(
        (second.launched, second.release, second.from),
        (true, 350.0, game.hero.pos)
    );
    assert!(second.origin.y < second.from.y - game.hero.lift());
    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
}

#[test]
fn thunder_and_twofold_use_their_own_hit_timing_and_facing() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[IVec2::new(2, 0)]);
    let toward_target = role::facing(game.monsters[0].pos - game.hero.pos);
    let toward_caster = role::facing(game.hero.pos - game.monsters[0].pos);
    let facing = game.monsters[0].pose(0.0, &game.vfs, &game.db).facing_deg;
    game.spell = Some((1000, Aim::Role(Target::Monster(0))));
    game.cast_spell(0.0);
    assert_eq!(game.hero.facing(), toward_target);
    game.spells_land(565.0);
    assert_eq!(game.monsters[0].hp, 10_000);
    game.spells_land(566.0);
    assert_eq!(
        game.monsters[0].pose(566.0, &game.vfs, &game.db).facing_deg,
        facing
    );
    assert!(game.monsters[0].hp < 10_000);

    game.become_class(3, gm::Preset::Skilled);
    game.monsters[0].hp = 10_000;
    game.spell = Some((skill::TWOFOLD, Aim::Role(Target::Monster(0))));
    let start = 2000.0;
    let beat = skill::TWOFOLD_BEAT_MS;
    game.update(start);
    assert_eq!(game.hero.facing(), toward_target);
    game.update(start + beat - 1.0);
    assert_eq!(game.monsters[0].hp, 10_000);
    game.update(start + beat);
    let hp = game.monsters[0].hp;
    assert!(hp < 10_000);
    assert_eq!(
        game.monsters[0]
            .pose(start + beat, &game.vfs, &game.db)
            .facing_deg,
        toward_caster
    );
    game.update(start + 2.0 * beat - 1.0);
    assert_eq!(game.monsters[0].hp, hp);
    game.update(start + 2.0 * beat);
    assert!(game.monsters[0].hp < hp);
    assert_eq!(game.casts.last().unwrap().struck.len(), 1);
}

#[test]
fn shadow_suit_stays_the_same_and_wave_follows_aim_from_the_caster() {
    let Some(mut game) = test_game() else { return };
    game.become_class(2, gm::Preset::Skilled);
    game.ui.inv.worn[Gear::Right as usize] = game.ui.inv.bag[0].take();
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.refresh_model();
    let armour = game.model.armor();
    let cell = game.hero.cell;
    assert!(game.aim_spell(skill::SHADOW_SKILL, game.hero.pos, 0.0));
    game.update(0.0);
    assert_eq!(game.model.armor(), armour);
    game.update(skill::SHADOW_CHANGE_MS - 1.0);
    assert_eq!(game.model.armor(), armour);
    for level in [1, 130] {
        game.hero.level = level;
        game.update(1000.0);
        assert_eq!(game.model.armor(), 899_050);
    }
    place(
        &mut game,
        &[
            IVec2::new(4, 0),
            IVec2::new(14, 0),
            IVec2::new(-6, 0),
            IVec2::new(8, 10),
            IVec2::new(3, 9),
        ],
    );
    let cursor = game.world.cell_to_world(cell + IVec2::new(20, 0));
    let hp = game.monsters[0].hp;
    assert!(game.aim_spell(11650, cursor, 2000.0));
    game.update(2000.0);
    assert_eq!(game.hero.cell, cell);
    assert_eq!(game.casts.last().unwrap().from, game.hero.pos);
    assert_eq!(game.monsters[0].hp, hp);
    assert_eq!(game.monsters[1].hp, hp);
    game.update(2250.0);
    assert!(game.monsters[0].hp < hp);
    assert_eq!(game.monsters[0].numbers.last().unwrap().start, 2250.0);
    assert_eq!(game.monsters[1].hp, hp);
    game.update(2600.0);
    assert!(game.monsters[1].hp < hp);
    assert_eq!(game.monsters[2].hp, hp);
    assert!(game.monsters[3].hp < hp);
    assert_eq!(game.monsters[4].hp, hp);

    // Blade Flurry is an XP skill: requires XPFULL before casting.
    assert!(!game.aim_spell(11610, game.hero.pos, 3300.0));
    game.hero.add_xp(100, 3300.0);
    assert!(game.aim_spell(11610, game.hero.pos, 3300.0));
    game.update(3300.0);
    assert!(game.hero.flurry_until > 3300.0 && !game.hero.xp_ready(3300.0));
    assert_eq!(game.monsters[2].hp, hp);
    game.update(3650.0);
    assert!(game.monsters[2].hp < hp);

    assert!(game.aim_spell(skill::SHADOW_SKILL, game.hero.pos, 6000.0));
    game.update(6000.0);
    assert!(game.status.shadow);
    game.update(6000.0 + skill::SHADOW_CHANGE_MS);
    assert_eq!(game.model.armor(), armour);
}

#[test]
fn kinetic_spark_carries_a_knife_on_to_four_near_monsters() {
    let Some(mut game) = test_game() else { return };
    game.become_class(2, gm::Preset::Skilled);
    place(&mut game, &[0, 1, 2, 3, 4, 5].map(|k| IVec2::new(6, k - 2)));
    game.monsters[5].cell += IVec2::new(9, 0);
    game.status.spark = Some(11590);
    for _ in 0..100 {
        game.spark(Target::Monster(0), 1000, 0.0);
        if !game.casts.is_empty() {
            break;
        }
    }
    let sparks: Vec<_> = game.casts.iter().map(|c| (c.aim, c.damage)).collect();
    assert_eq!(sparks.len(), 4);
    assert!(
        sparks
            .iter()
            .all(|(aim, _)| !matches!(aim, Aim::Role(Target::Monster(0 | 5))))
    );
    assert_eq!(
        sparks.iter().map(|s| s.1).collect::<Vec<_>>(),
        [800, 640, 512, 409].map(Some)
    );
    assert!(
        game.casts
            .windows(2)
            .all(|pair| pair[1].start == pair[0].land)
    );
    for t in 1..60 {
        game.update(t as f64 * 100.0);
    }
    assert_eq!(game.monsters.iter().filter(|m| m.hp < 10_000).count(), 4);
}

#[test]
fn battle_stance_engages_after_skills_and_knife_bones_stay_finite() {
    let Some(mut game) = test_game() else { return };
    let cross = game.effects.cross_swords(614010);
    assert!(!cross.is_empty() && cross.iter().all(|m| game.effects.texture(m).is_some()));
    // Zero-scale frames on throwing knife release clips must produce finite bone matrices (no NaN).
    for clip in ["c3/0003/676/401.c3", "c3/0003/676/402.c3"] {
        let c3 = tq::c3::C3::parse(&game.vfs.read(clip).unwrap()).unwrap();
        let motion = &c3.motions[0];
        let mut mats = Vec::new();
        for f in 0..motion.frames {
            motion.pose(f as f32 + 0.5, &mut mats);
            assert!(
                mats.iter().all(|m| m.is_finite()),
                "{clip} frame {f} had non-finite bone"
            );
        }
    }

    // Casting a skill must engage BATTLE_STAND (300) once the cast clip finishes and hold it for 10 s.
    place(&mut game, &[IVec2::new(3, 0)]);
    game.spell = Some((1000, Aim::Role(Target::Monster(0))));
    game.update(0.0);
    game.update(2000.0);
    assert_eq!(
        game.hero
            .pose(2000.0, &mut game.model, &game.vfs, &game.db)
            .action,
        300
    );
    game.update(9999.0);
    assert_eq!(
        game.hero
            .pose(9999.0, &mut game.model, &game.vfs, &game.db)
            .action,
        300
    );
    game.update(10_500.0);
    assert_eq!(
        game.hero
            .pose(10_500.0, &mut game.model, &game.vfs, &game.db)
            .action,
        100
    );

    // Dual-knife normal throw releases at 100 ms (not ms/2) and ZoomNum starts right at impact.
    game.become_class(2, gm::Preset::Skilled);
    let knife = game.ui.inv.bag[0].unwrap();
    game.ui.inv.worn[Gear::Right as usize] = Some(knife);
    game.ui.inv.worn[Gear::Left as usize] = Some(knife);
    game.refresh_model();
    place(&mut game, &[IVec2::new(5, 0)]);
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    let arrow = game.arrows.first().unwrap();
    assert!(arrow.knife && arrow.release == 100.0 && arrow.origin.is_finite());
    assert!(!arrow.launched);
    game.update(100.0);
    assert!(game.arrows.first().unwrap().launched);
    let mut hit_at = None;
    for step in 11..150 {
        let t = step as f64 * 10.0;
        game.update(t);
        if game.monsters[0].hp < 10_000 {
            hit_at = Some(t);
            break;
        }
    }
    let hit_at = hit_at.expect("thrown knife should hit");
    assert_eq!(game.monsters[0].numbers.last().unwrap().start, hit_at);
}

#[test]
fn ninja_bloody_scythe_and_mortal_drag_require_scythe_and_drag_target_behind() {
    let Some(mut game) = test_game() else { return };
    game.become_class(3, gm::Preset::Skilled);
    place(
        &mut game,
        &[IVec2::new(4, 0), IVec2::new(3, 0), IVec2::new(9, 0)],
    );
    let at0 = game.monsters[0].pos;
    game.monsters[0].set_hull(vec![[
        at0 - Vec2::splat(20.0),
        at0 + Vec2::new(20.0, -20.0),
        at0 + Vec2::new(0.0, 20.0),
    ]]);

    // Katanas equipped: Scythe skills must be rejected.
    assert!(!game.aim_spell(11170, at0, 0.0));
    assert!(!game.aim_spell(11180, at0, 0.0));

    // Equip the Ninja Scythe (511) from bag[0].
    let scythe = game.ui.inv.bag[0]
        .take()
        .expect("Ninja preset carries a scythe");
    assert_eq!(scythe.id / 1000, 511);
    game.ui.inv.worn[Gear::Right as usize] = Some(scythe);
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.refresh_model();

    // Bloody Scythe shows the impact first and wounds at 500 ms.
    game.spell = Some((11170, Aim::Hero));
    game.update(0.0);
    game.update(499.0);
    assert_eq!(game.monsters[0].hp, 10_000);
    game.update(500.0);
    assert!(
        game.monsters[0].hp < 10_000
            && game.monsters[1].hp < 10_000
            && game.monsters[2].hp == 10_000
    );
    assert_eq!(game.monsters[0].numbers.last().unwrap().start, 500.0);

    // Mortal Drag elongates the scythe, hooks at DRAG_HOOK_MS, and swings target behind the hero.
    let origin = game.hero.cell;
    let start_cell = game.monsters[0].cell;
    let hp_before = game.monsters[0].hp;
    game.spell = Some((11180, Aim::Role(Target::Monster(0))));
    game.update(2000.0);
    game.update(2400.0);
    assert!(
        (game.hero.r_weapon_scale - 0.4).abs() < 0.01,
        "scythe should scale to target distance (got {})",
        game.hero.r_weapon_scale
    );
    assert_eq!(game.monsters[0].cell, start_cell);
    // Hook triggers at 2000 + DRAG_HOOK_MS (561 ms), swing completes at +DRAG_SWING_MS (297 ms).
    game.update(2000.0 + skill::DRAG_HOOK_MS);
    game.update(2000.0 + skill::DRAG_HOOK_MS + 100.0);
    assert!(game.monsters[0].lift > 0.0, "target should arc during drag");
    game.update(2000.0 + skill::DRAG_HOOK_MS + skill::DRAG_SWING_MS + 50.0);
    assert_eq!(game.hero.r_weapon_scale, 1.0);
    assert!(game.monsters[0].hp < hp_before);
    assert!(
        game.monsters[0].cell.x < origin.x,
        "target must land behind hero (got {:?} vs hero {:?})",
        game.monsters[0].cell,
        origin
    );
    // Still on 6 s cooldown right after cast.
    game.spell = Some((11180, Aim::Role(Target::Monster(1))));
    game.update(4000.0);
    assert!(game.casts.iter().all(|c| c.id != 11180 || c.start < 3000.0));
}

#[test]
fn ninja_bloody_scythe_casts_while_moving_and_charging() {
    let Some(mut game) = test_game() else { return };
    game.become_class(3, gm::Preset::Skilled);
    let scythe = game.ui.inv.bag[0]
        .take()
        .expect("Ninja preset carries a scythe");
    assert_eq!(scythe.id / 1000, 511);
    game.ui.inv.worn[Gear::Right as usize] = Some(scythe);
    game.ui.inv.worn[Gear::Left as usize] = None;
    // Equip a Riding Crop (203009) so mounted combat stays mounted.
    game.ui.inv.worn[Gear::Crop as usize] = Some(Stack {
        id: 203009,
        amount: 1,
    });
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
    assert!(
        game.hero.mounted && game.hero.is_moving() && game.hero.charging(),
        "Bloody Scythe must not halt or interrupt a mounted charge"
    );
    let east_facing = game.casts[0].facing;
    assert!(
        (east_facing - role::facing(aim_east - pos_before)).abs() < 1.0,
        "expected mouse-aimed facing (got {east_facing})"
    );
    game.update(150.0);
    assert!(
        game.hero.pos.distance(pos_before) > 1.0,
        "hero must keep advancing right after casting"
    );

    // Wait for cast to finish and aim West with the mouse without moving West first.
    for t in (150..=1200).step_by(50) {
        game.update(f64::from(t));
    }
    let aim_west = game.hero.pos + Vec2::new(-200.0, 0.0);
    assert!(game.aim_spell(skill::BLOODY_SCYTHE, aim_west, 1200.0));
    game.update(1250.0);
    assert_eq!(game.casts.len(), 2);
    let west_facing = game.casts[1].facing;
    assert!(
        (east_facing - west_facing).abs() > 90.0,
        "expected distinct facing angles (east={east_facing}, west={west_facing})"
    );
}

#[test]
fn monk_skills_kick_airborne_switch_auras_shackle_and_triple_hit() {
    let Some(mut game) = test_game() else { return };
    game.become_class(4, gm::Preset::Skilled);
    place(
        &mut game,
        &[IVec2::new(2, 0), IVec2::new(-2, 0), IVec2::new(6, 0)],
    );

    // Radiant Palm hits in a 4-pace line toward aim and misses monsters behind or too far.
    let aim = game.hero.cell + IVec2::new(4, 0);
    game.spell = Some((10381, Aim::Cell(aim)));
    game.update(0.0);
    game.update(499.0);
    assert_eq!(game.monsters[0].hp, 10_000);
    game.update(500.0);
    assert!(
        game.monsters[0].hp < 10_000
            && game.monsters[1].hp == 10_000
            && game.monsters[2].hp == 10_000
    );

    // Whirlwind Kick hits within fixed 5 paces (front + back), knocks targets airborne, and respects 1.5 s cd.
    assert!(
        game.ui.magics[&10415]
            .ranks
            .iter()
            .all(|r| r.range == 5)
    );
    let hp0 = game.monsters[0].hp;
    game.spell = Some((10415, Aim::Hero));
    game.update(1500.0);
    assert!(
        game.casts.iter().any(|c| c.id == 10415),
        "Whirlwind Kick should cast (next_swing={}, busy={})",
        game.next_swing,
        game.hero.busy()
    );
    game.update(1800.0);
    assert!(
        game.monsters[0].hp < hp0 && game.monsters[1].hp < 10_000 && game.monsters[2].hp == 10_000,
        "hps: {:?} vs hp0={} (range={}, dist={})",
        [
            game.monsters[0].hp,
            game.monsters[1].hp,
            game.monsters[2].hp
        ],
        hp0,
        game.ui.magics[&10415].ranks[0].range,
        game.ui.magics[&10415].ranks[0].distance
    );
    game.update(1950.0);
    assert!(
        game.monsters[0].lift > 10.0,
        "Whirlwind Kick must knock monsters into the air"
    );
    let kick_pose = game.monsters[0].pose(1950.0, &game.vfs, &game.db);
    assert!(
        kick_pose.ground < kick_pose.lift,
        "shadow must stay on the ground while airborne"
    );
    assert_eq!(
        kick_pose.action, 330,
        "monster without 923 flips onto its back (330) while kicked airborne"
    );
    game.spell = Some((10415, Aim::Hero));
    game.update(2500.0);
    assert!(game.casts.iter().all(|c| c.id != 10415 || c.start < 2000.0));

    // Auras: activate Tyrant (10395), switch to Fend (10410), toggle Fend off.
    game.spell = Some((10395, Aim::Hero));
    game.update(3500.0);
    game.update(4100.0);
    assert_eq!(game.status.aura, Some(10395));
    game.spell = Some((10410, Aim::Hero));
    game.update(5500.0);
    game.update(6100.0);
    assert_eq!(game.status.aura, Some(10410));
    game.spell = Some((10410, Aim::Hero));
    game.update(7500.0);
    game.update(8100.0);
    assert_eq!(game.status.aura, None);

    // Oblivion is an XP skill: grants haste & 200% damage once XP is full.
    game.hero.add_xp(100, 9500.0);
    game.spell = Some((10390, Aim::Hero));
    game.update(9500.0);
    game.update(10_100.0);
    assert!(game.hero.haste_until > 10_100.0 && game.status.oblivion_until > 10_100.0);
}

#[test]
fn pirate_skills_dash_bombs_black_spot_and_chain_shots() {
    let Some(mut game) = test_game() else { return };
    game.become_class(5, gm::Preset::Skilled);
    let origin = game.hero.cell;
    place(
        &mut game,
        &[
            IVec2::new(3, 0),
            IVec2::new(6, 0),
            IVec2::new(6, 2),
            IVec2::new(15, 0),
        ],
    );

    // Blade Tempest dashes toward aim, hits corridor monsters, marks Black Spot, and resets Eagle Eye cd.
    game.cooldowns.insert(skill::EAGLE_EYE, 99_999.0);
    game.spell = Some((11110, Aim::Cell(origin + IVec2::new(8, 0))));
    game.update(0.0);
    game.update(300.0);
    assert_eq!(game.cooldowns.get(&skill::EAGLE_EYE), None);
    assert!(game.monsters[0].hp < 10_000 && game.monsters[1].hp < 10_000);
    assert!(game.monsters[0].black_spot_until > 300.0);
    assert!(
        game.hero.cell.x > origin.x,
        "Blade Tempest dash must finish within 300 ms"
    );

    // Eagle Eye shooting a Black-Spotted target resets its own cooldown via Adrenaline Rush.
    let hp0 = game.monsters[0].hp;
    game.spell = Some((11030, Aim::Role(Target::Monster(0))));
    game.update(1500.0);
    game.update(2500.0);
    assert!(game.monsters[0].hp < hp0);
    assert_eq!(game.cooldowns.get(&skill::EAGLE_EYE), None);

    // Gale Bomb knocks monsters back away from the blast.
    let hero_now = game.hero.cell;
    place(
        &mut game,
        &[IVec2::new(4, 0), IVec2::new(5, 1), IVec2::new(14, 0)],
    );
    let before0 = game.monsters[0].cell;
    game.spell = Some((11070, Aim::Cell(hero_now + IVec2::new(3, 0))));
    game.update(4000.0);
    for t in 1..25 {
        game.update(4000.0 + t as f64 * 100.0);
    }
    assert!(game.monsters[0].hp < 10_000);
    assert!(
        game.monsters[0].cell.x > before0.x,
        "Gale Bomb should knock target away from blast"
    );

    // Scurvy Bomb deals AoE damage.
    place(&mut game, &[IVec2::new(4, 0), IVec2::new(4, 2)]);
    game.spell = Some((11040, Aim::Cell(game.hero.cell + IVec2::new(4, 0))));
    game.update(8000.0);
    for t in 1..25 {
        game.update(8000.0 + t as f64 * 100.0);
    }
    assert!(game.monsters[0].hp < 10_000);

    // Cannon Barrage (XP skill) activates a 60 s Continued XP state, firing once per cast (1 s CD),
    // dealing 500% damage to normal monsters and 100% to bosses.
    place(&mut game, &[IVec2::new(4, 0), IVec2::new(4, 1)]);
    game.monsters[0].hp = 50_000;
    game.monsters[1].hp = 50_000;
    game.monsters[1].kind.boss = true;
    game.hero.add_xp(100, 12_000.0);
    game.hit(
        ui::Hit::XpSpell(skill::CANNON_BARRAGE_ID),
        game.hero.pos,
        12_000.0,
    );
    assert!(
        !game.hero.xp_ready(12_000.0),
        "activating Cannon Barrage must consume XP"
    );
    assert_eq!(game.continued_xp(12_000.0), Some(skill::CANNON_BARRAGE_ID));
    let aim_cell = game.hero.cell + IVec2::new(4, 0);
    let aim_world = game.world.cell_to_world(aim_cell);
    assert!(
        game.click_world(aim_world, 12_000.0),
        "armed Cannon Barrage should fire on click"
    );
    game.update(12_000.0);
    game.update(12_400.0);
    let normal_dmg = 50_000 - game.monsters[0].hp;
    let boss_dmg = 50_000 - game.monsters[1].hp;
    assert!(
        normal_dmg > boss_dmg * 3,
        "Cannon Barrage should deal ~500% to normal ({normal_dmg}) vs 100% to boss ({boss_dmg})"
    );
    // Cooldown prevents re-firing within 1 s, then right-click fires again without needing XP full.
    assert!(!game.aim_spell(skill::CANNON_BARRAGE_ID, aim_world, 12_500.0));
    let hp_after_first = game.monsters[0].hp;
    game.right_click(aim_world, 13_500.0);
    for t in 0..10 {
        game.update(13_500.0 + t as f64 * 100.0);
    }
    assert!(
        game.monsters[0].hp < hp_after_first,
        "right-click must re-cast Cannon Barrage during 60 s XP state"
    );
    let until_before = game.status.active_xp.unwrap().until;
    // Expires cleanly after active_xp ends.
    game.update(until_before + 2000.0);
    assert_eq!(game.continued_xp(until_before + 2000.0), None);
    assert!(!game.aim_spell(skill::CANNON_BARRAGE_ID, aim_world, until_before + 2000.0));

    // Blackbeard's Rage (XP skill) activates a 60 s Continued XP state and chains pistol shots across up to 5 targets at max rank.
    let t_br = until_before + 3000.0;
    place(
        &mut game,
        &[
            IVec2::new(4, 0),
            IVec2::new(5, 1),
            IVec2::new(5, -1),
            IVec2::new(6, 0),
            IVec2::new(6, 1),
        ],
    );
    game.hero.add_xp(100, t_br);
    game.hit(
        ui::Hit::XpSpell(skill::BLACKBEARDS_RAGE_ID),
        game.hero.pos,
        t_br,
    );
    assert_eq!(game.continued_xp(t_br), Some(skill::BLACKBEARDS_RAGE_ID));
    let m0_pos = game.monsters[0].pos - Vec2::new(0.0, 30.0);
    game.monsters[0].set_hull(vec![[
        m0_pos - Vec2::splat(20.0),
        m0_pos + Vec2::new(20.0, -20.0),
        m0_pos + Vec2::new(0.0, 20.0),
    ]]);
    assert!(game.click_world(m0_pos, t_br));
    game.update(t_br);
    for step in 1..30 {
        game.update(t_br + step as f64 * 100.0);
    }
    assert!(
        game.monsters.iter().all(|m| m.hp < 10_000),
        "max-rank Blackbeard's Rage must chain to all 5"
    );
    // Second shot during the same 60 s Continued XP state via right-click without refilling XP.
    let hp_before_second = game.monsters[0].hp;
    game.right_click(m0_pos, t_br + 3500.0);
    game.update(t_br + 3500.0);
    for step in 1..20 {
        game.update(t_br + 3500.0 + step as f64 * 100.0);
    }
    assert!(
        game.monsters[0].hp < hp_before_second,
        "Blackbeard's Rage must fire repeatedly during 60 s XP state"
    );
    // Pressing `a` (attack_nearest) during Blackbeard's Rage must cast Blackbeard's Rage, not melee with the rapier.
    let hp_before_a: Vec<u32> = game.monsters.iter().map(|m| m.hp).collect();
    assert!(game.attack_nearest(t_br + 6000.0));
    assert!(game.spell == Some((skill::BLACKBEARDS_RAGE_ID, Aim::Role(Target::Monster(0)))));
    assert_eq!(game.target, None);
    game.update(t_br + 6000.0);
    for step in 1..20 {
        game.update(t_br + 6000.0 + step as f64 * 100.0);
    }
    assert!(
        game.monsters
            .iter()
            .zip(hp_before_a)
            .all(|(m, before)| m.hp < before),
        "`a` key during Blackbeard's Rage must chain-hit all 5 targets"
    );
    game.status.active_xp = None;

    // Kraken's Revenge marks up to 3 monsters with Black Spot.
    let t_kr = t_br + 9000.0;
    place(
        &mut game,
        &[IVec2::new(3, 0), IVec2::new(3, 1), IVec2::new(2, -1)],
    );
    game.spell = Some((11100, Aim::Role(Target::Monster(0))));
    game.update(t_kr);
    for t in 1..25 {
        game.update(t_kr + t as f64 * 100.0);
    }
    assert!(
        game.monsters
            .iter()
            .all(|m| m.black_spot_until > t_kr + 2000.0)
    );
}

#[test]
fn failed_skill_cast_does_not_interrupt_walking() {
    let Some(mut game) = test_game() else { return };
    game.become_class(5, gm::Preset::Skilled);
    let dest = game.hero.cell + IVec2::new(10, 0);
    let aim = game.world.cell_to_world(dest);
    game.hero.walk_to(&game.world, dest);
    game.update(0.0);
    assert!(game.hero.busy(), "hero should be walking");

    // Spamming a skill on cooldown must NOT halt movement.
    game.cooldowns.insert(11110, 5000.0);
    assert!(!game.aim_spell(11110, aim, 150.0));
    game.update(200.0);
    assert!(
        game.hero.busy() && game.spell.is_none(),
        "cooldown must not stop walking"
    );
}

#[test]
fn blocked_blade_tempest_still_faces_cursor() {
    let Some(mut game) = test_game() else { return };
    game.become_class(5, gm::Preset::Skilled);
    let east = game.world.cell_to_world(game.hero.cell + IVec2::new(6, 0));
    let west = game.world.cell_to_world(game.hero.cell + IVec2::new(-6, 0));
    game.hero.dash(
        0.0,
        east,
        (game.hero.cell, None),
        928,
        &game.vfs,
        &game.db,
        &mut game.model,
    );
    let facing_east = game.hero.facing();
    game.hero.dash(
        500.0,
        west,
        (game.hero.cell, None),
        928,
        &game.vfs,
        &game.db,
        &mut game.model,
    );
    let facing_west = game.hero.facing();
    let expected_west = role::facing(west - game.hero.pos);
    assert!(
        (facing_west - expected_west).abs() < 1e-3,
        "hero must face cursor when dash is blocked: got {facing_west}, expected {expected_west}"
    );
    assert!(
        (facing_west - facing_east).abs() > 1.0,
        "hero facing must change toward new cursor direction"
    );
}

#[test]
fn directional_skill_effect_faces_this_cast_not_the_last() {
    let Some(mut game) = test_game() else { return };
    game.become_class(5, gm::Preset::Skilled);
    let mut now = 0.0;
    let mut facings = Vec::new();
    for step in [IVec2::new(6, 0), IVec2::new(0, -6), IVec2::new(-6, 0)] {
        let aim = game.world.cell_to_world(game.hero.cell + step);
        let expected = role::facing(aim - game.hero.pos);
        game.cooldowns.clear();
        game.next_cast = 0.0;
        assert!(game.aim_spell(11110, aim, now));
        game.update(now + 50.0);
        let cast = game.casts.last().expect("Blade Tempest cast");
        assert!(
            (cast.facing - expected).abs() < 1.0,
            "effect must face this cast's aim {expected}, got {}",
            cast.facing
        );
        facings.push(cast.facing);
        for t in 1..=20 {
            game.update(now + 50.0 + f64::from(t) * 100.0);
        }
        now += 2500.0;
    }
    assert!((facings[0] - facings[1]).abs() > 1.0 && (facings[1] - facings[2]).abs() > 1.0);
}

#[test]
fn xp_system_charges_gates_casts_extends_on_kills_and_flies() {
    let Some(mut game) = test_game() else { return };
    // Warrior: Superman requires XPFULL, consumes XP, gives 10x monster damage, extends +1 s on kill.
    game.become_class(1, gm::Preset::Skilled);
    assert!(!game.hero.xp_ready(0.0));
    assert!(!game.aim_spell(skill::SUPERMAN, game.hero.pos, 0.0));
    // Passive XP ticks +1 every 3 s.
    game.update(1500.0);
    assert_eq!(game.hero.xp, 0);
    assert_eq!(game.hero.xp_shown, 0.005);
    game.update(3000.0);
    assert_eq!(game.hero.xp_shown, 0.01);
    game.update(5900.0);
    let before = game.hero.xp_shown;
    game.hero.sync_xp(2, 0.0, 5950.0);
    game.update(6000.0);
    assert_eq!(game.hero.xp, 2);
    assert!((before..before + 0.001).contains(&game.hero.xp_shown));
    game.update(9000.0);
    assert_eq!(game.hero.xp, 3);
    game.hero.add_xp(97, 9000.0);
    assert!(game.hero.xp_ready(9000.0));
    assert!(game.aim_spell(skill::SUPERMAN, game.hero.pos, 9000.0));
    game.update(9000.0);
    assert!(!game.hero.xp_ready(9000.0) && game.hero.xp == 0);
    assert!(
        game.status.active_xp.is_some(),
        "Superman must activate XP timer"
    );

    // Archer: Elementary Fly lifts hero 80 px above grounded shadow and plays fly clip 501.
    game.become_class(2, gm::Preset::Skilled);
    game.hero.add_xp(100, 15_000.0);
    assert!(game.aim_spell(skill::FLY, game.hero.pos, 15_000.0));
    game.update(15_000.0);
    game.update(17_000.0);
    assert!(game.hero.flying(17_000.0));
    let fly_pose = game
        .hero
        .pose(17_000.0, &mut game.model, &game.vfs, &game.db);
    assert!(fly_pose.lift >= fly_pose.ground + 79.0 && fly_pose.action == 501);

    // Ninja: Fatal Strike stops beside a distant monster when attacking.
    game.become_class(3, gm::Preset::Skilled);
    place(&mut game, &[IVec2::new(8, 0)]);
    game.hero.add_xp(100, 25_000.0);
    assert!(game.aim_spell(skill::FATAL_STRIKE, game.hero.pos, 25_000.0));
    game.update(25_000.0);
    game.update(27_000.0);
    let target_cell = game.monsters[0].cell;
    game.target = Some(0);
    game.update(27_100.0);
    assert_eq!(game.hero.cell, target_cell - IVec2::X);
    assert!(game.target.is_none() && game.strikes.is_empty());

    // XPFULL expires back to 0 after 20 s if unused.
    game.become_class(0, gm::Preset::Skilled);
    game.hero.add_xp(100, 40_000.0);
    assert!(game.hero.xp_ready(40_000.0));
    game.hero.sync_xp(100, 60_133.0, 40_133.0);
    assert_eq!(game.hero.xp_ready_since, 40_000.0);
    assert!(game.hero.xp_ready(60_000.0));
    game.update(60_133.0);
    assert!(!game.hero.xp_ready(60_133.0) && game.hero.xp == 0);
}

#[test]
fn line_waves_projectile_speeds_jump_haste_and_oblivion_beads() {
    let Some(mut game) = test_game() else { return };
    // 1. S2DR45VP projects all units strictly onto one straight line (ignoring unit.offset.y).
    let step = s2dr45vp_step(Vec2::new(160.0, 90.0));
    assert!(step.length() > 15.0 && step.length() <= 32.5);
    let p1 = step * (60.0 / 32.0);
    let p2 = step * (444.0 / 32.0);
    assert!(
        (p1.x * p2.y - p1.y * p2.x).abs() < 1e-3,
        "FastBlade units must be collinear"
    );

    // 2. ScentSword strikes as its sword lands, with FastBlade's timing.
    game.become_class(0, gm::Preset::Skilled);
    game.hero.skills.push(skill::Skill {
        id: skill::SCENT_SWORD,
        level: 0,
    });
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack {
        id: 420309,
        amount: 1,
    });
    place(&mut game, &[IVec2::new(3, 0)]);
    let aim = game.monsters[0].pos;
    let hp_before = game.monsters[0].hp;
    assert!(game.aim_spell(skill::SCENT_SWORD, aim, 0.0));
    game.update(0.0);
    game.update(60.0);
    assert_eq!(
        game.monsters[0].hp, hp_before,
        "ScentSword must not hit before sword drops"
    );
    game.update(600.0);
    assert!(
        game.monsters[0].hp < hp_before,
        "ScentSword must hit once sword lands"
    );

    // 3. Projectile speeds: Eagle Eye, PoisonStar, and ArcherBane use CMagicEffectBodyTraceBody speeds.
    let ee = game.ui.magics[&skill::EAGLE_EYE].ranks[0]
        .art
        .flight_ms(game.ui.magics[&skill::EAGLE_EYE].represent, 250.0);
    let ps = game.ui.magics[&skill::POISON_STAR].ranks[0]
        .art
        .flight_ms(game.ui.magics[&skill::POISON_STAR].represent, 250.0);
    let ab = game.ui.magics[&6004].ranks[0]
        .art
        .flight_ms(game.ui.magics[&6004].represent, 250.0);
    assert!(
        ee < 260.0 && ps < 450.0 && ab < 400.0,
        "projectiles too slow: ee={ee} ps={ps} ab={ab}"
    );

    // 4. Cyclone and Oblivion speed up jumping as well as running.
    game.become_class(0, gm::Preset::Skilled);
    game.update(2000.0);
    let start_cell = game.hero.cell;
    let jump_dest = start_cell + IVec2::new(7, 0);
    game.hero.jump_to(jump_dest);
    game.update(2016.0);
    let mut normal_t = 2016.0;
    while game.hero.airborne() && normal_t < 4000.0 {
        normal_t += 16.0;
        game.update(normal_t);
    }
    let normal_dur = normal_t - 2016.0;
    game.hero.add_xp(100, 4500.0);
    assert!(game.aim_spell(skill::CYCLONE, game.hero.pos, 4500.0));
    game.update(4500.0);
    game.update(6000.0);
    game.hero.jump_to(start_cell);
    game.update(6016.0);
    let mut haste_t = 6016.0;
    while game.hero.airborne() && haste_t < 8000.0 {
        haste_t += 16.0;
        game.update(haste_t);
    }
    let haste_dur = haste_t - 6016.0;
    assert!(
        normal_dur > 400.0 && haste_dur < normal_dur * 0.65,
        "Cyclone must speed up jumps: normal={normal_dur} haste={haste_dur}"
    );

    // 5. Monk Oblivion has no Soul Shackle aura, tracks 32 Prayer Beads on kills, and speeds jumps.
    assert!(skill::xp_status_effect(skill::OBLIVION_ID).is_none());
    game.become_class(4, gm::Preset::Skilled);
    game.hero.add_xp(100, 10_000.0);
    assert!(game.aim_spell(skill::OBLIVION_ID, game.hero.pos, 10_000.0));
    game.update(10_000.0);
    assert!(game.hero.speed_mult(10_500.0) > 1.4 && game.status.oblivion_beads == 0);
}

/// `CPhysics::S2DR45VP(dir, pos)`: projects along the isometric aim vector (scale 16..32 per 32 px).
fn s2dr45vp_step(delta: Vec2) -> Vec2 {
    if delta == Vec2::ZERO {
        return Vec2::new(32.0, 0.0);
    }
    let ratio = if delta.x == 0.0 {
        0.0
    } else if delta.y == 0.0 {
        2.0
    } else {
        (delta.x / delta.y).abs()
    };
    let scale = if ratio > 2.0 {
        32.0
    } else {
        16.0 + 8.0 * ratio
    };
    delta.normalize() * scale
}

/// `CXpDivineIntervention::GetBurstMoveX(k)` for bead `k` in `1..=32` (spacing 14.33 half-steps).
fn oblivion_bead_x(k: u32, scale: f32) -> f32 {
    let k = k as i32;
    let signed = if k <= 16 {
        -((16 - k) * 2 + 1)
    } else {
        (k - 17) * 2 + 1
    };
    signed as f32 * 14.33 * scale
}

#[test]
fn losing_the_server_ends_the_game() {
    let Some(mut game) = test_game_on(test_server(Vec::new(), true)) else {
        return;
    };
    for now in [1.0, 2.0] {
        std::thread::sleep(std::time::Duration::from_millis(100));
        game.update(now);
    }
    assert!(game.quit);
}

#[test]
fn the_dead_lie_three_seconds_then_walk_as_ghosts_and_rise_whole_twenty_seconds_on() {
    let Some(mut game) = test_game() else { return };
    game.target = Some(0);
    game.hero.run = false;
    let walk = game
        .hero
        .cells_per_ms(0.0, &game.vfs, &game.db, &mut game.model);
    game.hero.run = true;
    // The server says when the hero falls.
    game.die(1000.0);
    game.update(1000.0);
    assert!(game.hero.dead() && !game.hero.ghost && game.target.is_none());
    assert!(!game.aim_spell(1000, game.monsters[0].pos, 1100.0));
    assert_eq!(game.hero.revive_ms(1000.0), None);
    let ghost = 1000.0 + hero::GHOST_MS;
    game.update(ghost);
    assert!(game.hero.ghost && game.model.look() == 98);
    assert!(!game.hero.running(ghost));
    game.hero.pace = 1.5;
    let speed = game
        .hero
        .cells_per_ms(ghost, &game.vfs, &game.db, &mut game.model);
    assert!((speed / walk - 1.0).abs() < 0.001);
    let from = game.hero.cell;
    let to = game.world.jump_target(from, from + IVec2::X * 5).unwrap();
    game.hero.jump_to(to);
    game.update(ghost + 16.0);
    assert_eq!(game.hero.jump_dest(), None);
    assert_eq!(game.hero.cell, from);
    assert_eq!(game.hero.revive_ms(ghost), Some(20_000));
    game.hero
        .travel_to(game.world.cell_to_world(to), Travel::Leap);
    for i in 1..=15 {
        game.update(ghost + 16.0 + i as f64 * 16.0);
        assert_eq!(game.hero.jump_dest(), None);
    }
    assert_eq!((game.hero.cell - from).abs().max_element(), 1);
    let ready = 1000.0 + f64::from(net::REVIVE_MS);
    assert_eq!(game.hero.revive_ms(ready - 1.0), Some(1));
    game.update(ready);
    assert_eq!(game.hero.revive_ms(ready), Some(0));
    game.hit(Hit::Revive, game.hero.pos, 25_000.0);
    // Where and when the dead rise is the server's to say.
    assert!(game.hero.dead());
    game.revive(25_000.0);
    let stats = game.hero.stats(game.ui.worn_items());
    assert!(
        !game.hero.dead()
            && game.hero.hp == stats.max_hp
            && game.model.look() != 98
            && game.hero.revive_ms(25_000.0).is_none()
    );
}

#[test]
fn a_shackled_ghost_stays_where_it_fell() {
    let shackled = net::Down::Shackled {
        id: 1,
        by: 2,
        secs: 30,
    };
    let missed = net::Down::Shackled {
        id: 1,
        by: 3,
        secs: 0,
    };
    let Some(mut game) = test_game_on(test_server(vec![shackled, missed], false)) else {
        return;
    };
    std::thread::sleep(std::time::Duration::from_millis(100));
    game.hero.hp = 0;
    game.die(1000.0);
    game.update(1000.0);
    assert_eq!(game.status.shackled_until, 31_000.0);
    assert!(
        game.hit_fx
            .iter()
            .any(|(_, effect, _)| effect == SHACKLE_HIT)
    );
    assert!(
        game.hit_fx
            .iter()
            .any(|(_, effect, _)| effect == SHACKLE_MISS)
    );
    game.update(1000.0 + hero::GHOST_MS);
    let cell = game.hero.cell;
    game.hero.walk_to(&game.world, cell + IVec2::new(3, 0));
    for t in 1..60 {
        game.update(4000.0 + t as f64 * 50.0);
    }
    assert!(game.hero.ghost && game.hero.cell == cell);
}

#[test]
fn ninja_xp_and_class_skill_qa_regressions() {
    let Some(mut game) = test_game() else { return };

    game.become_class(3, gm::Preset::Maxed);
    assert!(game.model.clip(&game.vfs, &game.db, 909).is_some());
    // Casting Shuriken Vortex while sitting stands the hero up and enters action 912 immediately.
    assert!(
        game.hero
            .gesture(hero::SIT, 900.0, &game.vfs, &game.db, &mut game.model)
    );
    assert_eq!(
        game.hero
            .pose(950.0, &mut game.model, &game.vfs, &game.db)
            .action,
        hero::SIT
    );
    place(&mut game, &[IVec2::new(8, 0)]);
    game.monsters[0].hp = 1;
    game.hero.add_xp(100, 1000.0);
    assert!(game.aim_spell(skill::SHURIKEN_VORTEX, game.hero.pos, 1000.0));
    game.update(1000.0);
    assert_eq!(game.hero.vortex_until, 21_000.0);
    assert_eq!(game.monsters[0].hp, 1);
    assert!(game.hit_fx.iter().any(|(_, fx, _)| fx == "cyclonehand"));
    assert!(game.effects.texture("cyclonehanddart").is_some());
    assert_eq!(
        game.hero
            .pose(1000.0, &mut game.model, &game.vfs, &game.db)
            .action,
        912
    );
    assert!(
        !game
            .hero
            .gesture(hero::SIT, 1050.0, &game.vfs, &game.db, &mut game.model)
    );
    assert!(!game.attack_nearest(1000.0));

    let before_jump = game.hero.cell;
    game.hero.jump_to(before_jump + IVec2::new(4, 0));
    game.update(1100.0);
    assert!(!game.hero.airborne() && game.hero.cell == before_jump);

    // First pulse fires at +1000 ms (t=2000): it briefly pauses movement and hits only when the
    // expanding shuriken ring reaches the distant target, not at t=2000.
    let from = game.hero.cell;
    let to = from + IVec2::new(2, 0);
    assert!(game.world.walkable(to));
    game.hero.walk_to(&game.world, to);
    game.update(1950.0);
    game.update(2000.0);
    assert!(game.hero.busy(), "a throw stops it for a moment");
    let thrown = game.hero.pos;
    assert_eq!(
        game.hero
            .pose(2000.0, &mut game.model, &game.vfs, &game.db)
            .action,
        912
    );
    assert_eq!(
        game.monsters[0].hp, 1,
        "far target is not hit before shurikens arrive"
    );
    for t in (2050..=2700).step_by(50) {
        game.update(f64::from(t));
    }
    assert_eq!(
        game.monsters[0].hp, 0,
        "far target is hit once shurikens reach it"
    );
    assert_eq!(game.casts[0].from, thrown);
    assert_eq!(game.hero.cell, to, "it goes on its way after the throw");
    assert_eq!(game.hero.vortex_until, 21_000.0);
    for t in (4000..20_000).step_by(2000) {
        game.update(f64::from(t));
        game.update(f64::from(t) + skill::VORTEX_MS);
    }
    // Tenth pulse fires at t=20_000 and finishes before expiry at t=21_000; no shurikens throw at expiry.
    place(&mut game, &[IVec2::X]);
    game.monsters[0].hp = 1;
    game.update(20_000.0);
    game.update(20_000.0 + skill::VORTEX_MS);
    assert_eq!(
        game.monsters[0].hp, 0,
        "the tenth pulse lands before expiry"
    );
    let last_pulse = game.casts[0].pulse_at;
    let end = 21_000.0;
    game.update(end);
    assert!(!game.hero.vortex(end));
    assert_eq!(
        game.casts[0].pulse_at, last_pulse,
        "no shuriken pulse fires at or after expiry"
    );
    assert!(game.hit_fx.iter().any(|(_, fx, _)| fx == "cyclonehandend"));

    let t_fs = end + 2000.0;
    game.hero.add_xp(100, t_fs);
    assert!(game.aim_spell(skill::FATAL_STRIKE, game.hero.pos, t_fs));
    game.update(t_fs);
    assert_eq!(game.status.fatal_strike_until, t_fs + 60_000.0);
    game.update(t_fs + 1900.0);
    assert!(game.hit_fx.iter().all(|(_, fx, _)| fx != "endurexpappear"));
    assert!(
        game.casts
            .iter()
            .any(|cast| cast.id == skill::FATAL_STRIKE && cast.struck.len() == 1)
    );
    place(&mut game, &[IVec2::new(15, 0)]);
    let far = game.monsters[0].cell;
    assert!(game.world.walkable(far));
    game.monsters[0].hp = 10_000_000;
    let seed = game.rng.0;
    let base_damage = game.blow(100, Target::Monster(0), t_fs + 2000.0);
    game.rng.0 = seed;
    game.target = Some(0);
    game.update(t_fs + 2000.0);
    assert_eq!(game.hero.cell, far - IVec2::X);
    assert_eq!(
        game.hero
            .pose(t_fs + 2000., &mut game.model, &game.vfs, &game.db)
            .action,
        300
    );
    assert!(
        game.combo_images
            .iter()
            .any(|c| c.4 && c.1.feet == game.hero.pos && (915..=917).contains(&c.1.action))
    );
    assert!(game.target.is_none() && game.strikes.is_empty());
    assert!(game.hit_fx.iter().any(|(_, fx, _)| fx == "endurexpattack"));
    assert!(
        !game
            .hit_fx
            .iter()
            .any(|(_, fx, _)| fx == "endurexpappear" || fx == "endurexpdeath")
    );
    let hp = game.monsters[0].hp;
    assert_eq!(10_000_000 - hp, 5 * base_damage);
    game.update(t_fs + 5000.0);
    assert_eq!(game.monsters[0].hp, hp, "each click is one strike");

    game.monsters[0].hp = 1;
    game.target = Some(0);
    game.update(t_fs + 5100.0);
    assert_eq!(
        game.monsters[0].hp, 0,
        "striking from the adjacent cell still lands"
    );
    assert_eq!(game.fatal_kills, 1);
    assert_eq!(game.status.fatal_strike_until, t_fs + 60_000.0);
    assert!(game.hit_fx.iter().any(|(_, fx, _)| fx == "endurexpdeath"));
    assert!(
        game.hit_fx
            .iter()
            .any(|(_, fx, _)| fx == skill::FATAL_GLYPHS[0])
    );
    game.update(t_fs + 60_000.0);
    assert!(game.fatal_strike(t_fs + 60_000.0).is_none());
    assert_eq!(game.fatal_fade, t_fs + 60_000.0);

    // Taoist: Invisibility (1075) sets its timer.
    let t_revert = t_fs + 70_000.0;
    game.become_class(6, gm::Preset::Maxed);
    game.hero.add_xp(100, t_revert);
    assert!(game.aim_spell(skill::INVISIBILITY, game.hero.pos, t_revert + 3000.0));
    game.update(t_revert + 3000.0);
    game.update(t_revert + 4000.0);
    assert!(game.status.invisible_until > t_revert + 15_000.0);

    // Warrior: Shield (1020) boosts effective_defense; Accuracy (1015) has a valid EffectDb aura.
    let t_war = t_revert + 50_000.0;
    game.become_class(1, gm::Preset::Maxed);
    game.hero.add_xp(100, t_war);
    assert!(game.aim_spell(skill::SHIELD, game.hero.pos, t_war));
    game.update(t_war);
    assert_eq!(game.status.xp_defense.map(|(share, _)| share), Some(300));
    assert!(
        game.effects
            .texture(skill::xp_status_effect(skill::ACCURACY).unwrap())
            .is_some()
    );

    game.become_class(1, gm::Preset::Skilled);
    let t_stance = t_war + 2500.0;
    assert!(game.aim_spell(skill::DEFENSIVE_STANCE, game.hero.pos, t_stance));
    game.update(t_stance);
    game.update(t_stance + 1000.0);
    assert_eq!(
        game.hero.defensive_stance.map(|(share, _)| share),
        Some(200)
    );
    assert!(!game.hero.running(t_stance + 1000.0));
    game.hero.jump_to(game.hero.cell + IVec2::X);
    game.update(t_stance + 1050.0);
    assert!(!game.hero.airborne());
    assert!(game.aim_spell(skill::DEFENSIVE_STANCE, game.hero.pos, t_stance + 2000.0));
    game.update(t_stance + 2000.0);
    assert!(game.hero.defensive_stance.is_none());
}

#[test]
fn walks_at_any_pace_keep_off_blocked_cells() {
    let Some(game) = test_game() else { return };
    let w = &game.world;
    for (a, b) in [((600, 600), (300, 278)), ((300, 278), (600, 600))] {
        let from = w.cell_to_world(IVec2::from(a));
        let route: std::collections::VecDeque<Vec2> =
            w.travel(from, w.cell_to_world(IVec2::from(b)), &[]).into();
        for k in 1..100 {
            let (mut pos, mut route, mut leg) = (from, route.clone(), (Vec2::NAN, Vec2::NAN));
            while !route.is_empty() {
                world::advance(&mut pos, &mut leg, &mut route, k as f32 * 0.0013);
                assert!(
                    w.walkable(w.world_to_cell(pos)),
                    "{a:?} at {} a frame",
                    k as f32 * 0.0013
                );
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
            g.hero.blink(&g.world, start, 0.0);
            (g.hero.mounted, g.hero.run, g.hero.vigor, g.hero.max_vigor) =
                (mounted, run, 1000, 1000);
            let fixed = g.hero.pos + off;
            for t in (0..=2500).step_by(16) {
                let to = if follow { g.hero.pos + off } else { fixed };
                if charge {
                    g.hero.charge_to_point(to)
                } else {
                    g.hero.walk_to_point(to)
                }
                g.hero
                    .update(f64::from(t), &g.world, None, &g.vfs, &g.db, &mut g.model);
                assert!(
                    g.world.walkable(g.hero.cell),
                    "toward {k}/16 at {t} ms stood on {}",
                    g.hero.cell
                );
            }
        }
    }
}

#[test]
fn quake_is_one_smooth_push() {
    for (times, top) in [(None, 120), (Some([100.0, 267.0, 447.0]), 267)] {
        assert_eq!(quake(-1.0, times), 0.0);
        assert_eq!(quake(3000.0, times), 0.0);
        let curve: Vec<f32> = (0..3000).map(|t| quake(f64::from(t), times)).collect();
        let low = curve.iter().copied().fold(0.0, f32::min);
        assert_eq!(curve.iter().position(|&y| y == low), Some(top));
        assert!(curve.windows(2).all(|w| (w[1] - w[0]).abs() < 0.08));
        let steps: Vec<f32> = curve
            .windows(2)
            .map(|w| w[1] - w[0])
            .filter(|d| *d != 0.0)
            .collect();
        assert_eq!(steps.windows(2).filter(|d| d[0] * d[1] < 0.0).count(), 1);
    }
    // It holds still until it starts.
    assert_eq!(quake(100.0, Some([100.0, 267.0, 447.0])), 0.0);
}

#[test]
fn whirlwind_kick_syncs_caster_ground_and_hovering_targets() {
    let Some(mut game) = test_game() else { return };
    game.become_class(4, gm::Preset::Skilled);
    // Find one ground monster (pheasant) and one hovering monster (robin).
    let pheasant = game
        .monsters
        .iter()
        .position(|m| m.kind.look == 104)
        .expect("pheasant");
    let robin = game
        .monsters
        .iter()
        .position(|m| m.kind.look == 132)
        .expect("robin");
    let cell_a = game.hero.cell + IVec2::new(2, 0);
    let cell_b = game.hero.cell + IVec2::new(-2, 0);
    for (i, cell) in [(pheasant, cell_a), (robin, cell_b)] {
        game.monsters[i].appear(&game.world, cell, cell, 10_000, 0.0, 0.0);
        game.monsters[i].hp = 10_000;
    }
    let hover = game.monsters[robin].hover();
    assert!(
        hover > 50.0,
        "robin should hover well above ground, got {hover}"
    );

    // Cast Whirlwind Kick at t=0; liftoff begins at 132 ms (frame 4 of action 921).
    game.spell = Some((10415, Aim::Hero));
    game.update(0.0);
    game.update(132.0);

    // At 165 ms (33 ms after liftoff, caster ~13.5 px high): pheasant rises immediately,
    // while robin stays at its hover height until the Monk reaches it.
    game.update(165.0);
    let g_p = game.world.stacked(cell_a) as f32;
    let g_r = game.world.stacked(cell_b) as f32;
    assert!(
        game.monsters[pheasant].lift > g_p + 5.0,
        "ground target must rise with caster"
    );
    assert_eq!(
        game.monsters[robin].lift, g_r,
        "hovering target must wait until caster reaches its height"
    );
    assert_eq!(
        game.monsters[robin].pose(165.0, &game.vfs, &game.db).action,
        100
    );

    // At 363 ms (mid-rise): pheasant's flat-body center offset aligns it with robin's hover height.
    game.update(363.0);
    let flat_mid = (-7.5 + 122.0) * 0.5;
    let vis_p = game.monsters[pheasant].lift - g_p;
    let vis_r = game.monsters[robin].lift - g_r + hover;
    assert!(
        (vis_p - (vis_r + flat_mid * rules::skill::knockup_arc((363.0 - 132.0) / 792.0))).abs()
            < 2.0,
        "mid-rise visual heights must match: ground={vis_p} hover={vis_r}"
    );
    assert_eq!(
        game.monsters[robin].pose(363.0, &game.vfs, &game.db).action,
        320
    );

    // At 540 ms (peak): targets rise to Monk 921's kicking feet (~300 px + flat body offset).
    game.update(540.0);
    let peak_p = game.monsters[pheasant].lift - g_p;
    let peak_r = game.monsters[robin].lift - g_r + hover;
    assert!(
        peak_p > 330.0,
        "flat DIE peak should align with kicking feet (~357 px), got {peak_p}"
    );
    assert!(
        peak_r > 280.0,
        "hovering peak should align with kicking feet (~300 px), got {peak_r}"
    );
    assert!(
        (peak_p - (peak_r + flat_mid * rules::skill::knockup_arc((540.0 - 132.0) / 792.0))).abs()
            < 2.0,
        "peak visual heights must match: ground={peak_p} hover={peak_r}"
    );

    // At 924 ms (frame 28 of action 921): both land back down with the caster.
    game.update(924.0);
    assert_eq!(game.monsters[pheasant].lift, g_p);
    assert_eq!(game.monsters[robin].lift, g_r);

    // Target hit effect scheduled once per bounce (4 kicks) per target.
    let kick = game
        .casts
        .iter()
        .find(|c| c.id == 10415)
        .expect("kick cast");
    assert_eq!(
        kick.struck
            .iter()
            .filter(|&&(t, _)| t == Some(Target::Monster(pheasant)))
            .count(),
        4
    );
    assert_eq!(
        kick.struck
            .iter()
            .filter(|&&(t, _)| t == Some(Target::Monster(robin)))
            .count(),
        4
    );
}

#[cfg(test)]
#[test]
fn trace_angle_aligns_minus_x_nose_with_flight_direction() {
    let cast = Cast::bolt(
        skill::EAGLE_EYE,
        0,
        Target::Monster(0),
        Vec2::ZERO,
        0.0,
        Vec2::X,
        0.0,
        100.0,
        10,
    );
    let tilt = Mat4::from_rotation_x((-30.0f32).to_radians());
    for delta in [
        Vec2::new(1.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(0.0, 1.0),
        Vec2::new(-1.0, 1.0),
        Vec2::new(-1.0, 0.0),
        Vec2::new(-1.0, -1.0),
        Vec2::new(0.0, -1.0),
        Vec2::new(1.0, -1.0),
    ] {
        let angle = cast.trace_angle(delta);
        let q = (tilt * Mat4::from_rotation_z(angle.to_radians())).transform_point3(Vec3::NEG_X);
        let projected = Vec2::new(q.x, q.z).normalize();
        let want = delta.normalize();
        assert!(
            projected.dot(want) > 0.999,
            "delta={delta:?} angle={angle} projected={projected:?} want={want:?}"
        );
    }
    assert_eq!(cast.trace_angle(Vec2::ZERO), cast.facing + 90.0);
}

#[cfg(test)]
fn wield(game: &mut Game, id: u32) {
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack { id, amount: 1 });
    game.ui.inv.worn[Gear::Left as usize] = None;
    game.model = Model::load(&game.vfs, &game.db, &rules::hero::look(&game.ui.inv, 3, 0)).unwrap();
}

#[test]
fn a_swing_lets_go_once_it_hits_and_flows_into_the_next() {
    let Some(mut game) = test_game() else { return };
    // A spear, whose long swings the clip alone would land after the blow.
    wield(&mut game, 560009);
    place(&mut game, &[IVec2::new(3, 0)]);
    let origin = game.hero.pos;
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    assert_eq!(game.hero.pos, origin, "it reaches from where it stands");

    // Left alone, it swings again as soon as it may.
    game.update(skill::BLOW_MS);
    assert!(game.monsters[0].hp < 10_000);
    assert!(!game.hero.busy());
    game.update(skill::SWING_MS - 10.0);
    assert!(game.strikes.is_empty());
    game.update(skill::SWING_MS);
    assert_eq!(game.strikes.len(), 1);

    // Told to walk mid-swing, it hits first and leaves at once.
    let hp = game.monsters[0].hp;
    game.target = None;
    let away = game.hero.cell - IVec2::new(4, 0);
    game.hero.walk_to(&game.world, away);
    game.update(skill::SWING_MS + skill::BLOW_MS - 10.0);
    assert!(game.hero.pos == origin && !game.hero.is_moving());
    game.update(skill::SWING_MS + skill::BLOW_MS);
    assert!(game.hero.is_moving() && game.monsters[0].hp < hp);
}

#[test]
fn a_swing_is_drawn_striking_as_its_blow_lands_at_any_speed() {
    let Some(mut game) = test_game() else { return };
    // Glaive, spear, sword and katana: the frames a man's swings come down on.
    for (weapon, strikes) in [
        (510009, [25.0, 17.0, 18.0]),
        (560009, [7.0, 13.0, 25.0]),
        (420009, [12.0, 10.0, 17.0]),
        (601009, [11.0, 15.0, 12.0]),
    ] {
        wield(&mut game, weapon);
        for (action, strike) in (401..).zip(strikes) {
            for gap in [skill::SWING_MS, skill::SWING_MS / 2.0] {
                let (hero, vfs, db) = (&mut game.hero, &game.vfs, &game.db);
                let hit = hero.swing(0.0, action, 0.0, gap, vfs, db, &mut game.model);
                assert_eq!(hit, skill::hit_ms(skill::BLOW_MS, gap));
                let frame = hero.pose(hit, &mut game.model, vfs, db).frame;
                assert!((frame - strike).abs() < 0.01, "{weapon} {action}: {frame}");
                let frames = game.model.frames(vfs, db, action) as f32;
                let end = hero.pose(gap, &mut game.model, vfs, db).frame;
                assert!(end >= frames - 0.01, "{weapon} {action} ends by the next");
            }
        }
    }
}

#[test]
fn each_class_is_held_by_a_swing_as_long_as_the_server_takes_to_land_it() {
    let Some(mut game) = test_game() else { return };
    for class in 0..gm::CLASS_COUNT {
        game.become_class(class, gm::Preset::Skilled);
        let hit = match (game.bow(), game.knife()) {
            (Some(_), _) => skill::DRAW_MS,
            (_, Some(_)) => skill::THROW_MS,
            _ => skill::BLOW_MS,
        };
        let (hero, vfs, db) = (&mut game.hero, &game.vfs, &game.db);
        let held = hero.swing(0.0, 401, 0.0, skill::SWING_MS, vfs, db, &mut game.model);
        assert_eq!(held, hit, "class {class}, stance {}", game.model.stance());
    }
    // A throwing knife alone and one in each hand.
    for left in [None, Some(613009)] {
        wield(&mut game, 613009);
        game.ui.inv.worn[Gear::Left as usize] = left.map(|id| Stack { id, amount: 1 });
        game.refresh_model();
        let (hero, vfs, db) = (&mut game.hero, &game.vfs, &game.db);
        let held = hero.swing(0.0, 401, 0.0, skill::SWING_MS, vfs, db, &mut game.model);
        assert_eq!(held, skill::THROW_MS, "stance {}", game.model.stance());
    }
}

#[test]
fn a_struck_hero_strikes_back_at_once() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[IVec2::X]);
    game.update(0.0);
    game.struck(1, 100, 10.0);
    assert!(game.attack_nearest(10.0));
    game.update(10.0);
    assert_eq!(game.strikes.len(), 1);
    // Nor does a blow break a swing.
    game.struck(1, 99, 50.0);
    let pose = game.hero.pose(60.0, &mut game.model, &game.vfs, &game.db);
    assert_eq!(pose.action, 401);
}

#[test]
fn a_spell_is_cast_in_stride_and_between_blows() {
    let Some(mut game) = test_game() else { return };
    game.become_class(0, gm::Preset::Skilled);
    let hercules = data::get().skills["hercules"].kind;
    place(&mut game, &[IVec2::X]);
    assert!(game.attack_nearest(0.0));
    game.update(0.0);
    assert!(game.aim_spell(hercules, game.hero.pos, 10.0));
    game.update(skill::BLOW_MS - 10.0);
    assert!(game.casts.is_empty(), "the blow lands first");
    game.update(skill::BLOW_MS);
    assert_eq!(game.casts.len(), 1);
    // It goes back to its foe, its blows no later for the spell.
    game.update(skill::SWING_MS);
    assert_eq!(game.strikes.len(), 1);

    // On its way somewhere, it casts and goes on.
    let now = 5000.0;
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
    for k in 1..200 {
        game.update(now + 100.0 + skill::CAST_MS + f64::from(k) * 20.0);
    }
    assert_eq!(game.hero.cell, to);
}

#[test]
fn blade_tempest_breaks_off_a_jump_and_dashes_from_the_air() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[]);
    game.become_class(5, gm::Preset::Skilled);
    let from = game.hero.cell;
    let to = from + IVec2::new(6, 0);
    assert!(game.world.can_jump(from, to));
    game.hero.jump_to(to);
    game.update(0.0);
    for t in 1..=20 {
        game.update(f64::from(t) * 20.0);
    }
    assert!(game.hero.airborne() && game.hero.lift() > 0.0);
    let (pos, lift) = (game.hero.pos, game.hero.lift());
    let over = game.hero.below(&game.world).unwrap();
    assert!(over != from && over != to);
    // Back the way it came.
    game.spell = Some((11110, Aim::Cell(over - IVec2::new(0, 6))));
    game.update(400.0);
    assert!(!game.hero.airborne());
    let end = game.hero.dash_dest().expect("it dashes at once");
    assert_eq!(
        end.x, over.x,
        "from the cell under it, not where it would land"
    );
    game.update(410.0);
    assert!(game.hero.pos.distance(pos) < 64.0, "it doesn't snap");
    assert!(game.hero.lift() > lift * 0.5, "it comes down as it goes");
    for t in 0..40 {
        game.update(420.0 + f64::from(t) * 20.0);
    }
    assert_eq!(game.hero.cell, end);
    assert_eq!(game.hero.lift(), game.world.stacked(end) as f32);
}

#[test]
fn blade_tempest_cancels_a_walk_in_progress() {
    let Some(mut game) = test_game() else { return };
    place(&mut game, &[]);
    game.become_class(5, gm::Preset::Skilled);
    let blade_tempest = data::get().skills["blade_tempest"].kind;
    let start = game.hero.cell;
    let walk_to = start + IVec2::new(10, 0);
    game.hero.walk_to(&game.world, walk_to);
    game.update(0.0);
    game.update(50.0);
    assert!(game.hero.is_moving());
    let aim = game.world.cell_to_world(game.hero.cell + IVec2::new(0, 6));
    assert!(game.aim_spell(blade_tempest, aim, 50.0));
    game.update(100.0);
    let end = game.hero.dash_dest().expect("it dashes");
    for t in 1..=40 {
        game.update(100.0 + f64::from(t) * 20.0);
    }
    assert_eq!(game.hero.cell, end);
    assert!(!game.hero.is_moving(), "hero must stop where the dash lands");
}

#[test]
fn consecutive_strikes_hold_until_the_last_one_lands() {
    let game = test_game();
    let Some(game) = game else { return };
    let root = |id: u32| {
        let m = &game.ui.magics[&id];
        skill::root_ms(id, m.sort, m.represent, m.ranks[0].numbers)
    };
    assert!(root(skill::TWOFOLD) > 2.0 * skill::TWOFOLD_BEAT_MS);
    assert!(root(skill::WHIRLWIND_KICK_ID) > 2.0 * skill::CAST_MS);
}
