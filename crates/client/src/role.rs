use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3};
use tq::Vfs;
use tq::c3::{C3, Mesh, Motion};
use tq::dbc::{self, Part};

use crate::gfx::{Batch, Vertex};

pub const ROLE_SCALE: f32 = 0.75;
const TILT_DEG: f32 = -30.0;
const SHADOW_LIGHT: Vec3 = Vec3::new(-300.0, -300.0, -1000.0);

pub struct RoleDb {
    objects: HashMap<u64, String>,
    textures: HashMap<u64, String>,
    motions: HashMap<u64, String>,
    weapon_motions: HashMap<u64, String>,
    armor: HashMap<u32, Vec<Part>>,
    armet: HashMap<u32, Vec<Part>>,
    weapon: HashMap<u32, Vec<Part>>,
    /// `BodyMotionTrans.ini *Look`: a body without motions of its own borrows another's.
    motion_looks: HashMap<u32, u32>,
}

impl RoleDb {
    pub fn load(vfs: &Vfs) -> Result<Self> {
        let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));
        Ok(Self {
            objects: dbc::paths(&read("ini/3DObj.dbc")?, false)?,
            textures: dbc::paths(&read("ini/3DTexture.dbc")?, false)?,
            motions: dbc::paths(&read("ini/3dmotion.dbc")?, true)?,
            weapon_motions: vfs.read("ini/weaponmotion.dbc")
                .map(|data| dbc::paths(&data, true))
                .transpose()?
                .unwrap_or_default(),
            armor: dbc::parts(&read("ini/armor.dbc")?)?,
            armet: dbc::parts(&read("ini/armet.dbc")?)?,
            weapon: dbc::parts(&read("ini/weapon.dbc")?)?,
            motion_looks: vfs.read("ini/BodyMotionTrans.ini").map(|d| motion_looks(&d)).unwrap_or_default(),
        })
    }

    /// `C3DRoleDataX::GetBodyMotion`: the look's own motion, else its `BodyMotionTrans` look's.
    fn motion_path(&self, look: u32, stance: u32, action: u32) -> Option<&String> {
        let get = |look: u32| {
            let (l, s, a) = (look as u64, stance as u64, action as u64);
            self.motions
                .get(&(l * 10_000_000 + s * 10_000 + a))
                .or_else(|| self.motions.get(&(l * 1_000_000 + s * 1_000 + a)))
        };
        get(look).or_else(|| get(*self.motion_looks.get(&look)?))
    }

    // GetWeaponMotion uses the item and body, with 999 for a shared body and 9999 for a shared action.
    fn weapon_motion(
        &self,
        vfs: &Vfs,
        look: u32,
        id: Option<u32>,
        action: u32,
        partner: u32,
    ) -> Vec<Motion> {
        let Some(id) = id else { return Vec::new() };
        let body = (look % 1000) as u64 * 10_000;
        for id in [id, id / 10 * 10, id / 1000 * 1000] {
            let base = id as u64 * 10_000_000;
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
        Vec::new()
    }
}

/// Keys into the role tables; `head` is a helmet, or 119000 + a hair style.
pub struct Look {
    pub body: u32,
    pub armor: u32,
    pub head: u32,
    pub stance: u32,
    pub right: Option<u32>,
    pub left: Option<u32>,
}

struct SubMesh {
    mesh: Mesh,
    texture: Option<String>,
    own_motion: Option<Motion>,
}

pub struct Clip {
    pub frames: u32,
    tracks: Vec<Motion>,
    right: Vec<Motion>,
    left: Vec<Motion>,
}

pub struct Model {
    look: u32,
    stance: u32,
    armor: u32,
    right_id: Option<u32>,
    left_id: Option<u32>,
    body: Vec<SubMesh>,
    head: Vec<SubMesh>,
    right: Vec<SubMesh>,
    left: Vec<SubMesh>,
    clips: HashMap<u32, Option<Clip>>,
    dummies: HashMap<String, Mat4>,
    scratch: Vec<Mat4>,
}

