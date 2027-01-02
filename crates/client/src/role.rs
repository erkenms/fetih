use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use glam::{Mat3A, Mat4, Quat, Vec2, Vec3, Vec3A};
use tq::Vfs;
use tq::c3::{C3, Mesh, Motion};
use tq::dbc::{self, Part, PathTable};

use crate::gfx::{Graphics, RoleMesh, Vertex, anew, around, off_view};

pub const ROLE_SCALE: f32 = 0.75;
const TILT_DEG: f32 = -30.0;
pub(crate) const SHADOW_LIGHT: Vec3 = Vec3::new(-300.0, -300.0, -1000.0);
/// View-space depth bias pulling hair/helmets slightly ahead of the scalp: several Conquer
/// hair meshes (including 321, scaled to 0.928 in its own motion) sit ~0.1–0.7 units inside
/// the low-poly back of the head on starter/naked bodies.
const HEAD_DEPTH_BIAS: f32 = 1.2;

/// The Ninja's scythe, a blade on a chain (`CRole::IsEquipHook`).
const SCYTHE: u32 = 511;

/// NPC action IDs loaded from `npc.ini` (`StandByMotion`, `RestMotion`, `BlazeMotion`).
pub const NPC_STANDBY: u32 = 100;
pub const NPC_REST: u32 = 101;
pub const NPC_BLAZE: u32 = 102;

const STAND: u32 = 100;
const JUMP: u32 = 130;
/// The first of the actions that strike.
pub const BLOWS: u32 = 400;
/// A strong steed's charge.
const CHARGE: u32 = 713;
/// Clips kept beside those of the client's actions: a held figure's stand, unarmed so that
/// crossed arms and raised spears open up, and the rider's motions on foot.
const HOLD: u32 = u32::MAX;
/// A pistol is loaded, which the original has no motion for.
pub const LOADS: u32 = u32::MAX - 2;
const ON_FOOT: u32 = 1 << 31;
const VAULT: u32 = u32::MAX - 1;
/// An action's empty-handed motion, for a hero who keeps its weapons put away through it.
const BARE: u32 = 1 << 30;

/// `npc.ini` `[NpcType<look>]`.
#[derive(Default)]
struct NpcSpec {
    simple_id: u32,
    /// Of `NPC_STANDBY`, `NPC_REST` and `NPC_BLAZE`; 0 for none.
    motions: [u64; 3],
    fix_dir: bool,
}

/// An NPC drawn as a hero is (`NpcX.ini`): the class masters.
struct NpcFigure {
    look: Look,
    scale: f32,
    effect: Option<String>,
    fix_dir: bool,
}

type PartsKey = (u8, u32, u32, bool);
type ClipKey = (u32, u32, u32, Option<u32>, Option<u32>, Option<u32>, u32);

pub struct RoleDb {
    pub vfs: Arc<Vfs>,
    objects: PathTable,
    textures: PathTable,
    motions: PathTable,
    mount_motions: PathTable,
    weapon_motions: PathTable,
    armor: HashMap<u32, Vec<Part>>,
    armet: HashMap<u32, Vec<Part>>,
    weapon: HashMap<u32, Vec<Part>>,
    mount: HashMap<u32, Vec<Part>>,
    /// `BodyMotionTrans.ini *Look`: a body without motions of its own borrows another's.
    motion_looks: HashMap<u32, u32>,
    /// `BodyMotionTrans.ini *WeaponMotion`: stance * 10000 + action, and what stands in for it.
    motion_stances: HashMap<u32, u32>,
    npcs: HashMap<u32, NpcSpec>,
    figures: HashMap<u32, NpcFigure>,
    simple_objs: HashMap<u32, Vec<Part>>,
    /// Shared parsed meshes across entities (`(table_tag, id, plain, held)`).
    parts_cache: Mutex<HashMap<PartsKey, Arc<[SubMesh]>>>,
    /// Shared parsed motion clips across entities.
    clip_cache: Mutex<HashMap<ClipKey, Option<Arc<Clip>>>>,
    /// Shared parsed NPC motion clips keyed by `NpcType<look>`.
    npc_clips_cache: Mutex<HashMap<u32, Arc<[(u32, Arc<Clip>)]>>>,
    /// The tracks of each motion file read, which the clips of many looks are made from.
    motion_files: Mutex<HashMap<String, Option<Arc<[Motion]>>>>,
}

impl RoleDb {
    /// The NPC looks `npc.ini` and `NpcX.ini` have, in order.
    pub fn npc_looks(&self) -> Vec<u32> {
        let looks = self.npcs.keys().chain(self.figures.keys());
        let mut looks: Vec<u32> = looks.copied().collect();
        looks.sort_unstable();
        looks
    }

    pub fn npc_fix_dir(&self, look: u32) -> bool {
        self.npcs.get(&look).is_some_and(|s| s.fix_dir)
            || self.figures.get(&look).is_some_and(|f| f.fix_dir)
    }

    /// How large NPC `look` is drawn, and the effect at its feet.
    pub fn npc_dress(&self, look: u32) -> (f32, Option<&str>) {
        self.figures
            .get(&look)
            .map_or((1.0, None), |f| (f.scale, f.effect.as_deref()))
    }

    pub fn load(vfs: &Arc<Vfs>) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        let paths = |p: &str, wide| PathTable::parse(read(p)?, wide);
        let parts = |p: &str| dbc::parts(&read(p)?);
        let trans = read("ini/BodyMotionTrans.ini")?;
        // The subclass masters' bodies are only in the binary table.
        let mut simple_objs = dbc::simple_parts(&read("ini/3DSimpleObj.dbc")?)?;
        simple_objs.extend(parse_simple_objs(&read("ini/3DSimpleObj.ini")?));
        Ok(Self {
            vfs: vfs.clone(),
            objects: paths("ini/3DObj.dbc", false)?,
            textures: paths("ini/3DTexture.dbc", false)?,
            motions: paths("ini/3dmotion.dbc", true)?,
            mount_motions: paths("ini/mountmotion.dbc", true)?,
            weapon_motions: paths("ini/weaponmotion.dbc", true)?,
            armor: parts("ini/armor.dbc")?,
            armet: parts("ini/armet.dbc")?,
            weapon: parts("ini/weapon.dbc")?,
            mount: parts("ini/mount.dbc")?,
            motion_looks: motion_trans(&trans, "*Look"),
            motion_stances: motion_trans(&trans, "*WeaponMotion"),
            npcs: parse_npcs(&read("ini/npc.ini")?),
            figures: parse_figures(&read("ini/NpcX.ini")?),
            simple_objs,
            parts_cache: Mutex::new(HashMap::new()),
            clip_cache: Mutex::new(HashMap::new()),
            npc_clips_cache: Mutex::new(HashMap::new()),
            motion_files: Mutex::new(HashMap::new()),
        })
    }

    /// `C3DRoleDataX::GetBodyMotion` + `C3DRole::GetActionData`: mounted rider motions add
    /// `((mount_id / 10000) % 100) * 10_000_000_000`.
    fn motion_path(&self, look: u32, stance: u32, action: u32, mount: Option<u32>) -> Option<&str> {
        let mount_prefix = mount.map_or(0u64, |id| ((id / 10_000) % 100) as u64 * 10_000_000_000);
        let get = |look: u32| {
            let (l, s, a) = (look as u64, stance as u64, action as u64);
            self.motions
                .get(&(mount_prefix + l * 10_000_000 + s * 10_000 + a))
                .or_else(|| {
                    (mount_prefix == 0)
                        .then(|| self.motions.get(&(l * 1_000_000 + s * 1_000 + a)))
                        .flatten()
                })
        };
        // Most mounts have only the motions that differ from a horse rider's.
        let rider = mount.map_or(0, |id| id / 10_000 % 100 * 1000) + look;
        get(look)
            .or_else(|| get(*self.motion_looks.get(&look)?))
            .or_else(|| {
                let of = u64::from(*self.motion_looks.get(&rider)?) * 10_000_000;
                let key = of + u64::from(stance) * 10_000 + u64::from(action);
                self.motions.get(&key)
            })
    }

    /// The files that `looks` and the NPCs `npcs` are drawn from: their parts, and every motion
    /// they have as they stand.
    #[cfg(target_arch = "wasm32")]
    pub fn files(&self, looks: &[Look], npcs: &[u32]) -> Vec<String> {
        let folder = |path: &str| path.rsplit_once(['/', '\\']).map(|(f, _)| f.to_owned());
        let figures = npcs.iter().filter_map(|npc| self.figures.get(npc));
        let looks: Vec<_> = looks.iter().chain(figures.map(|f| &f.look)).collect();
        let stands = looks.iter().flat_map(|look| {
            [0, look.stance].map(|stance| self.motion_path(look.body, stance, STAND, None))
        });
        let folders: std::collections::HashSet<_> = stands.flatten().filter_map(folder).collect();
        let parts = looks.iter().flat_map(|look| {
            let bare = look.body * 1_000_000;
            [
                (self.armor.get(&(bare + look.armor))).or_else(|| self.armor.get(&bare)),
                self.armet.get(&(bare + look.head)),
                look.mount.and_then(|id| {
                    (self.mount.get(&id)).or_else(|| self.mount.get(&(id / 100 * 100)))
                }),
            ]
        });
        let specs = npcs.iter().filter_map(|npc| self.npcs.get(npc));
        let (still, moves): (Vec<_>, Vec<_>) = specs
            .map(|spec| (self.simple_objs.get(&spec.simple_id), spec.motions))
            .unzip();
        let parts = parts.chain(still).flatten().flatten();
        let meshes = parts.filter_map(|part| self.objects.get(&part.mesh.into()));
        let moves = moves.as_flattened().iter();
        let motions = moves.filter_map(|key| self.motions.get(key)).chain(
            (self.motions.paths()).filter(|p| folder(p).is_some_and(|f| folders.contains(&f))),
        );
        meshes.chain(motions).map(str::to_owned).collect()
    }

    /// `C3DRole::GetMountMotion`: `(mount_id / 10000 % 1000) * 10_000_000 + action`.
    fn mount_motion_path(&self, mount_id: u32, action: u32) -> Option<&str> {
        let base = ((mount_id / 10_000) % 1000) as u64;
        if action == CHARGE {
            let head = (mount_id % 100) as u64 * 1000 + base;
            if let Some(path) = self.mount_motions.get(&(head * 10_000_000 + action as u64)) {
                return Some(path);
            }
        }
        self.mount_motions.get(&(base * 10_000_000 + action as u64))
    }

    // GetWeaponMotion uses the item and body, with 999 for a shared body and 9999 for a shared action.
    // It falls back to the item's quality-free id, never to another item: a bow with no motion
    // of its own (500330 and up) stays still, as 500000's would pull it off the hand.
    // A rider's weapon looks among the mounted motions first.
    fn weapon_motion(
        &self,
        look: u32,
        id: Option<u32>,
        action: u32,
        partner: u32,
        mounted: bool,
    ) -> Vec<Motion> {
        let Some(id) = id else { return Vec::new() };
        let body = (look % 1000) as u64 * 10_000;
        let riding = mounted.then_some(100_000_000_000_000);
        for seat in riding.into_iter().chain([0]) {
            for id in [id, id / 10 * 10] {
                let base = seat + id as u64 * 10_000_000;
                for action in [action, partner, 9999] {
                    for body in [body, 999 * 10_000] {
                        if let Some(found) = self
                            .weapon_motions
                            .get(&(base + body + action as u64))
                            .and_then(|path| motions(self, path))
                        {
                            return found;
                        }
                    }
                }
            }
        }
        Vec::new()
    }
}

/// Keys into the role tables; `head` is a helmet, or 119000 + a hair style.
pub use rules::hero::Look;

struct SubMesh {
    mesh: Mesh,
    /// Its place in its file, and so among the file's motions.
    track: usize,
    lower: String,
    dummy: bool,
    texture: Option<String>,
    own_motion: Option<Motion>,
    shape: Shape,
    joints: Vec<Joint>,
}

/// The parts `table` has for `id`, or else for `plain`.
fn load_parts(
    vfs: &Vfs,
    db: &RoleDb,
    table_tag: u8,
    table: &HashMap<u32, Vec<Part>>,
    id: u32,
    plain: u32,
    held: bool,
) -> Result<Arc<[SubMesh]>> {
    let key = (table_tag, id, plain, held);
    if let Some(cached) = db.parts_cache.lock().unwrap().get(&key) {
        return Ok(Arc::clone(cached));
    }
    let list = table
        .get(&id)
        .or_else(|| table.get(&plain))
        .with_context(|| format!("no parts for {id}"))?;
    let mut out = Vec::new();
    for part in list {
        let Some(path) = db.objects.get(&part.mesh.into()) else {
            continue;
        };
        let Some(bytes) = vfs.read(path) else {
            continue;
        };
        let c3 = C3::parse(&bytes).with_context(|| format!("parse {path}"))?;
        let texture = db.textures.get(&part.texture.into()).map(str::to_owned);
        let mut motions = c3.motions.into_iter();
        for (track, mesh) in c3.meshes.into_iter().enumerate() {
            let own_motion = motions.next();
            let hand = held.then(|| {
                let at = first_bone(own_motion.as_ref(), 0.0, &mut Vec::new()) * mesh.initial;
                at.inverse().w_axis.truncate()
            });
            out.push(SubMesh {
                track,
                lower: mesh.name.to_ascii_lowercase(),
                dummy: is_dummy(&mesh),
                texture: texture.clone(),
                own_motion,
                shape: Shape::new(&mesh),
                joints: joints(&mesh, hand),
                mesh,
            });
        }
    }
    let shared: Arc<[SubMesh]> = out.into();
    db.parts_cache
        .lock()
        .unwrap()
        .insert(key, Arc::clone(&shared));
    Ok(shared)
}

/// A motion file's tracks, if it has any.
fn motions(db: &RoleDb, path: &str) -> Option<Vec<Motion>> {
    let known = db.motion_files.lock().unwrap().get(path).cloned();
    let tracks = known.unwrap_or_else(|| {
        let c3 = db.vfs.read(path).and_then(|file| C3::parse(&file).ok());
        let tracks: Option<Arc<[Motion]>> = c3
            .filter(|c3| !c3.motions.is_empty())
            .map(|c3| c3.motions.into());
        let mut files = db.motion_files.lock().unwrap();
        files.insert(path.to_owned(), tracks.clone());
        tracks
    });
    tracks.map(|tracks| tracks.to_vec())
}

fn longest(tracks: &[Motion]) -> Option<u32> {
    Some(tracks.iter().map(|m| m.frames).max()?.max(1))
}

/// Vertices that share a place, so normals and smoothing run across the texture's seams.
struct Shape {
    /// Each vertex's place.
    place: Vec<u32>,
    places: usize,
    /// Places on an edge only one triangle has: where a part meets the next, which must stay
    /// straight for the two to keep meeting.
    open: Vec<bool>,
}

impl Shape {
    fn new(mesh: &Mesh) -> Self {
        let mut ids: HashMap<[u32; 5], u32> = HashMap::new();
        let place: Vec<u32> = mesh
            .vertices
            .iter()
            .map(|v| {
                let key = [
                    v.pos.x.to_bits(),
                    v.pos.y.to_bits(),
                    v.pos.z.to_bits(),
                    v.bones[0],
                    v.bones[1],
                ];
                let next = ids.len() as u32;
                *ids.entry(key).or_insert(next)
            })
            .collect();
        let places = ids.len();
        let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
        for t in mesh.indices.as_chunks::<3>().0 {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (a, b) = (place[a as usize], place[b as usize]);
                *edges.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut open = vec![false; places];
        for ((a, b), n) in edges {
            if n == 1 {
                open[a as usize] = true;
                open[b as usize] = true;
            }
        }
        Self {
            place,
            places,
            open,
        }
    }
}

/// Toward the light, in view space (x right, y away from the viewer, z down the screen):
/// up and to the left, as the ground shadows fall.
const LIGHT: Vec3A = Vec3A::new(-0.45, -0.55, -0.70);

#[derive(Default)]
pub struct Clip {
    pub frames: u32,
    tracks: Vec<Motion>,
    mount: Vec<Motion>,
    /// The left hand's, and the right's.
    held: [Vec<Motion>; 2],
}

impl Clip {
    fn all(&mut self) -> impl Iterator<Item = &mut Motion> {
        let [left, right] = &mut self.held;
        [&mut self.tracks, &mut self.mount, left, right]
            .into_iter()
            .flatten()
    }
}

/// Mid-air dangling state applied over a hero's upright stand pose while held by the pointer.
#[derive(Clone, Copy, Debug)]
pub struct Dangle {
    /// Seconds held.
    pub time: f32,
    /// Blend from standing pose into full dangle (0..=1).
    pub blend: f32,
    /// Side-to-side pendulum angle (rad); positive swings lower body to screen right (+X).
    pub swing_x: f32,
    /// Forward/back pendulum angle (rad); positive tilts lower body toward viewer (-Y).
    pub swing_y: f32,
    /// Agitation level (0..=1); spikes on pickup and fast swinging, decays to idle squirm.
    pub panic: f32,
}

/// How a hero answers a look, each a share of its most.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Poise {
    /// The head comes round to the viewer.
    pub look: f32,
    /// The head comes level and straight ahead.
    pub meet: f32,
    /// The head turns after something to the screen's right, or left below 0.
    pub aside: f32,
    /// The head leans to one side.
    pub tilt: f32,
    /// The chest fills.
    pub breath: f32,
    /// The back straightens and the shoulders go back.
    pub square: f32,
    /// The hands close and are drawn in.
    pub grip: f32,
    /// The head goes down.
    pub nod: f32,
    /// The body leans forward from the waist, and to its left, in radians.
    pub lean: f32,
    pub bank: f32,
}

/// Room to work in, kept from one build to the next.
#[derive(Default)]
struct Room {
    bones: Vec<Mat4>,
    others: Vec<Mat4>,
    starts: Vec<Mat4>,
    world: Vec<Vec3A>,
    view: Vec<Vec3A>,
    curves: Curves,
}

#[derive(Default)]
pub struct Model {
    look: Look,
    mount_id: Option<u32>,
    mount_root: Option<usize>,
    body: Arc<[SubMesh]>,
    head: Arc<[SubMesh]>,
    /// In the left hand, and in the right.
    held: [Arc<[SubMesh]>; 2],
    mount: Arc<[SubMesh]>,
    clips: HashMap<u32, Option<Arc<Clip>>>,
    /// Cached leg joints for vault knee-bend IK, keyed by bone count.
    bend_legs: Option<(usize, [Leg; 2])>,
    /// Where the last build had the places the body's and the held meshes mark.
    marks: Vec<Option<Mat4>>,
    held_marks: [Vec<Option<Mat4>>; 2],
    room: Room,
    /// Degrees a guard's head is turned off its body.
    pub gaze: f32,
    /// Active mid-air dangling state (select screen drag), if any.
    pub dangle: Option<Dangle>,
    /// How it answers a look from the player, over its standing pose.
    pub poise: Option<Poise>,
    /// The body's bone each weapon hangs on where the hero stands with it put away, the left
    /// one first; set by `put_away`.
    sheaths: Option<[Option<usize>; 2]>,
    /// It has its weapons in hand though it stands with them put away, as in a fight.
    pub drawn: bool,
    /// Drawn lift of the rider during the last `build` call (for aligning weapon effects).
    last_rider_lift: f32,
    /// Where it stands in `mesh`, if that was skinned ahead for the next draw.
    pub ready: Option<Vec2>,
    pub mesh: Arc<RoleMesh>,
    /// How the body was last built, and the time before.
    seen: [Drawn; 2],
    /// How it was as the fade it is in began.
    left: Option<Left>,
}

/// A body as it was drawn, but for how it held itself (`Poise`).
#[derive(Default)]
struct Drawn {
    at: f64,
    /// Each mesh's bones, by `Skin::part`.
    parts: Vec<(usize, Vec<Mat4>)>,
    marks: Vec<Option<Mat4>>,
}

impl Drawn {
    fn part(&self, part: usize) -> Option<&[Mat4]> {
        (self.parts.iter().find(|(p, _)| *p == part)).map(|(_, bones)| &bones[..])
    }
}

/// How a body was as it began to fade into another motion, however far it was in the one before.
struct Left {
    /// When that was, as `Pose::began`.
    began: f64,
    was: Drawn,
    /// How each bone turned then against the one it hangs from, and how the first one went, a ms.
    going: Vec<(Vec3, Vec3)>,
    /// Which foot steps first, if they step.
    first: Option<Option<usize>>,
}

impl Left {
    /// The way it went dies away over about this long: nothing with weight stops at once.
    const COASTS_MS: f32 = 70.0;

