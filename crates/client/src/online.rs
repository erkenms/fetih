//! Playing on a server: the connection, the other heroes, and the server's monsters.

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use anyhow::{Result, bail};
use glam::{IVec2, Vec2};
use net::{Down, SkillImpact, Step, Up};
use tq::Vfs;

use crate::Game;
use crate::GroundItem;
use crate::hero::GHOST_MS;
use crate::hero::{Hero, Profession};
use crate::monster::Monster;
use crate::role::{self, Model, RoleDb};
use crate::ui::{ItemAct, ShopAct, TradeAct};
use crate::world::World;
use crate::zoomnum::{self, ZoomNum};

/// A hero this far from where the server says it went is put there rather than walked.
const LOST: i32 = 20;
/// The messengers' spells in `MagicEffect.ini`.
const BOLT_CAST: &str = "Intone-1";
const BOLT: &str = "Thunder-2";
const BOLT_SOUND: &str = "sound/thunder.wav";
/// `CRole::CtrlAction` keeps a Fatal Strike's still this long.
const KO_IMAGE_MS: f64 = 5000.0;
const PING_MS: f64 = 2000.0;

pub struct Online {
    stream: TcpStream,
    inbox: Receiver<Down>,
    pub id: u32,
    /// What the server lets this account do: the developer panel is for game masters.
    pub role: net::Role,
    /// The map the server last said it speaks of; what it says of roles elsewhere is stale.
    entered: Option<net::MapId>,
    pub cells: HashMap<net::MapId, HashMap<net::Cell, bool>>,
    pub peers: Vec<Peer>,
    pub npcs: Vec<Npc>,
    pub steeds: Vec<Steed>,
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
    /// The last round trip in ms.
    pub ping: Option<u32>,
}