impl Model {
    pub fn load(vfs: &Vfs, db: &RoleDb, look: &Look) -> Result<Self> {
        let parts = |table: &HashMap<u32, Vec<Part>>, key: u32| -> Result<Vec<SubMesh>> {
            let list = table
                .get(&key)
                .with_context(|| format!("no parts for {key}"))?;
            let mut out = Vec::new();
            for part in list {
                let Some(path) = db.objects.get(&(part.mesh as u64)) else {
                    continue;
                };
                let Some(bytes) = vfs.read(path) else {
                    continue;
                };
                let mut c3 = C3::parse(&bytes).with_context(|| format!("parse {path}"))?;
                let texture = db.textures.get(&(part.texture as u64)).cloned();
                let mut motions: Vec<Option<Motion>> = c3.motions.drain(..).map(Some).collect();
                for (i, mesh) in c3.meshes.into_iter().enumerate() {
                    let own_motion = motions.get_mut(i).and_then(Option::take);
                    out.push(SubMesh {
                        mesh,
                        texture: texture.clone(),
                        own_motion,
                    });
                }
            }
            Ok(out)
        };
        let body = parts(&db.armor, look.body * 1_000_000 + look.armor)
            .or_else(|_| parts(&db.armor, look.body * 1_000_000))?;
        let head = parts(&db.armet, look.body * 1_000_000 + look.head).unwrap_or_default();
        let held = |id: Option<u32>| {
            id.and_then(|w| parts(&db.weapon, w).or_else(|_| parts(&db.weapon, w / 10 * 10)).ok())
                .unwrap_or_default()
        };
        Ok(Self {
            look: look.body,
            stance: look.stance,
            armor: look.armor,
            right_id: look.right,
            left_id: look.left,
            body,
            head,
            right: held(look.right),
            left: held(look.left),
            clips: HashMap::new(),
            dummies: HashMap::new(),
            scratch: Vec::new(),
        })
    }

    pub fn look(&self) -> u32 {
        self.look
    }

    pub fn stance(&self) -> u32 {
        self.stance
    }

