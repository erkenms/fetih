//! Playing on a server: the connection, the other heroes, and the server's monsters.

use std::collections::{HashMap, HashSet};
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::net::TcpStream;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use std::sync::mpsc::TryRecvError;
#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Result, bail};
use glam::{IVec2, Vec2};
use net::{ArenaState, Down, Harm, SkillImpact, Step, Up};
use rules::geo;

#[cfg(target_arch = "wasm32")]
use crate::browser::{Inbox, TcpStream};
use crate::hero::{GHOST_MS, Hero, Profession};
use crate::monster::Monster;
use crate::role::{self, Model, RoleDb};
use crate::skill::{self, Skill};
use crate::ui::path::{Goal, Spot};
use crate::ui::{ItemAct, ShopAct, TradeAct};
use crate::world::{World, cells_between};
use crate::zoomnum::{self, ZoomNum};
use crate::{BURST_EVERY_MS, Firework, Game, GroundItem, Instant, Target};

/// A hero this far from where the server says it went is put there rather than walked.
const LOST: i32 = 20;
/// Two places this near are the same one, in cells.
pub(crate) const SAME: f32 = 0.05;
/// Another's dash that ends this near where the server says it does is put right on its way.
const DASH_OFF: f32 = 2.0;
/// The messengers' spells in `MagicEffect.ini`.
const BOLT_CAST: &str = "Intone-1";
const BOLT: &str = "Thunder-2";
/// A marked blow of any other striking the ground.
const GROUND_SOUND: &str = "sound/sunder.wav";
/// How far off a marked blow is heard, in cells.
const HEARD: f32 = 18.0;
const BOLT_SOUND: &str = "sound/thunder.wav";
/// The server's word of the hero's own wheel comes within this of it: the next is later.
const WHEEL_LAG_MS: f64 = 1500.0;
/// `CRole::CtrlAction` keeps a Fatal Strike's still this long.
const KO_IMAGE_MS: f64 = 5000.0;
const PING_MS: f64 = 2000.0;
/// A server silent for this long is gone: a dead network closes nothing.
const SILENT: Duration = Duration::from_secs(15);

#[cfg(not(target_arch = "wasm32"))]
type Inbox = Receiver<Down>;

/// Where the client speaks to the server; the connection closes with it.
struct Line(net::link::Writer<TcpStream>);

impl Drop for Line {
    fn drop(&mut self) {
        // The reader thread holds a clone of the socket.
        let _ = self.0.get_ref().shutdown(std::net::Shutdown::Both);
    }
}

pub struct Online {
    line: Line,
    inbox: Inbox,
    pub id: u32,
    /// What the server lets this account do: the developer panel is for game masters.
    pub role: net::Role,
    /// Whether others see that role.
    pub(crate) shows_role: bool,
    /// The map the server last said it speaks of; what it says of roles elsewhere is stale.
    entered: Option<net::MapId>,
    pub cells: HashMap<net::MapId, HashMap<net::Cell, bool>>,
    pub peers: Vec<Peer>,
    pub npcs: Vec<Npc>,
    /// For a game master: the map's NPCs (out of sight too), spawns, portals and spawn points.
    pub edit_npcs: Vec<(u32, net::NpcEdit, IVec2)>,
    pub spawns: Vec<(u32, net::SpawnArea)>,
    pub edit_portals: Vec<(u32, net::PortalEdit)>,
    pub revive: Option<(net::MapId, net::Cell)>,
    /// The server's monster ids, to where they are in `Game::monsters`.
    monsters: HashMap<u32, usize>,
    /// The guards after the hero, by the server's ids: it fights them back without Ctrl.
    pub chasers: HashSet<u32>,
    sent: Sent,
    /// When the unanswered ping went, or the last one did.
    pinged: Option<f64>,
    waiting: bool,
    /// When the server last said something.
    heard: Instant,
    /// The last round trip in ms.
    pub ping: Option<u32>,
}

/// What the server last heard of the hero.
#[derive(Default)]
struct Sent {
    speed_preview: bool,
    /// Where the server knows the hero to be, in cells.
    at: Vec2,
    gesture: u32,
}

/// Another hero.
pub struct Peer {
    pub title: u8,
    pub flower_mark: Option<net::FlowerMark>,
    pub id: u32,
    pub name: String,
    pub face: u16,
    pub flag: Option<String>,
    pub spouse: Option<String>,
    pub hero: Hero,
    pub model: Model,
    /// When the player last struck it.
    pub struck_at: f64,
    /// When it last struck the player.
    pub strikes_at: f64,
    /// Its triangles as last drawn, in world pixels, for the mouse.
    pub hull: role::Hull,
    pub bubble: Option<(String, f64)>,
    /// What it took, over its head.
    pub numbers: Vec<ZoomNum>,
}

/// `C3DTaskNpc::Draw`: 33 ms (`0x21`) per frame.
const NPC_FRAME_MS: f64 = 33.0;
/// It always turns about itself: standing still it could be a hole in the ground as well.
const LOVE_STONE: u32 = 160;
/// The butterflies and petals, which its map lays flat and beside it.
pub const LOVE_STONE_FLYING: &str = "flying";
/// It floats up and down in this time, and the whirl in the pool under it turns round once. What
/// flies goes round it twice, and it turns a third, all the same way.
const LOVE_STONE_BEAT_MS: f64 = 8000.0;
const LOVE_STONE_TURN_MS: f64 = 3.0 * LOVE_STONE_BEAT_MS;
const LOVE_STONE_FLOAT: f32 = 5.0;
/// How long what flies takes for its two rounds as made.
const LOVE_STONE_FLYING_MS: f64 = 101.0 * 41.0;
const LOVE_STONE_RISE: f32 = 9.0;
/// From its cell's middle to its platform's, in world pixels.
const LOVE_STONE_ASIDE: Vec2 = Vec2::new(6.0, 0.0);
const NPC_GREET_HOLD_MS: f64 = 1000.0;

/// An NPC standing on the map.
pub struct Npc {
    pub id: u32,
    pub name: String,
    /// Its key in `npcs.toml` when its name is that file's, said again in a new language.
    pub key: Option<String>,
    pub dir: u8,
    pub cell: IVec2,
    pub pos: Vec2,
    pub ground: f32,
    pub model: Model,
    pub hull: role::Hull,
    pub height: f32,
    scale: f32,
    /// The effect at its feet.
    pub effect: Option<String>,
    action: u32,
    action_start: f64,
    fix_dir: bool,
    /// When it last cast Path of Shadow.
    pub shadow_at: Option<f64>,
    /// What it is once that takes hold.
    turning: Option<Box<Npc>>,
    greet_facing: Option<f32>,
    greet_hold_until: f64,
    /// Whether it was spoken to an odd number of times, each of which turns the LoveStone half.
    turned: bool,
    rng: u64,
    /// The world editor put it there; the hero is too far off for the server to show it.
    pub editor: bool,
    /// Market booth number if this NPC is a booth flag.
    pub booth: Option<u32>,
    /// Current booth owner ID and hawk message when occupied.
    pub booth_sign: Option<(u32, String)>,
    /// When the booth's hawk chat bubble was last shown.
    pub hawk_at: f64,
    /// Floor carpet (`look = 40`) drawn east of the flag while occupied.
    pub carpet: Option<(Model, Vec2, role::Hull)>,
}

/// How tall an NPC stands, which takes its whole mesh to know.
fn cached_npc_height(look: u32, scale: f32, dir: u8, compute: impl FnOnce() -> f32) -> f32 {
    static CACHE: OnceLock<Mutex<HashMap<(u32, u32, u8), f32>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (look, scale.to_bits(), dir);
    if let Some(&h) = cache.lock().unwrap().get(&key) {
        return h;
    }
    let h = compute();
    cache.lock().unwrap().insert(key, h);
    h
}

impl Npc {
    /// Its name in the language set now, when it's `npcs.toml`'s.
    pub fn relang(&mut self) {
        if let Some(n) = self.key.as_deref().and_then(|k| data::get().npc(k)) {
            self.name = n.name.clone();
        }
        if let Some(next) = &mut self.turning {
            next.relang();
        }
    }

    pub fn load(
        db: &RoleDb,
        world: &crate::World,
        id: u32,
        name: String,
        look: u32,
        dir: u8,
        cell: IVec2,
    ) -> Option<Self> {
        let mut pos = world.cell_to_world(cell);
        let ground = world.stacked(cell) as f32;
        let Ok(mut model) = Model::npc(&db.vfs, db, look) else {
            crate::fault::tell("art_missing", format!("NPC {name}, look {look}"));
            return None;
        };
        model.frames(&db.vfs, db, 100);
        let (mut scale, effect) = db.npc_dress(look);
        // npc.ini gives the mascot 60% to the Wrangler’s 150%. Keep that ratio.
        if look == 1217 {
            scale *= 60.0 / 150.0;
        }
        // At full size the far row's hooves span the rail and back wall.
        if world.id.key() == "stable" && matches!((cell.y, dir), (22, 7) | (34, 3)) {
            scale *= 0.80;
            if cell.y == 22 {
                pos += rules::geo::screen(Vec2::new(0.0, -0.15));
            }
        }
        let height = cached_npc_height(look, scale, dir, || {
            let pose = role::Pose {
                scale: role::ROLE_SCALE * scale,
                ..role::Pose::still(pos, ground, f32::from(dir) * 45.0, (100, 0.0))
            };
            let plain = crate::gfx::Graphics {
                smoothing: 0,
                ..Default::default()
            };
            let mut mesh = crate::gfx::RoleMesh::default();
            model.build(&pose, &plain, &mut mesh);
            (mesh.vertices.iter()).fold(80.0f32, |h, v| h.max(pos.y - ground - v.pos[1]))
        });
        Some(Npc {
            id,
            name,
            key: None,
            dir,
            cell,
            pos,
            ground,
            model,
            hull: role::Hull::default(),
            height,
            scale,
            effect: effect.map(str::to_owned),
            action: role::NPC_STANDBY,
            action_start: -1.0,
            // The LoveStone has no face to turn.
            fix_dir: db.npc_fix_dir(look) || look == LOVE_STONE,
            shadow_at: None,
            turning: None,
            greet_facing: None,
            greet_hold_until: 0.0,
            turned: false,
            rng: u64::from(id) ^ 0x9e37_79b9_7f4a_7c15,
            editor: false,
            booth: None,
            booth_sign: None,
            hawk_at: f64::NEG_INFINITY,
            carpet: None,
        })
    }

    pub fn put(&mut self, world: &crate::World, cell: IVec2) {
        self.cell = cell;
        self.pos = world.cell_to_world(cell);
        self.ground = world.stacked(cell) as f32;
    }

    pub fn covers(&self, p: Vec2) -> bool {
        self.reach(p) == Some(true)
    }

    /// The mouse on its figure's box, its booth carpet's or the number board
    /// `CPlayer::ShowBoothNumber` hangs over a booth, and whether on the figure or carpet itself.
    pub fn reach(&self, p: Vec2) -> Option<bool> {
        let carpet = self.carpet.as_ref().and_then(|(_, _, h)| h.reach(p));
        let (board, size) = self.board();
        let on_board = self.booth.is_some() && p.cmpge(board).all() && p.cmplt(board + size).all();
        match (self.hull.reach(p), carpet) {
            (Some(a), Some(b)) => Some(a || b),
            (None, None) => on_board.then_some(false),
            (a, b) => a.or(b),
        }
    }

    /// Where a booth's number board hangs, and its size.
    pub fn board(&self) -> (Vec2, Vec2) {
        let at = self.pos + Vec2::new(-25.0, -100.0 - self.ground);
        (at, Vec2::splat(64.0))
    }

    /// What plays round it, and how fast.
    pub fn effect(&self) -> Option<(&str, f64)> {
        if self.model.look() == LOVE_STONE {
            return Some((LOVE_STONE_FLYING, LOVE_STONE_FLYING_MS / LOVE_STONE_BEAT_MS));
        }
        Some((self.effect.as_deref()?, 1.0))
    }

    pub fn greet(&mut self, now: f64, toward: Vec2) {
        if self.turning.is_none()
            && self.action != role::NPC_BLAZE
            && self.model.has_clip(role::NPC_BLAZE)
        {
            self.action = role::NPC_BLAZE;
            self.action_start = now;
            let delta = toward - self.pos;
            self.greet_facing =
                (!self.fix_dir && delta.length_squared() > 1e-4).then(|| role::facing(delta));
        }
    }

    fn next_rand(&mut self) -> u64 {
        self.rng = self
            .rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng >> 33
    }

    pub fn pose(&mut self, now: f64, db: &RoleDb) -> role::Pose {
        if let Some(at) = self.shadow_at
            && now - at >= skill::SHADOW_CHANGE_MS
            && let Some(next) = self.turning.take()
        {
            *self = *next;
        }
        if self.action_start < 0.0 {
            self.action_start = now;
        }
        let frames = self.model.frames(&db.vfs, db, self.action).max(1);
        let elapsed = (now - self.action_start).max(0.0);
        let frame_ms = if self.action == role::NPC_STANDBY {
            f64::from(role::stand_frame_ms(frames, NPC_FRAME_MS as f32))
        } else {
            NPC_FRAME_MS
        };
        let frame = if elapsed >= f64::from(frames) * frame_ms {
            self.action_start = now;
            if self.action == role::NPC_STANDBY {
                // `C3DTaskNpc::Draw`: 1-in-30 chance to play `RestMotion` after `StandByMotion`.
                if self.next_rand() % 30 == 15 && self.model.has_clip(role::NPC_REST) {
                    self.action = role::NPC_REST;
                }
            } else {
                if self.action == role::NPC_BLAZE {
                    self.turned ^= true;
                    self.greet_hold_until = now + NPC_GREET_HOLD_MS;
                }
                self.action = role::NPC_STANDBY;
            }
            0.0
        } else {
            (elapsed / frame_ms) as f32
        };
        if self.action != role::NPC_BLAZE && now >= self.greet_hold_until {
            self.greet_facing = None;
        }
        let (mut pos, mut rise) = (self.pos, 0.0);
        let facing_deg = if self.model.look() == LOVE_STONE {
            pos += LOVE_STONE_ASIDE;
            let mut turned = now / LOVE_STONE_TURN_MS % 1.0 + if self.turned { 0.5 } else { 0.0 };
            // Spoken to, it rises a little and turns half round.
            if self.action == role::NPC_BLAZE {
                let left = 1.0 - f64::from(frame) / f64::from(frames);
                let done = 1.0 - left * left;
                turned += 0.5 * done * done * (3.0 - 2.0 * done);
                rise = LOVE_STONE_RISE * (done * std::f64::consts::PI).sin() as f32;
            }
            let beat = now / LOVE_STONE_BEAT_MS % 1.0 * std::f64::consts::TAU;
            rise += LOVE_STONE_FLOAT * beat.sin() as f32;
            (-turned * 360.0 % 360.0) as f32
        } else {
            (self.greet_facing).unwrap_or(f32::from(self.dir) * 45.0)
        };
        role::Pose {
            lift: self.ground + rise,
            scale: role::ROLE_SCALE * self.scale,
            water: (now / 1000.0 % 3600.0) as f32,
            ..role::Pose::still(pos, self.ground, facing_deg, (self.action, frame))
        }
    }
}

