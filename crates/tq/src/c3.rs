use std::sync::Arc;

use anyhow::{Result, bail};
use glam::{Mat4, Quat, Vec2, Vec3};

pub struct C3 {
    pub meshes: Vec<Mesh>,
    pub motions: Vec<Motion>,
    pub ptcls: Vec<Ptcl>,
    pub shapes: Vec<Shape>,
    frames: usize,
}

#[derive(Clone, Copy)]
pub struct Particle {
    pub pos: Vec3,
    pub dpos: Vec3,
    pub way: Vec3,
    pub age: f32,
    pub dage: f32,
    pub size: f32,
    pub dsize: f32,
}

pub struct Ptcl {
    pub row: u32,
    /// Its pictures point the way they fly.
    pub along: bool,
    pub frames: Vec<Vec<Particle>>,
}

pub struct Shape {
    pub lines: Vec<Vec<Vec3>>,
    pub segment: u32,
    pub frames: Vec<Mat4>,
}

pub struct Vertex {
    pub pos: Vec3,
    pub uv: Vec2,
    pub bones: [u32; 2],
    pub weights: [f32; 2],
}

pub struct Mesh {
    pub name: String,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    pub initial: Mat4,
    tex_row: u32,
    alpha_keys: Vec<(f32, f32)>,
    draw_keys: Vec<(f32, bool)>,
    tex_keys: Vec<(f32, u32)>,
    uv_step: Vec2,
    pub two_sided: bool,
}

#[derive(Clone)]
struct Key {
    frame: f32,
    bones: Vec<Mat4>,
}

#[derive(Clone)]
pub struct Motion {
    bones: usize,
    pub frames: u32,
    /// Shared by the clips of all looks that move alike.
    keys: Arc<Vec<Key>>,
    /// Quaternions stored off unit length: the jumps' left hand, exported mirrored. Their
    /// turns are noise; the places are fine.
    pub skewed: bool,
}

impl C3 {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if !data.starts_with(b"MAXFILE C3") {
            bail!("not a C3 file");
        }
        let (mut meshes, mut motions, mut ptcls, mut shapes) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut at = 16;
        while at + 8 <= data.len() {
            let tag = &data[at..at + 4];
            let size = u32::from_le_bytes(data[at + 4..at + 8].try_into()?) as usize;
            let Some(chunk) = data.get(at + 8..at + 8 + size) else {
                bail!("C3 chunk runs past the end");
            };
            let mut r = Reader { d: chunk, at: 0 };
            if tag.starts_with(b"PHY") {
                let (morphs, tail) = match tag {
                    b"PHY4" => (1, 0),
                    b"PHY3" => (1, 12),
                    _ => (4, 0),
                };
                meshes.push(mesh(&mut r, morphs, tail)?);
            } else if tag == b"MOTI" {
                motions.push(motion(&mut r)?);
            } else if matches!(tag, b"PTCL" | b"PTC3") {
                ptcls.push(ptcl(&mut r, tag == b"PTC3")?);
            } else if tag == b"SHAP" {
                shapes.push(shape(&mut r)?);
            } else if tag == b"SMOT"
                && let Some(s) = shapes.last_mut()
            {
                s.frames = smot(&mut r)?;
            }
            at += 8 + size;
        }
        let frames = motions
            .iter()
            .map(|m| m.frames as usize)
            .chain(ptcls.iter().map(|p| p.frames.len()))
            .chain(shapes.iter().map(|s| s.frames.len()))
            .fold(1, usize::max);
        Ok(Self {
            meshes,
            motions,
            ptcls,
            shapes,
            frames,
        })
    }

    /// How many frames its longest part plays, one at least.
    pub fn frames(&self) -> usize {
        self.frames
    }
}

impl Motion {
    /// All bones, frame by frame.
    pub fn of_frames(frames: impl Iterator<Item = Vec<Mat4>>) -> Self {
        let keys: Vec<Key> = (frames.enumerate())
            .map(|(i, bones)| Key {
                frame: i as f32,
                bones,
            })
            .collect();
        Self {
            bones: keys.first().map_or(0, |key| key.bones.len()),
            frames: keys.len() as u32,
            keys: keys.into(),
            skewed: false,
        }
    }