    pub fn glow_parts(&self) -> [(&'static str, Option<u32>); 3] {
        [
            ("body", (self.armor != 0).then_some(self.armor)),
            ("r_weapon", self.right_id),
            ("l_weapon", self.left_id),
        ]
    }

    pub fn part_matrix(&self, part: &str, dummy: Option<&str>) -> Mat4 {
        if let Some(d) = dummy
            && let Some(&m) = self.dummies.get(&format!("{part}:{d}")).or_else(|| self.dummies.get(d))
        {
            return m;
        }
        match part {
            "r_weapon" if self.stance == 500 => self.dummies.get("v_l_weapon").copied().unwrap_or(Mat4::IDENTITY),
            "r_weapon" => self.dummies.get("v_r_weapon").copied().unwrap_or(Mat4::IDENTITY),
            "l_weapon" => self.dummies.get("v_l_weapon").copied().unwrap_or(Mat4::IDENTITY),
            "armet" => self.dummies.get("v_armet").copied().unwrap_or(Mat4::IDENTITY),
            _ => Mat4::IDENTITY,
        }
    }

    pub fn clip(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> Option<&Clip> {
        let (look, stance) = (self.look, self.stance);
        self.clips
            .entry(action)
            .or_insert_with(|| {
                let partner = match action {
                    110 | 120 => action + 1,
                    111 | 121 => action - 1,
                    404..=409 => 401 + (action - 401) % 3,
                    _ => action,
                };
                let fallback = match stance {
                    400..=499 => 410,
                    // These weapons share the spear's body clips in 3dmotion.ini.
                    530 | 561 | 562 | 580 => 560,
                    673 => 610,
                    677 => 676,
                    611..=699 if self.right_id.is_some() && self.left_id.is_some() => 611,
                    741..=749 => 700,
                    _ => stance,
                };
                let c3 = [stance, fallback, 0].into_iter().find_map(|stance| {
                    [action, partner].into_iter().find_map(|action| {
                        let path = db.motion_path(look, stance, action)?;
                        C3::parse(&vfs.read(path)?).ok()
                    })
                })?;
                let frames = c3.motions.iter().map(|m| m.frames).max()?.max(1);
                let weapon = |id| {
                    if matches!(action, 300 | 401..=409) {
                        db.weapon_motion(vfs, look, id, action, partner)
                    } else {
                        Vec::new()
                    }
                };
                Some(Clip {
                    frames,
                    tracks: c3.motions,
                    right: weapon(self.right_id),
                    left: weapon(self.left_id),
                })
            })
            .as_ref()
    }

    pub fn frames(&mut self, vfs: &Vfs, db: &RoleDb, action: u32) -> u32 {
        self.clip(vfs, db, action).map_or(1, |c| c.frames)
    }

    pub fn bow_grip(&self, pose: &Pose) -> Option<Vec2> {
        let i = self.body.iter().position(|sm| sm.mesh.name.eq_ignore_ascii_case("v_l_weapon"))?;
        let clip = self.clips.get(&pose.action).and_then(Option::as_ref);
        let stand = self.clips.get(&100).and_then(Option::as_ref);
        let grip = dummy_matrix(&self.body[i], clip, stand, i, pose.frame, &mut Vec::new());
        let q = pose.view().transform_point3(grip.transform_point3(Vec3::ZERO));
        Some(pose.feet - Vec2::new(0.0, pose.lift) + Vec2::new(q.x, q.z) * pose.scale)
    }

    /// Skins the model at `frame` of `action` into world-pixel vertices around `feet`.
    pub fn build(
        &mut self,
        pose: &Pose,
        out: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
        batches: &mut Vec<Batch>,
    ) {
        let view = pose.view();
        let light =
            Mat4::from_rotation_z(-pose.facing_deg.to_radians()).transform_point3(SHADOW_LIGHT);
        let clip = self.clips.get(&pose.action).and_then(Option::as_ref);
        let mut scratch = std::mem::take(&mut self.scratch);

        let stand = self.clips.get(&100).and_then(Option::as_ref);
        let mut dummies: HashMap<String, Mat4> = HashMap::new();
        for (i, sm) in self.body.iter().enumerate() {
            let name = sm.mesh.name.to_ascii_lowercase();
            if name.starts_with("v_") && name != "v_body" {
                dummies.insert(name, dummy_matrix(sm, clip, stand, i, pose.frame, &mut scratch));
            }
        }

        let mut groups: Vec<(&SubMesh, Option<&Motion>, Mat4)> = Vec::new();
        for (i, sm) in self.body.iter().enumerate() {
            let name = sm.mesh.name.to_ascii_lowercase();
            if !(name.starts_with("v_") && name != "v_body") {
                groups.push((
                    sm,
                    clip.and_then(|c| c.tracks.get(i))
                        .or(sm.own_motion.as_ref()),
                    Mat4::IDENTITY,
                ));
            }
        }
        let armet = dummies.get("v_armet").copied().unwrap_or(Mat4::IDENTITY);
        groups.extend(
            self.head
                .iter()
                .map(|sm| (sm, sm.own_motion.as_ref(), armet)),
        );
        let left = dummies.get("v_l_weapon").copied().unwrap_or(Mat4::IDENTITY);
        let right = dummies.get("v_r_weapon").copied().unwrap_or(Mat4::IDENTITY);
        let hand = if self.stance == 500 { left } else { right };
        let weapons = [
            ("l_weapon", &self.left, left, clip.map(|c| &c.left)),
            ("r_weapon", &self.right, hand, clip.map(|c| &c.right)),
        ];
        for (part, list, root, tracks) in weapons {
            for (i, sm) in list.iter().enumerate() {
                let motion = tracks.and_then(|tracks| tracks.get(i)).or(sm.own_motion.as_ref());
                groups.push((sm, motion, root));
                let name = sm.mesh.name.to_ascii_lowercase();
                if name.starts_with("v_") {
                    sample(motion, pose.frame, &mut scratch);
                    let m = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
                    dummies.insert(format!("{part}:{name}"), root * m * sm.mesh.initial);
                }
            }
        }
        self.dummies = dummies;

        for (shadow, (sm, motion, parent)) in [true, false]
            .into_iter()
            .flat_map(|s| groups.iter().map(move |g| (s, g)))
        {
            let Some(texture) = &sm.texture else { continue };
            sample(*motion, pose.frame, &mut scratch);
            let base = out.len() as u32;
            for v in &sm.mesh.vertices {
                let bone = |b: u32| {
                    scratch.get(b as usize).copied().unwrap_or(Mat4::IDENTITY) * sm.mesh.initial
                };
                let mut p = bone(v.bones[0]).transform_point3(v.pos) * v.weights[0];
                if v.weights[1] > 0.0 {
                    p += bone(v.bones[1]).transform_point3(v.pos) * v.weights[1];
                }
                let mut world = parent.transform_point3(p);
                if shadow {
                    world.z -= (pose.lift - pose.ground) / pose.scale;
                    let s = -light.z / (world.z - light.z).max(1.0);
                    let q = light + (world - light) * s;
                    world = Vec3::new(q.x, q.y, 0.0);
                }
                let q = view.transform_point3(world);
                let lift = if shadow { pose.ground } else { pose.lift };
                out.push(Vertex {
                    pos: [
                        pose.feet.x + q.x * pose.scale,
                        pose.feet.y - lift + q.z * pose.scale,
                        q.y,
                    ],
                    uv: [v.uv.x, v.uv.y],
                    color: [1.0; 4],
                });
            }
            let first = indices.len() as u32;
            indices.extend(sm.mesh.indices.iter().map(|&i| base + i as u32));
            batches.push(Batch {
                texture: texture.clone(),
                first,
                opaque: if shadow {
                    sm.mesh.indices.len()
                } else {
                    sm.mesh.opaque_indices
                } as u32,
                count: sm.mesh.indices.len() as u32,
                shadow,
            });
        }
        self.scratch = scratch;
    }
}

fn motion_looks(data: &[u8]) -> HashMap<u32, u32> {
    let text: String = data.iter().map(|&b| b as char).collect();
    text.lines()
        .skip_while(|l| !l.starts_with("*Look"))
        .skip(1)
        .take_while(|l| !l.starts_with('*'))
        .filter_map(|l| {
            let mut it = l.split_whitespace().map(|n| n.parse().ok());
            Some((it.next()??, it.next()??))
        })
        .collect()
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
    let track = clip.and_then(|c| c.tracks.get(index)).or(mesh.own_motion.as_ref());
    sample(track, frame, scratch);
    let mut matrix = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
    // A skewed hand keeps its place and holds the stand's turn.
    if track.is_some_and(|t| t.skewed)
        && let Some(still) = stand.and_then(|c| c.tracks.get(index))
    {
        still.pose(0.0, scratch);
        let turn = scratch.first().copied().unwrap_or(Mat4::IDENTITY);
        matrix = Mat4 { w_axis: matrix.w_axis, ..turn };
    }
    matrix * mesh.mesh.initial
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
}

impl Pose {
    fn view(&self) -> Mat4 {
        Mat4::from_rotation_x(TILT_DEG.to_radians()) * Mat4::from_rotation_z(self.facing_deg.to_radians())
    }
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

#[cfg(test)]
#[test]
fn melee_clips_stay_in_the_equipped_stance() {
    let path = std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join("Developer/co-clients/win/5939");
    if !path.join("c3.wdf").exists() {
        return;
    }
    let vfs = Vfs::open(&path).unwrap();
    let db = RoleDb::load(&vfs).unwrap();
    for id in [530309, 560309, 561309, 580309] {
        let mut model = Model::load(&vfs, &db, &Look {
            body: 3,
            armor: 130250,
            head: 0,
            stance: id / 1000,
            right: Some(id),
            left: None,
        }).unwrap();
        assert_eq!(
            [401, 402, 403, 404].map(|a| model.frames(&vfs, &db, a)),
            [31, 41, 36, 31],
            "{id}",
        );
        assert!(!model.clip(&vfs, &db, 401).unwrap().right.is_empty(), "{id}");
    }
    let mut model = Model::load(&vfs, &db, &Look {
        body: 3,
        armor: 130250,
        head: 0,
        stance: 673,
        right: Some(610309),
        left: Some(610309),
    }).unwrap();
    assert_eq!([401, 402, 403, 404].map(|a| model.frames(&vfs, &db, a)), [15; 4]);
}