/// A look whose model loads, the naked hero's if `look`'s won't.
pub(crate) fn model(db: &RoleDb, look: net::Look) -> Option<Model> {
    let naked = rules::hero::look(&rules::gear::Inventory::default(), look.body, 0);
    Model::load(&db.vfs, db, &look)
        .or_else(|_| Model::load(&db.vfs, db, &naked))
        .ok()
}

/// A hero the server welcomed: the connection, the hero as kept, and the server's clock.
pub type Entered = (Online, net::Hero, u64);

/// A logged-in connection that has yet to choose or make a hero.
pub struct Lobby {
    line: Line,
    inbox: Inbox,
    pub heroes: Vec<Option<net::Brief>>,
    pub slots: u32,
    /// The server said anew how the heroes are.
    renewed: bool,
}

impl Lobby {
    pub fn platform(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.heroes
            .iter()
            .position(|h| h.as_ref().is_some_and(|h| h.name.to_lowercase() == name))
    }

    /// Plays the account's hero `name`, or gives back why the server would not.
    pub fn enter(
        self,
        name: &str,
        replace: bool,
    ) -> Result<std::result::Result<Entered, (Self, String)>> {
        self.choose(Up::Enter {
            name: name.into(),
            replace,
        })
    }

    /// Makes the hero on `platform` and plays it, or gives back why the server would not.
    pub fn create(
        self,
        name: &str,
        profession: u8,
        body: u32,
        platform: u8,
    ) -> Result<std::result::Result<Entered, (Self, String)>> {
        self.choose(Up::Create {
            name: name.into(),
            profession,
            body,
            platform,
        })
    }

    /// The heroes on platforms `a` and `b` trade places.
    pub fn swap(&mut self, a: usize, b: usize) -> Result<()> {
        self.heroes.swap(a, b);
        Ok(net::send(
            &mut self.line.0,
            &Up::SwapPlatforms(a as u8, b as u8),
        )?)
    }

    /// The hero is to be deleted, or stays after all.
    pub fn leave(&mut self, name: &str, leaves: bool) -> Result<()> {
        let name = name.into();
        Ok(net::send(&mut self.line.0, &Up::Leave { name, leaves })?)
    }

    /// The heroes, if the server said anew how they are; an error once it's gone.
    pub fn news(&mut self) -> Result<Option<Vec<Option<net::Brief>>>> {
        loop {
            match self.inbox.try_recv() {
                Ok(Down::Roster { heroes, .. }) => (self.heroes, self.renewed) = (heroes, true),
                Ok(other) => bail!("server said {other:?} before a hero was chosen"),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => bail!("closed"),
            }
        }
        Ok(std::mem::take(&mut self.renewed).then(|| self.heroes.clone()))
    }

    fn choose(mut self, msg: Up) -> Result<std::result::Result<Entered, (Self, String)>> {
        net::send(&mut self.line.0, &msg)?;
        loop {
            match self.inbox.recv()? {
                Down::Welcome { id, hero, now_ms } => {
                    let online = Online::welcomed(self.line, self.inbox, id, &hero);
                    return Ok(Ok((online, *hero, now_ms)));
                }
                Down::Refused(why) => return Ok(Err((self, why))),
                Down::Roster { heroes, .. } => (self.heroes, self.renewed) = (heroes, true),
                other => bail!("server said {other:?} to {msg:?}"),
            }
        }
    }
}

/// The website's answer to a password: a ticket for the game server, and with `remember` a
/// login that stands in for the password for 90 days.
pub fn ticket(
    web: &str,
    email: &str,
    password: &str,
    remember: bool,
    save: bool,
) -> Result<(String, Option<String>)> {
    let remember = if remember { "on" } else { "" };
    let reply = post(
        web,
        "ticket",
        &[
            ("email", email),
            ("password", password),
            ("remember", remember),
            ("save", if save { "on" } else { "off" }),
        ],
    )?;
    let (ticket, session) = match reply.split_once('\n') {
        Some((ticket, session)) => (ticket, Some(session.to_string())),
        None => (reply.as_str(), None),
    };
    Ok((ticket.to_string(), session))
}

/// A ticket for the game server by a remembered login.
pub fn ticket_by(web: &str, session: &str) -> Result<String> {
    post(web, "ticket", &[("session", session)])
}

/// Whether the browser that the game is in keeps this login once it closes.
#[cfg(target_arch = "wasm32")]
pub fn save(web: &str, session: &str, save: bool) -> Result<()> {
    let save = if save { "on" } else { "off" };
    post(web, "ticket", &[("session", session), ("save", save)]).map(drop)
}

/// A login made on the website: a ticket, the login to keep and the account's e-mail.
pub type Signed = (String, String, String);

/// Opens the website for a login, and waits on this machine for what comes of it, while
/// `wanted` is.
#[cfg(not(target_arch = "wasm32"))]
pub fn by_browser(web: &str, wanted: &std::sync::Weak<()>) -> Result<Signed> {
    use anyhow::Context;
    use std::io::{BufRead, BufReader, Read, Write};
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let secret = net::link::new_secret().map_err(|_| anyhow::anyhow!("no secret"))?;
    crate::browse(&format!(
        "{web}/game-login?port={}&game={}&lang={}",
        listener.local_addr()?.port(),
        net::link::shown(&secret),
        data::lang().code()
    ));
    while wanted.strong_count() > 0 {
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut line = String::new();
        let _ = BufReader::new((&stream).take(1024)).read_line(&mut line);
        // The browser stays on the website's page.
        let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
        let Some((code, _)) = (line.strip_prefix("GET /?code=")).and_then(|l| l.split_once(' '))
        else {
            continue;
        };
        match post(web, "ticket", &[("code", code), ("secret", &secret)]) {
            Ok(reply) => {
                let mut lines = reply.lines().map(str::to_string);
                let mut line = || lines.next().context("a short answer");
                return Ok((line()?, line()?, line()?));
            }
            // Not a code for this game.
            Err(e) if e.to_string() == "session_ended" => {}
            Err(e) => return Err(e),
        }
    }
    bail!("not wanted any more")
}

/// Ends a remembered login.
pub fn forget(web: &str, session: &str) -> Result<()> {
    post(web, "forget", &[("session", session)]).map(drop)
}

/// The website alone sees the password; what went wrong comes back as a key of `text.toml`.
#[cfg(target_arch = "wasm32")]
fn post(web: &str, path: &str, form: &[(&str, &str)]) -> Result<String> {
    match crate::browser::post_form(&format!("{web}/{path}"), form) {
        Ok(reply) => Ok(reply),
        Err(why) => bail!("{}", why.unwrap_or_else(|| "cant_connect".into())),
    }
}

/// A website under development, the only one that may be asked without TLS.
#[cfg(not(target_arch = "wasm32"))]
pub fn on_this_machine(web: &str) -> bool {
    let host = web.strip_prefix("http://").unwrap_or_default();
    let host = host.split('/').next().unwrap();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "127.0.0.1" | "localhost")
}

#[cfg(not(target_arch = "wasm32"))]
pub fn post(web: &str, path: &str, form: &[(&str, &str)]) -> Result<String> {
    let agent = ureq::AgentBuilder::new().https_only(!on_this_machine(web));
    match agent.build().post(&format!("{web}/{path}")).send_form(form) {
        Ok(reply) => Ok(reply.into_string()?),
        // While it is published, Cloudflare answers for it.
        Err(ureq::Error::Status(..502, reply)) => bail!("{}", reply.into_string()?),
        Err(e) => {
            eprintln!("reaching {web}: {e}");
            bail!("cant_connect")
        }
    }
}

/// What the server says, read on a thread.
#[cfg(not(target_arch = "wasm32"))]
fn heard(mut reader: net::link::Reader<TcpStream>) -> Inbox {
    let (tx, inbox) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(msg) = net::recv(&mut reader) {
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    inbox
}

/// What figures do most, after they stand.
#[cfg(not(target_arch = "wasm32"))]
pub const MOVES: [u32; 16] = [
    110, 111, 120, 121, 130, 300, 320, 330, 331, 401, 402, 403, 404, 405, 406, 230,
];

#[cfg(not(target_arch = "wasm32"))]
fn shows_figure(msg: &Down) -> bool {
    matches!(
        msg,
        Down::Appear { .. }
            | Down::Looked { .. }
            | Down::NpcAppear { .. }
            | Down::NpcShadow { .. }
            | Down::MonsterAppear { .. }
    )
}

/// All the roles that `msg` is about, said to the hero `me`, if it is about no more than they.
#[cfg(not(target_arch = "wasm32"))]
fn about(msg: &Down, me: u32) -> Option<[u32; 2]> {
    let of = |target| match target {
        net::Target::Hero(id) | net::Target::Monster(id) => id,
    };
    Some(match *msg {
        Down::Appear { id, .. }
        | Down::Looked { id, .. }
        | Down::NpcAppear { id, .. }
        | Down::NpcShadow { id, .. }
        | Down::MonsterAppear { id, .. }
        | Down::Moved { id, .. }
        | Down::JumpCut { id, .. }
        | Down::Effects { id, .. }
        | Down::Gestured { id, .. }
        | Down::MonsterWalk { id, .. }
        | Down::MonsterRush { id, .. }
        | Down::MonsterTurn { id, .. }
        | Down::MonsterLook { id, .. }
        | Down::MonsterRest(id)
        | Down::MonsterHealed { id, .. } => [id; 2],
        Down::MonsterAttack { id, target, .. } => [id, of(target)],
        Down::MonsterHurt { id, by, .. }
        | Down::MonsterImpact { id, by, .. }
        | Down::SkillImpact { id, by, .. } => [id, by],
        Down::Struck { id, by, .. } => [id, of(by)],
        Down::Vitals { .. } => [me; 2],
        _ => return None,
    })
}

/// What the thread that hands on the server's messages hears.
#[cfg(not(target_arch = "wasm32"))]
enum Heard {
    Said(Down),
    /// The figure with this number is read.
    Read(usize),
    Over,
}

/// Hands on what is said: a figure once it is read and those before it are shown, and after it all
/// that may have to do with it. What is about others only, like the blows of a fight that it
/// comes to, doesn't wait for it.
#[cfg(not(target_arch = "wasm32"))]
fn hand_on(
    heard: &Receiver<Heard>,
    me: u32,
    read: &mpsc::Sender<(usize, Down)>,
    tx: &mpsc::Sender<Down>,
) -> Option<()> {
    // With the number of the figure that each waits for.
    let mut held: Vec<(Down, Option<usize>)> = Vec::new();
    let (mut figures, mut over) = (0, false);
    while !over || !held.is_empty() {
        match heard.recv().ok()? {
            // It measures the way to the server, not the disk.
            Heard::Said(Down::Pong) => tx.send(Down::Pong).ok()?,
            Heard::Said(msg) if shows_figure(&msg) => {
                read.send((figures, msg.clone())).ok()?;
                held.push((msg, Some(figures)));
                figures += 1;
            }
            Heard::Said(msg) => held.push((msg, None)),
            Heard::Read(figure) => {
                let waits = held.iter_mut().find(|(_, waits)| *waits == Some(figure));
                waits.into_iter().for_each(|(_, waits)| *waits = None);
            }
            Heard::Over => over = true,
        }
        // Whom those still held are about, and if that is known of all.
        let (mut roles, mut known, mut figure) = (HashSet::new(), true, false);
        for (msg, waits) in std::mem::take(&mut held) {
            let about = about(&msg, me);
            let apart = known
                && about.map_or(roles.is_empty(), |ids| {
                    ids.iter().all(|id| !roles.contains(id))
                });
            let shows = shows_figure(&msg);
            if waits.is_none() && apart && !(shows && figure) {
                tx.send(msg).ok()?;
                continue;
            }
            known &= about.is_some();
            roles.extend(about.into_iter().flatten());
            figure |= shows;
            held.push((msg, waits));
        }
    }
    Some(())
}

/// Reads what the figure in `msg` is drawn with as it stands, walks and runs, if there is a new one.
#[cfg(not(target_arch = "wasm32"))]
fn read_figure(db: &RoleDb, msg: &Down) -> Option<Model> {
    let mut figure = match msg {
        Down::Appear { look, .. } | Down::Looked { look, .. } => model(db, *look),
        Down::NpcAppear { look, .. } | Down::NpcShadow { look, .. } => {
            Model::npc(&db.vfs, db, *look).ok()
        }
        Down::MonsterAppear { kind, .. } => {
            let kind = data::get().monsters.get(kind)?;
            crate::monster::model(&db.vfs, db, kind).ok()
        }
        _ => None,
    }?;
    for action in [role::NPC_STANDBY, 110, 120] {
        figure.clip(&db.vfs, db, action);
    }
    Some(figure)
}

impl Online {
    /// From now on, hands on what the server says by [`hand_on`], so that no frame waits for the
    /// disk. The figures' `MOVES` are read after that, and before, what the
    /// hero does (`moves`) and the effects it `shows`.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn read_ahead(
        &mut self,
        db: &Arc<RoleDb>,
        effects: crate::effect::Reader,
        mut hero: Model,
        moves: Vec<u32>,
        shows: Vec<String>,
    ) {
        /// Figures read at once: a crowd comes sooner, and the frames still have the other cores.
        const READERS: usize = 2;
        let (tx, ready) = mpsc::channel();
        let said = std::mem::replace(&mut self.inbox, ready);
        let (hear, heard) = mpsc::channel();
        let (read, jobs) = mpsc::channel();
        let (later, figures) = mpsc::channel::<Model>();
        let me = self.id;
        std::thread::spawn(move || hand_on(&heard, me, &read, &tx));
        let tell = hear.clone();
        std::thread::spawn(move || {
            for msg in said {
                if tell.send(Heard::Said(msg)).is_err() {
                    return;
                }
            }
            let _ = tell.send(Heard::Over);
        });
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..READERS {
            let (jobs, db, later) = (Arc::clone(&jobs), Arc::clone(db), later.clone());
            let (effects, hear) = (effects.clone(), hear.clone());
            let next = move || jobs.lock().unwrap().recv();
            std::thread::spawn(move || {
                while let Ok((number, msg)) = next() {
                    let figure = read_figure(&db, &msg);
                    if let Some(figure) = &figure {
                        effects.read_worn(&figure.look_key(), &[role::NPC_STANDBY, 110, 120, 130]);
                    }
                    let _ = hear.send(Heard::Read(number));
                    if let Some(figure) = figure {
                        let _ = later.send(figure);
                    }
                }
            });
        }
        let db = Arc::clone(db);
        std::thread::spawn(move || {
            let read = |figure: &mut Model, moves: &[u32]| {
                for &action in moves {
                    figure.clip(&db.vfs, &db, action);
                }
            };
            read(&mut hero, &moves);
            shows.iter().for_each(|name| effects.read(name));
            let mut known = HashSet::new();
            for mut figure in figures {
                let look = figure.look_key();
                if known.insert((look.body, look.stance, look.left, look.right, look.mount)) {
                    read(&mut figure, &MOVES);
                }
            }
        });
    }

    /// Logs in with a ticket from [`ticket`].
    pub fn login(addr: &str, ticket: &str) -> Result<Lobby> {
        // A browser's has a whole address.
        let addr = if addr.contains(':') {
            addr.to_string()
        } else {
            format!("{addr}:{}", net::PORT)
        };
        let raw = TcpStream::connect(&addr).map_err(|e| {
            crate::fault::tell("cant_connect", format!("{addr}: {e}"));
            anyhow::anyhow!("cant_connect")
        })?;
        raw.set_nodelay(true)?;
        raw.set_read_timeout(Some(SILENT))?;
        let (mut reader, mut stream) =
            match net::link::connect(raw.try_clone()?, raw.try_clone()?, ticket) {
                Ok(pair) => pair,
                Err(net::link::ConnectError::Refused) => bail!("ticket_expired"),
                Err(e) => {
                    crate::fault::tell("cant_connect", format!("handshake with {addr}: {e}"));
                    bail!("cant_connect");
                }
            };
        net::send(
            &mut stream,
            &Up::Login {
                ticket: ticket.into(),
                build: net::build(),
            },
        )?;
        let reply = net::recv(&mut reader)?;
        raw.set_read_timeout(None)?;
        Ok(match reply {
            Down::Roster { heroes, slots } => Lobby {
                line: Line(stream),
                #[cfg(target_arch = "wasm32")]
                inbox: Inbox::new(reader),
                #[cfg(not(target_arch = "wasm32"))]
                inbox: heard(reader),
                heroes,
                slots,
                renewed: false,
            },
            Down::Refused(why) => bail!("{why}"),
            other => bail!("{addr} said {other:?} before the roster"),
        })
    }

    fn welcomed(line: Line, inbox: Inbox, id: u32, hero: &net::Hero) -> Self {
        #[cfg(target_arch = "wasm32")]
        line.0.get_ref().keep();
        let sent = Sent {
            at: IVec2::from_array(hero.cell).as_vec2(),
            ..Sent::default()
        };
        Self {
            line,
            inbox,
            id,
            role: hero.role,
            shows_role: hero.shows_role,
            entered: None,
            cells: HashMap::new(),
            peers: Vec::new(),
            npcs: Vec::new(),
            edit_npcs: Vec::new(),
            spawns: Vec::new(),
            edit_portals: Vec::new(),
            revive: None,
            monsters: HashMap::new(),
            chasers: HashSet::new(),
            sent,
            pinged: None,
            waiting: false,
            heard: Instant::now(),
            ping: None,
        }
    }

    fn send(&mut self, msg: Up) {
        // A broken connection shows as the reader's end.
        let _ = net::send(&mut self.line.0, &msg).and_then(|()| self.line.0.flush());
    }

    /// A skill put the hero on `at`, as the server knows.
    pub(crate) fn stands(&mut self, at: Vec2) {
        self.sent.at = at;
    }

    fn sync_move(&mut self, h: &mut Hero, world: &World) {
        if self.role.commands() {
            let preview = h.movement != Default::default();
            if self.sent.speed_preview != preview {
                self.send(Up::Command(net::Command::SpeedPreview(preview)));
                self.sent.speed_preview = preview;
            }
        }
        // The server dashes the hero itself, over cells a walk can't enter.
        if let Some(to) = h.dash_dest() {
            self.sent.at = to;
            return;
        }
        let jump = h.jump_dest();
        if jump == Some(self.sent.at) {
            return;
        }
        let at = world.cell_at(h.pos);
        let left = geo::cell(self.sent.at);
        let rests = jump.is_some() || h.rests();
        let gone = h.cell != left || rests && at.distance(self.sent.at) > SAME;
        // The server turns back a step onto a cell no one stands on; wait for the next.
        if gone && world.enterable(h.aloft, geo::cell(at)) {
            let step = if h.charging() {
                h.spend_vigor((h.cell - left).abs().max_element() as u32);
                Step::Charge
            } else if !h.dead() && h.run {
                Step::Run
            } else {
                Step::Walk
            };
            self.step(at, step);
        }
        if let Some(to) = jump {
            self.step(to, Step::Jump);
        }
    }

    fn step(&mut self, to: Vec2, step: Step) {
        self.sent.at = to;
        let at = to.to_array();
        self.send(Up::Move { at, step });
    }

    pub fn peer_mut(&mut self, id: u32) -> Option<&mut Peer> {
        self.peers.iter_mut().find(|p| p.id == id)
    }

    /// Where the server's monster `id` is in `Game::monsters`.
    pub(crate) fn monster(&self, id: u32) -> Option<usize> {
        self.monsters.get(&id).copied()
    }

    /// Forgets the map's NPCs, spawns and portals as a game master sees them.
    fn forget_edits(&mut self) {
        self.edit_npcs.clear();
        self.spawns.clear();
        self.edit_portals.clear();
        self.revive = None;
    }

    /// The hero of `id` as effects name it: none for the player's own.
    fn role(&self, id: u32) -> Option<Target> {
        (id != self.id).then_some(Target::Peer(id))
    }

    pub(crate) fn actor_mut<'a>(
        &'a mut self,
        id: u32,
        hero: &'a mut Hero,
        model: &'a mut Model,
    ) -> Option<(&'a mut Hero, &'a mut Model)> {
        if id == self.id {
            Some((hero, model))
        } else {
            self.peer_mut(id).map(|p| (&mut p.hero, &mut p.model))
        }
    }

    pub(crate) fn actor_pos(&self, id: u32, hero_pos: Vec2) -> Option<Vec2> {
        if id == self.id {
            Some(hero_pos)
        } else {
            self.peers.iter().find(|p| p.id == id).map(|p| p.hero.pos)
        }
    }
}