    fn new(began: f64, was: Drawn, before: &Drawn, trunk: Option<(usize, &SubMesh)>) -> Self {
        let dt = (was.at - before.at) as f32;
        let going = trunk
            .filter(|_| dt > 1.0 && dt < 60.0)
            .and_then(|(i, sm)| Some((sm, was.part(i)?, before.part(i)?)))
            .filter(|(_, was, before)| was.len() == before.len())
            .map(|(sm, was, before)| {
                let rig = Rig::of(was.len());
                // A knee and an elbow go no further than straight.
                let hinge = |bone: usize| {
                    rig.is_some_and(|r| {
                        r.legs.iter().any(|leg| bone == leg.start + CALF)
                            || r.arms.iter().any(|arm| bone == arm.start + FOREARM)
                    })
                };
                let speed = |j: &Joint| {
                    let hung = |all: &[Mat4]| {
                        let on = j.from.map_or(Mat4::IDENTITY, |p| all[p]);
                        (turns(&on) && turns(&all[j.bone])).then(|| on.inverse() * all[j.bone])
                    };
                    let (a, b) = (hung(before)?, hung(was)?);
                    let turn = |m: Mat4| m.to_scale_rotation_translation().1;
                    let turned = (turn(b) * turn(a).inverse()).normalize();
                    let turned = if turned.w < 0.0 { -turned } else { turned };
                    let most = if hinge(j.bone) { 0.1 } else { 0.7 } / Self::COASTS_MS;
                    let spin = (turned.to_scaled_axis() / dt).clamp_length_max(most);
                    let goes = if j.from.is_none() {
                        (b.transform_point3(j.at) - a.transform_point3(j.at)) / dt
                    } else {
                        Vec3::ZERO
                    };
                    let goes = goes.clamp_length_max(20.0 / Self::COASTS_MS);
                    (spin.is_finite() && goes.is_finite()).then_some((spin, goes))
                };
                (sm.joints.iter())
                    .map(|j| speed(j).unwrap_or_default())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            began,
            was,
            going,
            first: None,
        }
    }

    /// The bones of the trunk `age` ms on, had nothing else begun.
    fn trunk(&self, i: usize, joints: &[Joint], age: f32) -> Option<Vec<Mat4>> {
        let was = self.was.part(i)?;
        let mut bones = was.to_vec();
        let gone = Self::COASTS_MS * (1.0 - (-age.max(0.0) / Self::COASTS_MS).exp());
        for (j, (spin, goes)) in joints.iter().zip(&self.going) {
            let on = |all: &[Mat4]| j.from.map_or(Mat4::IDENTITY, |p| all[p]);
            if !turns(&on(was)) || !turns(&was[j.bone]) {
                continue;
            }
            let hung = on(was).inverse() * was[j.bone];
            let at = hung.transform_point3(j.at);
            let turn = Mat4::from_translation(at + *goes * gone)
                * Mat4::from_quat(Quat::from_scaled_axis(*spin * gone))
                * Mat4::from_translation(-at);
            bones[j.bone] = on(&bones) * turn * hung;
        }
        Some(bones)
    }
}

/// The place the mesh `name` marks.
fn mark(meshes: &[SubMesh], marks: &[Option<Mat4>], name: &str) -> Option<Mat4> {
    let named = |(sm, m): (&SubMesh, &Option<Mat4>)| m.filter(|_| sm.lower == name);
    meshes.iter().zip(marks).rev().find_map(named)
}

fn first_bone(motion: Option<&Motion>, frame: f32, room: &mut Vec<Mat4>) -> Mat4 {
    sample(motion, frame, room);
    room.first().copied().unwrap_or(Mat4::IDENTITY)
}

/// The one of `points` farthest out over the ground.
fn farthest(points: impl Iterator<Item = Vec3A>) -> Option<Vec2> {
    (points.map(|v| Vec3::from(v).truncate()))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
}

/// Where a swung scythe's links are round its hero. The hand and the chain can turn opposite ways,
/// so what is between two frames is found from where both bring each link, turned about its joint
/// for the chain to keep its length; halfway between two such chords, for it not to jerk.
fn swing_chain(
    sm: &SubMesh,
    motion: &Motion,
    frame: f32,
    mut hand: impl FnMut(f32) -> Mat4,
) -> Vec<Mat4> {
    let mut key = |f: f32| {
        let f = f.clamp(0.0, motion.frames.saturating_sub(1) as f32);
        let mut links = Vec::new();
        sample_skin(sm, Some(motion), f, &mut links);
        let grip = hand(f);
        links.iter_mut().for_each(|m| *m = grip * *m);
        links
    };
    let mut chord = |f: f32| {
        let mut links = key(f.floor() + 1.0);
        blend_bones(&sm.joints, &mut links, &key(f.floor()), 1.0 - f.fract());
        links
    };
    let mut links = chord(frame + 0.5);
    blend_bones(&sm.joints, &mut links, &chord((frame - 0.5).max(0.0)), 0.5);
    links
}

const BLADE: u32 = 13;

/// The middle of a scythe's blade.
fn blade(mesh: &Mesh, at: impl Fn(usize, &tq::c3::Vertex) -> Vec3A) -> Option<Vec3> {
    let of = |(i, v): (usize, &tq::c3::Vertex)| (v.bones[0] == BLADE).then(|| at(i, v));
    let (sum, n) = (mesh.vertices.iter().enumerate())
        .filter_map(of)
        .fold((Vec3A::ZERO, 0.0), |(sum, n), at| (sum + at, n + 1.0));
    (n > 0.0).then(|| (sum / n).into())
}

/// Turns a whole swing about the `grip`, and draws its chain out, by what brings the blade from
/// `was`, where its clip has it as it touches, to `tip`. Gives where the blade comes to be.
fn aim_chain(
    mesh: &Mesh,
    world: &mut [Vec3A],
    grip: Vec3,
    (was, tip): (Vec3, Vec3),
    w: f32,
) -> Option<Vec3> {
    let (was, tip) = (was - grip, tip - grip);
    let (flat, to) = (was.truncate(), tip.truncate());
    let across = to.perp().normalize_or_zero().extend(0.0);
    let pitch = was.z.atan2(flat.length()) - tip.z.atan2(to.length());
    let turn =
        Mat3A::from_axis_angle(across, pitch * w) * Mat3A::from_rotation_z(flat.angle_to(to) * w);
    let long = (tip.length() / was.length().max(1.0)).clamp(0.8, 1.8);
    let long = long.powf(w);
    let grip = Vec3A::from(grip);
    // The blade goes along with the end of the chain, and keeps its size.
    let end = Vec3A::from(blade(mesh, |i, _| world[i])?) - grip;
    for (v, at) in mesh.vertices.iter().zip(world.iter_mut()) {
        let off = *at - grip;
        let out = match v.bones[0] {
            0 => off,
            BLADE => turn * (off + end * (long - 1.0)),
            _ => turn * (off * long),
        };
        *at = grip + out;
    }
    blade(mesh, |i, _| world[i])
}

// The chain runs down -X from the grip to the blade at 252. Translate the
// whole cutting edge together and distribute the pull back along the links.
/// Gives where the middle of the blade comes to be.
fn guide_chain(mesh: &Mesh, world: &mut [Vec3A], tip: Vec3, w: f32) -> Option<Vec3> {
    let mut blade = Vec3A::ZERO;
    let mut count = 0;
    for (v, &at) in mesh.vertices.iter().zip(world.iter()) {
        if v.bones[0] == 13 {
            blade += at;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let blade = blade / count as f32;
    let offset = (Vec3A::from(tip) - blade) * w;
    for (v, at) in mesh.vertices.iter().zip(world) {
        let pull = match v.bones[0] {
            0 => 0.0,
            13 => 1.0,
            _ => (-v.pos.x / 252.0).clamp(0.0, 1.0),
        };
        *at += offset * pull;
    }
    Some((blade + offset).into())
}

/// One mesh to skin.
/// Where the parts of what is in the hands begin (`Skin::part`), after the body's.
const HELD: usize = 1000;

struct Skin<'a> {
    sm: &'a SubMesh,
    of: Of,
    motion: Option<&'a Motion>,
    frame: f32,
    /// The motion it leaves, that one's frame, and how much of it still shows.
    from: Option<(&'a Motion, f32, f32)>,
    /// Which mesh of the body or the hands it is.
    part: usize,
    /// A cast's motion over it.
    cast: Option<&'a Motion>,
    parent: Mat4,
}

#[derive(Clone, Copy, PartialEq)]
enum Of {
    Mount,
    Body,
    Head,
    Held,
}

impl Model {
    pub fn load(vfs: &Vfs, db: &RoleDb, look: &Look) -> Result<Self> {
        let bare = look.body * 1_000_000;
        let [body, head] = [
            (0u8, &db.armor, look.armor, bare),
            (1u8, &db.armet, look.head, 0),
        ]
        .map(|(tag, table, worn, plain)| {
            load_parts(vfs, db, tag, table, bare + worn, plain, false)
        });
        // Its id without the quality, or a steed's without its lineage.
        let ridden_or_held = |tag, table, id: Option<u32>, digits: u32| -> Arc<[SubMesh]> {
            id.and_then(|id| load_parts(vfs, db, tag, table, id, id / digits * digits, true).ok())
                .unwrap_or_default()
        };
        let mount = ridden_or_held(3, &db.mount, look.mount, 100);
        let mount_root = mount.iter().position(|sm| sm.lower == "v_mount");
        Ok(Self {
            look: *look,
            mount_id: look.mount.filter(|_| !mount.is_empty()),
            mount_root,
            body: body?,
            head: head.unwrap_or_default(),
            held: [look.left, look.right].map(|id| {
                let parts = ridden_or_held(2, &db.weapon, id, 10);
                // Older packs only have the Ninja's claw from level 105 onward.
                if parts.is_empty() && matches!(id, Some(616_000..=616_199)) {
                    ridden_or_held(2, &db.weapon, Some(616_200), 10)
                } else {
                    parts
                }
            }),
            mount,
            ..Self::default()
        })
    }

    /// Steed `id` with nobody on it.
    pub fn steed(vfs: &Vfs, db: &RoleDb, id: u32) -> Result<Self> {
        let mut steed = Self {
            look: Look {
                body: 3,
                ..Look::default()
            },
            ..Self::default()
        };
        steed.set_mount(vfs, db, Some(rules::gear::steed_mount_id(id)));
        Ok(steed)
    }

    pub fn look_key(&self) -> Look {
        self.look
    }

    pub fn same_rider(&self, look: &Look) -> bool {
        Look {
            mount: None,
            ..self.look
        } == Look {
            mount: None,
            ..*look
        }
    }

    /// Replaces only the mount parts on this model, keeping rider meshes and reusable clips.
    pub fn set_mount(&mut self, vfs: &Vfs, db: &RoleDb, mount: Option<u32>) {
        if self.look.mount == mount {
            return;
        }
        let was = self.mount_id.is_some();
        let parts = mount
            .and_then(|id| load_parts(vfs, db, 3, &db.mount, id, id / 100 * 100, true).ok())
            .unwrap_or_default();
        self.look.mount = mount;
        self.mount_root = parts.iter().position(|sm| sm.lower == "v_mount");
        self.mount_id = mount.filter(|_| !parts.is_empty());
        self.mount = parts;
        let now = self.mount_id.is_some();
        self.clips = std::mem::take(&mut self.clips)
            .into_iter()
            .filter_map(|(k, v)| match (was, now) {
                _ if k == VAULT => Some((k, v)),
                (false, true) if k < ON_FOOT && !matches!(k, 110 | 111 | 120 | 121) => {
                    Some((ON_FOOT | k, v))
                }
                (true, _) if k & ON_FOOT != 0 && k != HOLD => {
                    Some((if now { k } else { k & !ON_FOOT }, v))
                }
                _ => None,
            })
            .collect();
        self.ready = None;
    }

    /// Returns an unmounted copy sharing the rider's body, head, and weapon meshes.
    pub fn without_mount(&self) -> Self {
        Self {
            look: Look {
                mount: None,
                ..self.look
            },
            body: self.body.clone(),
            head: self.head.clone(),
            held: self.held.clone(),
            bend_legs: self.bend_legs.clone(),
            ..Self::default()
        }
    }

    /// Loads a `C3DTaskNpc` model from `npc.ini` + `3DSimpleObj.ini` for `NpcType<look>`, or a
    /// hero's from `NpcX.ini`.
    pub fn npc(vfs: &Vfs, db: &RoleDb, look: u32) -> Result<Self> {
        if let Some(figure) = db.figures.get(&look) {
            return Self::load(vfs, db, &figure.look);
        }
        let spec = db
            .npcs
            .get(&look)
            .with_context(|| format!("no NpcType{look}"))?;
        let shared_clips = if let Some(cached) = db.npc_clips_cache.lock().unwrap().get(&look) {
            Arc::clone(cached)
        } else {
            let built: Arc<[(u32, Arc<Clip>)]> = (NPC_STANDBY..)
                .zip(spec.motions)
                .filter_map(|(action, key)| {
                    let mut tracks = motions(db, db.motions.get(&key)?)?;
                    if action == NPC_STANDBY {
                        tracks.iter_mut().for_each(Motion::close_loop);
                    }
                    let clip = Clip {
                        frames: longest(&tracks)?,
                        tracks,
                        ..Clip::default()
                    };
                    Some((action, Arc::new(clip)))
                })
                .collect();
            db.npc_clips_cache
                .lock()
                .unwrap()
                .insert(look, Arc::clone(&built));
            built
        };
        let clips = shared_clips
            .iter()
            .map(|(action, clip)| (*action, Some(Arc::clone(clip))))
            .collect();
        Ok(Self {
            look: Look {
                body: look,
                ..Look::default()
            },
            body: load_parts(
                vfs,
                db,
                4,
                &db.simple_objs,
                spec.simple_id,
                spec.simple_id,
                false,
            )?,
            clips,
            ..Self::default()
        })
    }

    fn have(&self, action: u32) -> Option<&Clip> {
        self.clips.get(&action)?.as_deref()
    }

    pub fn has_clip(&self, action: u32) -> bool {
        self.have(action).is_some()
    }

    /// What it holds in its right hand and in its left.
    pub fn hands(&self) -> [Option<u32>; 2] {
        [self.look.right, self.look.left]
    }

    pub fn look(&self) -> u32 {
        self.look.body
    }

    pub fn stance(&self) -> u32 {
        self.look.stance
    }

    /// How blow `action` strikes.
    pub fn stroke(&self, action: u32) -> rules::stroke::Stroke {
        let Look { stance, body, .. } = self.look;
        rules::stroke::of(stance, body, action, self.has_mount())
    }

    pub fn armor(&self) -> u32 {
        self.look.armor
    }

    pub fn right_id(&self) -> Option<u32> {
        self.look.right
    }

    pub fn left_id(&self) -> Option<u32> {
        self.look.left
    }

    /// `CRole::SetActionData` puts the scythe away in gestures: its chain has no motion for them.
    fn stows_weapon(&self, action: u32) -> bool {
        self.look.stance == SCYTHE && action != rules::hero::SIT && is_gesture(action)
    }

    /// It comes back once the hands are nearly down again.
    fn weapon_stowed(&self, pose: &Pose) -> bool {
        self.stows_weapon(pose.action)
            || pose
                .fade
                .is_some_and(|(from, _, weight)| weight > 0.15 && self.stows_weapon(from))
    }

    pub fn glow_parts(&self, pose: &Pose) -> [(&'static str, Option<u32>); 3] {
        let right = self.look.right.filter(|_| !self.weapon_stowed(pose));
        [
            ("body", (self.look.armor != 0).then_some(self.look.armor)),
            ("r_weapon", right),
            ("l_weapon", self.look.left),
        ]
    }

    pub fn part_matrix(&self, part: &str, dummy: Option<&str>) -> Mat4 {
        let on_body = |name| mark(&self.body, &self.marks, name);
        let hand = ["l_weapon", "r_weapon"].iter().position(|&p| p == part);
        dummy
            .and_then(|name| {
                hand.and_then(|i| mark(&self.held[i], &self.held_marks[i], name))
                    .or_else(|| on_body(name))
            })
            .or_else(|| match part {
                "r_weapon" if self.look.stance != 500 => on_body("v_r_weapon"),
                "r_weapon" | "l_weapon" => on_body("v_l_weapon"),
                "armet" => on_body("v_armet"),
                _ => None,
            })
            .unwrap_or(Mat4::IDENTITY)
    }

    fn clip_key(&self, mount_id: Option<u32>, action: u32) -> ClipKey {
        (
            self.look.body,
            self.look.armor,
            self.look.stance,
            self.look.left,
            self.look.right,
            mount_id,
            action,
        )
    }

    pub fn clip(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> Option<&Clip> {
        if self.clips.contains_key(&action) {
            return self.have(action);
        }
        let key = self.clip_key(self.mount_id, action);
        if let Some(cached) = db.clip_cache.lock().unwrap().get(&key) {
            self.clips.insert(action, cached.clone());
            return self.have(action);
        }
        // A stride leads into the one on the other foot.
        let feet = [action, action ^ 1];
        let both = matches!(action, 110 | 111 | 120 | 121);
        let mut built = [None, None];
        for (slot, &foot) in built.iter_mut().zip(&feet[..1 + usize::from(both)]) {
            *slot = self.read_clip(vfs, db, foot, self.mount_id);
        }
        if both && let [Some(a), Some(b)] = &mut built {
            let ([al, ar], [bl, br]) = (&mut a.held, &mut b.held);
            for (left, right) in [
                (&mut a.tracks, &mut b.tracks),
                (&mut a.mount, &mut b.mount),
                (al, bl),
                (ar, br),
            ] {
                for (l, r) in left.iter_mut().zip(right) {
                    l.lead_into(r);
                    r.lead_into(l);
                    l.round(r);
                }
            }
        }
        let mut cache = db.clip_cache.lock().unwrap();
        for (foot, clip) in feet.into_iter().take(1 + usize::from(both)).zip(built) {
            let shared = clip.map(Arc::new);
            cache.insert(self.clip_key(self.mount_id, foot), shared.clone());
            self.clips.insert(foot, shared);
        }
        drop(cache);
        self.have(action)
    }

    fn stand_in(&self, db: &RoleDb, action: u32) -> Option<(u32, u32)> {
        let stance = self.look.stance;
        // `C3DRoleDataX::GetBodyMotionTransIndex`: what stands in for a motion a weapon lacks.
        // Bodies without weapons do without, so that a monster falls back to a motion it has.
        match (stance, action) {
            (0, _) => None,
            // 5939 keeps Twilight Dance only in 679.
            (678, 951) => Some((679, action)),
            (rules::gear::PISTOL_STANCE, 404..=406) => Some((675, action - 3)),
            // Only the ninja's bodies have the spin: the table has the rest swing.
            (_, 912) if !matches!(stance, 601 | 612) => Some((601, 912)),
            // The table has Fatal Strike's blades swing for the lunge.
            (679, 913) => Some((612, 913)),
            // The table has throwing knives stand still for Rapid Fire and its like.
            (676 | 677, 620) => Some((676, 401)),
            (676 | 677, 630) => Some((676, 300)),
            _ => db
                .motion_stances
                .get(&(stance * 10_000 + action))
                .map(|key| (key / 10_000, key % 10_000)),
        }
    }

    fn read_clip(
        &self,
        vfs: &Vfs,
        db: &RoleDb,
        action: u32,
        mount_id: Option<u32>,
    ) -> Option<Clip> {
        let (look, stance) = (self.look.body, self.look.stance);
        if action == LOADS {
            return self.loads(db);
        }
        // The rapier's own clips are all on foot; a rider's know the pistol, but never aim it.
        let action = match (mount_id, stance, action) {
            (Some(_), ..) if rules::gear::fires(stance, action).is_some() => {
                return self.aims_riding(vfs, db, action, mount_id);
            }
            (Some(_), rules::gear::PISTOL_STANCE, 404..=406) => action - 3,
            _ => action,
        };
        let stand_in = self.stand_in(db, action);
        let partner = match (stance, action) {
            (SCYTHE, _) if let Some((SCYTHE, act)) = stand_in => act,
            (676 | 677, 404 | 620) => 401,
            (676 | 677, 630) => 300,
            (_, 110 | 111 | 120 | 121) => action ^ 1,
            (_, 404..=409) => 401 + (action - 401) % 3,
            _ => action,
        };
        // Never fall back to unmounted clips when mounted: an unmounted standing pose on
        // top of v_mount makes the rider stand upright on the saddle.
        let tracks = [(stance, action)]
            .into_iter()
            .chain(stand_in)
            .chain([(0, action), (0, partner)])
            .find_map(|(s, a)| motions(db, db.motion_path(look, s, a, mount_id)?));
        let mut tracks = tracks?;
        if stance == rules::gear::PISTOL_STANCE && (404..=406).contains(&action) {
            self.grip_pistol(db, mount_id, &mut tracks);
        }
        let mount = mount_id.and_then(|id| {
            let order: &[u32] = match action {
                // Mounts lack a rush clip for Blade Tempest (928 maps to standing attack 401).
                928 => &[CHARGE, action, partner, STAND],
                _ => &[action, partner, STAND],
            };
            let mut prev = u32::MAX;
            order
                .iter()
                .copied()
                .filter(|&a| {
                    let keep = a != prev;
                    prev = a;
                    keep
                })
                .filter_map(|a| db.mount_motion_path(id, a))
                .find_map(|path| motions(db, path))
        });
        let mount = mount.unwrap_or_default();
        let frames = longest(&tracks)?;
        let held = [self.look.left, self.look.right]
            .map(|id| db.weapon_motion(look, id, action, partner, mount_id.is_some()));
        let mut clip = Clip {
            frames,
            tracks,
            mount,
            held,
        };
        // A strong steed's charge has fewer frames than its rider's; the two end together.
        if action == CHARGE && mount_id.is_some() {
            for track in clip.all() {
                track.stretch(frames);
                track.close_loop();
            }
        } else {
            clip.mount.iter_mut().for_each(|m| m.stretch(frames));
        }
        // The table has a scythe's first blow for the vortex, cut off by its few frames: the chain
        // stays flung out instead.
        if action == 912 && stance == SCYTHE {
            const FLUNG: f32 = 13.0;
            for track in clip.held.iter_mut().flatten() {
                let mut links = Vec::new();
                track.pose(FLUNG, &mut links);
                *track = Motion::of_frames(std::iter::once(links));
            }
        }
        // The vortex's spin: between its few frames, far apart, a body would shrink.
        if action == 912 && mount_id.is_none() {
            for track in &mut clip.tracks {
                track.unwind();
            }
            clip.all().for_each(Motion::close_loop);
        }
        if action == STAND {
            clip.all().for_each(Motion::close_loop);
        }
        if let Some(fires) = rules::gear::fires(stance, action) {
            self.kicks(&mut clip, fires);
        }
        Some(clip)
    }

    /// The rapier's own clips know no pistol: the left hand holds it as when it aims.
    fn grip_pistol(&self, db: &RoleDb, mount: Option<u32>, tracks: &mut [Motion]) {
        const AIMS: f32 = 6.0;
        let aim = db
            .motion_path(
                self.look.body,
                rules::gear::PISTOL_STANCE,
                rules::gear::PISTOL_CLIP,
                mount,
            )
            .and_then(|path| motions(db, path));
        let trunk = self.body.iter().position(|sm| !sm.dummy);
        let grip = self.body.iter().position(|sm| sm.lower == "v_l_weapon");
        let (Some(aim), Some(trunk), Some(grip)) = (aim, trunk, grip) else {
            return;
        };
        let mut bones = Vec::new();
        let mut hand = |motion: Option<&Motion>, frame| {
            sample_skin(&self.body[trunk], motion, frame, &mut bones);
            let rig = Rig::of(bones.len())?;
            bones.get(rig.arms[0].start + HAND).copied()
        };
        let Some(aiming) = hand(aim.get(trunk), AIMS) else {
            return;
        };
        let held = aiming.inverse() * first_bone(aim.get(grip), AIMS, &mut Vec::new());
        let Some(swing) = tracks.get(trunk) else {
            return;
        };
        let at: Option<Vec<Mat4>> = (0..swing.frames)
            .map(|frame| Some(hand(Some(swing), frame as f32)? * held))
            .collect();
        if let Some((at, track)) = at.zip(tracks.get_mut(grip)) {
            *track = Motion::of_frames(at.into_iter().map(|at| vec![at]));
        }
    }

    /// How a rider shoots: seated as it stands, with the chest and arms of the shot on foot, turned
    /// for the pistol to pass the steed's neck.
    fn aims_riding(&self, vfs: &Vfs, db: &RoleDb, action: u32, mount: Option<u32>) -> Option<Clip> {
        const PAST_NECK: f32 = 40.0;
        let mut seat = self.read_clip(vfs, db, STAND, mount)?;
        let aim = self.read_clip(vfs, db, action, None)?;
        let (trunk, sm) = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy)?;
        let grip = self.body.iter().position(|sm| sm.lower == "v_l_weapon")?;
        let mut room = Vec::new();
        // How far aside from straight ahead the barrel, the hand's own `y`, points on foot.
        let mut aside = |frame| {
            let barrel = first_bone(aim.tracks.get(grip), frame, &mut room).y_axis;
            barrel.x.atan2(-barrel.y)
        };
        let level = aside(rules::gear::fires(self.look.stance, action)?);
        let swings: Vec<f32> = (0..aim.frames).map(|frame| aside(frame as f32)).collect();
        let at = |bone| Some(sm.joints.iter().find(|j| j.bone == bone)?.at);
        let mut poses = Vec::new();
        for (frame, swing) in (0..).zip(swings) {
            let frame = frame as f32;
            // The arm comes back as on foot, wide of the neck by itself.
            let past = 1.0 - crate::air::smooth(0.3, 1.4, swing - level);
            let turn = PAST_NECK.to_radians() * past;
            let root = self.mount_root(Some(&seat), None, frame, &mut room);
            let upper = UpperPose {
                action,
                frame,
                weight: 1.0,
                turn: PAST_NECK * past,
            };
            let ridden = root.x_axis.y.atan2(root.x_axis.x);
            let seated = seat.tracks.get(trunk);
            let cast = Cast::new(sm, trunk, seated, frame, &aim, upper, None, Some(ridden))?;
            let (rig, mut bones) = (cast.rig, cast.over.now);
            // The face stays on the foe, and what throws the barrel in at the neck throws it out.
            let hand = rig.arms[0].start + HAND;
            let out = swing - level;
            let barrel = out.max(-0.6 * out) + level * (1.0 - past) - swing - turn;
            for (part, by) in [
                (rig.head..rig.head + 1, -turn),
                (hand..rig.arms[0].end, barrel),
            ] {
                let pivot = bones[part.start].transform_point3(at(part.start)?);
                let back = rot_around(pivot, Vec3::Z, by);
                bones[part].iter_mut().for_each(|b| *b = back * *b);
            }
            poses.push((rig, bones));
        }
        for (i, track) in self.posed(trunk, &aim.tracks, &poses) {
            *seat.tracks.get_mut(i)? = track;
        }
        Some(Clip {
            frames: aim.frames,
            held: aim.held,
            ..seat
        })
    }

    /// A pistol's kick, as it goes off at frame `fires`: the barrel flies up, the elbow gives, and he
    /// rocks back from it.
    fn kicks(&self, clip: &mut Clip, fires: f32) -> Option<()> {
        /// How much of it shows in each frame from there on.
        const FADES: [f32; 6] = [0.0, 1.0, 0.8, 0.45, 0.2, 0.06];
        const RISE: f32 = 0.6;
        const ROCK: f32 = 0.09;
        /// In arms' lengths.
        const BACK: f32 = 0.26;
        const UP: f32 = 0.12;
        let (trunk, sm) = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy)?;
        let grip = self.body.iter().position(|sm| sm.lower == "v_l_weapon")?;
        let barrel = first_bone(clip.tracks.get(grip), fires, &mut Vec::new()).y_axis;
        let ahead = barrel.truncate().with_z(0.0).normalize();
        let up = Vec3::NEG_Z;
        let tips = ahead.cross(up);
        let mut poses = Vec::new();
        for frame in 0..clip.frames {
            let mut bones = Vec::new();
            sample_skin(sm, clip.tracks.get(trunk), frame as f32, &mut bones);
            let rig = Rig::of(bones.len())?;
            let k = (frame.checked_sub(fires as u32))
                .and_then(|on| FADES.get(on as usize))
                .map_or(0.0, |k| *k);
            let at = |bones: &[Mat4], bone: usize| {
                let joint = sm.joints.iter().find(|j| j.bone == bone)?;
                Some(bones[bone].transform_point3(joint.at))
            };
            if k > 0.0 {
                let rock = rot_around(at(&bones, rig.spine)?, tips, ROCK * k);
                (bones[rig.spine..rig.cape.end].iter_mut()).for_each(|b| *b = rock * *b);
                let arm = rig.arms[0].clone();
                let joints = [UPPER_ARM, FOREARM, HAND].map(|part| at(&bones, arm.start + part));
                let [shoulder, elbow, wrist] = [joints[0]?, joints[1]?, joints[2]?];
                let reach = shoulder.distance(elbow) + elbow.distance(wrist);
                let to = wrist + (up * UP - ahead * BACK) * reach * k;
                let [upper, fore] = bent([shoulder, elbow, wrist], to, -up * k);
                let moved = |at: Vec3, turn: Quat, from: Vec3| {
                    Mat4::from_translation(at)
                        * Mat4::from_quat(turn)
                        * Mat4::from_translation(-from)
                };
                let upper = moved(shoulder, upper, shoulder);
                let fore = moved(upper.transform_point3(elbow), fore, elbow);
                let rise = Quat::from_axis_angle(tips, RISE * k);
                let hand = moved(fore.transform_point3(wrist), rise, wrist);
                bones[arm.start + UPPER_ARM] = upper * bones[arm.start + UPPER_ARM];
                bones[arm.start + FOREARM] = fore * bones[arm.start + FOREARM];
                bones[arm.start + HAND..arm.end]
                    .iter_mut()
                    .for_each(|b| *b = hand * *b);
            }
            poses.push((rig, bones));
        }
        for (i, track) in self.posed(trunk, &clip.tracks, &poses) {
            *clip.tracks.get_mut(i)? = track;
        }
        Some(())
    }

    /// The motions of the body in `poses`, a frame each, and of what its hands and head hold in
    /// `was`, by their parts.
    fn posed(
        &self,
        trunk: usize,
        was: &[Motion],
        poses: &[(&'static Rig, Vec<Mat4>)],
    ) -> Vec<(usize, Motion)> {
        let sm = &self.body[trunk];
        let bare = sm.mesh.initial.inverse();
        let mut room = Vec::new();
        let mut motion = |(i, part): (usize, &SubMesh)| {
            let on = |rig: &Rig| match part.lower.as_str() {
                "v_l_weapon" => Some(rig.arms[0].start + HAND),
                "v_r_weapon" => Some(rig.arms[1].start + HAND),
                "v_armet" => Some(rig.head),
                _ => None,
            };
            let frames = (0..).zip(poses).map(|(frame, (rig, bones))| {
                if i == trunk {
                    return Some(bones.iter().map(|b| *b * bare).collect());
                }
                let (bone, frame) = (on(rig)?, frame as f32);
                let mut before = Vec::new();
                sample_skin(sm, was.get(trunk), frame, &mut before);
                let held = first_bone(was.get(i), frame, &mut room);
                Some(vec![bones[bone] * before[bone].inverse() * held])
            });
            let frames: Vec<_> = frames.collect::<Option<_>>()?;
            Some((i, Motion::of_frames(frames.into_iter())))
        };
        self.body
            .iter()
            .enumerate()
            .filter_map(&mut motion)
            .collect()
    }

    /// How the hero loads its pistol, made from how it stands in a fight: it turns the pistol up before its
    /// chest, puts up what the other hand holds, takes powder and ball from its belt, rams them
    /// down, draws and levels the pistol again.
    fn loads(&self, db: &RoleDb) -> Option<Clip> {
        const AIMS: f32 = 6.0;
        const FRAME_MS: f64 = 33.0;
        let clip = |action| {
            let stance = rules::gear::PISTOL_STANCE;
            motions(db, db.motion_path(self.look.body, stance, action, None)?)
        };
        let (still, calm, aim) = (
            clip(crate::hero::BATTLE_STAND)?,
            clip(STAND)?,
            clip(rules::gear::PISTOL_CLIP)?,
        );
        let (trunk, sm) = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy)?;
        let (mut bones, mut aiming) = (Vec::new(), Vec::new());
        sample_skin(sm, still.get(trunk), 0.0, &mut bones);
        sample_skin(sm, aim.get(trunk), AIMS, &mut aiming);
        let rig = Rig::of(bones.len()).filter(|_| aiming.len() == bones.len())?;
        let at = |bone: usize| {
            let joint = sm.joints.iter().find(|j| j.bone == bone)?;
            Some(bones[bone].transform_point3(joint.at))
        };
        let arm = |side: usize| {
            let part = |part| at(rig.arms[side].start + part);
            Some([part(UPPER_ARM)?, part(FOREARM)?, part(HAND)?])
        };
        let arms = [arm(0)?, arm(1)?];
        let pivots = [
            at(rig.spine)?,
            at(rig.mid_spine)?,
            at(rig.chest)?,
            at(rig.head)?,
        ];
        let up = Vec3::NEG_Z;
        let across = (arms[0][0] - arms[1][0]).with_z(0.0).normalize();
        let ahead = up.cross(across);
        let reach = arms[0][0].distance(arms[0][1]) + arms[0][1].distance(arms[0][2]);
        let chest = (arms[0][0] + arms[1][0]) / 2.0;
        // Where his face looks: at rest, square to his shoulders.
        let rest = |bone: usize| Some(sm.joints.iter().find(|j| j.bone == bone)?.at);
        let shoulder = |side: usize| rest(rig.arms[side].start + UPPER_ARM);
        let front = (rest(rig.head)? - rest(rig.pelvis)?).cross(shoulder(0)? - shoulder(1)?);
        let face = bones[rig.head].transform_vector3(front).truncate();
        // From how the hand is to how it holds the pistol level, straight ahead.
        let hand = rig.arms[0].start + HAND;
        let turn = |m: &Mat4| m.to_scale_rotation_translation().1;
        let faces = Quat::from_rotation_z(across.y.atan2(across.x));
        let level = faces * turn(&aiming[hand]) * turn(&bones[hand]).inverse();

        // Where the other hand's weapon hangs in peace, from where it is held.
        let mark = self.body.iter().position(|sm| sm.lower == "v_r_weapon")?;
        let mut calms = Vec::new();
        sample_skin(sm, calm.get(trunk), 0.0, &mut calms);
        let held = first_bone(still.get(mark), 0.0, &mut Vec::new());
        let hung = bones[rig.pelvis]
            * calms.get(rig.pelvis)?.inverse()
            * first_bone(calm.get(mark), 0.0, &mut Vec::new());
        let hilt = hung.transform_point3(held.inverse().transform_point3(arms[1][2])) - chest;
        let hilt = Vec3::new(hilt.dot(across), hilt.dot(ahead), hilt.dot(up)) / reach;

        let frames = (rules::gear::Cylinder::LOAD_MS / FRAME_MS) as u32;
        let key = |frame: u32| Loading::at(frame as f32 / (frames - 1) as f32, hilt);
        let turns: Vec<Vec<Mat4>> = (0..frames)
            .map(|frame| {
                let key = key(frame);
                let mut turns = vec![Mat4::IDENTITY; bones.len()];
                for (side, (joints, (to, w))) in arms.iter().zip(key.hands).enumerate() {
                    let &[shoulder, elbow, wrist] = joints;
                    let to = chest + (across * to.x + ahead * to.y + up * to.z) * reach;
                    let out = if side == 0 { across } else { -across };
                    let pull = (out - up * 1.2) * w;
                    let [upper, fore] = bent(*joints, wrist.lerp(to, w), pull);
                    let moved = |at: Vec3, turn: Quat, from: Vec3| {
                        Mat4::from_translation(at)
                            * Mat4::from_quat(turn)
                            * Mat4::from_translation(-from)
                    };
                    let upper = moved(shoulder, upper, shoulder);
                    let forearm = moved(upper.transform_point3(elbow), fore, elbow);
                    let held = if side == 0 {
                        let raised = Quat::from_axis_angle(ahead, key.tilt)
                            * Quat::from_axis_angle(across, key.raise);
                        Quat::IDENTITY.slerp(raised * level, w)
                    } else {
                        fore
                    };
                    let arm = rig.arms[side].clone();
                    turns[arm.start + UPPER_ARM] = upper;
                    turns[arm.start + FOREARM] = forearm;
                    let held = moved(forearm.transform_point3(wrist), held, wrist);
                    turns[arm.start + HAND..arm.end].fill(held);
                }
                // Back, shoulders and head bend one from the other.
                const BENDS: [f32; 4] = [0.14, 0.14, 0.12, 0.5];
                let spine = [rig.spine, rig.mid_spine, rig.chest, rig.head];
                let pistol = chest + (across * key.hands[0].0.x + ahead * key.hands[0].0.y) * reach;
                let aside = face.angle_to((pistol - pivots[3]).truncate());
                let mut bend = Mat4::IDENTITY;
                let mut bends = BENDS
                    .iter()
                    .zip(spine)
                    .zip(pivots)
                    .map(|((by, bone), pivot)| {
                        bend *= rot_around(pivot, across, -by * key.stoop);
                        if bone == rig.head {
                            bend *= rot_around(pivot, Vec3::Z, aside * key.stoop);
                        }
                        (bone, bend)
                    });
                let bends: [(usize, Mat4); 4] = std::array::from_fn(|_| bends.next().unwrap());
                for (bone, turn) in turns.iter_mut().enumerate() {
                    let above = bends.iter().filter(|&&(from, _)| match from == rig.head {
                        true => bone == rig.head,
                        false => (from..rig.cape.end).contains(&bone),
                    });
                    if let Some((_, bend)) = above.last() {
                        *turn = *bend * *turn;
                    }
                }
                turns
            })
            .collect();
        let mut raw = Vec::new();
        let tracks = (still.iter().zip(self.body.iter())).map(|(track, sm)| {
            track.pose(0.0, &mut raw);
            let on = match sm.lower.as_str() {
                "v_l_weapon" => Some(hand),
                "v_armet" => Some(rig.head),
                _ => None,
            };
            let whole = raw.len() == bones.len();
            Motion::of_frames(turns.iter().zip(0..).map(|(turns, frame)| {
                if sm.lower == "v_r_weapon" {
                    let held = turns[rig.arms[1].start + HAND] * held;
                    return vec![blend_mat(held, hung, key(frame).hung, None)];
                }
                let turned = |(bone, at): (usize, &Mat4)| match on {
                    Some(on) => turns[on] * *at,
                    None if whole => turns[bone] * *at,
                    None => *at,
                };
                raw.iter().enumerate().map(turned).collect()
            }))
        });
        Some(Clip {
            frames,
            tracks: tracks.collect(),
            ..Clip::default()
        })
    }

    pub fn frames(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> u32 {
        if let Some(bare) = self.bare(action, self.drawn) {
            return bare.frames;
        }
        self.clip(vfs, db, action).map_or(1, |c| c.frames)
    }

    /// Loads the upright stand clip used while dangling: unarmed stance 0 keeps crossed-arm
    /// stances (Pirate, Assassin) and raised spears open; the scythe keeps its own chain stand.
    pub fn ensure_hold_clip(&mut self, vfs: &Vfs, db: &RoleDb) {
        self.clip(vfs, db, STAND);
        self.clips.entry(HOLD).or_insert_with(|| {
            if self.look.stance == SCYTHE || self.look.stance == 0 || self.mount_id.is_some() {
                return None;
            }
            Some(Arc::new(Clip {
                tracks: motions(db, db.motion_path(self.look.body, 0, STAND, None)?)?,
                ..Clip::default()
            }))
        });
    }

    /// Keeps the weapons a hero stands with put away where they are through `action`, which it
    /// does with empty hands.
    pub fn put_away(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) {
        self.clip(vfs, db, STAND);
        let sheaths = match self.sheaths {
            Some(sheaths) => sheaths,
            None => *self.sheaths.insert(self.find_sheaths().unwrap_or_default()),
        };
        if action != STAND && sheaths != [None; 2] {
            self.clips.entry(BARE | action).or_insert_with(|| {
                let tracks = motions(db, db.motion_path(self.look.body, 0, action, None)?)?;
                Some(Arc::new(Clip {
                    frames: longest(&tracks)?,
                    tracks,
                    ..Clip::default()
                }))
            });
        }
    }

    /// The empty-handed motion it does `action` with, if its weapons stay put away through it.
    fn bare(&self, action: u32, drawn: bool) -> Option<&Clip> {
        let away = self.sheaths.is_some() && !drawn && self.mount.is_empty();
        away.then(|| self.have(BARE | action)).flatten()
    }

    fn find_sheaths(&self) -> Option<[Option<usize>; 2]> {
        /// How far from its hand's middle a weapon is put away, in the model's units.
        const AWAY: f32 = 14.0;
        // The scythe's place is off its hand, where its chain begins.
        if self.look.stance == SCYTHE {
            return None;
        }
        let stand = self.have(STAND)?;
        let (i, body) = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy)?;
        let pose = |frame| {
            let mut bones = Vec::new();
            sample_whole(body, stand.tracks.get(i), frame, &mut bones);
            bones
        };
        let (first, later) = (pose(0.0), pose(stand.frames as f32 / 2.0));
        let rig = Rig::of(first.len())?;
        let joints = Joints::of(body, &first);
        Some([0, 1].map(|side| {
            let name = ["v_l_weapon", "v_r_weapon"][side];
            if self.held[side].is_empty() {
                return None;
            }
            let i = self.body.iter().position(|sm| sm.lower == name)?;
            let at = |frame| {
                dummy_matrix(
                    &self.body[i],
                    Some(stand),
                    Some(stand),
                    i,
                    frame,
                    &mut Vec::new(),
                )
            };
            let (at, then) = (at(0.0), at(stand.frames as f32 / 2.0));
            let hand = joints.center(rig.arms[side].start + HAND)?;
            let off = at.w_axis.truncate().distance(hand);
            if off < AWAY {
                return None;
            }
            let moves = |b: usize| {
                let there = later[b] * first[b].inverse() * at;
                there.w_axis.distance(then.w_axis) + 10.0 * there.z_axis.distance(then.z_axis)
            };
            [rig.chest, rig.pelvis]
                .into_iter()
                .filter(|&b| turns(&first[b]) && turns(&later[b]))
                .min_by(|&a, &b| moves(a).total_cmp(&moves(b)))
        }))
    }

    pub fn has_mount(&self) -> bool {
        self.mount_id.is_some()
    }

    pub fn vault(
        &mut self,
        db: &RoleDb,
        action: u32,
        offset: &mut MountOffset,
        weight: f32,
        phase: f32,
    ) {
        // The unarmed jump tucks the knees without the weapon-specific somersault.
        let jump = self.clips.entry(VAULT).or_insert_with(|| {
            let tracks = motions(db, db.motion_path(self.look.body, 0, JUMP, None)?)?;
            Some(Arc::new(Clip {
                frames: longest(&tracks)?,
                tracks,
                ..Clip::default()
            }))
        });
        let last = jump.as_ref().map_or(0, |c| c.frames.saturating_sub(1)) as f32;
        self.clip(&db.vfs, db, action);
        if offset.seat == 0.0 {
            self.load_on_foot(&db.vfs, db, action);
        }
        let weight = weight * (1.0 - offset.seat);
        offset.rider_blend = Some((VAULT, last * phase, weight));
    }

    fn load_on_foot(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) {
        let key = ON_FOOT | action;
        if self.mount_id.is_some() && !self.clips.contains_key(&key) {
            let cache_key = self.clip_key(None, action);
            let cached = db.clip_cache.lock().unwrap().get(&cache_key).cloned();
            let clip = match cached {
                Some(c) => c,
                None => {
                    let built = self.read_clip(vfs, db, action, None).map(Arc::new);
                    db.clip_cache
                        .lock()
                        .unwrap()
                        .insert(cache_key, built.clone());
                    built
                }
            };
            self.clips.insert(key, clip);
        }
    }

    /// Loads the unmounted jump clip so classes that somersault (ninja, monk, pirate)
    /// finish their flip cleanly when mounting in mid-air.
    pub fn ensure_air_jump_clip(&mut self, vfs: &Vfs, db: &RoleDb) {
        self.load_on_foot(vfs, db, JUMP);
    }

    pub fn weapon_grip(&self, pose: &Pose, left: bool) -> Option<Vec2> {
        let hand = if left { "v_l_weapon" } else { "v_r_weapon" };
        let i = self.body.iter().position(|sm| sm.lower == hand)?;
        let (clip, stand) = (self.have(pose.action), self.have(STAND));
        let mut room = Vec::new();
        let mount_root = self.mount_root(clip, stand, pose.frame, &mut room);
        let grip = mount_root * dummy_matrix(&self.body[i], clip, stand, i, pose.frame, &mut room);
        // Throw clips can hide the held weapon with a degenerate grip matrix.
        let q = pose.view().transform_point3(grip.w_axis.truncate());
        q.is_finite()
            .then(|| pose.feet - Vec2::new(0.0, pose.lift) + Vec2::new(q.x, q.z) * pose.scale)
    }

    fn mount_root(
        &self,
        clip: Option<&Clip>,
        stand: Option<&Clip>,
        frame: f32,
        room: &mut Vec<Mat4>,
    ) -> Mat4 {
        let Some(sm) = self.mount_root.map(|i| &self.mount[i]) else {
            return Mat4::IDENTITY;
        };
        first_bone(mount_motion(sm, clip, stand), frame, room) * sm.mesh.initial
    }

    pub fn last_rider_lift(&self) -> f32 {
        self.last_rider_lift
    }

    /// Goes on from how the hero stood in `was`, which it wore until now.
    pub fn take_over(&mut self, was: &mut Self) {
        if self.look.body == was.look.body {
            (self.seen, self.left) = (std::mem::take(&mut was.seen), was.left.take());
        }
    }

    /// `build` into its own mesh, for `view` if only that shows it.
    pub fn rebuild(&mut self, pose: &Pose, look: &Graphics, view: Option<(Vec2, Vec2)>) {
        let mut mesh = std::mem::take(&mut self.mesh);
        let out = anew(&mut mesh);
        out.views.extend(view);
        self.build(pose, look, out);
        self.mesh = mesh;
    }

    /// Skins the model as `pose` has it into world-pixel vertices around its feet.
    pub fn build(&mut self, pose: &Pose, look: &Graphics, out: &mut RoleMesh) {
        let mut room = std::mem::take(&mut self.room);
        let mut marks = std::mem::take(&mut self.marks);
        let mut held_marks = std::mem::take(&mut self.held_marks);
        let mut bend_legs = self.bend_legs.take();
        let (mut kept, mut seen) = (self.left.take(), std::mem::take(&mut self.seen));
        let (bones, others, starts) = (&mut room.bones, &mut room.others, &mut room.starts);
        let view = pose.view();
        let clip = self
            .bare(pose.action, pose.drawn)
            .or(self.have(pose.action));
        let stand = self.have(STAND);
        let shows = |&(_, _, w): &(u32, f32, f32)| w.max(pose.late) > 0.001;
        let drop = pose.mount_offset.filter(|_| !self.mount.is_empty());
        let air = drop.and_then(|m| self.have(ON_FOOT | JUMP).filter(|_| m.unmounted_rider));
        let foot = drop
            .filter(|m| m.seat == 0.0)
            .and_then(|_| self.have(ON_FOOT | pose.action));
        let rider = air.or(foot).or(clip);
        let hold = self.dangle.and_then(|_| self.have(HOLD));
        let frame = if hold.is_some() { 0.0 } else { pose.frame };
        // Mount drops and held figures pose themselves; a cast overlay already blends.
        let gathers = drop.is_some_and(|m| m.seat == 0.0) && pose.fade.is_some();
        let plain = (drop.is_none() || gathers) && self.dangle.is_none() && pose.upper.is_none();
        let fade = match (pose.fade, drop.and_then(|m| m.rider_blend)) {
            (Some(from), _) if plain && shows(&from) => {
                (self.bare(from.0, pose.drawn).or(self.have(from.0))).map(|c| (c, from.1, from.2))
            }
            (_, Some(from)) if shows(&from) => self
                .have(ON_FOOT | from.0)
                .or(self.have(from.0))
                .map(|c| (c, from.1, from.2)),
            _ => None,
        };
        // The clip it left has no place for the weapon.
        let unstowed = pose.fade.is_some_and(|(from, ..)| self.stows_weapon(from));
        // A blow's or a spell's, however much of it shows.
        let swift = pose.action >= BLOWS
            || pose.upper.is_some()
            || pose.fade.is_some_and(|(from, ..)| from >= BLOWS);
        let onto = pose.onto.filter(|_| swift && fade.is_some());
        let motion = |i: usize| {
            let track = [hold, rider, stand]
                .into_iter()
                .find_map(|c| c?.tracks.get(i));
            track.or(self.body[i].own_motion.as_ref())
        };
        // The body itself, whose bones the marked places hang from.
        let trunk = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy);
        // A rider's own motions lie turned by how the steed carries it.
        let ridden = (!self.mount.is_empty()).then(|| {
            let root = self.mount_root(clip, stand, pose.frame, bones);
            root.x_axis.y.atan2(root.x_axis.x)
        });
        let cast = pose
            .upper
            .filter(|u| {
                (self.mount.is_empty() || u.action == LOADS) && u.weight > 0.0 && hold.is_none()
            })
            .and_then(|u| {
                let (i, sm) = trunk?;
                let still = stand.and_then(|c| c.tracks.get(i));
                let still = still.or(sm.own_motion.as_ref());
                Cast::new(
                    sm,
                    i,
                    motion(i),
                    pose.frame,
                    self.have(u.action)?,
                    u,
                    still,
                    ridden,
                )
            });
        let mut skins: Vec<Skin> = Vec::new();
        let (mut body_root, mut saddle) = (Mat4::IDENTITY, 0.0);
        if !self.mount.is_empty() {
            let (clip, frame) = pose
                .mount
                .map_or((clip, pose.frame), |(a, f)| (self.have(a).or(clip), f));
            let from = pose
                .mount_blend
                .filter(shows)
                .and_then(|(a, f, w)| Some((self.have(a)?, f, w)));
            let mut root = self.mount_root(clip, stand, frame, bones);
            if let Some((from, f, w)) = from {
                root = blend_mat(root, self.mount_root(Some(from), stand, f, bones), w, None);
            }
            if air.is_some() {
                let seat = view.transform_point3(root.w_axis.truncate());
                saddle = (-seat.z * pose.scale).max(0.0);
            } else {
                body_root = blend_mat(
                    root,
                    Mat4::IDENTITY,
                    drop.map_or(0.0, |m| 1.0 - m.seat),
                    None,
                );
            }
            skins.extend(self.mount.iter().filter(|sm| !sm.dummy).map(|sm| Skin {
                sm,
                of: Of::Mount,
                part: 0,
                motion: mount_motion(sm, clip, stand),
                frame,
                from: from.and_then(|(c, f, w)| Some((c.mount.get(sm.track)?, f, w))),
                cast: None,
                parent: Mat4::IDENTITY,
            }));
        }
        let rider_lift = drop.map_or(0.0, |m| {
            // Keep the unmounted rider from sinking through the horse's belly on the final
            // frames of descent; ramp the floor from 0 so there is zero pop when G is pressed.
            let floor = saddle * 0.55 * m.drop_t * m.drop_t;
            match air {
                Some(_) => m.rider_lift.max(floor),
                None => m.rider_lift,
            }
        });
        // It goes on from how it was last drawn: another fade may not have been over.
        let whole = plain && (gathers || self.mount.is_empty());
        let live = pose.now > 0.0;
        if let Some(began) = pose.began.filter(|_| live && whole && fade.is_some())
            && kept.as_ref().is_none_or(|l| l.began != began)
        {
            let [was, before] = std::mem::take(&mut seen);
            let fresh = !was.parts.is_empty() && pose.now - was.at < 100.0;
            kept = fresh.then(|| Left::new(began, was, &before, trunk));
        }
        let mut was =
            (kept.as_mut()).filter(|l| whole && fade.is_some() && pose.began == Some(l.began));
        let coasts = (was.as_ref()).and_then(|l| {
            let (i, sm) = trunk?;
            l.trunk(i, &sm.joints, (pose.now - l.began) as f32)
        });
        let mut drawn = if live && self.mount.is_empty() {
            if seen[0].at < pose.now {
                seen.swap(0, 1);
            }
            let mut d = std::mem::take(&mut seen[0]);
            d.at = pose.now;
            d.marks.clear();
            d
        } else {
            Drawn {
                at: pose.now,
                ..Drawn::default()
            }
        };
        let mut drawn_parts = 0usize;
        let late = |bones: usize| {
            let rig = Rig::of(bones).filter(|_| pose.late > 0.0)?;
            Some((rig, pose.late))
        };
        let fading = fade.and_then(|(from, f, w)| {
            let (i, sm) = trunk?;
            let mut fading = Between::new(sm, motion(i), frame, from.tracks.get(i), f, w)?;
            if let Some(coasts) = coasts.as_ref().filter(|c| c.len() == fading.to.len()) {
                fading.from.clone_from(coasts);
                fading.marked = was.as_ref().and_then(|l| l.was.part(i)).map(<[_]>::to_vec);
            }
            let start = onto.map(|f| {
                sample_whole(sm, motion(i), f, starts);
                &starts[..]
            });
            let late = late(fading.now.len());
            carry_bones(&sm.joints, &mut fading.now, start, &fading.from, w, late);
            Some(fading)
        });
        let steps = (fading.as_ref())
            .filter(|_| self.mount.is_empty() && cast.is_none())
            .zip(pose.fade.zip(pose.onto))
            .and_then(|(fading, ((from, ..), onto))| {
                let (i, sm) = trunk?;
                sample_whole(sm, motion(i), onto, others);
                let turned = Mat4::from_rotation_z(-pose.facing_deg.to_radians());
                let slid = pose.slid.map(|on| {
                    let on = Vec3::new(on.x, on.y / TILT_DEG.to_radians().sin(), 0.0);
                    turned.transform_vector3(on) / pose.scale
                });
                let mut still = Vec::new();
                sample_whole(sm, stand.and_then(|c| c.tracks.get(i)), 0.0, &mut still);
                let mut plan = None;
                let was_trunk = was.as_ref().and_then(|l| l.was.part(i)).map(<[_]>::to_vec);
                let was_trunk = was_trunk.as_deref();
                let first = was.as_mut().map_or(&mut plan, |l| &mut l.first);
                let footing = Footing::of(from, pose.action)?;
                let now = was_trunk.unwrap_or(&fading.from);
                fading.steps(others, &still, now, footing, (slid, pose.turned), first)
            });
        let was = was.map(|l| &l.was);
        // The body at the frames its clips have round this one, for its hands to go with it.
        let keys = |clip: Option<&Clip>, frame: f32| {
            let (i, sm) = trunk.filter(|_| swift)?;
            let track = clip?.tracks.get(i);
            let (a, b, t) = track?.between(frame)?;
            let mut keys = Between::new(sm, track, b, track, a, 1.0 - t)?;
            blend_bones(&sm.joints, &mut keys.now, &keys.from, 1.0 - t);
            Some((keys, a, b))
        };
        let now_keys = keys(rider, pose.frame);
        let from_keys = fade.and_then(|(from, f, _)| keys(Some(from), f));
        let swing = |a| matches!(a, 401..=403);
        let mut chain_hand = None;
        marks.clear();
        for (i, sm) in self.body.iter().enumerate() {
            if !sm.dummy {
                marks.push(None);
                skins.push(Skin {
                    sm,
                    of: Of::Body,
                    part: i,
                    motion: motion(i),
                    frame,
                    from: fade.and_then(|(c, f, w)| Some((c.tracks.get(i)?, f, w))),
                    cast: (cast.as_ref())
                        .and_then(|c| c.clip.tracks.get(i).or(sm.own_motion.as_ref())),
                    parent: body_root,
                });
                continue;
            }
            if self.look.stance == SCYTHE
                && sm.lower == "v_r_weapon"
                && (swing(pose.action) || pose.fade.is_some_and(|(a, ..)| swing(a)))
            {
                chain_hand = Some((i, sm));
            }
            let sheath = self.sheaths.and_then(|on| match sm.lower.as_str() {
                "v_l_weapon" => on[0],
                "v_r_weapon" => on[1],
                _ => None,
            });
            let bare = [
                Some(pose.action),
                pose.fade.filter(|_| fade.is_some()).map(|f| f.0),
            ]
            .map(|action| action.is_some_and(|action| self.bare(action, pose.drawn).is_some()));
            let at = if let Some(bone) = sheath
                && bare != [false; 2]
                && let Some((t, body)) = trunk
            {
                // Where it hangs as the hero stands, carried by the body.
                let still = dummy_matrix(sm, stand, stand, i, 0.0, bones);
                sample_whole(body, stand.and_then(|c| c.tracks.get(t)), 0.0, bones);
                let on = bones[bone].inverse() * still;
                let mut at = |away: bool, clip, motion, frame| {
                    if away {
                        sample_whole(body, motion, frame, bones);
                        bones[bone] * on
                    } else {
                        dummy_matrix(sm, clip, stand, i, frame, bones)
                    }
                };
                let now = at(bare[0], rider, motion(t), pose.frame);
                match (&fading, fade) {
                    (Some(fading), Some((clip, f, _))) => {
                        let from = was.and_then(|was| *was.marks.get(i)?);
                        let from =
                            from.unwrap_or_else(|| at(bare[1], Some(clip), clip.tracks.get(t), f));
                        fading.grip(now, from)
                    }
                    _ => now,
                }
            } else if let Some(hold) = hold {
                let motion = hold.tracks.get(i).or(sm.own_motion.as_ref());
                first_bone(motion, 0.0, bones) * sm.mesh.initial
            } else {
                let mut dummy = |clip, frame, keys: &Option<(Between, f32, f32)>| {
                    let mut at = |frame| dummy_matrix(sm, clip, stand, i, frame, bones);
                    match keys {
                        Some((keys, a, b)) => keys.grip(at(*b), at(*a)),
                        None => at(frame),
                    }
                };
                let mut at = dummy(rider, pose.frame, &now_keys);
                if let Some((from, f, w)) = fade
                    && !(unstowed && sm.lower.ends_with("_weapon"))
                {
                    let from = (was.and_then(|was| *was.marks.get(i)?))
                        .unwrap_or_else(|| dummy(Some(from), f, &from_keys));
                    at = match &fading {
                        Some(fading) => fading.grip(at, from),
                        None => blend_mat(at, from, w, None),
                    };
                }
                match &cast {
                    Some(c) => {
                        let upper = dummy_matrix(sm, Some(c.clip), stand, i, c.frame, bones);
                        let upper = c.shift * upper;
                        // While he loads, what his hands and head hold stays on them: the bone it
                        // moves least against changes as he moves.
                        let hand = |side: usize| c.rig.arms[side].start + HAND;
                        let on = match sm.lower.as_str() {
                            _ if pose.upper.is_none_or(|u| u.action != LOADS) => None,
                            "v_l_weapon" => Some(hand(0)),
                            "v_r_weapon" => {
                                let t = c.frame / (c.clip.frames - 1) as f32;
                                let hung = Loading::hung(t) > 0.5;
                                Some(if hung { c.rig.pelvis } else { hand(1) })
                            }
                            "v_armet" => Some(c.rig.head),
                            _ => None,
                        };
                        match on {
                            Some(on) => c.over.grip_on(std::iter::once(on), at, upper),
                            None => c.over.grip(at, upper),
                        }
                    }
                    None => at,
                }
            };
            marks.push(Some(body_root * at));
        }
        if let Some(steps) = &steps {
            for at in marks.iter_mut().flatten() {
                at.w_axis.z += steps.down;
            }
        }
        drawn.marks.clone_from(&marks);
        let mut dangling = None;
        if let Some(dangle) = self.dangle.filter(|_| self.mount.is_empty())
            && let Some((i, sm)) = trunk
        {
            sample_skin(sm, motion(i), frame, bones);
            dangling = dangle_pose(sm, bones, pose.facing_deg, dangle);
        } else if let Some(poise) = pose.poise
            && let Some((i, sm)) = trunk
        {
            let bones = match &fading {
                Some(fading) => &fading.now,
                None => {
                    sample_skin(sm, motion(i), frame, bones);
                    &*bones
                }
            };
            let head = mark(&self.body, &marks, "v_armet").unwrap_or(Mat4::IDENTITY);
            dangling = poise_pose(sm, bones, head, poise);
        }
        if let Some((rig, turns)) = &dangling {
            for (sm, at) in self.body.iter().zip(&mut marks) {
                let sheath = |side: usize| {
                    let on = self.sheaths.filter(|_| self.dangle.is_none());
                    on.and_then(|on| on[side])
                        .unwrap_or(rig.arms[side].start + HAND)
                };
                let bone = match sm.lower.as_str() {
                    "v_armet" => rig.head,
                    "v_l_weapon" => sheath(0),
                    "v_r_weapon" => sheath(1),
                    _ => continue,
                };
                *at = at.map(|at| turns[bone] * at);
            }
        }
        let place = |name| mark(&self.body, &marks, name).unwrap_or(Mat4::IDENTITY);
        skins.extend(self.head.iter().filter(|sm| !sm.dummy).map(|sm| Skin {
            sm,
            of: Of::Head,
            part: 0,
            motion: sm.own_motion.as_ref(),
            frame: pose.frame,
            from: None,
            cast: None,
            parent: place("v_armet"),
        }));
        let left = place("v_l_weapon");
        let right = if self.look.stance == 500 {
            left
        } else {
            place("v_r_weapon")
        };
        for (hand, parent) in [left, right].into_iter().enumerate() {
            held_marks[hand].clear();
            if self.weapon_stowed(pose) {
                continue;
            }
            for (i, sm) in self.held[hand].iter().enumerate() {
                let own = sm.own_motion.as_ref();
                let motion = rider
                    .filter(|_| hold.is_none())
                    .and_then(|c| c.held[hand].get(i))
                    .or(own);
                let from = fade
                    .filter(|_| !unstowed)
                    .and_then(|(c, f, w)| Some((c.held[hand].get(i)?, f, w)));
                if !sm.dummy {
                    skins.push(Skin {
                        sm,
                        of: Of::Held,
                        part: HELD * (hand + 1) + i,
                        motion,
                        frame: pose.frame,
                        from,
                        cast: (cast.as_ref()).and_then(|c| c.clip.held[hand].get(i).or(own)),
                        parent,
                    });
                }
                held_marks[hand].push(sm.lower.starts_with("v_").then(|| {
                    let mut at = first_bone(motion, pose.frame, bones);
                    if let Some((from, f, w)) = from {
                        at = blend_mat(at, first_bone(Some(from), f, bones), w, None);
                    }
                    parent * at * sm.mesh.initial
                }));
            }
        }

        let lean = |height: f32, pitch: f32, roll: f32| {
            if pitch.abs() <= 0.01 && roll.abs() <= 0.01 {
                return Mat4::IDENTITY;
            }
            Mat4::from_translation(Vec3::new(0.0, 0.0, -height))
                * Mat4::from_rotation_y(roll.to_radians())
                * Mat4::from_rotation_x(-pitch.to_radians())
                * Mat4::from_translation(Vec3::new(0.0, 0.0, height))
        };
        let (pitch, roll) = drop.map_or((0.0, 0.0), |m| (m.rider_pitch, m.rider_roll));
        let horse_turn = drop.map_or(0.0, |m| m.horse_turn.to_radians());
        let horse_lean = Mat4::from_rotation_z(horse_turn)
            * lean(38.0, drop.map_or(0.0, |m| m.horse_pitch), 0.0);
        let rider_lean = lean(42.0, pitch, roll);
        // Skin each textured submesh once and reuse its world vertices for both shadow and lit passes.
        skins.retain(|s| s.sm.texture.is_some());
        let world = &mut room.world;
        world.clear();
        // Where the hand and the blade are as a swing's clip has it touch.
        let mut touching = None;
        for s in &skins {
            let (sm, initial) = (s.sm, s.sm.mesh.initial);
            let slack = !swift && self.look.stance == SCYTHE && s.of == Of::Held;
            let sample = match (swift, slack) {
                (true, _) => sample_whole,
                (_, true) => sample_links,
                _ => sample_skin,
            };
            sample(sm, s.motion, s.frame, bones);
            if let Some((i, grip)) = chain_hand.filter(|_| s.of == Of::Held && s.parent == right) {
                let local = right.inverse() * body_root;
                let mut scratch = Vec::new();
                let mut chain =
                    |action, clip, motion: Option<&Motion>, frame, bones: &mut Vec<Mat4>| {
                        let mut hand =
                            |f| local * dummy_matrix(grip, clip, stand, i, f, &mut scratch);
                        if let Some(motion) = motion.filter(|_| swing(action)) {
                            *bones = swing_chain(sm, motion, frame, hand);
                        } else {
                            let grip = hand(frame);
                            bones.iter_mut().for_each(|m| *m = grip * *m);
                        }
                    };
                let held = bones.first().copied();
                chain(pose.action, rider, s.motion, s.frame, bones);
                if let (Some((motion, f, w)), Some((clip, ..)), Some((action, ..))) =
                    (s.from, fade, pose.fade)
                {
                    sample(sm, Some(motion), f, others);
                    chain(action, Some(clip), Some(motion), f, others);
                    blend_bones(&sm.joints, bones, others, w);
                }
                // The handle stays in the hand as drawn, and the chain on the handle.
                if let (Some(held), Some(first)) = (held, sm.joints.get(1))
                    && let Some(&swung) = bones.first()
                {
                    let off = held.transform_point3(first.at) - swung.transform_point3(first.at);
                    for m in bones.iter_mut() {
                        m.w_axis += off.extend(0.0);
                    }
                    bones[0] = held;
                }
                if let Some((action, frame)) = pose.tip.and_then(|tip| tip.touch)
                    && let Some(clip) = self.have(action)
                    && let Some(motion) = clip.held[1].first()
                {
                    let mut links = Vec::new();
                    chain(action, Some(clip), Some(motion), frame, &mut links);
                    let to = s.parent;
                    let hand = dummy_matrix(grip, Some(clip), stand, i, frame, &mut Vec::new());
                    let at = |_, v: &tq::c3::Vertex| to.transform_point3a(skin(&links, initial, v));
                    touching = blade(&sm.mesh, at)
                        .map(|blade| ((body_root * hand).w_axis.truncate(), blade));
                }
            } else if let Some((from, f, w)) = s.from {
                let coasts = (coasts.as_ref()).filter(|_| trunk.is_some_and(|(i, _)| i == s.part));
                let was = coasts
                    .map(|c| &c[..])
                    .or(was.and_then(|was| was.part(s.part)));
                match was.filter(|was| was.len() == bones.len()) {
                    Some(was) => {
                        others.clear();
                        others.extend_from_slice(was);
                    }
                    None => sample(sm, Some(from), f, others),
                }
                let start = onto
                    .filter(|_| matches!(s.of, Of::Held | Of::Body))
                    .map(|frame| {
                        sample(sm, s.motion, frame, starts);
                        &starts[..]
                    });
                if slack {
                    blend_links(&sm.joints, bones, others, w);
                } else {
                    let late = late(bones.len()).filter(|_| s.of == Of::Body);
                    carry_bones(&sm.joints, bones, start, others, w, late);
                }
                if let Some(steps) = steps.as_ref().filter(|_| s.of == Of::Body) {
                    let down = Mat4::from_translation(Vec3::Z * steps.down);
                    for (i, bone) in bones.iter_mut().enumerate() {
                        let leg = steps.legs.iter().find(|(leg, _)| *leg == i);
                        *bone = leg.map_or(down, |(_, step)| *step) * *bone;
                    }
                }
            }
            if s.of == Of::Body
                && let Some(m) = drop.filter(|m| m.bend > 0.0)
                && let Some(rig) = Rig::of(bones.len())
            {
                let legs = match &bend_legs {
                    Some((n, legs)) if *n == bones.len() => legs.clone(),
                    _ => {
                        let pivots = bone_pivots(sm, bones.len());
                        let legs = HipTurn::legs(sm, rig, &pivots, &[]);
                        bend_legs = Some((bones.len(), legs.clone()));
                        legs
                    }
                };
                let hips = HipTurn {
                    yaw: 0.0,
                    rot: Mat4::IDENTITY,
                    legs,
                };
                others.clone_from(bones);
                hips.apply_legs(
                    others,
                    bones,
                    m.bend / (pose.scale * TILT_DEG.to_radians().cos()),
                );
            }
            if let (Some(c), Some(over)) = (&cast, s.cast) {
                sample(sm, Some(over), c.frame, others);
                if s.of != Of::Body {
                    blend_bones(&sm.joints, bones, others, c.over.w);
                } else if bones.len() == others.len() {
                    c.lay(sm, bones, others);
                }
            }
            if live && matches!(s.of, Of::Body | Of::Held) {
                if let Some((part, saved)) = drawn.parts.get_mut(drawn_parts) {
                    *part = s.part;
                    saved.clear();
                    saved.extend_from_slice(bones);
                } else {
                    drawn.parts.push((s.part, bones.clone()));
                }
                drawn_parts += 1;
            }
            if let Some((_, turns)) = dangling.as_ref().filter(|_| s.of == Of::Body) {
                for (bone, turn) in bones.iter_mut().zip(turns) {
                    *bone = *turn * *bone;
                }
            }
            if self.gaze != 0.0 {
                turn_head(sm, self.gaze, bones);
            }
            let lean = if s.of == Of::Mount {
                horse_lean
            } else {
                rider_lean
            };
            let place = lean * s.parent;
            let vertices = sm.mesh.vertices.iter();
            world.extend(vertices.map(|v| place.transform_point3a(skin(bones, initial, v))));
        }
        if let Some(Tip { at: tip, w, high, touch }) = pose.tip
            // A swing that no longer shows aims nothing.
            && (touch.is_none() || touching.is_some())
        {
            // The way in `world` that `view` draws as `tip`.
            let tip = Mat4::from_rotation_z(-pose.facing_deg.to_radians())
                .transform_vector3(Vec3::new(tip.x, -tip.y, 0.0) / pose.scale)
                .truncate();
            let mut first = 0;
            let mut weapon = Vec::new();
            for s in &skins {
                let end = first + s.sm.mesh.vertices.len();
                if s.of == Of::Held && s.parent == right {
                    if let Some(high) = high {
                        let tip = tip.extend(-high);
                        let links = &mut world[first..end];
                        let blade = match touching {
                            Some((hand, was)) => {
                                let grip = right.w_axis.truncate();
                                // From the hand as it touches, wherever it is now.
                                let way = (was - hand + grip, tip - hand + grip);
                                aim_chain(&s.sm.mesh, links, grip, way, w)
                            }
                            None => guide_chain(&s.sm.mesh, links, tip, w),
                        };
                        if let Some(blade) = blade {
                            for mark in held_marks[1].iter_mut().flatten() {
                                mark.w_axis = blade.extend(1.0);
                            }
                        }
                    } else {
                        weapon.push(first..end);
                    }
                }
                first = end;
            }
            let grip = right.w_axis.truncate();
            let far = farthest(weapon.iter().flat_map(|part| &world[part.clone()]).copied())
                .map(|far| far - grip.truncate());
            if let Some(from) = far {
                let to = tip - grip.truncate();
                // Only a scythe's chain draws out.
                let most = if self.look.stance == SCYTHE { 2.4 } else { 1.0 };
                let size = (to.length() / from.length().max(1.0)).clamp(0.3, most);
                let pull = Mat4::from_translation(grip)
                    * Mat4::from_rotation_z(from.angle_to(to) * w)
                    * Mat4::from_scale(Vec3::splat(size.powf(w)))
                    * Mat4::from_translation(-grip);
                for part in weapon {
                    for v in &mut world[part] {
                        *v = pull.transform_point3a(*v);
                    }
                }
                for mark in held_marks[1].iter_mut().flatten() {
                    *mark = pull * *mark;
                }
            }
        }
        // The woman's ghost (99) floats her hem 47–60 px off the ground; she stands like the man's.
        if self.look.body == 99 {
            let low = world.iter().map(|v| v.z).fold(f32::MIN, f32::max);
            world.iter_mut().for_each(|v| v.z -= low);
        }
        // The LoveStone's ends stand off its axis, which shows as it turns.
        if skins.iter().any(|s| s.sm.mesh.flows()) {
            let end = |top: f32| {
                (world.iter().copied())
                    .max_by(|a, b| (a.z * top).total_cmp(&(b.z * top)))
                    .unwrap_or_default()
            };
            let (top, foot) = (end(-1.0), end(1.0));
            let tall = (foot.z - top.z).max(1e-3);
            for v in world.iter_mut() {
                let off = top.lerp(foot, (v.z - top.z) / tall);
                *v -= off.with_z(0.0);
            }
        }

        let light = Mat4::from_rotation_z(-pose.facing_deg.to_radians())
            .transform_point3a(SHADOW_LIGHT.into());
        for shadow in [true, false] {
            let first_vertex = out.vertices.len();
            if !shadow && drop.is_none() && out.hides(pose.feet) {
                let corner = |p: &Vec3A| {
                    let q = view.transform_point3a(*p) * pose.scale;
                    pose.feet + Vec2::new(q.x, q.z - pose.lift)
                };
                let (mut lo, mut hi) = around(&out.vertices);
                for p in world.iter().map(corner) {
                    (lo, hi) = (lo.min(p), hi.max(p));
                }
                out.hidden = out
                    .views
                    .iter()
                    .all(|&view| off_view(view, lo, hi, pose.feet.y));
                out.around = (lo, hi);
            }
            let mut rest = &world[..];
            for s in &skins {
                let sm = s.sm;
                let vertices = &sm.mesh.vertices;
                let mine;
                (mine, rest) = rest.split_at(vertices.len());
                let (feet, lift, jump, alpha) = match drop {
                    None => (pose.feet, pose.lift, pose.lift - pose.ground, 1.0),
                    Some(m) if s.of == Of::Mount => (
                        pose.feet + m.feet,
                        pose.ground + m.horse_lift,
                        m.horse_lift,
                        m.alpha,
                    ),
                    Some(_) => (pose.feet, pose.ground + rider_lift, rider_lift, 1.0),
                };
                if alpha <= 0.0 {
                    continue;
                }
                let bias = if s.of == Of::Head && !shadow {
                    HEAD_DEPTH_BIAS
                } else {
                    0.0
                };
                let nearer = if drop.is_some() {
                    (feet.y - pose.feet.y) * 3f32.sqrt() + (lift - pose.lift) / 3f32.sqrt()
                } else {
                    0.0
                };
                let rise = if shadow { pose.ground } else { lift };
                let screen = |q: Vec3A, uv: Vec2, _: Vec3A, shade: f32| Vertex {
                    pos: [
                        feet.x + q.x * pose.scale,
                        feet.y - rise + q.z * pose.scale,
                        q.y * pose.scale - bias - nearer,
                    ],
                    uv: uv.into(),
                    color: [shade, shade, shade, alpha],
                };
                let first = out.indices.len();
                if shadow {
                    let jump = match drop {
                        Some(_) => jump.max(0.0),
                        None => jump,
                    } / pose.scale;
                    // Standing, the shadow is cast from the client's light 1000 up; lifted off
                    // the ground (a jump), it slides away as under the sun instead of swelling
                    // as that near light would make it.
                    let slide = light * (jump / light.z);
                    let base = out.vertices.len() as u32;
                    out.vertices
                        .extend(vertices.iter().zip(mine).map(|(v, &p)| {
                            let height = ((jump - p.z) / 220.0).clamp(0.0, 1.0);
                            let s = -light.z / (p.z - light.z).max(1.0);
                            let q = (light + (p - light) * s + slide).with_z(0.0);
                            screen(view.transform_point3a(q), v.uv, Vec3A::ZERO, height)
                        }));
                    out.indices
                        .extend(sm.mesh.indices.iter().map(|&i| base + i as u32));
                } else if !out.hidden {
                    room.view.clear();
                    room.view
                        .extend(mine.iter().map(|&p| view.transform_point3a(p)));
                    let tris = sm.mesh.indices.as_chunks().0;
                    if sm.mesh.flows() {
                        let (lo, hi) =
                            mine.iter().fold((Vec3A::MAX, Vec3A::MIN), |(lo, hi), &p| {
                                (lo.min(p), hi.max(p))
                            });
                        let (mid, half) = ((lo + hi) / 2.0, (hi.z - lo.z).max(1e-3) / 2.0);
                        let unturned = view.inverse();
                        let look = Graphics {
                            smoothing: 2,
                            light: 1.0,
                            ..*look
                        };
                        // `fs_water` takes the place in it, the way it faces, its turn and the time.
                        let turn = (pose.facing_deg.rem_euclid(360.0) / 360.0 * 4096.0).floor();
                        let water = |q: Vec3A, _: Vec2, n: Vec3A, _: f32| {
                            let p = (unturned.transform_point3a(q) - mid) / half;
                            let [right, down] = [n.x, n.z].map(|n| n * 0.5 + 0.5);
                            Vertex {
                                color: [right, down, turn + p.y * 0.45 + 0.5, 1.0 + pose.water],
                                ..screen(q, Vec2::new(p.x, p.z), n, 1.0)
                            }
                        };
                        let curves = &mut room.curves;
                        smooth(sm, &room.view, pose.scale, &look, tris, curves, out, water);
                        out.close(crate::kit::SHIELD_WATER, first, true, false);
                        out.batches.last_mut().unwrap().water = true;
                        continue;
                    }
                    smooth(
                        sm,
                        &room.view,
                        pose.scale,
                        look,
                        tris,
                        &mut room.curves,
                        out,
                        screen,
                    );
                }
                out.close(
                    sm.texture.as_deref().unwrap(),
                    first,
                    alpha >= 0.999,
                    shadow,
                );
            }
            if shadow && look.soft_shadows > 0.0 && first_vertex < out.vertices.len() {
                out.shadow_bounds = Some(around(&out.vertices[first_vertex..]));
            }
            if !shadow && !out.hidden {
                out.around = around(&out.vertices[first_vertex..]);
            }
        }
        out.feet = pose.feet.y;
        (self.marks, self.held_marks) = (marks, held_marks);
        self.bend_legs = bend_legs;
        self.last_rider_lift = pose.ground + rider_lift;
        self.left = kept;
        if !live {
            self.seen = seen;
        } else if self.mount.is_empty() {
            drawn.parts.truncate(drawn_parts);
            seen[0] = drawn;
            self.seen = seen;
        }
        self.room = room;
    }
}

fn mount_motion<'a>(
    sm: &'a SubMesh,
    clip: Option<&'a Clip>,
    stand: Option<&'a Clip>,
) -> Option<&'a Motion> {
    [clip, stand]
        .into_iter()
        .find_map(|c| c?.mount.get(sm.track))
        .or(sm.own_motion.as_ref())
}

/// A held item's own model, for its picture in the bag: a weapon, shield or arrow stood up
/// along its longest side, tip up and its flat side to the viewer, turned a little to show it
/// in the round, and leant tip to the top left along its box's diagonal when that shows it
/// clearly larger. Headgear has its icon: its models carry the hair and face under it.
pub struct ItemMesh {
    parts: Arc<[SubMesh]>,
    /// Indices into `parts` that are visible, textured, and non-empty.
    keep: Vec<usize>,
    /// Each kept part's vertices, turned, in view space (x right, y away, z down).
    places: Vec<Vec<Vec3A>>,
    /// Each kept part's triangles shown.
    tris: Vec<Vec<[u16; 3]>>,
    /// Cached bounds of `places`.
    bounds: (Vec3A, Vec3A),
    /// Whether it may lean along its box's diagonal; a garment stands.
    leans: bool,
}

/// The turn that shows a weapon in the round: about its length, then its top away.
const ITEM_SPIN_DEG: f32 = 28.0;
const ITEM_LEAN_DEG: f32 = -12.0;
const ITEM_MIN_SIZE: f32 = 8.0;
/// The GoldHook's model lies this far off its box's axes, where every other stands along one,
/// and its claw is so wide for its handle that its picture is drawn this much taller.
const GOLD_HOOK: u32 = 430140;
const GOLD_HOOK_SLANT_DEG: f32 = 40.0;
const GOLD_HOOK_STRETCH: f32 = 1.6;
/// How much larger a leant model must show to lean.
const ITEM_LEAN_GAIN: f32 = 1.15;
/// The body a garment's picture shows it on.
const GARMENT_BODY: u32 = 3;
/// The part of a garment its picture shows, as shares of its height from the top of the head
/// and of its reach from the middle: the torso, from the neck to the hips, to the elbows.
const GARMENT_TOP: f32 = 0.16;
const GARMENT_BOTTOM: f32 = 0.6;
const GARMENT_REACH: f32 = 0.4;

impl ItemMesh {
    pub fn load(vfs: &Vfs, db: &RoleDb, id: u32) -> Option<Self> {
        use rules::{gear::Gear, looks};
        let garment = match Gear::of(id) {
            // Every arrow shares one plain model; the icon tells them apart.
            _ if rules::gear::is_arrow(id) => return None,
            Some(Gear::Right | Gear::Left) => false,
            _ if looks::Part::of(id) == Some(looks::Part::Garment) => true,
            _ => return None,
        };
        let shield = Gear::of(id) == Some(Gear::Left);
        let plain = id / 10 * 10;
        let parts = if garment {
            let worn = GARMENT_BODY * 1_000_000 + plain;
            load_parts(vfs, db, 0, &db.armor, worn, worn, false)
        } else {
            load_parts(vfs, db, 2, &db.weapon, id, plain, true)
        }
        .ok()?;
        let keep: Vec<usize> = parts
            .iter()
            .enumerate()
            .filter_map(|(i, sm)| {
                (!sm.dummy && sm.texture.is_some() && !sm.mesh.vertices.is_empty()).then_some(i)
            })
            .collect();
        let mut scratch = Vec::new();
        let mut places: Vec<Vec<Vec3A>> = Vec::with_capacity(keep.len());
        for &i in &keep {
            let sm = &parts[i];
            sample_skin(sm, sm.own_motion.as_ref(), 0.0, &mut scratch);
            let vertices = sm.mesh.vertices.iter();
            places.push(
                vertices
                    .map(|v| skin(&scratch, sm.mesh.initial, v))
                    .collect(),
            );
        }
        let (lo, hi) = (places.iter().flatten()).fold((Vec3A::MAX, Vec3A::MIN), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });
        // Prayer beads' model is a stand-in a few units across; their icon shows them.
        if (hi - lo).max_element() < ITEM_MIN_SIZE {
            return None;
        }
        let mut tris: Vec<Vec<[u16; 3]>> = keep
            .iter()
            .map(|&i| parts[i].mesh.indices.as_chunks().0.to_vec())
            .collect();
        let extent = hi - lo;
        if garment {
            // As its icons show one: from the front in its T-pose, from the neck (z runs from
            // the head down to the feet at 0) to the hips.
            let height = (lo.z + extent.z * GARMENT_TOP)..=(lo.z + extent.z * GARMENT_BOTTOM);
            let reach = lo.x.abs().max(hi.x) * GARMENT_REACH;
            for (tris, q) in tris.iter_mut().zip(&places) {
                tris.retain(|t| {
                    t.iter().all(|&i| {
                        let p = q[i as usize];
                        height.contains(&p.z) && p.x.abs() <= reach
                    })
                });
            }
            return Some(Self {
                parts,
                keep,
                places,
                tris,
                bounds: (lo, hi),
                leans: false,
            });
        }
        let mut axes = [0, 1, 2];
        axes.sort_by(|&a, &b| extent[b].total_cmp(&extent[a]));
        let unit = |i: usize| Vec3::AXES[i];
        // One-handed weapons and bows have their tip at the end farther from the grip (the origin).
        // Shields and two-handed polearms (510..=599) have +Y up when Y is the long axis;
        // ThornShield (900080) and scythes (511xxx) lie along X (long == 0) and keep the heuristic.
        let long = axes[0];
        let fixed_y_up = (shield || rules::gear::is_two_handed(id)) && long == 1;
        let up = if fixed_y_up || hi[long].abs() > lo[long].abs() {
            -1.0
        } else {
            1.0
        };
        let (z, x, y) = (unit(long) * up, unit(axes[1]), unit(axes[2]));
        let x = if x.cross(y).dot(z) < 0.0 { -x } else { x };
        let stand =
            Mat4::from_cols(x.extend(0.0), y.extend(0.0), z.extend(0.0), glam::Vec4::W).transpose();
        let own = if plain == GOLD_HOOK {
            Mat4::from_scale(Vec3::new(1.0, 1.0, GOLD_HOOK_STRETCH))
                * Mat4::from_rotation_y(-GOLD_HOOK_SLANT_DEG.to_radians())
        } else {
            Mat4::IDENTITY
        };
        let turn = own
            * Mat4::from_rotation_x(ITEM_LEAN_DEG.to_radians())
            * Mat4::from_rotation_z(ITEM_SPIN_DEG.to_radians())
            * stand;
        let mut bounds = (Vec3A::MAX, Vec3A::MIN);
        for p in places.iter_mut().flatten() {
            *p = turn.transform_point3a(*p);
            bounds = (bounds.0.min(*p), bounds.1.max(*p));
        }
        Some(Self {
            parts,
            keep,
            places,
            tris,
            bounds,
            leans: true,
        })
    }