    /// Spreads the keys over `frames` frames.
    pub fn stretch(&mut self, frames: u32) {
        if self.frames > 1 && frames != self.frames {
            let k = (frames - 1) as f32 / (self.frames - 1) as f32;
            let keys = Arc::make_mut(&mut self.keys);
            keys.iter_mut().for_each(|key| key.frame *= k);
            self.frames = frames;
        }
    }

    /// Interpolate through the final frame interval into the next stride. Some exports
    /// already include its first pose, in which case spread the keys to fill the interval.
    pub fn lead_into(&mut self, next: &Motion) {
        self.finish_stride(next.keys.first().map(|k| k.bones.clone()));
    }

    /// Makes two strides that lead into each other flow: keys between their keys, on a curve
    /// through them. A straight way from one to the next jerks at each.
    pub fn round(&mut self, other: &mut Motion) {
        let (mine, others) = (self.curved(&other.keys), other.curved(&self.keys));
        (self.keys, other.keys) = (mine.into(), others.into());
    }

    /// Its keys and those between them, with the stride `other` before and after it.
    fn curved(&self, other: &[Key]) -> Vec<Key> {
        const PARTS: u32 = 4;
        let old = |k: &Key| (k.frame, k.bones.clone());
        let whole = |k: &Key| Key {
            frame: k.frame,
            bones: k.bones.clone(),
        };
        let (Some(last), true) = (self.keys.last(), self.keys.len() > 2) else {
            return self.keys.iter().map(whole).collect();
        };
        let near = |keys: &[Key], i: usize| {
            let key = keys.get(i).filter(|k| k.bones.len() == self.bones);
            key.map(|k| (k.frame, k.bones.clone()))
        };
        let end = last.frame;
        let mut all: Vec<(f32, Vec<Mat4>)> = Vec::new();
        let ends = other.last().map_or(0.0, |k| k.frame);
        all.push(near(other, other.len().wrapping_sub(2)).map_or_else(
            || old(&self.keys[0]),
            |(frame, bones)| (frame - ends, bones),
        ));
        all.extend(self.keys.iter().map(old));
        all.push(near(other, 1).map_or_else(|| old(last), |(frame, bones)| (frame + end, bones)));
        let mut keys = Vec::new();
        for four in all.windows(4) {
            let [(fa, a), (fb, b), (fc, c), (fd, d)] = four else {
                break;
            };
            let long = fc - fb;
            for part in 0..PARTS {
                let t = part as f32 / PARTS as f32;
                let (t2, t3) = (t * t, t * t * t);
                let way = |p: Mat4, q: Mat4, dt: f32| (q - p) * (long / dt.max(1e-3));
                let bones = (0..self.bones).map(|i| {
                    let (go, come) = (way(a[i], c[i], fc - fa), way(b[i], d[i], fd - fb));
                    b[i] * (2.0 * t3 - 3.0 * t2 + 1.0)
                        + go * (t3 - 2.0 * t2 + t)
                        + c[i] * (3.0 * t2 - 2.0 * t3)
                        + come * (t3 - t2)
                });
                keys.push(Key {
                    frame: fb + long * t,
                    bones: bones.collect(),
                });
            }
        }
        keys.push(whole(last));
        keys
    }

    /// Takes out the one turn about its feet that it makes, for its role to make instead.
    pub fn unwind(&mut self) {
        let turn = -std::f32::consts::TAU / self.frames as f32;
        for key in Arc::make_mut(&mut self.keys) {
            let back = Mat4::from_rotation_z(turn * key.frame);
            for bone in &mut key.bones {
                *bone = back * *bone;
            }
        }
    }

    pub fn close_loop(&mut self) {
        self.finish_stride(self.keys.first().map(|k| k.bones.clone()));
    }

    fn finish_stride(&mut self, first: Option<Vec<Mat4>>) {
        let (Some(last), Some(first)) = (self.keys.last(), first) else {
            return;
        };
        let end = self.frames as f32;
        if self.bones != first.len() || last.frame >= end || self.frames < 2 {
            return;
        }
        if last.frame > 0.0
            && last
                .bones
                .iter()
                .zip(&first)
                .all(|(a, b)| a.abs_diff_eq(*b, 1e-3))
        {
            let scale = end / last.frame;
            for key in Arc::make_mut(&mut self.keys) {
                key.frame *= scale;
            }
        } else {
            Arc::make_mut(&mut self.keys).push(Key {
                frame: end,
                bones: first,
            });
        }
    }

