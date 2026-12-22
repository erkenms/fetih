use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result};
use glam::{Mat4, Quat, Vec2, Vec3};
use tq::Vfs;
use tq::c3::{C3, Mesh, Motion};
use tq::dbc::{self, Part};

use crate::gfx::{Batch, Graphics, Vertex};

pub const ROLE_SCALE: f32 = 0.75;
const TILT_DEG: f32 = -30.0;
const SHADOW_LIGHT: Vec3 = Vec3::new(-300.0, -300.0, -1000.0);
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

#[derive(Clone, Copy)]
struct NpcSpec {
    simple_id: u32,
    standby: u64,
    rest: u64,
    blaze: u64,
    fix_dir: bool,
}

/// An NPC drawn as a hero is (`NpcX.ini`): the class masters.
struct NpcFigure {
    look: Look,
    scale: f32,
    effect: Option<String>,
    fix_dir: bool,
}

pub struct RoleDb {
    objects: dbc::PathTable,
    textures: dbc::PathTable,
    motions: dbc::PathTable,
    mount_motions: dbc::PathTable,
    weapon_motions: dbc::PathTable,
    armor: HashMap<u32, Vec<Part>>,
    armet: HashMap<u32, Vec<Part>>,
    weapon: HashMap<u32, Vec<Part>>,
    mount: HashMap<u32, Vec<Part>>,
    /// `BodyMotionTrans.ini *Look`: a body without motions of its own borrows another's.
    motion_looks: HashMap<u32, u32>,
    /// `BodyMotionTrans.ini *WeaponMotion`: stance * 10000 + action, and what stands in for it.
    motion_stances: HashMap<u32, u32>,
    /// `npc.ini` `[NpcType<look>]`: `SimpleObjID` + standby/rest/blaze motions.
    npcs: HashMap<u32, NpcSpec>,
    figures: HashMap<u32, NpcFigure>,
    /// `3DSimpleObj.ini` `[ObjIDType<id>]`: list of `(Part, Texture)` keys.
    simple_objs: HashMap<u32, Vec<(u64, u64)>>,
}

