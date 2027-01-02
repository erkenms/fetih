use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use glam::{Mat4, Vec2, Vec3};
use rules::skill::{self, VORTEX_SPREAD};
use tq::Vfs;
use tq::c3::C3;
use tq::dbc::{self, EffectDef, EffectPart};

use crate::gfx::{Blend, Frame, Gfx, Vertex, tinted};

const TILT_DEG: f32 = -30.0;
/// A bullet's streak (`int_fir_ass`): two sheets crossed, which from their end look like a star.
/// It is drawn flat to the viewer instead, so its nose always shows the way.
const BULLET: u32 = 15919;
const BULLET_HALF: Vec2 = Vec2::new(40.0, 20.0);

/// Stands the heart of flowers up, which the original laid on the ground, for a picture of ours
/// painted as the game sees it: 3 wide to 2 high, the middle of its foot 0.53 down.
fn stand(verts: &mut Vec<Vertex>, tris: &mut Vec<u32>) {
    let (Some(&first), Some(far)) = (
        verts.first(),
        verts
            .iter()
            .min_by(|a, b| a.pos[1].total_cmp(&b.pos[1]))
            .copied(),
    ) else {
        return;
    };
    let near = verts
        .iter()
        .max_by(|a, b| a.pos[1].total_cmp(&b.pos[1]))
        .unwrap();
    let (left, right) = (verts.iter()).fold((f32::MAX, f32::MIN), |(l, r), v| {
        (l.min(v.pos[0]), r.max(v.pos[0]))
    });
    let wide = right - left;
    // How its depth grows down the ground it lay on. Standing, it leans two thirds as much.
    let slope = (near.pos[2] - far.pos[2]) / (near.pos[1] - far.pos[1]);
    let (x, y) = (
        (left + right) / 2.0 - 0.018 * wide,
        (near.pos[1] + far.pos[1]) / 2.0 + 0.035 * wide,
    );
    let z = far.pos[2] + slope * (y - far.pos[1]);
    verts.clear();
    for [u, v] in [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]] {
        let down = (v - 0.53) * 0.669 * wide;
        verts.push(Vertex {
            pos: [
                x + (u - 0.5) * 1.004 * wide,
                y + down,
                z + slope * (0.66 * down + 0.07 * wide),
            ],
            uv: [u, v],
            ..first
        });
    }
    *tris = vec![0, 1, 2, 0, 2, 3];
}

/// The heart of flowers under the LoveStone, and the water and the drops that the original laid on
/// it.
const POOL: &str = "c3/effect/lifestone/wave/1.dds";
const POOL_WAVES: &str = "c3/effect/lifestone/wave/2.dds";
const POOL_FOUNTAIN: &str = "c3/effect/lifestone/fountain/";

struct RoleEffect {
    name: String,
    scale: Vec3,
    attach: Option<(String, String)>,
}

#[derive(Clone, Default)]
pub struct ArrowArt {
    pub model: String,
    pub trail: Option<String>,
    pub sound: Option<String>,
    pub target_effect: Option<String>,
    /// What turns its nose to where a role's face is, in degrees.
    pub turn: f32,
    /// A pistol's last round.
    pub bright: bool,
}

/// The textures with painted words, and ours for them in each language.
const WORDS: [(&str, [&str; 2]); 9] = [
    (
        "c3/effect/other/forceletter/1.dds",
        [
            "art/word_critical_glow_en.png",
            "art/word_critical_glow_tr.png",
        ],
    ),
    (
        "c3/effect/other/forceletter/2.dds",
        ["art/word_critical_en.png", "art/word_critical_tr.png"],
    ),
    (
        "c3/effect/other/shieldblock/3.dds",
        ["art/word_block_en.png", "art/word_block_tr.png"],
    ),
    (
        "c3/effect/other/shieldblock/4.dds",
        ["art/word_block_edge_en.png", "art/word_block_edge_tr.png"],
    ),
    (
        "c3/effect/skill/poisonmiss/1.dds",
        ["art/word_miss_en.png", "art/word_miss_tr.png"],
    ),
    (
        "c3/effect/upequipwin/1.dds",
        ["art/word_success_en.png", "art/word_success_tr.png"],
    ),
    (
        "c3/effect/cool/1.dds",
        ["art/word_cool_en.png", "art/word_cool_tr.png"],
    ),
    (
        "c3/effect/other/autorun/1.dds",
        ["art/word_path_going_en.png", "art/word_path_going_tr.png"],
    ),
    (
        "c3/effect/other/autorun_end/1.dds",
        ["art/word_path_there_en.png", "art/word_path_there_tr.png"],
    ),
];

fn worded(texture: &str) -> &str {
    let ours = WORDS
        .iter()
        .find(|(old, _)| old.eq_ignore_ascii_case(texture));
    ours.map_or(texture, |(_, [en, tr])| match data::lang() {
        data::Lang::En => en,
        data::Lang::Tr => tr,
    })
}

struct Scratch {
    cache: HashMap<u32, Option<C3>>,
    /// Those read ahead and not asked for yet.
    ready: Arc<Mutex<HashMap<u32, Option<C3>>>>,
    vortex_ptcls: HashMap<(u32, u32), Vec<tq::c3::Ptcl>>,
    /// Tight non-empty cell quads `[x0, y0, x1, y1, u0, v0, u1, v1]` keyed by `(texture, row, mode)`:
    /// `x0..x1` along `right`, `y0..y1` along `up` (each in `[-1, 1]`), `u0..u1, v0..v1` in `[0, 1]`.
    cell_bounds: HashMap<(u32, u32, u8), Vec<[f32; 8]>>,
    bones: Vec<Mat4>,
    verts: Vec<Vertex>,
    tris: Vec<u32>,
}

pub struct EffectDb {
    defs: Arc<HashMap<String, EffectDef>>,
    objects: Arc<HashMap<u64, String>>,
    textures: dbc::PathTable,
    arrows: HashMap<(u32, u32), ArrowArt>,
    /// `3DFlyingObjEx.ini`: Cross Saber weapon look -> spinning simple object models.
    cross_swords: HashMap<u32, Vec<String>>,
    /// `Action3DEffect.ini`, `Action3DEffect1.ini`, `Action3DEffect2.ini`, with `EffectPartPhy.ini` resolved.
    role_tables: Arc<[HashMap<u64, RoleEffect>; 3]>,
    scratch: Scratch,
}