    /// The keyed frames round `frame`, and how far it is from the first to the second, if it is
    /// between two.
    pub fn between(&self, frame: f32) -> Option<(f32, f32, f32)> {
        let next = self.keys.partition_point(|k| k.frame <= frame);
        let (a, b) = (
            self.keys.get(next.checked_sub(1)?)?.frame,
            self.keys.get(next)?.frame,
        );
        Some((a, b, (frame - a) / (b - a))).filter(|&(_, _, t)| t > 0.01)
    }

    /// Bone matrices at any point between frames: element-wise linear interpolation, matching
    /// `Motion_GetMatrix` (C3 stores skinning matrices `M_world * M_bind^-1`, so slerping
    /// rotation independently of translation flings vertices away from the joint pivot).
    pub fn pose(&self, frame: f32, out: &mut Vec<Mat4>) {
        out.clear();
        let Some(last) = self.keys.last() else {
            out.resize(self.bones, Mat4::IDENTITY);
            return;
        };
        let next = self.keys.partition_point(|k| k.frame <= frame);
        let (a, b, t) = if next == self.keys.len() {
            (last, last, 0.0)
        } else if next == 0 {
            (&self.keys[0], &self.keys[0], 0.0)
        } else {
            let (a, b) = (&self.keys[next - 1], &self.keys[next]);
            (
                a,
                b,
                ((frame - a.frame) / (b.frame - a.frame).max(1e-3)).clamp(0.0, 1.0),
            )
        };
        out.extend(a.bones.iter().zip(&b.bones).map(|(a, b)| {
            Mat4::from_cols(
                a.x_axis.lerp(b.x_axis, t),
                a.y_axis.lerp(b.y_axis, t),
                a.z_axis.lerp(b.z_axis, t),
                a.w_axis.lerp(b.w_axis, t),
            )
        }));
    }
}

fn mesh(r: &mut Reader, morphs: usize, tail: usize) -> Result<Mesh> {
    let name = r.string()?;
    r.skip(4)?;
    let opaque_vertices = r.i32()?.max(0) as usize;
    let alpha_vertices = r.i32()?.max(0) as usize;
    let mut vertices = Vec::with_capacity(opaque_vertices + alpha_vertices);
    for _ in 0..opaque_vertices + alpha_vertices {
        let pos = r.vec3()?;
        r.skip(12 * (morphs - 1))?;
        let uv = Vec2::new(r.f32()?, r.f32()?);
        r.skip(4)?;
        let bones = [r.u32()?, r.u32()?];
        let weights = [r.f32()?, r.f32()?];
        r.skip(tail)?;
        vertices.push(Vertex {
            pos,
            uv,
            bones,
            weights,
        });
    }
    // `Phy_Load` sums both counts into one triangle list; many solid meshes (e.g. Bandit 201)
    // store most or all opaque triangles in the second count.
    let opaque = r.i32()?.max(0) as usize;
    let alpha = r.i32()?.max(0) as usize;
    let indices = (0..(opaque + alpha) * 3)
        .map(|_| r.u16())
        .collect::<Result<_>>()?;
    r.string()?;
    r.skip(24)?;
    let initial = r.mat4()?;
    let (mut tex_row, mut alpha_keys, mut draw_keys, mut tex_keys, mut uv_step, mut two_sided) =
        (1, Vec::new(), Vec::new(), Vec::new(), Vec2::ZERO, false);
    // Optional keyframe tail: u32 tex_row, three counted arrays of 16-byte C3Frame
    // (u32 frame, f32 fParam, i32 bParam, i32 nParam), then optional "STEP" + Vec2 uv_step.
    if r.rem() >= 16 {
        tex_row = r.u32()?.max(1);
        let na = r.u32()? as usize;
        for _ in 0..na {
            let (f, a) = (r.u32()? as f32, r.f32()?);
            r.skip(8)?;
            alpha_keys.push((f, a));
        }
        let nd = r.u32()? as usize;
        for _ in 0..nd {
            let f = r.u32()? as f32;
            r.skip(4)?;
            let draw = r.i32()? != 0;
            r.skip(4)?;
            draw_keys.push((f, draw));
        }
        let nt = r.u32()? as usize;
        for _ in 0..nt {
            let f = r.u32()? as f32;
            r.skip(8)?;
            let cell = r.i32()?.max(0) as u32;
            tex_keys.push((f, cell));
        }
        if r.rem() >= 12 && &r.peek4() == b"STEP" {
            r.skip(4)?;
            uv_step = Vec2::new(r.f32()?, r.f32()?);
        }
        if r.rem() >= 4 && &r.peek4() == b"2SID" {
            r.skip(4)?;
            two_sided = true;
        }
    }
    Ok(Mesh {
        name,
        vertices,
        indices,
        initial,
        tex_row,
        alpha_keys,
        draw_keys,
        tex_keys,
        uv_step,
        two_sided,
    })
}