    pub fn textures(&self) -> impl Iterator<Item = &str> {
        self.keep
            .iter()
            .filter_map(|&i| self.parts[i].texture.as_deref())
    }

    /// Builds it as large as in a hand, its tip at `at` and the rest up along `up`, but for the
    /// `sunk` share from the tip, which what it is in hides.
    pub fn stick(&self, at: Vec2, up: Vec2, sunk: f32, look: &Graphics, out: &mut RoleMesh) {
        let (lo, hi) = self.bounds;
        let (mid, sunk) = ((lo + hi) / 2.0, (hi.z - lo.z) * sunk);
        let mut curves = Curves::default();
        for ((&i, q), tris) in self.keep.iter().zip(&self.places).zip(&self.tris) {
            let sm = &self.parts[i];
            let first = out.indices.len();
            smooth(
                sm,
                q,
                1.0,
                look,
                tris,
                &mut curves,
                out,
                |p, uv, _, shade| {
                    let along = (p.z - lo.z).max(sunk) - sunk;
                    let at = at + up * along + Vec2::new(up.y, -up.x) * (p.x - mid.x);
                    Vertex {
                        pos: [at.x, at.y, p.y - mid.y],
                        uv: uv.into(),
                        color: [shade, shade, shade, 1.0],
                    }
                },
            );
            out.close(sm.texture.as_deref().unwrap(), first, true, false);
        }
    }

