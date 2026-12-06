use anyhow::{Result, bail};
use glam::{Mat4, Quat, Vec2, Vec3};

pub struct C3 {
    pub meshes: Vec<Mesh>,
    pub motions: Vec<Motion>,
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
}

#[derive(Clone, Copy)]
pub struct Bone {
    pub scale: Vec3,
    pub rotation: Quat,
    pub translation: Vec3,
}

pub struct Key {
    pub frame: f32,
    pub bones: Vec<Bone>,
}

pub struct Motion {
    pub bones: usize,
    pub frames: u32,
    pub keys: Vec<Key>,
    /// Quaternions stored off unit length: the jumps' left hand, exported mirrored. Their
    /// turns are noise; the places are fine.
    pub skewed: bool,
}

impl C3 {
    pub fn parse(data: &[u8]) -> Result<Self> {
        if !data.starts_with(b"MAXFILE C3") {
            bail!("not a C3 file");
        }
        let (mut meshes, mut motions) = (Vec::new(), Vec::new());
        let mut at = 16;
        while at + 8 <= data.len() {
            let tag = &data[at..at + 4];
            let size = u32::from_le_bytes(data[at + 4..at + 8].try_into()?) as usize;
            let Some(chunk) = data.get(at + 8..at + 8 + size) else {
                bail!("C3 chunk runs past the end");
            };
            let mut r = Reader { d: chunk, at: 0 };
            if tag.starts_with(b"PHY") {
                meshes.push(mesh(&mut r, if tag == b"PHY4" { 1 } else { 4 })?);
            } else if tag == b"MOTI" {
                motions.push(motion(&mut r)?);
            }
            at += 8 + size;
        }
        Ok(Self { meshes, motions })
    }
}

impl Motion {
    /// Bone matrices at any point between frames: rotations slerp, the rest lerps.
    pub fn pose(&self, frame: f32, out: &mut Vec<Mat4>) {
        out.clear();
        let Some(last) = self.keys.last() else {
            out.resize(self.bones, Mat4::IDENTITY);
            return;
        };
        let next = self.keys.iter().position(|k| k.frame > frame);
        let (a, b, t) = match next {
            None => (last, last, 0.0),
            Some(0) => (&self.keys[0], &self.keys[0], 0.0),
            Some(i) => {
                let (a, b) = (&self.keys[i - 1], &self.keys[i]);
                (
                    a,
                    b,
                    ((frame - a.frame) / (b.frame - a.frame).max(1e-3)).clamp(0.0, 1.0),
                )
            }
        };
        out.extend(a.bones.iter().zip(&b.bones).map(|(a, b)| {
            Mat4::from_scale_rotation_translation(
                a.scale.lerp(b.scale, t),
                a.rotation.slerp(b.rotation, t),
                a.translation.lerp(b.translation, t),
            )
        }));
    }
}

fn mesh(r: &mut Reader, morphs: usize) -> Result<Mesh> {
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
    Ok(Mesh {
        name,
        vertices,
        indices,
        opaque_indices: opaque * 3,
        initial,
    })
}

fn motion(r: &mut Reader) -> Result<Motion> {
    let bones = r.i32()?.max(0) as usize;
    let frames = r.i32()?.max(0) as u32;
    let from_mat = |m: Mat4| {
        let (scale, rotation, translation) = m.to_scale_rotation_translation();
        Bone {
            scale,
            rotation,
            translation,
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
                            let c: Vec<f32> = (0..12).map(|_| r.f32()).collect::<Result<_>>()?;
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
