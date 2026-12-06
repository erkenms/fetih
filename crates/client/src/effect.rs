use std::collections::HashMap;

use anyhow::{Context, Result};
use glam::{Mat4, Vec2};
use tq::Vfs;
use tq::c3::C3;
use tq::dbc::{self, EffectDef};

use crate::gfx::{Frame, Gfx, Vertex};

const TILT_DEG: f32 = -30.0;

pub struct EffectDb {
    defs: HashMap<String, EffectDef>,
    objects: HashMap<u64, String>,
    textures: HashMap<u64, String>,
    cache: HashMap<u32, Option<C3>>,
    bones: Vec<Mat4>,
    verts: Vec<Vertex>,
    tris: Vec<u32>,
}

impl EffectDb {
    pub fn load(vfs: &Vfs) -> Result<Self> {
        let defs = if let Some(d) = vfs.read("ini/3DEffect.dbc") {
            dbc::effects(&d)?
        } else {
            let d = vfs.read("ini/3DEffect.ini").context("no 3DEffect.dbc or .ini")?;
            dbc::effects_ini(&d)
        };
        let objects = if let Some(d) = vfs.read("ini/3DEffectobj.dbc") {
            dbc::paths(&d, false)?
        } else {
            let d = vfs
                .read("ini/3DEffectObj.ini")
                .context("no 3DEffectobj.dbc or .ini")?;
            ini_paths(&d)
        };
        let textures = dbc::paths(
            &vfs.read("ini/3DTexture.dbc").context("no 3DTexture.dbc")?,
            false,
        )?;
        Ok(Self {
            defs,
            objects,
            textures,
            cache: HashMap::new(),
            bones: Vec::new(),
            verts: Vec::new(),
            tris: Vec::new(),
        })
    }