    /// Builds it as large as fits in the box at `at`, times `ease` of the part of its sides it
    /// then takes, centred, its depths around 0.
    pub fn build(
        &self,
        at: Vec2,
        size: Vec2,
        ease: impl Fn(Vec2) -> f32,
        look: &Graphics,
        out: &mut RoleMesh,
    ) {
        let fit = |tilt: f32| {
            let (sin, cos) = tilt.sin_cos();
            let lean =
                move |p: Vec3A| Vec3A::new(p.x * cos + p.z * sin, p.y, p.z * cos - p.x * sin);
            let (min, max) = self
                .places
                .iter()
                .zip(&self.tris)
                .flat_map(|(q, tris)| tris.iter().flatten().map(|&i| q[i as usize]))
                .fold((Vec3A::MAX, Vec3A::MIN), |(lo, hi), p| {
                    (lo.min(lean(p)), hi.max(lean(p)))
                });
            let span = Vec2::new(max.x - min.x, max.z - min.z).max(Vec2::splat(1e-3));
            let scale = (size / span).min_element();
            (scale, (min + max) / 2.0, lean, span * scale / size)
        };
        let (upright, leant) = (fit(0.0), fit((size.x / size.y).atan()));
        let (scale, mid, lean, part) = if self.leans && leant.0 > upright.0 * ITEM_LEAN_GAIN {
            leant
        } else {
            upright
        };
        let scale = scale * ease(part);
        let centre = at + size / 2.0;
        let mut curves = Curves::default();
        for ((&i, q), tris) in self.keep.iter().zip(&self.places).zip(&self.tris) {
            let sm = &self.parts[i];
            let first = out.indices.len();
            smooth(
                sm,
                q,
                scale,
                look,
                tris,
                &mut curves,
                out,
                |p, uv, _, shade| {
                    let p = (lean(p) - mid) * scale;
                    Vertex {
                        pos: [centre.x + p.x, centre.y + p.z, p.y],
                        uv: uv.into(),
                        color: [shade, shade, shade, 1.0],
                    }
                },
            );
            out.close(sm.texture.as_deref().unwrap(), first, true, false);
        }
    }
}

