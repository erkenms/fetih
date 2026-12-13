use anyhow::{Result, bail};
use glam::{Mat4, Quat, Vec2, Vec3};

pub struct C3 {
    pub meshes: Vec<Mesh>,
    pub motions: Vec<Motion>,
    pub ptcls: Vec<Ptcl>,
    pub shapes: Vec<Shape>,
}

pub struct PtclFrame {
    pub ids: Vec<u16>,
    pub pos: Vec<Vec3>,
    pub age: Vec<f32>,
    pub size: Vec<f32>,
    pub matrix: Mat4,
}

pub struct Ptcl {
    pub row: u32,
    pub frames: Vec<PtclFrame>,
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
    /// Indices before this one are opaque, the rest blended.
    pub opaque_indices: usize,
    pub initial: Mat4,
    tex_row: u32,
    alpha_keys: Vec<(f32, f32)>,
    draw_keys: Vec<(f32, bool)>,
    tex_keys: Vec<(f32, u32)>,
    uv_step: Vec2,
}

#[derive(Clone, Copy)]
struct Bone {
    scale: Vec3,
    rotation: Quat,
    translation: Vec3,
}

struct Key {
    frame: f32,
    bones: Vec<Bone>,
}

pub struct Motion {
    bones: usize,
    pub frames: u32,
    keys: Vec<Key>,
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
        Ok(Self {
            meshes,
            motions,
            ptcls,
            shapes,
        })
    }
}

impl Motion {
    /// Spreads the keys over `frames` frames.
    pub fn stretch(&mut self, frames: u32) {
        if self.frames > 1 && frames != self.frames {
            let k = (frames - 1) as f32 / (self.frames - 1) as f32;
            self.keys.iter_mut().for_each(|key| key.frame *= k);
            self.frames = frames;
        }
    }

    /// Bone matrices at any point between frames: rotations slerp, the rest lerps.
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
            let rotation = if a.scale == Vec3::ZERO {
                b.rotation
            } else if b.scale == Vec3::ZERO {
                a.rotation
            } else {
                a.rotation.slerp(b.rotation, t)
            };
            Mat4::from_scale_rotation_translation(
                a.scale.lerp(b.scale, t),
                rotation,
                a.translation.lerp(b.translation, t),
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
    let opaque = r.i32()?.max(0) as usize;
    let alpha = r.i32()?.max(0) as usize;
    let indices = (0..(opaque + alpha) * 3)
        .map(|_| r.u16())
        .collect::<Result<_>>()?;
    r.string()?;
    r.skip(24)?;
    let initial = r.mat4()?;
    let (mut tex_row, mut alpha_keys, mut draw_keys, mut tex_keys, mut uv_step) =
        (1, Vec::new(), Vec::new(), Vec::new(), Vec2::ZERO);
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
    }
    Ok(Mesh {
        name,
        vertices,
        indices,
        opaque_indices: opaque * 3,
        initial,
        tex_row,
        alpha_keys,
        draw_keys,
        tex_keys,
        uv_step,
    })
}

impl Mesh {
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

    pub fn tex_offset(&self, frame: f32) -> Vec2 {
        let grid = if self.tex_row > 1
            && let Some(&(_, cell)) = self.tex_keys.iter().rfind(|&&(f, _)| f <= frame)
        {
            let r = self.tex_row;
            Vec2::new((cell % r) as f32 / r as f32, (cell / r) as f32 / r as f32)
        } else {
            Vec2::ZERO
        };
        grid + self.uv_step * frame
    }
}

fn ptcl(r: &mut Reader, extended: bool) -> Result<Ptcl> {
    let _name = r.string()?;
    let _tex = r.string()?;
    let row = r.u32()?.max(1);
    if extended {
        // PTC3 has a draw mode, a local-matrix flag and twelve floats before the counts.
        r.skip(2 + 12 * 4)?;
    }
    let max_count = r.u32()? as usize;
    let count = r.u32()? as usize;
    if count > r.rem() / 4 {
        bail!("invalid particle frame count");
    }
    let mut frames = Vec::with_capacity(count);
    for _ in 0..count {
        let active = r.u32()? as usize;
        if (extended && active > max_count) || active > r.rem() / 20 {
            bail!("invalid active particle count");
        }
        if active == 0 {
            frames.push(PtclFrame {
                ids: Vec::new(),
                pos: Vec::new(),
                age: Vec::new(),
                size: Vec::new(),
                matrix: Mat4::IDENTITY,
            });
        } else {
            let ids = if extended { (0..active).map(|_| r.u16()).collect::<Result<_>>()? } else { Vec::new() };
            let pos = (0..active).map(|_| r.vec3()).collect::<Result<_>>()?;
            let age = (0..active).map(|_| r.f32()).collect::<Result<_>>()?;
            let size = (0..active).map(|_| r.f32()).collect::<Result<_>>()?;
            let matrix = r.mat4()?;
            frames.push(PtclFrame {
                ids,
                pos,
                age,
                size,
                matrix,
            });
        }
    }
    Ok(Ptcl { row, frames })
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
        let zero = m.x_axis.truncate().length_squared() < 1e-8
            || m.y_axis.truncate().length_squared() < 1e-8
            || m.z_axis.truncate().length_squared() < 1e-8;
        if zero {
            return Bone {
                scale: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                translation: m.w_axis.truncate(),
            };
        }
        let (scale, rotation, translation) = m.to_scale_rotation_translation();
        Bone {
            scale: if scale.is_finite() { scale } else { Vec3::ZERO },
            rotation: if rotation.is_finite() { rotation } else { Quat::IDENTITY },
            translation: if translation.is_finite() { translation } else { m.w_axis.truncate() },
        }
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
                            Bone {
                                scale: Vec3::ONE,
                                rotation: q,
                                translation: r.vec3()?,
                            }
                        }
                    });
                }
                keys.push(Key { frame, bones: list });
            }
        }
        _ => {
            let mut all: Vec<Vec<Bone>> = (0..frames).map(|_| Vec::with_capacity(bones)).collect();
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
        keys,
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