impl Mesh {
    /// Whether its texture moves over it.
    pub fn flows(&self) -> bool {
        self.uv_step != Vec2::ZERO
    }

    pub fn alpha(&self, frame: f32) -> f32 {
        let Some(&last) = self.alpha_keys.last() else {
            return 1.0;
        };
        let next = self.alpha_keys.partition_point(|&(f, _)| f <= frame);
        if next == self.alpha_keys.len() {
            last.1
        } else if next == 0 {
            self.alpha_keys[0].1
        } else {
            let (a, b) = (self.alpha_keys[next - 1], self.alpha_keys[next]);
            let t = ((frame - a.0) / (b.0 - a.0).max(1e-3)).clamp(0.0, 1.0);
            a.1 + (b.1 - a.1) * t
        }
    }

    pub fn visible(&self, frame: f32) -> bool {
        self.draw_keys
            .iter()
            .rfind(|&&(f, _)| f <= frame)
            .is_none_or(|&(_, v)| v)
    }

    pub fn tex_offset(&self, frame: f32, steps: f32) -> Vec2 {
        let grid = if self.tex_row > 1
            && let Some(&(_, cell)) = self.tex_keys.iter().rfind(|&&(f, _)| f <= frame)
        {
            let r = self.tex_row;
            Vec2::new((cell % r) as f32 / r as f32, (cell / r) as f32 / r as f32)
        } else {
            Vec2::ZERO
        };
        grid + self.uv_step * steps
    }
}

fn ptcl(r: &mut Reader, extended: bool) -> Result<Ptcl> {
    let _name = r.string()?;
    let _tex = r.string()?;
    let row = r.u32()?.max(1);
    let mut along = false;
    if extended {
        // PTC3 has a draw mode, a local-matrix flag and twelve floats before the counts.
        along = matches!(r.take(1)?[0], 1 | 4);
        r.skip(1 + 12 * 4)?;
    }
    let max_count = r.u32()? as usize;
    let count = r.u32()? as usize;
    if count > r.rem() / 4 {
        bail!("invalid particle frame count");
    }
    struct RawFrame {
        ids: Vec<u16>,
        pos: Vec<Vec3>,
        age: Vec<f32>,
        size: Vec<f32>,
    }
    let mut raw = Vec::with_capacity(count);
    for _ in 0..count {
        let active = r.u32()? as usize;
        if (extended && active > max_count) || active > r.rem() / 20 {
            bail!("invalid active particle count");
        }
        if active == 0 {
            raw.push(RawFrame {
                ids: Vec::new(),
                pos: Vec::new(),
                age: Vec::new(),
                size: Vec::new(),
            });
        } else {
            let ids = if extended {
                (0..active).map(|_| r.u16()).collect::<Result<_>>()?
            } else {
                Vec::new()
            };
            let mut pos: Vec<Vec3> = (0..active).map(|_| r.vec3()).collect::<Result<_>>()?;
            let age = (0..active).map(|_| r.f32()).collect::<Result<_>>()?;
            let size = (0..active).map(|_| r.f32()).collect::<Result<_>>()?;
            let matrix = r.mat4()?;
            for p in &mut pos {
                *p = matrix.transform_point3(*p);
            }
            raw.push(RawFrame {
                ids,
                pos,
                age,
                size,
            });
        }
    }
    let maps: Vec<_> = if extended {
        let index_ids = |ids: &[u16]| {
            let mut map = std::collections::HashMap::with_capacity(ids.len());
            for (j, &id) in ids.iter().enumerate() {
                map.entry(id).or_insert(j);
            }
            map
        };
        raw.iter().map(|f| index_ids(&f.ids)).collect()
    } else {
        Vec::new()
    };
    let mut frames = Vec::with_capacity(raw.len());
    for (index, pf) in raw.iter().enumerate() {
        let mut out = Vec::with_capacity(pf.pos.len());
        if extended {
            let next_idx = (index + 1).min(raw.len() - 1);
            let last_idx = index.saturating_sub(1);
            let (next, next_map) = (&raw[next_idx], &maps[next_idx]);
            let (last, last_map) = (&raw[last_idx], &maps[last_idx]);
            for k in 0..pf.pos.len() {
                let pos = pf.pos[k];
                let (mut dpos, mut way, mut dage, mut dsize) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
                if let Some(&id) = pf.ids.get(k) {
                    if let Some(&j) = next_map.get(&id) {
                        dpos = next.pos[j] - pos;
                        way = dpos;
                        dsize = next.size[j] - pf.size[k];
                        dage = next.age[j] - pf.age[k];
                    }
                    if way == Vec3::ZERO
                        && let Some(&j) = last_map.get(&id)
                    {
                        way = pos - last.pos[j];
                    }
                }
                out.push(Particle {
                    pos,
                    dpos,
                    way,
                    age: pf.age[k],
                    dage,
                    size: pf.size[k],
                    dsize,
                });
            }
        } else {
            for k in 0..pf.pos.len() {
                out.push(Particle {
                    pos: pf.pos[k],
                    dpos: Vec3::ZERO,
                    way: Vec3::ZERO,
                    age: pf.age[k],
                    dage: 0.0,
                    size: pf.size[k],
                    dsize: 0.0,
                });
            }
        }
        frames.push(out);
    }
    Ok(Ptcl { row, along, frames })
}