/// What `smooth` works out for a mesh.
#[derive(Default)]
struct Curves {
    /// The way each triangle faces.
    faces: Vec<Vec3A>,
    /// The way each place faces, between its triangles.
    normals: Vec<Vec3A>,
    /// How round each place is: 1 where all its faces lean the same way, 0 on a crease, so a
    /// blade's edge stays sharp and an arm doesn't.
    round: Vec<f32>,
}

/// Emits the submesh's triangles, each cut into `(look.smoothing + 1)²` and bent onto the
/// curved surface its normals describe (Phong tessellation), shaded by `LIGHT`.
#[inline(never)]
fn smooth(
    sm: &SubMesh,
    q: &[Vec3A],
    scale: f32,
    look: &Graphics,
    tris: &[[u16; 3]],
    curves: &mut Curves,
    out: &mut RoleMesh,
    screen: impl Fn(Vec3A, Vec2, Vec3A, f32) -> Vertex,
) {
    let vertices = &sm.mesh.vertices;
    let base = out.vertices.len() as u32;
    let whole = tris.iter().flatten().map(|&i| base + i as u32);
    if look.smoothing == 0 && look.light == 0.0 && look.rim == 0.0 {
        out.indices.extend(whole);
        let vertices = vertices.iter().zip(q);
        out.vertices
            .extend(vertices.map(|(v, &q)| screen(q, v.uv, Vec3A::ZERO, 1.0)));
        return;
    }
    let Curves {
        faces,
        normals,
        round,
    } = curves;
    let shape = &sm.shape;
    // Written out, for `map` stores one at a time what is then loaded all at once.
    let places = |&[a, b, c]: &[u16; 3]| {
        let place = |i: u16| shape.place[i as usize] as usize;
        [place(a), place(b), place(c)]
    };
    let corners = |&[a, b, c]: &[u16; 3]| [q[a as usize], q[b as usize], q[c as usize]];
    faces.clear();
    faces.extend(tris.iter().map(|t| {
        let [a, b, c] = corners(t);
        (b - a).cross(c - a)
    }));
    // The files don't agree on winding; outward is away from the middle.
    let centre = q.iter().copied().sum::<Vec3A>() / q.len().max(1) as f32;
    let outward: f32 = (tris.iter().zip(&*faces))
        .map(|(t, n)| n.dot(q[t[0] as usize] - centre))
        .sum();
    let flip = if outward < 0.0 { -1.0 } else { 1.0 };
    normals.clear();
    normals.resize(shape.places, Vec3A::ZERO);
    for (t, face) in tris.iter().zip(&mut *faces) {
        let n = *face * flip;
        for p in places(t) {
            normals[p] += n;
        }
        *face = n.normalize_or_zero();
    }
    for n in &mut *normals {
        *n = n.normalize_or_zero();
    }
    let light = LIGHT.normalize();
    let shade = |lit: f32, n_y: f32| {
        let wrap = ((lit + 0.4) / 1.4).clamp(0.0, 1.0);
        let rim = 1.0 - n_y.abs();
        1.0 + look.light * (0.45 * wrap - 0.28) + look.rim * 0.6 * (rim * rim * rim)
    };
    let shaded = |n: Vec3A| shade(n.dot(light), n.y);

    // Pick subdivision per submesh from its screen-space triangle size: low-poly meshes with
    // large triangles keep full Phong tessellation, while high-poly submeshes with sub-5 px
    // triangles use smooth per-vertex normals without generating micro-triangles.
    let mut cuts = look.smoothing.min(2) + 1;
    if cuts > 1 && !tris.is_empty() {
        let some = || tris.iter().step_by((tris.len() / 16).max(1));
        let longest = some().map(|t| {
            let [a, b, c] = corners(t);
            let sides = [b - a, c - b, a - c].map(|side| side.length_squared());
            sides.into_iter().fold(0.0, f32::max)
        });
        let edge = longest.sum::<f32>() / some().count() as f32 * scale * scale;
        cuts = match edge {
            ..36.0 => 1,
            36.0..120.0 => cuts.min(2),
            _ => cuts,
        };
    }
    if cuts == 1 {
        out.indices.extend(whole);
        let vertices = vertices.iter().zip(q).zip(&shape.place);
        out.vertices.extend(vertices.map(|((v, &q), &place)| {
            let n = normals[place as usize];
            screen(q, v.uv, n, shaded(n))
        }));
        return;
    }
    round.clear();
    round.extend(shape.open.iter().map(|&open| f32::from(!open)));
    for (t, &face) in tris.iter().zip(&*faces) {
        for p in places(t) {
            let same = (face.dot(normals[p]) - 0.15) / 0.35;
            round[p] = round[p].min(same.clamp(0.0, 1.0));
        }
    }
    for (t, &face) in tris.iter().zip(&*faces) {
        let p = corners(t);
        let [a, b, c] = places(t);
        let n = [normals[a], normals[b], normals[c]];
        let k = Vec3A::new(round[a], round[b], round[c]);
        let &[a, b, c] = t;
        let uv = [a, b, c].map(|i| vertices[i as usize].uv);
        // A completely flat/crease triangle has zero curvature and uniform face shading.
        if k == Vec3A::ZERO {
            let (base, s) = (out.vertices.len() as u32, shaded(face));
            out.vertices
                .extend((0..3).map(|i| screen(p[i], uv[i], face, s)));
            out.indices.extend([base, base + 1, base + 2]);
        } else if cuts == 2 {
            bend(&HALVES, p, n, k, uv, face, light, shade, out, &screen);
        } else {
            bend(&THIRDS, p, n, k, uv, face, light, shade, out, &screen);
        }
    }
}

/// A triangle cut into smaller ones: how much of each corner a point has, and the points each
/// small triangle joins. The last points only fill up fours, to be worked out at once.
struct Cut<const N: usize, const I: usize> {
    of: [[f32; N]; 3],
    points: usize,
    joins: [u32; I],
}

const HALVES: Cut<8, 12> = Cut {
    of: [
        [1.0, 0.5, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.5, 1.0, 0.0, 0.5, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0],
    ],
    points: 6,
    joins: [0, 1, 3, 1, 4, 3, 1, 2, 4, 3, 4, 5],
};
const A: f32 = 1.0 / 3.0;
const B: f32 = 2.0 / 3.0;
const THIRDS: Cut<12, 27> = Cut {
    of: [
        [1.0, B, A, 0.0, B, A, 0.0, A, 0.0, 0.0, 0.0, 0.0],
        [0.0, A, B, 1.0, 0.0, A, B, 0.0, A, 0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0, 0.0, A, A, A, B, B, 1.0, 1.0, 1.0],
    ],
    points: 10,
    joins: [
        0, 1, 4, 1, 5, 4, 1, 2, 5, 2, 6, 5, 2, 3, 6, 4, 5, 7, 5, 8, 7, 5, 6, 8, 7, 8, 9,
    ],
};

/// Cuts one triangle by `cut` and bends it. Apart from `smooth`, both take an eighth less time.
#[inline(never)]
fn bend<const N: usize, const I: usize>(
    cut: &Cut<N, I>,
    p: [Vec3A; 3],
    n: [Vec3A; 3],
    k: Vec3A,
    uv: [Vec2; 3],
    face: Vec3A,
    light: Vec3A,
    shade: impl Fn(f32, f32) -> f32,
    out: &mut RoleMesh,
    screen: impl Fn(Vec3A, Vec2, Vec3A, f32) -> Vertex,
) {
    // By axis rather than by corner.
    let across = |v: [Vec3A; 3]| {
        let m = Mat3A::from_cols(v[0], v[1], v[2]).transpose();
        [m.x_axis, m.y_axis, m.z_axis]
    };
    let ([px, py, pz], [nx, ny, nz]) = (across(p), across(n));
    // How far each corner's plane lies under the way to the two others.
    let under = [0, 1, 2].map(|i| {
        let to = [px - p[i].x, py - p[i].y, pz - p[i].z];
        to[0] * n[i].x + to[1] * n[i].y + to[2] * n[i].z
    });
    let [us, vs] = [
        Vec3A::new(uv[0].x, uv[1].x, uv[2].x),
        Vec3A::new(uv[0].y, uv[1].y, uv[2].y),
    ];
    let [mut x, mut y, mut z, mut lit, mut u, mut v] = [[0.0; N]; 6];
    let [mut to_x, mut to_y, mut to_z] = [[0.0; N]; 3];
    // One loop of plain numbers, which the compiler turns into four at a time.
    for i in 0..N {
        let of = [cut.of[0][i], cut.of[1][i], cut.of[2][i]];
        let mix = |v: Vec3A| v.x * of[0] + v.y * of[1] + v.z * of[2];
        let round = mix(k);
        let pull = [
            mix(under[0]) * of[0],
            mix(under[1]) * of[1],
            mix(under[2]) * of[2],
        ];
        let pulled = |n: Vec3A| (n.x * pull[0] + n.y * pull[1] + n.z * pull[2]) * (0.75 * round);
        x[i] = mix(px) - pulled(nx);
        y[i] = mix(py) - pulled(ny);
        z[i] = mix(pz) - pulled(nz);
        (u[i], v[i]) = (mix(us), mix(vs));
        let nx = face.x + (mix(nx) - face.x) * round;
        let ny = face.y + (mix(ny) - face.y) * round;
        let nz = face.z + (mix(nz) - face.z) * round;
        let unit = 1.0 / (nx * nx + ny * ny + nz * nz).max(1e-12).sqrt();
        let toward = nx * light.x + ny * light.y + nz * light.z;
        lit[i] = shade(toward * unit, ny * unit);
        (to_x[i], to_y[i], to_z[i]) = (nx * unit, ny * unit, nz * unit);
    }
    let base = out.vertices.len() as u32;
    out.vertices.extend((0..cut.points).map(|i| {
        let at = Vec3A::new(x[i], y[i], z[i]);
        let way = Vec3A::new(to_x[i], to_y[i], to_z[i]);
        screen(at, Vec2::new(u[i], v[i]), way, lit[i])
    }));
    out.indices.extend(cut.joins.map(|i| base + i));
}

fn motion_trans(data: &[u8], section: &str) -> HashMap<u32, u32> {
    let text: String = data.iter().map(|&b| b as char).collect();
    text.lines()
        .skip_while(|l| !l.starts_with(section))
        .skip(1)
        .take_while(|l| !l.starts_with('*'))
        .filter_map(|l| {
            let mut it = l.split_whitespace().map(|n| n.parse().ok());
            Some((it.next()??, it.next()??))
        })
        .collect()
}

fn parse_npcs(data: &[u8]) -> HashMap<u32, NpcSpec> {
    let mut out: HashMap<u32, NpcSpec> = HashMap::new();
    tq::ini_visit(data, |sec, key, val| {
        if sec.len() < 7 || !sec[..7].eq_ignore_ascii_case("npctype") {
            return;
        }
        let Ok(id) = sec[7..].parse::<u32>() else {
            return;
        };
        let spec = out.entry(id).or_default();
        // The first of each counts.
        match key {
            "simpleobjid" if spec.simple_id == 0 => spec.simple_id = val.parse().unwrap_or(0),
            "fixdir" => spec.fix_dir = val.parse::<u32>().unwrap_or(0) != 0,
            _ => {
                let names = ["standbymotion", "restmotion", "blazemotion"];
                if let Some(i) = names.iter().position(|&name| name == key)
                    && spec.motions[i] == 0
                {
                    spec.motions[i] = val.parse().unwrap_or(0);
                }
            }
        }
    });
    out.retain(|_, spec| spec.simple_id != 0);
    out
}

fn parse_figures(data: &[u8]) -> HashMap<u32, NpcFigure> {
    let mut figures: HashMap<u32, NpcFigure> = tq::ini(data)
        .into_iter()
        .filter_map(|(sec, f)| {
            let num = |key: &str| f.get(key).and_then(|v| v.trim().parse::<u32>().ok());
            let worn = |key: &str| num(key).filter(|&id| id != 0);
            let hair = worn("hair").map_or(0, |hair| 119_000 + hair);
            let dressed = rules::hero::stance(worn("rweapon"), worn("lweapon"));
            Some((
                sec.trim().parse().ok()?,
                NpcFigure {
                    look: Look {
                        body: num("look")?,
                        armor: num("armor").unwrap_or(0),
                        head: worn("armet").unwrap_or(hair),
                        stance: dressed,
                        right: worn("rweapon"),
                        left: worn("lweapon"),
                        mount: None,
                    },
                    scale: num("scale").unwrap_or(100) as f32 / 100.0,
                    effect: f
                        .get("effect")
                        .map(|e| e.trim().to_owned())
                        .filter(|e| e != "0"),
                    fix_dir: worn("fixdir").is_some(),
                },
            ))
        })
        .collect();
    // Patch 5695 gave the archer master Path of Shadow's plainest suit and knives. By day it keeps
    // its look from before, by the hero parts that still draw it; at night it wears the best suit.
    if let Some(mut archer) = figures.remove(&5001) {
        let night = Look {
            body: 4,
            armor: 899_080,
            head: 119_000 + rules::hero::HAIR,
            ..archer.look
        };
        archer.look = Look {
            body: 4,
            armor: 133_300,
            head: 113_300,
            stance: 500,
            right: Some(500_429),
            left: None,
            mount: None,
        };
        let assassin = NpcFigure {
            look: night,
            scale: archer.scale,
            effect: archer.effect.clone(),
            fix_dir: archer.fix_dir,
        };
        figures.extend([(5001, archer), (5101, assassin)]);
    }
    figures
}

fn parse_simple_objs(data: &[u8]) -> HashMap<u32, Vec<Part>> {
    tq::ini(data)
        .into_iter()
        .filter_map(|(sec, f)| {
            let id = sec
                .to_ascii_lowercase()
                .strip_prefix("objidtype")?
                .parse()
                .ok()?;
            let count: usize = f.get("partamount")?.trim().parse().ok()?;
            let mut parts = Vec::with_capacity(count);
            for i in 0..count {
                let mesh = f.get(&format!("part{i}"))?.trim().parse().ok()?;
                let texture = f
                    .get(&format!("texture{i}"))
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(mesh);
                parts.push(Part { mesh, texture });
            }
            Some((id, parts))
        })
        .collect()
}

/// Whether `mesh` only marks a place, for a weapon or an effect: a box or a ball of up to 40
/// triangles named `v_…`. Some headgear has such a name too, and at least 64.
fn is_dummy(mesh: &Mesh) -> bool {
    let name = mesh.name.to_ascii_lowercase();
    name.starts_with("v_") && !name.starts_with("v_body") && mesh.indices.len() <= 40 * 3
}

fn sample_skin(sm: &SubMesh, motion: Option<&Motion>, frame: f32, out: &mut Vec<Mat4>) {
    sample(motion, frame, out);
    for b in out.iter_mut() {
        *b *= sm.mesh.initial;
    }
}

/// `sample_skin` for a swift motion, whose bones turn so far from one frame to the next that
/// halfway between two their matrices would shrink them: each turns about its joint instead.
fn sample_whole(sm: &SubMesh, motion: Option<&Motion>, frame: f32, out: &mut Vec<Mat4>) {
    sample_skin(sm, motion, frame, out);
    let Some((a, b, t)) = motion.and_then(|m| m.between(frame)) else {
        return;
    };
    let (mut from, mut to) = (Vec::new(), Vec::new());
    sample_skin(sm, motion, a, &mut from);
    sample_skin(sm, motion, b, &mut to);
    let whole: Vec<bool> = from
        .iter()
        .zip(&to)
        .map(|(a, b)| turns(a) && turns(b))
        .collect();
    blend_bones(&sm.joints, &mut to, &from, 1.0 - t);
    for j in sm
        .joints
        .iter()
        .filter(|j| whole.get(j.bone) == Some(&true))
    {
        out[j.bone] = to[j.bone];
    }
}

/// `sample_skin` for a scythe's chain when it isn't swung. Its links turn half round from one
/// frame to the next: their matrices would shrink them, and turns added up would fling its blade.
fn sample_links(sm: &SubMesh, motion: Option<&Motion>, frame: f32, out: &mut Vec<Mat4>) {
    let Some((a, b, t)) = motion.and_then(|m| m.between(frame)) else {
        return sample_skin(sm, motion, frame, out);
    };
    let mut from = Vec::new();
    sample_skin(sm, motion, a, &mut from);
    sample_skin(sm, motion, b, out);
    blend_links(&sm.joints, out, &from, 1.0 - t);
}

/// Fades each link towards `from` by `w` on its own: its joint goes straight there as it turns.
fn blend_links(joints: &[Joint], links: &mut [Mat4], from: &[Mat4], w: f32) {
    for j in joints {
        if let (Some(link), Some(from)) = (links.get_mut(j.bone), from.get(j.bone)) {
            *link = blend_mat(*link, *from, w, Some(j.at));
        }
    }
}

fn wrap_rad(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// How the legs' bones move for the feet to step, and how far the rest of the body sinks.
struct Steps {
    legs: Vec<(usize, Mat4)>,
    down: f32,
}

/// A body's bones in one motion, in another, and between the two.
struct Between<'a> {
    joints: &'a [Joint],
    to: Vec<Mat4>,
    from: Vec<Mat4>,
    now: Vec<Mat4>,
    /// `from` where the places marked on it are known, if it has gone on since.
    marked: Option<Vec<Mat4>>,
    /// Lazily cached `(to[i].inverse(), marked[i].inverse())` for bones valid in `grip_on`.
    inv_cache: std::cell::OnceCell<Vec<Option<(Mat4, Mat4)>>>,
    /// How much of `from` shows.
    w: f32,
}

impl<'a> Between<'a> {
    /// None if the motions aren't of one skeleton.
    fn new(
        sm: &'a SubMesh,
        to: Option<&Motion>,
        to_frame: f32,
        from: Option<&Motion>,
        from_frame: f32,
        w: f32,
    ) -> Option<Self> {
        let [to, from] = [(to, to_frame), (from, from_frame)].map(|(motion, frame)| {
            let mut bones = Vec::new();
            sample_whole(sm, motion, frame, &mut bones);
            bones
        });
        (to.len() == from.len()).then(|| Self {
            joints: &sm.joints,
            now: to.clone(),
            to,
            from,
            marked: None,
            inv_cache: std::cell::OnceCell::new(),
            w,
        })
    }

    /// How the legs' bones turn for the feet to step over one after the other, not slide, if it
    /// is on both of them before and after. `onto` is where the new motion began, `still` how it
    /// stands, `was` how it was as the fade began, `slid` and `turned` how far the body has come and turned since, and how far it
    /// still goes. `first` keeps which foot goes first.
    fn steps(
        &self,
        onto: &[Mat4],
        still: &[Mat4],
        was: &[Mat4],
        footing: Footing,
        (slid, turned): ([Vec3; 2], [f32; 2]),
        first: &mut Option<Option<usize>>,
    ) -> Option<Steps> {
        struct Step {
            bones: Range<usize>,
            /// Hip, knee and ankle as the motions blend.
            now: [Vec3; 3],
            /// Where the knee points, as the thigh has it.
            knee: Vec3,
            from: Vec3,
            /// Where it was as the fade began.
            left: Vec3,
            to: Vec3,
            /// Where the foot comes to stand, seen from where the body is as the fade begins.
            ends: Vec3,
            long: f32,
        }
        /// A foot on the ground turns no further than this against the body.
        const TWIST: f32 = 15.0;
        let rig = Rig::of(self.now.len())
            .filter(|_| [still, was].map(<[_]>::len) == [self.now.len(); 2])?;
        let hung = |bone| self.joints.iter().find(|j| j.bone == bone).map(|j| j.at);
        let round = |deg: f32| Mat4::from_rotation_z(deg.to_radians());
        let goes = slid[0] + slid[1];
        let mut legs = Vec::new();
        for leg in &rig.legs {
            let mut at = [Vec3::ZERO; 3];
            for (i, at) in at.iter_mut().enumerate() {
                *at = hung(leg.start + i)?;
            }
            let on = |bones: &[Mat4], i: usize| bones[leg.start + i].transform_point3(at[i]);
            let long = on(still, THIGH).distance(on(still, CALF))
                + on(still, CALF).distance(on(still, FOOT));
            if footing == Footing::Stands && first.is_none() {
                let stands = |bones: &[Mat4]| {
                    let ankle = on(bones, FOOT).z;
                    ankle - on(bones, THIGH).z > 0.7 * long && ankle > -0.25 * long
                };
                if !(stands(&self.from) && stands(onto)) {
                    *first = Some(None);
                }
            }
            // Some clothes have no toes.
            let toe = hung(leg.start + FOOT + 1)
                .map(|toe| still[leg.start + FOOT + 1].transform_point3(toe) - on(still, FOOT));
            let ahead = toe
                .unwrap_or(Vec3::NEG_Y)
                .with_z(0.0)
                .normalize_or(Vec3::NEG_Y);
            let shin = (on(still, FOOT) - on(still, THIGH)).normalize();
            let knee = still[leg.start + THIGH]
                .inverse()
                .transform_vector3(ahead.reject_from_normalized(shin));
            legs.push(Step {
                bones: leg.clone(),
                now: [THIGH, CALF, FOOT].map(|i| on(&self.now, i)),
                knee,
                from: on(&self.from, FOOT),
                left: on(was, FOOT),
                to: on(&self.to, FOOT),
                ends: round(turned[1]).transform_point3(on(onto, FOOT)) + goes,
                long,
            });
        }
        let first = (*first.get_or_insert_with(|| {
            let far = |l: &Step| l.from.distance(l.ends);
            Some(usize::from(match footing {
                // The foot ahead is stood on and the other comes up to it. If it is not ahead of
                // the body, it first steps there, to catch it.
                Footing::Stops => {
                    let ahead = |l: &Step| 0.5 * l.from.z - l.from.y;
                    let caught = legs.iter().any(|l| l.from.y <= l.ends.y);
                    (ahead(&legs[0]) > ahead(&legs[1])) == caught
                }
                Footing::Shifts if goes.length() > 8.0 => {
                    legs[1].from.dot(goes) > legs[0].from.dot(goes)
                }
                _ => far(&legs[1]) > far(&legs[0]),
            }))
        }))?;
        let when = match footing {
            Footing::Stands => [(0.0, 0.6), (0.4, 1.0)],
            Footing::Stops => [(0.0, 0.45), (0.3, 0.9)],
            Footing::Shifts => [(0.0, 0.55), (0.4, 0.95)],
            // The feet are in place before the hips are down, and stay until they are up.
            Footing::SitsDown => [(0.0, 0.45), (0.25, 0.7)],
            Footing::GetsUp => [(0.3, 0.75), (0.55, 1.0)],
        };
        // What the clips don't have comes and goes with the fade.
        let gone = 1.0 - self.w;
        let ours = crate::air::smooth(0.0, 0.3, gone) * crate::air::smooth(0.0, 0.3, self.w);
        let feet = [0, 1].map(|side| {
            let step = &legs[side];
            let (start, end) = when[usize::from(side != first)];
            let t = crate::air::smooth(start, end, gone);
            let (mut from, mut to) = (step.from, step.to);
            if matches!(
                footing,
                Footing::Stops | Footing::Shifts | Footing::SitsDown
            ) {
                let turn = round(-turned[0].clamp(-TWIST, TWIST));
                let mut stays = turn.transform_point3(step.left) - slid[0];
                // One on the ground stays there; one in the air goes on and comes down.
                let high = crate::air::smooth(3.0, 12.0, to.z - step.left.z);
                let lands = crate::air::smooth(0.0, 0.3, gone);
                stays.z += (to.z - stays.z).max(0.0) * lands;
                from = from.lerp(stays, 1.0 - high * (1.0 - lands));
                // It goes along with a body that is still on its way at the end.
                to += slid[1] * crate::air::smooth(0.0, 0.3, self.w);
            }
            let far = from.with_z(0.0).distance(to.with_z(0.0));
            let up = 4.0 * t * (1.0 - t) * (0.2 * far).min(7.0);
            let mut foot = from.lerp(to, t) - Vec3::Z * up;
            let hip = step.now[0];
            let way = (foot - hip).with_z(0.0);
            let aside = way.length();
            // The body leaves no foot too far behind.
            let near = 0.3 * step.long;
            if aside > near {
                let most = 0.22 * step.long;
                let held = near + most * (1.0 - (-(aside - near) / most).exp());
                foot += way * (held / aside - 1.0) * ours;
            }
            // Nor does one go up into the hip on its way under it.
            let least = 0.5 * step.long;
            let room = (least * least - aside * aside).max(0.0).sqrt();
            let short = (hip.z + room).min(-8.0) - foot.z;
            foot.z += ours * 0.5 * (short + short.hypot(2.0));
            foot
        });
        /// How far the hips sink at most.
        const SINKS: f32 = 16.0;
        // The hips sink for the legs to reach, or a knee would snap straight.
        let sinks = |step: &Step, foot: Vec3| {
            let way = foot - step.now[0];
            let aside = way.with_z(0.0).length();
            let reach = 0.97 * step.long;
            let room = (reach * reach - aside * aside).max(0.0).sqrt();
            let over = way.z - room;
            0.5 * (over + over.hypot(3.0))
        };
        let down = sinks(&legs[0], feet[0]).max(sinks(&legs[1], feet[1]));
        let down = ours * SINKS * (1.0 - (-down / SINKS).exp());
        let mut out = Vec::new();
        for (step, to) in legs.into_iter().zip(feet) {
            let sunk = Mat4::from_translation(Vec3::Z * down);
            let [hip, knee, ankle] = step.now.map(|at| at + Vec3::Z * down);
            let ahead = self.now[step.bones.start + THIGH].transform_vector3(step.knee);
            let [thigh, calf] = stepped([hip, knee, ankle], to, ahead, ours);
            let turn = |rot, was: Vec3, is: Vec3| {
                Mat4::from_translation(is) * Mat4::from_quat(rot) * Mat4::from_translation(-was)
            };
            let bend = hip + thigh * (knee - hip);
            let end = bend + calf * (ankle - knee);
            out.push((step.bones.start + THIGH, turn(thigh, hip, hip) * sunk));
            out.push((step.bones.start + CALF, turn(calf, knee, bend) * sunk));
            let foot = Mat4::from_translation(end - ankle) * sunk;
            out.extend((step.bones.start + FOOT..step.bones.end).map(|bone| (bone, foot)));
        }
        Some(Steps { legs: out, down })
    }