pub(crate) fn nearest_at<T>(
    items: &[T],
    p: Vec2,
    covers: impl Fn(&T) -> bool,
    pos: impl Fn(&T) -> Vec2,
) -> Option<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, x)| covers(x))
        .map(|(i, x)| (i, pos(x).distance_squared(p)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

impl Game {
    /// Forgets the roles of the map left; what the server says of the next one follows.
    pub(crate) fn left_map(&mut self) {
        let o = &mut self.online;
        o.entered = None;
        o.peers.clear();
        o.npcs.clear();
        o.forget_edits();
        o.monsters.clear();
        o.chasers.clear();
        self.ui.close_npc_dialog();
        self.ui.close_shop();
        self.ui.close_face();
        self.ui.booth_ask = None;
        o.sent.at = self.world.cell_at(self.hero.pos);
    }

    pub(crate) fn send(&mut self, msg: Up) {
        self.online.send(msg);
    }

    pub(crate) fn send_synced(&mut self, msg: Up) {
        self.send_item_acts();
        self.online.sync_move(&mut self.hero, &self.world);
        self.online.send(msg);
    }

    /// Tells the server the hero went through a portal.
    pub(crate) fn send_portal(&mut self) {
        let (map, cell) = (self.world.id, self.hero.cell);
        self.online.stands(cell.as_vec2());
        self.send(Up::Portal {
            map,
            cell: cell.to_array(),
        });
    }

    /// Asks the server to put the hero where the developer panel did.
    pub(crate) fn send_teleport(&mut self) {
        let (map, cell) = (self.world.id, self.hero.cell);
        self.online.stands(cell.as_vec2());
        self.send_command(net::Command::Teleport {
            map,
            cell: cell.to_array(),
        });
    }

    pub(crate) fn moderate(&mut self, act: net::Moderation) {
        self.send(Up::Moderate(act));
    }

    /// A game master's order.
    pub(crate) fn send_command(&mut self, command: net::Command) {
        self.send(Up::Command(command));
    }

    /// Asks the server to make the hero this, as a game master may.
    pub(crate) fn send_become(&mut self, profession: u8, level: u32, exp: u64, hp: u32, mp: u32) {
        self.send_command(net::Command::Become {
            profession,
            level,
            exp,
            hp,
            mp,
        });
    }

    /// The hero as it is, for a script to change one thing of it.
    pub(crate) fn become_as_is(&mut self) -> (u8, u32, u64, u32, u32) {
        let h = &self.hero;
        (h.profession.0, h.level, h.exp, h.hp, h.mp)
    }

    pub(crate) fn fatal_attack(&mut self, id: u32, at: Vec2, facing: f32, now: f64) {
        if id == self.online.id {
            self.online.stands(at);
        }
        let Some((hero, model)) = self.online.actor_mut(id, &mut self.hero, &mut self.model) else {
            return;
        };
        hero.blink(&self.world, at, now);
        hero.fatal_attack(now, facing);
        // `CRole::CtrlAction` leaves a still of a random frame of 915–917 where the hero lands,
        // three at most (`CPlayer::AddImage`).
        let seed = (now.to_bits() >> 12).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let action = 915 + (seed % 3) as u32;
        if model.clip(&self.vfs, &self.db, action).is_some() {
            let frames = model.frames(&self.vfs, &self.db, action);
            let mut pose = hero.pose(now, model, &self.db);
            (pose.action, pose.frame) = (action, ((seed >> 8) % u64::from(frames.max(1))) as f32);
            let images = self.combo_images.iter().enumerate();
            let mut stills = images
                .filter(|(_, c)| c.0 == id && matches!(c.4, crate::Still::FatalStrike))
                .map(|(i, _)| i);
            if let (Some(oldest), Some(_)) = (stills.next(), stills.nth(1)) {
                self.combo_images.remove(oldest);
            }
            let still = crate::Still::FatalStrike;
            self.combo_images.push((id, pose, now, KO_IMAGE_MS, still));
        }
    }

    /// What the hero did with its things, in order.
    fn send_item_acts(&mut self) {
        for sound in self.ui.sounds.drain(..) {
            self.sound.play(&self.vfs, sound);
        }
        for act in self.ui.item_acts.drain(..) {
            self.online.send(match act {
                ItemAct::Swap { from, to } => Up::Swap { from, to },
                ItemAct::PlaceGear { spot, pos } => Up::PlaceGear { spot, pos },
                ItemAct::Use(spot) => Up::Use(spot),
                ItemAct::WearAlt(on) => Up::WearAlt(on),
                ItemAct::Tidy => Up::Tidy,
            });
        }
    }

    /// The hero swings at `target`: what comes of it the server says.
    pub(crate) fn send_swing(&mut self, target: crate::Target, action: u32) {
        if let Some(target) = self.net_target(target) {
            let guards = self.meant_guards;
            let from = self.world.cell_at(self.hero.pos).to_array();
            self.send_synced(Up::Swing {
                target,
                action,
                from,
                guards,
            });
        }
    }

    /// The hero breaks off its jump over `at`.
    pub(crate) fn send_cut_jump(&mut self, at: Vec2) {
        self.send_synced(Up::CutJump(at.to_array()));
        self.online.stands(at);
    }

    /// The hero casts `skill` at `aim`: what comes of it the server says.
    pub(crate) fn send_cast(&mut self, skill: u32, aim: net::Aim) {
        self.send_cast_from(skill, aim, self.world.cell_at(self.hero.pos));
    }

    /// The same, `from` where it comes down out of a jump.
    pub(crate) fn send_cast_from(&mut self, skill: u32, aim: net::Aim, from: Vec2) {
        let guards = self.spell_guards;
        let from = from.to_array();
        self.send_synced(Up::Cast {
            skill,
            aim,
            from,
            guards,
        });
    }

    pub(crate) fn net_target(&self, target: crate::Target) -> Option<net::Target> {
        match target {
            Target::Monster(i) => self.monsters.get(i).map(|m| net::Target::Monster(m.id)),
            Target::Peer(id) => Some(net::Target::Hero(id)),
        }
    }

    /// Takes in what the server said and moves the other heroes on.
    pub(crate) fn hear_server(&mut self, now: f64) {
        let o = &mut self.online;
        let mut said = Vec::new();
        let closed = loop {
            match o.inbox.try_recv() {
                Ok(msg) => said.push(msg),
                Err(TryRecvError::Empty) => break false,
                Err(TryRecvError::Disconnected) => break true,
            }
        };
        if !said.is_empty() || !o.waiting {
            o.heard = Instant::now();
        }
        let silent = o.heard.elapsed() > SILENT;
        for msg in said {
            self.apply(msg, now);
        }
        if self.back.is_some() {
            return;
        }
        if closed || silent {
            let heard = self.online.heard.elapsed().as_secs();
            let why = if closed { "closed" } else { "silent" };
            crate::fault::tell("lost_server", format!("{why}, last heard {heard} s ago"));
            self.back = Some("lost_server");
            return;
        }
        let o = &mut self.online;
        if !o.waiting && o.pinged.is_none_or(|at| now - at >= PING_MS) {
            (o.pinged, o.waiting) = (Some(now), true);
            o.send(Up::Ping);
        }
        for p in &mut self.online.peers {
            p.numbers.retain(|n| !n.done(now));
            if p.hero.effects.stunned {
                p.hero.break_off(now);
            }
            let left = p.hero.strike_again(now, &self.db, &mut p.model);
            self.combo_images.extend(
                left.map(|pose| (p.id, pose, now, crate::TRIPLE_IMAGE_MS, crate::Still::Blow)),
            );
            p.hero
                .update(now, &self.world, None, &self.db, &mut p.model);
            crate::trail(
                &mut self.combo_images,
                p.id,
                &p.hero,
                &mut p.model,
                &self.db,
                now,
            );
            if p.bubble.as_ref().is_some_and(|(_, at)| now - at > 10_000.0) {
                p.bubble = None;
            }
        }
        const HAWK_EVERY_MS: f64 = 15_000.0;
        for n in &mut self.online.npcs {
            if let Some((owner, hawk)) = &n.booth_sign
                && !hawk.is_empty()
                && now - n.hawk_at >= HAWK_EVERY_MS
            {
                n.hawk_at = now;
                if *owner == self.online.id {
                    if !self.hero.dead() {
                        self.ui.chat_bubble = Some((hawk.clone(), now));
                    }
                } else if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == *owner)
                    && !p.hero.dead()
                {
                    p.bubble = Some((hawk.clone(), now));
                }
            }
        }
    }

    /// Marked blows whose time has come strike, a messenger's with lightning, others throwing up
    /// the ground.
    pub(crate) fn strike_marks(&mut self, now: f64) {
        let mut marks = std::mem::take(&mut self.marks);
        for mark in &mut marks {
            if mark.over() || now < mark.strikes() {
                continue;
            }
            mark.struck += 1;
            let by = self.online.monsters.get(&mark.monster);
            let bolt =
                mark.blow.hall.is_none() && by.is_some_and(|&i| self.monsters[i].kind.messenger);
            if mark.at.distance(self.hero.cell.as_vec2()) <= HEARD {
                let sound = if bolt { BOLT_SOUND } else { GROUND_SOUND };
                self.sound.impact(&self.vfs, sound, now);
            }
            if bolt {
                self.puffs.push((BOLT, self.world.point_at(mark.at), now));
            } else if let data::Area::Ring { inner, .. } = mark.blow.area
                && mark.blow.hall == Some(data::Hall::Rim)
            {
                let hero = self.hero.cell.as_vec2();
                for cell in mark.cells() {
                    if cell.as_vec2().distance(mark.at) <= (inner + 2) as f32
                        && cell.as_vec2().distance(hero) <= 14.0
                        && self.rng.below(3) == 0
                        && self.world.walkable(cell)
                    {
                        self.spawn_dust_burst(self.world.cell_to_world(cell), 2, 8.0, now);
                    }
                }
            } else {
                for cell in mark.cells() {
                    if self.rng.below(3) == 0 && self.world.walkable(cell) {
                        self.spawn_dust_burst(self.world.cell_to_world(cell), 2, 8.0, now);
                    }
                }
            }
        }
        marks.retain(|mark| !mark.gone(now));
        self.marks = marks;
    }

    /// Whether the blow of hero `by` that just landed on `target` was told to be critical.
    fn strikes_critically(&mut self, by: u32, target: net::Target, now: f64) -> bool {
        const TOGETHER_MS: f64 = 100.0;
        (self.critical.take_if(|c| (c.0, c.1) == (by, target)))
            .is_some_and(|c| now - c.2 < TOGETHER_MS)
    }

    /// The same of what struck hero `id`.
    fn struck_critically(&mut self, id: u32, by: net::Target, now: f64) -> bool {
        let net::Target::Hero(by) = by else {
            return false;
        };
        self.strikes_critically(by, net::Target::Hero(id), now)
    }

    fn peer_hit(
        &mut self,
        id: u32,
        by: net::Target,
        (damage, harm): (u32, Harm),
        absorbed: u32,
        now: f64,
    ) {
        let critical = self.struck_critically(id, by, now);
        let dx = zoomnum::aside(&mut self.rng);
        let mine = matches!(by, net::Target::Hero(by) if by == self.online.id);
        if let Some(p) = self.online.peer_mut(id) {
            if mine {
                p.struck_at = now;
            }
            if let Some(dx) = zoomnum::absorb(&mut p.numbers, absorbed, damage, dx, now) {
                if harm == Harm::Poison {
                    let (color, body) = (zoomnum::POISON, crate::monster::HERO_BODY);
                    zoomnum::poison(&mut p.numbers, damage, color, body, &mut self.rng, now);
                } else if critical {
                    p.numbers.push(ZoomNum::critical(damage, now));
                } else {
                    p.numbers.push(ZoomNum::new(damage, now, dx, zoomnum::BLOW));
                }
            }
            p.hero.flinch(now, &self.db, &mut p.model);
        }
    }

    fn level_up(&mut self, target: Option<crate::Target>, now: f64) {
        self.hit_fx.push((target, "LevelUp".into(), now));
        self.sound
            .spell(&self.vfs, "sound/LevelUp.wav", now, target.is_some());
    }

    fn spell_effect(&mut self, id: u32, spell: u32, level: usize, now: f64, remote: bool) {
        if let Some(rank) = self.ui.magics.get(&spell).and_then(|m| m.ranks.get(level)) {
            // Breath Focus is never cast: what its caster shows, it shows here.
            let (effect, sound) = if spell == skill::BREATH_FOCUS_ID {
                (&rank.art.caster_effect, &rank.art.caster_sound)
            } else {
                (&rank.art.target_effect, &rank.art.sound)
            };
            if !effect.is_empty() {
                let target = (id != self.online.id).then_some(Target::Peer(id));
                self.hit_fx.push((target, effect.clone(), now));
            }
            self.sound.spell(&self.vfs, sound, now, remote);
        }
    }

    fn apply_skill_impact(
        &mut self,
        id: u32,
        by: u32,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
        now: f64,
    ) {
        use SkillImpact::*;
        let mine = id == self.online.id;
        let numbers = if mine {
            Some(&mut self.hero_numbers)
        } else {
            self.online.peer_mut(id).map(|p| &mut p.numbers)
        };
        if let (Heal(value @ 1..), Some(numbers)) = (impact, numbers) {
            numbers.push(ZoomNum::new(value, now, 0., zoomnum::HEAL));
        }
        if (by != self.online.id || self.unasked(spell))
            && !matches!(impact, Displace { .. })
            && let Some((spell, level)) = spell
        {
            if spell == skill::SUPER_TWOFOLD {
                // Its cast showed it.
            } else if self.is_thrust_replay(by, spell) {
                let target = (id != self.online.id).then_some(Target::Peer(id));
                self.hit_fx.push((target, "Rab_Est_acc".into(), now));
            } else {
                self.spell_effect(id, spell, level, now, !mine && by != self.online.id);
            }
        }
        self.hook((by, spell), self.online.role(id), now);
        self.shut_snare(spell, net::Target::Hero(id));
        // What else it does to the hero the server sends as its numbers and status.
        let Displace { at, motion } = impact else {
            return;
        };
        let at = Vec2::from_array(at);
        if mine {
            self.online.stands(at);
            if self.hero.dead() && motion != net::Displacement::Landing {
                return;
            }
            if self.hero.hp == 0 && !self.hero.dead() {
                self.hero.teleport(&self.world, at, now);
                return;
            }
        }
        let from = self.online.actor_pos(by, self.hero.pos);
        let actor = (self.online).actor_mut(id, &mut self.hero, &mut self.model);
        if let Some((hero, model)) = actor {
            hero.displace(at, motion, from, now, &self.world, &self.db, model);
        }
    }

    /// Mortal Drag that another hero threw took hold of `target`.
    fn hook(&mut self, (by, spell): (u32, Option<(u32, usize)>), target: Option<Target>, now: f64) {
        let own = |c: &&mut crate::Cast| {
            c.replay == Some(by) && spell.is_some_and(|(id, _)| id == c.id) && c.struck.is_empty()
        };
        if let Some(cast) = self.casts.iter_mut().rev().find(own)
            && self.ui.magics[&cast.id].sort == skill::MORTAL_DRAG
        {
            cast.struck.push((target, now));
        }
    }

    /// Whether `by`'s latest replayed cast of `spell` is a close-range rapier thrust.
    fn is_thrust_replay(&self, by: u32, spell: u32) -> bool {
        spell == skill::EAGLE_EYE
            && self
                .casts
                .iter()
                .rev()
                .find(|c| c.replay == Some(by) && c.id == spell)
                .is_some_and(|c| c.thrust)
    }

    /// Whether `spell` is one that comes of itself: its hero never foresaw it.
    fn unasked(&self, spell: Option<(u32, usize)>) -> bool {
        let magic = spell.and_then(|(id, _)| self.ui.magics.get(&id));
        magic.is_some_and(|m| m.passive() || skill::untold(m.sort))
    }

    /// Shows the cast of the hero `by`, or one `leg` of it alone: from where, how much later, and
    /// the weapon and ammunition if an arrow flies it.
    pub(crate) fn replay(
        &mut self,
        by: u32,
        (skill, level): (u32, usize),
        aim: net::Aim,
        leg: Option<(net::Point, f64, Option<[u32; 2]>)>,
        now: f64,
    ) {
        use crate::Aim;
        let o = &mut self.online;
        let Some(magic) = self.ui.magics.get(&skill) else {
            return;
        };
        let Some(rank) = magic.ranks.get(level) else {
            return;
        };
        let vortex = magic.sort == skill::VORTEX;
        let mine = by == o.id && !magic.passive() && leg.is_none();
        if mine || o.entered != Some(self.world.id) {
            return;
        }
        let aim = match aim {
            net::Aim::Ground(at) => Aim::Ground(Vec2::from_array(at)),
            net::Aim::Role(net::Target::Monster(id)) => {
                let Some(i) = o.monster(id) else { return };
                Aim::Role(Target::Monster(i))
            }
            other => {
                let id = match other {
                    net::Aim::Role(net::Target::Hero(id)) => id,
                    _ => by,
                };
                if id == o.id {
                    Aim::Hero
                } else {
                    Aim::Role(Target::Peer(id))
                }
            }
        };
        let flying = match aim {
            Aim::Hero => self.hero.flying(now),
            Aim::Role(Target::Peer(id)) => o
                .peers
                .iter()
                .find(|p| p.id == id)
                .is_some_and(|p| p.hero.flying(now)),
            _ => false,
        };
        let Some((to, _)) = aim.point(&self.world, &self.hero, &self.monsters, &o.peers) else {
            return;
        };
        let art = &rank.art;
        let mut arrows = Vec::new();
        let mut start = now;
        let mut thrust = false;
        let (from, lift, facing) = if let Some((at, delay, gear)) = leg {
            start += delay;
            let from = self.world.point_at(Vec2::from_array(at));
            if let Some([weapon, ammo]) = gear {
                let target = aim.target().unwrap_or(Target::Peer(o.id));
                let Some((hero, model)) = o.actor_mut(by, &mut self.hero, &mut self.model) else {
                    return;
                };
                let dagger = Some(weapon).filter(|id| id / 1000 == skill::DAGGER);
                let knife = dagger.is_some() || weapon / 1000 == rules::gear::KNIFE;
                let pose = hero.pose(start, model, &self.db);
                let grip = model.weapon_grip(&pose, !knife).filter(|_| match skill {
                    skill::RECALL => false,
                    // On from the one it struck.
                    skill::SKIPPING_BLADE => delay <= rules::skill::THROW_MS,
                    _ => true,
                });
                let origin = grip.unwrap_or(from - Vec2::Y * (pose.lift + 60.0));
                arrows.push(crate::Arrow {
                    aim: Aim::Role(target),
                    from,
                    origin,
                    art: match dagger {
                        // It sounds as a throwing knife does.
                        Some(_) => (self.effects).arrow(rules::gear::KNIFE * 1000, 0),
                        None => self.effects.arrow(weapon, ammo),
                    },
                    dagger,
                    release: start,
                    launched: true,
                    knife,
                    action: art.action,
                });
            }
            (from, 0.0, role::facing(to - from))
        } else if by == o.id {
            (self.hero.pos, self.hero.lift(), self.hero.facing_to(to))
        } else {
            let shadow = |i: &(u32, _, _, _, crate::Still)| {
                i.0 == by && matches!(i.4, crate::Still::Shadow(_))
            };
            if skill == skill::SHADOW_STEP && self.combo_images.iter().any(shadow) {
                let at = self.world.cell_at(to);
                return self.leave_shadow(Some(by), at, now);
            }
            let back = (o.peers.iter().find(|p| p.id == by))
                .filter(|_| skill::stabs_back(skill))
                .and_then(|p| {
                    let (hero, monsters) = (&self.hero, &self.monsters);
                    let from = self.world.cell_at(p.hero.pos);
                    crate::daggers::pounce_way(&self.world, hero, monsters, &o.peers, from, aim)
                });
            let Some(p) = o.peer_mut(by) else { return };
            let facing = p.hero.facing_to(to);
            let (from, aim_at) = (self.world.cell_at(p.hero.pos), self.world.cell_at(to));
            let hands = [p.model.right_id(), p.model.left_id()]
                .into_iter()
                .flatten();
            thrust = skill == skill::EAGLE_EYE
                && skill::eagle_thrust(hands, from, aim_at, matches!(aim, Aim::Ground(_)), flying);
            let action = match thrust {
                true => rules::gear::thrust(p.model.stance()),
                false => art.action,
            };
            let left = (p.hero.pos, p.hero.lift());
            let way = if skill::stabs_back(skill) {
                back
            } else {
                let ground = |c| self.world.what(c);
                let mounted = p.hero.mounted;
                let to = (from, aim_at);
                skill::way((magic.sort, rank.distance), to, mounted, ground)
            };
            if let Some(way) = way {
                if skill == skill::SHADOW_STEP {
                    let pose = p.hero.pose(now, &mut p.model, &self.db);
                    let pose = crate::over_cell(pose, geo::cell(from), &self.world);
                    let still = crate::Still::Shadow(p.hero.leap(now));
                    self.puffs.push((crate::SMOKE, crate::raised(&pose), now));
                    let life = f64::from(rank.numbers.step_secs) * 1000.0;
                    self.combo_images.push((by, pose, now, life, still));
                }
                let mut ahead = to;
                if skill == skill::FLAME_STEP {
                    p.hero.blink(&self.world, way.0, now);
                    ahead += to - left.0;
                }
                p.hero.dash(now, ahead, way, action, &self.db, &mut p.model);
                p.hero.whirl = (magic.sort == skill::DRAGON_WHIRL).then_some(now);
            } else if skill::casts_while_moving(skill) && p.hero.is_moving() {
                p.hero
                    .cast_overlay(now, facing, action, &self.db, &mut p.model);
            } else if action > 0 && !magic.passive() {
                p.hero.cast(
                    now,
                    to,
                    action,
                    skill::root_ms(skill, magic.sort, magic.represent, rank.numbers),
                    &self.db,
                    &mut p.model,
                );
            }
            (left.0, left.1, facing)
        };
        if magic.sort == skill::TRIPLE_HIT {
            if let Some(p) = self.online.peer_mut(by)
                && let Some((hit, _)) = p.hero.triple(now, skill::beats(skill))
            {
                self.sound.triple(&self.vfs, &art.caster_sound, hit, true);
            }
            return;
        }
        if leg.is_none() {
            let sound = if thrust {
                "sound/WildSword.wav"
            } else {
                &art.caster_sound
            };
            self.sound.spell(&self.vfs, sound, now, by != o.id);
            if skill == skill::SUPER_TWOFOLD {
                let ms = skill::SUPER_TWOFOLD_CLASH_MS;
                self.sound.later(&self.vfs, &art.sound, ms, by != o.id);
            }
        }
        let flight = if thrust || leg.is_none() && magic.represent == skill::LIGHT_CHAIN {
            0.0
        } else {
            rank.flight_ms(magic.represent, from.distance(to))
        };
        let (impact, wound) = skill::impact(skill, magic.sort, rank.numbers, flight);
        let land = start + impact;
        let duration = if vortex {
            f64::from(rank.times) * f64::from(rank.step_secs) * 1000.0
        } else {
            0.0
        };
        self.casts.push(crate::Cast {
            replay: Some(by),
            facing,
            flight,
            land,
            wound: land + wound + duration,
            wounded: true,
            arrows,
            bolt: leg.is_some(),
            thrust,
            pulse_at: match magic.sort {
                skill::VORTEX => f64::INFINITY,
                skill::CROSS => now + rank.trace_delay,
                _ => now,
            },
            // Its burst comes before the first wound.
            struck: match skill {
                skill::SUPER_TWOFOLD => vec![(aim.target(), land)],
                _ => Vec::new(),
            },
            ..crate::Cast::new(skill, level, aim, (from, lift), start)
        });
        if let Some(foe) = aim
            .target()
            .or((aim == Aim::Hero).then_some(Target::Peer(self.online.id)))
            && skill::stabs_back(skill)
            && by != self.online.id
        {
            self.leaps_to_back(by, foe, skill, now);
        }
    }

    fn apply(&mut self, msg: Down, now: f64) {
        if let Down::Place { map, at, scroll } = msg {
            let at = Vec2::from_array(at);
            if map != self.world.id {
                if let Err(e) = self.change_map(map, Some(geo::cell(at)), now) {
                    crate::fault::tell("map_failed", format!("{map}: {e:#}"));
                    self.back = Some("lost_server");
                } else {
                    self.hero.blink(&self.world, at, now);
                }
            } else {
                self.hero.halt();
                self.hero.teleport(&self.world, at, now);
                self.pounced.clear();
            }
            // Only a scroll's flight is shown; portals, guides and revivals just put the hero there.
            if scroll {
                self.arrive(now);
            }
            self.online.sent.at = self.world.cell_at(self.hero.pos);
            return;
        }
        let o = &mut self.online;
        match msg {
            Down::Refused(why) if why == "banned" => self.back = Some("banned"),
            Down::Refused(why) if why == "kicked" => self.back = Some("kicked"),
            Down::Welcome { .. } | Down::Refused(_) | Down::Roster { .. } | Down::Place { .. } => {}
            Down::Pong => {
                o.ping = Some((now - o.pinged.unwrap_or(now)).round() as u32);
                o.waiting = false;
            }
            Down::Replaced => {
                eprintln!("{} logged in elsewhere", self.hero.name);
                self.back = Some("logged_in_elsewhere");
            }
            Down::Entered(map) => {
                let reset = o.entered.is_some();
                o.entered = Some(map);
                self.ground.clear();
                self.pickup = None;
                o.forget_edits();
                if reset {
                    o.peers.clear();
                    o.npcs.clear();
                    o.monsters.clear();
                    o.chasers.clear();
                    self.forget_monsters();
                }
            }
            Down::NpcDialog(dialog) => self.ui.open_npc_dialog(dialog),
            Down::BroadcastPage {
                mine,
                page,
                total,
                entries,
            } => self.ui.broadcast_page(mine, page, total, entries),
            Down::BroadcastQueued { rank } => self.ui.broadcast_queued(rank),
            Down::BroadcastPromoted { rank, top } => self.ui.broadcast_promoted(rank, top),
            Down::BroadcastLast { from, role, body } => self.ui.broadcast_last(&from, role, &body),
            Down::NpcDialogClose => self.ui.close_npc_dialog(),
            Down::Lead(way) => {
                let data = data::get();
                let goal = match way {
                    net::Way::Npc(key) => data.npc(&key).map(|n| Goal {
                        map: n.place.map,
                        spot: Spot::Npc(&n.key),
                    }),
                    net::Way::Ground { map, monster } => {
                        data.monsters.get(&monster).map(|m| Goal {
                            map,
                            spot: Spot::Ground(&m.key),
                        })
                    }
                };
                if let Some(goal) = goal {
                    self.set_out(goal, now);
                }
            }
            Down::Nobility { rank, total } => self.ui.nobility.update(rank, total),
            Down::Donors(top) => self.ui.nobility.donors(top),
            Down::ArenaBoard(board) => self.ui.arena.board(board),
            Down::ArenaRanking {
                mode,
                page,
                total,
                rows,
            } => self.ui.arena.ranking(mode, page, total, rows),
            Down::ArenaState(state) => {
                let called = |s: &ArenaState| matches!(s, ArenaState::Called { .. });
                if called(&state) && !called(&self.ui.arena.state) {
                    self.sound.play(&self.vfs, "sound/bell.wav");
                    self.ui.calls = Some(winit::window::UserAttentionType::Critical);
                }
                self.ui.arena.state(state, now);
            }
            Down::ArenaScore(score) => self.ui.arena.score(score),
            Down::ArenaResult {
                won,
                drawn,
                points,
                change,
            } => {
                let won = (!drawn).then_some(won);
                self.ui.arena.result(won, points, change);
            }
            Down::Role(id, role) => {
                if o.id == id {
                    o.role = role;
                    if !role.commands() {
                        o.sent.speed_preview = false;
                        self.hero.movement = Default::default();
                        if self.gm.open {
                            self.toggle_gm();
                        }
                    }
                } else if let Some(p) = o.peer_mut(id) {
                    p.hero.name = role.tagged(&p.name);
                }
            }
            Down::Title(id, title) => {
                if let Some(peer) = o.peer_mut(id) {
                    peer.title = title;
                }
            }
            Down::Gifts(gifts) => {
                let prev = self.ui.gifts.mine.suit;
                let next = gifts.suit;
                self.ui.gifts.mine = gifts;
                if next != prev {
                    self.refresh_model();
                    if let Some(flower) = next {
                        let fx = crate::ui::gifts::suit_effect(flower);
                        self.hit_fx.push((None, fx.into(), now));
                    }
                }
            }
            Down::GiftRanks { present, top } => self.ui.gifts.ranks(present, top),
            Down::FlowerMark(id, mark) => {
                let shown = if id == o.id {
                    self.ui.gifts.mark = mark;
                    !self.hero.dead()
                } else if let Some(peer) = o.peer_mut(id) {
                    peer.flower_mark = mark;
                    !peer.hero.dead() && !peer.hero.effects.invisible
                } else {
                    false
                };
                if let Some(mark) = mark.filter(|_| shown) {
                    let charm = crate::ui::gifts::charm(mark);
                    self.hit_fx.push((o.role(id), charm.into(), now));
                }
            }
            Down::Gift {
                from,
                to,
                names,
                present,
                count,
            } => {
                let effects = crate::ui::gifts::role_effects(present, count);
                for (id, effect) in [from, to].into_iter().zip(effects) {
                    let target = o.role(id);
                    self.hit_fx.push((target, effect, now));
                }
                let sound = if from == o.id { 1 } else { 2 };
                self.sound
                    .play(&self.vfs, &format!("sound/flower{sound}.wav"));
                if [from, to].contains(&o.id) {
                    for effect in crate::ui::gifts::screen_effects(present, count) {
                        self.gift_fx.push((effect, now));
                    }
                    self.ui.gift_given(from == o.id, names, present, count);
                }
            }
            Down::BankOpen(bank) => self.ui.open_bank(bank),
            Down::BankUpdate { by, bank } => self.ui.update_bank(bank, by == o.id),
            Down::BankLocks(slots) => self.ui.bank_locks = slots,
            Down::BankClose => self.ui.close_bank(),
            Down::BoothMoved(moved) => self.ui.booth_moved(moved),
            Down::BoothOpen(view) => {
                if view.mine
                    && let Some(npc) = o.npcs.iter().find(|n| n.id == view.npc)
                {
                    // Face away from the ShopFlag across the carpet toward buyers.
                    let face_to = npc.carpet.as_ref().map_or(
                        self.world.cell_to_world(npc.cell + IVec2::new(4, 0)),
                        |(_, pos, _)| *pos,
                    );
                    self.hero.turn_to(face_to);
                }
                self.ui.open_booth(view);
            }
            Down::BoothClose => self.ui.close_booth(),
            Down::BoothSign { npc, sign } => {
                if let Some(n) = o.npcs.iter_mut().find(|n| n.id == npc) {
                    if sign.is_some() && n.carpet.is_none() {
                        let carpet_cell = n.cell + IVec2::new(3, 0);
                        let carpet_pos = self.world.cell_to_world(carpet_cell);
                        if let Ok(mut model) = Model::npc(&self.vfs, &self.db, 40) {
                            model.frames(&self.vfs, &self.db, 100);
                            n.carpet = Some((model, carpet_pos, role::Hull::default()));
                        }
                    } else if sign.is_none() {
                        n.carpet = None;
                    }
                    let hawk = |sign: &Option<(u32, String)>| sign.as_ref().map(|s| s.1.clone());
                    if hawk(&n.booth_sign) != hawk(&sign) {
                        n.hawk_at = now - 15_000.0;
                    }
                    n.booth_sign = sign;
                }
            }
            Down::FaceOpen => {
                let hero = &self.hero;
                (self.ui).open_face(hero.body, hero.profession.0, hero.face, &self.vfs);
            }
            Down::BlessOpen => self.ui.open_bless(),
            Down::Blessed => self.ui.blessed(now),
            Down::BreedOpen { gear } => self.ui.open_breed(gear),
            Down::Bred => self.ui.bred(now),
            Down::FaceChanged { id, face } => {
                if o.id == id {
                    self.hero.face = face;
                } else if let Some(p) = o.peer_mut(id) {
                    p.face = face;
                }
            }
            Down::FlagChanged { id, flag } => {
                if o.id == id {
                    self.hero.flag = flag;
                } else if let Some(p) = o.peer_mut(id) {
                    p.flag = flag;
                }
            }
            Down::HairChanged { id, hair } => {
                if o.id == id {
                    self.hero.hair = hair;
                    self.refresh_model();
                }
            }
            Down::Spouse { id, spouse } => {
                if spouse.is_some() {
                    let target = o.role(id);
                    const LOVE: &str = "firework-2love";
                    // One for the couple, though both are told of.
                    if !self.hit_fx.iter().any(|(_, name, _)| name == LOVE) {
                        self.hit_fx.push((target, LOVE.into(), now));
                    }
                    self.sound.impact(&self.vfs, "sound/firework1.wav", now);
                    if target.is_none() {
                        self.sound.wedding(&self.vfs, now);
                    }
                }
                if o.id == id {
                    self.hero.spouse = spouse;
                } else if let Some(p) = o.peer_mut(id) {
                    p.hero.spouse = spouse.clone();
                    p.spouse = spouse;
                }
            }
            Down::MarryRequest { from, name, role } => self.ui.marry_request(from, &name, role),
            Down::MarryRequestGone(from) => self.ui.marry_request_gone(from),
            Down::ShopOpen { npc, items } => {
                let keeper = o.npcs.iter().find(|n| n.id == npc);
                let name = keeper.map_or(String::new(), |n| n.name.clone());
                self.ui.open_shop(npc, name, items, self.hero.profession);
            }
            // One who tries a look on may walk about.
            Down::ShopClose if self.ui.trying() => {}
            Down::ShopClose => self.ui.close_shop(),
            Down::NpcAppear {
                id,
                key,
                name,
                look,
                dir,
                cell,
            } => {
                if o.entered != Some(self.world.id) {
                    return;
                }
                o.npcs.retain(|n| n.id != id);
                let booth = data::get().npc(&key).and_then(|n| match n.job {
                    Some(data::Job::Booth(num)) => Some(num),
                    _ => None,
                });
                let named = name.is_none().then(|| key.clone());
                let name = name
                    .or_else(|| data::get().npc(&key).map(|n| n.name.clone()))
                    .unwrap_or(key);
                let cell = IVec2::from_array(cell);
                if let Some(mut npc) = Npc::load(&self.db, &self.world, id, name, look, dir, cell) {
                    npc.booth = booth;
                    npc.key = named;
                    o.npcs.push(npc);
                }
            }
            Down::NpcShadow { id, look } => {
                let Some(npc) = o.npcs.iter_mut().find(|n| n.id == id) else {
                    return;
                };
                let (name, dir, cell) = (npc.name.clone(), npc.dir, npc.cell);
                let Some(mut next) = Npc::load(&self.db, &self.world, id, name, look, dir, cell)
                else {
                    return;
                };
                next.key = npc.key.clone();
                let art = &self.ui.magics[&skill::SHADOW_SKILL].ranks[0].art;
                // A model drawn without a clip for the cast falls apart.
                for form in [&mut *npc, &mut next] {
                    form.shadow_at = Some(now);
                    if form.model.clip(&self.vfs, &self.db, art.action).is_some() {
                        form.action = art.action;
                        form.action_start = now;
                    }
                }
                npc.turning = Some(Box::new(next));
                self.sound.impact(&self.vfs, &art.sound.clone(), now);
            }
            Down::NpcGone(id) => o.npcs.retain(|n| n.id != id),
            Down::NpcGreet { id, toward } => {
                let pos = self.world.cell_to_world(IVec2::from_array(toward));
                if let Some(npc) = o.npcs.iter_mut().find(|n| n.id == id) {
                    npc.greet(now, pos);
                }
            }
            Down::EditError(error) => self.gm.fail(&error),
            Down::Cells { map, changes } => {
                let cells = o.cells.entry(map).or_default();
                for (cell, blocked) in changes {
                    cells.insert(cell, blocked);
                    if map == self.world.id {
                        self.world.set_blocked(cell, blocked);
                        self.gm.editor.cells_changed = true;
                    }
                }
            }
            Down::NoJump(slick) => self.tower_no_jump = slick,
            Down::Portals(portals) => {
                let portals = portals
                    .into_iter()
                    .map(|p| crate::world::Portal {
                        cell: IVec2::from_array(p.at),
                        dest_map: p.to,
                        dest_cell: IVec2::from_array(p.land),
                    })
                    .collect();
                self.world.set_portals(portals);
            }
            Down::Editable {
                npcs,
                spawns,
                portals,
                revive,
            } => {
                o.edit_npcs = npcs
                    .into_iter()
                    .map(|(id, npc, cell)| (id, npc, IVec2::from_array(cell)))
                    .collect();
                o.spawns = spawns;
                o.edit_portals = portals;
                o.revive = revive;
                self.gm.editor.arrived = true;
            }
            Down::Notice(line) => {
                match line.key.as_str() {
                    // A seller may be away from the screen.
                    "booth_sold" => {
                        self.ui.sounds.push("sound/Sell.wav");
                        self.ui.calls = (self.ui.calls)
                            .or(Some(winit::window::UserAttentionType::Informational));
                    }
                    "booth_bought" => self.ui.sounds.push("sound/Sell.wav"),
                    _ => {}
                }
                self.ui.notice(line);
            }
            Down::Refuse(line) => {
                if line.key == "whisper_unknown"
                    && let [net::Arg::Name(name)] = &line.with[..]
                {
                    self.ui.whisper_unknown(name);
                }
                self.ui.refuse(line);
            }
            Down::KingCame { king, cell } => {
                let line = net::Line::new("king_came")
                    .with(net::Arg::Monster(king.clone()))
                    .with(net::Arg::Number(cell[0] as u32))
                    .with(net::Arg::Number(cell[1] as u32));
                self.ui.notice(line);
                if let Some(kind) = data::get().monsters.get(&king) {
                    self.king = Some((&kind.name, now));
                }
                self.sound.play(&self.vfs, "sound/drum2.wav");
            }
            Down::Revived(id) if id == o.id => self.revive(now),
            Down::TradeAskGone(id) => self.ui.trade_request_gone(id),
            Down::TradeAsked(id) => {
                if let Some(p) = o.peer_mut(id) {
                    self.ui.trade_request(id, &p.name, p.hero.name.clone());
                }
            }
            Down::PeerEquip(info) => self.view_equipment(crate::ui::PeerEquipView::new(info)),
            Down::TradeOpen {
                name,
                level,
                revision,
            } => self.ui.open_trade(name, level, revision),
            Down::TradeOffered {
                slot,
                cell,
                stack,
                revision,
            } => self.ui.trade_offered(slot, cell, stack, revision),
            Down::TradeTaken {
                mine,
                cell,
                revision,
            } => self.ui.trade_taken(mine, cell, revision),
            Down::TradeSilver {
                mine,
                amount,
                revision,
            } => self.ui.trade_silver(mine, amount, revision),
            Down::TeamRoster { members, rules } => self.ui.team_roster(members, rules, o.id),
            Down::TeamStates(states) => self.ui.team_states = states,
            Down::TeamRequest {
                from,
                name,
                role,
                invite,
            } => self.ui.team_request(from, &name, role, invite),
            Down::TeamRequestGone(from) => self.ui.team_request_gone(from),
            Down::TradeAgreed { mine } => self.ui.trade_agreed(mine),
            Down::TradeClosed => self.ui.close_trade(),
            Down::TradeDone => {
                self.ui.close_trade();
                self.ui.notice("trade_done");
                self.ui.sounds.push("sound/Sell.wav");
            }
            Down::Inventory {
                bag,
                worn,
                alt,
                worn_pos,
                alt_pos,
                alt_on,
                silver,
            } => {
                // What the hero did since is still on its way, and will be told of again.
                if !self.ui.item_acts.is_empty() {
                    return;
                }
                let before = (self.ui.inv.outfit(), self.ui.inv.alt);
                self.ui.inv.restore(&bag, &worn, &alt, alt_on);
                self.ui.restore_gear_pos(&worn_pos, &alt_pos);
                if let Some(held) = self.held_arrows {
                    let quiver = self.ui.inv.quiver();
                    match quiver {
                        Some(stack) if stack.id == held.id => stack.amount += held.amount,
                        None => *quiver = Some(held),
                        Some(_) => self.held_arrows = None,
                    }
                }
                self.ui.silver = silver;
                self.sync_steed();
                if before != (self.ui.inv.outfit(), self.ui.inv.alt) {
                    self.refresh_model();
                }
            }
            Down::Wardrobe(wardrobe, outfit) => {
                self.ui.know_wardrobe(wardrobe);
                self.ui.inv.looks = outfit;
            }
            Down::FatalStrike { id, at, facing } => {
                if id == o.id {
                    o.send(Up::Flashed);
                }
                self.fatal_attack(id, Vec2::from_array(at), facing, now)
            }
            Down::Critical { by, target } => self.critical = Some((by, target, now)),
            Down::Dodged { id, .. } | Down::Blocked { id } => {
                let dodge = match msg {
                    Down::Dodged { facing, .. } => Some(facing),
                    _ => {
                        self.hit_fx.push((o.role(id), "ShieldBlock".into(), now));
                        None
                    }
                };
                let actor = o.actor_mut(id, &mut self.hero, &mut self.model);
                if let Some((hero, model)) = actor {
                    hero.defend(now, dodge, &self.db, model);
                }
            }
            Down::Struck {
                id,
                by,
                damage,
                absorbed,
                hp,
                harm,
            } if id == o.id => {
                match by {
                    net::Target::Hero(by) => {
                        if let Some(p) = o.peers.iter_mut().find(|p| p.id == by) {
                            p.strikes_at = now;
                        }
                    }
                    net::Target::Monster(by) => {
                        if let Some(i) = o.monster(by) {
                            self.monsters[i].strikes_at = now;
                        }
                    }
                }
                let critical = harm == Harm::Blow && self.struck_critically(id, by, now);
                self.struck((damage, critical, harm), absorbed, hp, now);
            }
            Down::Died(id) if id == o.id => self.die(now),
            Down::Vitals { hp, mp, level, exp } => {
                if level > self.hero.level {
                    self.level_up(None, now);
                    let number = net::Arg::Number(level);
                    self.ui.notice(net::Line::new("level_reached").with(number));
                    let ready = |level| {
                        let carries = |item| self.ui.carries(item);
                        crate::ui::promotion_ready(self.hero.profession.0, level, carries)
                    };
                    if ready(level) && !ready(self.hero.level) {
                        self.ui.notice("promote_ready");
                    }
                }
                (self.hero.hp, self.hero.mp, self.hero.level, self.hero.exp) = (hp, mp, level, exp);
            }
            Down::Glint(cell) => {
                self.ui.glint = Some((self.world.cell_to_world(cell.into()), now));
            }
            Down::Rope { by, at } => {
                let Some(from) = self.peer(by).map(|p| p.hero.pos) else {
                    return;
                };
                let at = self.world.point_at(at.into());
                if let Some(p) = self.online.peer_mut(by) {
                    let (hero, model) = (&mut p.hero, &mut p.model);
                    hero.cast(
                        now,
                        at,
                        crate::ROPE_ACTION,
                        rules::saddle::ROPE_THROW_MS,
                        &self.db,
                        model,
                    );
                }
                self.rope_leaves(by, from, at, now);
            }
            Down::Roped(held) => self.roped(held, now),
            Down::Jar(left, jar, errand) => {
                let was = std::mem::replace(&mut self.ui.jar, jar);
                (self.ui.day_jar, self.ui.errand) = (left, errand);
                if jar.prey > 0 && was.prey == jar.prey && jar.souls > was.souls {
                    self.count_kills(jar.souls, now);
                } else if was != jar {
                    self.kills
                        .start(if jar.prey > 0 { jar.souls } else { self.hunted });
                }
            }
            Down::Thieves(left) => self.ui.thieves = left,
            Down::Honor(left) => self.ui.honor = left,
            Down::ArenaWins(wins) => self.ui.arena_wins = wins,
            Down::Status(status) => self.apply_status(&status.shifted(now), now),
            Down::Tree(tree) => self.hero.tree = tree,
            Down::Tower(tower) => self.hero.tower = tower,
            Down::Skills(skills) => {
                let skills = skills
                    .into_iter()
                    .map(|(id, level)| Skill { id, level })
                    .collect();
                crate::teach(&mut self.hero, &mut self.ui, skills);
            }
            Down::Profession(profession) => {
                self.hero.profession = Profession(profession);
                self.refresh_model();
            }
            Down::Subclasses(s) => {
                self.hero.subclasses = s;
                self.refresh_model();
            }
            Down::Firework { item, cell } => {
                let at = self.world.cell_to_world(cell.into());
                let bursts = data::get().item(item).into_iter().flat_map(|i| &i.firework);
                for (n, (effect, sound)) in bursts.enumerate() {
                    self.fireworks.push(Firework {
                        effect,
                        sound: Some(sound),
                        at,
                        start: now + n as f64 * BURST_EVERY_MS,
                    });
                }
            }
            Down::Rose(id) => {
                let target = o.role(id);
                self.level_up(target, now);
            }
            Down::Leveled { id, level } => {
                if let Some(p) = o.peer_mut(id) {
                    let up = level > p.hero.level;
                    p.hero.level = level;
                    if up {
                        self.level_up(Some(Target::Peer(id)), now);
                    }
                }
            }
            Down::Miss {
                by,
                skill,
                level,
                aim,
            } => {
                if let Some(cast) = self.casts.iter_mut().rev().find(|c| {
                    c.id == skill && c.level == level && c.replay.unwrap_or(o.id) == by && !c.missed
                }) {
                    cast.missed = true;
                    cast.struck.clear();
                }
                // A delayed server miss can arrive after the predicted cast has expired.
                let target = match aim {
                    net::Aim::Role(net::Target::Hero(id)) => Some(o.role(id)),
                    net::Aim::Role(net::Target::Monster(id)) if skill == skill::HEAVEN_BLADE_ID => {
                        o.monsters.get(&id).map(|&i| Some(Target::Monster(i)))
                    }
                    _ => None,
                };
                if let Some(target) = target
                    && let Some(rank) = self.ui.magics.get(&skill).and_then(|m| m.ranks.get(level))
                {
                    let own = rank.art.miss.first();
                    let name = own.map_or("poisonmiss", |fx| fx.name.as_str());
                    self.hit_fx.push((target, name.into(), now));
                }
            }
            Down::Cast {
                by,
                skill,
                level,
                aim,
            } => {
                if let Some(p) = o.peer_mut(by) {
                    p.hero.cylinder.hold(now, now);
                }
                // The hero's own wheel left with its hand.
                let left = by == o.id
                    && self
                        .ui
                        .magics
                        .get(&skill)
                        .is_some_and(|m| m.sort == skill::SPIN)
                    && (self.casts.iter()).any(|c| {
                        c.id == skill && c.replay == Some(by) && now < c.start + WHEEL_LAG_MS
                    });
                if !left {
                    self.replay(by, (skill, level), aim, None, now);
                }
            }
            Down::Flight {
                by,
                skill,
                level,
                from,
                target,
                delay,
                gear,
            } => {
                if let Some([weapon, _]) = gear {
                    self.know_dagger(weapon);
                }
                let leg = Some((from, delay, gear));
                self.replay(by, (skill, level), net::Aim::Role(target), leg, now);
            }
            Down::MonsterImpact {
                id,
                by,
                spell,
                impact,
            } => {
                let Some(i) = o.monster(id) else { return };
                let until = |secs| now + 1000.0 * f64::from(secs);
                let from = o.actor_pos(by, self.hero.pos);
                if (by != self.online.id || self.unasked(spell))
                    && !matches!(impact, SkillImpact::Displace { .. })
                    && let Some(rank) = spell
                        .and_then(|(spell, level)| self.ui.magics.get(&spell)?.ranks.get(level))
                {
                    let thrust = spell.is_some_and(|(id, _)| self.is_thrust_replay(by, id));
                    let effect = if thrust {
                        "Rab_Est_acc"
                    } else {
                        rank.art.target_effect.as_str()
                    };
                    if !effect.is_empty() {
                        let kick = spell.is_some_and(|(id, _)| id == skill::WHIRLWIND_KICK_ID);
                        let times = if kick {
                            crate::monster::Monster::kick_times(now).to_vec()
                        } else {
                            vec![now]
                        };
                        let target = Some(Target::Monster(i));
                        (self.hit_fx)
                            .extend(times.iter().map(|&at| (target, effect.to_string(), at)));
                    }
                    if !thrust {
                        self.sound
                            .spell(&self.vfs, &rank.art.sound, now, by != self.online.id);
                    }
                }
                self.hook((by, spell), Some(Target::Monster(i)), now);
                self.shut_snare(spell, net::Target::Monster(id));
                let m = &mut self.monsters[i];
                match impact {
                    SkillImpact::Dare { secs, .. } => m.dared_until = until(secs),
                    SkillImpact::Poison {
                        share, step, times, ..
                    } => {
                        m.poison = Some(crate::monster::Poison {
                            share,
                            every: f64::from(step) * 1000.0,
                            next: until(step),
                            left: times,
                        });
                    }
                    SkillImpact::Displace {
                        at,
                        motion: net::Displacement::Knockup,
                    } => self.knock_up(i, geo::cell(at.into()), from, now),
                    SkillImpact::Displace { at, motion } if m.alive() || m.just_died(now) => {
                        m.displace(now, geo::cell(at.into()), motion, from, &self.vfs, &self.db);
                    }
                    _ => {}
                }
            }
            Down::Said {
                channel,
                from,
                role,
                to,
                body,
            } => {
                if channel == net::BROADCAST_CHAT {
                    self.ui.broadcast_receive(&from, role, &body, now);
                    return;
                }
                let talk = self.ui.hear(channel, &from, role, &to, &body);
                if talk
                    && let Some(p) = o.peers.iter_mut().find(|p| p.name == from)
                    && !p.hero.dead()
                {
                    p.bubble = Some((body, now));
                }
            }
            Down::WhisperFailed { to, seq } => {
                self.ui.whisper_lost(&to, seq);
            }
            Down::WhisperDetails(details) => {
                self.ui.apply_whisper_details(details);
            }
            // The rest speak of the map the server thinks the hero is on.
            _ if o.entered != Some(self.world.id) => {}
            Down::SpellEffect { id, skill, level } => {
                self.spell_effect(id, skill, level, now, id != self.online.id)
            }
            Down::SkillImpact {
                id,
                by,
                spell,
                impact,
            } => self.apply_skill_impact(id, by, spell, impact, now),
            Down::GroundItem {
                id,
                type_id,
                plus,
                cell,
            } => {
                self.ground.push(GroundItem {
                    id,
                    type_id,
                    plus,
                    cell: IVec2::from_array(cell),
                });
            }
            Down::Placed {
                id,
                by,
                skill,
                at,
                toward,
                gear,
                age,
                hits,
            } => {
                self.know_dagger(gear);
                self.placed.push(crate::Placed {
                    id,
                    by,
                    skill,
                    at: Vec2::from_array(at),
                    toward: Vec2::from_array(toward),
                    gear,
                    hits,
                    since: now - f64::from(age),
                    hand: None,
                });
            }
            Down::KegHit { id, hits } => {
                if let Some(keg) = self.placed.iter_mut().find(|p| p.id == id) {
                    keg.hits = hits;
                    let kind = if hits == 0 {
                        crate::keg::Break::Shatter
                    } else {
                        crate::keg::Break::Chip
                    };
                    self.splinters.push((keg.at, now, kind));
                }
            }
            Down::Unplaced { id, spent } => {
                if let Some(i) = self.placed.iter().position(|p| p.id == id) {
                    let placed = self.placed.remove(i);
                    self.unplaced(&placed, spent, now);
                }
            }
            Down::GroundGone(id) => self.ground.retain(|item| item.id != id),
            Down::Dropped(id) => self.sound.drop_item(&self.vfs, id),
            Down::PickedUp => {
                if !self.hero.dead() && !self.hero.busy() {
                    self.hero.start_pick(now, &self.db, &mut self.model);
                }
            }
            Down::Effects { id, effects } => {
                if let Some(p) = o.peer_mut(id) {
                    p.hero.effects = effects;
                    p.hero.fly_until = if effects.flying { f64::INFINITY } else { 0.0 };
                    p.hero.show_mounted(effects.mounted, now, &self.world);
                    p.hero.mount_speed = effects.mount_speed;
                }
            }
            Down::Infamy { id, infamy } => {
                if let Some((hero, _)) = o.actor_mut(id, &mut self.hero, &mut self.model) {
                    hero.infamy = infamy;
                }
            }
            Down::Appear {
                title,
                flower_mark,
                id,
                name,
                role,
                profession,
                level,
                look,
                face,
                flag,
                spouse,
                at,
                gesture,
                dead,
                effects,
                infamy,
            } => {
                o.peers.retain(|p| p.id != id);
                let Some(mut model) = model(&self.db, look) else {
                    return;
                };
                let mut hero = Hero::unplaced(Profession(profession), level);
                hero.blink(&self.world, Vec2::from_array(at), 0.0);
                hero.remote = true;
                hero.body = look.body;
                hero.effects = effects;
                hero.infamy = infamy;
                hero.spouse = spouse.clone();
                if effects.flying {
                    hero.already_flying();
                }
                hero.mounted = effects.mounted || look.mount.is_some();
                hero.mount_speed = effects.mount_speed;
                hero.name = role.tagged(&name);
                if dead {
                    // Long dead: lying, or a ghost already.
                    hero.die(now - 2.0 * GHOST_MS);
                    if look.is_ghost() {
                        hero.haunt(now);
                    }
                } else if gesture != 0 {
                    hero.gesture(gesture, now, &self.db, &mut model);
                }
                if let Some(mark) = flower_mark.filter(|_| !dead && !effects.invisible) {
                    let charm = crate::ui::gifts::charm(mark);
                    self.hit_fx.push((o.role(id), charm.into(), now));
                }
                o.peers.push(Peer {
                    title,
                    flower_mark,
                    id,
                    name,
                    face,
                    flag,
                    spouse,
                    hero,
                    model,
                    hull: role::Hull::default(),
                    bubble: None,
                    numbers: Vec::new(),
                    struck_at: f64::NEG_INFINITY,
                    strikes_at: f64::NEG_INFINITY,
                });
            }
            Down::GuardChase { id, on } => {
                if on {
                    o.chasers.insert(id);
                } else {
                    o.chasers.remove(&id);
                }
            }
            Down::MonsterAttack { id, target, ms } => {
                let Some(i) = o.monster(id) else { return };
                let target = match target {
                    net::Target::Hero(hero) => o.actor_pos(hero, self.hero.pos),
                    net::Target::Monster(m) => o.monsters.get(&m).map(|&m| self.monsters[m].pos),
                };
                let Some(target) = target else {
                    return;
                };
                // What it takes the server says when it lands.
                self.monsters[i].strike(now, target, ms, &self.vfs, &self.db);
            }
            Down::Marked {
                id,
                kind,
                blow,
                age,
                at,
                toward,
            } => {
                let kind = self.kinds.get(&kind);
                let Some(&blow) = kind.and_then(|k| k.blows.get(blow)) else {
                    return;
                };
                let (at, toward) = (Vec2::from_array(at), Vec2::from_array(toward));
                let aim = match blow.area {
                    data::Area::Circle { .. } => at,
                    _ => at + toward,
                };
                let aim = self.world.point_at(aim);
                let left = blow.warn.saturating_sub(age);
                if blow.hall.is_none()
                    && left > 0
                    && let Some(i) = o.monster(id)
                {
                    let m = &mut self.monsters[i];
                    m.strike(now, aim, left as f32, &self.vfs, &self.db);
                    if m.kind.messenger {
                        self.hit_fx
                            .push((Some(Target::Monster(i)), BOLT_CAST.into(), now));
                    }
                }
                self.marks.push(crate::reach::Mark {
                    monster: id,
                    blow,
                    at,
                    toward,
                    since: now - f64::from(age),
                    struck: age.checked_sub(blow.warn).map_or(0, |past| 1 + past / 1000),
                });
            }
            Down::Unmarked(id) => {
                let alive = o.monster(id).is_some_and(|i| self.monsters[i].alive());
                self.marks.retain(|m| {
                    m.monster != id
                        || (m.blow.hall.is_some() && alive)
                        || (m.struck > 0 && !m.blow.falls && m.blow.hall.is_none())
                });
            }
            Down::Buried { by, on, stuck } => self.dagger_in(by, on, stuck),
            Down::Flames { by, on, count } => {
                self.flames.retain(|f| (f.0, f.1) != (by, on) && now < f.3);
                let most = rules::skill::BURN_MS * f64::from(rules::skill::FLAME_BITES + 1);
                self.flames.push((by, on, count, now + most));
            }
            Down::Struck {
                id,
                by,
                damage,
                absorbed,
                harm,
                ..
            } => {
                if harm != Harm::Drain {
                    self.peer_hit(id, by, (damage, harm), absorbed, now);
                }
            }
            Down::Died(id) => {
                self.casts.retain(|c| c.replay != Some(id) || c.land <= now);
                self.combo_images.retain(|(by, ..)| *by != id);
                if let Some(p) = o.peer_mut(id) {
                    let was_alive = !p.hero.dead();
                    let (body, stance) = (p.hero.body, p.model.stance());
                    p.hero.effects = Default::default();
                    p.hero.die(now);
                    p.bubble = None;
                    if was_alive {
                        self.sound.action(&self.vfs, body, stance, 330);
                    }
                }
                if self.foe == Some(id) {
                    self.foe = None;
                }
            }
            Down::Revived(id) => {
                if let Some(p) = o.peer_mut(id) {
                    p.hero.revive(now);
                }
            }
            Down::Moved { id, at, .. } if id == o.id => {
                self.pounce_lands(Vec2::from_array(at), now);
            }
            Down::Moved { id, at, step } => {
                let Some(p) = o.peer_mut(id) else { return };
                let at = Vec2::from_array(at);
                let to = self.world.point_at(at);
                let stands = || !p.hero.is_moving() && cells_between(p.hero.pos, to) <= SAME;
                if (geo::cell(at) - p.hero.cell).abs().max_element() > LOST {
                    p.hero.teleport(&self.world, at, now);
                } else if (p.hero.dash_dest()).is_some_and(|end| end.distance(at) < DASH_OFF) {
                    p.hero.lands_on(at);
                } else if step == Step::Jump && (p.hero.jump_dest() == Some(at) || stands()) {
                    // Its jump already lands there.
                } else if step == Step::Jump {
                    p.hero.jump_to(at);
                } else if step == Step::Charge {
                    p.hero.stop_gesture(now);
                    p.hero.charge_to_point(to);
                } else {
                    p.hero.stop_gesture(now);
                    p.hero.run = step == Step::Run;
                    p.hero.walk_to_point(to);
                }
            }
            Down::JumpCut { id, at } => {
                if let Some(p) = o.peer_mut(id) {
                    p.hero.cut_jump(Vec2::from_array(at), now);
                }
            }
            Down::Looked { id, look } => {
                if let Some(p) = o.peer_mut(id) {
                    let prev_armor = p.model.armor();
                    let was_ghost = p.model.look_key().is_ghost();
                    if p.model.same_rider(&look) {
                        p.hero.show_mounted(look.mount.is_some(), now, &self.world);
                        let _ = p.hero.update_model(&mut p.model, &look, &self.db);
                    } else if let Some(model) = model(&self.db, look) {
                        p.hero.body = look.body;
                        p.hero.show_mounted(look.mount.is_some(), now, &self.world);
                        p.hero.replace_model(&mut p.model, model);
                    } else {
                        return;
                    }
                    if look.is_ghost() {
                        p.hero.haunt(now);
                    } else if !was_ghost
                        && look.armor != prev_armor
                        && let Some(flower) = rules::hero::flower_suit_of(look.armor)
                    {
                        let fx = crate::ui::gifts::suit_effect(flower);
                        self.hit_fx.push((o.role(id), fx.into(), now));
                    }
                }
            }
            Down::Acted {
                id,
                action,
                facing,
                far,
                gap,
                shot,
            } => {
                let Some(p) = o.peer_mut(id) else { return };
                let gap = f64::from(gap);
                p.hero
                    .swing(now, action, (facing, far), gap, &self.db, &mut p.model);
                p.hero.cylinder.hold(now, now + gap);
                let Some((target, [weapon, ammo])) = shot else {
                    return;
                };
                if weapon / 1000 == rules::gear::PISTOL {
                    p.hero.cylinder.fire(now, gap);
                    if ammo > 0 {
                        p.hero.cylinder = rules::gear::Cylinder::emptied(now + gap);
                    }
                }
                let knife = weapon / 1000 == rules::gear::KNIFE;
                let (art, ms) = match weapon / 1000 {
                    rules::gear::PISTOL => (self.pistol_art(ammo > 0), rules::gear::PISTOL_MS),
                    _ if knife => (self.effects.arrow(weapon, ammo), rules::skill::THROW_MS),
                    _ => (self.effects.arrow(weapon, ammo), rules::skill::DRAW_MS),
                };
                let release = now + rules::skill::hit_ms(ms, gap);
                let Some(p) = self.online.peer_mut(id) else {
                    return;
                };
                let pose = p.hero.pose(release, &mut p.model, &self.db);
                let left = !knife || (p.model.stance() == 676 && action == 402);
                let grip = p.model.weapon_grip(&pose, left);
                let origin = grip.unwrap_or(pose.feet - Vec2::Y * (pose.lift + 60.0));
                let from = p.hero.pos;
                let target = match target {
                    net::Aim::Ground(at) => crate::Aim::Ground(at.into()),
                    net::Aim::Role(net::Target::Hero(id)) if id == self.online.id => {
                        crate::Aim::Hero
                    }
                    net::Aim::Role(net::Target::Hero(id)) => crate::Aim::Role(Target::Peer(id)),
                    net::Aim::Role(net::Target::Monster(id)) => {
                        let Some(i) = self.online.monster(id) else {
                            return;
                        };
                        crate::Aim::Role(Target::Monster(i))
                    }
                    net::Aim::Me => return,
                };
                self.others_arrows.push(crate::Arrow {
                    aim: target,
                    dagger: None,
                    art,
                    from,
                    origin,
                    release,
                    launched: false,
                    knife,
                    action,
                });
            }
            Down::Gestured { id, action } => {
                if id == o.id {
                    o.sent.gesture = action;
                }
                let actor = o.actor_mut(id, &mut self.hero, &mut self.model);
                if let Some((hero, model)) = actor {
                    if action == 0 {
                        hero.stop_gesture(now);
                    } else {
                        let done = hero.gesture(action, now, &self.db, model);
                        if done && action == crate::hero::COOL {
                            self.hit_fx.push((o.role(id), "cool".into(), now));
                        }
                    }
                }
            }
            Down::Gone(id) => {
                self.casts.retain(|c| c.replay != Some(id));
                self.combo_images.retain(|(by, ..)| *by != id);
                o.peers.retain(|p| p.id != id);
                self.ui.trade_request_gone(id);
                if self.foe == Some(id) {
                    self.foe = None;
                }
            }
            Down::MonsterAppear {
                id,
                kind,
                from,
                cell,
                hp,
                life,
                facing,
            } => {
                let (from, cell) = (IVec2::from_array(from), IVec2::from_array(cell));
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].kind.life = life;
                    self.monsters[i].appear(&self.world, from, cell, hp, facing, now);
                    return;
                }
                let Some(kind) = self.kinds.get(&kind) else {
                    return;
                };
                match Monster::new(&self.vfs, &self.db, &self.world, kind, cell) {
                    Ok(mut m) => {
                        m.id = id;
                        m.kind.life = life;
                        m.appear(&self.world, from, cell, hp, facing, now);
                        o.monsters.insert(id, self.monsters.len());
                        self.monsters.push(m);
                    }
                    Err(e) => crate::fault::tell("art_missing", format!("{}: {e:#}", kind.name)),
                }
            }
            Down::MonsterSay { id, key, pick } => {
                let lines = data::try_text(&key).map_or(vec![], |s| s.lines().collect());
                if let Some(&i) = o.monsters.get(&id)
                    && self.monsters[i].alive()
                    && !lines.is_empty()
                {
                    let text = lines[pick as usize % lines.len()].to_string();
                    self.monsters[i].bubble = Some((text, now));
                }
            }
            Down::MonsterWalk { id, .. }
            | Down::MonsterRush { id, .. }
            | Down::MonsterTurn { id, .. }
            | Down::MonsterLook { id, .. }
            | Down::MonsterRest(id)
            | Down::MonsterHealed { id, .. }
            | Down::MonsterBorn { id, .. }
            | Down::MonsterGone(id) => {
                if matches!(msg, Down::MonsterBorn { .. }) {
                    o.chasers.remove(&id);
                }
                let Some(i) = o.monster(id) else { return };
                let (m, world) = (&mut self.monsters[i], &self.world);
                match msg {
                    Down::MonsterWalk { cell, .. } => m.walk_to(world, cell.into(), now),
                    Down::MonsterRush { cell, ms, leap, .. } => {
                        m.rush_to(world, cell.into(), ms, leap, now);
                    }
                    Down::MonsterTurn { facing, .. } => m.turn_to(facing),
                    Down::MonsterLook { facing, .. } => m.look_to(facing),
                    Down::MonsterRest(_) => m.rest(now, &self.vfs, &self.db),
                    Down::MonsterHealed { hp, .. } => m.hp = hp,
                    Down::MonsterBorn { cell, .. } => {
                        m.born(world, cell.into(), now, &self.vfs, &self.db);
                    }
                    _ => {
                        m.hide();
                        self.target = self.target.filter(|&t| t != i);
                    }
                }
            }
            Down::MonsterHurt {
                id,
                by,
                damage,
                dealt,
                hp,
                from,
                harm,
                fatal,
            } => {
                let Some(i) = o.monster(id) else { return };
                let mine = by == o.id;
                if harm == Harm::Drain && hp > 0 {
                    self.monsters[i].hp = hp;
                    return;
                }
                // Its last drop shows no number either.
                let damage = if harm == Harm::Drain { 0 } else { damage };
                if harm == Harm::Poison {
                    self.monsters[i].hp = hp;
                    if mine {
                        let m = &mut self.monsters[i];
                        let (color, body) = (zoomnum::POISON, m.body());
                        zoomnum::poison(&mut m.numbers, dealt, color, body, &mut self.rng, now);
                    }
                    return;
                }
                // A guard's blow, by no hero, says where it came from.
                let from = if mine || by == 0 {
                    from.map(Vec2::from_array)
                } else {
                    o.actor_pos(by, self.hero.pos)
                };
                let felt = self.monster_hurt(i, hp, from, mine, now);
                let critical = self.strikes_critically(by, net::Target::Monster(id), now);
                if mine {
                    self.monster_credit(i, (damage, critical), (hp == 0, felt), fatal, now);
                } else {
                    if critical {
                        self.monster_number(i, damage, true, now);
                    }
                    if fatal {
                        self.fatal_fx(i, hp == 0, now);
                    }
                }
            }
        }
    }

    /// Tells the server what the hero did since it last heard.
    pub(crate) fn tell_server(&mut self) {
        let said = std::mem::take(&mut self.ui.said);
        let trade = std::mem::take(&mut self.ui.trade_acts);
        self.send_item_acts();
        let o = &mut self.online;
        let ui = &mut self.ui;
        let mut out: Vec<Up> = Vec::new();
        out.extend((said.into_iter()).map(|(channel, to, body, seq)| Up::Say {
            channel,
            to,
            body,
            seq,
        }));
        out.extend((ui.pm.detail_queries.drain(..)).map(|name| Up::WhisperDetails { name }));
        out.extend((ui.pm.equip_views.drain(..)).map(|hero| Up::ViewEquip { hero }));
        out.extend(ui.team_acts.drain(..).map(Up::Team));
        out.extend((ui.marry_acts.drain(..)).map(|(from, accept)| Up::MarryReply { from, accept }));
        out.extend(ui.subclass_acts.drain(..).map(Up::Subclass));
        out.extend(ui.tree_acts.drain(..).map(Up::Tree));
        out.extend(
            (ui.npc_replies.drain(..)).map(|(option, input)| Up::NpcReply { option, input }),
        );
        out.extend(ui.arena.acts.drain(..).map(Up::Arena));
        out.extend(ui.nobility.pending.take().map(Up::Donate));
        out.extend(std::mem::take(&mut ui.nobility.opened).then_some(Up::Donors));
        out.append(&mut ui.gifts.acts);
        out.extend(ui.bank_acts.drain(..).map(Up::Bank));
        out.extend(ui.booth_acts.drain(..).map(Up::Booth));
        out.extend(ui.broadcast_acts.drain(..).map(Up::Broadcast));
        out.extend(ui.face_pick.take().map(Up::SetFace));
        out.extend(ui.flag_pick.take().map(Up::SetFlag));
        out.extend(ui.bless_ask.take().map(|(slot, stack)| Up::Bless {
            slot,
            stack: stack.into(),
        }));
        out.extend(ui.breed_ask.take().map(|(major, minor, new)| Up::Breed {
            major: (major.0, major.1.into()),
            minor: (minor.0, minor.1.into()),
            new,
        }));
        out.extend(ui.shop_acts.drain(..).map(|act| match act {
            ShopAct::Buy { npc, item } => Up::ShopBuy { npc, item },
            ShopAct::Look { item, lent } => Up::LookBuy { item, lent },
            ShopAct::Wear(part, look) => Up::Wear(part, look),
            ShopAct::Sell { npc, slot } => Up::ShopSell { npc, slot },
        }));
        for msg in out {
            o.send(msg);
        }
        for act in trade {
            o.send(match act {
                TradeAct::Reply(from, accept) => Up::TradeReply { from, accept },
                TradeAct::Offer { slot, cell } => Up::TradeOffer { slot, cell },
                TradeAct::Take(slot) => Up::TradeTake { slot },
                TradeAct::Silver(amount) => Up::TradeSilver(amount),
                TradeAct::Agree(revision) => Up::TradeAgree(revision),
                TradeAct::Cancel => Up::TradeCancel,
            });
        }
        o.sync_move(&mut self.hero, &self.world);
        let h = &self.hero;
        if h.posture() != o.sent.gesture {
            o.sent.gesture = h.posture();
            o.send(Up::Gesture(o.sent.gesture));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_this_machine_is_asked_without_tls() {
        for web in ["http://127.0.0.1:8080", "http://localhost"] {
            assert!(super::on_this_machine(web), "{web}");
        }
        for web in [
            "https://fetihoyun.com",
            "http://fetihoyun.com",
            "http://127.0.0.1.example.org",
        ] {
            assert!(!super::on_this_machine(web), "{web}");
        }
    }

    #[test]
    fn confirmed_resurrections_play_the_rank_effect_on_the_recipient() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.apply(net::Down::Entered(g.world.id), 0.);
        let (id, level) = (g.online.id, 0);
        let skill = data::get().skills["pray"].kind;
        g.apply(net::Down::SpellEffect { id, skill, level }, 50.);
        let effect = &g.ui.magics[&skill].ranks[0].art.target_effect;
        assert!(!effect.is_empty());
        assert_eq!(g.hit_fx.pop(), Some((None, effect.clone(), 50.)));
    }

    #[test]
    fn a_gust_shows_a_scroll_s_flight_on_a_map_that_has_one_only() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        let place = |map, at, scroll| net::Down::Place { map, at, scroll };
        let twin = net::MapId::by_key("twin_city").unwrap();
        let desert = net::MapId::by_key("desert_city").unwrap();
        let center = net::MapId::by_key("job_center").unwrap();
        g.apply(place(center, [51.0, 71.0], true), 0.);
        assert!(g.front.is_none());
        // Through a portal or a guide, no gust.
        g.apply(place(desert, [900.0, 640.0], false), 0.);
        assert!(g.front.is_none());
        g.apply(place(twin, [310.0, 277.0], false), 0.);
        g.apply(place(desert, [900.0, 640.0], true), 0.);
        assert!(g.front.take().is_some());
        g.apply(place(desert, [902.0, 640.0], false), 0.);
        assert!(g.front.is_none());
        g.apply(place(desert, [499.0, 650.0], true), 0.);
        assert_eq!(g.front.as_ref().unwrap().sweep(440.), [1.0, 0.0]);
        assert!(!g.front.as_mut().unwrap().update(1500., 9));
        g.apply(place(twin, [310.0, 277.0], true), 0.);
        assert!(g.front.as_ref().unwrap().gust == crate::air::Gust::Dragon);
        g.apply(place(center, [51.0, 71.0], true), 0.);
        assert!(g.front.is_none());
    }

    #[test]
    fn a_targeted_miss_survives_the_cast_ending() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.apply(
            net::Down::Miss {
                by: 2,
                skill: skill::TOXIC_FOG,
                level: 0,
                aim: net::Aim::Role(net::Target::Hero(g.online.id)),
            },
            400.,
        );
        let shown =
            |(target, name, _): &(Option<_>, String, _)| target.is_none() && name == "poisonmiss";
        assert!(g.hit_fx.iter().any(shown));
    }

    #[test]
    fn a_dodge_faces_the_attacker_without_interrupting_a_swing() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        let dodge = net::Down::Dodged {
            id: g.online.id,
            facing: 45.,
        };
        g.apply(dodge.clone(), 100.);
        let pose = g.hero.pose(100., &mut g.model, &g.db);
        assert_eq!((pose.action, pose.facing_deg), (310, 45.));
        assert!(g.hero_numbers.is_empty());
        g.hero.play(200., 401, 90., &g.db, &mut g.model);
        g.apply(dodge, 210.);
        let pose = g.hero.pose(210., &mut g.model, &g.db);
        assert_eq!((pose.action, pose.facing_deg), (401, 90.));
    }

    #[test]
    fn healing_numbers_are_green_and_skip_overheal() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        let id = g.online.id;
        for (by, amount) in [(id, 17), (id + 1, 23), (id, 0)] {
            g.apply_skill_impact(id, by, None, net::SkillImpact::Heal(amount), 400.);
        }
        assert_eq!(g.hero_numbers.len(), 2);
        assert_eq!(g.hero_numbers[0].color, crate::zoomnum::HEAL);
        assert_eq!(g.hero_numbers[1].value, 23);
    }

    #[test]
    fn player_targets_share_spell_geometry_and_status_effects() {
        use crate::{Aim, Poison, Target, test_game};
        let Some(mut game) = test_game() else { return };
        let origin = game.hero.cell;
        let cell = origin + IVec2::new(5, 0);
        let pos = game.world.cell_to_world(cell);
        game.apply(Down::Entered(game.world.id), 0.0);
        game.apply(
            Down::Appear {
                title: 0,
                flower_mark: None,
                id: 2,
                name: "Rival".into(),
                role: net::Role::Player,
                profession: 10,
                level: 1,
                look: game.hero_look(),
                face: 0,
                flag: None,
                spouse: None,
                at: cell.as_vec2().to_array(),
                gesture: 0,
                dead: false,
                effects: Default::default(),
                infamy: Default::default(),
            },
            0.0,
        );
        let before = (game.hero.hp, game.hero.mp);
        game.apply(
            Down::Cast {
                by: 2,
                skill: 1120,
                level: 0,
                aim: net::Aim::Ground(origin.as_vec2().to_array()),
            },
            0.0,
        );
        let cast = game.casts.last().unwrap();
        assert_eq!(cast.replay, Some(2));
        assert_eq!(cast.from, pos);
        assert!(matches!(cast.aim, Aim::Ground(at) if at == origin.as_vec2()));
        game.spells_land(2000.0);
        assert_eq!((game.hero.hp, game.hero.mp), before);
        game.online.peers[0].hull = vec![[
            pos - Vec2::splat(10.0),
            pos + Vec2::new(10.0, -10.0),
            pos + Vec2::Y * 20.0,
        ]]
        .into();
        assert!(!game.aim_spell(1000, pos, 0.0));
        game.world.id = net::MapId::by_key("phoenix_castle").unwrap();
        assert!(
            !game.aim_spell(1000, pos, 0.0),
            "capture mode spares a white name"
        );
        game.hero.pk_mode = net::PkMode::Pk;
        assert!(game.aim_spell(1000, pos, 0.0));
        assert!(matches!(
            game.spell,
            Some((1000, Aim::Role(Target::Peer(2))))
        ));
        let (rival, from, to) = (Target::Peer(2), origin.as_vec2(), cell.as_vec2());
        assert!(game.in_fan(from, to, 6, 45.0).contains(&rival));
        assert!(!game.in_fan(from, to, 4, 45.0).contains(&rival));
        let line = game.in_line(from, to, 6.0, 1.5);
        assert!(line.iter().any(|&(t, _)| t == rival));
        assert!(game.around(to, 1, 28, None).contains(&rival));

        game.apply(
            Down::Entered(net::MapId::by_key("phoenix_castle").unwrap()),
            0.0,
        );
        // What spells do to the hero the server says, not the spells.
        game.hero.hp = 12;
        let impact = |impact| Down::SkillImpact {
            by: 2,
            id: 1,
            spell: None,
            impact,
        };
        game.apply(impact(SkillImpact::Damage(7)), 3200.0);
        assert_eq!(game.hero.hp, 12);
        game.apply(
            Down::Struck {
                id: 1,
                by: net::Target::Hero(2),
                damage: 7,
                absorbed: 0,
                hp: 5,
                harm: Harm::Blow,
            },
            3200.0,
        );
        assert_eq!(game.hero.hp, 5);
        let mut status = rules::status::Status {
            poison: Some(Poison {
                share: 100,
                every: 3000.0,
                next: 3000.0,
                left: 2,
            }),
            ..Default::default()
        };
        status.cooldowns.push((1000, 5000.0));
        game.apply(Down::Status(Box::new(status)), 1000.0);
        assert_eq!(game.status.poison.map(|p| p.next), Some(4000.0));
        assert_eq!(game.cooldowns.get(&1000), Some(&6000.0));
        game.apply(
            Down::Vitals {
                hp: 15,
                mp: 3,
                level: 2,
                exp: 9,
            },
            3300.0,
        );
        assert_eq!(
            (game.hero.hp, game.hero.mp, game.hero.level, game.hero.exp),
            (15, 3, 2, 9)
        );
        game.apply(Down::Died(1), 3400.0);
        assert!(game.hero.dead());
    }

    use super::*;

    #[test]
    fn monster_credit_follows_the_confirmed_hit_and_killer() {
        let Some(mut game) = crate::test_game_on(crate::test_server(Vec::new(), false)) else {
            return;
        };
        game.apply(Down::Entered(game.world.id), 0.0);
        game.apply(
            Down::MonsterAppear {
                id: 10,
                kind: "pheasant".into(),
                from: game.hero.cell.to_array(),
                cell: game.hero.cell.to_array(),
                hp: 8,
                life: 8,
                facing: 0.0,
            },
            0.0,
        );
        let hurt = |by, damage, dealt, hp, from| Down::MonsterHurt {
            id: 10,
            by,
            damage,
            dealt,
            hp,
            from,
            harm: Harm::Blow,
            fatal: false,
        };
        let mine = game.online.id;
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (8, 0, 0));
        game.apply(hurt(mine, 5, 5, 3, None), 20.0);
        // What it earned comes with the hero's numbers.
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (3, 0, 0));
        let facing =
            |game: &mut Game, now| game.monsters[0].pose(now, &game.vfs, &game.db).facing_deg;
        let before = facing(&mut game, 20.0);
        // It turns only toward a blow that says where it came from.
        let from = game.monsters[0].pos + Vec2::new(64.0, 0.0);
        for (from, faces) in [(None, before), (Some(from), role::facing(Vec2::X))] {
            game.apply(hurt(mine, 1, 1, 2, from.map(|p| p.to_array())), 25.0);
            assert_eq!(facing(&mut game, 25.0), faces);
        }
        game.apply(hurt(mine + 1, 99, 3, 0, None), 30.0);
        assert_eq!((game.monsters[0].hp, game.hunted), (0, 0));

        game.apply(
            Down::MonsterBorn {
                id: 10,
                cell: game.hero.cell.to_array(),
            },
            8000.0,
        );
        let life = game.monsters[0].hp;
        game.apply(hurt(mine, 999, life, 0, None), 8020.0);
        assert_eq!(game.hunted, 1);
    }
}