impl EffectDb {
    pub fn load(vfs: &Vfs) -> Result<Self> {
        let mut defs = if let Some(d) = vfs.read("ini/3DEffect.dbc") {
            dbc::effects(&d)?
        } else {
            let d = vfs
                .read("ini/3DEffect.ini")
                .context("no 3DEffect.dbc or .ini")?;
            dbc::effects_ini(&d)
        };
        let mut objects = if let Some(d) = vfs.read("ini/3DEffectobj.dbc") {
            dbc::paths(&d, false)?
        } else {
            let d = vfs
                .read("ini/3DEffectObj.ini")
                .context("no 3DEffectobj.dbc or .ini")?;
            ini_paths(&d)
        };
        let textures = dbc::PathTable::parse(
            vfs.read("ini/3DTexture.dbc").context("no 3DTexture.dbc")?,
            false,
        )?;
        let part_phy = vfs
            .read("ini/EffectPartPhy.ini")
            .map(|d| parse_part_phy(&d))
            .unwrap_or_default();
        let role_tables = [
            "ini/Action3DEffect.ini",
            "ini/Action3DEffect1.ini",
            "ini/Action3DEffect2.ini",
        ]
        .map(|p| {
            vfs.read(p)
                .map(|d| parse_role_effects(&d, &part_phy))
                .unwrap_or_default()
        });
        let flying = vfs
            .read("ini/3DFlyingObj.ini")
            .map(|d| tq::ini(&d))
            .unwrap_or_default();
        let flying_ex = vfs
            .read("ini/3DFlyingObjEx.ini")
            .map(|d| tq::ini(&d))
            .unwrap_or_default();
        let simple = vfs
            .read("ini/3DSimpleObj.dbc")
            .map(|d| dbc::simple_parts(&d))
            .transpose()?;
        let simple_ini = vfs
            .read("ini/3DSimpleObj.ini")
            .map(|d| tq::ini(&d))
            .unwrap_or_default();
        let meshes = vfs
            .read("ini/3DObj.dbc")
            .and_then(|d| dbc::PathTable::parse(d, false).ok())
            .unwrap_or_default();
        let mut simple_model = |raw_id: u64| -> Option<String> {
            let id = raw_id as u32;
            let model = format!("simpleobj{id}");
            if !defs.contains_key(&model) {
                let entries = simple
                    .as_ref()
                    .and_then(|table| table.get(&id))
                    .cloned()
                    .or_else(|| {
                        let section = simple_ini.get(&format!("ObjIDType{id}"))?;
                        let amount = section.get("partamount")?.parse::<usize>().ok()?;
                        Some(
                            (0..amount)
                                .filter_map(|i| {
                                    Some(dbc::Part {
                                        mesh: section.get(&format!("part{i}"))?.parse().ok()?,
                                        texture: section
                                            .get(&format!("texture{i}"))?
                                            .parse()
                                            .ok()?,
                                    })
                                })
                                .collect(),
                        )
                    })?;
                let parts: Vec<_> =
                    entries
                        .into_iter()
                        .filter_map(|part| {
                            let (effect, texture) = (part.mesh, part.texture);
                            let path = meshes.get(&u64::from(effect)).map(str::to_owned).or_else(
                                || {
                                    let fallback = format!("c3/mesh/{raw_id}.c3");
                                    vfs.read(&fallback).map(|_| fallback)
                                },
                            )?;
                            objects.insert(u64::from(effect), path);
                            Some(EffectPart {
                                effect,
                                texture,
                                scale: 1.0,
                                asb: 5,
                                adb: 6,
                            })
                        })
                        .collect();
                if parts.is_empty() {
                    return None;
                }
                defs.insert(
                    model.clone(),
                    EffectDef {
                        frame_interval: 33,
                        loop_interval: 0,
                        offset: [0.0; 3],
                        parts,
                    },
                );
            }
            Some(model)
        };
        let cross_swords: HashMap<u32, Vec<String>> = flying_ex
            .into_iter()
            .filter_map(|(key, fields)| {
                let weapon = key.split_once('.')?.0.parse::<u32>().ok()?;
                let amount = fields.get("amount")?.parse::<usize>().ok()?;
                let models: Vec<_> = (0..amount)
                    .filter_map(|i| fields.get(&format!("simpleobjid{i}"))?.parse::<u64>().ok())
                    .filter_map(&mut simple_model)
                    .collect();
                (!models.is_empty()).then_some((weapon, models))
            })
            .collect();
        let arrows = flying
            .into_iter()
            .filter_map(|(key, fields)| {
                let (bow, ammo) = key.split_once('.')?;
                let key = (bow.parse().ok()?, ammo.parse().ok()?);
                let id = fields.get("simpleobjid")?.parse::<u64>().ok()?;
                let model = simple_model(id)?;
                let value = |key| {
                    fields
                        .get(key)
                        .filter(|v| !v.eq_ignore_ascii_case("NULL"))
                        .cloned()
                };
                Some((
                    key,
                    ArrowArt {
                        model,
                        trail: value("effectindex"),
                        sound: value("flyingsound").map(|name| format!("sound/{name}.wav")),
                        target_effect: value("targeteffect"),
                        turn: 0.0,
                        bright: false,
                    },
                ))
            })
            .collect();
        for (name, dust) in [
            ("ia_cast", 18257),
            ("ia_cir", 18245),
            ("rab_est_att", 15990),
            ("rab_est_att", 15991),
        ] {
            if let Some(effect) = defs.get_mut(name) {
                effect.parts.retain(|part| part.effect != dust);
            }
        }
        Ok(Self {
            defs: Arc::new(defs),
            objects: Arc::new(objects),
            textures,
            arrows,
            cross_swords,
            role_tables: Arc::new(role_tables),
            scratch: Scratch {
                ready: Arc::default(),
                cache: HashMap::new(),
                vortex_ptcls: HashMap::new(),
                cell_bounds: HashMap::new(),
                bones: Vec::new(),
                verts: Vec::new(),
                tris: Vec::new(),
            },
        })
    }

    /// The models and the pictures that effect `name` is drawn with.
    #[cfg(target_arch = "wasm32")]
    pub fn files(&self, name: &str) -> impl Iterator<Item = &str> {
        let parts = def_of(&self.defs, name).map_or(&[][..], |def| &def.parts);
        parts.iter().flat_map(|part| {
            let model = self.objects.get(&part.effect.into()).map(String::as_str);
            [model, self.textures.get(&part.texture.into())]
                .into_iter()
                .flatten()
        })
    }

    /// What `bow` shoots of `ammo`, or throws of itself (`[613999.999999]`, any knife).
    pub fn arrow(&self, bow: u32, ammo: u32) -> ArrowArt {
        let mut art = [
            (bow, ammo),
            (bow / 1000 * 1000 + 999, 999999),
            (999999, ammo),
            (999999, 1050000),
        ]
        .into_iter()
        .find_map(|key| self.arrows.get(&key).cloned())
        .unwrap_or_default();
        if art.target_effect.is_none()
            && let Some(fallback) = self.arrows.get(&(bow / 1000 * 1000 + 999, 999999))
        {
            art.target_effect = fallback.target_effect.clone();
        }
        art
    }

    /// Spinning Cross Saber models thrown by Fatal Cross (`3DFlyingObjEx.ini`).
    pub fn cross_swords(&self, weapon: u32) -> &[String] {
        [weapon, weapon / 10 * 10, 614010]
            .into_iter()
            .find_map(|id| self.cross_swords.get(&id).map(Vec::as_slice))
            .unwrap_or(&[])
    }