    /// Fades a grip from `b` to `a` along with the bone that holds it: the one it moves least
    /// against between the two.
    fn grip(&self, a: Mat4, b: Mat4) -> Mat4 {
        self.grip_on(self.joints.iter().map(|j| j.bone), a, b)
    }

    /// The same along one of `on`.
    fn grip_on(&self, on: impl Iterator<Item = usize>, a: Mat4, b: Mat4) -> Mat4 {
        let invs = self.inv_cache.get_or_init(|| {
            let marked = self.marked.as_ref().unwrap_or(&self.from);
            let n = self
                .to
                .len()
                .min(self.from.len())
                .min(self.now.len())
                .min(marked.len());
            (0..n)
                .map(|i| {
                    let ok = turns(&self.to[i])
                        && turns(&self.from[i])
                        && turns(&self.now[i])
                        && (self.marked.is_none() || turns(&marked[i]));
                    ok.then(|| (self.to[i].inverse(), marked[i].inverse()))
                })
                .collect()
        });
        let held = on
            .filter_map(|i| {
                let (inv_to, inv_marked) = (*invs.get(i)?)?;
                Some((i, inv_to * a, inv_marked * b))
            })
            .min_by(|(_, a, b), (_, c, d)| {
                let off = |a: &Mat4, b: &Mat4| {
                    let turned = a.x_axis.distance(b.x_axis) + a.y_axis.distance(b.y_axis);
                    a.w_axis.distance(b.w_axis) + 10.0 * turned
                };
                off(a, b).total_cmp(&off(c, d))
            });
        match held {
            Some((i, a, b)) => self.now[i] * blend_mat(a, b, self.w, None),
            None => blend_mat(a, b, self.w, None),
        }
    }
}

/// A cast's torso and arms over the clip its legs play.
struct Cast<'a> {
    clip: &'a Clip,
    frame: f32,
    rig: &'static Rig,
    /// From its waist to the legs' waist.
    shift: Mat4,
    turn: Option<HipTurn>,
    over: Between<'a>,
}

impl<'a> Cast<'a> {
    fn new(
        sm: &'a SubMesh,
        track: usize,
        lower: Option<&Motion>,
        lower_frame: f32,
        clip: &'a Clip,
        upper: UpperPose,
        stand: Option<&Motion>,
        ridden: Option<f32>,
    ) -> Option<Self> {
        let motion = clip.tracks.get(track).or(sm.own_motion.as_ref());
        let (frame, weight) = (upper.frame, upper.weight);
        let over = Between::new(sm, lower, lower_frame, motion, frame, weight)?;
        let rig = Rig::of(over.to.len())?;
        let pivots = bone_pivots(sm, over.to.len());
        let waist = pivots[rig.spine].or(pivots[rig.pelvis]);
        let turned = Mat4::from_rotation_z(upper.turn.to_radians() - ridden.unwrap_or(0.0));
        let mut over = over;
        let straight = over.from.clone();
        over.from.iter_mut().for_each(|b| *b = turned * *b);
        let shift = waist
            .map(|p| {
                over.to[rig.spine].transform_point3(p) - over.from[rig.spine].transform_point3(p)
            })
            .filter(|shift| shift.is_finite())
            .map_or(Mat4::IDENTITY, Mat4::from_translation)
            * turned;
        // A rider's legs stay round the steed.
        let turn = waist
            .filter(|_| ridden.is_none())
            .and_then(|waist| HipTurn::new(sm, rig, &pivots, waist, &over, stand));
        over.from = straight;
        let mut cast = Self {
            clip,
            frame,
            rig,
            shift,
            turn,
            over: Between {
                now: Vec::new(),
                ..over
            },
        };
        let mut now = cast.over.to.clone();
        cast.lay(sm, &mut now, &cast.over.from);
        cast.over.now = now;
        let from = &mut cast.over.from;
        from.iter_mut().for_each(|b| *b = shift * *b);
        Some(cast)
    }

    /// Lays the cast's bones over those of the legs' clip.
    fn lay(&self, sm: &SubMesh, bones: &mut [Mat4], upper: &[Mat4]) {
        if let Some(turn) = &self.turn {
            let lower = bones.to_vec();
            // Rotate root, pelvis, waist, and skirt to follow the spin.
            for (b, lb) in bones.iter_mut().enumerate() {
                if self.rig.is_hip_or_skirt(b) {
                    *lb = turn.rot * *lb;
                }
            }
            turn.apply_legs(&lower, bones, 0.0);
        }
        for j in sm.joints.iter().filter(|j| j.bone < upper.len()) {
            let w = self.rig.upper_weight(j.bone, self.over.w);
            if w <= 0.0 {
                continue;
            }
            let mut m = blend_mat(bones[j.bone], self.shift * upper[j.bone], w, Some(j.at));
            // It stays on the bone it hangs from.
            if let Some(p) = j.from.filter(|&p| p < upper.len()) {
                let at = bones[p].transform_point3(j.at);
                if at.is_finite() && m.is_finite() {
                    m.w_axis += (at - m.transform_point3(j.at)).extend(0.0);
                }
            }
            bones[j.bone] = m;
        }
    }
}

fn shoulder_yaw(bones: &[Mat4], pivots: &[Option<Vec3>], rig: &Rig) -> Option<f32> {
    let [l, r] = [0, 1].map(|side| {
        let upper = rig.arms[side].start + UPPER_ARM;
        Some(bones[upper].transform_point3(pivots[upper]?))
    });
    let d = (r? - l?).truncate();
    (d.length_squared() > 1e-4).then(|| d.y.atan2(d.x))
}

/// Where `child` hangs from any of `parents`.
fn joint_pivot(sm: &SubMesh, parents: &[usize], child: usize, pivots: &[Option<Vec3>]) -> Vec3 {
    let (mut sum, mut w_sum) = (Vec3::ZERO, 0.0);
    for v in &sm.mesh.vertices {
        let [b0, b1] = v.bones.map(|b| b as usize);
        if (parents.contains(&b0) && b1 == child) || (b0 == child && parents.contains(&b1)) {
            let w = (v.weights[0] + v.weights[1]).max(0.0);
            sum += v.pos * w;
            w_sum += w;
        }
    }
    if w_sum > 0.0 {
        sum / w_sum
    } else {
        pivots.get(child).copied().flatten().unwrap_or(Vec3::ZERO)
    }
}

#[derive(Clone)]
struct Leg {
    bones: Range<usize>,
    hip: Vec3,
    knee: Vec3,
    ankle: Vec3,
    /// From hip to ankle as it stands.
    stand: Vec2,
}

struct HipTurn {
    yaw: f32,
    rot: Mat4,
    legs: [Leg; 2],
}

impl HipTurn {
    /// How far the hips follow a cast's shoulders, if they do.
    fn new(
        sm: &SubMesh,
        rig: &Rig,
        pivots: &[Option<Vec3>],
        waist: Vec3,
        over: &Between,
        stand: Option<&Motion>,
    ) -> Option<Self> {
        let lower_yaw = shoulder_yaw(&over.to, pivots, rig)?;
        let upper_yaw = shoulder_yaw(&over.from, pivots, rig)?;
        let delta_yaw = wrap_rad(upper_yaw - lower_yaw);
        // Natural hip-shoulder lag: peaks at ±28° at ±90°, 0° at 0°/180°/360° (C∞ continuous).
        let max_lag = 28.0_f32.to_radians();
        let yaw = wrap_rad(delta_yaw - max_lag * delta_yaw.sin()) * over.w;
        let waist = over.to[rig.spine].transform_point3(waist);
        if yaw.abs() < 1e-4 || !waist.is_finite() {
            return None;
        }
        let mut still = Vec::new();
        sample_skin(sm, stand, 0.0, &mut still);
        Some(Self {
            yaw,
            rot: rot_around(waist, Vec3::Z, yaw),
            legs: Self::legs(sm, rig, pivots, &still),
        })
    }

    fn legs(sm: &SubMesh, rig: &Rig, pivots: &[Option<Vec3>], still: &[Mat4]) -> [Leg; 2] {
        rig.legs.clone().map(|bones| {
            let [thigh, calf, foot] = [THIGH, CALF, FOOT].map(|i| bones.start + i);
            let hip = joint_pivot(sm, &[rig.pelvis, rig.pelvis_hi], thigh, pivots);
            let ankle = joint_pivot(sm, &[calf], foot, pivots);
            let stand = if still.len() == pivots.len() {
                still[calf].transform_point3(ankle) - still[thigh].transform_point3(hip)
            } else {
                Vec3::ZERO
            };
            Leg {
                knee: joint_pivot(sm, &[thigh], calf, pivots),
                hip,
                ankle,
                stand: stand.truncate(),
                bones,
            }
        })
    }

    /// Turns each leg with the pelvis while keeping the foot stride aligned with travel via 2-bone IK.
    fn apply_legs(&self, lower: &[Mat4], out: &mut [Mat4], lift: f32) {
        let turn = Vec2::from_angle(self.yaw);
        // Compact the step smoothly when turned sideways so crossover/shuffle steps look grounded.
        let stride_scale = 0.55 + 0.45 * turn.x.abs();
        for leg in &self.legs {
            let [thigh, calf] = [THIGH, CALF].map(|i| leg.bones.start + i);
            let hip_lo = lower[thigh].transform_point3(leg.hip);
            let knee_lo = lower[thigh].transform_point3(leg.knee);
            let ankle_lo = lower[calf].transform_point3(leg.ankle);
            let hip_new = self.rot.transform_point3(hip_lo);

            let swing = (ankle_lo - hip_lo).truncate() - leg.stand;
            let foot = hip_new.truncate() + turn.rotate(leg.stand) + swing * stride_scale;
            let to_ankle = foot.extend(ankle_lo.z - lift) - hip_new;

            let len1 = (knee_lo - hip_lo).length();
            let len2 = (ankle_lo - knee_lo).length();
            let dir = to_ankle.normalize_or_zero();
            if len1 < 1e-3 || len2 < 1e-3 || dir == Vec3::ZERO {
                continue;
            }
            let min_d = (len1 - len2).abs() + 0.5;
            let max_d = (len1 + len2 - 0.5).max(min_d);
            let d = to_ankle.length().clamp(min_d, max_d);
            let cos_a = ((len1 * len1 + d * d - len2 * len2) / (2.0 * len1 * d)).clamp(-1.0, 1.0);
            let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

            let thigh_way = self.rot.transform_vector3(knee_lo - hip_lo);
            let mut bend = thigh_way.reject_from_normalized(dir);
            if bend.length_squared() < 1e-4 {
                let forward = self.rot.transform_vector3(Vec3::NEG_Y);
                bend = forward.reject_from_normalized(dir);
            }
            let knee_new = hip_new + (dir * cos_a + bend.normalize_or_zero() * sin_a) * len1;
            let ankle_new = hip_new + dir * d;

            let calf_way = self.rot.transform_vector3(ankle_lo - knee_lo);
            let swung = |from: Vec3, to: Vec3, joint: Vec3, joint_new: Vec3| {
                let (from, to) = (from.normalize_or_zero(), to.normalize_or_zero());
                Mat4::from_translation(joint_new)
                    * Mat4::from_quat(Quat::from_rotation_arc(from, to))
                    * Mat4::from_translation(-self.rot.transform_point3(joint))
                    * self.rot
            };
            out[thigh] = swung(thigh_way, knee_new - hip_new, hip_lo, hip_new) * lower[thigh];
            out[calf] = swung(calf_way, ankle_new - knee_new, knee_lo, knee_new) * lower[calf];
            let shift = ankle_new - self.rot.transform_point3(ankle_lo);
            for i in leg.bones.start + FOOT..leg.bones.end {
                out[i] = Mat4::from_translation(shift) * self.rot * lower[i];
            }
        }
    }
}

fn bone_pivots(sm: &SubMesh, count: usize) -> Vec<Option<Vec3>> {
    let mut sum = vec![Vec3::ZERO; count];
    let mut n = vec![0.0f32; count];
    for v in &sm.mesh.vertices {
        let b = v.bones[0] as usize;
        if b < count && v.weights[0] > 0.25 {
            sum[b] += v.pos;
            n[b] += 1.0;
        }
    }
    sum.into_iter()
        .zip(n)
        .map(|(s, c)| (c > 0.0).then(|| s / c))
        .collect()
}

/// Where a bone hangs from another, before skinning; the first of a mesh hangs from none and
/// turns about its middle.
struct Joint {
    bone: usize,
    from: Option<usize>,
    at: Vec3,
}

/// How a mesh's bones hang together, told by the vertices and triangles two of them share: from
/// the one at its middle, or in the `hand` that holds it, outwards.
fn joints(mesh: &Mesh, hand: Option<Vec3>) -> Vec<Joint> {
    // A triangle ties bones less firmly than a vertex they both move.
    const TRIANGLE: f32 = 0.01;
    let main = |v: &tq::c3::Vertex| v.bones[usize::from(v.weights[1] > v.weights[0])] as usize;
    let mut middles: BTreeMap<usize, (Vec3, f32)> = BTreeMap::new();
    let mut shared: BTreeMap<(usize, usize), (Vec3, f32)> = BTreeMap::new();
    let mut tie = |a: usize, b: usize, at: Vec3, w: f32| {
        for key in [(a, b), (b, a)].into_iter().filter(|_| a != b && w > 0.0) {
            let (sum, all) = shared.entry(key).or_default();
            (*sum, *all) = (*sum + at * w, *all + w);
        }
    };
    for v in &mesh.vertices {
        let [a, b] = v.bones.map(|b| b as usize);
        for (bone, w) in [(a, v.weights[0]), (b, v.weights[1])] {
            if w > 0.0 {
                let (sum, all) = middles.entry(bone).or_default();
                (*sum, *all) = (*sum + v.pos * w, *all + w);
            }
        }
        tie(a, b, v.pos, v.weights[0].min(v.weights[1]));
    }
    for t in mesh.indices.as_chunks::<3>().0 {
        for (i, j) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (v, u) = (&mesh.vertices[i as usize], &mesh.vertices[j as usize]);
            tie(main(v), main(u), v.pos.midpoint(u.pos), TRIANGLE);
        }
    }
    let mut out: Vec<Joint> = Vec::new();
    let (sum, all) = middles
        .values()
        .fold((Vec3::ZERO, 0.0), |(sum, all), &(s, w)| (sum + s, all + w));
    let centre: BTreeMap<usize, Vec3> = middles
        .iter()
        .map(|(&bone, &(s, w))| (bone, s / w))
        .collect();
    let mut next =
        centre
            .iter()
            .map(|(&bone, &at)| (bone, None, at))
            .min_by(|(_, _, a), (_, _, b)| {
                let off = |at: &Vec3| at.distance_squared(hand.unwrap_or(sum / all));
                off(a).total_cmp(&off(b))
            });
    while let Some((bone, from, at)) = next {
        middles.remove(&bone);
        out.push(Joint { bone, from, at });
        next = shared
            .iter()
            .filter(|((a, b), _)| !middles.contains_key(a) && middles.contains_key(b))
            .max_by(|(_, (_, v)), (_, (_, w))| v.total_cmp(w))
            .map(|(&(a, b), &(sum, w))| (b, Some(a), sum / w))
            .or_else(|| {
                // A loose piece goes with the bone it's nearest to.
                let placed = || out.iter().map(|j| (j.bone, centre[&j.bone]));
                middles
                    .keys()
                    .map(|&b| (b, centre[&b]))
                    .flat_map(|(b, at)| placed().map(move |(a, to)| (b, a, at, to)))
                    .min_by(|(_, _, a, b), (_, _, c, d)| {
                        a.distance_squared(*b).total_cmp(&c.distance_squared(*d))
                    })
                    .map(|(b, a, at, _)| (b, Some(a), at))
            });
    }
    out
}

fn turns(m: &Mat4) -> bool {
    m.is_finite() && m.determinant().abs() > 1e-6
}

/// Fades `bones` towards `from` by `w`, each about its joint with the bone it hangs from, so
/// that the body stays whole however far it turns between the two.
fn blend_bones(joints: &[Joint], bones: &mut [Mat4], from: &[Mat4], w: f32) {
    carry_bones(joints, bones, None, from, w, None);
}

/// `blend_bones` for bones that were at `start` as the fade began: they are off their way by as
/// much as `from` was then, less and less. While both go on, the nearer way round from one to
/// the other would change sides. The chest and arms go `late`, so much of `from` still in them.
fn carry_bones(
    joints: &[Joint],
    bones: &mut [Mat4],
    start: Option<&[Mat4]>,
    from: &[Mat4],
    w: f32,
    late: Option<(&Rig, f32)>,
) {
    if bones.len() != from.len() {
        return;
    }
    let to = bones.to_vec();
    let start = start.filter(|start| start.len() == to.len());
    let known = |j: &&Joint| j.bone.max(j.from.unwrap_or(0)) < to.len();
    for j in joints.iter().filter(known) {
        let on = j
            .from
            .filter(|&p| [&to[p], &from[p], &bones[p]].into_iter().all(turns));
        let on = on.filter(|&p| start.is_none_or(|start| turns(&start[p])));
        let hung = |all: &[Mat4]| on.map_or(all[j.bone], |p| all[p].inverse() * all[j.bone]);
        let a = hung(&to);
        let b = match start.map(hung).filter(turns) {
            Some(start) => a * start.inverse() * hung(from),
            None => hung(from),
        };
        let w = late.map_or(w, |(rig, late)| w + rig.upper_weight(j.bone, late - w));
        let now = blend_mat(a, b, w, Some(j.at));
        bones[j.bone] = on.map_or(now, |p| bones[p] * now);
    }
}

fn blend_mat(a: Mat4, b: Mat4, w: f32, pivot: Option<Vec3>) -> Mat4 {
    if w <= 0.0 {
        return a;
    }
    if w >= 1.0 {
        return b;
    }
    if !turns(&a) || !turns(&b) {
        return if w < 0.5 { a } else { b };
    }
    let (sa, ra, ta) = a.to_scale_rotation_translation();
    let (sb, rb, tb) = b.to_scale_rotation_translation();
    if !ra.is_finite() || !rb.is_finite() {
        return if w < 0.5 { a } else { b };
    }
    let rb = if ra.dot(rb) < 0.0 { -rb } else { rb };
    let s = sa.lerp(sb, w);
    let r = ra.slerp(rb, w);
    let t = if let Some(p) = pivot {
        let pa = a.transform_point3(p);
        let pb = b.transform_point3(p);
        let rs = Mat4::from_scale_rotation_translation(s, r, Vec3::ZERO);
        pa.lerp(pb, w) - rs.transform_point3(p)
    } else {
        ta.lerp(tb, w)
    };
    Mat4::from_scale_rotation_translation(s, r, t)
}

/// The guards' neck and head bones.
const NECK: usize = 5;
const HEAD: usize = 6;

/// Turns a guard's head `deg` about its neck, which follows half way.
fn turn_head(sm: &SubMesh, deg: f32, bones: &mut [Mat4]) {
    let (mut pivot, mut n) = (Vec3A::ZERO, 0.0);
    for v in &sm.mesh.vertices {
        if v.bones[0] as usize == NECK {
            pivot += skin(bones, sm.mesh.initial, v);
            n += 1.0;
        }
    }
    if n == 0.0 || bones.len() <= HEAD {
        return;
    }
    let pivot = Mat4::from_translation((pivot / n).into());
    for (bone, deg) in [(NECK, deg / 2.0), (HEAD, deg)] {
        bones[bone] =
            pivot * Mat4::from_rotation_z(deg.to_radians()) * pivot.inverse() * bones[bone];
    }
}

/// Bone layout shared across Conquer hero rigs (81-bone body 1; 84-bone bodies 2–4). Limbs are
/// the left, then the right.
struct Rig {
    pelvis: usize,
    pelvis_hi: usize,
    spine: usize,
    mid_spine: usize,
    chest: usize,
    neck: usize,
    head: usize,
    /// Collarbone, upper arm, forearm, hand and fingers.
    arms: [Range<usize>; 2],
    cape: Range<usize>,
    /// Thigh, calf, foot and toes.
    legs: [Range<usize>; 2],
    skirt: Range<usize>,
}

const UPPER_ARM: usize = 1;
const FOREARM: usize = 2;
const HAND: usize = 3;
const THIGH: usize = 0;
const CALF: usize = 1;
const FOOT: usize = 2;

static RIGS: [(usize, Rig); 2] = [
    (
        81,
        Rig {
            pelvis: 2,
            pelvis_hi: 2,
            spine: 3,
            mid_spine: 4,
            chest: 5,
            neck: 6,
            head: 7,
            arms: [9..15, 15..21],
            cape: 21..36,
            legs: [39..44, 44..49],
            skirt: 49..81,
        },
    ),
    (
        84,
        Rig {
            pelvis: 1,
            pelvis_hi: 2,
            spine: 3,
            mid_spine: 3,
            chest: 4,
            neck: 5,
            head: 6,
            arms: [8..16, 16..24],
            cape: 24..39,
            legs: [42..47, 47..52],
            skirt: 52..84,
        },
    ),
];

impl Rig {
    fn of(bones: usize) -> Option<&'static Self> {
        RIGS.iter().find(|(n, _)| *n == bones).map(|(_, rig)| rig)
    }

    /// Blend weight in `[0, w]` for upper-body cast overlays (0 = moving legs, 1 = cast torso/arms).
    fn upper_weight(&self, bone: usize, w: f32) -> f32 {
        if bone == self.spine {
            0.55 * w
        } else if bone == self.mid_spine {
            0.8 * w
        } else if (self.chest..self.cape.end).contains(&bone) {
            w
        } else {
            0.0
        }
    }

    /// Lower-body non-leg bones (root, pelvis, belt, skirt) that follow the spin yaw directly.
    fn is_hip_or_skirt(&self, bone: usize) -> bool {
        bone <= self.pelvis_hi
            || (self.cape.end..self.legs[0].start).contains(&bone)
            || self.skirt.contains(&bone)
    }
}

/// A moment of loading a pistol.
struct Loading {
    /// Where the pistol's wrist is, then the other: across, ahead and up from between the
    /// shoulders, in arms' lengths; and how much of that shows.
    hands: [(Vec3, f32); 2],
    /// How far the barrel is up from level, and over to the other hand.
    raise: f32,
    tilt: f32,
    /// How far he bends over it.
    stoop: f32,
    /// How far the other hand's weapon is put up.
    hung: f32,
}