    pub fn draw(&mut self, vfs: &Vfs, gfx: &mut Gfx, f: &mut Frame, name: &str, pos: Vec2, now: f64) {
        let Some(def) = self.defs.get(&name.to_ascii_lowercase()) else {
            return;
        };
        let interval = def.frame_interval.max(1) as f64;
        let loop_gap = def.loop_interval as f64;
        let off = Vec2::new(def.offset[0], def.offset[1]);
        let view = Mat4::from_rotation_x(TILT_DEG.to_radians());

        let parts = def.parts.clone();
        for part in parts {
            let Some(tex) = self.textures.get(&(part.texture as u64)).cloned() else {
                continue;
            };
            gfx.texture_size(&tex);
            let c3 = self.cache.entry(part.effect).or_insert_with(|| {
                let path = self.objects.get(&(part.effect as u64))?;
                let bytes = vfs.read(path)?;
                C3::parse(&bytes).ok()
            });
            let Some(c3) = c3.as_ref() else {
                continue;
            };
            let frames = c3
                .motions
                .iter()
                .map(|m| m.frames as usize)
                .chain(c3.ptcls.iter().map(|p| p.frames.len()))
                .chain(c3.shapes.iter().map(|s| s.frames.len()))
                .max()
                .unwrap_or(1)
                .max(1);
            let active_ms = frames as f64 * interval;
            let t = now % (active_ms + loop_gap);
            if t >= active_ms {
                continue;
            }
            let frame = (t / interval) as f32;
            let additive = part.adb == 2;
            let scale = if part.scale > 0.0 { part.scale } else { 1.0 };

            // PHY meshes
            for (i, mesh) in c3.meshes.iter().enumerate() {
                if !mesh.visible(frame) {
                    continue;
                }
                let alpha = mesh.alpha(frame).clamp(0.0, 1.0);
                if alpha <= 0.005 {
                    continue;
                }
                let uv_off = mesh.tex_offset(frame);
                match c3.motions.get(i) {
                    Some(m) => m.pose(frame, &mut self.bones),
                    None => self.bones.clear(),
                }
                self.verts.clear();
                self.tris.clear();
                for v in &mesh.vertices {
                    let bone = |b: u32| {
                        self.bones.get(b as usize).copied().unwrap_or(Mat4::IDENTITY)
                            * mesh.initial
                    };
                    let p = if v.weights[0] + v.weights[1] > 0.0 {
                        let mut p = bone(v.bones[0]).transform_point3(v.pos) * v.weights[0];
                        if v.weights[1] > 0.0 {
                            p += bone(v.bones[1]).transform_point3(v.pos) * v.weights[1];
                        }
                        p
                    } else {
                        bone(0).transform_point3(v.pos)
                    };
                    let q = view.transform_point3(p * scale);
                    self.verts.push(Vertex {
                        pos: [pos.x + q.x + off.x, pos.y + q.z + off.y, 0.0],
                        uv: [v.uv.x + uv_off.x, v.uv.y + uv_off.y],
                        color: [1.0, 1.0, 1.0, alpha],
                    });
                }
                self.tris.extend(mesh.indices.iter().map(|&idx| idx as u32));
                f.effect(&tex, additive, &self.verts, &self.tris);
            }

            // PTCL billboards
            for ptcl in &c3.ptcls {
                if ptcl.frames.is_empty() {
                    continue;
                }
                let pf = &ptcl.frames[(frame as usize) % ptcl.frames.len()];
                if pf.pos.is_empty() {
                    continue;
                }
                let row = ptcl.row.max(1);
                let cells = row * row;
                let step = 1.0 / row as f32;
                self.verts.clear();
                self.tris.clear();
                for k in 0..pf.pos.len() {
                    let p = pf.matrix.transform_point3(pf.pos[k]) * scale;
                    let q = view.transform_point3(p);
                    let cx = pos.x + q.x + off.x;
                    let cy = pos.y + q.z + off.y;
                    let half = pf.size[k] * scale * 0.5;
                    let cell = ((pf.age[k] * cells as f32).max(0.0) as u32).min(cells - 1);
                    let u0 = (cell % row) as f32 * step;
                    let v0 = (cell / row) as f32 * step;
                    let (u1, v1) = (u0 + step, v0 + step);
                    let base = self.verts.len() as u32;
                    self.verts.extend([
                        Vertex { pos: [cx - half, cy - half, 0.0], uv: [u0, v0], color: [1.0; 4] },
                        Vertex { pos: [cx + half, cy - half, 0.0], uv: [u1, v0], color: [1.0; 4] },
                        Vertex { pos: [cx + half, cy + half, 0.0], uv: [u1, v1], color: [1.0; 4] },
                        Vertex { pos: [cx - half, cy + half, 0.0], uv: [u0, v1], color: [1.0; 4] },
                    ]);
                    self.tris.extend([0, 1, 2, 0, 2, 3].map(|j| base + j));
                }
                f.effect(&tex, additive, &self.verts, &self.tris);
            }

            // SHAP + SMOT ribbons
            for shape in &c3.shapes {
                let n = shape.frames.len();
                if n == 0 {
                    continue;
                }
                let f_idx = (frame as usize) % n;
                let seg = shape.segment.max(1) as usize;
                self.verts.clear();
                self.tris.clear();
                for line in &shape.lines {
                    if line.len() < 2 {
                        continue;
                    }
                    let cols = line.len();
                    let base = self.verts.len() as u32;
                    for s in 0..=seg {
                        let m = shape.frames[(f_idx + n - (s % n)) % n];
                        let u = s as f32 / seg as f32;
                        for (k, &pt) in line.iter().enumerate() {
                            let q = view.transform_point3(m.transform_point3(pt) * scale);
                            let v = k as f32 / (cols - 1) as f32;
                            self.verts.push(Vertex {
                                pos: [pos.x + q.x + off.x, pos.y + q.z + off.y, 0.0],
                                uv: [u, v],
                                color: [1.0; 4],
                            });
                        }
                    }
                    for s in 0..seg {
                        for k in 0..cols - 1 {
                            let a = base + (s * cols + k) as u32;
                            let b = a + 1;
                            let c = a + cols as u32;
                            let d = c + 1;
                            self.tris.extend([a, b, d, a, d, c]);
                        }
                    }
                }
                f.effect(&tex, additive, &self.verts, &self.tris);
            }
        }
    }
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