    /// Draws effects attached to an equipped item in `Action3DEffect*.ini` (`GetRolePart3DEffectInfo`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_role_effects(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        (look, action, item_id): (u32, u32, u32),
        part: &str,
        parent: impl Fn(&str, Option<&str>) -> Mat4,
        facing_deg: f32,
        origin: Vec2,
        role_scale: f32,
        depth: Option<f32>,
        now: f64,
    ) {
        for eff in worn_effects(&self.role_tables, (look, action, item_id)) {
            let (p, dummy) = match &eff.attach {
                Some((p, d)) => (p.as_str(), Some(d.as_str())),
                None => (part, None),
            };
            draw_parts(
                &self.defs,
                &self.objects,
                &self.textures,
                &mut self.scratch,
                vfs,
                gfx,
                f,
                &eff.name,
                eff.scale,
                parent(p, dummy),
                facing_deg,
                origin,
                role_scale,
                depth,
                now,
                true,
                0.0,
                1.0,
            );
        }
    }

    /// What reads the models of effects on other threads.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn reader(&self, vfs: &Arc<Vfs>) -> Reader {
        Reader {
            vfs: Arc::clone(vfs),
            defs: Arc::clone(&self.defs),
            objects: Arc::clone(&self.objects),
            role_tables: Arc::clone(&self.role_tables),
            ready: Arc::clone(&self.scratch.ready),
            known: Arc::new(Mutex::new(self.scratch.cache.keys().copied().collect())),
        }
    }

    /// The texture of an effect's first part.
    pub fn texture(&self, name: &str) -> Option<&str> {
        let part = def_of(&self.defs, name)?.parts.first()?;
        self.textures.get(&(part.texture as u64))
    }

    pub fn prepare(&self, gfx: &mut Gfx, name: &str) {
        if let Some(def) = def_of(&self.defs, name) {
            for part in &def.parts {
                if let Some(tex) = self.textures.get(&u64::from(part.texture)) {
                    gfx.texture_size(worded(tex));
                }
            }
        }
    }

    pub fn draw(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        pos: Vec2,
        depth: Option<f32>,
        now: f64,
    ) {
        self.draw_attached(
            vfs,
            gfx,
            f,
            name,
            Vec3::ONE,
            Mat4::IDENTITY,
            0.0,
            pos,
            1.0,
            depth,
            now,
        );
    }

    /// The length of one loop of `name` in milliseconds.
    pub fn period(&mut self, vfs: &Vfs, name: &str) -> Option<f64> {
        let def = def_of(&self.defs, name)?;
        let interval = def.frame_interval.max(1) as f64;
        let loop_gap = def.loop_interval as f64;
        let mut active_ms = 0.0f64;
        for part in &def.parts {
            let Some(c3) = model(
                &mut self.scratch.cache,
                &self.scratch.ready,
                &self.objects,
                vfs,
                part.effect,
            ) else {
                continue;
            };
            active_ms = active_ms.max(c3.frames() as f64 * interval);
        }
        (active_ms > 0.0).then_some(active_ms + loop_gap)
    }

    /// Screen-space `(dx, dy)` translation of `name`'s first mesh part at `age` ms.
    pub fn first_part_offset(&mut self, vfs: &Vfs, name: &str, age: f64) -> Option<Vec2> {
        let def = def_of(&self.defs, name)?;
        let interval = def.frame_interval.max(1) as f64;
        let part = def.parts.first()?;
        let c3 = model(
            &mut self.scratch.cache,
            &self.scratch.ready,
            &self.objects,
            vfs,
            part.effect,
        )?;
        let motion = c3.motions.first()?;
        let frame = (age / interval).max(0.0) as f32;
        let mut pose = Vec::new();
        motion.pose(frame, &mut pose);
        let p = Mat4::from_rotation_x(TILT_DEG.to_radians())
            .transform_point3(pose.first()?.w_axis.truncate());
        Some(Vec2::new(p.x + def.offset[0], -p.y + def.offset[1]))
    }

    pub fn draw_screen(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        center: Vec2,
        scale: f32,
        age: f64,
        repeat: bool,
    ) {
        self.draw_parts(
            vfs,
            gfx,
            f,
            name,
            Vec3::ONE,
            Mat4::IDENTITY,
            0.0,
            center,
            scale,
            None,
            age,
            repeat,
            0.0,
            1.0,
        );
    }

    /// Plays an effect once from `age` 0, as `CRole::AddEffect` does.
    pub fn draw_once(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        pos: Vec2,
        facing_deg: f32,
        depth: Option<f32>,
        age: f64,
        fade_ms: f64,
        wide: f32,
    ) {
        if name.eq_ignore_ascii_case("cyclonehandattack") {
            self.draw_vortex(vfs, gfx, f, pos, facing_deg, depth, age, fade_ms);
            return;
        }
        if name.eq_ignore_ascii_case("blo_sic_lig") {
            let cut = skill::blades(skill::REAP, 0, 0).map_or(0.0, |blades| blades.ms());
            let toward = (90.0 - facing_deg).to_radians();
            let tip = |age| skill::whirl_tip(toward, age);
            self.draw_whirl(gfx, f, tip, (cut, 1.0, None, 1.0), pos, depth, age);
            return;
        }
        // Dragon Whirl's rings lie over each other and would hide the hero.
        let strength = if name == "zhtx_attack" { 0.65 } else { 1.0 };
        self.draw_parts(
            vfs,
            gfx,
            f,
            name,
            Vec3::ONE,
            Mat4::from_scale(Vec3::new(wide, wide, 1.0)),
            facing_deg,
            pos,
            1.0,
            depth,
            age,
            false,
            fade_ms,
            strength,
        );
    }

    /// The turn of a hero at `pos` with a dagger in each hand, each blade's light of its own; one
    /// alone goes round further, with one long light.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_twirl(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        pos: Vec2,
        facing_deg: f32,
        depth: f32,
        age: f64,
        lights: [Option<[f32; 3]>; 2],
    ) {
        let size = skill::TWIRL_REACH as f32 / skill::WHIRL_REACH as f32;
        let alone = lights.iter().flatten().count() == 1;
        let longer = if alone { 2.4 } else { 1.0 };
        for (side, light) in [0.0, 180.0].into_iter().zip(lights) {
            let Some(light) = light else { continue };
            let tip = |age| {
                let turned = facing_deg + side + skill::twirled(age) * 360.0;
                let way = Vec2::from_angle(-turned.to_radians());
                way * skill::TWIRL_REACH as f32 * skill::CELL
            };
            let kind = (skill::TWIRL_MS, size, Some(light), longer);
            self.draw_whirl(gfx, f, tip, kind, pos, Some(depth), age);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_attached(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        part_scale: Vec3,
        parent: Mat4,
        facing_deg: f32,
        origin: Vec2,
        role_scale: f32,
        depth: Option<f32>,
        now: f64,
    ) {
        self.draw_parts(
            vfs, gfx, f, name, part_scale, parent, facing_deg, origin, role_scale, depth, now,
            true, 0.0, 1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_vortex(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        origin: Vec2,
        facing_deg: f32,
        depth: Option<f32>,
        age: f64,
        fade_ms: f64,
    ) {
        let Some(def) = self.defs.get("cyclonehandattack") else {
            return;
        };
        let interval = def.frame_interval.max(1) as f64;
        let off = Vec2::new(def.offset[0], def.offset[1]);
        let tilt = Mat4::from_rotation_x(TILT_DEG.to_radians());
        let ways: [(f64, Mat4); skill::SHURIKENS.ways.len()] = std::array::from_fn(|i| {
            let (way, leaves) = skill::SHURIKENS.ways[i];
            let t = age - f64::from(leaves - VORTEX_ONE.1) * skill::BLADE_FRAME_MS;
            let view = tilt * Mat4::from_rotation_z((facing_deg - way - VORTEX_ONE.0).to_radians());
            (t, view)
        });
        let fit = vortex_fit();
        let one_dir = Vec2::from_angle(VORTEX_ONE.0.to_radians());
        let perp = one_dir.perp();

        let Scratch {
            cache,
            ready,
            vortex_ptcls,
            cell_bounds,
            verts,
            tris,
            ..
        } = &mut self.scratch;

        // One shuriken of the art stands for all, each as its own way and moment have it.
        for part in &def.parts {
            let Some(tex) = self.textures.get(&(part.texture as u64)) else {
                continue;
            };
            let tex = worded(tex);
            gfx.texture_size(tex);
            let Some(c3) = model(cache, ready, &self.objects, vfs, part.effect) else {
                continue;
            };
            let active_ms = c3.frames() as f64 * interval;
            if !ways.iter().any(|&(t, _)| t >= 0.0 && t < active_ms) {
                continue;
            }
            let (red, green) = (f32::from(part.asb), f32::from(part.adb));
            let scale = if part.scale > 0.0 { part.scale } else { 1.0 };
            let ptcls = vortex_ptcls
                .entry((part.effect, scale.to_bits()))
                .or_insert_with(|| filter_vortex_ptcls(&c3.ptcls, fit, scale, one_dir, perp));

            for ptcl in ptcls {
                if ptcl.frames.is_empty() {
                    continue;
                }
                let row = ptcl.row.max(1);
                let cells = row * row;
                let bounds =
                    tight_cells(cell_bounds, vfs, part.texture, tex, row, part.asb, part.adb);
                verts.clear();
                tris.clear();
                for &(t, view) in &ways {
                    if t < 0.0 || t >= active_ms {
                        continue;
                    }
                    let frame = (t / interval) as f32;
                    let pf = &ptcl.frames[(frame as usize) % ptcl.frames.len()];
                    if pf.is_empty() {
                        continue;
                    }
                    let opacity = if fade_ms > 0.0 {
                        let x = (t.min(active_ms - t) / fade_ms).min(1.0) as f32;
                        x * x * (3.0 - 2.0 * x)
                    } else {
                        1.0
                    };
                    // Their file cuts them off at full strength.
                    let way_opacity = opacity * (1.0 - crate::smoothstep(20.0, 22.0, frame));
                    if way_opacity <= 0.002 {
                        continue;
                    }
                    let frac = frame.fract();
                    for pt in pf {
                        let mut p = pt.pos + pt.dpos * frac;
                        let flat = p.truncate();
                        let mut len = flat.length();
                        if one_dir.dot(flat) < 0.96 * len {
                            continue;
                        }
                        if part.effect == VORTEX_SHURIKENS && len > 0.0 {
                            let push = 50.0 * VORTEX_SPREAD * frac;
                            let dir = flat / len;
                            p.x += dir.x * push;
                            p.y += dir.y * push;
                            len += push;
                        }
                        let alpha = way_opacity * (1.0 - crate::smoothstep(760.0, 920.0, len));
                        if alpha <= 0.002 {
                            continue;
                        }
                        let pt_age = pt.age + pt.dage * frac;
                        let cell = ((pt_age * cells as f32).max(0.0) as u32).min(cells - 1);
                        let [x0, y0, x1, y1, u0, v0, u1, v1] = bounds[cell as usize];
                        if x0 >= x1 {
                            continue;
                        }
                        let color = [red, green, 1.0, alpha];
                        let q = view.transform_point3(p);
                        let up = if ptcl.along && pt.way != Vec3::ZERO {
                            let way = view.transform_vector3(pt.way).normalize_or_zero();
                            if way != Vec3::ZERO {
                                Vec2::new(way.x, way.z)
                            } else {
                                Vec2::NEG_Y
                            }
                        } else {
                            Vec2::NEG_Y
                        };
                        let cx = origin.x + q.x + off.x;
                        let cy = origin.y + q.z + off.y;
                        let half = (pt.size + pt.dsize * frac) * 0.5;
                        let z = q.y;
                        let base = verts.len() as u32;
                        let (up, right) = (up * half, up.perp() * half);
                        let (u_top, u_bot) = (up * y0, up * y1);
                        let (r_left, r_right) = (right * x0, right * x1);
                        let corner = |at: Vec2, uv| Vertex {
                            pos: [cx + at.x, cy + at.y, z],
                            uv,
                            color,
                        };
                        verts.extend([
                            corner(u_top + r_left, [u0, v0]),
                            corner(u_top + r_right, [u1, v0]),
                            corner(u_bot + r_right, [u1, v1]),
                            corner(u_bot + r_left, [u0, v1]),
                        ]);
                        tris.extend([0, 1, 2, 0, 2, 3].map(|j| base + j));
                    }
                }
                f.effect(tex, Blend::Raw, false, depth, verts, tris);
            }
        }
    }

    /// The light of Bloody Scythe, `size` times its own, bent along the way the `tip` of a blade
    /// that cuts for `cut` ms has just gone.
    #[allow(clippy::too_many_arguments)]
    fn draw_whirl(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        tip: impl Fn(f64) -> Vec2,
        (cut, size, light, longer): (f64, f32, Option<[f32; 3]>, f64),
        origin: Vec2,
        depth: Option<f32>,
        age: f64,
    ) {
        const PIECES: u32 = 40;
        let Some(def) = def_of(&self.defs, "blo_sic_lig") else {
            return;
        };
        let dim = crate::smoothstep(SCYTHE_DIM as f32, 0.0, (age - cut) as f32);
        if age < 0.0 || dim <= 0.0 {
            return;
        }
        let tilt = Mat4::from_rotation_x(TILT_DEG.to_radians());
        // The scythe's pink, or `light`.
        let hue = light.map_or(1.0, crate::gfx::lit_in);
        for (id, [u0, v0, u1, v1], [inner, outer], trail, strength) in SCYTHE_LIGHT {
            let Some(part) = def.parts.iter().find(|part| part.effect == id) else {
                continue;
            };
            let Some(tex) = self.textures.get(&(part.texture as u64)) else {
                continue;
            };
            gfx.texture_size(tex);
            let blends = [f32::from(part.asb), f32::from(part.adb)];
            let (head, tail) = (age.min(cut), (age - trail * longer).max(0.0));
            if tail >= head {
                continue;
            }
            self.scratch.verts.clear();
            self.scratch.tris.clear();
            for k in 0..=PIECES {
                let t = k as f32 / PIECES as f32;
                let tip = tip(head + (tail - head) * f64::from(t));
                let way = tip.normalize();
                let u = u0 + (u1 - u0) * t;
                // It thins out to the rim behind the blade, and has no hard edge at it.
                let (thin, lit) = (1.0 - 0.75 * t, crate::smoothstep(0.0, 0.1, t));
                for (off, v) in [(-inner * thin, v0), (outer * thin, v1)] {
                    let at = tip + way * off * size * skill::CELL;
                    let high = if light.is_some() {
                        HANDS_HIGH
                    } else {
                        crate::role::WHIRL_HIGH
                    } * crate::role::ROLE_SCALE;
                    let q = tilt.transform_point3(Vec3::new(at.x, -at.y, -high));
                    self.scratch.verts.push(Vertex {
                        pos: [origin.x + q.x, origin.y + q.z, q.y],
                        uv: [u, v],
                        color: [blends[0], blends[1], hue, strength * dim * lit],
                    });
                }
                if k > 0 {
                    let i = 2 * k;
                    self.scratch
                        .tris
                        .extend([i - 2, i - 1, i + 1, i - 2, i + 1, i]);
                }
            }
            f.effect(
                tex,
                Blend::Raw,
                true,
                depth,
                &self.scratch.verts,
                &self.scratch.tris,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_parts(
        &mut self,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        name: &str,
        part_scale: Vec3,
        parent: Mat4,
        facing_deg: f32,
        origin: Vec2,
        role_scale: f32,
        depth: Option<f32>,
        now: f64,
        repeat: bool,
        fade_ms: f64,
        alpha: f32,
    ) {
        draw_parts(
            &self.defs,
            &self.objects,
            &self.textures,
            &mut self.scratch,
            vfs,
            gfx,
            f,
            name,
            part_scale,
            parent,
            facing_deg,
            origin,
            role_scale,
            depth,
            now,
            repeat,
            fade_ms,
            alpha,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_parts(
    defs: &HashMap<String, EffectDef>,
    objects: &HashMap<u64, String>,
    textures: &dbc::PathTable,
    scratch: &mut Scratch,
    vfs: &Vfs,
    gfx: &mut Gfx,
    f: &mut Frame,
    name: &str,
    part_scale: Vec3,
    parent: Mat4,
    facing_deg: f32,
    origin: Vec2,
    role_scale: f32,
    depth: Option<f32>,
    now: f64,
    repeat: bool,
    fade_ms: f64,
    alpha: f32,
) {
    let Some(def) = def_of(defs, name) else {
        return;
    };
    let portal = name.eq_ignore_ascii_case("exit");
    let (interval, loop_gap) = if portal {
        // Exit spins once in 36 frames, then normally vanishes for 500 ms.
        (60.0, 0.0)
    } else {
        (def.frame_interval.max(1) as f64, def.loop_interval as f64)
    };
    let off = Vec2::new(def.offset[0], def.offset[1]);
    let view = Mat4::from_rotation_x(TILT_DEG.to_radians())
        * Mat4::from_rotation_z(facing_deg.to_radians());
    // Blade Tempest's slash (`Rab_Est_att`) extends along -Y from the origin; shift it back by
    // half its length (~3.4 cells) so it centers on the hero instead of protruding fully ahead.
    let parent = if name.eq_ignore_ascii_case("rab_est_att") {
        Mat4::from_translation(Vec3::new(0.0, 155.0, 0.0)) * parent
    } else {
        parent
    };
    // The simple object's spinning blade is a single textured plane.
    let two_sided = name == "simpleobj10002";
    let assassin = name == "assassin";
    let blade_fit = blade_fit_of(name, now);

    for part in &def.parts {
        let fit = blade_fit.for_part(part.effect);
        let parent = fit.map_or(parent, |fit| parent * fit);
        // D3DBLEND_ONE (2) and D3DBLEND_DESTALPHA (7, opaque target = 1) are additive.
        let additive = matches!(part.adb, 2 | 7);
        // Assassin's smoke sheets scroll off their cards. Only its flame ribbon tiles.
        let clamp_uv = assassin && part.effect != 18756;
        let Some(tex) = textures.get(&(part.texture as u64)) else {
            continue;
        };
        let tex = worded(tex);
        // `fs_pool` makes the water and its fountain.
        if [POOL_WAVES, POOL_FOUNTAIN].iter().any(|of| tex.to_ascii_lowercase().starts_with(of)) {
            continue;
        }
        let pool = tex.eq_ignore_ascii_case(POOL);
        gfx.texture_size(tex);
        let Some(c3) = model(
            &mut scratch.cache,
            &scratch.ready,
            objects,
            vfs,
            part.effect,
        ) else {
            continue;
        };
        let active_ms = c3.frames() as f64 * interval;
        let t = if repeat {
            now % (active_ms + loop_gap)
        } else {
            now
        };
        if t < 0.0 || t >= active_ms {
            continue;
        }
        let frame = (t / interval) as f32;
        let opacity = if fade_ms > 0.0 {
            let x = (t.min(active_ms - t) / fade_ms).min(1.0) as f32;
            x * x * (3.0 - 2.0 * x)
        } else {
            1.0
        } * alpha;
        // The exit portal's strength was set by eye in linear light.
        let blend = match (portal, additive) {
            _ if pool => Blend::Pool,
            (false, _) => Blend::Raw,
            (true, false) => Blend::Over,
            (true, true) => Blend::Add,
        };
        // `fs_raw` reads the source and destination blends from red and green.
        let (red, green) = if blend == Blend::Raw {
            (f32::from(part.asb), f32::from(part.adb))
        } else if pool {
            ((now / 1000.0 % 3600.0) as f32, 0.0)
        } else {
            (1.0, 1.0)
        };
        let color = [red, green, 1.0, opacity];
        let scale = if part.scale > 0.0 { part.scale } else { 1.0 } * part_scale;
        let vp_scale = view * parent * Mat4::from_scale(scale);

        if part.effect == BULLET {
            let nose = view.transform_vector3(Vec3::NEG_X);
            let nose = Vec2::new(nose.x, nose.z).normalize_or(Vec2::X) * role_scale;
            let (long, wide) = (
                nose * BULLET_HALF.x * part_scale.x,
                nose.perp() * BULLET_HALF.y * part_scale.y,
            );
            let corners = [-long - wide, long - wide, long + wide, wide - long];
            let quad = tinted(corners.map(|c| origin + c), [0.0, 0.0, 1.0, 1.0], color);
            f.effect(tex, blend, true, depth, &quad, &[0, 1, 2, 0, 2, 3]);
            continue;
        }

        // PHY meshes
        if !c3.meshes.is_empty() {
            scratch.verts.clear();
            scratch.tris.clear();
            for (i, mesh) in c3.meshes.iter().enumerate() {
                if !mesh.visible(frame) {
                    continue;
                }
                let pulse = mesh.alpha(frame).clamp(0.0, 1.0);
                let alpha = if portal { 0.2 + 0.4 * pulse } else { pulse } * opacity;
                if alpha <= 0.005 {
                    continue;
                }
                // The original counts scroll steps on through every loop (`Phy_SetStepCount`).
                let steps = if clamp_uv {
                    frame
                } else {
                    (now / interval) as f32
                };
                let uv_off = mesh.tex_offset(frame, steps);
                match c3.motions.get(i) {
                    Some(m) => {
                        m.pose(frame, &mut scratch.bones);
                        for b in &mut scratch.bones {
                            *b *= mesh.initial;
                        }
                    }
                    None => scratch.bones.clear(),
                }
                let base = scratch.verts.len();
                for v in &mesh.vertices {
                    let bone = |b: u32| scratch.bones.get(b as usize).unwrap_or(&mesh.initial);
                    let p = if v.weights[0] + v.weights[1] > 0.0 {
                        let mut p = bone(v.bones[0]).transform_point3(v.pos) * v.weights[0];
                        if v.weights[1] > 0.0 {
                            p += bone(v.bones[1]).transform_point3(v.pos) * v.weights[1];
                        }
                        p
                    } else {
                        bone(0).transform_point3(v.pos)
                    };
                    let q = vp_scale.transform_point3(p);
                    scratch.verts.push(Vertex {
                        pos: [
                            origin.x + (q.x + off.x) * role_scale,
                            origin.y + (q.z + off.y) * role_scale,
                            q.y * role_scale,
                        ],
                        uv: [v.uv.x + uv_off.x, v.uv.y + uv_off.y],
                        color: [red, green, 1.0, alpha],
                    });
                }
                for tri in mesh.indices.as_chunks::<3>().0 {
                    let [a, b, c] = [
                        base + tri[0] as usize,
                        base + tri[1] as usize,
                        base + tri[2] as usize,
                    ];
                    let (pa, pb, pc) = (
                        scratch.verts[a].pos,
                        scratch.verts[b].pos,
                        scratch.verts[c].pos,
                    );
                    // `Phy_DrawNormal` culls back faces; screen Y points down so front (CCW) has area < 0.
                    let area =
                        (pb[0] - pa[0]) * (pc[1] - pa[1]) - (pb[1] - pa[1]) * (pc[0] - pa[0]);
                    if two_sided || mesh.two_sided || area < 0.0 {
                        scratch.tris.extend([a as u32, b as u32, c as u32]);
                    }
                }
            }
            if pool {
                stand(&mut scratch.verts, &mut scratch.tris);
            }
            f.effect(tex, blend, clamp_uv, depth, &scratch.verts, &scratch.tris);
        }

        // PTCL billboards
        for ptcl in &c3.ptcls {
            if ptcl.frames.is_empty() {
                continue;
            }
            let index = (frame as usize) % ptcl.frames.len();
            let pf = &ptcl.frames[index];
            if pf.is_empty() {
                continue;
            }
            let row = ptcl.row.max(1);
            let cells = row * row;
            let bounds = tight_cells(
                &mut scratch.cell_bounds,
                vfs,
                part.texture,
                tex,
                row,
                part.asb,
                part.adb,
            );
            let frac = frame.fract();
            scratch.verts.clear();
            scratch.tris.clear();
            for pt in pf {
                let mut p = pt.pos + pt.dpos * frac;
                if part.effect == VORTEX_SHURIKENS {
                    p += (p * Vec3::new(1.0, 1.0, 0.0)).normalize_or_zero()
                        * (50.0 * VORTEX_SPREAD * frac);
                }
                let size = pt.size + pt.dsize * frac;
                let age = pt.age + pt.dage * frac;
                let cell = ((age * cells as f32).max(0.0) as u32).min(cells - 1);
                let [x0, y0, x1, y1, u0, v0, u1, v1] = bounds[cell as usize];
                if x0 >= x1 {
                    continue;
                }
                let q = vp_scale.transform_point3(p);
                // `Ptcl_Draw` turns these to the viewer about the way they fly.
                let up = if ptcl.along && pt.way != Vec3::ZERO {
                    let way = vp_scale.transform_vector3(pt.way).normalize_or_zero();
                    if way != Vec3::ZERO {
                        Vec2::new(way.x, way.z)
                    } else {
                        Vec2::NEG_Y
                    }
                } else {
                    Vec2::NEG_Y
                };
                let cx = origin.x + (q.x + off.x) * role_scale;
                let cy = origin.y + (q.z + off.y) * role_scale;
                let half = size * scale.x * role_scale * 0.5;
                let z = q.y * role_scale;
                let base = scratch.verts.len() as u32;
                let (up, right) = (up * half, up.perp() * half);
                let (u_top, u_bot) = (up * y0, up * y1);
                let (r_left, r_right) = (right * x0, right * x1);
                let corner = |at: Vec2, uv| Vertex {
                    pos: [cx + at.x, cy + at.y, z],
                    uv,
                    color,
                };
                scratch.verts.extend([
                    corner(u_top + r_left, [u0, v0]),
                    corner(u_top + r_right, [u1, v0]),
                    corner(u_bot + r_right, [u1, v1]),
                    corner(u_bot + r_left, [u0, v1]),
                ]);
                scratch.tris.extend([0, 1, 2, 0, 2, 3].map(|j| base + j));
            }
            f.effect(tex, blend, clamp_uv, depth, &scratch.verts, &scratch.tris);
        }

        // SHAP + SMOT ribbons
        for shape in &c3.shapes {
            let n = shape.frames.len();
            if n == 0 {
                continue;
            }
            let f_idx = (frame as usize) % n;
            let seg = shape.segment.max(1) as usize;
            scratch.verts.clear();
            scratch.tris.clear();
            for line in &shape.lines {
                if line.len() < 2 {
                    continue;
                }
                let cols = line.len();
                let base = scratch.verts.len() as u32;
                for s in 0..=seg {
                    // `Shape_Draw`'s trail grows from where it starts.
                    let m = vp_scale
                        * shape.frames[if s as f64 <= now / interval {
                            (f_idx + n - (s % n)) % n
                        } else {
                            0
                        }];
                    let u = s as f32 / seg as f32;
                    for (k, &pt) in line.iter().enumerate() {
                        let q = m.transform_point3(pt);
                        let v = k as f32 / (cols - 1) as f32;
                        scratch.verts.push(Vertex {
                            pos: [
                                origin.x + (q.x + off.x) * role_scale,
                                origin.y + (q.z + off.y) * role_scale,
                                q.y * role_scale,
                            ],
                            uv: [u, v],
                            color,
                        });
                    }
                }
                for s in 0..seg {
                    for k in 0..cols - 1 {
                        let a = base + (s * cols + k) as u32;
                        let b = a + 1;
                        let c = a + cols as u32;
                        let d = c + 1;
                        scratch.tris.extend([a, b, d, a, d, c]);
                    }
                }
            }
            f.effect(tex, blend, clamp_uv, depth, &scratch.verts, &scratch.tris);
        }
    }
}

/// Tight non-empty quad bounds `[x0, y0, x1, y1, u0, v0, u1, v1]` for each cell of a particle sheet.
fn tight_cells<'a>(
    cache: &'a mut HashMap<(u32, u32, u8), Vec<[f32; 8]>>,
    vfs: &Vfs,
    tex_id: u32,
    tex_path: &str,
    row: u32,
    asb: u8,
    adb: u8,
) -> &'a [[f32; 8]] {
    let mode = if asb == 5 && adb == 6 {
        1
    } else if asb == 5 && matches!(adb, 2 | 7) {
        2
    } else {
        0
    };
    cache
        .entry((tex_id, row, mode))
        .or_insert_with(|| compute_tight_cells(vfs, tex_path, row, mode))
}

fn compute_tight_cells(vfs: &Vfs, tex_path: &str, row: u32, mode: u8) -> Vec<[f32; 8]> {
    let step = 1.0 / row as f32;
    let full = || {
        (0..row * row)
            .map(|cell| {
                let u0 = (cell % row) as f32 * step;
                let v0 = (cell / row) as f32 * step;
                [-1.0, 1.0, 1.0, -1.0, u0, v0, u0 + step, v0 + step]
            })
            .collect()
    };
    if mode == 0 {
        return full();
    }
    let Some(img) = vfs.picture(tex_path) else {
        return full();
    };
    let (w, h) = (img.width, img.height);
    let (cw, ch) = (w / row, h / row);
    if cw == 0 || ch == 0 {
        return full();
    }
    let mut out = Vec::with_capacity((row * row) as usize);
    for cy in 0..row {
        for cx in 0..row {
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (cw, ch, 0u32, 0u32);
            for y in 0..ch {
                let row_off = ((cy * ch + y) * w + cx * cw) as usize * 4;
                for x in 0..cw {
                    let p = row_off + x as usize * 4;
                    let [r, g, b, a] = [
                        img.pixels[p],
                        img.pixels[p + 1],
                        img.pixels[p + 2],
                        img.pixels[p + 3],
                    ];
                    let active = if mode == 1 {
                        a > 0
                    } else {
                        a > 0 && (r | g | b) > 0
                    };
                    if active {
                        min_x = min_x.min(x);
                        min_y = min_y.min(y);
                        max_x = max_x.max(x + 1);
                        max_y = max_y.max(y + 1);
                    }
                }
            }
            if min_x >= max_x || min_y >= max_y {
                out.push([0.0; 8]);
                continue;
            }
            // Pad by 1 texel on each side so bilinear filtering never clips a soft edge.
            let lu0 = min_x.saturating_sub(1) as f32 / cw as f32;
            let lv0 = min_y.saturating_sub(1) as f32 / ch as f32;
            let lu1 = (max_x + 1).min(cw) as f32 / cw as f32;
            let lv1 = (max_y + 1).min(ch) as f32 / ch as f32;
            let u0 = (cx as f32 + lu0) * step;
            let v0 = (cy as f32 + lv0) * step;
            let u1 = (cx as f32 + lu1) * step;
            let v1 = (cy as f32 + lv1) * step;
            out.push([
                2.0 * lu0 - 1.0,
                1.0 - 2.0 * lv0,
                2.0 * lu1 - 1.0,
                1.0 - 2.0 * lv1,
                u0,
                v0,
                u1,
                v1,
            ]);
        }
    }
    out
}

/// The effects that an item shows on who wears it, `(look, action, item)`.
fn worn_effects(
    tables: &[HashMap<u64, RoleEffect>; 3],
    (look, action, item): (u32, u32, u32),
) -> impl Iterator<Item = &RoleEffect> {
    let hi = item / 1000;
    let lo = item % 1000;
    let look_w = look - (look % 1000) + 999;
    let keys = [
        role_key(look, action, hi, lo),
        role_key(look_w, action, hi, lo),
        role_key(look_w, 9999, hi, lo),
        role_key(look_w, action, 999, lo),
        role_key(look_w, action, hi, 999),
        role_key(look, 9999, hi, lo),
    ];
    tables.iter().filter_map(move |table| {
        let effect = keys.iter().find_map(|key| table.get(key))?;
        (hi != 899 || effect.name != "killerpattern").then_some(effect)
    })
}

/// Reads the models of effects before they are shown, so that no frame waits for them.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub struct Reader {
    vfs: Arc<Vfs>,
    defs: Arc<HashMap<String, EffectDef>>,
    objects: Arc<HashMap<u64, String>>,
    role_tables: Arc<[HashMap<u64, RoleEffect>; 3]>,
    ready: Arc<Mutex<HashMap<u32, Option<C3>>>>,
    known: Arc<Mutex<HashSet<u32>>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Reader {
    pub fn read(&self, name: &str) {
        for part in def_of(&self.defs, name).iter().flat_map(|def| &def.parts) {
            if self.known.lock().unwrap().insert(part.effect) {
                let path = self.objects.get(&u64::from(part.effect));
                let model = path.and_then(|path| read(&self.vfs, path));
                self.ready.lock().unwrap().insert(part.effect, model);
            }
        }
    }

    /// Those of what `look` wears, in each of `actions`.
    pub fn read_worn(&self, look: &net::Look, actions: &[u32]) {
        for item in [Some(look.armor), look.right, look.left]
            .into_iter()
            .flatten()
        {
            for &action in actions {
                for effect in worn_effects(&self.role_tables, (look.body, action, item)) {
                    self.read(&effect.name);
                }
            }
        }
    }
}

fn read(vfs: &Vfs, path: &str) -> Option<C3> {
    C3::parse(&vfs.read(path)?).ok()
}

/// A part's model, read the first time it is asked for.
fn model<'a>(
    cache: &'a mut HashMap<u32, Option<C3>>,
    ready: &Mutex<HashMap<u32, Option<C3>>>,
    objects: &HashMap<u64, String>,
    vfs: &Vfs,
    part: u32,
) -> Option<&'a C3> {
    let model = cache.entry(part).or_insert_with(|| {
        let ready = ready.lock().unwrap().remove(&part);
        ready.unwrap_or_else(|| read(vfs, objects.get(&u64::from(part))?))
    });
    model.as_ref()
}

fn def_of<'a>(defs: &'a HashMap<String, EffectDef>, name: &str) -> Option<&'a EffectDef> {
    if name.bytes().all(|b| !b.is_ascii_uppercase()) {
        return defs.get(name);
    }
    let mut buf = [0u8; 64];
    if let Some(slice) = buf.get_mut(..name.len()) {
        slice.copy_from_slice(name.as_bytes());
        slice.make_ascii_lowercase();
        defs.get(std::str::from_utf8(slice).ok()?)
    } else {
        defs.get(&name.to_ascii_lowercase())
    }
}

/// The shurikens of `cyclonehandattack`. Their file has no ids to move them between frames by, as
/// their glow does: they fly 50 a frame.
const VORTEX_SHURIKENS: u32 = 10801;
/// The layers of the light of Bloody Scythe's blade: its streak and the glow round it. Each has
/// what the light covers of its texture, front to back and inside to out, how far in from the
/// blade's reach it goes and how far past it, in cells, how long it trails in ms, and its strength.
const SCYTHE_LIGHT: [(u32, [f32; 4], [f32; 2], f64, f32); 2] = [
    (16904, [0.1, 0.1, 0.9, 0.9], [2.4, 0.9], 150.0, 0.5),
    (16902, [0.12, 0.24, 0.92, 0.78], [1.7, 0.5], 135.0, 0.9),
];
/// How long it takes to go out once the blade has gone round, in ms.
const SCYTHE_DIM: f64 = 140.0;
/// Radiant Palm's half sun.
const PALM_SUN: u32 = 13575;

/// The shuriken of `cyclonehandattack` with none near: which way it flies, in degrees, and the
/// frame it leaves on.
const VORTEX_ONE: (f32, f32) = (-54.4, 5.0);

/// Its shurikens fly round a point 66 before the hero, in a plane that faces the viewer:
/// laid level, at the height of a chest.
fn vortex_fit() -> Mat4 {
    Mat4::from_scale(Vec3::new(VORTEX_SPREAD, VORTEX_SPREAD, 1.0))
        * Mat4::from_translation(Vec3::new(1.0, -66.0, 44.0))
        * Mat4::from_rotation_x(-TILT_DEG.to_radians())
}

fn filter_vortex_ptcls(
    ptcls: &[tq::c3::Ptcl],
    fit: Mat4,
    scale: f32,
    one_dir: Vec2,
    perp: Vec2,
) -> Vec<tq::c3::Ptcl> {
    let in_cone = |p0: Vec2, dp: Vec2| {
        let hit = |q: Vec2| one_dir.dot(q) >= 0.95 * q.length();
        if hit(p0) || hit(p0 + dp) {
            return true;
        }
        let (y0, y1) = (perp.dot(p0), perp.dot(p0 + dp));
        y0 * y1 < 0.0 && hit(p0 + dp * (y0 / (y0 - y1)))
    };
    ptcls
        .iter()
        .map(|ptcl| tq::c3::Ptcl {
            row: ptcl.row,
            along: ptcl.along,
            frames: ptcl
                .frames
                .iter()
                .map(|pf| {
                    pf.iter()
                        .filter_map(|pt| {
                            let pos = fit.transform_point3(pt.pos * scale);
                            let dpos = fit.transform_vector3(pt.dpos * scale);
                            in_cone(pos.truncate(), dpos.truncate()).then(|| tq::c3::Particle {
                                pos,
                                dpos,
                                way: fit.transform_vector3(pt.way * scale),
                                age: pt.age,
                                dage: pt.dage,
                                size: pt.size * scale,
                                dsize: pt.dsize * scale,
                            })
                        })
                        .collect()
                })
                .collect(),
        })
        .collect()
}

/// How high he holds his daggers in it.
const HANDS_HIGH: f32 = 100.0;
/// How far out Dragon Whirl's light goes, in cells.
pub const SPIN_LIGHT: f32 = 3.5;
/// Its two widest rings, which float high above the rest.
const SPIN_RINGS: [u32; 2] = [13760, 13762];

#[derive(Clone, Copy)]
enum BladeFit {
    None,
    Spin,
    Palm,
    Knives(Mat4),
}

impl BladeFit {
    fn for_part(self, part: u32) -> Option<Mat4> {
        match self {
            Self::None => None,
            Self::Spin => SPIN_RINGS
                .contains(&part)
                .then(|| Mat4::from_scale(Vec3::new(0.88, 0.88, 0.5))),
            Self::Palm => Some(if part == PALM_SUN {
                // The half sun on the ground lies to the hero's side: it rises where the tiger leaps.
                Mat4::from_rotation_z(-90f32.to_radians())
            } else {
                Mat4::from_scale(Vec3::new(skill::TIGER_LEAP, 1.0, 1.0))
            }),
            Self::Knives(m) => Some(m),
        }
    }
}

/// What fits the art of thrown blades to where `rules::skill::Blades` has them `age` ms on.
fn blade_fit_of(name: &str, age: f64) -> BladeFit {
    if name.eq_ignore_ascii_case("zhtx_attack") {
        return BladeFit::Spin;
    }
    if name.eq_ignore_ascii_case("wsmhcxq_att") {
        return BladeFit::Palm;
    }
    if name
        .get(..10)
        .is_some_and(|p| p.eq_ignore_ascii_case("dispersion"))
    {
        // Its knives come up out of the air round the hero's waist: they leave its hand instead,
        // and are as the art has them five frames on.
        let t = crate::smoothstep(0.0, 165.0, age as f32);
        let (size, high) = (0.4 + 0.6 * t, 95.0 - 25.0 * t);
        return BladeFit::Knives(
            Mat4::from_translation(Vec3::new(0.0, 0.0, 70.0 * size - high))
                * Mat4::from_rotation_z(-6f32.to_radians())
                * Mat4::from_scale(Vec3::splat(size)),
        );
    }
    BladeFit::None
}

fn role_key(look: u32, action: u32, hi: u32, lo: u32) -> u64 {
    look as u64 * 10_000_000_000 + action as u64 * 1_000_000 + hi as u64 * 1_000 + lo as u64
}

fn parse_role_effects(
    data: &[u8],
    part_phy: &HashMap<u32, (String, String)>,
) -> HashMap<u64, RoleEffect> {
    let mut out = HashMap::new();
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        let Some((lhs, rhs)) = line.trim().split_once('=') else {
            continue;
        };
        let mut nums = lhs.trim().split('.').filter_map(|s| s.parse::<u32>().ok());
        let (Some(look), Some(action), Some(hi), Some(lo)) =
            (nums.next(), nums.next(), nums.next(), nums.next())
        else {
            continue;
        };
        let mut parts = rhs.trim().split('~');
        let name = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        if name.is_empty() || name == "none" {
            continue;
        }
        let s = |p: Option<&str>| {
            p.and_then(|v| v.parse::<f32>().ok())
                .map_or(1.0, |v| v / 100.0)
        };
        let scale = Vec3::new(s(parts.next()), s(parts.next()), s(parts.next()));
        let attach = name
            .strip_prefix("_p_")
            .and_then(|s| s.split_once('_'))
            .and_then(|(id, _)| id.parse().ok())
            .and_then(|id| part_phy.get(&id).cloned());
        out.insert(
            role_key(look, action, hi, lo),
            RoleEffect {
                name,
                scale,
                attach,
            },
        );
    }
    out
}

fn parse_part_phy(data: &[u8]) -> HashMap<u32, (String, String)> {
    let mut out = HashMap::new();
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if let (Some(id), Some(part), Some(dummy)) = (it.next(), it.next(), it.next())
            && let Ok(id) = id.parse()
        {
            out.insert(id, (part.to_ascii_lowercase(), dummy.to_ascii_lowercase()));
        }
    }
    out
}

fn ini_paths(data: &[u8]) -> HashMap<u64, String> {
    let mut out = HashMap::new();
    for kv in tq::ini(data).into_values() {
        for (k, v) in kv {
            if let Ok(id) = k.parse::<u64>() {
                out.insert(id, v);
            }
        }
    }
    out
}