impl Loading {
    /// `t` of the way through, 0 to 1, with the other hand's weapon put up at `hilt`.
    fn at(t: f32, hilt: Vec3) -> Self {
        const UP: Vec3 = Vec3::new(0.08, 0.5, -0.68);
        const PUSHED: Vec3 = Vec3::new(0.08, 0.48, -0.74);
        const LIFTED: Vec3 = Vec3::new(0.1, 0.52, -0.5);
        const OUT: Vec3 = Vec3::new(0.2, 0.9, -0.12);
        const BELT: Vec3 = Vec3::new(-0.45, 0.12, -0.98);
        const MUZZLE: Vec3 = Vec3::new(0.02, 0.62, -0.02);
        const RAMMED: Vec3 = Vec3::new(0.04, 0.6, -0.3);
        const ASIDE: Vec3 = Vec3::new(-0.45, 0.3, -0.5);
        const LEVEL: [f32; 3] = [0.0; 3];
        const RAISED: [f32; 3] = [1.65, 0.25, 0.85];
        const LOOKS: [f32; 3] = [1.65, 0.25, 1.0];
        let keys: [(f32, (Vec3, f32), (Vec3, f32), [f32; 3]); 16] = [
            (0.0, (UP, 0.0), (hilt, 0.0), LEVEL),
            (0.12, (UP, 1.0), (hilt, 1.0), RAISED),
            (0.16, (UP, 1.0), (hilt, 1.0), LOOKS),
            (0.24, (UP, 1.0), (BELT, 1.0), LOOKS),
            (0.3, (UP, 1.0), (BELT, 1.0), LOOKS),
            (0.4, (UP, 1.0), (MUZZLE, 1.0), RAISED),
            (0.47, (PUSHED, 1.0), (RAMMED, 1.0), LOOKS),
            (0.54, (UP, 1.0), (MUZZLE, 1.0), RAISED),
            (0.61, (PUSHED, 1.0), (RAMMED, 1.0), LOOKS),
            (0.68, (UP, 1.0), (MUZZLE, 1.0), RAISED),
            (0.74, (PUSHED, 1.0), (RAMMED, 1.0), LOOKS),
            (0.82, (LIFTED, 1.0), (hilt, 1.0), [1.5, 0.2, 0.7]),
            (0.85, (LIFTED, 1.0), (hilt, 1.0), [1.5, 0.2, 0.5]),
            (0.91, (OUT, 1.0), (ASIDE, 0.6), LEVEL),
            (0.95, (OUT, 1.0), (ASIDE, 0.1), LEVEL),
            (1.0, (OUT, 0.0), (ASIDE, 0.0), LEVEL),
        ];
        let next = keys.iter().position(|key| t < key.0);
        let next = next.unwrap_or(keys.len() - 1);
        let (a, b) = (&keys[next - 1], &keys[next]);
        let hung = Self::hung(t);
        let t = crate::air::smooth(a.0, b.0, t);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let hand = |a: (Vec3, f32), b: (Vec3, f32)| (a.0.lerp(b.0, t), mix(a.1, b.1));
        let [raise, tilt, stoop] = std::array::from_fn(|i| mix(a.3[i], b.3[i]));
        Self {
            hands: [hand(a.1, b.1), hand(a.2, b.2)],
            raise,
            tilt,
            stoop,
            hung,
        }
    }

    fn hung(t: f32) -> f32 {
        crate::air::smooth(0.1, 0.14, t) - crate::air::smooth(0.83, 0.87, t)
    }
}

/// How the upper arm and the forearm turn to bring the wrist `to` there, with `pull` on the elbow.
fn bent([shoulder, elbow, wrist]: [Vec3; 3], to: Vec3, pull: Vec3) -> [Quat; 2] {
    let (upper, fore) = (elbow - shoulder, wrist - elbow);
    let (a, b) = (upper.length(), fore.length());
    let way = to - shoulder;
    let far = way.length().clamp((a - b).abs() * 1.01, (a + b) * 0.999);
    let way = way.normalize();
    let along = (a * a + far * far - b * b) / (2.0 * far);
    let off = (upper / a + pull).reject_from_normalized(way).normalize();
    let bend = way * along + off * (a * a - along * along).max(0.0).sqrt();
    let first = Quat::from_rotation_arc(upper / a, bend / a);
    let second = Quat::from_rotation_arc(first * fore / b, (way * far - bend) / b);
    [first, second * first]
}

/// How a leg's thigh and calf turn for its ankle to come to `to`, its knee on the side it is on.
/// One nearly straight tells no side: its knee goes `ahead`, as far as that is `ours` to say.
fn stepped([hip, knee, ankle]: [Vec3; 3], to: Vec3, ahead: Vec3, ours: f32) -> [Quat; 2] {
    let (thigh, calf) = (knee - hip, ankle - knee);
    let (a, b) = (thigh.length(), calf.length());
    let (was, way) = ((ankle - hip).normalize(), to - hip);
    let far = way.length();
    // It comes to its full length slowly.
    let (long, last) = (0.955 * (a + b), 0.04 * (a + b));
    let slow = if far > long {
        long + last * (1.0 - (-(far - long) / last).exp())
    } else {
        far
    };
    let far = (far + (slow - far) * ours).clamp((a - b).abs() * 1.01, (a + b) * 0.9995);
    let way = way.normalize_or(was);
    let off = (thigh / a).reject_from_normalized(was);
    let straight = ours * (1.0 - crate::air::smooth(0.05, 0.3, off.length()));
    let side = off.normalize_or_zero() * (1.0 - straight)
        + ahead.reject_from_normalized(was).normalize_or_zero() * straight;
    // The knee is a hinge: its axis stays while the leg swings.
    let off = was.cross(side).cross(way);
    let along = (a * a + far * far - b * b) / (2.0 * far);
    let bend = way * along + off.normalize_or_zero() * (a * a - along * along).max(0.0).sqrt();
    let first = Quat::from_rotation_arc(thigh / a, (bend / a).normalize());
    let second = first * calf / b;
    let second = Quat::from_rotation_arc(second.normalize(), ((way * far - bend) / b).normalize());
    [first, second * first]
}

fn rot_around(pivot: Vec3, axis: Vec3, angle: f32) -> Mat4 {
    Mat4::from_translation(pivot)
        * Mat4::from_axis_angle(axis, angle)
        * Mat4::from_translation(-pivot)
}

/// How a dangling arm and leg move, each side out of step with the other: how far at rest, how
/// fast and from where in its swing.
struct Flail {
    raise: [f32; 3],
    forward: [f32; 3],
    elbow: [f32; 3],
    elbow_open: f32,
    wrist: [f32; 2],
    kick: [f32; 3],
    splay: f32,
    knee: f32,
}

const FLAILS: [Flail; 2] = [
    Flail {
        raise: [0.98, 4.9, 0.3],
        forward: [0.16, 4.2, 1.2],
        elbow: [0.44, 4.9, -0.5],
        elbow_open: 0.5,
        wrist: [5.6, -0.9],
        kick: [0.36, 5.6, 0.0],
        splay: 0.8,
        knee: 0.62,
    },
    Flail {
        raise: [1.02, 5.3, 3.4],
        forward: [0.14, 4.6, 4.3],
        elbow: [0.46, 5.3, 2.6],
        elbow_open: 3.6,
        wrist: [5.9, 2.2],
        kick: [0.34, 6.15, std::f32::consts::PI * 0.92],
        splay: 2.9,
        knee: 0.60,
    },
];

/// Where a posed body's bones meet, by the vertices they move.
struct Joints {
    /// Each bone's vertices: their sum, count, and least and greatest height.
    own: Vec<(Vec3, f32, f32, f32)>,
    /// The sum and count of those two bones share.
    links: HashMap<(usize, usize), (Vec3, f32)>,
}

impl Joints {
    fn of(sm: &SubMesh, bones: &[Mat4]) -> Self {
        let n = bones.len();
        let mut own = vec![(Vec3::ZERO, 0.0, f32::MAX, f32::MIN); n];
        let mut links: HashMap<(usize, usize), (Vec3, f32)> = HashMap::new();
        for v in &sm.mesh.vertices {
            let p = Vec3::from(skin(bones, sm.mesh.initial, v));
            let [b0, b1] = v.bones.map(|b| b as usize);
            if let Some((sum, count, lo, hi)) = own.get_mut(b0) {
                (*sum, *count) = (*sum + p, *count + 1.0);
                (*lo, *hi) = (lo.min(p.z), hi.max(p.z));
            }
            if v.weights[1] > 0.0 && b0.max(b1) < n && b0 != b1 {
                let (sum, count) = links.entry((b0.min(b1), b0.max(b1))).or_default();
                (*sum, *count) = (*sum + p, *count + 1.0);
            }
        }
        Self { own, links }
    }

    fn own(&self, b: usize) -> Option<(Vec3, f32, f32)> {
        let (sum, count, lo, hi) = self.own[b];
        (count > 0.0).then(|| (sum / count, lo, hi))
    }

    fn center(&self, b: usize) -> Option<Vec3> {
        self.own(b).map(|(at, ..)| at)
    }

    fn top(&self, b: usize) -> Option<Vec3> {
        self.own(b).map(|(at, lo, _)| at.with_z(lo))
    }

    fn bottom(&self, b: usize) -> Option<Vec3> {
        self.own(b).map(|(at, _, hi)| at.with_z(hi))
    }

    fn link(&self, a: usize, b: usize) -> Option<Vec3> {
        let &(sum, count) = self.links.get(&(a.min(b), a.max(b)))?;
        Some(sum / count)
    }

    /// Where a limb's bone hangs from the one before it.
    fn next(&self, b: usize) -> Option<Vec3> {
        self.link(b - 1, b).or_else(|| self.top(b))
    }

    fn shoulders(&self, rig: &Rig) -> Option<[Vec3; 2]> {
        let at = |side: usize| {
            let upper = rig.arms[side].start + UPPER_ARM;
            self.link(rig.chest, upper).or_else(|| self.next(upper))
        };
        Some([at(0)?, at(1)?])
    }
}

/// Computes world-space FK delta matrices per bone for a hero suspended by the collar in mid-air:
/// pendulum swing from the grab point, supple spine counter-twist, expressive arm flailing,
/// asynchronous backward-bending leg kicks, head look-around, and trailing cloth/cape sway.
fn dangle_pose(
    sm: &SubMesh,
    bones: &[Mat4],
    facing_deg: f32,
    d: Dangle,
) -> Option<(&'static Rig, Vec<Mat4>)> {
    let n = bones.len();
    let rig = Rig::of(n)?;
    let joints = Joints::of(sm, bones);
    let center = |b| joints.center(b);
    let top = |b| joints.top(b);
    let bottom = |b| joints.bottom(b);
    let link = |a, b| joints.link(a, b);
    let next = |b| joints.next(b);

    let shoulders = joints.shoulders(rig)?;
    let between = (shoulders[0] + shoulders[1]) * 0.5;
    let chest_c = center(rig.chest).unwrap_or(between);
    let pelvis_c = center(rig.pelvis)
        .or_else(|| center(rig.pelvis_hi))
        .unwrap_or(chest_c + Vec3::new(0.0, 0.0, 38.0));
    let neck_p = link(rig.chest, rig.neck)
        .or_else(|| bottom(rig.neck))
        .or_else(|| bottom(rig.head))
        .unwrap_or(chest_c - Vec3::new(0.0, 0.0, 10.0));
    let head_p = link(rig.neck, rig.head)
        .or_else(|| bottom(rig.head))
        .unwrap_or(neck_p - Vec3::new(0.0, 0.0, 5.0));
    let collar_p = between.lerp(neck_p, 0.45);
    let waist_p = pelvis_c.lerp(chest_c, 0.45);

    // Character anatomical frame (model Z points down; -Y faces the viewer).
    let side = (shoulders[0] - shoulders[1])
        .with_z(0.0)
        .try_normalize()
        .unwrap_or(Vec3::X);
    let up = Vec3::NEG_Z;
    let back = side.cross(up);

    // Screen-plane pendulum axes so drag inertia always aligns with cursor direction.
    let inv_face = Mat4::from_rotation_z(-facing_deg.to_radians());
    let screen_side = inv_face.transform_vector3(Vec3::X);
    let screen_back = inv_face.transform_vector3(Vec3::Y);

    let b = d.blend.clamp(0.0, 1.0);
    let p = d.panic.clamp(0.0, 1.0);
    // Slight speedup when startled or shaken rapidly, always keeping a lively idle cadence.
    let phase = d.time * (1.0 + 0.35 * p);
    let (sx, sy) = (d.swing_x, d.swing_y);
    let swing = |freq: f32, from: f32| (phase * freq + from).sin();

    // Root pendulum swings around the collar grab point with subtle figure-8 yaw squirm.
    let root_yaw = swing(1.9, 0.0) * (0.07 + 0.08 * p) * b;
    let root_bob = swing(5.4, 0.0) * (1.5 + 2.2 * p) * b;
    let m_root = Mat4::from_translation(Vec3::new(0.0, 0.0, root_bob))
        * rot_around(collar_p, screen_back, sx * b)
        * rot_around(collar_p, screen_side, sy * b)
        * rot_around(collar_p, up, root_yaw);

    // Upper chest: slight lean back/forth as they struggle.
    let chest_pitch = (-0.06 + swing(2.8, 0.0) * (0.06 + 0.07 * p)) * b;
    let m_chest = m_root * rot_around(collar_p, side, chest_pitch);

    // Neck & head: look down slightly toward the platform, glancing left/right, lagging sway.
    let head_pitch = (-0.16 + swing(2.3, 0.7) * (0.08 + 0.09 * p)) * b;
    let head_yaw = (swing(1.4, 0.4) * (0.18 + 0.16 * p) - sx * 0.24) * b;
    let head_roll = (-sx * 0.26 + (phase * 2.1).cos() * 0.07) * b;
    let nod = |at: Vec3, k: f32| {
        rot_around(at, side, head_pitch * k)
            * rot_around(at, up, head_yaw * k)
            * rot_around(at, back, head_roll * k)
    };
    let m_neck = m_chest * nod(neck_p, 0.45);
    let m_head = m_neck * nod(head_p, 0.65);

    // Lower spine & pelvis: gentle S-curve lag behind the collar plus counter-twist against arms.
    let waist_lag_x = (sx * 0.22 + swing(2.7, 1.1) * (0.05 + 0.07 * p)) * b;
    let waist_lag_y = (sy * 0.18 + (phase * 3.1 + 0.3).cos() * 0.04) * b;
    let waist_yaw = -swing(1.9, 0.0) * (0.12 + 0.10 * p) * b;
    let sway = |k: f32| {
        m_chest
            * rot_around(waist_p, screen_back, waist_lag_x * k)
            * rot_around(waist_p, screen_side, waist_lag_y * k)
            * rot_around(waist_p, up, waist_yaw * k)
    };
    let m_pelvis = sway(1.0);
    let mut turns = vec![m_pelvis; n];
    turns[rig.spine] = sway(0.55);
    turns[rig.mid_spine] = turns[rig.spine];
    turns[rig.chest] = m_chest;
    turns[rig.neck] = m_neck;
    turns[rig.head] = m_head;

    // Shoulders shrug up under the scruff lift; arms flare out wide and paddle asynchronously.
    let shrug = (0.19 + 0.10 * p + swing(4.4, 0.0) * 0.04) * b;
    // Vertical drag lifts arms overhead when dropping quickly (low-G lag) and pulls down going up,
    // keeping a floor so neither arm folds in front of the chest or face.
    let arm_float = (sy * 0.95).clamp(-0.22, 0.52);
    // Keep lateral arm lag gentle so the leading arm stays wide open instead of crossing the face.
    let arm_lag_x = (sx * 0.14).clamp(-0.18, 0.18) * b;
    let leg_lag_x = (sx * 0.22).clamp(-0.28, 0.28) * b;
    let (paddle, flap) = (0.24 + 0.18 * p, 0.30 + 0.22 * p);
    let mut kicks = 0.0;
    for (i, (f, out)) in FLAILS.iter().zip([1.0, -1.0]).enumerate() {
        let (arm, shoulder) = (rig.arms[i].start, shoulders[i]);
        let elbow = next(arm + FOREARM).unwrap_or(shoulder + Vec3::new(4.0 * out, 0.0, 24.0));
        let wrist = next(arm + HAND).unwrap_or(elbow + Vec3::new(3.0 * out, 0.0, 22.0));
        let raise = f.raise[0] + 0.36 * p + swing(f.raise[1], f.raise[2]) * paddle + arm_float;
        let forward = (f.forward[0] + swing(f.forward[1], f.forward[2]) * flap) * b;
        // Elbows bend forward/up with phase delay; gentle outward flare keeps weapons clear of torso.
        let bend = f.elbow[0] + 0.20 * p + swing(f.elbow[1], f.elbow[2]) * paddle;
        let open = (0.06 + (phase * f.forward[1] + f.elbow_open).cos() * 0.14) * b;
        // Wrists flop gently, carrying held weapons with believable inertia.
        let flop = swing(f.wrist[0], f.wrist[1]) * (0.20 + 0.14 * p) * b;

        let m_clav = m_chest * rot_around(shoulder.lerp(neck_p, 0.55), back, shrug * out);
        let m_upper = m_clav
            * rot_around(shoulder, screen_back, arm_lag_x)
            * rot_around(shoulder, back, raise.clamp(0.62, 1.85) * b * out)
            * rot_around(shoulder, side, forward);
        let m_fore = m_upper
            * rot_around(elbow, side, bend.max(0.14) * b)
            * rot_around(elbow, back, open * out);
        turns[arm] = m_clav;
        turns[arm + UPPER_ARM] = m_upper;
        turns[arm + FOREARM] = m_fore;
        turns[arm + HAND..rig.arms[i].end].fill(m_fore * rot_around(wrist, side, flop));

        // Legs: lively asynchronous air-treading / bicycling kicks with strictly backward knee bends.
        let leg = rig.legs[i].start;
        let hip = link(rig.pelvis, leg)
            .or_else(|| link(rig.pelvis_hi, leg))
            .or_else(|| top(leg))
            .unwrap_or(pelvis_c + Vec3::new(10.0 * out, 0.0, 6.0));
        let knee = next(leg + CALF).unwrap_or(hip + Vec3::new(2.0 * out, 0.0, 38.0));
        let ankle = next(leg + FOOT).unwrap_or(knee + Vec3::new(out, 0.0, 42.0));
        let k = phase * f.kick[1] + f.kick[2];
        let kick = (f.kick[0] + 0.14 * p + k.sin() * (0.42 + 0.26 * p)) * b;
        let splay = (0.16 + (k * 0.6 + f.splay).sin() * (0.11 + 0.08 * p)) * b;
        // Negative rotation around `side` bends the hanging calf backward (anatomical knee bend only).
        let bend = f.knee + 0.22 * p + (k - 0.85).sin() * (0.40 + 0.24 * p);
        // Feet droop under gravity with a soft ankle whip.
        let droop = (0.38 + (k - 1.5).sin() * (0.22 + 0.14 * p)) * b;
        let m_thigh = m_pelvis
            * rot_around(hip, screen_back, leg_lag_x)
            * rot_around(hip, back, splay * out)
            * rot_around(hip, side, kick);
        let m_calf = m_thigh * rot_around(knee, side, -bend.clamp(0.12, 1.48) * b);
        turns[leg + THIGH] = m_thigh;
        turns[leg + CALF] = m_calf;
        turns[leg + FOOT..rig.legs[i].end].fill(m_calf * rot_around(ankle, side, -droop));
        kicks += kick;
    }

    // Trailing cloth: back cape billows off the chest, skirt follows pelvis + average kick sway.
    let billow = (0.16 + 0.16 * p + swing(7.2, 0.0) * (0.09 + 0.08 * p)) * b;
    let cape_lag = (sx * 0.45).clamp(-0.55, 0.55) * b;
    let m_cape = rot_around(between, screen_back, cape_lag) * rot_around(between, side, -billow);
    turns[rig.cape.clone()].fill(m_chest * m_cape);
    let skirt_lag = (sx * 0.34).clamp(-0.40, 0.40) * b;
    let m_skirt =
        rot_around(pelvis_c, screen_back, skirt_lag) * rot_around(pelvis_c, side, kicks * 0.42);
    turns[rig.skirt.clone()].fill(m_pelvis * m_skirt);
    Some((rig, turns))
}

/// A standing body with `Poise` over it, its feet where they were; `head` is where it holds
/// its head's mesh, which faces -Y.
fn poise_pose(
    sm: &SubMesh,
    bones: &[Mat4],
    head: Mat4,
    p: Poise,
) -> Option<(&'static Rig, Vec<Mat4>)> {
    /// Where the viewer is above the hero's eyes, in radians.
    const VIEWER: f32 = 0.42;

    let rig = Rig::of(bones.len())?;
    let joints = Joints::of(sm, bones);
    let shoulders = joints.shoulders(rig)?;
    let pelvis = joints.center(rig.pelvis).or(joints.center(rig.pelvis_hi))?;
    let nape = joints
        .link(rig.neck, rig.head)
        .or_else(|| joints.bottom(rig.head))?;
    let between = (shoulders[0] + shoulders[1]) * 0.5;
    let across = (shoulders[0] - shoulders[1]).with_z(0.0);
    let side = across.try_normalize().unwrap_or(Vec3::X);
    let back = side.cross(Vec3::NEG_Z);
    let waist = pelvis.lerp(between, 0.3);
    let shift = Mat4::from_translation;
    let mut turns = vec![Mat4::IDENTITY; bones.len()];

    let face = head.transform_vector3(Vec3::NEG_Y);
    let up = (-face.z).atan2(face.x.hypot(face.y));
    let yaw = -face.x.atan2(-face.y);
    let yaw = yaw.clamp(-0.6, 0.6) * (p.look + p.meet) + 0.6 * p.aside;
    let pitch =
        (VIEWER - up).clamp(0.0, 0.6) * p.look + (-up).clamp(-0.2, 0.5) * p.meet - 0.3 * p.nod;

    // Who stoops has more to straighten.
    let spine = between - pelvis;
    let stoop = back.dot(-spine).atan2(-spine.z).clamp(0.0, 0.5);
    let lean = (0.05 + 0.3 * stoop) * p.square + 0.035 * p.breath;
    let upper = |k: f32| {
        shift(Vec3::NEG_Z * (p.square + 2.2 * p.breath) * k)
            * rot_around(waist, Vec3::Z, 0.2 * yaw * k)
            * rot_around(waist, Vec3::Y, -p.bank * k)
            * rot_around(waist, Vec3::X, -p.lean * k)
            * rot_around(waist, side, lean * k)
    };
    let chest = upper(1.0);
    turns[rig.spine] = upper(0.4);
    turns[rig.mid_spine] = upper(if rig.mid_spine == rig.spine { 0.5 } else { 0.7 });
    turns[rig.chest] = chest;
    turns[rig.cape.clone()].fill(chest);

    // About the screen's axes, not the shoulders': in a turned stance the head still faces us.
    let nape_now = chest.transform_point3(nape);
    let head = |k: f32| {
        shift(nape_now)
            * Mat4::from_rotation_y(0.16 * p.tilt * k)
            * Mat4::from_rotation_z(yaw * k)
            * Mat4::from_rotation_x(pitch * k)
            * shift(-nape)
    };
    turns[rig.neck] = head(0.4);
    turns[rig.head..rig.arms[0].start].fill(head(1.0));

    for (i, out) in [1.0, -1.0].into_iter().enumerate() {
        let (arm, shoulder) = (&rig.arms[i], shoulders[i]);
        let collar = chest
            * rot_around(between, Vec3::NEG_Z, 0.17 * p.square * out)
            * rot_around(between, back, 0.07 * p.breath * out);
        // Moved with the shoulder, not turned: a shield would swing round, crossed arms sink in.
        let moved = collar.transform_point3(shoulder) - chest.transform_point3(shoulder);
        let (elbow, wrist) = (arm.start + FOREARM, arm.start + HAND);
        let (elbow_at, wrist_at) = (joints.next(elbow)?, joints.next(wrist)?);
        // Only an arm that hangs is drawn in: one crossed or on the hip stays there.
        let hangs = (wrist_at - elbow_at).normalize_or_zero().z;
        let grip = p.grip * crate::air::smooth(0.6, 0.9, hangs);
        let upper = shift(moved)
            * chest
            * rot_around(shoulder, back, 0.05 * p.square * out)
            * rot_around(shoulder, side, -0.13 * grip);
        let fore = upper * rot_around(elbow_at, side, 0.4 * grip);
        turns[arm.clone()].fill(fore * rot_around(wrist_at, side, -0.18 * grip));
        turns[arm.start] = collar;
        turns[arm.start + UPPER_ARM] = upper;
        turns[elbow] = fore;
    }
    Some((rig, turns))
}

fn skin(bones: &[Mat4], initial: Mat4, v: &tq::c3::Vertex) -> Vec3A {
    let at = Vec3A::from(v.pos);
    let bone = |b: u32| bones.get(b as usize).unwrap_or(&initial);
    let mut p = bone(v.bones[0]).transform_point3a(at) * v.weights[0];
    if v.weights[1] > 0.0 {
        p += bone(v.bones[1]).transform_point3a(at) * v.weights[1];
    }
    p
}

fn sample(motion: Option<&Motion>, frame: f32, out: &mut Vec<Mat4>) {
    match motion {
        Some(m) => m.pose(frame, out),
        None => out.clear(),
    }
}

fn dummy_matrix(
    mesh: &SubMesh,
    clip: Option<&Clip>,
    stand: Option<&Clip>,
    index: usize,
    frame: f32,
    scratch: &mut Vec<Mat4>,
) -> Mat4 {
    let track = clip
        .and_then(|c| c.tracks.get(index))
        .or(mesh.own_motion.as_ref());
    let mut matrix = first_bone(track, frame, scratch);
    // A skewed hand keeps its place and holds the stand's turn.
    if track.is_some_and(|t| t.skewed)
        && let Some(still) = stand.and_then(|c| c.tracks.get(index))
    {
        matrix = Mat4 {
            w_axis: matrix.w_axis,
            ..first_bone(Some(still), 0.0, scratch)
        };
    }
    matrix * mesh.mesh.initial
}

#[derive(Clone, Copy)]
pub struct UpperPose {
    pub action: u32,
    pub frame: f32,
    pub weight: f32,
    /// How far it is turned from the way its legs go, in degrees.
    pub turn: f32,
}

/// Independent mount/rider placement during mount transitions (air drop, ground leap).
#[derive(Clone, Copy, Debug)]
pub struct MountOffset {
    /// Screen offset from `pose.feet` to the horse's ground feet.
    pub feet: Vec2,
    /// Horse opacity (0..=1) while arriving.
    pub alpha: f32,
    /// Vertical settle offset on the horse in screen pixels (positive = up, negative = dip).
    pub horse_lift: f32,
    /// How far the horse is turned from the way the rider faces, in degrees.
    pub horse_turn: f32,
    /// Horse nose-up/down pitch in degrees (positive = rear up, negative = dip/brake).
    pub horse_pitch: f32,
    /// Rider vertical offset above the saddle in screen pixels (0 = seated on `v_mount`).
    pub rider_lift: f32,
    /// Rider forward/back lean in degrees (positive = lean forward).
    pub rider_pitch: f32,
    /// Rider side tilt in degrees.
    pub rider_roll: f32,
    pub bend: f32,
    pub seat: f32,
    /// Optional full-body rider skeletal cross-fade: `(from_action, from_frame, weight)`.
    pub rider_blend: Option<(u32, f32, f32)>,
    /// Keep the unmounted jump clip (grounded root) so somersaults finish cleanly before seating.
    pub unmounted_rider: bool,
    /// Drop progress (0..=1) used to raise the descent floor up to the saddle without popping at start.
    pub drop_t: f32,
}

impl Default for MountOffset {
    fn default() -> Self {
        Self {
            feet: Vec2::ZERO,
            alpha: 1.0,
            horse_turn: 0.0,
            horse_lift: 0.0,
            horse_pitch: 0.0,
            rider_lift: 0.0,
            rider_pitch: 0.0,
            rider_roll: 0.0,
            bend: 0.0,
            seat: 1.0,
            rider_blend: None,
            unmounted_rider: false,
            drop_t: 1.0,
        }
    }
}