impl RoleDb {
    /// The NPC looks `npc.ini` and `NpcX.ini` have, in order.
    pub fn npc_looks(&self) -> Vec<u32> {
        let mut looks: Vec<u32> = self
            .npcs
            .keys()
            .chain(self.figures.keys())
            .copied()
            .collect();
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

    pub fn load(vfs: &Vfs) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        let trans = vfs.read("ini/BodyMotionTrans.ini").unwrap_or_default();
        Ok(Self {
            objects: dbc::PathTable::parse(read("ini/3DObj.dbc")?, false)?,
            textures: dbc::PathTable::parse(read("ini/3DTexture.dbc")?, false)?,
            motions: dbc::PathTable::parse(read("ini/3dmotion.dbc")?, true)?,
            mount_motions: vfs
                .read("ini/mountmotion.dbc")
                .map(|data| dbc::PathTable::parse(data, true))
                .transpose()?
                .unwrap_or_default(),
            weapon_motions: vfs
                .read("ini/weaponmotion.dbc")
                .map(|data| dbc::PathTable::parse(data, true))
                .transpose()?
                .unwrap_or_default(),
            armor: dbc::parts(&read("ini/armor.dbc")?)?,
            armet: dbc::parts(&read("ini/armet.dbc")?)?,
            weapon: dbc::parts(&read("ini/weapon.dbc")?)?,
            mount: vfs
                .read("ini/mount.dbc")
                .map(|data| dbc::parts(&data))
                .transpose()?
                .unwrap_or_default(),
            motion_looks: motion_trans(&trans, "*Look"),
            motion_stances: motion_trans(&trans, "*WeaponMotion"),
            npcs: vfs
                .read("ini/npc.ini")
                .map(|d| parse_npcs(&d))
                .unwrap_or_default(),
            figures: vfs
                .read("ini/NpcX.ini")
                .map(|d| parse_figures(&d))
                .unwrap_or_default(),
            simple_objs: {
                let mut objs = vfs
                    .read("ini/3DSimpleObj.ini")
                    .map(|d| parse_simple_objs(&d))
                    .unwrap_or_default();
                // The subclass masters' bodies are only in the binary table.
                let newer = vfs.read("ini/3DSimpleObj.dbc");
                for (id, parts) in newer
                    .and_then(|d| dbc::simple_parts(&d).ok())
                    .unwrap_or_default()
                {
                    objs.entry(id).or_insert_with(|| {
                        parts
                            .iter()
                            .map(|p| (p.mesh as u64, p.texture as u64))
                            .collect()
                    });
                }
                objs
            },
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
        get(look).or_else(|| get(*self.motion_looks.get(&look)?))
    }

    /// `C3DRole::GetMountMotion`: `(mount_id / 10000 % 1000) * 10_000_000 + action`.
    fn mount_motion_path(&self, mount_id: u32, action: u32) -> Option<&str> {
        let base = ((mount_id / 10_000) % 1000) as u64;
        let head = if action == 713 {
            (mount_id % 100) as u64 * 1000 + base
        } else {
            base
        };
        self.mount_motions
            .get(&(head * 10_000_000 + action as u64))
            .or_else(|| self.mount_motions.get(&(base * 10_000_000 + action as u64)))
    }

    // GetWeaponMotion uses the item and body, with 999 for a shared body and 9999 for a shared action.
    // It falls back to the item's quality-free id, never to another item: a bow with no motion
    // of its own (500330 and up) stays still, as 500000's would pull it off the hand.
    // A rider's weapon looks among the mounted motions first.
    fn weapon_motion(
        &self,
        vfs: &Vfs,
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
                for key in [
                    base + body + action as u64,
                    base + 999 * 10_000 + action as u64,
                    base + body + partner as u64,
                    base + 999 * 10_000 + partner as u64,
                    base + body + 9999,
                    base + 999 * 10_000 + 9999,
                ] {
                    if let Some(c3) = self
                        .weapon_motions
                        .get(&key)
                        .and_then(|path| vfs.read(path))
                        .and_then(|data| C3::parse(&data).ok())
                        && !c3.motions.is_empty()
                    {
                        return c3.motions;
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
    lower: String,
    dummy: bool,
    texture: Option<String>,
    own_motion: Option<Motion>,
    shape: Shape,
    joints: Vec<Joint>,
}

fn load_submeshes(
    vfs: &Vfs,
    db: &RoleDb,
    parts: impl IntoIterator<Item = (u64, u64)>,
) -> Result<Vec<SubMesh>> {
    let mut out = Vec::new();
    for (mesh_id, tex_id) in parts {
        let Some(path) = db.objects.get(&mesh_id) else {
            continue;
        };
        let Some(bytes) = vfs.read(path) else {
            continue;
        };
        let mut c3 = C3::parse(&bytes).with_context(|| format!("parse {path}"))?;
        let texture = db.textures.get(&tex_id).map(str::to_owned);
        let mut motions: Vec<Option<Motion>> = c3.motions.drain(..).map(Some).collect();
        for (i, mesh) in c3.meshes.into_iter().enumerate() {
            let own_motion = motions.get_mut(i).and_then(Option::take);
            let lower = mesh.name.to_ascii_lowercase();
            let dummy = is_dummy(&lower);
            out.push(SubMesh {
                shape: Shape::new(&mesh),
                joints: joints(&mesh),
                mesh,
                lower,
                dummy,
                texture: texture.clone(),
                own_motion,
            });
        }
    }
    Ok(out)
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
const LIGHT: Vec3 = Vec3::new(-0.45, -0.55, -0.70);

pub struct Clip {
    pub frames: u32,
    tracks: Vec<Motion>,
    mount: Vec<Motion>,
    right: Vec<Motion>,
    left: Vec<Motion>,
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

#[derive(Default)]
struct SmoothScratch {
    faces: Vec<Vec3>,
    normals: Vec<Vec3>,
    round: Vec<f32>,
}

pub struct Model {
    look: u32,
    stance: u32,
    armor: u32,
    pub right_id: Option<u32>,
    left_id: Option<u32>,
    mount_id: Option<u32>,
    body: Vec<SubMesh>,
    head: Vec<SubMesh>,
    right: Vec<SubMesh>,
    left: Vec<SubMesh>,
    /// Each mount part (horse + saddle) shares the mount's 0..N skeleton tracks, so keep the
    /// submesh's index within its part.
    mount: Vec<(usize, SubMesh)>,
    clips: HashMap<u32, Option<Clip>>,
    /// Unarmed stand (stance 0, action 100) cached for dangling so crossed-arm stances open up.
    hold_tracks: Option<Option<Vec<Motion>>>,
    /// Unmounted jump clip (action 130) used while a rider finishes a mid-air jump onto a horse.
    air_jump_clip: Option<Option<Clip>>,
    dummies: HashMap<String, Mat4>,
    scratch: Vec<Mat4>,
    smooth_scratch: SmoothScratch,
    view_pos: Vec<Vec3>,
    heights: Vec<f32>,
    /// Degrees a guard's head is turned off its body.
    pub gaze: f32,
    /// Active mid-air dangling state (select screen drag), if any.
    pub dangle: Option<Dangle>,
    /// Drawn lift of the rider during the last `build` call (for aligning weapon effects).
    last_rider_lift: f32,
}

fn load_mount_parts(vfs: &Vfs, db: &RoleDb, mount_id: u32) -> Vec<(usize, SubMesh)> {
    let mut mount = Vec::new();
    if let Some(list) = db
        .mount
        .get(&mount_id)
        .or_else(|| db.mount.get(&(mount_id / 100 * 100)))
    {
        for p in list {
            if let Ok(submeshes) = load_submeshes(vfs, db, [(p.mesh as u64, p.texture as u64)]) {
                for (local_i, sm) in submeshes.into_iter().enumerate() {
                    mount.push((local_i, sm));
                }
            }
        }
    }
    mount
}

impl Model {
    /// Loads a standalone steed (horse + saddle) without a rider.
    pub fn steed(vfs: &Vfs, db: &RoleDb, mount_id: u32) -> Result<Self> {
        let mount = load_mount_parts(vfs, db, mount_id);
        if mount.is_empty() {
            anyhow::bail!("no mount parts for {mount_id}");
        }
        Ok(Self {
            look: 0,
            stance: 0,
            armor: 0,
            right_id: None,
            left_id: None,
            mount_id: Some(mount_id),
            body: Vec::new(),
            head: Vec::new(),
            right: Vec::new(),
            left: Vec::new(),
            mount,
            clips: HashMap::new(),
            hold_tracks: None,
            air_jump_clip: None,
            dummies: HashMap::new(),
            scratch: Vec::new(),
            smooth_scratch: SmoothScratch::default(),
            view_pos: Vec::new(),
            heights: Vec::new(),
            gaze: 0.0,
            dangle: None,
            last_rider_lift: 0.0,
        })
    }

    pub fn load(vfs: &Vfs, db: &RoleDb, look: &Look) -> Result<Self> {
        let parts = |table: &HashMap<u32, Vec<Part>>, key: u32| -> Result<Vec<SubMesh>> {
            let list = table
                .get(&key)
                .with_context(|| format!("no parts for {key}"))?;
            load_submeshes(
                vfs,
                db,
                list.iter().map(|p| (p.mesh as u64, p.texture as u64)),
            )
        };
        let body = parts(&db.armor, look.body * 1_000_000 + look.armor)
            .or_else(|_| parts(&db.armor, look.body * 1_000_000))?;
        let head = parts(&db.armet, look.body * 1_000_000 + look.head).unwrap_or_default();
        let held = |id: Option<u32>| {
            id.and_then(|w| {
                parts(&db.weapon, w)
                    .or_else(|_| parts(&db.weapon, w / 10 * 10))
                    .ok()
            })
            .unwrap_or_default()
        };
        let mount = look
            .mount
            .map(|m_id| load_mount_parts(vfs, db, m_id))
            .unwrap_or_default();
        Ok(Self {
            look: look.body,
            stance: look.stance,
            armor: look.armor,
            right_id: look.right,
            left_id: look.left,
            mount_id: (!mount.is_empty()).then_some(look.mount).flatten(),
            body,
            head,
            right: held(look.right),
            left: held(look.left),
            mount,
            clips: HashMap::new(),
            hold_tracks: None,
            air_jump_clip: None,
            dummies: HashMap::new(),
            scratch: Vec::new(),
            smooth_scratch: SmoothScratch::default(),
            view_pos: Vec::new(),
            heights: Vec::new(),
            gaze: 0.0,
            dangle: None,
            last_rider_lift: 0.0,
        })
    }

    /// Loads a `C3DTaskNpc` model from `npc.ini` + `3DSimpleObj.ini` for `NpcType<look>`, or a
    /// hero's from `NpcX.ini`.
    pub fn npc(vfs: &Vfs, db: &RoleDb, look: u32) -> Result<Self> {
        if let Some(figure) = db.figures.get(&look) {
            return Self::load(vfs, db, &figure.look);
        }
        let &spec = db
            .npcs
            .get(&look)
            .with_context(|| format!("no NpcType{look}"))?;
        let motions = [
            (NPC_STANDBY, spec.standby),
            (NPC_REST, spec.rest),
            (NPC_BLAZE, spec.blaze),
        ];
        Self::simple(vfs, db, look, spec.simple_id, &motions)
    }

    pub fn decoy(vfs: &Vfs, db: &RoleDb, look: u32) -> Result<Self> {
        Self::simple(vfs, db, look, look, &[])
    }

    pub fn has_clip(&self, action: u32) -> bool {
        self.clips.get(&action).is_some_and(Option::is_some)
    }

    fn simple(
        vfs: &Vfs,
        db: &RoleDb,
        look: u32,
        simple_id: u32,
        motions: &[(u32, u64)],
    ) -> Result<Self> {
        let parts = db
            .simple_objs
            .get(&simple_id)
            .with_context(|| format!("no ObjIDType{simple_id}"))?;
        let body = load_submeshes(vfs, db, parts.iter().copied())?;
        let mut clips = HashMap::new();
        for &(action, key) in motions {
            if key == 0 {
                continue;
            }
            if let Some(path) = db.motions.get(&key)
                && let Some(bytes) = vfs.read(path)
                && let Ok(c3) = C3::parse(&bytes)
                && let Some(frames) = c3.motions.iter().map(|m| m.frames).max()
            {
                clips.insert(
                    action,
                    Some(Clip {
                        frames: frames.max(1),
                        tracks: c3.motions,
                        mount: Vec::new(),
                        right: Vec::new(),
                        left: Vec::new(),
                    }),
                );
            }
        }
        Ok(Self {
            look,
            stance: 0,
            armor: 0,
            right_id: None,
            left_id: None,
            mount_id: None,
            body,
            head: Vec::new(),
            right: Vec::new(),
            left: Vec::new(),
            mount: Vec::new(),
            clips,
            hold_tracks: None,
            air_jump_clip: None,
            dummies: HashMap::new(),
            scratch: Vec::new(),
            smooth_scratch: SmoothScratch::default(),
            view_pos: Vec::new(),
            heights: Vec::new(),
            gaze: 0.0,
            dangle: None,
            last_rider_lift: 0.0,
        })
    }

    pub fn look(&self) -> u32 {
        self.look
    }

    pub fn stance(&self) -> u32 {
        self.stance
    }

    pub fn armor(&self) -> u32 {
        self.armor
    }

    /// `CRole::SetActionData` puts the scythe away in gestures: its chain has no motion for them.
    fn stows_weapon(&self, action: u32) -> bool {
        self.stance == SCYTHE
            && matches!(
                action,
                1..=21 | 150 | 160 | 170 | 190 | 200 | 210 | 230 | 231 | 270 | 271
            )
    }

    pub fn glow_parts(&self, action: u32) -> [(&'static str, Option<u32>); 3] {
        [
            ("body", (self.armor != 0).then_some(self.armor)),
            (
                "r_weapon",
                self.right_id.filter(|_| !self.stows_weapon(action)),
            ),
            ("l_weapon", self.left_id),
        ]
    }

    pub fn part_matrix(&self, part: &str, dummy: Option<&str>) -> Mat4 {
        if let Some(d) = dummy
            && let Some(&m) = self
                .dummies
                .get(&format!("{part}:{d}"))
                .or_else(|| self.dummies.get(d))
        {
            return m;
        }
        match part {
            "r_weapon" if self.stance == 500 => self
                .dummies
                .get("v_l_weapon")
                .copied()
                .unwrap_or(Mat4::IDENTITY),
            "r_weapon" => self
                .dummies
                .get("v_r_weapon")
                .copied()
                .unwrap_or(Mat4::IDENTITY),
            "l_weapon" => self
                .dummies
                .get("v_l_weapon")
                .copied()
                .unwrap_or(Mat4::IDENTITY),
            "armet" => self
                .dummies
                .get("v_armet")
                .copied()
                .unwrap_or(Mat4::IDENTITY),
            _ => Mat4::IDENTITY,
        }
    }

    pub fn clip(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> Option<&Clip> {
        if matches!(action, 110..=111 | 120..=121) && !self.clips.contains_key(&action) {
            let other = action ^ 1;
            self.load_clip(vfs, db, action);
            self.load_clip(vfs, db, other);
            if let [Some(Some(a)), Some(Some(b))] = self.clips.get_disjoint_mut([&action, &other]) {
                for (left, right) in [
                    (&mut a.tracks, &mut b.tracks),
                    (&mut a.mount, &mut b.mount),
                    (&mut a.left, &mut b.left),
                    (&mut a.right, &mut b.right),
                ] {
                    for (l, r) in left.iter_mut().zip(right) {
                        l.lead_into(r);
                        r.lead_into(l);
                    }
                }
            }
        }
        self.load_clip(vfs, db, action)
    }

    fn stand_in(&self, db: &RoleDb, action: u32) -> Option<(u32, u32)> {
        let stance = self.stance;
        // `C3DRoleDataX::GetBodyMotionTransIndex`: what stands in for a motion a weapon lacks.
        // Bodies without weapons do without, so that a monster falls back to a motion it has.
        match (stance, action) {
            (0, _) => None,
            // 5939 keeps Twilight Dance and Shadow Clone only in 679.
            (678, 951) | (672, 953) => Some((679, action)),
            // The table has throwing knives stand still for Rapid Fire and its like.
            (676 | 677, 620) => Some((676, 401)),
            (676 | 677, 630) => Some((676, 300)),
            _ => db
                .motion_stances
                .get(&(stance * 10_000 + action))
                .map(|key| (key / 10_000, key % 10_000)),
        }
    }

    fn load_clip(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> Option<&Clip> {
        let (look, stance) = (self.look, self.stance);
        let stand_in = self.stand_in(db, action);
        self.clips
            .entry(action)
            .or_insert_with(|| {
                if self.body.is_empty()
                    && let Some(m_id) = self.mount_id
                {
                    let partner = match action {
                        110 | 120 => action + 1,
                        111 | 121 => action - 1,
                        _ => action,
                    };
                    let mut mount = [action, partner, 250, 100, 713].into_iter().find_map(|a| {
                        let path = db.mount_motion_path(m_id, a)?;
                        C3::parse(&vfs.read(path)?)
                            .ok()
                            .filter(|c| !c.motions.is_empty())
                            .map(|c| c.motions)
                    })?;
                    let frames = mount.iter().map(|m| m.frames).max()?.max(1);
                    if action == 713 {
                        for track in &mut mount {
                            track.close_loop();
                        }
                    }
                    return Some(Clip {
                        frames,
                        tracks: Vec::new(),
                        mount,
                        right: Vec::new(),
                        left: Vec::new(),
                    });
                }
                let partner = match (stance, action) {
                    (SCYTHE, _) if let Some((SCYTHE, act)) = stand_in => act,
                    (676 | 677, 404 | 620) => 401,
                    (676 | 677, 630) => 300,
                    (_, 110 | 120) => action + 1,
                    (_, 111 | 121) => action - 1,
                    (_, 404..=409) => 401 + (action - 401) % 3,
                    _ => action,
                };
                let find_body = |mount: Option<u32>| {
                    [(stance, action)]
                        .into_iter()
                        .chain(stand_in)
                        .chain([(0, action), (0, partner)])
                        .find_map(|(s, a)| {
                            let path = db.motion_path(look, s, a, mount)?;
                            C3::parse(&vfs.read(path)?).ok()
                        })
                };
                // Never fall back to unmounted clips when mounted: an unmounted standing pose on
                // top of v_mount makes the rider stand upright on the saddle.
                let c3 = find_body(self.mount_id)?;
                let mut mount = self
                    .mount_id
                    .and_then(|m_id| {
                        // Mounts lack a rush clip for Blade Tempest (928 maps to standing attack 401).
                        let order = if action == 928 {
                            [713, action, partner, 100]
                        } else {
                            [action, partner, 100, 100]
                        };
                        order.into_iter().find_map(|a| {
                            let path = db.mount_motion_path(m_id, a)?;
                            C3::parse(&vfs.read(path)?)
                                .ok()
                                .filter(|c| !c.motions.is_empty())
                                .map(|c| c.motions)
                        })
                    })
                    .unwrap_or_default();
                let frames = c3.motions.iter().map(|m| m.frames).max()?.max(1);
                // A strong steed's charge (713) has fewer frames than its rider's; the two end together.
                mount.iter_mut().for_each(|m| m.stretch(frames));
                let weapon =
                    |id| db.weapon_motion(vfs, look, id, action, partner, self.mount_id.is_some());
                let mut clip = Clip {
                    frames,
                    tracks: c3.motions,
                    mount,
                    right: weapon(self.right_id),
                    left: weapon(self.left_id),
                };
                if action == 713 && self.mount_id.is_some() {
                    for tracks in [
                        &mut clip.tracks,
                        &mut clip.mount,
                        &mut clip.left,
                        &mut clip.right,
                    ] {
                        for track in tracks {
                            track.stretch(frames);
                            track.close_loop();
                        }
                    }
                }
                Some(clip)
            })
            .as_ref()
    }

    pub fn frames(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> u32 {
        self.clip(vfs, db, action).map_or(1, |c| c.frames)
    }

    /// Loads the upright stand clip used while dangling: unarmed stance 0 keeps crossed-arm
    /// stances (Pirate, Assassin) and raised spears open; the scythe keeps its own chain stand.
    pub fn ensure_hold_clip(&mut self, vfs: &Vfs, db: &RoleDb) {
        self.clip(vfs, db, 100);
        if self.hold_tracks.is_some() {
            return;
        }
        let tracks = if self.stance == SCYTHE || self.stance == 0 || self.mount_id.is_some() {
            None
        } else {
            db.motion_path(self.look, 0, 100, None)
                .and_then(|p| vfs.read(p))
                .and_then(|d| C3::parse(&d).ok())
                .filter(|c| !c.motions.is_empty())
                .map(|c| c.motions)
        };
        self.hold_tracks = Some(tracks);
    }

    /// Loads the unmounted jump clip (130) so classes that somersault (ninja, monk, pirate)
    /// finish their flip cleanly when mounting in mid-air.
    pub fn ensure_air_jump_clip(&mut self, vfs: &Vfs, db: &RoleDb) {
        if self.mount_id.is_none() || self.air_jump_clip.is_some() {
            return;
        }
        let (look, stance) = (self.look, self.stance);
        let stand_in = self.stand_in(db, 130);
        let clip = [(stance, 130)]
            .into_iter()
            .chain(stand_in)
            .chain([(0, 130)])
            .find_map(|(s, a)| {
                let path = db.motion_path(look, s, a, None)?;
                C3::parse(&vfs.read(path)?).ok()
            })
            .and_then(|c3| {
                let frames = c3.motions.iter().map(|m| m.frames).max()?.max(1);
                let weapon = |id| db.weapon_motion(vfs, look, id, 130, 130, false);
                Some(Clip {
                    frames,
                    tracks: c3.motions,
                    mount: Vec::new(),
                    right: weapon(self.right_id),
                    left: weapon(self.left_id),
                })
            });
        self.air_jump_clip = Some(clip);
    }

    pub fn weapon_grip(&self, pose: &Pose, left: bool) -> Option<Vec2> {
        let hand = if left { "v_l_weapon" } else { "v_r_weapon" };
        let i = self.body.iter().position(|sm| sm.lower == hand)?;
        let clip = self.clips.get(&pose.action).and_then(Option::as_ref);
        let stand = self.clips.get(&100).and_then(Option::as_ref);
        let mut scratch = Vec::new();
        let mount_root = self.mount_root(clip, stand, pose.frame, &mut scratch);
        let grip =
            mount_root * dummy_matrix(&self.body[i], clip, stand, i, pose.frame, &mut scratch);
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
        scratch: &mut Vec<Mat4>,
    ) -> Mat4 {
        let Some((local_i, sm)) = self.mount.iter().find(|(_, sm)| sm.lower == "v_mount") else {
            return Mat4::IDENTITY;
        };
        let motion = clip
            .and_then(|c| c.mount.get(*local_i))
            .or_else(|| stand.and_then(|c| c.mount.get(*local_i)))
            .or(sm.own_motion.as_ref());
        sample(motion, frame, scratch);
        scratch.first().copied().unwrap_or(Mat4::IDENTITY) * sm.mesh.initial
    }

    /// Skins the model at `frame` of `action` into world-pixel vertices around `feet`.
    pub fn last_rider_lift(&self) -> f32 {
        self.last_rider_lift
    }

    pub fn build(
        &mut self,
        pose: &Pose,
        look: &Graphics,
        out: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
        batches: &mut Vec<Batch>,
    ) {
        let view = pose.view();
        let light =
            Mat4::from_rotation_z(-pose.facing_deg.to_radians()).transform_point3(SHADOW_LIGHT);
        let clip = self.clips.get(&pose.action).and_then(Option::as_ref);
        let mount_offset = pose.mount_offset.filter(|_| !self.mount.is_empty());
        let air_clip = mount_offset
            .filter(|m| m.unmounted_rider)
            .and_then(|_| self.air_jump_clip.as_ref().and_then(Option::as_ref));
        let rider_clip = air_clip.or(clip);
        let mut scratch = std::mem::take(&mut self.scratch);
        // Mount drops and held figures pose themselves; a cast overlay already blends.
        let fade_clip = pose
            .fade
            .filter(|&(_, _, w)| {
                w > 0.001 && mount_offset.is_none() && self.dangle.is_none() && pose.upper.is_none()
            })
            .and_then(|(act, f, w)| Some((self.clips.get(&act).and_then(Option::as_ref)?, f, w)))
            .or_else(|| {
                let (act, f, w) = mount_offset?.rider_blend.filter(|&(_, _, w)| w > 0.001)?;
                let air = self.air_jump_clip.as_ref().and_then(Option::as_ref);
                let own = self.clips.get(&act).and_then(Option::as_ref);
                Some((air.filter(|_| act == 130).or(own)?, f, w))
            });

        let stand = self.clips.get(&100).and_then(Option::as_ref);
        let hold_tracks = self
            .dangle
            .is_some()
            .then(|| self.hold_tracks.as_ref().and_then(Option::as_deref))
            .flatten();
        let body_clip = |i: usize| {
            hold_tracks
                .and_then(|t| t.get(i))
                .or_else(|| rider_clip.and_then(|c| c.tracks.get(i)))
                .or_else(|| stand.and_then(|c| c.tracks.get(i)))
        };
        let upper = pose
            .upper
            .filter(|u| self.mount.is_empty() && u.weight > 0.0 && hold_tracks.is_none())
            .and_then(|u| Some((u, self.clips.get(&u.action).and_then(Option::as_ref)?)));
        let mut upper_scratch = Vec::new();
        let (upper_rig, upper_shift, hip_turn) = if let Some((u, uclip)) = upper
            && let Some((bi, body_sm)) = self
                .body
                .iter()
                .enumerate()
                .find(|(_, sm)| !sm.dummy && sm.lower.starts_with("v_body"))
        {
            sample_skin(
                body_clip(bi).or(body_sm.own_motion.as_ref()),
                pose.frame,
                body_sm.mesh.initial,
                &mut scratch,
            );
            sample_skin(
                uclip.tracks.get(bi).or(body_sm.own_motion.as_ref()),
                u.frame,
                body_sm.mesh.initial,
                &mut upper_scratch,
            );
            let rig = Rig::for_bone_count(scratch.len())
                .filter(|_| scratch.len() == upper_scratch.len());
            let pivots = rig.as_ref().map(|_| bone_pivots(body_sm, scratch.len()));
            let shift = rig
                .as_ref()
                .zip(pivots.as_deref())
                .and_then(|(r, p)| {
                    let pivot = p[r.spine].or(p[r.pelvis])?;
                    let delta = scratch[r.spine].transform_point3(pivot)
                        - upper_scratch[r.spine].transform_point3(pivot);
                    delta.is_finite().then(|| Mat4::from_translation(delta))
                })
                .unwrap_or(Mat4::IDENTITY);
            let hip_turn = rig
                .as_ref()
                .zip(pivots.as_deref())
                .and_then(|(r, p)| {
                    let lower_yaw = shoulder_yaw(&scratch, p, r)?;
                    let upper_yaw = shoulder_yaw(&upper_scratch, p, r)?;
                    let delta_yaw = wrap_rad(upper_yaw - lower_yaw);
                    // Natural hip-shoulder lag: peaks at ±28° at ±90°, 0° at 0°/180°/360° (C∞ continuous).
                    let max_lag = 28.0_f32.to_radians();
                    let yaw = wrap_rad(delta_yaw - max_lag * delta_yaw.sin()) * u.weight;
                    if yaw.abs() < 1e-4 {
                        return None;
                    }
                    let spine_bind = p[r.spine].or(p[r.pelvis])?;
                    let spine_pos = scratch[r.spine].transform_point3(spine_bind);
                    if !spine_pos.is_finite() {
                        return None;
                    }
                    let mut stand_bones = Vec::new();
                    let stand_motion = stand
                        .and_then(|c| c.tracks.get(bi))
                        .or(body_sm.own_motion.as_ref());
                    sample_skin(stand_motion, 0.0, body_sm.mesh.initial, &mut stand_bones);
                    let stand_ok = stand_bones.len() == scratch.len();
                    let joints = leg_joints(body_sm, r, p);
                    let leg_data = [
                        (
                            r.l_thigh,
                            r.l_calf,
                            r.l_foot,
                            r.l_toes.clone(),
                            joints.0,
                            stand_ok.then(|| {
                                let (h, _, a) = joints.0;
                                (
                                    stand_bones[r.l_thigh].transform_point3(h),
                                    stand_bones[r.l_calf].transform_point3(a),
                                )
                            }),
                        ),
                        (
                            r.r_thigh,
                            r.r_calf,
                            r.r_foot,
                            r.r_toes.clone(),
                            joints.1,
                            stand_ok.then(|| {
                                let (h, _, a) = joints.1;
                                (
                                    stand_bones[r.r_thigh].transform_point3(h),
                                    stand_bones[r.r_calf].transform_point3(a),
                                )
                            }),
                        ),
                    ];
                    Some(HipTurn {
                        yaw,
                        rot: rot_around(spine_pos, Vec3::Z, yaw),
                        legs: leg_data,
                    })
                });
            (rig, shift, hip_turn)
        } else {
            (None, Mat4::IDENTITY, None)
        };
        // Lays a cast's torso and arms over the bones of the legs' clip.
        let cast_over = |sm: &SubMesh, bones: &mut [Mat4], upper: &[Mat4], weight: f32| {
            let Some(rig) = &upper_rig else { return };
            let lower = bones.to_vec();
            if let Some(ht) = &hip_turn {
                // Rotate root, pelvis, waist, and skirt to follow the spin.
                for (b, lb) in bones.iter_mut().enumerate() {
                    if rig.is_hip_or_skirt(b) {
                        *lb = ht.rot * *lb;
                    }
                }
                ht.apply_legs(&lower, bones);
            }
            for j in sm.joints.iter().filter(|j| j.bone < lower.len()) {
                let w = rig.upper_weight(j.bone, weight);
                if w <= 0.0 {
                    continue;
                }
                let (a, b) = (bones[j.bone], upper_shift * upper[j.bone]);
                let mut m = blend_mat(a, b, w, Some(j.at));
                // It stays on the bone it hangs from.
                if let Some(p) = j.from.filter(|&p| p < lower.len()) {
                    let at = bones[p].transform_point3(j.at);
                    if at.is_finite() && m.is_finite() {
                        m.w_axis += (at - m.transform_point3(j.at)).extend(0.0);
                    }
                }
                bones[j.bone] = m;
            }
        };
        let casting = upper.and_then(|(u, uclip)| {
            let (i, sm) = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy)?;
            upper_rig.as_ref()?;
            let (mut to, mut from) = (Vec::new(), Vec::new());
            sample_skin(
                body_clip(i).or(sm.own_motion.as_ref()),
                pose.frame,
                sm.mesh.initial,
                &mut to,
            );
            let track = uclip.tracks.get(i).or(sm.own_motion.as_ref());
            sample_skin(track, u.frame, sm.mesh.initial, &mut from);
            let mut between = to.clone();
            (to.len() == from.len()).then(|| {
                cast_over(sm, &mut between, &from, u.weight);
                from.iter_mut().for_each(|b| *b = upper_shift * *b);
                (&sm.joints, to, from, between)
            })
        });
        let mut dummies = std::mem::take(&mut self.dummies);
        dummies.clear();
        let mut groups: Vec<(
            &SubMesh,
            Option<&Motion>,
            Option<&Motion>,
            Mat4,
            f32,
            f32,
            bool,
            Option<usize>,
            Option<&Motion>,
        )> = Vec::new();
        let sample_frame = if hold_tracks.is_some() {
            0.0
        } else {
            pose.frame
        };
        let (body_root, saddle_px) = if self.mount.is_empty() {
            (Mat4::IDENTITY, 0.0)
        } else {
            let (mount_clip, mount_frame) = match pose.mount {
                Some((action, frame)) => (
                    self.clips.get(&action).and_then(Option::as_ref).or(clip),
                    frame,
                ),
                None => (clip, pose.frame),
            };
            let mut mroot = self.mount_root(mount_clip, stand, mount_frame, &mut scratch);
            if let Some((from_act, from_f, w)) = pose.mount_blend
                && w > 0.001
                && let Some(from_clip) = self.clips.get(&from_act).and_then(Option::as_ref)
            {
                let from_root = self.mount_root(Some(from_clip), stand, from_f, &mut scratch);
                mroot = blend_mat(mroot, from_root, w, None);
            }
            let saddle = if air_clip.is_some() {
                let sw = view.transform_point3(mroot.w_axis.truncate());
                (-sw.z * pose.scale).max(0.0)
            } else {
                0.0
            };
            let root = if air_clip.is_some() {
                Mat4::IDENTITY
            } else {
                mroot
            };
            for (local_i, sm) in &self.mount {
                let motion = mount_clip
                    .and_then(|c| c.mount.get(*local_i))
                    .or_else(|| stand.and_then(|c| c.mount.get(*local_i)))
                    .or(sm.own_motion.as_ref());
                if !sm.dummy {
                    groups.push((
                        sm,
                        motion,
                        None,
                        Mat4::IDENTITY,
                        0.0,
                        mount_frame,
                        false,
                        Some(*local_i),
                        None,
                    ));
                }
            }
            (root, saddle)
        };
        let rider_extra = match mount_offset {
            Some(m) if air_clip.is_some() => {
                // Keep the unmounted rider from sinking through the horse's belly on the final
                // frames of descent; ramp the floor from 0 so there is zero pop when G is pressed.
                let floor = saddle_px * 0.55 * m.drop_t * m.drop_t;
                m.rider_lift.max(floor)
            }
            Some(m) => m.rider_lift,
            None => 0.0,
        };
        self.last_rider_lift = pose.ground + rider_extra;
        let mut dangle_deltas: Option<Vec<Mat4>> = None;
        // The body's bones in the new clip, in the one it left, and between them.
        let fading = fade_clip.and_then(|(fc, ff, w)| {
            let (i, sm) = self.body.iter().enumerate().find(|(_, sm)| !sm.dummy)?;
            let (mut to, mut from) = (Vec::new(), Vec::new());
            let motion = body_clip(i).or(sm.own_motion.as_ref());
            sample_skin(motion, sample_frame, sm.mesh.initial, &mut to);
            sample_skin(fc.tracks.get(i), ff, sm.mesh.initial, &mut from);
            let mut between = to.clone();
            blend_bones(&sm.joints, &mut between, &from, w);
            (to.len() == from.len()).then_some((&sm.joints, to, from, between))
        });
        for (i, sm) in self.body.iter().enumerate() {
            if sm.dummy {
                let m = if let Some(tracks) = hold_tracks {
                    sample(tracks.get(i).or(sm.own_motion.as_ref()), 0.0, &mut scratch);
                    scratch.first().copied().unwrap_or(Mat4::IDENTITY) * sm.mesh.initial
                } else {
                    let mut lower_m =
                        dummy_matrix(sm, rider_clip, stand, i, pose.frame, &mut scratch);
                    if let Some((fc, ff, w)) = fade_clip {
                        let from_m = dummy_matrix(sm, Some(fc), stand, i, ff, &mut scratch);
                        lower_m = match &fading {
                            Some((joints, to, from, between)) => {
                                blend_grip(joints, [to, from, between], lower_m, from_m, w)
                            }
                            None => blend_mat(lower_m, from_m, w, None),
                        };
                    }
                    if let Some((u, uclip)) = upper {
                        let upper_m =
                            dummy_matrix(sm, Some(uclip), stand, i, u.frame, &mut scratch);
                        let upper_m = upper_shift * upper_m;
                        match &casting {
                            Some((joints, to, from, between)) => {
                                blend_grip(joints, [to, from, between], lower_m, upper_m, u.weight)
                            }
                            None => blend_mat(lower_m, upper_m, u.weight, None),
                        }
                    } else {
                        lower_m
                    }
                };
                dummies.insert(sm.lower.clone(), body_root * m);
            } else {
                let upper_motion = upper
                    .filter(|_| upper_rig.is_some())
                    .and_then(|(_, uclip)| uclip.tracks.get(i).or(sm.own_motion.as_ref()));
                groups.push((
                    sm,
                    body_clip(i).or(sm.own_motion.as_ref()),
                    upper_motion,
                    body_root,
                    0.0,
                    sample_frame,
                    true,
                    None,
                    fade_clip.and_then(|(fc, _, _)| fc.tracks.get(i)),
                ));
            }
        }
        if let Some(dangle) = self.dangle
            && self.mount.is_empty()
            && let Some((bi, body_sm)) = self
                .body
                .iter()
                .enumerate()
                .find(|(_, sm)| !sm.dummy && sm.lower.starts_with("v_body"))
        {
            let motion = body_clip(bi).or(body_sm.own_motion.as_ref());
            let sample_frame = if hold_tracks.is_some() {
                0.0
            } else {
                pose.frame
            };
            sample_skin(motion, sample_frame, body_sm.mesh.initial, &mut scratch);
            if let Some((rig, deltas)) = dangle_pose(body_sm, &scratch, pose.facing_deg, dangle) {
                for (name, bone) in [
                    ("v_armet", rig.head),
                    ("v_l_weapon", rig.l_hand),
                    ("v_r_weapon", rig.r_hand),
                ] {
                    if let (Some(d), Some(m)) = (deltas.get(bone), dummies.get_mut(name)) {
                        *m = body_root * *d * body_root.inverse() * *m;
                    }
                }
                dangle_deltas = Some(deltas);
            }
        }
        let armet = dummies.get("v_armet").copied().unwrap_or(Mat4::IDENTITY);
        groups.extend(self.head.iter().filter(|sm| !sm.dummy).map(|sm| {
            (
                sm,
                sm.own_motion.as_ref(),
                None,
                armet,
                HEAD_DEPTH_BIAS,
                pose.frame,
                false,
                None,
                None,
            )
        }));
        let left = dummies.get("v_l_weapon").copied().unwrap_or(Mat4::IDENTITY);
        let right = dummies.get("v_r_weapon").copied().unwrap_or(Mat4::IDENTITY);
        let hand = if self.stance == 500 {
            left
        } else if (pose.r_weapon_scale - 1.0).abs() > 0.01 {
            right * Mat4::from_scale(Vec3::splat(pose.r_weapon_scale))
        } else {
            right
        };
        let use_weapon_tracks = hold_tracks.is_none();
        let weapons = [
            (
                "l_weapon",
                &self.left,
                left,
                rider_clip.filter(|_| use_weapon_tracks).map(|c| &c.left),
                upper.map(|(_, c)| &c.left),
                fade_clip.map(|(c, _, _)| &c.left),
            ),
            (
                "r_weapon",
                &self.right,
                hand,
                rider_clip.filter(|_| use_weapon_tracks).map(|c| &c.right),
                upper.map(|(_, c)| &c.right),
                fade_clip.map(|(c, _, _)| &c.right),
            ),
        ];
        let stowed = self.stows_weapon(pose.action);
        for (part, list, root, tracks, u_tracks, f_tracks) in
            weapons.into_iter().filter(|_| !stowed)
        {
            for (i, sm) in list.iter().enumerate() {
                let motion = tracks
                    .and_then(|tracks| tracks.get(i))
                    .or(sm.own_motion.as_ref());
                let upper_motion = u_tracks
                    .and_then(|tracks| tracks.get(i))
                    .or(sm.own_motion.as_ref());
                let fade_motion = f_tracks.and_then(|tracks| tracks.get(i));
                if !sm.dummy {
                    groups.push((
                        sm,
                        motion,
                        upper_motion,
                        root,
                        0.0,
                        pose.frame,
                        false,
                        None,
                        fade_motion,
                    ));
                }
                if sm.lower.starts_with("v_") {
                    sample(motion, pose.frame, &mut scratch);
                    let mut m = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
                    if let (Some(fm), Some((_, ff, w))) = (fade_motion, fade_clip) {
                        sample(Some(fm), ff, &mut scratch);
                        let from = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
                        m = blend_mat(m, from, w, None);
                    }
                    dummies.insert(format!("{part}:{}", sm.lower), root * m * sm.mesh.initial);
                }
            }
        }
        self.dummies = dummies;
        let horse_rot = mount_offset
            .filter(|m| m.horse_pitch.abs() > 0.01)
            .map(|m| {
                Mat4::from_translation(Vec3::new(0.0, 0.0, -38.0))
                    * Mat4::from_rotation_x(-m.horse_pitch.to_radians())
                    * Mat4::from_translation(Vec3::new(0.0, 0.0, 38.0))
            });
        let rider_rot = mount_offset
            .filter(|m| m.rider_pitch.abs() > 0.01 || m.rider_roll.abs() > 0.01)
            .map(|m| (m.rider_pitch, m.rider_roll))
            .or_else(|| {
                self.mount
                    .is_empty()
                    .then_some(pose.body_tilt)
                    .flatten()
                    .filter(|(p, r)| p.abs() > 0.01 || r.abs() > 0.01)
            })
            .map(|(pitch, roll)| {
                Mat4::from_translation(Vec3::new(0.0, 0.0, -42.0))
                    * Mat4::from_rotation_y(roll.to_radians())
                    * Mat4::from_rotation_x(-pitch.to_radians())
                    * Mat4::from_translation(Vec3::new(0.0, 0.0, 42.0))
            });
        let mount_from_clip = pose.mount_blend.and_then(|(act, f, w)| {
            if w <= 0.001 {
                return None;
            }
            Some((self.clips.get(&act).and_then(Option::as_ref)?, f, w))
        });
        // Skin each textured submesh once and reuse its world vertices for both shadow and lit passes.
        let mut skinned: Vec<(&SubMesh, &str, f32, bool, Vec<Vec3>)> = groups
            .iter()
            .filter_map(
                |&(
                    sm,
                    motion,
                    upper_motion,
                    parent,
                    depth_bias,
                    f,
                    is_body,
                    mount_idx,
                    fade_motion,
                )| {
                    let is_mount = mount_idx.is_some();
                    let texture = sm.texture.as_deref()?;
                    sample_skin(motion, f, sm.mesh.initial, &mut scratch);
                    if let (Some(fm), Some((_, ff, w))) = (fade_motion, fade_clip) {
                        sample_skin(Some(fm), ff, sm.mesh.initial, &mut upper_scratch);
                        blend_bones(&sm.joints, &mut scratch, &upper_scratch, w);
                    }
                    if let (Some(local_i), Some((fc, ff, w))) = (mount_idx, mount_from_clip)
                        && let Some(fm) = fc.mount.get(local_i)
                    {
                        sample_skin(Some(fm), ff, sm.mesh.initial, &mut upper_scratch);
                        blend_bones(&sm.joints, &mut scratch, &upper_scratch, w);
                    }
                    if let (Some((u, _)), Some(um)) = (upper, upper_motion) {
                        sample_skin(Some(um), u.frame, sm.mesh.initial, &mut upper_scratch);
                        if scratch.len() == upper_scratch.len() {
                            if is_body {
                                cast_over(sm, &mut scratch, &upper_scratch, u.weight);
                            } else {
                                blend_bones(&sm.joints, &mut scratch, &upper_scratch, u.weight);
                            }
                        }
                    }
                    if is_body && let Some(deltas) = &dangle_deltas {
                        for (b, d) in scratch.iter_mut().zip(deltas) {
                            *b = *d * *b;
                        }
                    }
                    if self.gaze != 0.0 {
                        turn_head(sm, self.gaze, &mut scratch);
                    }
                    let tilt = if is_mount { horse_rot } else { rider_rot };
                    let world: Vec<Vec3> = sm
                        .mesh
                        .vertices
                        .iter()
                        .map(|v| {
                            let p = parent.transform_point3(skin(&scratch, sm.mesh.initial, v));
                            match tilt {
                                Some(m) => m.transform_point3(p),
                                None => p,
                            }
                        })
                        .collect();
                    Some((sm, texture, depth_bias, is_mount, world))
                },
            )
            .collect();
        // The woman's ghost (99) floats her hem 47–60 px off the ground; she stands like the man's.
        if self.look == 99 {
            let low = skinned
                .iter()
                .flat_map(|(_, _, _, _, w)| w.iter().map(|v| v.z))
                .fold(f32::MIN, f32::max);
            if low > f32::MIN {
                for (_, _, _, _, world) in &mut skinned {
                    for v in world {
                        v.z -= low;
                    }
                }
            }
        }

        let jump = (pose.lift - pose.ground) / pose.scale;
        let slide = Vec2::new(light.x, light.y) * (jump / light.z);
        let mut view_pos = std::mem::take(&mut self.view_pos);
        let mut heights = std::mem::take(&mut self.heights);
        let mut smooth_scratch = std::mem::take(&mut self.smooth_scratch);
        for shadow in [true, false] {
            for (sm, texture, depth_bias, is_mount, world_verts) in &skinned {
                let (part_feet, part_lift, part_jump, part_slide, alpha) =
                    if let Some(m) = mount_offset {
                        if *is_mount {
                            if shadow && m.alpha < 0.25 {
                                continue;
                            }
                            let pj = m.horse_lift.max(0.0) / pose.scale;
                            (
                                pose.feet + m.feet,
                                pose.ground + m.horse_lift,
                                pj,
                                Vec2::new(light.x, light.y) * (pj / light.z),
                                m.alpha,
                            )
                        } else {
                            let pj = rider_extra.max(0.0) / pose.scale;
                            (
                                pose.feet + m.rider_feet,
                                pose.ground + rider_extra,
                                pj,
                                Vec2::new(light.x, light.y) * (pj / light.z),
                                1.0,
                            )
                        }
                    } else {
                        (pose.feet, pose.lift, jump, slide, 1.0)
                    };
                let depth_delta = if mount_offset.is_some() {
                    -(part_feet.y - pose.feet.y) * 3f32.sqrt()
                        - (part_lift - pose.lift) / 3f32.sqrt()
                } else {
                    0.0
                };
                view_pos.clear();
                heights.clear();
                for &world in world_verts {
                    let w = if shadow {
                        // Standing, the shadow is cast from the client's light 1000 up; lifted off
                        // the ground (a jump), it slides away as under the sun instead of swelling
                        // as that near light would make it.
                        heights.push(((-world.z + part_jump) / 220.0).clamp(0.0, 1.0));
                        let s = -light.z / (world.z - light.z).max(1.0);
                        let q = light + (world - light) * s;
                        Vec3::new(q.x + part_slide.x, q.y + part_slide.y, 0.0)
                    } else {
                        world
                    };
                    view_pos.push(view.transform_point3(w));
                }
                let lift = if shadow { pose.ground } else { part_lift };
                let bias = if shadow { 0.0 } else { *depth_bias };
                let v_alpha = if shadow { 1.0 } else { alpha };
                let screen = |q: Vec3, uv: Vec2, shade: f32| Vertex {
                    pos: [
                        part_feet.x + q.x * pose.scale,
                        part_feet.y - lift + q.z * pose.scale,
                        q.y * pose.scale - bias + depth_delta,
                    ],
                    uv: [uv.x, uv.y],
                    color: [shade, shade, shade, v_alpha],
                };
                let first = indices.len() as u32;
                let tris = sm.mesh.indices.as_chunks::<3>().0;
                let count = if shadow {
                    let base = out.len() as u32;
                    out.extend(
                        sm.mesh
                            .vertices
                            .iter()
                            .zip(&view_pos)
                            .zip(&heights)
                            .map(|((v, &q), &h)| screen(q, v.uv, h)),
                    );
                    indices.extend(sm.mesh.indices.iter().map(|&i| base + i as u32));
                    sm.mesh.indices.len()
                } else {
                    smooth(
                        sm,
                        &view_pos,
                        pose.scale,
                        look,
                        tris,
                        &mut smooth_scratch,
                        |q, uv, shade| {
                            out.push(screen(q, uv, shade));
                            out.len() as u32 - 1
                        },
                        indices,
                    )
                };
                let opaque = if !shadow && v_alpha < 0.999 {
                    0
                } else {
                    count as u32
                };
                batches.push(Batch {
                    texture: (*texture).to_owned(),
                    first,
                    opaque,
                    count: count as u32,
                    shadow,
                });
            }
        }
        self.view_pos = view_pos;
        self.heights = heights;
        self.smooth_scratch = smooth_scratch;
        self.scratch = scratch;
    }
}

/// A held item's own model, for its picture in the bag: a weapon, shield or arrow stood up
/// along its longest side, tip up and its flat side to the viewer, turned a little to show it
/// in the round, and leant tip to the top left along its box's diagonal when that shows it
/// clearly larger. Headgear has its icon: its models carry the hair and face under it.
pub struct ItemMesh {
    parts: Vec<SubMesh>,
    /// Each part's vertices, turned, in view space (x right, y away, z down).
    places: Vec<Vec<Vec3>>,
    /// Each part's triangles shown.
    tris: Vec<Vec<[u16; 3]>>,
    /// Whether it may lean along its box's diagonal; a garment stands.
    leans: bool,
}

/// The turn that shows a weapon in the round: about its length, then its top away.
const ITEM_SPIN_DEG: f32 = 28.0;
const ITEM_LEAN_DEG: f32 = -12.0;
const ITEM_MIN_SIZE: f32 = 8.0;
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
        use rules::gear::Gear;
        let gear = Gear::of(id)?;
        let garment = match gear {
            // Every arrow shares one plain model; the icon tells them apart.
            _ if rules::gear::is_arrow(id) => return None,
            Gear::Right | Gear::Left => false,
            Gear::Garment => true,
            _ => return None,
        };
        let shield = gear == Gear::Left;
        let list = if garment {
            db.armor.get(&(GARMENT_BODY * 1_000_000 + id / 10 * 10))?
        } else {
            db.weapon
                .get(&id)
                .or_else(|| db.weapon.get(&(id / 10 * 10)))?
        };
        let mut parts = load_submeshes(
            vfs,
            db,
            list.iter().map(|p| (p.mesh as u64, p.texture as u64)),
        )
        .ok()?;
        parts.retain(|sm| !sm.dummy && sm.texture.is_some() && !sm.mesh.vertices.is_empty());
        let mut scratch = Vec::new();
        let rest: Vec<Vec<Vec3>> = parts
            .iter()
            .map(|sm| {
                sample_skin(sm.own_motion.as_ref(), 0.0, sm.mesh.initial, &mut scratch);
                sm.mesh
                    .vertices
                    .iter()
                    .map(|v| skin(&scratch, sm.mesh.initial, v))
                    .collect()
            })
            .collect();
        let all = || rest.iter().flatten().copied();
        let (lo, hi) = all().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        // Prayer beads' model is a stand-in a few units across; their icon shows them.
        if (hi - lo).max_element() < ITEM_MIN_SIZE {
            return None;
        }
        if garment {
            return Some(Self::garment(
                parts,
                rest,
                (lo.z + (hi.z - lo.z) * GARMENT_TOP)..=(lo.z + (hi.z - lo.z) * GARMENT_BOTTOM),
                lo.x.abs().max(hi.x) * GARMENT_REACH,
            ));
        }
        let extent = hi - lo;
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
        let turn = Mat4::from_rotation_x(ITEM_LEAN_DEG.to_radians())
            * Mat4::from_rotation_z(ITEM_SPIN_DEG.to_radians())
            * stand;
        let places: Vec<Vec<Vec3>> = rest
            .iter()
            .map(|part| part.iter().map(|&p| turn.transform_point3(p)).collect())
            .collect();
        let tris = parts
            .iter()
            .map(|sm| sm.mesh.indices.as_chunks::<3>().0.to_vec())
            .collect();
        Some(Self {
            parts,
            places,
            tris,
            leans: true,
        })
    }

    /// A garment as its icons show one: from the front in its T-pose, only its triangles within
    /// `height` (its model's z runs from the head down to the feet at 0) and `reach` of the middle.
    fn garment(
        parts: Vec<SubMesh>,
        rest: Vec<Vec<Vec3>>,
        height: std::ops::RangeInclusive<f32>,
        reach: f32,
    ) -> Self {
        let tris = parts
            .iter()
            .zip(&rest)
            .map(|(sm, q)| {
                let all = sm.mesh.indices.as_chunks::<3>().0;
                all.iter()
                    .filter(|t| {
                        t.iter().all(|&i| {
                            let p = q[i as usize];
                            height.contains(&p.z) && p.x.abs() <= reach
                        })
                    })
                    .copied()
                    .collect()
            })
            .collect();
        Self {
            parts,
            places: rest,
            tris,
            leans: false,
        }
    }

    /// Builds it as large as fits in the box at `at`, centred, its depths around 0.
    pub fn build(
        &self,
        at: Vec2,
        size: Vec2,
        look: &Graphics,
        out: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
        batches: &mut Vec<Batch>,
    ) {
        let fit = |tilt: f32| {
            let (sin, cos) = tilt.sin_cos();
            let lean = move |p: Vec3| Vec3::new(p.x * cos + p.z * sin, p.y, p.z * cos - p.x * sin);
            let (min, max) = self
                .places
                .iter()
                .zip(&self.tris)
                .flat_map(|(q, tris)| tris.iter().flatten().map(|&i| q[i as usize]))
                .fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| {
                    (lo.min(lean(p)), hi.max(lean(p)))
                });
            let span = Vec2::new(max.x - min.x, max.z - min.z).max(Vec2::splat(1e-3));
            ((size / span).min_element(), (min + max) / 2.0, lean)
        };
        let (upright, leant) = (fit(0.0), fit((size.x / size.y).atan()));
        let (scale, mid, lean) = if self.leans && leant.0 > upright.0 * ITEM_LEAN_GAIN {
            leant
        } else {
            upright
        };
        let centre = at + size / 2.0;
        let mut smooth_scratch = SmoothScratch::default();
        for ((sm, q), tris) in self.parts.iter().zip(&self.places).zip(&self.tris) {
            let Some(texture) = &sm.texture else { continue };
            let first = indices.len() as u32;
            let count = smooth(
                sm,
                q,
                scale,
                look,
                tris,
                &mut smooth_scratch,
                |p, uv, shade| {
                    let p = (lean(p) - mid) * scale;
                    out.push(Vertex {
                        pos: [centre.x + p.x, centre.y + p.z, p.y],
                        uv: [uv.x, uv.y],
                        color: [shade, shade, shade, 1.0],
                    });
                    out.len() as u32 - 1
                },
                indices,
            ) as u32;
            batches.push(Batch {
                texture: texture.clone(),
                first,
                opaque: count,
                count,
                shadow: false,
            });
        }
    }
}

/// Emits the submesh's triangles, each cut into `(look.smoothing + 1)²` and bent onto the
/// curved surface its normals describe (Phong tessellation), shaded by `LIGHT`. Returns how
/// many indices were appended.
fn smooth(
    sm: &SubMesh,
    q: &[Vec3],
    scale: f32,
    look: &Graphics,
    tris: &[[u16; 3]],
    scratch: &mut SmoothScratch,
    mut emit: impl FnMut(Vec3, Vec2, f32) -> u32,
    indices: &mut Vec<u32>,
) -> usize {
    let start_indices = indices.len();
    if look.smoothing == 0 && look.light == 0.0 && look.rim == 0.0 {
        for t in tris {
            let tri = t.map(|i| emit(q[i as usize], sm.mesh.vertices[i as usize].uv, 1.0));
            indices.extend(tri);
        }
        return indices.len() - start_indices;
    }
    let shape = &sm.shape;
    let place = |i: u16| shape.place[i as usize] as usize;
    scratch.faces.clear();
    scratch.faces.extend(
        tris.iter().map(|t| {
            (q[t[1] as usize] - q[t[0] as usize]).cross(q[t[2] as usize] - q[t[0] as usize])
        }),
    );
    // The files don't agree on winding; outward is away from the middle.
    let centre = q.iter().copied().sum::<Vec3>() / q.len().max(1) as f32;
    let outward: f32 = tris
        .iter()
        .zip(&scratch.faces)
        .map(|(t, n)| n.dot(q[t[0] as usize] - centre))
        .sum();
    let flip = if outward < 0.0 { -1.0 } else { 1.0 };
    scratch.normals.clear();
    scratch.normals.resize(shape.places, Vec3::ZERO);
    for (t, n) in tris.iter().zip(&mut scratch.faces) {
        let nf = *n * flip;
        for &i in t {
            scratch.normals[place(i)] += nf;
        }
        *n = nf.normalize_or_zero();
    }
    for n in &mut scratch.normals {
        *n = n.normalize_or_zero();
    }
    // How round each place is: 1 where all its faces lean the same way, 0 on a crease, so a
    // blade's edge stays sharp and an arm doesn't.
    scratch.round.clear();
    scratch.round.resize(shape.places, 1.0);
    for (t, &face) in tris.iter().zip(&scratch.faces) {
        for &i in t {
            let p = place(i);
            let k = &mut scratch.round[p];
            *k = k.min(((face.dot(scratch.normals[p]) - 0.15) / 0.35).clamp(0.0, 1.0));
        }
    }
    for (k, &open) in scratch.round.iter_mut().zip(&shape.open) {
        if open {
            *k = 0.0;
        }
    }
    let light_dir = LIGHT.normalize();
    let shade = |n: Vec3| {
        let wrap = ((n.dot(light_dir) + 0.4) / 1.4).clamp(0.0, 1.0);
        let rim = (1.0 - n.y.abs()).powi(3);
        1.0 + look.light * (0.45 * wrap - 0.28) + look.rim * 0.6 * rim
    };

    // Pick subdivision per submesh from its screen-space triangle size: low-poly meshes with
    // large triangles keep full Phong tessellation, while high-poly submeshes with sub-5 px
    // triangles use smooth per-vertex normals without generating micro-triangles.
    let mut cuts = look.smoothing.min(2) as usize + 1;
    if cuts > 1 && !tris.is_empty() {
        let step = (tris.len() / 16).max(1);
        let mut sum_e2 = 0.0f32;
        let mut n = 0u32;
        for t in tris.iter().step_by(step) {
            let (a, b, c) = (q[t[0] as usize], q[t[1] as usize], q[t[2] as usize]);
            let e2 = (b - a)
                .length_squared()
                .max((c - b).length_squared())
                .max((a - c).length_squared());
            sum_e2 += e2;
            n += 1;
        }
        let avg_e2 = (sum_e2 / n as f32) * scale * scale;
        if avg_e2 < 36.0 {
            cuts = 1;
        } else if avg_e2 < 120.0 {
            cuts = cuts.min(2);
        }
    }
    if cuts == 1 {
        if sm.mesh.vertices.is_empty() {
            return 0;
        }
        let base = emit(
            q[0],
            sm.mesh.vertices[0].uv,
            shade(scratch.normals[place(0)]),
        );
        for i in 1..sm.mesh.vertices.len() {
            let n = scratch.normals[shape.place[i] as usize];
            emit(q[i], sm.mesh.vertices[i].uv, shade(n));
        }
        indices.extend(tris.iter().flatten().map(|&i| base + i as u32));
        return indices.len() - start_indices;
    }
    // Rows of 3,2,1 or 4,3,2,1 vertices, shared by all subdivided faces.
    let pattern: &[u32] = match cuts {
        2 => &[0, 1, 3, 1, 4, 3, 1, 2, 4, 3, 4, 5],
        3 => &[
            0, 1, 4, 1, 5, 4, 1, 2, 5, 2, 6, 5, 2, 3, 6, 4, 5, 7, 5, 8, 7, 5, 6, 8, 7, 8, 9,
        ],
        _ => unreachable!(),
    };
    let inv_cuts = 1.0 / cuts as f32;
    for (t, &face) in tris.iter().zip(&scratch.faces) {
        let p = [q[t[0] as usize], q[t[1] as usize], q[t[2] as usize]];
        let k = [
            scratch.round[place(t[0])],
            scratch.round[place(t[1])],
            scratch.round[place(t[2])],
        ];
        let uv = [
            sm.mesh.vertices[t[0] as usize].uv,
            sm.mesh.vertices[t[1] as usize].uv,
            sm.mesh.vertices[t[2] as usize].uv,
        ];
        // A completely flat/crease triangle has zero curvature and uniform face shading.
        if k[0] == 0.0 && k[1] == 0.0 && k[2] == 0.0 {
            let s = shade(face);
            let tri = [
                emit(p[0], uv[0], s),
                emit(p[1], uv[1], s),
                emit(p[2], uv[2], s),
            ];
            indices.extend(tri);
            continue;
        }
        let n = [
            scratch.normals[place(t[0])],
            scratch.normals[place(t[1])],
            scratch.normals[place(t[2])],
        ];
        let corner = |i: usize| shade(face.lerp(n[i], k[i]).normalize_or_zero());
        let base = emit(p[0], uv[0], corner(0));
        for row in 0..cuts {
            let c = row as f32 * inv_cuts;
            let cols = if row == 0 {
                1..cuts
            } else {
                0..(cuts - row + 1)
            };
            for col in cols {
                let b = col as f32 * inv_cuts;
                let a = 1.0 - b - c;
                let flat = p[0] * a + p[1] * b + p[2] * c;
                let round = k[0] * a + k[1] * b + k[2] * c;
                let pos = if round > 0.0 {
                    let d0 = (flat - p[0]).dot(n[0]) * a;
                    let d1 = (flat - p[1]).dot(n[1]) * b;
                    let d2 = (flat - p[2]).dot(n[2]) * c;
                    flat - (n[0] * d0 + n[1] * d1 + n[2] * d2) * (0.75 * round)
                } else {
                    flat
                };
                let normal = face
                    .lerp(n[0] * a + n[1] * b + n[2] * c, round)
                    .normalize_or_zero();
                let u = uv[0] * a + uv[1] * b + uv[2] * c;
                emit(pos, u, shade(normal));
            }
            if row == 0 {
                emit(p[1], uv[1], corner(1));
            }
        }
        emit(p[2], uv[2], corner(2));
        indices.extend(pattern.iter().map(|i| base + i));
    }
    indices.len() - start_indices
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
    let mut out: HashMap<u32, (Option<u32>, u64, u64, u64, bool)> = HashMap::new();
    tq::ini_visit(data, |sec, key, val| {
        if sec.len() < 7 || !sec[..7].eq_ignore_ascii_case("npctype") {
            return;
        }
        let Ok(id) = sec[7..].parse::<u32>() else {
            return;
        };
        let entry = out.entry(id).or_default();
        match key {
            "simpleobjid" if entry.0.is_none() => entry.0 = val.parse().ok(),
            "standbymotion" if entry.1 == 0 => entry.1 = val.parse().unwrap_or(0),
            "restmotion" if entry.2 == 0 => entry.2 = val.parse().unwrap_or(0),
            "blazemotion" if entry.3 == 0 => entry.3 = val.parse().unwrap_or(0),
            "fixdir" => entry.4 = val.parse::<u32>().unwrap_or(0) != 0,
            _ => {}
        }
    });
    out.into_iter()
        .filter_map(|(id, (simple_id, standby, rest, blaze, fix_dir))| {
            Some((
                id,
                NpcSpec {
                    simple_id: simple_id?,
                    standby,
                    rest,
                    blaze,
                    fix_dir,
                },
            ))
        })
        .collect()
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

fn parse_simple_objs(data: &[u8]) -> HashMap<u32, Vec<(u64, u64)>> {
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
                let tex = f
                    .get(&format!("texture{i}"))
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(mesh);
                parts.push((mesh, tex));
            }
            Some((id, parts))
        })
        .collect()
}

fn is_dummy(name: &str) -> bool {
    name.starts_with("v_") && !name.starts_with("v_body")
}

fn sample_skin(motion: Option<&Motion>, frame: f32, initial: Mat4, out: &mut Vec<Mat4>) {
    sample(motion, frame, out);
    for b in out.iter_mut() {
        *b *= initial;
    }
}

fn wrap_rad(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn shoulder_yaw(bones: &[Mat4], pivots: &[Option<Vec3>], rig: &Rig) -> Option<f32> {
    let l = bones[rig.l_upper].transform_point3(pivots[rig.l_upper]?);
    let r = bones[rig.r_upper].transform_point3(pivots[rig.r_upper]?);
    let d = (r - l).truncate();
    (d.length_squared() > 1e-4).then(|| d.y.atan2(d.x))
}

fn joint_pivot_any(sm: &SubMesh, parents: &[usize], child: usize, pivots: &[Option<Vec3>]) -> Vec3 {
    let (mut sum, mut w_sum) = (Vec3::ZERO, 0.0);
    for v in &sm.mesh.vertices {
        let (b0, b1) = (v.bones[0] as usize, v.bones[1] as usize);
        if (parents.contains(&b0) && b1 == child) || (b0 == child && parents.contains(&b1)) {
            let w = (v.weights[0] + v.weights[1]).max(0.0);
            if w > 0.0 {
                sum += v.pos * w;
                w_sum += w;
            }
        }
    }
    if w_sum > 0.0 {
        sum / w_sum
    } else {
        pivots.get(child).copied().flatten().unwrap_or(Vec3::ZERO)
    }
}

type LegJoints = (Vec3, Vec3, Vec3);

fn leg_joints(sm: &SubMesh, r: &Rig, pivots: &[Option<Vec3>]) -> (LegJoints, LegJoints) {
    let one = |thigh, calf, foot| {
        let hip = joint_pivot_any(sm, &[r.pelvis, r.pelvis_hi], thigh, pivots);
        let knee = joint_pivot_any(sm, &[thigh], calf, pivots);
        let ankle = joint_pivot_any(sm, &[calf], foot, pivots);
        (hip, knee, ankle)
    };
    (
        one(r.l_thigh, r.l_calf, r.l_foot),
        one(r.r_thigh, r.r_calf, r.r_foot),
    )
}

struct HipTurn {
    yaw: f32,
    rot: Mat4,
    legs: [(
        usize,
        usize,
        usize,
        std::ops::RangeInclusive<usize>,
        LegJoints,
        Option<(Vec3, Vec3)>,
    ); 2],
}

impl HipTurn {
    /// Turns each leg with the pelvis while keeping the foot stride aligned with travel via 2-bone IK.
    fn apply_legs(&self, lower: &[Mat4], out: &mut [Mat4]) {
        let (sin_y, cos_y) = self.yaw.sin_cos();
        // Compact the step smoothly when turned sideways so crossover/shuffle steps look grounded.
        let stride_scale = 0.55 + 0.45 * cos_y.abs();
        for (thigh, calf, foot, toes, (hip_b, knee_b, ankle_b), stand_ab) in &self.legs {
            let (thigh, calf, foot) = (*thigh, *calf, *foot);
            let hip_lo = lower[thigh].transform_point3(*hip_b);
            let knee_lo = lower[thigh].transform_point3(*knee_b);
            let ankle_lo = lower[calf].transform_point3(*ankle_b);
            let hip_new = self.rot.transform_point3(hip_lo);

            let stand_xy = stand_ab
                .map(|(sh, sa)| (sa - sh).truncate())
                .unwrap_or(Vec2::ZERO);
            let swing_xy = (ankle_lo - hip_lo).truncate() - stand_xy;
            let rot_stand_xy = Vec2::new(
                stand_xy.x * cos_y - stand_xy.y * sin_y,
                stand_xy.x * sin_y + stand_xy.y * cos_y,
            );
            let foot_xy = hip_new.truncate() + rot_stand_xy + swing_xy * stride_scale;
            let ankle_target = Vec3::new(foot_xy.x, foot_xy.y, ankle_lo.z);

            let len1 = (knee_lo - hip_lo).length();
            let len2 = (ankle_lo - knee_lo).length();
            if len1 < 1e-3 || len2 < 1e-3 {
                continue;
            }
            let to_ankle = ankle_target - hip_new;
            let min_d = (len1 - len2).abs() + 0.5;
            let max_d = (len1 + len2 - 0.5).max(min_d);
            let d = to_ankle.length().clamp(min_d, max_d);
            let dir = to_ankle.normalize_or_zero();
            if dir.length_squared() < 0.5 {
                continue;
            }
            let cos_a = ((len1 * len1 + d * d - len2 * len2) / (2.0 * len1 * d)).clamp(-1.0, 1.0);
            let sin_a = (1.0 - cos_a * cos_a).max(0.0).sqrt();

            let thigh_dir0 = self.rot.transform_vector3(knee_lo - hip_lo);
            let mut bend = thigh_dir0 - dir * thigh_dir0.dot(dir);
            if bend.length_squared() < 1e-4 {
                bend = self.rot.transform_vector3(Vec3::NEG_Y);
                bend -= dir * bend.dot(dir);
            }
            let bend = bend.normalize_or_zero();
            let knee_new = hip_new + (dir * cos_a + bend * sin_a) * len1;
            let ankle_ik = hip_new + dir * d;

            let d_t0 = thigh_dir0.normalize_or_zero();
            let d_t1 = (knee_new - hip_new).normalize_or_zero();
            let q_thigh = if d_t0.length_squared() > 0.5 && d_t1.length_squared() > 0.5 {
                Quat::from_rotation_arc(d_t0, d_t1)
            } else {
                Quat::IDENTITY
            };
            let m_thigh = Mat4::from_translation(hip_new)
                * Mat4::from_quat(q_thigh)
                * Mat4::from_translation(-hip_new);
            out[thigh] = m_thigh * self.rot * lower[thigh];

            let knee_rot0 = self.rot.transform_point3(knee_lo);
            let d_c0 = self
                .rot
                .transform_vector3(ankle_lo - knee_lo)
                .normalize_or_zero();
            let d_c1 = (ankle_ik - knee_new).normalize_or_zero();
            let q_calf = if d_c0.length_squared() > 0.5 && d_c1.length_squared() > 0.5 {
                Quat::from_rotation_arc(d_c0, d_c1)
            } else {
                Quat::IDENTITY
            };
            let m_calf = Mat4::from_translation(knee_new)
                * Mat4::from_quat(q_calf)
                * Mat4::from_translation(-knee_rot0);
            out[calf] = m_calf * self.rot * lower[calf];

            let ankle_rot0 = self.rot.transform_point3(ankle_lo);
            let foot_shift = Mat4::from_translation(ankle_ik - ankle_rot0);
            out[foot] = foot_shift * self.rot * lower[foot];
            for toe in toes.clone() {
                if let (Some(lb), Some(ob)) = (lower.get(toe), out.get_mut(toe)) {
                    *ob = foot_shift * self.rot * *lb;
                }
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
/// the one at its middle outwards.
fn joints(mesh: &Mesh) -> Vec<Joint> {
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
                let off = |at: &Vec3| at.distance_squared(sum / all);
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
    if bones.len() != from.len() {
        return;
    }
    let to = bones.to_vec();
    let known = |j: &&Joint| j.bone.max(j.from.unwrap_or(0)) < to.len();
    for j in joints.iter().filter(known) {
        let (a, b) = (to[j.bone], from[j.bone]);
        bones[j.bone] = match j.from {
            Some(p) if turns(&to[p]) && turns(&from[p]) && turns(&bones[p]) => {
                let (a, b) = (to[p].inverse() * a, from[p].inverse() * b);
                bones[p] * blend_mat(a, b, w, Some(j.at))
            }
            _ => blend_mat(a, b, w, Some(j.at)),
        };
    }
}

/// Fades a grip from `b` to `a` along with the bone that holds it: the one it moves least
/// against from the body's pose `to` to its pose `from`.
fn blend_grip(
    joints: &[Joint],
    [to, from, between]: [&[Mat4]; 3],
    a: Mat4,
    b: Mat4,
    w: f32,
) -> Mat4 {
    let held = joints
        .iter()
        .map(|j| j.bone)
        .filter(|&i| {
            [to, from, between]
                .iter()
                .all(|m| m.get(i).is_some_and(turns))
        })
        .map(|i| (i, to[i].inverse() * a, from[i].inverse() * b))
        .min_by(|(_, a, b), (_, c, d)| {
            let off = |a: &Mat4, b: &Mat4| {
                let turned = a.x_axis.distance(b.x_axis) + a.y_axis.distance(b.y_axis);
                a.w_axis.distance(b.w_axis) + 10.0 * turned
            };
            off(a, b).total_cmp(&off(c, d))
        });
    match held {
        Some((i, a, b)) => between[i] * blend_mat(a, b, w, None),
        None => blend_mat(a, b, w, None),
    }
}

fn blend_mat(a: Mat4, b: Mat4, w: f32, pivot: Option<Vec3>) -> Mat4 {
    if w <= 0.0 {
        return a;
    }
    if w >= 1.0 {
        return b;
    }
    if !a.is_finite()
        || !b.is_finite()
        || a.determinant().abs() <= 1e-6
        || b.determinant().abs() <= 1e-6
    {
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
    let (mut pivot, mut n) = (Vec3::ZERO, 0.0);
    for v in &sm.mesh.vertices {
        if v.bones[0] as usize == NECK {
            pivot += skin(bones, sm.mesh.initial, v);
            n += 1.0;
        }
    }
    if n == 0.0 || bones.len() <= HEAD {
        return;
    }
    let pivot = Mat4::from_translation(pivot / n);
    for (bone, deg) in [(NECK, deg / 2.0), (HEAD, deg)] {
        bones[bone] =
            pivot * Mat4::from_rotation_z(deg.to_radians()) * pivot.inverse() * bones[bone];
    }
}

/// Bone layout shared across Conquer hero rigs (81-bone body 1; 84-bone bodies 2–4).
struct Rig {
    pelvis: usize,
    pelvis_hi: usize,
    spine: usize,
    mid_spine: usize,
    chest: usize,
    neck: usize,
    head: usize,
    l_clav: usize,
    l_upper: usize,
    l_fore: usize,
    l_hand: usize,
    l_fingers: std::ops::RangeInclusive<usize>,
    r_clav: usize,
    r_upper: usize,
    r_fore: usize,
    r_hand: usize,
    r_fingers: std::ops::RangeInclusive<usize>,
    l_thigh: usize,
    l_calf: usize,
    l_foot: usize,
    l_toes: std::ops::RangeInclusive<usize>,
    r_thigh: usize,
    r_calf: usize,
    r_foot: usize,
    r_toes: std::ops::RangeInclusive<usize>,
    cape: std::ops::RangeInclusive<usize>,
    skirt: std::ops::RangeInclusive<usize>,
}

impl Rig {
    fn for_bone_count(n: usize) -> Option<Self> {
        match n {
            81 => Some(Self {
                pelvis: 2,
                pelvis_hi: 2,
                spine: 3,
                mid_spine: 4,
                chest: 5,
                neck: 6,
                head: 7,
                l_clav: 9,
                l_upper: 10,
                l_fore: 11,
                l_hand: 12,
                l_fingers: 13..=14,
                r_clav: 15,
                r_upper: 16,
                r_fore: 17,
                r_hand: 18,
                r_fingers: 19..=20,
                l_thigh: 39,
                l_calf: 40,
                l_foot: 41,
                l_toes: 42..=43,
                r_thigh: 44,
                r_calf: 45,
                r_foot: 46,
                r_toes: 47..=48,
                cape: 21..=35,
                skirt: 49..=80,
            }),
            84 => Some(Self {
                pelvis: 1,
                pelvis_hi: 2,
                spine: 3,
                mid_spine: 3,
                chest: 4,
                neck: 5,
                head: 6,
                l_clav: 8,
                l_upper: 9,
                l_fore: 10,
                l_hand: 11,
                l_fingers: 12..=15,
                r_clav: 16,
                r_upper: 17,
                r_fore: 18,
                r_hand: 19,
                r_fingers: 20..=23,
                l_thigh: 42,
                l_calf: 43,
                l_foot: 44,
                l_toes: 45..=46,
                r_thigh: 47,
                r_calf: 48,
                r_foot: 49,
                r_toes: 50..=51,
                cape: 24..=38,
                skirt: 52..=83,
            }),
            _ => None,
        }
    }

    /// Blend weight in `[0, w]` for upper-body cast overlays (0 = moving legs, 1 = cast torso/arms).
    fn upper_weight(&self, bone: usize, w: f32) -> f32 {
        if bone == self.spine {
            0.55 * w
        } else if bone == self.mid_spine {
            0.8 * w
        } else if bone >= self.chest && bone <= *self.cape.end() {
            w
        } else {
            0.0
        }
    }

    /// Lower-body non-leg bones (root, pelvis, belt, skirt) that follow the spin yaw directly.
    fn is_hip_or_skirt(&self, bone: usize) -> bool {
        bone <= self.pelvis_hi
            || (bone > *self.cape.end() && bone < self.l_thigh)
            || self.skirt.contains(&bone)
    }
}

fn rot_around(pivot: Vec3, axis: Vec3, angle: f32) -> Mat4 {
    if angle.abs() < 1e-5 {
        return Mat4::IDENTITY;
    }
    let axis = axis.normalize_or_zero();
    if axis.length_squared() < 0.5 {
        return Mat4::IDENTITY;
    }
    Mat4::from_translation(pivot)
        * Mat4::from_axis_angle(axis, angle)
        * Mat4::from_translation(-pivot)
}

/// Computes world-space FK delta matrices per bone for a hero suspended by the collar in mid-air:
/// pendulum swing from the grab point, supple spine counter-twist, expressive arm flailing,
/// asynchronous backward-bending leg kicks, head look-around, and trailing cloth/cape sway.
fn dangle_pose(
    sm: &SubMesh,
    bones: &[Mat4],
    facing_deg: f32,
    d: Dangle,
) -> Option<(Rig, Vec<Mat4>)> {
    let rig = Rig::for_bone_count(bones.len())?;
    let n = bones.len();
    let mut sum = vec![Vec3::ZERO; n];
    let mut cnt = vec![0u32; n];
    let mut lo = vec![Vec3::MAX; n];
    let mut hi = vec![Vec3::MIN; n];
    let mut links: HashMap<(usize, usize), (Vec3, u32)> = HashMap::new();

    for v in &sm.mesh.vertices {
        let p = skin(bones, sm.mesh.initial, v);
        let b0 = v.bones[0] as usize;
        if b0 < n {
            sum[b0] += p;
            cnt[b0] += 1;
            lo[b0] = lo[b0].min(p);
            hi[b0] = hi[b0].max(p);
        }
        if v.weights[1] > 0.0 {
            let b1 = v.bones[1] as usize;
            if b0 < n && b1 < n && b0 != b1 {
                let key = (b0.min(b1), b0.max(b1));
                let e = links.entry(key).or_insert((Vec3::ZERO, 0));
                e.0 += p;
                e.1 += 1;
            }
        }
    }

    let center = |b: usize| -> Option<Vec3> { (cnt.get(b).copied()? > 0).then(|| sum[b] / cnt[b] as f32) };
    let link = |a: usize, b: usize| -> Option<Vec3> {
        let &(s, c) = links.get(&(a.min(b), a.max(b)))?;
        (c > 0).then(|| s / c as f32)
    };
    let top = |b: usize| -> Option<Vec3> {
        (cnt.get(b).copied()? > 0).then(|| {
            let c = sum[b] / cnt[b] as f32;
            Vec3::new(c.x, c.y, lo[b].z)
        })
    };
    let bot = |b: usize| -> Option<Vec3> {
        (cnt.get(b).copied()? > 0).then(|| {
            let c = sum[b] / cnt[b] as f32;
            Vec3::new(c.x, c.y, hi[b].z)
        })
    };

    let l_sh = link(rig.chest, rig.l_upper)
        .or_else(|| link(rig.l_clav, rig.l_upper))
        .or_else(|| top(rig.l_upper))?;
    let r_sh = link(rig.chest, rig.r_upper)
        .or_else(|| link(rig.r_clav, rig.r_upper))
        .or_else(|| top(rig.r_upper))?;
    let chest_c = center(rig.chest).unwrap_or((l_sh + r_sh) * 0.5);
    let pelvis_c = center(rig.pelvis)
        .or_else(|| center(rig.pelvis_hi))
        .unwrap_or(chest_c + Vec3::new(0.0, 0.0, 38.0));

    let neck_p = link(rig.chest, rig.neck)
        .or_else(|| bot(rig.neck))
        .or_else(|| bot(rig.head))
        .unwrap_or(Vec3::new(chest_c.x, chest_c.y, chest_c.z - 10.0));
    let head_p = link(rig.neck, rig.head)
        .or_else(|| bot(rig.head))
        .unwrap_or(neck_p + Vec3::new(0.0, 0.0, -5.0));
    let collar_p = ((l_sh + r_sh) * 0.5).lerp(neck_p, 0.45);
    let waist_p = pelvis_c.lerp(chest_c, 0.45);

    let l_elbow = link(rig.l_upper, rig.l_fore)
        .or_else(|| top(rig.l_fore))
        .unwrap_or(l_sh + Vec3::new(4.0, 0.0, 24.0));
    let r_elbow = link(rig.r_upper, rig.r_fore)
        .or_else(|| top(rig.r_fore))
        .unwrap_or(r_sh + Vec3::new(-4.0, 0.0, 24.0));
    let l_wrist = link(rig.l_fore, rig.l_hand)
        .or_else(|| top(rig.l_hand))
        .unwrap_or(l_elbow + Vec3::new(3.0, 0.0, 22.0));
    let r_wrist = link(rig.r_fore, rig.r_hand)
        .or_else(|| top(rig.r_hand))
        .unwrap_or(r_elbow + Vec3::new(-3.0, 0.0, 22.0));

    let l_hip = link(rig.pelvis, rig.l_thigh)
        .or_else(|| link(rig.pelvis_hi, rig.l_thigh))
        .or_else(|| top(rig.l_thigh))
        .unwrap_or(pelvis_c + Vec3::new(10.0, 0.0, 6.0));
    let r_hip = link(rig.pelvis, rig.r_thigh)
        .or_else(|| link(rig.pelvis_hi, rig.r_thigh))
        .or_else(|| top(rig.r_thigh))
        .unwrap_or(pelvis_c + Vec3::new(-10.0, 0.0, 6.0));
    let l_knee = link(rig.l_thigh, rig.l_calf)
        .or_else(|| top(rig.l_calf))
        .unwrap_or(l_hip + Vec3::new(2.0, 0.0, 38.0));
    let r_knee = link(rig.r_thigh, rig.r_calf)
        .or_else(|| top(rig.r_calf))
        .unwrap_or(r_hip + Vec3::new(-2.0, 0.0, 38.0));
    let l_ankle = link(rig.l_calf, rig.l_foot)
        .or_else(|| top(rig.l_foot))
        .unwrap_or(l_knee + Vec3::new(1.0, 0.0, 42.0));
    let r_ankle = link(rig.r_calf, rig.r_foot)
        .or_else(|| top(rig.r_foot))
        .unwrap_or(r_knee + Vec3::new(-1.0, 0.0, 42.0));

    // Character anatomical frame (model Z points down; -Y faces the viewer).
    let raw_side = Vec3::new(l_sh.x - r_sh.x, l_sh.y - r_sh.y, 0.0);
    let side = raw_side.normalize_or_zero();
    let side = if side.length_squared() > 0.5 {
        side
    } else {
        Vec3::X
    };
    let up = Vec3::NEG_Z;
    let back = side.cross(up).normalize_or_zero();

    // Screen-plane pendulum axes so drag inertia always aligns with cursor direction.
    let inv_face = Mat4::from_rotation_z(-facing_deg.to_radians());
    let screen_side = inv_face.transform_vector3(Vec3::X);
    let screen_back = inv_face.transform_vector3(Vec3::Y);

    let b = d.blend.clamp(0.0, 1.0);
    let p = d.panic.clamp(0.0, 1.0);
    let t = d.time;
    // Slight speedup when startled or shaken rapidly, always keeping a lively idle cadence.
    let phase = t * (1.0 + 0.35 * p);
    let sx = d.swing_x;
    let sy = d.swing_y;

    // Root pendulum swings around the collar grab point with subtle figure-8 yaw squirm.
    let root_yaw = (phase * 1.9).sin() * (0.07 + 0.08 * p) * b;
    let root_bob = (phase * 5.4).sin() * (1.5 + 2.2 * p) * b;
    let m_root = Mat4::from_translation(Vec3::new(0.0, 0.0, root_bob))
        * rot_around(collar_p, screen_back, sx * b)
        * rot_around(collar_p, screen_side, sy * b)
        * rot_around(collar_p, up, root_yaw);

    // Upper chest: slight lean back/forth as they struggle.
    let chest_pitch = (-0.06 + (phase * 2.8).sin() * (0.06 + 0.07 * p)) * b;
    let m_chest = m_root * rot_around(collar_p, side, chest_pitch);

    // Neck & head: look down slightly toward the platform, glancing left/right, lagging sway.
    let head_pitch = (-0.16 + (phase * 2.3 + 0.7).sin() * (0.08 + 0.09 * p)) * b;
    let head_yaw = ((phase * 1.4 + 0.4).sin() * (0.18 + 0.16 * p) - sx * 0.24) * b;
    let head_roll = (-sx * 0.26 + (phase * 2.1).cos() * 0.07) * b;
    let m_neck = m_chest
        * rot_around(neck_p, side, head_pitch * 0.45)
        * rot_around(neck_p, up, head_yaw * 0.45)
        * rot_around(neck_p, back, head_roll * 0.45);
    let m_head = m_neck
        * rot_around(head_p, side, head_pitch * 0.65)
        * rot_around(head_p, up, head_yaw * 0.65)
        * rot_around(head_p, back, head_roll * 0.65);

    // Lower spine & pelvis: gentle S-curve lag behind the collar plus counter-twist against arms.
    let waist_lag_x = (sx * 0.22 + (phase * 2.7 + 1.1).sin() * (0.05 + 0.07 * p)) * b;
    let waist_lag_y = (sy * 0.18 + (phase * 3.1 + 0.3).cos() * 0.04) * b;
    let waist_yaw = (-(phase * 1.9).sin() * (0.12 + 0.10 * p)) * b;
    let m_spine = m_chest
        * rot_around(waist_p, screen_back, waist_lag_x * 0.55)
        * rot_around(waist_p, screen_side, waist_lag_y * 0.55)
        * rot_around(waist_p, up, waist_yaw * 0.55);
    let m_pelvis = m_chest
        * rot_around(waist_p, screen_back, waist_lag_x)
        * rot_around(waist_p, screen_side, waist_lag_y)
        * rot_around(waist_p, up, waist_yaw);

    // Shoulders shrug up under the scruff lift; arms flare out wide and paddle asynchronously.
    let shrug = (0.19 + 0.10 * p + (phase * 4.4).sin() * 0.04) * b;
    let l_clav_p = l_sh.lerp(neck_p, 0.55);
    let r_clav_p = r_sh.lerp(neck_p, 0.55);
    let m_l_clav = m_chest * rot_around(l_clav_p, back, shrug);
    let m_r_clav = m_chest * rot_around(r_clav_p, back, -shrug);

    // Vertical drag lifts arms overhead when dropping quickly (low-G lag) and pulls down going up,
    // keeping a floor so neither arm folds in front of the chest or face.
    let arm_float = (sy * 0.95).clamp(-0.22, 0.52);
    let l_raise = (0.98 + 0.36 * p + (phase * 4.9 + 0.3).sin() * (0.24 + 0.18 * p) + arm_float)
        .clamp(0.62, 1.85)
        * b;
    let r_raise = (1.02 + 0.36 * p + (phase * 5.3 + 3.4).sin() * (0.24 + 0.18 * p) + arm_float)
        .clamp(0.62, 1.85)
        * b;
    let l_arm_fwd = (0.16 + (phase * 4.2 + 1.2).sin() * (0.30 + 0.22 * p)) * b;
    let r_arm_fwd = (0.14 + (phase * 4.6 + 4.3).sin() * (0.30 + 0.22 * p)) * b;
    // Keep lateral arm lag gentle so the leading arm stays wide open instead of crossing the face.
    let arm_lag_x = (sx * 0.14).clamp(-0.18, 0.18) * b;

    let m_l_upper = m_l_clav
        * rot_around(l_sh, screen_back, arm_lag_x)
        * rot_around(l_sh, back, l_raise)
        * rot_around(l_sh, side, l_arm_fwd);
    let m_r_upper = m_r_clav
        * rot_around(r_sh, screen_back, arm_lag_x)
        * rot_around(r_sh, back, -r_raise)
        * rot_around(r_sh, side, r_arm_fwd);

    // Elbows bend forward/up with phase delay; gentle outward flare keeps weapons clear of torso.
    let l_elb_bend = (0.44 + 0.20 * p + (phase * 4.9 - 0.5).sin() * (0.24 + 0.18 * p)).max(0.14) * b;
    let r_elb_bend = (0.46 + 0.20 * p + (phase * 5.3 + 2.6).sin() * (0.24 + 0.18 * p)).max(0.14) * b;
    let l_elb_open = (0.06 + (phase * 4.2 + 0.5).cos() * 0.14) * b;
    let r_elb_open = (0.06 + (phase * 4.6 + 3.6).cos() * 0.14) * b;

    let m_l_fore = m_l_upper
        * rot_around(l_elbow, side, l_elb_bend)
        * rot_around(l_elbow, back, l_elb_open);
    let m_r_fore = m_r_upper
        * rot_around(r_elbow, side, r_elb_bend)
        * rot_around(r_elbow, back, -r_elb_open);

    // Wrists flop gently, carrying held weapons with believable inertia.
    let l_wrist_flop = ((phase * 5.6 - 0.9).sin() * (0.20 + 0.14 * p)) * b;
    let r_wrist_flop = ((phase * 5.9 + 2.2).sin() * (0.20 + 0.14 * p)) * b;
    let m_l_hand = m_l_fore * rot_around(l_wrist, side, l_wrist_flop);
    let m_r_hand = m_r_fore * rot_around(r_wrist, side, r_wrist_flop);

    // Legs: lively asynchronous air-treading / bicycling kicks with strictly backward knee bends.
    let l_k = phase * 5.6;
    let r_k = phase * 6.15 + std::f32::consts::PI * 0.92;
    let l_kick = (0.36 + 0.14 * p + l_k.sin() * (0.42 + 0.26 * p)) * b;
    let r_kick = (0.34 + 0.14 * p + r_k.sin() * (0.42 + 0.26 * p)) * b;
    let l_splay = (0.16 + (l_k * 0.6 + 0.8).sin() * (0.11 + 0.08 * p)) * b;
    let r_splay = (0.16 + (r_k * 0.6 + 2.9).sin() * (0.11 + 0.08 * p)) * b;
    let leg_lag_x = (sx * 0.22).clamp(-0.28, 0.28) * b;

    let m_l_thigh = m_pelvis
        * rot_around(l_hip, screen_back, leg_lag_x)
        * rot_around(l_hip, back, l_splay)
        * rot_around(l_hip, side, l_kick);
    let m_r_thigh = m_pelvis
        * rot_around(r_hip, screen_back, leg_lag_x)
        * rot_around(r_hip, back, -r_splay)
        * rot_around(r_hip, side, r_kick);

    // Negative rotation around `side` bends the hanging calf backward (anatomical knee bend only).
    let l_knee_bend =
        (0.62 + 0.22 * p + (l_k - 0.85).sin() * (0.40 + 0.24 * p)).clamp(0.12, 1.48) * b;
    let r_knee_bend =
        (0.60 + 0.22 * p + (r_k - 0.85).sin() * (0.40 + 0.24 * p)).clamp(0.12, 1.48) * b;
    let m_l_calf = m_l_thigh * rot_around(l_knee, side, -l_knee_bend);
    let m_r_calf = m_r_thigh * rot_around(r_knee, side, -r_knee_bend);

    // Feet droop under gravity with a soft ankle whip.
    let l_ankle_drop = (0.38 + (l_k - 1.5).sin() * (0.22 + 0.14 * p)) * b;
    let r_ankle_drop = (0.38 + (r_k - 1.5).sin() * (0.22 + 0.14 * p)) * b;
    let m_l_foot = m_l_calf * rot_around(l_ankle, side, -l_ankle_drop);
    let m_r_foot = m_r_calf * rot_around(r_ankle, side, -r_ankle_drop);

    // Trailing cloth: back cape billows off the chest, skirt follows pelvis + average kick sway.
    let cape_billow = (0.16 + 0.16 * p + (phase * 7.2).sin() * (0.09 + 0.08 * p)) * b;
    let m_cape = m_chest
        * rot_around(
            l_sh.lerp(r_sh, 0.5),
            screen_back,
            (sx * 0.45).clamp(-0.55, 0.55) * b,
        )
        * rot_around(l_sh.lerp(r_sh, 0.5), side, -cape_billow);
    let skirt_kick = (l_kick + r_kick) * 0.42;
    let m_skirt = m_pelvis
        * rot_around(
            pelvis_c,
            screen_back,
            (sx * 0.34).clamp(-0.40, 0.40) * b,
        )
        * rot_around(pelvis_c, side, skirt_kick);

    let mut deltas = vec![m_pelvis; n];
    let set = |deltas: &mut [Mat4], idx: usize, m: Mat4| {
        if let Some(slot) = deltas.get_mut(idx) {
            *slot = m;
        }
    };
    set(&mut deltas, rig.pelvis, m_pelvis);
    set(&mut deltas, rig.pelvis_hi, m_pelvis);
    set(&mut deltas, rig.spine, m_spine);
    set(&mut deltas, rig.mid_spine, m_spine);
    set(&mut deltas, rig.chest, m_chest);
    set(&mut deltas, rig.neck, m_neck);
    set(&mut deltas, rig.head, m_head);
    set(&mut deltas, rig.l_clav, m_l_clav);
    set(&mut deltas, rig.l_upper, m_l_upper);
    set(&mut deltas, rig.l_fore, m_l_fore);
    set(&mut deltas, rig.l_hand, m_l_hand);
    for i in rig.l_fingers.clone() {
        set(&mut deltas, i, m_l_hand);
    }
    set(&mut deltas, rig.r_clav, m_r_clav);
    set(&mut deltas, rig.r_upper, m_r_upper);
    set(&mut deltas, rig.r_fore, m_r_fore);
    set(&mut deltas, rig.r_hand, m_r_hand);
    for i in rig.r_fingers.clone() {
        set(&mut deltas, i, m_r_hand);
    }
    set(&mut deltas, rig.l_thigh, m_l_thigh);
    set(&mut deltas, rig.l_calf, m_l_calf);
    set(&mut deltas, rig.l_foot, m_l_foot);
    for i in rig.l_toes.clone() {
        set(&mut deltas, i, m_l_foot);
    }
    set(&mut deltas, rig.r_thigh, m_r_thigh);
    set(&mut deltas, rig.r_calf, m_r_calf);
    set(&mut deltas, rig.r_foot, m_r_foot);
    for i in rig.r_toes.clone() {
        set(&mut deltas, i, m_r_foot);
    }
    for i in rig.cape.clone() {
        set(&mut deltas, i, m_cape);
    }
    for i in rig.skirt.clone() {
        set(&mut deltas, i, m_skirt);
    }
    Some((rig, deltas))
}

fn skin(bones: &[Mat4], initial: Mat4, v: &tq::c3::Vertex) -> Vec3 {
    let bone = |b: u32| bones.get(b as usize).copied().unwrap_or(initial);
    let mut p = bone(v.bones[0]).transform_point3(v.pos) * v.weights[0];
    if v.weights[1] > 0.0 {
        p += bone(v.bones[1]).transform_point3(v.pos) * v.weights[1];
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
    sample(track, frame, scratch);
    let mut matrix = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
    // A skewed hand keeps its place and holds the stand's turn.
    if track.is_some_and(|t| t.skewed)
        && let Some(still) = stand.and_then(|c| c.tracks.get(index))
    {
        still.pose(0.0, scratch);
        let turn = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
        matrix = Mat4 {
            w_axis: matrix.w_axis,
            ..turn
        };
    }
    matrix * mesh.mesh.initial
}

#[derive(Clone, Copy)]
pub struct UpperPose {
    pub action: u32,
    pub frame: f32,
    pub weight: f32,
}

/// Independent mount/rider placement during mount transitions (air drop, ground summon, vault).
#[derive(Clone, Copy, Debug)]
pub struct MountOffset {
    /// Screen offset from `pose.feet` to the horse's ground feet.
    pub feet: Vec2,
    /// Screen offset from `pose.feet` to the rider's ground feet (used when vaulting onto a parked steed).
    pub rider_feet: Vec2,
    /// Horse opacity (0..=1) while arriving.
    pub alpha: f32,
    /// Vertical settle offset on the horse in screen pixels (positive = up, negative = dip).
    pub horse_lift: f32,
    /// Horse nose-up/down pitch in degrees (positive = rear up, negative = dip/brake).
    pub horse_pitch: f32,
    /// Rider vertical offset above the saddle in screen pixels (0 = seated on `v_mount`).
    pub rider_lift: f32,
    /// Rider forward/back lean in degrees (positive = lean forward).
    pub rider_pitch: f32,
    /// Rider side tilt in degrees.
    pub rider_roll: f32,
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
            rider_feet: Vec2::ZERO,
            alpha: 1.0,
            horse_lift: 0.0,
            horse_pitch: 0.0,
            rider_lift: 0.0,
            rider_pitch: 0.0,
            rider_roll: 0.0,
            rider_blend: None,
            unmounted_rider: false,
            drop_t: 1.0,
        }
    }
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

/// Whether clip `b` after `a` is only the next stride, on the other foot, which flows on.
pub fn next_foot(a: u32, b: u32) -> bool {
    matches!((a, b), (110 | 111, 110 | 111) | (120 | 121, 120 | 121))
}

/// What fade starts when the clip shown goes from `was` to `now` (actions and frames): none
/// for the same clip going on or the next stride, else from where the old one was.
pub fn fade_from(was: (u32, f32), now: (u32, f32), restart: bool) -> Option<(u32, f32)> {
    let changed = was.0 != now.0 && !next_foot(was.0, now.0);
    let replayed = restart && was.0 == now.0 && now.1 + 1.0 < was.1;
    (changed || replayed).then_some(was)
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
    pub r_weapon_scale: f32,
    /// Optional upper-body clip blended over the lower-body movement clip (unmounted moving casts).
    pub upper: Option<UpperPose>,
    /// Optional independent mount animation `(action, frame)` to keep a mount's stride unbroken.
    pub mount: Option<(u32, f32)>,
    /// Optional mount skeletal cross-fade: `(from_action, from_frame, weight)`.
    pub mount_blend: Option<(u32, f32, f32)>,
    /// Optional unmounted body tilt `(pitch_deg, roll_deg)` for weighty dismount landings.
    pub body_tilt: Option<(f32, f32)>,
    /// Optional independent mount placement while a rider drops onto it from mid-air.
    pub mount_offset: Option<MountOffset>,
    /// The clip it just left `(action, frame, weight)`, faded out over the new one so a change
    /// of motion never pops.
    pub fade: Option<(u32, f32, f32)>,
}

impl Pose {
    fn view(&self) -> Mat4 {
        Mat4::from_rotation_x(TILT_DEG.to_radians())
            * Mat4::from_rotation_z(self.facing_deg.to_radians())
    }
}

/// A role's drawn triangles with their 2D bounding box for fast mouse picking.
#[derive(Clone, Default)]
pub struct Hull {
    offset: Vec2,
    min: Vec2,
    max: Vec2,
    tris: std::sync::Arc<Vec<[Vec2; 3]>>,
}

impl From<Vec<[Vec2; 3]>> for Hull {
    fn from(tris: Vec<[Vec2; 3]>) -> Self {
        Self::from_tris(tris)
    }
}

impl Hull {
    pub fn from_tris(tris: Vec<[Vec2; 3]>) -> Self {
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for &[a, b, c] in &tris {
            min = min.min(a).min(b).min(c);
            max = max.max(a).max(b).max(c);
        }
        Self {
            min,
            max,
            tris: tris.into(),
            offset: Vec2::ZERO,
        }
    }

    pub fn clear(&mut self) {
        *self = Self::default();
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
        let q = p - self.offset;
        (!self.tris.is_empty() && q.cmpge(self.min).all() && q.cmple(self.max).all())
            .then(|| self.covers(p))
    }

    /// Whether a world point falls on a figure drawn as `self`'s triangles.
    pub fn covers(&self, p: Vec2) -> bool {
        let p = p - self.offset;
        if self.tris.is_empty()
            || p.x < self.min.x
            || p.x > self.max.x
            || p.y < self.min.y
            || p.y > self.max.y
        {
            return false;
        }
        self.tris.iter().any(|&[a, b, c]| {
            let side = |u: Vec2, v: Vec2| (v - u).perp_dot(p - u);
            let (x, y, z) = (side(a, b), side(b, c), side(c, a));
            (x >= 0.0 && y >= 0.0 && z >= 0.0) || (x <= 0.0 && y <= 0.0 && z <= 0.0)
        })
    }
}

#[test]
fn shared_hulls_pick_independently() {
    let mut hull = Hull::from_tris(vec![[Vec2::ZERO, Vec2::X, Vec2::Y]]);
    let offset = Vec2::new(32.0, 16.0);
    let other = hull.at(offset);
    hull.clear();
    assert!(!hull.covers(Vec2::ZERO));
    assert!(!other.covers(Vec2::ZERO));
    assert!(other.covers(offset + Vec2::splat(0.25)));
    assert!(!other.covers(offset + Vec2::splat(0.75)));
    assert_eq!(other.reach(offset + Vec2::splat(0.75)), Some(false));
    assert_eq!(other.reach(offset + Vec2::splat(0.25)), Some(true));
    assert_eq!(other.reach(offset - Vec2::splat(0.25)), None);
}

/// Model angle for a screen-space direction; 0 faces the viewer. The ground is drawn at half
/// height (the 30° tilt), so a screen direction's ground angle doubles its rise.
pub fn facing(delta: Vec2) -> f32 {
    -(2.0 * delta.y).atan2(delta.x).to_degrees() - 270.0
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
#[test]
fn melee_clips_stay_in_the_equipped_stance() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    for (id, actions) in [
        (614303, [950, 951]),
        (616303, [953, 954]),
        (601303, [953, 904]),
    ] {
        let stance = rules::gear::Gear::dual_stance(id, id).unwrap();
        let mut model = Model::load(
            &vfs,
            &db,
            &Look {
                body: 3,
                armor: 130250,
                head: 0,
                stance,
                right: Some(id),
                left: Some(id),
                mount: None,
            },
        )
        .unwrap();
        for action in actions {
            assert!(
                model.frames(&vfs, &db, action) > 1,
                "{id} lacks action {action}"
            );
        }
    }
    for id in [530309, 560309, 561309, 580309] {
        let mut model = Model::load(
            &vfs,
            &db,
            &Look {
                body: 3,
                armor: 130250,
                head: 0,
                stance: id / 1000,
                right: Some(id),
                left: None,
                mount: None,
            },
        )
        .unwrap();
        assert_eq!(
            [401, 402, 403, 404].map(|a| model.frames(&vfs, &db, a)),
            [31, 41, 36, 31],
            "{id}",
        );
        assert!(
            !model.clip(&vfs, &db, 401).unwrap().right.is_empty(),
            "{id}"
        );
    }
    let mut model = Model::load(
        &vfs,
        &db,
        &Look {
            body: 3,
            armor: 130250,
            head: 0,
            stance: 673,
            right: Some(610309),
            left: Some(610309),
            mount: None,
        },
    )
    .unwrap();
    assert_eq!(
        [401, 402, 403, 404].map(|a| model.frames(&vfs, &db, a)),
        [15; 4]
    );
    // Ninja Scythe loads weapon motions on idle, walk, run, and sit as well as attacks.
    let mut scythe = Model::load(
        &vfs,
        &db,
        &Look {
            body: 3,
            armor: 135300,
            head: 0,
            stance: 511,
            right: Some(511309),
            left: None,
            mount: None,
        },
    )
    .unwrap();
    for action in [100, 110, 120, 250, 300, 401] {
        assert!(
            !scythe.clip(&vfs, &db, action).unwrap().right.is_empty(),
            "511 missing weapon motion for action {action}"
        );
    }
    // It's put away in gestures, but not while sitting.
    let mut drawn = |action| {
        let pose = Pose {
            action,
            frame: 0.0,
            facing_deg: 0.0,
            feet: Vec2::ZERO,
            lift: 0.0,
            ground: 0.0,
            scale: ROLE_SCALE,
            r_weapon_scale: 1.0,
            upper: None,
            mount: None,
            mount_blend: None,
            body_tilt: None,
            mount_offset: None,
            fade: None,
        };
        scythe.clip(&vfs, &db, action).unwrap();
        let mut batches = Vec::new();
        scythe.build(
            &pose,
            &Graphics::default(),
            &mut Vec::new(),
            &mut Vec::new(),
            &mut batches,
        );
        batches.len()
    };
    let armed = drawn(100);
    assert_eq!(drawn(250), armed);
    assert!([1, 150, 190, 230, 270].iter().all(|&a| drawn(a) < armed));
    // Riding, its chain has motions of its own, the charge's too.
    let mut rider = Model::load(
        &vfs,
        &db,
        &Look {
            body: 3,
            armor: 135300,
            head: 0,
            stance: 511,
            right: Some(511309),
            left: None,
            mount: Some(rules::gear::steed_mount_id(300172)),
        },
    )
    .unwrap();
    for action in [100, 110, 120, 130, 250, 401, 713] {
        let clip = rider.clip(&vfs, &db, action).unwrap();
        assert!(!clip.right.is_empty(), "riding {action}");
    }
    let chain = |model: &mut Model| {
        let mut pose = Vec::new();
        model.clip(&vfs, &db, 100).unwrap().right[0].pose(0.0, &mut pose);
        pose
    };
    assert_ne!(chain(&mut rider), chain(&mut scythe));
    // Trojan helmet 118260 contains v_armet/v_l_weapon/v_r_weapon dummy boxes that must not render.
    let mut trojan = Model::load(
        &vfs,
        &db,
        &Look {
            body: 3,
            armor: 130300,
            head: 118260,
            stance: 410,
            right: Some(410439),
            left: Some(410439),
            mount: None,
        },
    )
    .unwrap();
    assert!(
        trojan
            .head
            .iter()
            .any(|sm| is_dummy(&sm.mesh.name.to_ascii_lowercase()))
    );
    let mut verts = Vec::new();
    let mut inds = Vec::new();
    let mut batches = Vec::new();
    trojan.clip(&vfs, &db, 100);
    trojan.build(
        &Pose {
            action: 100,
            frame: 0.0,
            facing_deg: 0.0,
            feet: Vec2::ZERO,
            lift: 0.0,
            ground: 0.0,
            scale: 0.75,
            r_weapon_scale: 1.0,
            upper: None,
            mount: None,
            mount_blend: None,
            body_tilt: None,
            mount_offset: None,
            fade: None,
        },
        &Graphics::default(),
        &mut verts,
        &mut inds,
        &mut batches,
    );
    // Body (1) + head v_body (1) + 2 weapons (2) = 4 meshes × 2 (shadow + lit) = 8 batches.
    assert_eq!(batches.len(), 8);
}

#[cfg(test)]
#[test]
fn npc_models_load_and_build() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    for look in [
        28, 29, 26, 39, 41, 113, 145, 2, 19, 10, 5000, 5001, 5002, 5003, 5004, 5005, 5007, 5101,
    ] {
        let mut npc = Model::npc(&vfs, &db, look).unwrap_or_else(|e| panic!("look {look}: {e}"));
        let mut verts = Vec::new();
        let mut inds = Vec::new();
        let mut batches = Vec::new();
        npc.build(
            &Pose {
                action: 100,
                frame: 0.0,
                facing_deg: 0.0,
                feet: Vec2::ZERO,
                lift: 0.0,
                ground: 0.0,
                scale: ROLE_SCALE,
                r_weapon_scale: 1.0,
                upper: None,
                mount: None,
                mount_blend: None,
                body_tilt: None,
                mount_offset: None,
                fade: None,
            },
            &Graphics::default(),
            &mut verts,
            &mut inds,
            &mut batches,
        );
        assert!(!batches.is_empty(), "look {look} drew no batches");
    }
}

#[cfg(test)]
#[test]
fn mounted_model_loads_and_builds() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    let mut model = Model::load(
        &vfs,
        &db,
        &Look {
            body: 3,
            armor: 130300,
            head: 118260,
            stance: 410,
            right: Some(410439),
            left: None,
            mount: Some(rules::gear::steed_mount_id(300172)),
        },
    )
    .unwrap();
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
    for item in data::get()
        .all_items()
        .filter(|i| rules::gear::is_steed(i.id))
    {
        let mount = rules::gear::steed_mount_id(item.id);
        assert!(
            db.mount.contains_key(&mount) || db.mount.contains_key(&(mount / 100 * 100)),
            "{}",
            item.name
        );
        assert!(db.mount_motion_path(mount, 713).is_some());
    }
    for lineage in 0..=data::MAX_LINEAGE {
        let mut rider = Model::load(
            &vfs,
            &db,
            &Look {
                body: 3,
                armor: 130300,
                head: 118260,
                stance: 410,
                right: Some(410439),
                left: None,
                mount: Some(801_0800 + lineage),
            },
        )
        .unwrap();
        assert!(!rider.mount.is_empty());
        let charge = rider.clip(&vfs, &db, 713).unwrap();
        let (mut start, mut end) = (vec![], vec![]);
        for track in charge
            .mount
            .iter()
            .chain(&charge.tracks)
            .chain(&charge.right)
        {
            track.pose(0.0, &mut start);
            track.pose(charge.frames as f32, &mut end);
            assert!(
                start
                    .iter()
                    .zip(&end)
                    .all(|(a, b)| a.abs_diff_eq(*b, 0.002)),
                "charge +{lineage}"
            );
        }
    }
    // Riders have no battle stand (300); the table has them sit idle.
    let tracks = |model: &mut Model, action| {
        let mut pose = Vec::new();
        model.clip(&vfs, &db, action).unwrap().tracks[0].pose(0.0, &mut pose);
        pose
    };
    assert_eq!(tracks(&mut model, 300), tracks(&mut model, 100));
    // Weapons ride in the pose the table lends them, not bare-handed.
    let mut idle = |stance, right| {
        let look = Look {
            body: 3,
            armor: 130300,
            head: 118260,
            stance,
            right,
            left: None,
            mount: Some(rules::gear::steed_mount_id(300172)),
        };
        tracks(&mut Model::load(&vfs, &db, &look).unwrap(), 100)
    };
    let (bare, sword, pole) = (idle(0, None), idle(410, Some(410439)), idle(611, None));
    assert!(bare != sword && bare != pole);
    for (id, pose) in [
        (560309, &pole),
        (615309, &pole),
        (616309, &pole),
        (601309, &sword),
    ] {
        assert!(idle(id / 1000, Some(id)) == *pose, "{id}");
    }
    let mut verts = Vec::new();
    let mut inds = Vec::new();
    let mut batches = Vec::new();
    model.build(
        &Pose {
            action: 100,
            frame: 0.0,
            facing_deg: 0.0,
            feet: Vec2::ZERO,
            lift: 0.0,
            ground: 0.0,
            scale: ROLE_SCALE,
            r_weapon_scale: 1.0,
            upper: None,
            mount: None,
            mount_blend: None,
            body_tilt: None,
            mount_offset: None,
            fade: None,
        },
        &Graphics::default(),
        &mut verts,
        &mut inds,
        &mut batches,
    );
    // Horse (1) + saddle (1) + body (1) + head (1) + right weapon (1) = 5 meshes × 2 (shadow + lit) = 10 batches.
    assert_eq!(batches.len(), 10);
}

#[cfg(test)]
#[test]
fn item_meshes_fill_their_box() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    assert!(
        ItemMesh::load(&vfs, &db, 610003).is_none(),
        "prayer beads show their icon"
    );
    assert!(
        ItemMesh::load(&vfs, &db, 111069).is_none(),
        "a helmet shows its icon"
    );
    assert!(
        ItemMesh::load(&vfs, &db, 1050000).is_none(),
        "arrows show their icon"
    );
    for id in [410003, 500003, 900003] {
        let mesh = ItemMesh::load(&vfs, &db, id).unwrap_or_else(|| panic!("no model for {id}"));
        let (mut verts, mut inds, mut batches) = (Vec::new(), Vec::new(), Vec::new());
        mesh.build(
            Vec2::ZERO,
            Vec2::new(40.0, 120.0),
            &Graphics::default(),
            &mut verts,
            &mut inds,
            &mut batches,
        );
        assert!(batches.iter().any(|b| b.count > 0), "{id} drew nothing");
    }
}

#[test]
fn shields_stand_upright() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    // In ItemMesh view space, z increases downward. These shields extend farther along -Y
    // than +Y in model space; with +Y mapped up (-z), max_z (bottom) exceeds |min_z| (top).
    for id in [900040, 900050, 900103, 900113, 900213, 900263] {
        let mesh = ItemMesh::load(&vfs, &db, id).unwrap();
        let (min_z, max_z) = mesh
            .places
            .iter()
            .flatten()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
        assert!(
            max_z > min_z.abs(),
            "shield {id} is upside down: min_z={min_z:.1}, max_z={max_z:.1}"
        );
    }
    // ThornShield's horns run along -X (lo.x = -77.3, hi.x = 52.9), so up stays +1.0.
    let thorn = ItemMesh::load(&vfs, &db, 900080).unwrap();
    let (min_z, max_z) = thorn
        .places
        .iter()
        .flatten()
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
        assert!(
        min_z.abs() > max_z,
        "ThornShield (900080) is upside down: min_z={min_z:.1}, max_z={max_z:.1}"
    );
}

#[test]
fn polearms_stand_upright() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    // These polearms extend farther below the grip (-Y, butt ≈ -125) than above (+Y, head);
    // with +Y mapped up (-z), max_z (bottom) exceeds |min_z| (top).
    for id in [510000, 530003, 540000, 560000, 562000, 580000] {
        let mesh = ItemMesh::load(&vfs, &db, id).unwrap();
        let (min_z, max_z) = mesh
            .places
            .iter()
            .flatten()
            .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
        assert!(
            max_z > min_z.abs(),
            "polearm {id} is upside down: min_z={min_z:.1}, max_z={max_z:.1}"
        );
    }
    // Scythes (511xxx) lie along X (lo.x ≈ -300, hi.x ≈ 100), so up stays +1.0.
    let scythe = ItemMesh::load(&vfs, &db, 511000).unwrap();
    let (min_z, max_z) = scythe
        .places
        .iter()
        .flatten()
        .fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
    assert!(
        min_z.abs() > max_z,
        "scythe (511000) is upside down: min_z={min_z:.1}, max_z={max_z:.1}"
    );
}

#[test]
fn alternating_strides_meet_at_the_boundary() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    for body in 1..=4 {
        let mut model = Model::load(
            &vfs,
            &db,
            &Look {
                body,
                armor: 130250,
                head: 0,
                stance: 0,
                right: None,
                left: None,
                mount: None,
            },
        )
        .unwrap();
        for action in [110, 111, 120, 121] {
            model.clip(&vfs, &db, action).unwrap();
            let a = model.clips[&action].as_ref().unwrap();
            let b = model.clips[&(action ^ 1)].as_ref().unwrap();
            let (mut end, mut start) = (vec![], vec![]);
            for (i, (l, r)) in a.tracks.iter().zip(&b.tracks).enumerate() {
                l.pose(a.frames as f32, &mut end);
                r.pose(0.0, &mut start);
                assert!(
                    end.iter()
                        .zip(&start)
                        .all(|(x, y)| x.abs_diff_eq(*y, 0.002)),
                    "body {body}, action {action}, track {i}"
                );
            }
        }
    }
}

#[cfg(test)]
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

#[cfg(test)]
#[test]
fn a_fade_eases_the_old_clip_out() {
    assert_eq!(fade_weight(0.0, FADE_MS), 1.0);
    assert_eq!(fade_weight(FADE_MS, FADE_MS), 0.0);
    assert!((fade_weight(FADE_MS / 2.0, FADE_MS) - 0.5).abs() < 1e-6);
    assert!(fade_weight(10.0, FADE_MS) > fade_weight(20.0, FADE_MS));
}

#[cfg(test)]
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
        let held = blend_grip(
            &joints,
            [&[Mat4::IDENTITY; 2], &from, &bones],
            grip,
            from[1] * grip,
            w,
        );
        assert!(held.abs_diff_eq(bones[1] * grip, 0.01));
    }
}

/// However far apart two motions are, no edge of a body fading between them, or casting on the
/// run, grows much longer than it is in either.
#[cfg(test)]
#[test]
fn bodies_stay_whole_between_motions() {
    let path = tq::client_dir();
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    let plain = Graphics {
        smoothing: 0,
        light: 0.0,
        rim: 0.0,
        ..Graphics::default()
    };
    let steed = Some(rules::gear::steed_mount_id(300172));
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
                body,
                armor: 130250,
                head: 0,
                stance,
                right: Some(right),
                left,
                mount,
            };
            let mut model = Model::load(&vfs, &db, &look).unwrap();
            model.ensure_air_jump_clip(&vfs, &db);
            for (from, to) in [(130, 100), (130, 120), (100, 130), (120, 100), (401, 120)] {
                let frames = model.frames(&vfs, &db, from) as f32;
                model.frames(&vfs, &db, to);
                let mut edges = |frame: f32, w: f32, way: &str| {
                    let from = (from, frame, w);
                    let pose = Pose {
                        action: to,
                        frame: 0.0,
                        facing_deg: 0.0,
                        feet: Vec2::ZERO,
                        lift: 0.0,
                        ground: 0.0,
                        scale: 1.0,
                        r_weapon_scale: 1.0,
                        upper: (way == "cast").then_some(UpperPose {
                            action: from.0,
                            frame,
                            weight: w,
                        }),
                        mount: None,
                        mount_blend: (way == "fade" && mount.is_some()).then_some(from),
                        body_tilt: None,
                        mount_offset: (way == "vault").then_some(MountOffset {
                            rider_blend: Some(from),
                            ..MountOffset::default()
                        }),
                        fade: (way == "fade").then_some(from),
                    };
                    let (mut verts, mut inds, mut batches) = (Vec::new(), Vec::new(), Vec::new());
                    model.build(&pose, &plain, &mut verts, &mut inds, &mut batches);
                    let lit = batches.iter().filter(|b| !b.shadow);
                    lit.flat_map(|b| {
                        inds[b.first as usize..(b.first + b.count) as usize]
                            .as_chunks::<3>()
                            .0
                    })
                    .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
                    .map(|(a, b)| {
                        let at = |i: u32| Vec3::from(verts[i as usize].pos);
                        at(a).distance(at(b))
                    })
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