impl Drop for Online {
    fn drop(&mut self) {
        // The reader thread holds a clone of the socket.
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

/// What the server last heard of the hero.
#[derive(Default)]
struct Sent {
    speed_preview: bool,
    cell: IVec2,
    gesture: u32,
}

/// Another hero.
pub struct Peer {
    pub donated: u64,
    pub flower_mark: Option<net::FlowerMark>,
    pub id: u32,
    pub name: String,
    pub face: u16,
    pub spouse: Option<String>,
    pub hero: Hero,
    pub model: Model,
    /// Its triangles as last drawn, in world pixels, for the mouse.
    pub hull: role::Hull,
    pub bubble: Option<(String, f64)>,
    /// What it took, over its head.
    pub numbers: Vec<ZoomNum>,
    /// One-shot effects on it, from when.
    pub fx: Vec<(&'static str, f64)>,
    /// Soul Shackle holds it until then.
    pub shackled: f64,
}

/// `C3DTaskNpc::Draw`: 33 ms (`0x21`) per frame.
const NPC_FRAME_MS: f64 = 33.0;
const NPC_GREET_HOLD_MS: f64 = 1000.0;

/// A parked steed sitting or charging on the map.
pub struct Steed {
    pub owner: u32,
    pub name: String,
    pub cell: IVec2,
    pub pos: Vec2,
    pub facing: f32,
    pub visual_facing: f32,
    pub sitting: bool,
    pub charging: bool,
    pub state_at: f64,
    /// Outgoing clip `(action, frame)` cross-faded smoothly into the new state.
    pub prev_action: Option<(u32, f32)>,
    pub blend_ms: f64,
    /// Expressive transition pitch impulse (`+` = rear up, `-` = dip/brake).
    pub pitch_impulse: f32,
    pub move_from: Vec2,
    pub move_to: Vec2,
    pub move_start: f64,
    pub move_ms: f32,
    /// Ground heights where a jump left and lands, and its peak.
    pub jump: Option<[f32; 3]>,
    pub last_dust: f64,
    pub model: Model,
}

const STEED_FRAME_MS: f64 = 33.0;
const STEED_BLEND_MS: f64 = 320.0;
const STEED_TURN_DEG_MS: f32 = 0.42;

impl Steed {
    pub fn spawn(
        vfs: &Vfs,
        db: &RoleDb,
        world: &World,
        owner: u32,
        name: String,
        mount: u32,
        cell: IVec2,
        facing: f32,
        sitting: bool,
        now: f64,
    ) -> Option<Self> {
        let model = Model::steed(vfs, db, mount).ok()?;
        let pos = world.cell_to_world(cell);
        Some(Self {
            owner,
            name,
            cell,
            pos,
            facing,
            visual_facing: facing,
            sitting,
            charging: false,
            state_at: now,
            prev_action: None,
            blend_ms: STEED_BLEND_MS,
            pitch_impulse: 0.0,
            move_from: pos,
            move_to: pos,
            move_start: now,
            move_ms: 0.0,
            jump: None,
            last_dust: now,
            model,
        })
    }

    pub fn current_action(&self) -> u32 {
        if self.jump.is_some() {
            crate::hero::JUMP
        } else if self.charging {
            713
        } else if self.sitting {
            250
        } else {
            100
        }
    }

    pub fn begin_transition(
        &mut self,
        sitting: bool,
        charging: bool,
        now: f64,
        pitch: f32,
        blend_ms: f64,
    ) {
        self.leave_clip(now, pitch, blend_ms);
        self.sitting = sitting;
        self.charging = charging;
    }

    /// Fades out what it plays now over `blend_ms`, for what it does next.
    fn leave_clip(&mut self, now: f64, pitch: f32, blend_ms: f64) {
        let frame = if self.jump.is_some() {
            f32::MAX
        } else {
            ((now - self.state_at).max(0.0) / STEED_FRAME_MS) as f32
        };
        self.prev_action = Some((self.current_action(), frame));
        self.blend_ms = blend_ms;
        self.pitch_impulse = pitch;
        self.state_at = now;
    }

    pub fn start_sit_from_stand(&mut self, now: f64) {
        self.prev_action = Some((100, 0.0));
        self.blend_ms = 380.0;
        self.pitch_impulse = -6.0;
        self.sitting = true;
        self.charging = false;
        self.state_at = now;
    }

    pub fn update(&mut self, now: f64, dt_ms: f32) {
        if self.move_ms > 0.0 {
            let t = self.move_t(now);
            self.pos = self.move_from.lerp(self.move_to, t);
            if t >= 1.0 {
                self.move_ms = 0.0;
                if self.jump.is_some() {
                    self.leave_clip(now, 0.0, f64::from(role::FADE_MS));
                    self.jump = None;
                }
            }
        }
        let delta = (self.facing - self.visual_facing + 540.0).rem_euclid(360.0) - 180.0;
        let step = (dt_ms * STEED_TURN_DEG_MS).max(0.0);
        if delta.abs() <= step {
            self.visual_facing = self.facing;
        } else {
            self.visual_facing = (self.visual_facing + delta.signum() * step).rem_euclid(360.0);
        }
    }

    fn move_t(&self, now: f64) -> f32 {
        ((now - self.move_start) / f64::from(self.move_ms.max(1.0))).clamp(0.0, 1.0) as f32
    }

    /// Moves to `target` over `ms`, leaping there when `jump`, as a hero's jump arcs.
    pub fn go(&mut self, world: &World, target: IVec2, ms: u32, jump: bool, now: f64) {
        if target != self.cell {
            self.facing = rules::geo::facing(self.cell, target);
        }
        let to = world.cell_to_world(target);
        if jump {
            self.leave_clip(now, 0.0, f64::from(role::FADE_INTO_ACTION_MS));
        }
        self.jump = jump.then(|| {
            let h = |c| world.stacked(c) as f32;
            let peak =
                (h(world.highest(self.cell, target)) + self.pos.distance(to) / 3.0).trunc() + 20.0;
            [h(self.cell), h(target), peak]
        });
        self.cell = target;
        self.move_from = self.pos;
        self.move_to = to;
        self.move_start = now;
        self.move_ms = ms as f32;
    }

    pub fn bubble_world_pos(&self, world: &World) -> Vec2 {
        let ground = world.stacked(self.cell) as f32;
        let height = if self.sitting { 136.0 } else { 160.0 };
        self.pos - Vec2::new(0.0, ground + height)
    }

    pub fn pose(&mut self, now: f64, world: &World, vfs: &Vfs, db: &RoleDb) -> role::Pose {
        let action = self.current_action();
        let frames = self.model.frames(vfs, db, action).max(1) as f32;
        let elapsed = (now - self.state_at).max(0.0);
        let frame = if self.jump.is_some() {
            (self.move_t(now) * frames).min(frames - 1.0)
        } else if action == 250 {
            ((elapsed / STEED_FRAME_MS) as f32).min(frames - 1.0)
        } else {
            ((elapsed / STEED_FRAME_MS) as f32) % frames
        };
        let mount_blend = self.prev_action.and_then(|(pa, pf)| {
            let t = (elapsed / self.blend_ms).clamp(0.0, 1.0) as f32;
            if t >= 1.0 {
                return None;
            }
            let pf_max = self.model.frames(vfs, db, pa).max(1) as f32;
            let smooth = t * t * (3.0 - 2.0 * t);
            let f_clamped = if matches!(pa, 250 | crate::hero::JUMP) {
                pf.min(pf_max - 1.0)
            } else {
                pf % pf_max
            };
            Some((pa, f_clamped, 1.0 - smooth))
        });
        let pitch_t = (elapsed / self.blend_ms).clamp(0.0, 1.0) as f32;
        let horse_pitch = if pitch_t < 1.0 && self.pitch_impulse.abs() > 0.01 {
            self.pitch_impulse * (std::f32::consts::PI * pitch_t).sin() * (1.0 - pitch_t * 0.4)
        } else {
            0.0
        };
        let ground = world.stacked(self.cell) as f32;
        let lift = match self.jump {
            Some([start, end, peak]) => {
                let t = self.move_t(now);
                if t <= 0.5 {
                    start + (peak - start) * (std::f32::consts::PI * t).sin()
                } else {
                    end + (peak - end) * (std::f32::consts::PI * (1.0 - t)).sin()
                }
            }
            None => ground,
        };
        let mount_offset = (horse_pitch.abs() > 0.01).then_some(role::MountOffset {
            horse_pitch,
            ..Default::default()
        });
        role::Pose {
            action,
            frame,
            facing_deg: self.visual_facing,
            feet: self.pos,
            lift,
            ground: ground.min(lift),
            scale: role::ROLE_SCALE,
            r_weapon_scale: 1.0,
            upper: None,
            mount: None,
            mount_blend,
            body_tilt: None,
            mount_offset,
            fade: None,
        }
    }
}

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

    #[allow(clippy::too_many_arguments)]
    pub fn load(
        vfs: &Vfs,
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
        let Ok(mut model) = Model::npc(vfs, db, look) else {
            eprintln!("failed to load NPC {id} ({name}) look {look}");
            return None;
        };
        model.frames(vfs, db, 100);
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
        let pose = role::Pose {
            feet: pos,
            lift: 0.0,
            ground,
            facing_deg: f32::from(dir) * 45.0,
            action: 100,
            frame: 0.0,
            scale: role::ROLE_SCALE * scale,
            r_weapon_scale: 1.0,
            upper: None,
            mount: None,
            mount_blend: None,
            body_tilt: None,
            mount_offset: None,
            fade: None,
        };
        let mut verts = Vec::new();
        let mut idx = Vec::new();
        let mut batches = Vec::new();
        model.build(
            &pose,
            &crate::gfx::Graphics {
                smoothing: 0,
                ..Default::default()
            },
            &mut verts,
            &mut idx,
            &mut batches,
        );
        let height = verts
            .iter()
            .map(|v| pos.y - ground - v.pos[1])
            .fold(80.0f32, f32::max);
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
            fix_dir: db.npc_fix_dir(look),
            shadow_at: None,
            turning: None,
            greet_facing: None,
            greet_hold_until: 0.0,
            rng: u64::from(id) ^ 0x9e37_79b9_7f4a_7c15,
            editor: false,
            booth: None,
            booth_sign: None,
            hawk_at: -15_000.0,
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
        let board = self.pos + Vec2::new(-25.0, -100.0 - self.ground);
        let on_board = self.booth.is_some()
            && p.cmpge(board).all()
            && p.cmplt(board + Vec2::splat(64.0)).all();
        match (self.hull.reach(p), carpet) {
            (Some(a), Some(b)) => Some(a || b),
            (None, None) => on_board.then_some(false),
            (a, b) => a.or(b),
        }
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

    pub fn pose(&mut self, now: f64, vfs: &Vfs, db: &RoleDb) -> role::Pose {
        if let Some(at) = self.shadow_at
            && now - at >= crate::skill::SHADOW_CHANGE_MS
            && let Some(next) = self.turning.take()
        {
            *self = *next;
        }
        if self.action_start < 0.0 {
            self.action_start = now;
        }
        let frames = self.model.frames(vfs, db, self.action).max(1);
        let elapsed = (now - self.action_start).max(0.0);
        let frame = if elapsed >= f64::from(frames) * NPC_FRAME_MS {
            self.action_start = now;
            if self.action == role::NPC_STANDBY {
                // `C3DTaskNpc::Draw`: 1-in-30 chance to play `RestMotion` after `StandByMotion`.
                if self.next_rand() % 30 == 15 && self.model.has_clip(role::NPC_REST) {
                    self.action = role::NPC_REST;
                }
            } else {
                if self.action == role::NPC_BLAZE {
                    self.greet_hold_until = now + NPC_GREET_HOLD_MS;
                }
                self.action = role::NPC_STANDBY;
            }
            0.0
        } else {
            ((elapsed / NPC_FRAME_MS) as u32).min(frames - 1) as f32
        };
        if self.action != role::NPC_BLAZE && now >= self.greet_hold_until {
            self.greet_facing = None;
        }
        let facing_deg = self.greet_facing.unwrap_or(f32::from(self.dir) * 45.0);
        role::Pose {
            feet: self.pos,
            lift: 0.0,
            ground: self.ground,
            facing_deg,
            action: self.action,
            frame,
            scale: role::ROLE_SCALE * self.scale,
            r_weapon_scale: 1.0,
            upper: None,
            mount: None,
            mount_blend: None,
            body_tilt: None,
            mount_offset: None,
            fade: None,
        }
    }
}

/// A look whose model loads, the naked hero's if `look`'s won't.
pub(crate) fn model(vfs: &Vfs, db: &RoleDb, look: net::Look) -> Option<Model> {
    let naked = rules::hero::look(&rules::gear::Inventory::default(), look.body, 0);
    Model::load(vfs, db, &look)
        .or_else(|_| Model::load(vfs, db, &naked))
        .ok()
}

/// A hero the server welcomed: the connection, the hero as kept, and the server's clock.
pub type Entered = (Online, net::Hero, u64);

/// A logged-in connection that has yet to choose or make a hero.
pub struct Lobby {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
    pub heroes: Vec<Option<net::Brief>>,
    pub slots: u32,
}

impl Lobby {
    /// Plays the account's hero `name`, or gives back why the server would not.
    pub fn enter(self, name: &str) -> Result<std::result::Result<Entered, (Self, String)>> {
        self.choose(Up::Enter { name: name.into() })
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
            &mut self.stream,
            &Up::SwapPlatforms(a as u8, b as u8),
        )?)
    }

    fn choose(mut self, msg: Up) -> Result<std::result::Result<Entered, (Self, String)>> {
        net::send(&mut self.stream, &msg)?;
        Ok(match net::recv(&mut self.reader)? {
            Down::Welcome { id, hero, now_ms } => {
                let online = Online::welcomed(self.stream, self.reader, id, &hero);
                Ok((online, *hero, now_ms))
            }
            Down::Refused(why) => Err((self, why)),
            other => bail!("server said {other:?} to {msg:?}"),
        })
    }
}

/// The website's answer to a password: a ticket for the game server, and with `remember` a
/// login that stands in for the password for 90 days.
pub fn ticket(
    web: &str,
    email: &str,
    password: &str,
    remember: bool,
) -> Result<(String, Option<String>)> {
    let remember = if remember { "on" } else { "" };
    let reply = post(
        web,
        "ticket",
        &[
            ("email", email),
            ("password", password),
            ("remember", remember),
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

/// Ends a remembered login.
pub fn forget(web: &str, session: &str) -> Result<()> {
    post(web, "forget", &[("session", session)]).map(drop)
}

/// The website alone sees the password; what went wrong comes back as a key of `text.toml`.
fn post(web: &str, path: &str, form: &[(&str, &str)]) -> Result<String> {
    match ureq::post(&format!("{web}/{path}")).send_form(form) {
        Ok(reply) => Ok(reply.into_string()?),
        Err(ureq::Error::Status(_, reply)) => bail!("{}", reply.into_string()?),
        Err(e) => {
            eprintln!("reaching {web}: {e}");
            bail!("cant_connect")
        }
    }
}

impl Online {
    #[cfg(test)]
    pub fn knows_monster(&self, id: u32) -> bool {
        self.monsters.contains_key(&id)
    }

    /// Logs in with a ticket from [`ticket`].
    pub fn login(addr: &str, ticket: &str) -> Result<Lobby> {
        let addr = if addr.contains(':') {
            addr.to_string()
        } else {
            format!("{addr}:{}", net::PORT)
        };
        let mut stream = TcpStream::connect(&addr).map_err(|e| {
            eprintln!("connecting to {addr}: {e}");
            anyhow::anyhow!("cant_connect")
        })?;
        stream.set_nodelay(true)?;
        net::send(
            &mut stream,
            &Up::Login {
                ticket: ticket.into(),
            },
        )?;
        let mut reader = BufReader::new(stream.try_clone()?);
        Ok(match net::recv(&mut reader)? {
            Down::Roster { heroes, slots } => Lobby {
                stream,
                reader,
                heroes,
                slots,
            },
            Down::Refused(why) => bail!("{why}"),
            other => bail!("{addr} said {other:?} before the roster"),
        })
    }

    fn welcomed(
        stream: TcpStream,
        mut reader: BufReader<TcpStream>,
        id: u32,
        hero: &net::Hero,
    ) -> Self {
        let (tx, inbox) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(msg) = net::recv(&mut reader) {
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        let sent = Sent {
            cell: IVec2::from_array(hero.cell),
            ..Sent::default()
        };
        Self {
            stream,
            inbox,
            id,
            role: hero.role,
            entered: None,
            cells: HashMap::new(),
            peers: Vec::new(),
            npcs: Vec::new(),
            steeds: Vec::new(),
            edit_npcs: Vec::new(),
            spawns: Vec::new(),
            edit_portals: Vec::new(),
            revive: None,
            monsters: HashMap::new(),
            chasers: HashSet::new(),
            sent,
            pinged: None,
            waiting: false,
            ping: None,
        }
    }

    fn send(&mut self, msg: Up) {
        // A broken connection shows as the reader's end.
        let _ = net::send(&mut self.stream, &msg).and_then(|()| self.stream.flush());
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
            self.sent.cell = to;
            return;
        }
        let (to, step) = match h.jump_dest() {
            Some(to) => (to, Step::Jump),
            None if h.charging() => (h.cell, Step::Charge),
            None => (
                h.cell,
                if !h.dead() && h.run && (!h.mounted || h.vigor > 0) && h.defensive_stance.is_none()
                {
                    Step::Run
                } else {
                    Step::Walk
                },
            ),
        };
        // The server turns back a step onto a cell no one stands on; wait for the next.
        if to != self.sent.cell && world.walkable(to) {
            h.spend_vigor(step, (to - self.sent.cell).abs().max_element() as u32);
            self.sent.cell = to;
            self.send(Up::Move {
                cell: to.to_array(),
                step,
            });
        }
    }

    pub fn peer_mut(&mut self, id: u32) -> Option<&mut Peer> {
        self.peers.iter_mut().find(|p| p.id == id)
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
        .min_by(|a, b| {
            pos(a.1)
                .distance_squared(p)
                .total_cmp(&pos(b.1).distance_squared(p))
        })
        .map(|(i, _)| i)
}

impl Game {
    /// Forgets the roles of the map left; what the server says of the next one follows.
    pub(crate) fn left_map(&mut self) {
        let o = &mut self.online;
        o.entered = None;
        o.peers.clear();
        o.npcs.clear();
        o.edit_npcs.clear();
        o.spawns.clear();
        o.edit_portals.clear();
        o.revive = None;
        o.monsters.clear();
        o.chasers.clear();
        self.ui.close_npc_dialog();
        self.ui.close_shop();
        self.ui.close_face();
        self.ui.booth_ask = None;
        o.sent.cell = self.hero.cell;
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
        self.online.sent.cell = cell;
        self.send(Up::Portal {
            map,
            cell: cell.to_array(),
        });
    }

    /// Asks the server to put the hero where the developer panel did.
    pub(crate) fn send_teleport(&mut self) {
        let (map, cell) = (self.world.id, self.hero.cell);
        self.online.sent.cell = cell;
        self.send_command(net::Command::Teleport {
            map,
            cell: cell.to_array(),
        });
    }

    /// A game master's order.
    pub(crate) fn send_command(&mut self, command: net::Command) {
        self.send(Up::Command(command));
    }

    /// Asks the server to make the hero this, as a game master may.
    pub(crate) fn send_become(
        &mut self,
        profession: u8,
        level: u32,
        exp: u64,
        hp: u32,
        mp: u32,
        xp: u32,
    ) {
        self.send_command(net::Command::Become {
            profession,
            level,
            exp,
            hp,
            mp,
            xp,
        });
    }

    /// The hero as it is, for a script to change one thing of it.
    pub(crate) fn become_as_is(&mut self) -> (u8, u32, u64, u32, u32, u32) {
        let h = &self.hero;
        (h.profession.0, h.level, h.exp, h.hp, h.mp, h.xp)
    }

    pub(crate) fn fatal_attack(&mut self, id: u32, cell: IVec2, facing: f32, now: f64) {
        if id == self.online.id {
            self.online.sent.cell = cell;
        }
        let Some((hero, model)) = self.online.actor_mut(id, &mut self.hero, &mut self.model) else {
            return;
        };
        hero.blink(&self.world, cell, now);
        hero.fatal_attack(now, facing);
        // `CRole::CtrlAction` leaves a still of a random frame of 915–917 where the hero lands,
        // three at most (`CPlayer::AddImage`).
        let seed = (now.to_bits() >> 12).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let action = 915 + (seed % 3) as u32;
        if model.clip(&self.vfs, &self.db, action).is_some() {
            let frames = model.frames(&self.vfs, &self.db, action);
            let mut pose = hero.pose(now, model, &self.vfs, &self.db);
            (pose.action, pose.frame) = (action, ((seed >> 8) % u64::from(frames.max(1))) as f32);
            if self
                .combo_images
                .iter()
                .filter(|c| c.0 == id && c.4)
                .count()
                >= 3
                && let Some(oldest) = self.combo_images.iter().position(|c| c.0 == id && c.4)
            {
                self.combo_images.remove(oldest);
            }
            self.combo_images.push((id, pose, now, KO_IMAGE_MS, true));
        }
    }

    /// What the hero did with its things, in order.
    fn send_item_acts(&mut self) {
        for act in self.ui.item_acts.drain(..) {
            self.online.send(match act {
                ItemAct::Swap { from, to } => Up::Swap { from, to },
                ItemAct::PlaceGear { spot, pos } => Up::PlaceGear { spot, pos },
                ItemAct::Use(spot) => Up::Use(spot),
                ItemAct::WearAlt(on) => Up::WearAlt(on),
            });
        }
    }

    /// The hero swings at `target`: what comes of it the server says.
    pub(crate) fn send_swing(&mut self, target: crate::Target, action: u32) {
        if let Some(target) = self.net_target(target) {
            let guards = self.meant_guards;
            self.send_synced(Up::Swing {
                target,
                action,
                guards,
            });
        }
    }

    /// The hero breaks off its jump over `cell`.
    pub(crate) fn send_cut_jump(&mut self, cell: IVec2) {
        self.send_synced(Up::CutJump(cell.to_array()));
        self.online.sent.cell = cell;
    }

    /// The hero casts `skill` at `aim`: what comes of it the server says.
    pub(crate) fn send_cast(&mut self, skill: u32, aim: net::Aim) {
        let guards = self.spell_guards;
        self.send_synced(Up::Cast { skill, aim, guards });
    }

    pub(crate) fn net_target(&self, target: crate::Target) -> Option<net::Target> {
        match target {
            crate::Target::Monster(i) => self.monsters.get(i).map(|m| net::Target::Monster(m.id)),
            crate::Target::Peer(id) => Some(net::Target::Hero(id)),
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
        for msg in said {
            self.apply(msg, now);
        }
        if self.quit {
            return;
        }
        if closed {
            eprintln!("the server closed the connection");
            self.quit = true;
            return;
        }
        let o = &mut self.online;
        if !o.waiting && o.pinged.is_none_or(|at| now - at >= PING_MS) {
            (o.pinged, o.waiting) = (Some(now), true);
            o.send(Up::Ping);
        }
        for p in &mut self.online.peers {
            p.numbers.retain(|n| !n.done(now));
            p.fx.retain(|&(name, at)| now < at + crate::hit_fx_ms(name));
            p.hero
                .update(now, &self.world, None, &self.vfs, &self.db, &mut p.model);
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
                    self.ui.chat_bubble = Some((hawk.clone(), now));
                } else if let Some(p) = self.online.peers.iter_mut().find(|p| p.id == *owner) {
                    p.bubble = Some((hawk.clone(), now));
                }
            }
        }
    }

    /// Lightning on `target`, or the hero, if a messenger's blow is what struck it.
    fn bolt(&mut self, by: net::Target, target: Option<crate::Target>, now: f64) {
        if let net::Target::Monster(by) = by
            && let Some(&i) = self.online.monsters.get(&by)
            && self.monsters[i].kind.messenger
        {
            self.hit_fx.push((target, BOLT.into(), now));
            self.sound.impact(&self.vfs, BOLT_SOUND, now);
        }
    }

    fn peer_hit(&mut self, id: u32, mine: bool, damage: u32, now: f64) {
        let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
        if let Some(p) = self.online.peer_mut(id) {
            let color = if mine { zoomnum::HERO_BLOW } else { [1.0; 3] };
            p.numbers.push(ZoomNum {
                value: damage,
                start: now,
                dx,
                color,
            });
            p.hero.flinch(now, &self.vfs, &self.db, &mut p.model);
        }
    }

    fn counter_visual(&mut self, by: u32, id: u32, now: f64) {
        let target = if id == self.online.id {
            &self.hero
        } else if let Some(p) = self.online.peers.iter().find(|p| p.id == id) {
            &p.hero
        } else {
            return;
        };
        let (cell, to) = (target.cell, target.pos);
        // CScapegoat::SetTargetPlayer places the copy one cell behind its opponent.
        let angle = (target.dir() as f32 * 45. - 45.).to_radians();
        let behind = self
            .world
            .cell_to_world(cell - Vec2::new(angle.cos(), -angle.sin()).round().as_ivec2());
        let Some((hero, model)) = self.online.actor_mut(by, &mut self.hero, &mut self.model) else {
            return;
        };
        let mut origin = hero.pose(now, model, &self.vfs, &self.db);
        origin.facing_deg = role::facing(to - origin.feet);
        let look = if self.rng.below(3) == 0 { 812 } else { 810 };
        let Ok(mut decoy) = Model::decoy(&self.vfs, &self.db, look) else {
            return;
        };
        let fall = decoy.frames(&self.vfs, &self.db, 330) as f32;
        let gone = fall + decoy.frames(&self.vfs, &self.db, 331) as f32;
        let switch = model.frames(&self.vfs, &self.db, 909) as f32;
        let strike = switch + model.frames(&self.vfs, &self.db, 910) as f32;
        let end = strike + model.frames(&self.vfs, &self.db, 401) as f32;
        let facing = role::facing(to - behind);
        self.counters.push(crate::Counter {
            by,
            start: now,
            decoy,
            origin,
            behind,
            facing,
            switch,
            strike,
            end,
            fall,
            gone,
        });
    }

    fn spell_effect(&mut self, id: u32, spell: u32, level: usize, now: f64) {
        if let Some(rank) = self.ui.magics.get(&spell).and_then(|m| m.ranks.get(level)) {
            // Breath Focus is never cast: what its caster shows, it shows here.
            let (effect, sound) = if spell == crate::skill::BREATH_FOCUS_ID {
                (&rank.art.caster_effect, &rank.art.caster_sound)
            } else {
                (&rank.art.target_effect, &rank.art.sound)
            };
            if !effect.is_empty() {
                let target = (id != self.online.id).then_some(crate::Target::Peer(id));
                self.hit_fx.push((target, effect.clone(), now));
            }
            self.sound.impact(&self.vfs, sound, now);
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
        if let Heal(value) = impact
            && value > 0
        {
            let color = if by == self.online.id {
                zoomnum::HERO_BLOW
            } else {
                [1.; 3]
            };
            let number = ZoomNum {
                value,
                start: now,
                dx: 0.,
                color,
            };
            if mine {
                self.hero_numbers.push(number);
            } else if let Some(p) = self.online.peer_mut(id) {
                p.numbers.push(number);
            }
        }
        let counter = matches!(impact, Damage(_))
            && matches!(spell, Some((crate::skill::COUNTER_KILL_ID, _)));
        if (counter
            || by != self.online.id
            || spell.is_some_and(|(id, _)| self.ui.magics.get(&id).is_some_and(|m| m.passive())))
            && !matches!(impact, Displace { .. })
            && let Some((spell, level)) = spell
        {
            self.spell_effect(id, spell, level, now);
        }
        if mine {
            if (self.hero.dead() || self.hero.hp == 0)
                && !matches!(impact, Cleanse { .. } | Displace { .. })
            {
                return;
            }
            // What it does to the hero's numbers and status the server sends on.
            if let Displace { cell, motion } = impact {
                self.online.sent.cell = IVec2::from_array(cell);
                if self.hero.hp == 0 && !self.hero.dead() {
                    self.hero
                        .teleport(&self.world, IVec2::from_array(cell), now);
                } else if !self.hero.dead() {
                    self.hero.displace(
                        IVec2::from_array(cell),
                        motion,
                        now,
                        &self.world,
                        &self.vfs,
                        &self.db,
                        &mut self.model,
                    );
                }
            }
        } else if let Some(p) = self.online.peer_mut(id) {
            match impact {
                Cleanse { shackle: true } => p.shackled = 0.0,
                Displace { cell, motion } => {
                    p.hero.displace(
                        IVec2::from_array(cell),
                        motion,
                        now,
                        &self.world,
                        &self.vfs,
                        &self.db,
                        &mut p.model,
                    );
                }
                _ => {}
            }
        }
    }

    fn apply(&mut self, msg: Down, now: f64) {
        if let Down::Place { map, cell } = msg {
            let cell = IVec2::from_array(cell);
            if map != self.world.id {
                if let Err(e) = self.change_map(map, Some(cell), now) {
                    eprintln!("the server put the hero on map {map}, which failed: {e:#}");
                }
            } else {
                let far = (cell - self.hero.cell).abs().max_element() > 40;
                self.hero.halt();
                self.hero.teleport(&self.world, cell, now);
                if far {
                    self.arrive(now);
                }
            }
            self.online.sent.cell = self.hero.cell;
            return;
        }
        let o = &mut self.online;
        match msg {
            Down::Welcome { .. } | Down::Refused(_) | Down::Roster { .. } | Down::Place { .. } => {}
            Down::Pong => {
                o.ping = Some((now - o.pinged.unwrap_or(now)).round() as u32);
                o.waiting = false;
            }
            Down::Replaced => {
                eprintln!("{} logged in elsewhere", self.hero.name);
                self.quit = true;
            }
            Down::Entered(map) => {
                let reset = o.entered.is_some();
                o.entered = Some(map);
                self.ground.clear();
                self.pickup = None;
                o.edit_npcs.clear();
                o.spawns.clear();
                o.edit_portals.clear();
                o.revive = None;
                if reset {
                    o.peers.clear();
                    o.npcs.clear();
                    o.steeds.clear();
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
            Down::BroadcastLast { from, body } => self.ui.broadcast_last(&from, &body),
            Down::NpcDialogClose => self.ui.close_npc_dialog(),
            Down::Nobility { top, rank, total } => self.ui.nobility.update(top, rank, total),
            Down::ArenaBoard(board) => self.ui.arena.board(board),
            Down::ArenaRanking {
                mode,
                page,
                total,
                rows,
            } => self.ui.arena.ranking(mode, page, total, rows),
            Down::ArenaState(state) => self.ui.arena.state(state, now),
            Down::ArenaScore(score) => self.ui.arena.score(score),
            Down::ArenaResult {
                won,
                points,
                change,
            } => self.ui.arena.result(won, points, change),
            Down::Donated(id, total) => {
                if let Some(peer) = o.peer_mut(id) {
                    peer.donated = total;
                }
            }
            Down::Gifts(gifts) => self.ui.gifts.mine = gifts,
            Down::GiftRanks { present, top } => self.ui.gifts.ranks(present, top),
            Down::FlowerMark(id, mark) => {
                if id == o.id {
                    self.ui.gifts.mark = mark;
                } else if let Some(peer) = o.peer_mut(id) {
                    peer.flower_mark = mark;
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
                    let target = (id != o.id).then_some(crate::Target::Peer(id));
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
            Down::BankUpdate(bank) => self.ui.update_bank(bank),
            Down::BankClose => self.ui.close_bank(),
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
                    if n.booth_sign.as_ref().map(|(_, h)| h.as_str())
                        != sign.as_ref().map(|(_, h)| h.as_str())
                    {
                        n.hawk_at = now - 15_000.0;
                    }
                    n.booth_sign = sign;
                }
            }
            Down::FaceOpen => self.ui.open_face(self.hero.body, self.hero.face, &self.vfs),
            Down::BlessOpen => self.ui.open_bless(),
            Down::Blessed => self.ui.blessed(now),
            Down::FaceChanged { id, face } => {
                if o.id == id {
                    self.hero.face = face;
                } else if let Some(p) = o.peer_mut(id) {
                    p.face = face;
                }
            }
            Down::HairChanged { id, hair } => {
                if o.id == id {
                    self.hero.hair = hair;
                    self.refresh_model();
                }
            }
            Down::Spouse { id, spouse } => {
                if o.id == id {
                    self.hero.spouse = spouse;
                } else if let Some(p) = o.peer_mut(id) {
                    p.hero.spouse = spouse.clone();
                    p.spouse = spouse;
                }
            }
            Down::MarryRequest { from, name } => self.ui.marry_request(from, name),
            Down::MarryRequestGone(from) => self.ui.marry_request_gone(from),
            Down::ShopOpen { npc, items } => self.ui.open_shop(npc, items, self.hero.profession),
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
                if let Some(mut npc) =
                    Npc::load(&self.vfs, &self.db, &self.world, id, name, look, dir, cell)
                {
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
                let Some(mut next) =
                    Npc::load(&self.vfs, &self.db, &self.world, id, name, look, dir, cell)
                else {
                    return;
                };
                next.key = npc.key.clone();
                let art = &self.ui.magics[&crate::skill::SHADOW_SKILL].ranks[0].art;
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
            Down::Notice(line) => self.ui.notice(line),
            Down::Revived(id) if id == o.id => self.revive(now),
            Down::TradeAsked(id) => {
                if let Some(p) = o.peers.iter().find(|p| p.id == id) {
                    let name = net::Arg::Name(p.name.clone());
                    self.ui.notice(net::Line::new("trade_asked").with(name));
                }
            }
            Down::PeerEquip(info) => {
                let inv = crate::ui::Inventory::from_stacks(&[], &info.worn, &[], false);
                let look = rules::hero::look(&inv, info.body, info.hair);
                self.peer_model = Model::load(&self.vfs, &self.db, &look)
                    .ok()
                    .map(|m| (info.id, m));
                self.ui.open_view_equip(info);
            }
            Down::TradeOpen {
                name,
                level,
                revision,
            } => self.ui.open_trade(name, level, revision),
            Down::TradeOffered {
                slot,
                stack,
                revision,
            } => self.ui.trade_offered(slot, stack, revision),
            Down::TradeSilver {
                mine,
                amount,
                revision,
            } => self.ui.trade_silver(mine, amount, revision),
            Down::TeamRoster { members, rules } => self.ui.team_roster(members, rules, o.id),
            Down::TeamRequest { from, name, invite } => self.ui.team_request(from, name, invite),
            Down::TeamRequestGone(from) => self.ui.team_request_gone(from),
            Down::TradeAgreed { mine } => self.ui.trade_agreed(mine),
            Down::TradeClosed | Down::TradeDone => self.ui.close_trade(),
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
            Down::FatalStrike { id, cell, facing } => {
                self.fatal_attack(id, IVec2::from_array(cell), facing, now)
            }
            Down::Countered { by, target } => self.counter_visual(by, target, now),
            Down::Dodged { id, .. } | Down::Blocked { id } => {
                let dodge = if let Down::Dodged { facing, .. } = msg {
                    Some(facing)
                } else {
                    let target = (id != o.id).then_some(crate::Target::Peer(id));
                    self.hit_fx.push((target, "ShieldBlock".into(), now));
                    None
                };
                if id == o.id {
                    self.hero
                        .defend(now, dodge, &self.vfs, &self.db, &mut self.model);
                } else if let Some(p) = o.peer_mut(id) {
                    p.hero.defend(now, dodge, &self.vfs, &self.db, &mut p.model);
                }
            }
            Down::Struck { id, by, damage, hp } if id == o.id => {
                self.bolt(by, None, now);
                self.struck(damage, hp, now);
            }
            Down::Died(id) if id == o.id => self.die(now),
            Down::Vitals { hp, mp, level, exp } => {
                (self.hero.hp, self.hero.mp, self.hero.level, self.hero.exp) = (hp, mp, level, exp);
            }
            Down::Status(status) => self.apply_status(&status.shifted(now), now),
            Down::Tree(tree) => self.hero.tree = tree,
            Down::Skills(skills) => {
                let skills = skills
                    .into_iter()
                    .map(|(id, level)| crate::skill::Skill { id, level })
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
            Down::Leveled { id, level } => {
                if let Some(p) = o.peer_mut(id) {
                    p.hero.level = level;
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
                    net::Aim::Role(net::Target::Hero(id)) => {
                        Some((id != o.id).then_some(crate::Target::Peer(id)))
                    }
                    net::Aim::Role(net::Target::Monster(id))
                        if skill == crate::skill::HEAVEN_BLADE_ID =>
                    {
                        o.monsters
                            .get(&id)
                            .map(|&i| Some(crate::Target::Monster(i)))
                    }
                    _ => None,
                };
                if let Some(target) = target
                    && let Some(rank) = self.ui.magics.get(&skill).and_then(|m| m.ranks.get(level))
                {
                    let name = rank
                        .art
                        .miss
                        .first()
                        .map_or("poisonmiss", |fx| fx.name.as_str());
                    self.hit_fx.push((target, name.into(), now));
                }
            }
            Down::Cast {
                by, skill, level, ..
            }
            | Down::Flight {
                by, skill, level, ..
            } => {
                let (aim, leg) = match msg {
                    Down::Cast { aim, .. } => (aim, None),
                    Down::Flight {
                        from,
                        target,
                        delay,
                        gear,
                        ..
                    } => (net::Aim::Role(target), Some((from, delay, gear))),
                    _ => unreachable!(),
                };
                use crate::{Aim, Target};
                let Some(magic) = self.ui.magics.get(&skill) else {
                    return;
                };
                let Some(rank) = magic.ranks.get(level) else {
                    return;
                };
                if (by == o.id && !magic.passive()) || o.entered != Some(self.world.id) {
                    return;
                }
                let aim = match aim {
                    net::Aim::Cell(cell) => Aim::Cell(IVec2::from_array(cell)),
                    net::Aim::Role(net::Target::Monster(id)) => {
                        let Some(&i) = o.monsters.get(&id) else {
                            return;
                        };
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
                let Some((to, _)) = aim.point(&self.world, &self.hero, &self.monsters, &o.peers)
                else {
                    return;
                };
                let art = &rank.art;
                let mut arrows = Vec::new();
                let mut start = now;
                let (from, lift, facing) = if let Some((cell, delay, gear)) = leg {
                    start += delay;
                    let from = self.world.cell_to_world(IVec2::from_array(cell));
                    if let Some([weapon, ammo]) = gear {
                        let target = aim.target().unwrap_or(Target::Peer(o.id));
                        let Some(p) = o.peer_mut(by) else { return };
                        let knife = weapon / 1000 == rules::gear::KNIFE;
                        let pose = p.hero.pose(start, &mut p.model, &self.vfs, &self.db);
                        let origin = p
                            .model
                            .weapon_grip(&pose, !knife)
                            .unwrap_or(from - Vec2::Y * (pose.lift + 60.0));
                        arrows.push(crate::Arrow {
                            target,
                            from,
                            origin,
                            art: self.effects.arrow(weapon, ammo),
                            damage: 0,
                            release: start,
                            launched: true,
                            knife,
                            action: art.action,
                        });
                    }
                    (from, 0.0, role::facing(to - from))
                } else if by == o.id {
                    let facing = if to == self.hero.pos {
                        self.hero.facing()
                    } else {
                        role::facing(to - self.hero.pos)
                    };
                    (self.hero.pos, self.hero.lift(), facing)
                } else {
                    let Some(p) = o.peer_mut(by) else { return };
                    let facing = if to == p.hero.pos {
                        p.hero.facing()
                    } else {
                        role::facing(to - p.hero.pos)
                    };
                    if matches!(
                        magic.sort,
                        crate::skill::BLADE_TEMPEST | crate::skill::DRAGON_WHIRL
                    ) {
                        let aim = self.world.world_to_cell(to);
                        let dash = self.world.dash(magic.sort, p.hero.cell, aim);
                        p.hero
                            .dash(now, to, dash, art.action, &self.vfs, &self.db, &mut p.model);
                    } else if art.action > 0 && !magic.passive() {
                        p.hero.cast(
                            now,
                            to,
                            art.action,
                            crate::skill::root_ms(skill, magic.sort, magic.represent, rank.numbers),
                            &self.vfs,
                            &self.db,
                            &mut p.model,
                        );
                    }
                    (p.hero.pos, p.hero.lift(), facing)
                };
                if magic.sort == crate::skill::TRIPLE_HIT && art.extra_command > 0.0 {
                    let Some((hero, model)) = o.actor_mut(by, &mut self.hero, &mut self.model)
                    else {
                        return;
                    };
                    hero.triple_hit(art.extra_command);
                    for beat in [0.5, 1.0] {
                        let at = now + rules::skill::BLOW_MS + (beat - 0.25) * art.extra_command;
                        let pose =
                            hero.pose(at - art.extra_command * 0.25, model, &self.vfs, &self.db);
                        self.combo_images
                            .push((by, pose, at, art.trace_lifetime, false));
                    }
                }
                if leg.is_none() {
                    self.sound.play(&self.vfs, &art.caster_sound);
                }
                let flight = if leg.is_none() && magic.represent == crate::skill::LIGHT_CHAIN {
                    0.0
                } else {
                    art.flight_ms(magic.represent, from.distance(to))
                };
                let (impact, wound) = crate::skill::impact(skill, magic.sort, rank.numbers, flight);
                let land = start + impact;
                let duration = if magic.sort == crate::skill::VORTEX {
                    f64::from(rank.times) * f64::from(rank.step_secs) * 1000.0
                } else {
                    0.0
                };
                self.casts.push(crate::Cast {
                    replay: Some(by),
                    missed: false,
                    id: skill,
                    level,
                    aim,
                    from,
                    lift,
                    facing,
                    start,
                    flight,
                    land,
                    wound: land + wound + duration,
                    front: -1.0,
                    targets: None,
                    wounded: true,
                    arrows,
                    struck: Vec::new(),
                    damage: leg.map(|_| 0),
                    pulses: 1,
                    pulse_at: if magic.sort == crate::skill::VORTEX {
                        f64::INFINITY
                    } else {
                        now
                    },
                    dest: None,
                    dragged: false,
                    line: Vec::new(),
                });
            }
            Down::MonsterImpact {
                id,
                by,
                spell,
                impact,
            } => {
                let Some(&i) = o.monsters.get(&id) else {
                    return;
                };
                let until = |secs| now + 1000.0 * f64::from(secs);
                let from = o.actor_pos(by, self.hero.pos);
                if (by != o.id
                    || spell.is_some_and(|(id, _)| {
                        self.ui.magics.get(&id).is_some_and(|m| m.passive())
                    }))
                    && !matches!(impact, SkillImpact::Displace { .. })
                    && let Some(rank) = spell
                        .and_then(|(spell, level)| self.ui.magics.get(&spell)?.ranks.get(level))
                {
                    if !rank.art.target_effect.is_empty() {
                        let is_kick =
                            spell.is_some_and(|(id, _)| id == crate::skill::WHIRLWIND_KICK_ID);
                        if is_kick {
                            for at in crate::monster::Monster::kick_times(now) {
                                self.hit_fx.push((
                                    Some(crate::Target::Monster(i)),
                                    rank.art.target_effect.clone(),
                                    at,
                                ));
                            }
                        } else {
                            self.hit_fx.push((
                                Some(crate::Target::Monster(i)),
                                rank.art.target_effect.clone(),
                                now,
                            ));
                        }
                    }
                    self.sound.impact(&self.vfs, &rank.art.sound, now);
                }
                let m = &mut self.monsters[i];
                match impact {
                    SkillImpact::Mark(secs) => m.black_spot_until = until(secs),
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
                        cell,
                        motion: net::Displacement::Knockup,
                    } => self.knock_up(i, IVec2::from_array(cell), from, now),
                    SkillImpact::Displace { cell, motion } => {
                        m.displace(
                            now,
                            IVec2::from_array(cell),
                            motion,
                            from,
                            &self.vfs,
                            &self.db,
                        );
                    }
                    _ => {}
                }
            }
            Down::Said {
                channel,
                from,
                to,
                body,
            } => {
                if channel == net::BROADCAST_CHAT {
                    self.ui.broadcast_receive(&from, &body, now);
                    return;
                }
                let talk = self.ui.hear(channel, &from, &to, &body);
                if talk && let Some(p) = o.peers.iter_mut().find(|p| p.name == from) {
                    p.bubble = Some((body, now));
                }
            }
            Down::WhisperDetails(details) => {
                self.ui.apply_whisper_details(details);
            }
            // The rest speak of the map the server thinks the hero is on.
            _ if o.entered != Some(self.world.id) => {}
            Down::SpellEffect { id, skill, level } => self.spell_effect(id, skill, level, now),
            Down::SkillImpact {
                id,
                by,
                spell,
                impact,
            } => self.apply_skill_impact(id, by, spell, impact, now),
            Down::GroundItem { id, type_id, cell } => {
                self.ground.push(GroundItem {
                    id,
                    type_id,
                    cell: IVec2::from_array(cell),
                });
            }
            Down::GroundGone(id) => self.ground.retain(|item| item.id != id),
            Down::Dropped(id) => self.sound.drop_item(&self.vfs, id),
            Down::PickedUp => {
                if !self.hero.dead() && !self.hero.busy() {
                    self.hero
                        .start_pick(now, &self.vfs, &self.db, &mut self.model);
                }
            }
            Down::Shackled { id, by, secs } => {
                let effect = if secs > 0 {
                    crate::SHACKLE_HIT
                } else {
                    crate::SHACKLE_MISS
                };
                let until = now + f64::from(secs) * 1000.0;
                if id == o.id {
                    if secs > 0 {
                        self.status.shackled_until = until;
                        self.hero.halt();
                    }
                    self.hit_fx.push((None, effect.into(), now));
                } else if let Some(p) = o.peer_mut(id) {
                    if secs > 0 {
                        p.shackled = until;
                        p.hero.halt();
                    }
                    p.fx.push((effect, now));
                }
                if let Some(p) = o.peer_mut(by) {
                    p.fx.push((crate::SHACKLE_CAST, now));
                }
            }
            Down::SteedAppear {
                owner,
                name,
                mount,
                cell,
                facing,
                sitting,
            } => {
                o.steeds.retain(|s| s.owner != owner);
                if let Some(steed) = Steed::spawn(
                    &self.vfs,
                    &self.db,
                    &self.world,
                    owner,
                    name,
                    mount,
                    IVec2::from_array(cell),
                    facing,
                    sitting,
                    now,
                ) {
                    o.steeds.push(steed);
                }
            }
            Down::SteedMove {
                owner,
                cell,
                ms,
                jump,
            } => {
                if let Some(s) = o.steeds.iter_mut().find(|s| s.owner == owner) {
                    s.go(&self.world, IVec2::from_array(cell), ms, jump, now);
                    if !s.charging {
                        s.begin_transition(false, true, now, 10.0, 280.0);
                    }
                }
            }
            Down::SteedSit { owner, sitting } => {
                if let Some(s) = o.steeds.iter_mut().find(|s| s.owner == owner) {
                    if sitting {
                        let pitch = if s.charging { -9.0 } else { -5.0 };
                        s.begin_transition(true, false, now, pitch, 340.0);
                        s.move_ms = 0.0;
                        let pos = s.pos;
                        self.spawn_dust_burst(pos, 5, 22.0, now);
                    } else if !s.charging {
                        s.begin_transition(false, true, now, 10.0, 280.0);
                        let pos = s.pos;
                        self.spawn_dust_burst(pos, 6, 28.0, now);
                    }
                }
            }
            Down::SteedGone { owner, mounted } => {
                if let Some(i) = o.steeds.iter().position(|s| s.owner == owner) {
                    let pos = o.steeds.remove(i).pos;
                    if mounted {
                        self.spawn_dust_burst(pos, 5, 20.0, now);
                    } else {
                        self.spawn_dust_burst(pos, 7, 26.0, now);
                    }
                }
            }
            Down::Effects { id, effects } => {
                if let Some(p) = o.peer_mut(id) {
                    p.hero.effects = effects;
                    p.hero.fly_until = if effects.flying { f64::INFINITY } else { 0.0 };
                    let was_mounted = p.hero.mounted;
                    p.hero.mounted = effects.mounted;
                    if effects.mounted && !was_mounted {
                        if p.hero.airborne() {
                            p.hero.begin_air_mount(now, &self.world);
                        }
                    } else if !effects.mounted && was_mounted {
                        p.hero.begin_dismount_hop(now);
                        p.hero.clear_mount_drop();
                    } else if !effects.mounted {
                        p.hero.clear_mount_drop();
                    }
                    p.hero.mount_speed = effects.mount_speed;
                }
            }
            Down::Infamy { id, infamy } => {
                if id == o.id {
                    self.hero.infamy = infamy;
                } else if let Some(p) = o.peer_mut(id) {
                    p.hero.infamy = infamy;
                }
            }
            Down::Appear {
                donated,
                flower_mark,
                id,
                name,
                role,
                profession,
                level,
                look,
                face,
                spouse,
                cell,
                gesture,
                dead,
                shackle_ms,
                effects,
                infamy,
            } => {
                o.peers.retain(|p| p.id != id);
                let Some(mut model) = model(&self.vfs, &self.db, look) else {
                    return;
                };
                let mut hero = Hero::new(
                    &self.world,
                    IVec2::from_array(cell),
                    Profession(profession),
                    level,
                );
                hero.remote = true;
                hero.body = look.body;
                hero.effects = effects;
                hero.infamy = infamy;
                hero.spouse = spouse.clone();
                if effects.flying {
                    hero.fly_until = f64::INFINITY;
                }
                hero.mounted = effects.mounted || look.mount.is_some();
                hero.mount_speed = effects.mount_speed;
                hero.name = format!("{name}{}", role.tag());
                if dead {
                    // Long dead: lying, or a ghost already.
                    hero.die(now - 2.0 * GHOST_MS);
                    if look.is_ghost() {
                        hero.haunt(now);
                    }
                } else if gesture != 0 {
                    hero.gesture(gesture, now, &self.vfs, &self.db, &mut model);
                }
                o.peers.push(Peer {
                    donated,
                    flower_mark,
                    id,
                    name,
                    face,
                    spouse,
                    hero,
                    model,
                    hull: role::Hull::default(),
                    bubble: None,
                    numbers: Vec::new(),
                    fx: Vec::new(),
                    shackled: now + f64::from(shackle_ms),
                });
            }
            Down::GuardChase { id, on: true } => {
                o.chasers.insert(id);
            }
            Down::GuardChase { id, on: false } => {
                o.chasers.remove(&id);
            }
            Down::MonsterAttack { id, target } => {
                let Some(&i) = o.monsters.get(&id) else {
                    return;
                };
                let target = match target {
                    net::Target::Hero(hero) => o.actor_pos(hero, self.hero.pos),
                    net::Target::Monster(m) => o.monsters.get(&m).map(|&m| self.monsters[m].pos),
                };
                let Some(target) = target else {
                    return;
                };
                // What it takes the server says when it lands.
                self.monsters[i].strike(now, target, &self.vfs, &self.db);
                if self.monsters[i].kind.messenger {
                    self.hit_fx
                        .push((Some(crate::Target::Monster(i)), BOLT_CAST.into(), now));
                }
            }
            Down::Struck { id, by, damage, .. } => {
                let mine = by == net::Target::Hero(o.id);
                self.bolt(by, Some(crate::Target::Peer(id)), now);
                self.peer_hit(id, mine, damage, now);
            }
            Down::Died(id) => {
                self.casts.retain(|c| c.replay != Some(id) || c.land <= now);
                self.combo_images.retain(|(by, ..)| *by != id);
                if let Some(p) = o.peer_mut(id) {
                    p.shackled = 0.0;
                    p.hero.effects = Default::default();
                    p.hero.die(now);
                }
                if self.foe == Some(id) {
                    self.foe = None;
                }
            }
            Down::Revived(id) => {
                if let Some(p) = o.peer_mut(id) {
                    p.shackled = 0.0;
                    p.hero.revive(now);
                }
            }
            Down::Moved { id, cell, step } => {
                let Some(p) = o.peer_mut(id) else { return };
                let cell = IVec2::from_array(cell);
                if (cell - p.hero.cell).abs().max_element() > LOST {
                    p.hero.teleport(&self.world, cell, now);
                } else if p.hero.dash_dest() == Some(cell) {
                    // Its Blade Tempest already lands there.
                } else if step == Step::Jump {
                    p.hero.jump_to(cell);
                } else if step == Step::Charge {
                    p.hero.stop_gesture(now);
                    p.hero.charge_to_point(self.world.cell_to_world(cell));
                } else {
                    p.hero.stop_gesture(now);
                    p.hero.run = step == Step::Run;
                    p.hero.walk_to_point(self.world.cell_to_world(cell));
                }
            }
            Down::JumpCut { id, cell } => {
                if let Some(p) = o.peer_mut(id) {
                    p.hero.cut_jump(IVec2::from_array(cell), now);
                }
            }
            Down::Looked { id, look } => {
                if let Some(p) = o.peer_mut(id)
                    && let Some(model) = model(&self.vfs, &self.db, look)
                {
                    let was_mounted = p.hero.mounted;
                    p.hero.body = look.body;
                    let now_mounted = look.mount.is_some();
                    p.model = model;
                    p.hero.mounted = now_mounted;
                    if now_mounted && !was_mounted {
                        if p.hero.airborne() {
                            p.hero.begin_air_mount(now, &self.world);
                        }
                    } else if !now_mounted && was_mounted {
                        p.hero.begin_dismount_hop(now);
                        p.hero.clear_mount_drop();
                    } else if !now_mounted {
                        p.hero.clear_mount_drop();
                    }
                    if look.is_ghost() {
                        p.hero.haunt(now);
                    }
                }
            }
            Down::Acted {
                id,
                action,
                facing,
                gap,
            } => {
                if let Some(p) = o.peer_mut(id) {
                    let gap = f64::from(gap);
                    p.hero
                        .swing(now, action, facing, gap, &self.vfs, &self.db, &mut p.model);
                }
            }
            Down::Gestured { id, action } => {
                if id == o.id {
                    if action == 0 {
                        self.hero.stop_gesture(now);
                    } else {
                        self.hero
                            .gesture(action, now, &self.vfs, &self.db, &mut self.model);
                    }
                    o.sent.gesture = action;
                } else if let Some(p) = o.peer_mut(id) {
                    if action == 0 {
                        p.hero.stop_gesture(now);
                    } else {
                        p.hero
                            .gesture(action, now, &self.vfs, &self.db, &mut p.model);
                    }
                }
            }
            Down::Gone(id) => {
                self.casts.retain(|c| c.replay != Some(id));
                self.combo_images.retain(|(by, ..)| *by != id);
                o.peers.retain(|p| p.id != id);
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
                facing,
            } => {
                let (from, cell) = (IVec2::from_array(from), IVec2::from_array(cell));
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].appear(&self.world, from, cell, hp, facing, now);
                    return;
                }
                let Some(kind) = self.kinds.get(&kind) else {
                    return;
                };
                match Monster::new(&self.vfs, &self.db, &self.world, kind, cell) {
                    Ok(mut m) => {
                        m.id = id;
                        m.appear(&self.world, from, cell, hp, facing, now);
                        o.monsters.insert(id, self.monsters.len());
                        self.monsters.push(m);
                    }
                    Err(e) => eprintln!("{}: {e:#}", kind.name),
                }
            }
            Down::MonsterWalk { id, cell } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].walk_to(&self.world, IVec2::from_array(cell), now);
                }
            }
            Down::MonsterRush { id, cell, ms, leap } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].rush_to(&self.world, IVec2::from_array(cell), ms, leap, now);
                }
            }
            Down::MonsterTurn { id, facing } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].turn_to(facing);
                }
            }
            Down::MonsterLook { id, facing } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].look_to(facing);
                }
            }
            Down::MonsterRest(id) => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].rest(now, &self.vfs, &self.db);
                }
            }
            Down::MonsterSay { id, key, pick } => {
                let lines = data::try_text(&key).map_or(vec![], |s| s.lines().collect());
                if let Some(&i) = o.monsters.get(&id)
                    && !lines.is_empty()
                {
                    let text = lines[pick as usize % lines.len()].to_string();
                    self.monsters[i].bubble = Some((text, now));
                }
            }
            Down::MonsterHealed { id, hp } => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].hp = hp;
                }
            }
            Down::MonsterHurt {
                id,
                by,
                damage,
                dealt,
                hp,
                from,
                poison,
                fatal,
            } => {
                let Some(&i) = o.monsters.get(&id) else {
                    return;
                };
                let mine = by == o.id;
                if poison {
                    self.monsters[i].hp = hp;
                    if mine {
                        self.monster_number(i, dealt, now);
                    }
                    return;
                }
                // A guard's blow, by no hero, says where it came from.
                let from = if mine || by == 0 {
                    from.map(Vec2::from_array)
                } else {
                    o.peers.iter().find(|p| p.id == by).map(|p| p.hero.pos)
                };
                self.monster_hurt(i, hp, from, now);
                if mine {
                    self.monster_credit(i, damage, hp == 0, fatal, now);
                } else if fatal {
                    self.fatal_fx(i, hp == 0, now);
                }
            }
            Down::MonsterBorn { id, cell } => {
                o.chasers.remove(&id);
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].born(
                        &self.world,
                        IVec2::from_array(cell),
                        now,
                        &self.vfs,
                        &self.db,
                    );
                }
            }
            Down::MonsterGone(id) => {
                if let Some(&i) = o.monsters.get(&id) {
                    self.monsters[i].hide();
                    if self.target == Some(i) {
                        self.target = None;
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
        for (channel, to, body) in said {
            o.send(Up::Say { channel, to, body });
        }
        for name in self.ui.pm.detail_queries.drain(..) {
            o.send(Up::WhisperDetails { name });
        }
        for hero in self.ui.pm.equip_views.drain(..) {
            o.send(Up::ViewEquip { hero });
        }
        for action in self.ui.team_acts.drain(..) {
            o.send(Up::Team(action));
        }
        for (from, accept) in self.ui.marry_acts.drain(..) {
            o.send(Up::MarryReply { from, accept });
        }
        for act in self.ui.subclass_acts.drain(..) {
            o.send(Up::Subclass(act));
        }
        for act in self.ui.tree_acts.drain(..) {
            o.send(Up::Tree(act));
        }
        for (option, input) in self.ui.npc_replies.drain(..) {
            o.send(Up::NpcReply { option, input });
        }
        for act in self.ui.arena.acts.drain(..) {
            o.send(Up::Arena(act));
        }
        if let Some(amount) = self.ui.nobility.pending.take() {
            o.send(Up::Donate(amount));
        }
        for act in self.ui.gifts.acts.drain(..) {
            o.send(act);
        }
        for act in self.ui.bank_acts.drain(..) {
            o.send(Up::Bank(act));
        }
        for act in self.ui.booth_acts.drain(..) {
            o.send(Up::Booth(act));
        }
        for act in self.ui.broadcast_acts.drain(..) {
            o.send(Up::Broadcast(act));
        }
        if let Some(face) = self.ui.face_pick.take() {
            o.send(Up::SetFace(face));
        }
        if let Some((slot, stack)) = self.ui.bless_ask.take() {
            let stack = stack.into();
            o.send(Up::Bless { slot, stack });
        }
        for act in self.ui.shop_acts.drain(..) {
            o.send(match act {
                ShopAct::Buy { npc, item } => Up::ShopBuy { npc, item },
                ShopAct::Sell { npc, slot } => Up::ShopSell { npc, slot },
            });
        }
        for act in trade {
            o.send(match act {
                TradeAct::Offer(slot) => Up::TradeOffer { slot },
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
    fn confirmed_resurrections_play_the_rank_effect_on_the_recipient() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.apply(net::Down::Entered(g.world.id), 0.);
        for key in ["revive", "pray", "restore"] {
            let skill = data::get().skills[key].kind;
            g.apply(
                net::Down::SpellEffect {
                    id: g.online.id,
                    skill,
                    level: 0,
                },
                50.,
            );
            let effect = &g.ui.magics[&skill].ranks[0].art.target_effect;
            assert!(!effect.is_empty());
            assert_eq!(g.hit_fx.pop(), Some((None, effect.clone(), 50.)));
        }
    }

    #[test]
    fn a_gust_hides_far_jumps_on_a_map_that_has_one_only() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        let place = |map, cell| net::Down::Place { map, cell };
        let twin = net::MapId::by_key("twin_city").unwrap();
        let desert = net::MapId::by_key("desert_city").unwrap();
        g.apply(place(twin, [310, 277]), 0.);
        assert!(g.front.is_none());
        g.apply(place(desert, [900, 640]), 0.);
        assert!(g.front.take().is_some());
        g.apply(place(desert, [902, 640]), 0.);
        assert!(g.front.is_none());
        g.apply(place(desert, [499, 650]), 0.);
        assert_eq!(g.front.as_ref().unwrap().sweep(440.), [1.0, 0.0]);
        assert!(!g.front.as_mut().unwrap().update(1500., 9));
        g.apply(place(twin, [310, 277]), 0.);
        assert!(g.front.is_none());
    }

    #[test]
    fn counter_kill_substitutes_a_decoy_without_moving_or_locking_the_hero() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.apply(net::Down::Entered(g.world.id), 0.);
        g.become_class(3, crate::gm::Preset::Maxed);
        let origin = g.hero.cell;
        let step = glam::IVec2::new(1, -1);
        g.apply(
            net::Down::Appear {
                donated: 0,
                flower_mark: None,
                id: 2,
                name: "Rival".into(),
                role: net::Role::Player,
                profession: 10,
                level: 1,
                look: g.hero_look(),
                face: 0,
                spouse: None,
                cell: (origin + step).to_array(),
                gesture: 0,
                dead: false,
                shackle_ms: 0,
                effects: Default::default(),
                infamy: Default::default(),
            },
            0.,
        );
        g.apply(
            net::Down::Acted {
                id: 2,
                action: 401,
                facing: -450.,
                gap: 800.,
            },
            100.,
        );
        g.apply(
            net::Down::Countered {
                by: g.online.id,
                target: 2,
            },
            400.,
        );
        let c = &g.counters[0];
        assert_eq!(c.behind, g.world.cell_to_world(origin + step * 2));
        assert_eq!(g.hero.cell, origin);
        assert!(!g.hero.busy());
        assert!(g.hero_numbers.is_empty());
        g.update(400. + 33. * f64::from(c.end.max(c.gone)));
        assert!(g.counters.is_empty());
    }

    #[test]
    fn a_targeted_miss_survives_the_cast_ending() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.apply(
            net::Down::Miss {
                by: 2,
                skill: crate::skill::ARCHER_BANE,
                level: 0,
                aim: net::Aim::Role(net::Target::Hero(g.online.id)),
            },
            400.,
        );
        assert!(
            g.hit_fx
                .iter()
                .any(|(target, name, _)| target.is_none() && name == "poisonmiss")
        );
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
        let pose = g.hero.pose(100., &mut g.model, &g.vfs, &g.db);
        assert_eq!((pose.action, pose.facing_deg), (310, 45.));
        assert!(g.hero_numbers.is_empty());
        g.hero.play(200., 401, 90., &g.vfs, &g.db, &mut g.model);
        g.apply(dodge, 210.);
        let pose = g.hero.pose(210., &mut g.model, &g.vfs, &g.db);
        assert_eq!((pose.action, pose.facing_deg), (401, 90.));
    }

    #[test]
    fn healing_numbers_follow_the_caster_and_skip_overheal() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        let id = g.online.id;
        for (by, amount) in [(id, 17), (id + 1, 23), (id, 0)] {
            g.apply_skill_impact(id, by, None, net::SkillImpact::Heal(amount), 400.);
        }
        assert_eq!(g.hero_numbers.len(), 2);
        assert_eq!(g.hero_numbers[0].color, crate::zoomnum::HERO_BLOW);
        assert_eq!(g.hero_numbers[1].color, [1.; 3]);
        assert_eq!(g.hero_numbers[1].value, 23);
    }

    #[test]
    fn a_confirmed_combo_plays_three_attacks_without_extending_the_swing() {
        let Some(mut g) = crate::test_game() else {
            return;
        };
        g.apply(net::Down::Entered(g.world.id), 0.0);
        for (class, key) in [(4, "triple_attack"), (5, "windstorm")] {
            g.become_class(class, crate::gm::Preset::Maxed);
            g.hero.play(0.0, 401, 0.0, &g.vfs, &g.db, &mut g.model);
            let skill = data::get().skills[key].kind;
            g.apply(
                net::Down::Cast {
                    by: g.online.id,
                    skill,
                    level: 0,
                    aim: net::Aim::Me,
                },
                0.0,
            );
            for (time, expected) in [(280.0, 401), (430.0, 402), (580.0, 403)] {
                g.hero
                    .update(time, &g.world, None, &g.vfs, &g.db, &mut g.model);
                assert_eq!(
                    g.hero.pose(time, &mut g.model, &g.vfs, &g.db).action,
                    expected,
                    "{key}"
                );
            }
            assert!(!g.hero.busy());
        }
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
                donated: 0,
                flower_mark: None,
                id: 2,
                name: "Rival".into(),
                role: net::Role::Player,
                profession: 10,
                level: 1,
                look: game.hero_look(),
                face: 0,
                spouse: None,
                cell: cell.to_array(),
                gesture: 0,
                dead: false,
                shackle_ms: 0,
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
                aim: net::Aim::Cell(origin.to_array()),
            },
            0.0,
        );
        let cast = game.casts.last().unwrap();
        assert_eq!(cast.replay, Some(2));
        assert_eq!(cast.from, pos);
        assert!(matches!(cast.aim, Aim::Cell(c) if c == origin));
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
        assert!(
            game.in_fan(origin, cell, 6, 45.0)
                .contains(&Target::Peer(2))
        );
        assert!(
            !game
                .in_fan(origin, cell, 4, 45.0)
                .contains(&Target::Peer(2))
        );
        assert!(
            game.in_line(origin.as_vec2(), cell, 6.0, 1.5)
                .iter()
                .any(|&(t, _)| t == Target::Peer(2))
        );
        assert!(game.around(cell, 1, 28, None).contains(&Target::Peer(2)));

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
                hp: 5,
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
                facing: 0.0,
            },
            0.0,
        );
        let mine = game.online.id;
        game.hit_monster(0, 99, None, 10.0);
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (8, 0, 0));
        game.apply(
            Down::MonsterHurt {
                id: 10,
                by: mine,
                damage: 5,
                dealt: 5,
                hp: 3,
                from: None,
                poison: false,
                fatal: false,
            },
            20.0,
        );
        // What it earned comes with the hero's numbers.
        assert_eq!((game.monsters[0].hp, game.hero.exp, game.hunted), (3, 0, 0));
        game.apply(
            Down::MonsterHurt {
                id: 10,
                by: mine + 1,
                damage: 99,
                dealt: 3,
                hp: 0,
                from: None,
                poison: false,
                fatal: false,
            },
            30.0,
        );
        assert_eq!((game.monsters[0].hp, game.hunted), (0, 0));

        game.apply(
            Down::MonsterBorn {
                id: 10,
                cell: game.hero.cell.to_array(),
            },
            8000.0,
        );
        let life = game.monsters[0].hp;
        game.apply(
            Down::MonsterHurt {
                id: 10,
                by: mine,
                damage: 999,
                dealt: life,
                hp: 0,
                from: None,
                poison: false,
                fatal: false,
            },
            8020.0,
        );
        assert_eq!(game.hunted, 1);
    }
}