/// A gesture's frames, and the least and most it takes: some clips have half the frames of the
/// others for the same movement. A long one, as the dances are, keeps the original's pace.
pub const GESTURE_FRAME_MS: f64 = 60.0;
const GESTURE_MS: [f64; 2] = [1500.0, 2200.0];
const LONG_FRAME_MS: f64 = 33.0;
/// How long a role takes from how it stood into its gesture, and back.
pub const INTO_GESTURE_MS: f32 = 380.0;
pub const OUT_OF_GESTURE_MS: f32 = 550.0;

pub fn is_gesture(action: u32) -> bool {
    matches!(
        action,
        1..=21 | 150 | 160 | 170 | 190 | 200 | 210 | 230 | 231 | rules::hero::SIT | 270 | 271
    )
}

/// How long a gesture of so many frames takes.
pub fn gesture_ms(frames: u32) -> f64 {
    let frames = frames as f64;
    (frames * GESTURE_FRAME_MS)
        .clamp(GESTURE_MS[0], GESTURE_MS[1])
        .max(frames * LONG_FRAME_MS)
}

/// A breath of a role at rest. The oldest stands have 16 to 21 frames for it, the later ones 41.
const BREATH_MS: f32 = 3000.0;

/// How long each frame of a stand shows, `least` or more: a short one plays slower.
pub fn stand_frame_ms(frames: u32, least: f32) -> f32 {
    (BREATH_MS / frames.max(1) as f32).max(least)
}

/// How long (ms) the clip a role leaves fades into the next, so a change of motion (setting off,
/// stopping, a blow ending) never pops.
pub const FADE_MS: f32 = 120.0;
/// A blow, jump or dash takes over quicker, so it still reads at once.
pub const FADE_INTO_ACTION_MS: f32 = 60.0;

/// How much of the clip a role left still shows `ms` into a fade of `span` ms.
pub fn fade_weight(ms: f32, span: f32) -> f32 {
    let t = (ms / span.max(1.0)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// What the feet do as one motion goes over into another.
#[derive(Clone, Copy, PartialEq)]
enum Footing {
    Stands,
    /// Out of a stride.
    Stops,
    /// Standing before and after, but elsewhere or turned another way.
    Shifts,
    SitsDown,
    GetsUp,
}

impl Footing {
    /// None where the motions have steps of their own, or it lies.
    fn of(from: u32, to: u32) -> Option<Self> {
        const SIT: u32 = rules::hero::SIT;
        let strides = |a| matches!(a, 110 | 111 | 120 | 121);
        match (from, to) {
            // Off the ground into a stride, the legs unfold as they go.
            (SIT, to) if strides(to) => None,
            (270 | 271, _) | (_, 270 | 271) => None,
            (SIT, _) => Some(Self::GetsUp),
            (_, SIT) => Some(Self::SitsDown),
            (from, to) if from == to => Some(Self::Shifts),
            (from, to) if strides(from) => {
                (to == STAND || to == crate::hero::BATTLE_STAND || is_gesture(to))
                    .then_some(Self::Stops)
            }
            (_, to) => (!strides(to)).then_some(Self::Stands),
        }
    }
}

/// Whether clip `b` after `a` is only the next stride, on the other foot, which flows on.
pub fn next_foot(a: u32, b: u32) -> bool {
    matches!((a, b), (110 | 111, 110 | 111) | (120 | 121, 120 | 121))
}

/// Where one that goes from `a` to `b`, straight or `round` its thrower, is at `t` of its way.
pub fn swung(a: Vec2, b: Vec2, round: Option<Vec2>, t: f32) -> Vec2 {
    let ground = Vec2::new(1.0, 2.0);
    round.map_or(a.lerp(b, t), |c| {
        c + rules::skill::swing((a - c) * ground, (b - c) * ground, t) / ground
    })
}

/// What fade starts when the clip shown goes from `was` to `now` (actions and frames): none
/// for the same clip going on or the next stride, else from where the old one was.
pub fn fade_from(was: (u32, f32), now: (u32, f32), restart: bool) -> Option<(u32, f32)> {
    let changed = was.0 != now.0 && !next_foot(was.0, now.0);
    let replayed = restart && was.0 == now.0 && now.1 + 1.0 < was.1;
    (changed || replayed).then_some(was)
}

/// How high a scythe's blade passes through a foe: at its chest, or low when whirled round.
pub const CHEST_HIGH: f32 = 100.0;
pub const WHIRL_HIGH: f32 = 45.0;

/// Where the tip of a role's weapon is.
#[derive(Clone, Copy)]
pub struct Tip {
    /// Off its feet on the ground, and how surely.
    pub at: Vec2,
    pub w: f32,
    /// How high the middle of a scythe's blade passes there, if its chain gives way to it.
    pub high: Option<f32>,
    /// The clip and the frame of a swing that has it there.
    pub touch: Option<(u32, f32)>,
}

pub struct Pose {
    pub action: u32,
    pub frame: f32,
    pub facing_deg: f32,
    pub feet: Vec2,
    /// Screen pixels the model and its shadow are raised by.
    pub lift: f32,
    pub ground: f32,
    pub scale: f32,
    pub tip: Option<Tip>,
    /// Optional upper-body clip blended over the lower-body movement clip (unmounted moving casts).
    pub upper: Option<UpperPose>,
    /// Optional independent mount animation `(action, frame)` to keep a mount's stride unbroken.
    pub mount: Option<(u32, f32)>,
    /// Optional mount skeletal cross-fade: `(from_action, from_frame, weight)`.
    pub mount_blend: Option<(u32, f32, f32)>,
    /// Optional independent mount placement while a rider drops onto it from mid-air.
    pub mount_offset: Option<MountOffset>,
    /// The clip it just left `(action, frame, weight)`, faded out over the new one so a change
    /// of motion never pops.
    pub fade: Option<(u32, f32, f32)>,
    /// When this is, for a hero who goes on from how it was last drawn, and none for an image it
    /// left; and when that fade began.
    pub now: f64,
    pub began: Option<f64>,
    /// How much of the clip it left the chest and arms still show, if they come after the legs.
    pub late: f32,
    /// How far on the screen the hero has come since that fade began, and still goes.
    pub slid: [Vec2; 2],
    /// How far it has turned since, and still turns, in degrees.
    pub turned: [f32; 2],
    /// The frame it was on itself as that fade began.
    pub onto: Option<f32>,
    /// `Model::poise` and `Model::drawn` at the time: an image it left keeps its own.
    pub poise: Option<Poise>,
    pub drawn: bool,
    /// Seconds its water has flowed.
    pub water: f32,
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            action: STAND,
            frame: 0.0,
            facing_deg: 0.0,
            feet: Vec2::ZERO,
            lift: 0.0,
            ground: 0.0,
            scale: ROLE_SCALE,
            tip: None,
            upper: None,
            mount: None,
            mount_blend: None,
            mount_offset: None,
            fade: None,
            now: 0.0,
            began: None,
            late: 0.0,
            slid: [Vec2::ZERO; 2],
            turned: [0.0; 2],
            onto: None,
            poise: None,
            drawn: false,
            water: 0.0,
        }
    }
}

impl Pose {
    fn view(&self) -> Mat4 {
        Mat4::from_rotation_x(TILT_DEG.to_radians())
            * Mat4::from_rotation_z(self.facing_deg.to_radians())
    }
}

/// A role's drawn triangles for mouse picking.
#[derive(Clone, Default)]
pub struct Hull {
    offset: Vec2,
    mesh: Option<Arc<RoleMesh>>,
}

impl From<Arc<RoleMesh>> for Hull {
    fn from(mesh: Arc<RoleMesh>) -> Self {
        Self {
            offset: Vec2::ZERO,
            mesh: Some(mesh),
        }
    }
}

#[cfg(test)]
impl From<Vec<[Vec2; 3]>> for Hull {
    fn from(tris: Vec<[Vec2; 3]>) -> Self {
        let mut mesh = RoleMesh::default();
        mesh.vertices
            .extend(tris.as_flattened().iter().map(|p| Vertex {
                pos: [p.x, p.y, 0.0],
                uv: [0.0; 2],
                color: [1.0; 4],
            }));
        mesh.indices.extend(0..mesh.vertices.len() as u32);
        mesh.close("", 0, true, false);
        mesh.around = around(&mesh.vertices);
        Arc::new(mesh).into()
    }
}

impl Hull {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The box round the figure, if it is drawn.
    pub fn bounds(&self) -> Option<(Vec2, Vec2)> {
        let (min, max) = self.mesh.as_ref()?.close_box()?;
        Some((min + self.offset, max + self.offset))
    }

    pub fn at(&self, offset: Vec2) -> Self {
        Self {
            offset,
            ..self.clone()
        }
    }

    /// Whether a world point falls in the box around the figure, and if so whether on the
    /// figure itself: the mouse needn't find the mesh between legs or arms.
    pub fn reach(&self, p: Vec2) -> Option<bool> {
        let (mesh, p) = (self.mesh.as_ref()?, p - self.offset);
        let within = |(min, max): (Vec2, Vec2)| p.cmpge(min).all() && p.cmple(max).all();
        if !within(mesh.around) || !mesh.close_box().is_some_and(within) {
            return None;
        }
        let at = |i: u32| Vec3::from(mesh.vertices[i as usize].pos).truncate();
        Some(mesh.lit().flatten().any(|t| {
            let [a, b, c] = t.map(at);
            let side = |u: Vec2, v: Vec2| (v - u).perp_dot(p - u);
            let sides = [side(a, b), side(b, c), side(c, a)];
            sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0)
        }))
    }

    /// How far a world point is from the box around the figure, endless if it isn't drawn.
    pub fn distance(&self, p: Vec2) -> f32 {
        let q = p - self.offset;
        let close = self.mesh.as_ref().and_then(|mesh| mesh.close_box());
        close.map_or(f32::INFINITY, |(min, max)| q.distance(q.max(min).min(max)))
    }
}

/// Model angle for a screen-space direction; 0 faces the viewer. The ground is drawn at half
/// height (the 30° tilt), so a screen direction's ground angle doubles its rise.
pub fn facing(delta: Vec2) -> f32 {
    -(2.0 * delta.y).atan2(delta.x).to_degrees() - 270.0
}

/// The way on the screen of one facing so: `facing` the other way.
pub fn way(facing: f32) -> Vec2 {
    let (y, x) = (-facing - 270.0).to_radians().sin_cos();
    Vec2::new(x, y / 2.0)
}

/// The client's 8-way direction for a facing, for what still asks for one: 0 faces the viewer
/// and each step is 45° the way `facing` turns.
pub fn dir(facing: f32) -> u8 {
    ((facing / 45.0).round() as i32).rem_euclid(8) as u8
}

/// Turns `from` toward `to` by at most `deg`, the short way round.
pub fn turn(from: f32, to: f32, deg: f32) -> f32 {
    let d = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    from + d.clamp(-deg, deg)
}

/// `turn` that slows down as it gets there.
pub fn ease(from: f32, to: f32, deg_ms: f32, dt: f32) -> f32 {
    let off = (to - from + 180.0).rem_euclid(360.0) - 180.0;
    turn(from, to, (off.abs() * 0.008 + 0.01).min(deg_ms) * dt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rules::gear::{Gear, Inventory, is_steed, steed_mount_id};

    /// The client's art and tables, where they are built.
    fn art() -> Option<(Arc<Vfs>, RoleDb)> {
        let path = tq::pack_dir();
        path.exists().then(|| {
            let vfs = Arc::new(Vfs::pack(&path).unwrap());
            let db = RoleDb::load(&vfs).unwrap();
            (vfs, db)
        })
    }

    /// A hero of `body` in the starter armour.
    fn plain(body: u32, stance: u32, right: Option<u32>, left: Option<u32>) -> Look {
        Look {
            body,
            armor: 130250,
            head: 0,
            stance,
            right,
            left,
            mount: None,
        }
    }

    const TROJAN: Look = Look {
        body: 3,
        armor: 130300,
        head: 118260,
        stance: 410,
        right: Some(410439),
        left: Some(410439),
        mount: None,
    };

    fn built(model: &mut Model, pose: &Pose, look: &Graphics) -> RoleMesh {
        let mut mesh = RoleMesh::default();
        model.build(pose, look, &mut mesh);
        mesh
    }

    #[test]
    fn shared_hulls_pick_independently() {
        let mut hull = Hull::from(vec![[Vec2::ZERO, Vec2::X, Vec2::Y]]);
        let offset = Vec2::new(32.0, 16.0);
        let other = hull.at(offset);
        hull.clear();
        assert_eq!(hull.reach(Vec2::ZERO), None);
        assert_eq!(other.reach(Vec2::ZERO), None);
        assert_eq!(other.reach(offset + Vec2::splat(0.75)), Some(false));
        assert_eq!(other.reach(offset + Vec2::splat(0.25)), Some(true));
        assert_eq!(other.reach(offset - Vec2::splat(0.25)), None);
    }

    #[test]
    fn melee_clips_stay_in_the_equipped_stance() {
        let Some((vfs, db)) = art() else { return };
        for (id, actions) in [
            (614303, &[950, 951][..]),
            (616303, &[954]),
            (601303, &[904]),
        ] {
            let stance = Gear::dual_stance(id, id).unwrap();
            let mut model = Model::load(&vfs, &db, &plain(3, stance, Some(id), Some(id))).unwrap();
            for &action in actions {
                assert!(
                    model.frames(&vfs, &db, action) > 1,
                    "{id} lacks action {action}"
                );
            }
        }
        for id in [530309, 560309, 561309, 580309] {
            let mut model = Model::load(&vfs, &db, &plain(3, id / 1000, Some(id), None)).unwrap();
            let clip = model.clip(&vfs, &db, 401).unwrap();
            assert!(!clip.held[1].is_empty(), "{id}");
        }
        // Trojan helmet 118260 contains v_armet/v_l_weapon/v_r_weapon dummy boxes that must not render.
        let mut trojan = Model::load(&vfs, &db, &TROJAN).unwrap();
        assert!(trojan.head.iter().any(|sm| sm.dummy));
        trojan.clip(&vfs, &db, 100);
        let mesh = built(&mut trojan, &Pose::default(), &Graphics::default());
        // Body (1) + head v_body (1) + 2 weapons (2) = 4 meshes × 2 (shadow + lit) = 8 batches.
        assert_eq!(mesh.batches.len(), 8);
    }

    #[test]
    fn every_npc_and_monster_has_a_model_that_stands() {
        let Some((vfs, db)) = art() else { return };
        let data = data::get();
        let npcs = data.npcs.iter().map(|n| (true, n.look));
        let monsters = data.monsters.values().map(|m| (m.npc, m.look));
        let looks: std::collections::BTreeSet<_> = npcs.chain(monsters).collect();
        for (npc, look) in looks {
            let mut model = if npc {
                Model::npc(&vfs, &db, look)
            } else {
                Model::load(&vfs, &db, &Look::monster(look))
            }
            .unwrap_or_else(|e| panic!("look {look}: {e}"));
            assert!(
                model.clip(&vfs, &db, 100).is_some(),
                "look {look} has no stand"
            );
        }
    }

    #[test]
    fn mounted_model_loads_and_builds() {
        let Some((vfs, db)) = art() else { return };
        let rider = |mount| Look {
            left: None,
            mount: Some(mount),
            ..TROJAN
        };
        let mut model = Model::load(&vfs, &db, &rider(steed_mount_id(300172))).unwrap();
        assert!(!model.mount.is_empty(), "steed mount meshes should load");
        for action in [100, 110, 120, 130, 250, 401, 701, 702] {
            let clip = model
                .clip(&vfs, &db, action)
                .unwrap_or_else(|| panic!("missing mounted clip {action}"));
            assert!(
                !clip.mount.is_empty(),
                "missing mount motion for action {action}"
            );
        }
        for item in data::get().all_items().filter(|i| is_steed(i.id)) {
            let mount = steed_mount_id(item.id);
            assert!(
                db.mount.contains_key(&mount) || db.mount.contains_key(&(mount / 100 * 100)),
                "{}",
                item.name
            );
            assert!(db.mount_motion_path(mount, CHARGE).is_some());
        }
        for lineage in 0..=data::MAX_LINEAGE {
            let mut rider = Model::load(&vfs, &db, &rider(801_0800 + lineage)).unwrap();
            assert!(!rider.mount.is_empty());
            rider.clip(&vfs, &db, CHARGE);
            let charge = rider.clips.get(&CHARGE).unwrap().as_deref().unwrap();
            let end_frame = charge.frames as f32;
            let [left, right] = &charge.held;
            for track in [&charge.tracks, &charge.mount, left, right]
                .into_iter()
                .flatten()
            {
                assert!(
                    meets(track, end_frame, track),
                    "charge +{lineage} doesn't end as it starts"
                );
            }
        }
        let mesh = built(&mut model, &Pose::default(), &Graphics::default());
        // Horse (1) + saddle (1) + body (1) + head (1) + right weapon (1) = 5 meshes × 2 (shadow + lit) = 10 batches.
        assert_eq!(mesh.batches.len(), 10);
    }

    /// Whether `a` is at `frame` as `b` starts.
    fn meets(a: &Motion, frame: f32, b: &Motion) -> bool {
        let (mut end, mut start) = (vec![], vec![]);
        a.pose(frame, &mut end);
        b.pose(0.0, &mut start);
        (end.iter().zip(&start)).all(|(a, b)| a.abs_diff_eq(*b, 0.002))
    }

    #[test]
    fn item_meshes_fill_their_box() {
        let Some((vfs, db)) = art() else { return };
        for (id, what) in [
            (610003, "prayer beads"),
            (111069, "a helmet"),
            (1050000, "arrows"),
        ] {
            let mesh = ItemMesh::load(&vfs, &db, id);
            assert!(mesh.is_none(), "{what} should show the icon");
        }
        for id in [410003, 500003, 900003] {
            let mesh = ItemMesh::load(&vfs, &db, id).unwrap_or_else(|| panic!("no model for {id}"));
            let mut out = RoleMesh::default();
            let size = Vec2::new(40.0, 120.0);
            mesh.build(Vec2::ZERO, size, &Graphics::default(), &mut out);
            assert!(out.batches.iter().any(|b| b.count > 0), "{id} drew nothing");
        }
    }

    #[test]
    fn shields_and_polearms_stand_the_right_way_up() {
        let Some((vfs, db)) = art() else { return };
        // Which way each reaches farther from its grip, seen on screen: these below it.
        let shields = [900040, 900050, 900103, 900113, 900213, 900263];
        let polearms = [510000, 530003, 540000, 560000, 580000];
        let below = shields.into_iter().chain(polearms).map(|id| (id, true));
        // The ThornShield's horns and a scythe's blade are above it.
        for (id, below) in below.chain([(900080, false), (511000, false)]) {
            let mesh = ItemMesh::load(&vfs, &db, id).unwrap();
            // z grows down the screen.
            let z = || mesh.places.iter().flatten().map(|p| p.z);
            let (top, bottom) = (z().fold(0.0, f32::min), z().fold(0.0, f32::max));
            assert_eq!(bottom > -top, below, "{id}: {top:.1} to {bottom:.1}");
        }
    }

    #[test]
    fn alternating_strides_meet_at_the_boundary() {
        let Some((vfs, db)) = art() else { return };
        for body in 1..=4 {
            let mut model = Model::load(&vfs, &db, &plain(body, 0, None, None)).unwrap();
            for action in [110, 111, 120, 121] {
                model.clip(&vfs, &db, action).unwrap();
                let [a, b] = [action, action ^ 1].map(|a| model.have(a).unwrap());
                for (i, (l, r)) in a.tracks.iter().zip(&b.tracks).enumerate() {
                    assert!(
                        meets(l, a.frames as f32, r),
                        "body {body}, action {action}, track {i}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_change_of_clip_fades_but_a_stride_flows_on() {
        // Setting off, stopping and changing gait fade from where the old clip was.
        assert_eq!(fade_from((100, 7.0), (110, 0.0), false), Some((100, 7.0)));
        assert_eq!(fade_from((120, 3.5), (100, 0.0), false), Some((120, 3.5)));
        assert_eq!(fade_from((110, 4.0), (120, 0.0), false), Some((110, 4.0)));
        // The next stride on the other foot, or the same clip going on or looping, doesn't.
        assert_eq!(fade_from((110, 11.0), (111, 0.0), false), None);
        assert_eq!(fade_from((121, 9.0), (120, 0.2), false), None);
        assert_eq!(fade_from((100, 3.0), (100, 3.5), false), None);
        assert_eq!(fade_from((100, 30.0), (100, 0.5), false), None);
        // A blow struck again from its start does.
        assert_eq!(fade_from((401, 20.0), (401, 0.0), true), Some((401, 20.0)));
        assert_eq!(fade_from((401, 2.0), (401, 2.5), true), None);
    }

    #[test]
    fn a_scythe_keeps_its_size_as_a_jump_begins() {
        let Some((vfs, db)) = art() else { return };
        let mut model = Model::load(&vfs, &db, &plain(3, SCYTHE, Some(511339), None)).unwrap();
        let mut across = |action, fade: Option<(u32, f32, f32)>| {
            model.clip(&vfs, &db, action);
            if let Some((from, ..)) = fade {
                model.clip(&vfs, &db, from);
            }
            let pose = Pose {
                action,
                fade,
                ..Pose::default()
            };
            let mesh = built(&mut model, &pose, &Graphics::default());
            let at = || mesh.vertices.iter().map(|v| Vec2::new(v.pos[0], v.pos[1]));
            at().fold(Vec2::MIN, Vec2::max) - at().fold(Vec2::MAX, Vec2::min)
        };
        for from in [STAND, 120, 300] {
            let most = across(from, None).max(across(JUMP, None)) * 1.3;
            for w in 1..20 {
                let size = across(JUMP, Some((from, 3.0, w as f32 / 20.0)));
                assert!(size.cmple(most).all(), "{size} from {from}, at most {most}");
            }
        }
    }

    #[test]
    fn a_fade_turns_a_limb_about_its_joint() {
        let joint = Vec3::new(0.0, 0.0, 40.0);
        let hang = |bone, from, at| Joint { bone, from, at };
        let joints = [hang(0, None, Vec3::ZERO), hang(1, Some(0), joint)];
        // A body upside down with its arm bent, as in a somersault, comes to stand.
        let body = Mat4::from_translation(Vec3::new(3.0, 0.0, 90.0)) * Mat4::from_rotation_x(3.0);
        let from = [body, body * rot_around(joint, Vec3::Y, 2.0)];
        for w in [0.1, 0.5, 0.9] {
            let mut bones = [Mat4::IDENTITY; 2];
            blend_bones(&joints, &mut bones, &from, w);
            let [a, b] = bones.map(|m| m.transform_point3(joint));
            assert!(a.distance(b) < 0.01, "{a} and {b} come apart at {w}");
            // What the arm holds stays in its hand.
            let grip = Mat4::from_translation(Vec3::new(20.0, 0.0, 40.0));
            let between = Between {
                joints: &joints,
                to: vec![Mat4::IDENTITY; 2],
                from: from.to_vec(),
                now: bones.to_vec(),
                w,
            };
            let held = between.grip(grip, from[1] * grip);
            assert!(held.abs_diff_eq(bones[1] * grip, 0.01));
        }
    }

    /// However far apart two motions are, no edge of a body fading between them, or casting on the
    /// run, grows much longer than it is in either.
    #[test]
    fn bodies_stay_whole_between_motions() {
        let Some((vfs, db)) = art() else { return };
        let unlit = Graphics {
            smoothing: 0,
            light: 0.0,
            rim: 0.0,
            ..Graphics::default()
        };
        let steed = Some(steed_mount_id(300172));
        for (name, stance, right, left, mount) in [
            ("pirate", 674, 611309, Some(612309), None),
            ("ninja", 672, 601309, Some(601309), None),
            ("scythe", 511, 511309, None, None),
            ("monk", 673, 610309, Some(610309), None),
            ("archer", 500, 500309, None, None),
            ("wand", 561, 561309, None, None),
            ("rider", 410, 410309, None, steed),
        ] {
            for body in 1..=4 {
                let look = Look {
                    mount,
                    ..plain(body, stance, Some(right), left)
                };
                let mut model = Model::load(&vfs, &db, &look).unwrap();
                model.ensure_air_jump_clip(&vfs, &db);
                for (from, to) in [(130, 100), (130, 120), (100, 130), (120, 100), (401, 120)] {
                    let frames = model.frames(&vfs, &db, from) as f32;
                    model.frames(&vfs, &db, to);
                    let mut edges = |frame: f32, weight: f32, way: &str| {
                        let action = from;
                        let from = Some((from, frame, weight));
                        let pose = Pose {
                            action: to,
                            scale: 1.0,
                            upper: (way == "cast").then_some(UpperPose {
                                turn: 0.0,
                                action,
                                frame,
                                weight,
                            }),
                            mount_blend: from.filter(|_| way == "fade" && mount.is_some()),
                            mount_offset: (way == "vault").then_some(MountOffset {
                                rider_blend: from,
                                ..MountOffset::default()
                            }),
                            fade: from.filter(|_| way == "fade"),
                            ..Pose::default()
                        };
                        let mesh = built(&mut model, &pose, &unlit);
                        let at = |i: u32| Vec3::from(mesh.vertices[i as usize].pos);
                        mesh.lit()
                            .flatten()
                            .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
                            .map(|(a, b)| at(a).distance(at(b)))
                            .collect::<Vec<_>>()
                    };
                    for way in ["fade", if mount.is_some() { "vault" } else { "cast" }] {
                        for frame in [0.0, 0.55, 1.0].map(|part| part * (frames - 1.0)) {
                            let (old, new) = (edges(frame, 1.0, way), edges(frame, 0.0, way));
                            let most = (old.iter().zip(&new).zip(edges(frame, 0.5, way)))
                                .map(|((a, b), edge)| edge - a.max(*b))
                                .fold(0.0, f32::max);
                            assert!(
                                most < 20.0,
                                "{name} {body}: {way} {from} to {to} stretches by {most}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn every_headgear_shows_a_model_or_the_hair() {
        let Some((vfs, db)) = art() else { return };
        let mut bare = std::collections::BTreeSet::new();
        let items = data::get().items.values().copied();
        for id in items.filter(|&id| Gear::of(id) == Some(Gear::Head)) {
            let mut inv = Inventory::default();
            inv.worn[Gear::Head as usize] = Some([id, 1, 0].into());
            for body in 1..=4u32 {
                let model = Model::load(&vfs, &db, &rules::hero::look(&inv, body, 0)).unwrap();
                if !model.head.iter().any(|m| !m.dummy) {
                    bare.insert((id / 10 * 10, body));
                }
            }
        }
        assert!(bare.is_empty(), "{bare:?}");
    }
}