fn shape(r: &mut Reader) -> Result<Shape> {
    let _name = r.string()?;
    let line_count = r.u32()? as usize;
    let mut lines = Vec::with_capacity(line_count);
    for _ in 0..line_count {
        let vc = r.u32()? as usize;
        lines.push((0..vc).map(|_| r.vec3()).collect::<Result<_>>()?);
    }
    let _tex = r.string()?;
    let segment = r.u32()?.max(1);
    Ok(Shape {
        lines,
        segment,
        frames: Vec::new(),
    })
}

fn smot(r: &mut Reader) -> Result<Vec<Mat4>> {
    let count = r.u32()? as usize;
    (0..count).map(|_| r.mat4()).collect()
}

fn motion(r: &mut Reader) -> Result<Motion> {
    let bones = r.i32()?.max(0) as usize;
    let frames = r.i32()?.max(0) as u32;
    let from_mat = |m: Mat4| {
        if !m.is_finite() {
            return Mat4::from_scale_rotation_translation(Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
        }
        let lx = m.x_axis.truncate().length_squared();
        let ly = m.y_axis.truncate().length_squared();
        let lz = m.z_axis.truncate().length_squared();
        if lx < 1e-8 && ly < 1e-8 && lz < 1e-8 {
            return Mat4::from_scale_rotation_translation(
                Vec3::ZERO,
                Quat::IDENTITY,
                m.w_axis.truncate(),
            );
        }
        m
    };
    let mut keys = Vec::new();
    let mut skewed = false;
    let tag: [u8; 4] = r.peek4();
    match &tag {
        b"KKEY" | b"XKEY" | b"ZKEY" => {
            r.skip(4)?;
            let count = r.i32()?.max(0) as usize;
            for _ in 0..count {
                let frame = if &tag == b"KKEY" {
                    r.u32()? as f32
                } else {
                    r.u16()? as f32
                };
                let mut list = Vec::with_capacity(bones);
                for _ in 0..bones {
                    list.push(match &tag {
                        b"KKEY" => from_mat(r.mat4()?),
                        b"XKEY" => {
                            let mut c = [0.0f32; 12];
                            for v in &mut c {
                                *v = r.f32()?;
                            }
                            from_mat(Mat4::from_cols_array(&[
                                c[0], c[1], c[2], 0.0, c[3], c[4], c[5], 0.0, c[6], c[7], c[8],
                                0.0, c[9], c[10], c[11], 1.0,
                            ]))
                        }
                        _ => {
                            let q = Quat::from_xyzw(r.f32()?, r.f32()?, r.f32()?, r.f32()?);
                            skewed |= (q.length() - 1.0).abs() > 0.05;
                            let q = q.normalize();
                            Mat4::from_scale_rotation_translation(Vec3::ONE, q, r.vec3()?)
                        }
                    });
                }
                keys.push(Key { frame, bones: list });
            }
        }
        _ => {
            let mut all: Vec<Vec<Mat4>> = (0..frames).map(|_| Vec::with_capacity(bones)).collect();
            for _ in 0..bones {
                for f in all.iter_mut() {
                    f.push(from_mat(r.mat4()?));
                }
            }
            keys = all
                .into_iter()
                .enumerate()
                .map(|(i, bones)| Key {
                    frame: i as f32,
                    bones,
                })
                .collect();
        }
    }
    keys.sort_by(|a, b| a.frame.total_cmp(&b.frame));
    Ok(Motion {
        bones,
        frames,
        keys: keys.into(),
        skewed,
    })
}

struct Reader<'a> {
    d: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn rem(&self) -> usize {
        self.d.len().saturating_sub(self.at)
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let Some(s) = self.d.get(self.at..self.at + n) else {
            bail!("C3 chunk ends early");
        };
        self.at += n;
        Ok(s)
    }
    fn peek4(&self) -> [u8; 4] {
        let mut t = [0; 4];
        if let Some(s) = self.d.get(self.at..self.at + 4) {
            t.copy_from_slice(s);
        }
        t
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    fn vec3(&mut self) -> Result<Vec3> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
    fn mat4(&mut self) -> Result<Mat4> {
        let mut c = [0.0; 16];
        for v in &mut c {
            *v = self.f32()?;
        }
        Ok(Mat4::from_cols_array(&c))
    }
    fn string(&mut self) -> Result<String> {
        let n = self.i32()?.max(0) as usize;
        Ok(self.take(n)?.iter().map(|&b| b as char).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_str(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(&(s.len() as i32).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    }

    fn build_phy_chunk(
        tag: &[u8; 4],
        morphs: usize,
        tail: usize,
        verts: &[Vertex],
        indices: &[u16],
    ) -> Vec<u8> {
        let mut body = Vec::new();
        push_str(&mut body, "part");
        body.extend_from_slice(&0u32.to_le_bytes()); // blend
        body.extend_from_slice(&(verts.len() as i32).to_le_bytes());
        body.extend_from_slice(&0i32.to_le_bytes());
        for v in verts {
            for c in v.pos.to_array() {
                body.extend_from_slice(&c.to_le_bytes());
            }
            body.extend(std::iter::repeat_n(0u8, 12 * (morphs - 1)));
            for c in v.uv.to_array() {
                body.extend_from_slice(&c.to_le_bytes());
            }
            body.extend_from_slice(&0u32.to_le_bytes()); // color
            for b in v.bones {
                body.extend_from_slice(&b.to_le_bytes());
            }
            for w in v.weights {
                body.extend_from_slice(&w.to_le_bytes());
            }
            body.extend(std::iter::repeat_n(0xAAu8, tail));
        }
        body.extend_from_slice(&((indices.len() / 3) as i32).to_le_bytes());
        body.extend_from_slice(&0i32.to_le_bytes());
        for &i in indices {
            body.extend_from_slice(&i.to_le_bytes());
        }
        push_str(&mut body, "tex.dds");
        body.extend_from_slice(&[0u8; 24]);
        for c in Mat4::IDENTITY.to_cols_array() {
            body.extend_from_slice(&c.to_le_bytes());
        }
        let mut chunk = Vec::with_capacity(8 + body.len());
        chunk.extend_from_slice(tag);
        chunk.extend_from_slice(&(body.len() as u32).to_le_bytes());
        chunk.extend_from_slice(&body);
        chunk
    }

    #[test]
    fn c3_phy3_phy4_phy_roundtrip_and_zero_scale_motion_stays_finite() {
        let verts = vec![
            Vertex {
                pos: Vec3::new(1.5, -2.0, 3.25),
                uv: Vec2::new(0.25, 0.75),
                bones: [0, 1],
                weights: [0.6, 0.4],
            },
            Vertex {
                pos: Vec3::new(-4.0, 5.0, 0.5),
                uv: Vec2::new(0.5, 0.1),
                bones: [1, 2],
                weights: [0.8, 0.2],
            },
            Vertex {
                pos: Vec3::new(0.0, 1.0, -3.0),
                uv: Vec2::new(0.9, 0.4),
                bones: [2, 0],
                weights: [1.0, 0.0],
            },
        ];
        let indices = vec![0, 1, 2];
        for (tag, morphs, tail) in [(*b"PHY3", 1, 12), (*b"PHY4", 1, 0), (*b"PHY ", 4, 0)] {
            let mut file = b"MAXFILE C3 00001".to_vec();
            file.extend_from_slice(&build_phy_chunk(&tag, morphs, tail, &verts, &indices));
            let parsed = C3::parse(&file).expect("valid C3");
            assert_eq!(parsed.meshes.len(), 1);
            let m = &parsed.meshes[0];
            assert_eq!(m.indices, indices);
            assert_eq!(m.vertices.len(), verts.len());
            for (got, want) in m.vertices.iter().zip(&verts) {
                assert_eq!(got.pos, want.pos);
                assert_eq!(got.uv, want.uv);
                assert_eq!(got.bones, want.bones);
                assert_eq!(got.weights, want.weights);
            }
        }

        // Regression for zero-scale bone keyframes: sampling at any fractional frame must stay finite.
        let motion = Motion {
            bones: 2,
            frames: 10,
            skewed: false,
            keys: Arc::new(vec![
                Key {
                    frame: 0.0,
                    bones: vec![
                        Mat4::from_scale_rotation_translation(
                            Vec3::ZERO,
                            Quat::IDENTITY,
                            Vec3::ZERO,
                        ),
                        Mat4::from_scale_rotation_translation(
                            Vec3::ONE,
                            Quat::from_rotation_y(0.5),
                            Vec3::X,
                        ),
                    ],
                },
                Key {
                    frame: 5.0,
                    bones: vec![
                        Mat4::from_scale_rotation_translation(
                            Vec3::ONE,
                            Quat::from_rotation_x(1.0),
                            Vec3::Y,
                        ),
                        Mat4::from_scale_rotation_translation(Vec3::ZERO, Quat::IDENTITY, Vec3::Z),
                    ],
                },
                Key {
                    frame: 9.0,
                    bones: vec![
                        Mat4::from_scale_rotation_translation(
                            Vec3::ZERO,
                            Quat::IDENTITY,
                            Vec3::ZERO,
                        ),
                        Mat4::from_scale_rotation_translation(
                            Vec3::splat(2.0),
                            Quat::from_rotation_z(-0.7),
                            Vec3::NEG_X,
                        ),
                    ],
                },
            ]),
        };
        let mut out = Vec::new();
        for step in 0..=100 {
            motion.pose(step as f32 * 0.1, &mut out);
            assert_eq!(out.len(), 2);
            for mat in &out {
                assert!(
                    mat.to_cols_array().iter().all(|v| v.is_finite()),
                    "non-finite matrix at step {step}"
                );
            }
        }
    }

    #[test]
    fn sheared_kkey_motion_preserves_matrix() {
        let sheared = Mat4::from_cols_array(&[
            -0.045, 0.013, -3.0e-5, 0.0, -0.011, -0.072, 4.6e-6, 0.0, -0.0057, 0.0031, -4.1e-6,
            0.0, -85.0, -15.0, -2.6, 1.0,
        ]);
        let mut body = Vec::new();
        body.extend_from_slice(&1i32.to_le_bytes()); // bones
        body.extend_from_slice(&10i32.to_le_bytes()); // frames
        body.extend_from_slice(b"KKEY");
        body.extend_from_slice(&2i32.to_le_bytes()); // key count
        for (frame, mat) in [(0u32, sheared), (10u32, sheared)] {
            body.extend_from_slice(&frame.to_le_bytes());
            for c in mat.to_cols_array() {
                body.extend_from_slice(&c.to_le_bytes());
            }
        }
        let mut file = b"MAXFILE C3 00001".to_vec();
        file.extend_from_slice(b"MOTI");
        file.extend_from_slice(&(body.len() as u32).to_le_bytes());
        file.extend_from_slice(&body);

        let parsed = C3::parse(&file).expect("valid C3");
        assert_eq!(parsed.motions.len(), 1);
        let mut out = Vec::new();
        parsed.motions[0].pose(5.0, &mut out);
        assert_eq!(out.len(), 1);
        let p = Vec3::new(-571_256.0, 79_520.0, 4_328_524.0);
        let got = out[0].transform_point3(p);
        let want = sheared.transform_point3(p);
        assert!((got - want).length() < 1e-2, "got {got:?}, want {want:?}");
    }
}
