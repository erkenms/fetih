use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{IVec2, Vec2};
use tq::Vfs;
use wgpu::util::DeviceExt;

use crate::air::Gust;
use crate::chasm::{Corner, Slabs};

const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
/// Light past white, for what shines.
const LIGHT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const SAMPLES: u32 = 4;
/// Draws of a soft shadow, one per stencil bit.
const SHADOW_TAPS: u32 = 7;
/// Copies of a hovered role drawn round it for its outline: eight ways, at two widths.
const OUTLINE_TAPS: u32 = 16;
/// View-space units the world's depth range spans around `Frame::depth_origin`.
const DEPTH_SPAN: f32 = 32768.0;

/// View-space depth of a point `lift` pixels above the ground at screen `ground`. The 30° tilt
/// draws the ground at half height: one screen pixel nearer on the ground is √3 units nearer,
/// one pixel up is 1/√3 units nearer.
pub fn ground_depth(ground: Vec2, lift: f32) -> f32 {
    -(ground.y * 3f32.sqrt() + lift / 3f32.sqrt())
}

/// Depth for a view depth; 0 stays in front of all for overlays.
fn depth_at(origin: f32, view: f32) -> f32 {
    (0.5 + (view - origin) / DEPTH_SPAN).clamp(1e-6, 1.0)
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Triangles of one texture; for a role, opaque indices come first.
pub struct Batch {
    pub texture: String,
    pub first: u32,
    pub opaque: u32,
    pub count: u32,
    pub shadow: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Reflection,
    Sprite,
    Orb,
    XpLiquid,
    Shadow,
    Opaque,
    Alpha,
    /// Depth prepass for translucent roles so only their nearest surface blends.
    AlphaDepth,
    EffectAlpha,
    EffectAdd,
    EffectRaw,
    Soft,
    SoftAdd,
    /// What stands before the sky, taken out of the light that comes from it.
    Occluder,
    /// Marks the stencil where the ground is solid; roles' shadows fall only there.
    Ground,
    /// The hovered role's outline, red for a foe, blue for a friend, drawn just under it.
    OutlineFoe,
    OutlineFriend,
}

/// The stencil bit [`Kind::Ground`] sets; the lower bits are shadow taps'.
const GROUND_BIT: u32 = 0x80;

/// How an effect meets what's under it.
#[derive(Clone, Copy, PartialEq)]
pub enum Blend {
    Over,
    Add,
    /// As the original blends sRGB values, where linear light leaves dim or thin art too faint:
    /// `color.r` and `color.g` are the source and destination blends, as Direct3D numbers them.
    Raw,
}

/// How a soft quad (see [`Frame::soft`]) meets what's under it.
#[derive(Clone, Copy, PartialEq)]
pub enum Soft {
    /// Blended over, the texture sampled plainly.
    Over,
    /// Added on, as light.
    Light,
    /// Not drawn: where the texture is solid is ground, for roles' shadows to fall on.
    Ground,
}

#[derive(Clone, Copy)]
struct Draw {
    monster_base: Option<u32>,
    kind: Kind,
    clamp_uv: bool,
    tex_start: u32,
    tex_len: u32,
    first: u32,
    count: u32,
}

#[derive(Default)]
pub struct RoleMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
}

impl RoleMesh {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.batches.clear();
    }
}

#[derive(Default)]
pub struct MonsterMesh {
    pub mesh: RoleMesh,
    pub hull: crate::role::Hull,
    pub min: Vec2,
    pub max: Vec2,
    first: Option<u32>,
}

fn lit(mut v: Vertex, light: f32) -> Vertex {
    for c in &mut v.color[..3] {
        *c *= light;
    }
    v
}

/// One frame's geometry, back to front.
#[derive(Default)]
pub struct Frame {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    draws: Vec<Draw>,
    /// No quad joins the draws before this: they may be moved.
    cut: usize,
    reflections: Vec<(usize, std::ops::Range<u32>, u32)>,
    tex_buf: String,
    /// True if the frame contains 3D/depth-tested draws (roles, effects).
    has_3d: bool,
    /// View depth at the middle of the depth range; the world's camera sets it.
    pub depth_origin: f32,
    pub monsters: Vec<MonsterMesh>,
    placements: Vec<(usize, Vec2, f32, f32)>,
    monster_vertices: u32,
    reused_indices: usize,
    /// Draws before this are the back layers.
    sky: usize,
    /// Draws before this are the ground, which water is drawn into.
    ground: Option<usize>,
    pub role: RoleMesh,
    /// How much brighter than it is the next role is drawn, as one just struck.
    pub glow: f32,
    /// Pixels to a unit, if quads are to start and end on whole pixels.
    pub snap: f32,
    /// Active window origin `(logical, physical)`. Rounding relative to it keeps
    /// internal cell sizes, borders, and item boxes constant while dragging.
    snap_origin: Option<(Vec2, Vec2)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum XpPhase {
    Charging,
    Ready,
    Active,
}

impl Frame {
    /// Its draw calls and triangles.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.draws.len(),
            (self.indices.len() + self.reused_indices) / 3,
        )
    }

    /// Ends the draws so far, and says how many there are.
    pub fn cut(&mut self) -> usize {
        self.cut = self.draws.len();
        self.cut
    }

    /// Puts the draws from `first` on in the order of `ranges`, which hold them all.
    pub fn reorder(&mut self, first: usize, ranges: impl Iterator<Item = std::ops::Range<usize>>) {
        let mut old: Vec<_> = self.draws.drain(first..).map(Some).collect();
        for range in ranges {
            for draw in &mut old[range.start - first..range.end - first] {
                self.draws.extend(draw.take());
            }
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
        self.cut = 0;
        self.reflections.clear();
        self.placements.clear();
        self.monster_vertices = 0;
        self.reused_indices = 0;
        for m in &mut self.monsters {
            m.first = None;
        }
        self.tex_buf.clear();
        self.has_3d = false;
        self.sky = 0;
        self.ground = None;
        self.snap_origin = None;
    }

    #[inline]
    fn push_tex(&mut self, texture: &str) -> (u32, u32) {
        let start = self.tex_buf.len() as u32;
        self.tex_buf.push_str(texture);
        (start, texture.len() as u32)
    }

    #[inline]
    fn draw_tex(&self, d: &Draw) -> &str {
        let start = d.tex_start as usize;
        &self.tex_buf[start..start + d.tex_len as usize]
    }

    /// A draw's vertices, four a quad: what's drawn before any role is all quads.
    fn quads(&self, d: &Draw) -> &[Vertex] {
        &self.vertices[(d.first / 6 * 4) as usize..((d.first + d.count) / 6 * 4) as usize]
    }

    /// Marks the back layers as drawn: what follows stands before them.
    pub fn end_sky(&mut self) {
        self.sky = self.draws.len();
    }

    /// Marks the ground as drawn: what follows stands on it.
    pub fn end_ground(&mut self) {
        self.ground = Some(self.draws.len());
    }

    // The instance index carries the mirror axis in sixteenths of a pixel.
    // The low two bits select the rise across the texture in vs_reflect.
    fn mirror_axis(y: f32, slope: u32) -> u32 {
        ((y * 16.0).round() as u32) << 2 | slope
    }

    pub fn reflect_role(&mut self, start: usize, feet: f32) {
        for (i, d) in self.draws.iter().enumerate().skip(start) {
            if matches!(d.kind, Kind::Opaque | Kind::Alpha) {
                self.reflections
                    .push((i, d.first..d.first + d.count, Self::mirror_axis(feet, 0)));
            }
        }
    }

    pub fn reflect_sprite(&mut self, feet: f32) {
        let texture = self.draw_tex(self.draws.last().unwrap());
        // Only the near rails and piers face the water. Offsets measure the
        // waterline at the left edge from the bottom of each padded texture.
        let axis = match texture.rsplit('/').next().unwrap() {
            "cbridge04.dds" => Self::mirror_axis(feet - 14.0, 2),
            "cbridge05.dds" => Self::mirror_axis(feet - 28.0, 2),
            "cbridge06.dds" => Self::mirror_axis(feet - 40.0, 2),
            "cbridge07.dds" => Self::mirror_axis(feet + 2.0, 2),
            "cbridge08.dds" | "cbridge09.dds" => Self::mirror_axis(feet - 63.0, 1),
            "cbridge10.dds" => Self::mirror_axis(feet - 69.0, 1),
            "cbridge11.dds" => Self::mirror_axis(feet - 53.0, 1),
            "wbridge04.dds" | "wbridge05.dds" | "wbridge06.dds" | "wbridge07.dds" => {
                Self::mirror_axis(feet - 9.0, 2)
            }
            "bridge05.dds" => Self::mirror_axis(feet - 340.0, 3),
            "bridge06.dds" => Self::mirror_axis(feet - 298.0, 3),
            "bridge07.dds" => Self::mirror_axis(feet - 308.0, 3),
            name if name.starts_with("cbridge") || name.starts_with("wbridge") => return,
            _ => Self::mirror_axis(feet, 0),
        };
        // Adjacent sprites sharing a texture can be batched into one draw.
        let end = self.indices.len() as u32;
        self.reflections
            .push((self.draws.len() - 1, end - 6..end, axis));
    }

    pub fn sprite(&mut self, texture: &str, pos: Vec2, size: Vec2) {
        self.quad(texture, pos, size, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    }

    /// Locks pixel snapping relative to `at` (snapped to a whole pixel), returning the previous origin.
    pub fn set_snap_origin(&mut self, at: Vec2) -> Option<(Vec2, Vec2)> {
        let prev = self.snap_origin;
        self.snap_origin = (self.snap > 0.0).then(|| (at, (at * self.snap).round()));
        prev
    }

    pub fn restore_snap_origin(&mut self, prev: Option<(Vec2, Vec2)>) {
        self.snap_origin = prev;
    }

    pub fn snap_point(&self, p: Vec2) -> Vec2 {
        if self.snap <= 0.0 {
            return p;
        }
        let px = match self.snap_origin {
            Some((logical, origin_px)) => origin_px + ((p - logical) * self.snap + 1e-3).round(),
            None => (p * self.snap).round(),
        };
        px / self.snap
    }

    pub fn snap_rect(&self, pos: Vec2, size: Vec2) -> (Vec2, Vec2) {
        if self.snap <= 0.0 {
            return (pos, size);
        }
        let start = self.snap_point(pos);
        (start, self.snap_point(pos + size) - start)
    }

    /// Resolve a logical hairline to whole pixels before insetting a snapped rectangle.
    pub fn hairline(&self) -> f32 {
        if self.snap > 0.0 {
            self.snap.round().max(1.0) / self.snap
        } else {
            1.0
        }
    }

    /// A tinted rectangle showing the texture between `uv` (u0, v0, u1, v1).
    pub fn quad(&mut self, texture: &str, pos: Vec2, size: Vec2, uv: [f32; 4], color: [f32; 4]) {
        let (pos, size) = self.snap_rect(pos, size);
        self.glyph(texture, pos, size, uv, color);
    }

    /// A quad where it falls, even between pixels: a glyph, which text spaces finer than pixels.
    pub fn glyph(&mut self, texture: &str, pos: Vec2, size: Vec2, uv: [f32; 4], color: [f32; 4]) {
        let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        self.quad_points(texture, corners.map(|p| pos + size * p), uv, color);
    }

    /// A glass orb (`fs_orb`): `params` is `[level, trail, slosh, time]`, time negative for mana
    /// (`t = -time - 1`).
    pub fn orb(&mut self, pos: Vec2, size: Vec2, params: [f32; 4]) {
        self.shaded_quad(Kind::Orb, pos, size, [-1.0, -1.0, 1.0, 1.0], params);
    }

    pub fn xp_liquid(&mut self, pos: Vec2, size: Vec2, ratio: f32, phase: XpPhase, time: f32) {
        let end = size.x * ratio;
        let width = size.x;
        let size = if phase == XpPhase::Ready {
            size
        } else {
            Vec2::new((end + 16.0).min(width), size.y)
        };
        self.shaded_quad(
            Kind::XpLiquid,
            pos,
            size,
            [0.0, -1.0, size.x, 1.0],
            [end, width, time, phase as u8 as f32],
        );
    }

    fn shaded_quad(&mut self, kind: Kind, pos: Vec2, size: Vec2, uv: [f32; 4], params: [f32; 4]) {
        let base = self.vertices.len() as u32;
        let corners = [
            (0.0, 0.0, uv[0], uv[1]),
            (1.0, 0.0, uv[2], uv[1]),
            (1.0, 1.0, uv[2], uv[3]),
            (0.0, 1.0, uv[0], uv[3]),
        ];
        for (x, y, u, v) in corners {
            self.vertices.push(Vertex {
                pos: [pos.x + size.x * x, pos.y + size.y * y, 0.0],
                uv: [u, v],
                color: params,
            });
        }
        let first = self.indices.len() as u32;
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        let (tex_start, tex_len) = self.push_tex("white");
        self.draws.push(Draw {
            monster_base: None,
            kind,
            clamp_uv: false,
            tex_start,
            tex_len,
            first,
            count: 6,
        });
    }

    pub(crate) fn diamond(&mut self, center: Vec2, half: Vec2, color: [f32; 4]) {
        let points = [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|p| center + half * p);
        self.quad_points("white", points, [0.0, 0.0, 1.0, 1.0], color);
    }

    pub(crate) fn quad_points(
        &mut self,
        texture: &str,
        points: [Vec2; 4],
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        let base = self.vertices.len() as u32;
        for (p, (x, y)) in points
            .into_iter()
            .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        {
            self.vertices.push(Vertex {
                pos: [p.x, p.y, 0.0],
                uv: [uv[0] + (uv[2] - uv[0]) * x, uv[1] + (uv[3] - uv[1]) * y],
                color,
            });
        }
        let first = self.indices.len() as u32;
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        if let Some(last) = self.draws[self.cut..].last()
            && last.kind == Kind::Sprite
            && self.draw_tex(last) == texture
            && last.first + last.count == first
        {
            self.draws.last_mut().unwrap().count += 6;
            return;
        }
        let (tex_start, tex_len) = self.push_tex(texture);
        self.draws.push(Draw {
            monster_base: None,
            kind: Kind::Sprite,
            clamp_uv: true,
            tex_start,
            tex_len,
            first,
            count: 6,
        });
    }

    /// Quads of a smooth texture, four corners a quad, sampled without sharpening: cheap to
    /// cover the view with.
    pub fn soft(&mut self, texture: &str, soft: Soft, verts: &[Vertex]) {
        if verts.is_empty() {
            return;
        }
        let kind = match soft {
            Soft::Over => Kind::Soft,
            Soft::Light => Kind::SoftAdd,
            Soft::Ground => Kind::Ground,
        };
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        self.vertices.extend_from_slice(verts);
        self.indices.extend(
            (0..verts.len() as u32 / 4).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| base + q * 4 + i)),
        );
        let count = self.indices.len() as u32 - first;
        if let Some(last) = self.draws[self.cut..].last()
            && last.kind == kind
            && self.draw_tex(last) == texture
            && last.first + last.count == first
        {
            self.draws.last_mut().unwrap().count += count;
            return;
        }
        let (tex_start, tex_len) = self.push_tex(texture);
        self.draws.push(Draw {
            monster_base: None,
            kind,
            clamp_uv: true,
            tex_start,
            tex_len,
            first,
            count,
        });
    }

    /// An effect at view depth `depth` meets roles in 3D; with none it lies over all drawn before.
    pub fn effect(
        &mut self,
        texture: &str,
        blend: Blend,
        clamp_uv: bool,
        depth: Option<f32>,
        verts: &[Vertex],
        tris: &[u32],
    ) {
        if tris.is_empty() {
            return;
        }
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        let origin = self.depth_origin;
        self.vertices.extend(verts.iter().copied().map(|mut v| {
            v.pos[2] = depth.map_or(0.0, |d| depth_at(origin, d + v.pos[2]));
            v
        }));
        self.indices.extend(tris.iter().map(|&i| base + i));
        self.has_3d = true;
        let (tex_start, tex_len) = self.push_tex(texture);
        self.draws.push(Draw {
            monster_base: None,
            kind: match blend {
                Blend::Over => Kind::EffectAlpha,
                Blend::Add => Kind::EffectAdd,
                Blend::Raw => Kind::EffectRaw,
            },
            clamp_uv,
            tex_start,
            tex_len,
            first,
            count: tris.len() as u32,
        });
    }

    /// Keep the positive side of a line through a flat, uniformly tinted effect.
    pub fn clip_effect(&mut self, first: usize, distance: impl Fn(Vec2) -> f32) {
        let Some(draw) = self.draws.get(first) else {
            return;
        };
        let source = self.indices.split_off(draw.first as usize);
        let mut triangles = source.as_chunks::<3>().0.iter();
        for draw in &mut self.draws[first..] {
            draw.first = self.indices.len() as u32;
            for &[a, b, c] in triangles.by_ref().take(draw.count as usize / 3) {
                let mut polygon = [0; 4];
                let mut n = 0;
                for (i, j) in [(a, b), (b, c), (c, a)] {
                    let u = self.vertices[i as usize];
                    let v = self.vertices[j as usize];
                    let du = distance(Vec2::new(u.pos[0], u.pos[1]));
                    let dv = distance(Vec2::new(v.pos[0], v.pos[1]));
                    if du >= 0.0 {
                        polygon[n] = i;
                        n += 1;
                    }
                    if du * dv < 0.0 {
                        let t = du / (du - dv);
                        polygon[n] = self.vertices.len() as u32;
                        n += 1;
                        self.vertices.push(Vertex {
                            pos: std::array::from_fn(|k| u.pos[k] + (v.pos[k] - u.pos[k]) * t),
                            uv: Vec2::from(u.uv).lerp(v.uv.into(), t).into(),
                            color: u.color,
                        });
                    }
                }
                for k in 2..n {
                    self.indices
                        .extend([polygon[0], polygon[k - 1], polygon[k]]);
                }
            }
            draw.count = self.indices.len() as u32 - draw.first;
        }
    }

    /// Outlines the role drawn from draw `from` on, as League of Legends marks what the mouse
    /// is on: its copies, shifted round it in one colour, go after its shadow and before it, so
    /// it covers them but for a rim.
    pub fn outline(&mut self, from: usize, foe: bool) {
        let kind = if foe {
            Kind::OutlineFoe
        } else {
            Kind::OutlineFriend
        };
        let shells: Vec<Draw> = self.draws[from..]
            .iter()
            .filter(|d| matches!(d.kind, Kind::Opaque | Kind::Alpha))
            .map(|d| Draw { kind, ..*d })
            .collect();
        let at = from
            + self.draws[from..]
                .iter()
                .take_while(|d| d.kind == Kind::Shadow)
                .count();
        let n = shells.len();
        self.draws.splice(at..at, shells);
        for r in &mut self.reflections {
            if r.0 >= at {
                r.0 += n;
            }
        }
    }

    pub fn take_role(&mut self, depth: f32) {
        let mut mesh = std::mem::take(&mut self.role);
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        let origin = self.depth_origin;
        let light = 1.0 + std::mem::take(&mut self.glow);
        self.vertices.extend(mesh.vertices.drain(..).map(|mut v| {
            v.pos[2] = depth_at(origin, depth + v.pos[2]);
            lit(v, light)
        }));
        self.indices
            .extend(mesh.indices.drain(..).map(|i| i + base));
        self.role_draws(&mesh.batches, first, None);
        mesh.batches.clear();
        self.role = mesh;
    }

    pub fn monster(&mut self, slot: usize, at: Vec2, depth: f32) {
        let m = &mut self.monsters[slot];
        let first = if let Some(first) = m.first {
            self.reused_indices += m.mesh.indices.len();
            first
        } else {
            let first = self.indices.len() as u32;
            self.indices.extend_from_slice(&m.mesh.indices);
            m.first = Some(first);
            first
        };
        let batches = std::mem::take(&mut m.mesh.batches);
        let base = self.monster_vertices;
        self.monster_vertices += m.mesh.vertices.len() as u32;
        let light = 1.0 + std::mem::take(&mut self.glow);
        self.placements.push((slot, at, depth, light));
        self.role_draws(&batches, first, Some(base));
        self.monsters[slot].mesh.batches = batches;
    }

    /// The vertices of the monsters, each pose moved to every place it stands.
    fn placed_monsters(&self) -> impl Iterator<Item = Vertex> {
        let origin = self.depth_origin;
        self.placements
            .iter()
            .flat_map(move |&(slot, at, depth, light)| {
                self.monsters[slot].mesh.vertices.iter().map(move |&v| {
                    let mut p = v;
                    p.pos[0] += at.x;
                    p.pos[1] += at.y;
                    p.pos[2] = depth_at(origin, depth + p.pos[2]);
                    lit(p, light)
                })
            })
    }

    fn base(&self, draw: &Draw) -> i32 {
        draw.monster_base
            .map_or(0, |i| self.vertices.len() as i32 + i as i32)
    }

    fn role_draws(&mut self, batches: &[Batch], first: u32, monster_base: Option<u32>) {
        if !batches.is_empty() {
            self.has_3d = true;
        }
        for pass in [Kind::Shadow, Kind::Opaque, Kind::AlphaDepth, Kind::Alpha] {
            for b in batches {
                let (start, count) = match pass {
                    Kind::Shadow if b.shadow => (0, b.count),
                    Kind::Opaque if !b.shadow => (0, b.opaque),
                    Kind::Alpha | Kind::AlphaDepth if !b.shadow => (b.opaque, b.count - b.opaque),
                    _ => continue,
                };
                if count > 0 {
                    let (tex_start, tex_len) = self.push_tex(&b.texture);
                    self.draws.push(Draw {
                        monster_base,
                        kind: pass,
                        clamp_uv: false,
                        tex_start,
                        tex_len,
                        first: first + b.first + start,
                        count,
                    });
                }
            }
        }
    }
}

#[test]
fn clipped_effect_keeps_texture_aligned_at_the_wall() {
    let mut frame = Frame::default();
    let verts = [[0., 0.], [1., 0.], [0., 1.]].map(|uv| Vertex {
        pos: [uv[0], uv[1], 0.],
        uv,
        color: [1.; 4],
    });
    frame.effect("exit", Blend::Over, false, None, &verts, &[0, 1, 2]);
    frame.clip_effect(0, |p| 0.5 - p.x);
    assert_eq!(frame.draws[0].count, 6);
    for i in frame.indices {
        let v = frame.vertices[i as usize];
        assert!(v.pos[0] <= 0.5);
        assert_eq!(v.uv, [v.pos[0], v.pos[1]]);
    }
}

#[test]
fn shared_mesh_keeps_each_placement_and_resets_between_frames() {
    let mut frame = Frame::default();
    frame.monsters.push(MonsterMesh::default());
    let mesh = &mut frame.monsters[0].mesh;
    mesh.vertices = vec![Vertex::zeroed(); 3];
    mesh.indices = vec![0, 1, 2];
    mesh.batches.push(Batch {
        texture: "test".into(),
        first: 0,
        count: 3,
        opaque: 3,
        shadow: false,
    });
    for _ in 0..2 {
        frame.clear();
        frame.monster(0, Vec2::X, 0.0);
        frame.sprite("tile", Vec2::ZERO, Vec2::ONE);
        frame.monster(0, Vec2::Y, 1.0);
        assert_eq!(frame.counts(), (3, 4));
        assert_eq!(frame.indices.len(), 9);
        assert_eq!(frame.base(&frame.draws[0]), 4);
        assert_eq!(frame.base(&frame.draws[1]), 0);
        assert_eq!(frame.base(&frame.draws[2]), 7);
        assert_eq!(frame.draws[0].first, frame.draws[2].first);
        let vertices: Vec<_> = frame.placed_monsters().collect();
        assert_eq!(vertices.len(), 6);
        assert_eq!(vertices[0].pos, [1.0, 0.0, depth_at(0.0, 0.0)]);
        assert_eq!(vertices[3].pos, [0.0, 1.0, depth_at(0.0, 1.0)]);
    }
}

#[test]
fn batched_sprites_keep_separate_reflection_axes() {
    let mut frame = Frame::default();
    for y in [10.0, 20.0] {
        frame.sprite("tree", Vec2::Y * y, Vec2::ONE);
        frame.reflect_sprite(y + 1.0);
    }
    assert_eq!(frame.draws.len(), 1);
    assert_eq!(frame.reflections, [(0, 0..6, 11 * 64), (0, 6..12, 21 * 64)]);
    frame.clear();
    assert!(frame.reflections.is_empty());
}

pub struct Camera {
    pub origin: Vec2,
    pub scale: f32,
}

/// The renderer's settings, as the developer panel sets them.
#[derive(Clone, Copy, PartialEq)]
pub struct Graphics {
    /// The edge-adaptive filter for magnified textures; plain bilinear without.
    pub filter: bool,
    /// Alpha-to-coverage on role cut-outs; a hard cut without.
    pub smooth_edges: bool,
    /// Sharpening of a magnified world, 0 to 1.
    pub sharpen: f32,
    /// Times each role triangle edge is cut and bent onto its curve.
    pub smoothing: u32,
    /// Directional light and rim light on roles, 0 to 1.
    pub light: f32,
    pub rim: f32,
    /// Ripples, glints and foam on the map's water, 0 to 1.
    pub water: f32,
    /// Penumbra of role shadows, 0 to 1.
    pub soft_shadows: f32,
    /// Cloud shadows drifting over the world, 0 to 1.
    pub clouds: f32,
    /// Dust and flying sand of a sandstorm, 0 to 1.
    pub sand: f32,
    /// Colour grade: vibrance, contrast, warm light and vignette, 0 to 1.
    pub grade: f32,
    /// Frames wait for the display's refresh.
    pub vsync: bool,
}

impl Default for Graphics {
    fn default() -> Self {
        Self {
            filter: true,
            smooth_edges: true,
            sharpen: 0.85,
            smoothing: 2,
            light: 0.6,
            rim: 0.35,
            water: 1.0,
            soft_shadows: 0.6,
            clouds: 1.0,
            sand: 1.0,
            grade: 0.5,
            vsync: true,
        }
    }
}

enum Slot {
    Loading,
    Ready {
        group: wgpu::BindGroup,
        size: Vec2,
        /// The picture within the texture (u0, v0, u1, v1), inside a border of its neighbours.
        uv: [f32; 4],
        used: u64,
    },
    Missing,
}

type LoadedTexture = (String, Option<(Levels, Vec2, [f32; 4])>);

pub struct Gfx {
    pub device: wgpu::Device,
    queue: wgpu::Queue,
    texture_layout: wgpu::BindGroupLayout,
    clamp: wgpu::BindGroup,
    repeat: wgpu::BindGroup,
    camera_layout: wgpu::BindGroupLayout,
    layers: Vec<Layer>,
    pipelines: HashMap<u8, wgpu::RenderPipeline>,
    /// 1x non-MSAA pipelines (no depth/stencil) for 2D UI/HUD overlays drawn directly onto `target`.
    pipelines_1x: HashMap<u8, wgpu::RenderPipeline>,
    textures: HashMap<String, Slot>,
    requests: Sender<String>,
    /// Each texture's levels and the size it's drawn at, which an upscaled copy keeps.
    loaded: Receiver<LoadedTexture>,
    /// Whether the loaders take the pack's upscaled copies.
    targets: Option<Targets>,
    finish: wgpu::RenderPipeline,
    finish_1x: wgpu::RenderPipeline,
    slab: wgpu::RenderPipeline,
    void: wgpu::RenderPipeline,
    fill: wgpu::RenderPipeline,
    show: wgpu::RenderPipeline,
    /// What shines in a stage, its shafts, and those with its glow.
    light: [wgpu::RenderPipeline; 3],
    stage: Option<Stage>,
    slab_corners: wgpu::Buffer,
    cloud_shade: wgpu::TextureView,
    cloud_shade_pipeline: wgpu::RenderPipeline,
    cloud_shade_view: CloudView,
    water_sky: wgpu::TextureView,
    water_sky_pipeline: wgpu::RenderPipeline,
    water_sky_view: CloudView,
    prepare_water: wgpu::RenderPipeline,
    /// Clear part of the kept ground and of its classification.
    wipe_ground: wgpu::RenderPipeline,
    wipe_water: wgpu::RenderPipeline,
    waves: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    water_quads: Vec<[f32; 2]>,
    water_quads_buf: wgpu::Buffer,
    /// Whether the current viewport overlaps any water cell.
    pub water_in_view: bool,
    /// The map whose water mask is up, and the mask.
    water_mask: Option<WaterMask>,
    finish_layout: wgpu::BindGroupLayout,
    daylight_passes: Vec<wgpu::RenderPipeline>,
    veil: wgpu::RenderPipeline,
    /// The finish's inputs for the veil, which reads none of them.
    veil_inputs: wgpu::BindGroup,
    /// Water mask, noise, and precomputed sandstorm carried factor.
    mask_layout: wgpu::BindGroupLayout,
    noise: wgpu::TextureView,
    /// The noise's height, small enough for the GPU's cache where foam reads it far apart.
    heights: wgpu::TextureView,
    noise_group: wgpu::BindGroup,
    mask_fallback: wgpu::BindGroup,
    /// One per stencil bit: each draws its share of a soft shadow once per pixel.
    shadows: Vec<wgpu::RenderPipeline>,
    scene: wgpu::Buffer,
    scene_group: wgpu::BindGroup,
    /// Milliseconds, for what moves on its own (water, clouds).
    pub now: f64,
    /// World pixels the view moves up or down over a frame, smeared over the world.
    pub blur: f32,
    /// How far the world's colour has drained, 0 to 1.
    pub pale: f32,
    /// The gust a hero arrives in: how far it has come over the view left behind, and how far
    /// it has passed on over the new one.
    pub front: Option<(Gust, [f32; 2])>,
    /// The ground in slabs, in an arrival over a chasm.
    pub slabs: Option<Slabs>,
    pub daylight: Option<Daylight>,
    /// Whether the last frame's world is still in its target, rather than drawn straight out.
    finished: bool,
    /// Role cut-outs without alpha to coverage.
    opaque_cut: wgpu::RenderPipeline,
    look: Graphics,
    /// Textures read from the client's files, which an upscaled copy can stand in for.
    files: std::collections::HashSet<String>,
    glyphs: GlyphAtlas,
    tick: u64,
    /// Pictures asked for while still loading, counted up: a window that asked for one waits.
    waiting: u64,
    /// The windows shown, by name, with the last tick each was, as one shown stays, and since
    /// when it is.
    windows: HashMap<String, (u64, f64)>,
    clock: f64,
    /// Whether frames follow each other closely enough for a window to fade in.
    flowing: bool,
}

const WINDOW_FADE_MS: f64 = 110.0;

/// Where a window's draws begin in a [`Frame`], to take them back while it waits for a picture.
pub struct Window {
    name: String,
    waiting: u64,
    draws: usize,
    vertices: usize,
    indices: usize,
    tex_buf: usize,
    /// The draw before, which the window's first quad may have joined.
    last: Option<u32>,
    has_3d: bool,
}

/// The shaders' `Scene`, whose last four say how the kept pictures are wrapped.
const SCENE_FLOATS: usize = 40;
const ATLAS_SIZE: u32 = 1024;
pub const GLYPH_ATLAS: &str = "glyph_atlas";
const WATER_BLOCK: u32 = 4;
/// The clouds' pictures, in texels; the shaders name them too.
const WATER_SKY_SIZE: u32 = 128;
const CLOUD_SHADE_SIZE: u32 = 560;
/// Ground pixels past the view that waves can bend its reflection of the sky to.
const WATER_SKY_REACH: Vec2 = Vec2::new(1000.0, 1600.0);
/// Ground pixels round what a clouds' picture must show, for the view to move over.
const CLOUD_PAD: f32 = 64.0;
/// Milliseconds a clouds' picture lasts, and the mean drift of `cumulus`'s layers in ground
/// pixels a second: they differ by a third of a pixel over that time.
const CLOUD_HOLD_MS: f64 = 100.0;
const CLOUD_WIND: Vec2 = Vec2::new(37.6, 16.4);
/// Screen pixels a world pixel must take for waves at half the view's size to look the same.
const HALF_WAVES_SCALE: f32 = 0.8;
/// What the waves bend, light and colour.
const WAVE_FORMATS: [wgpu::TextureFormat; 3] = [
    wgpu::TextureFormat::Rgba16Float,
    wgpu::TextureFormat::Rgba8Unorm,
    wgpu::TextureFormat::Rgba8UnormSrgb,
];
/// Frames it takes to classify the whole view again while something moves under the ground.
const STALE_FRAMES: i32 = 16;

/// A picture of the clouds kept over frames: they change slowly, so the wind only carries it
/// along till it's drawn again.
#[derive(Clone, Copy, Default)]
struct CloudView {
    min: Vec2,
    span: Vec2,
    scale: f32,
    at: f64,
}

impl CloudView {
    /// Shows `span` ground pixels from `min`: whether it's to be drawn again, and its corner now.
    fn show(&mut self, min: Vec2, span: Vec2, scale: f32, now: f64) -> (bool, Vec2) {
        let age = now - self.at;
        let corner = self.min + CLOUD_WIND * (age / 1000.0) as f32;
        if self.scale == scale
            && (0.0..CLOUD_HOLD_MS).contains(&age)
            && corner.cmple(min).all()
            && (corner + self.span).cmpge(min + span).all()
        {
            return (false, corner);
        }
        *self = Self {
            min: min - CLOUD_PAD,
            span: span + 2.0 * CLOUD_PAD,
            scale,
            at: now,
        };
        (true, self.min)
    }
}

struct WaterMask {
    map: net::MapId,
    group: wgpu::BindGroup,
    size: (u32, u32),
    /// 4x4 cell occupancy grid for skipping dry screen regions in water passes.
    blocks: Vec<bool>,
    blocks_w: u32,
    blocks_h: u32,
}

struct GlyphAtlas {
    tex: wgpu::Texture,
    /// `(font_name, px_bits, glyph_index)` -> `[u0, v0, u1, v1]` in `tex`.
    rects: HashMap<(&'static str, u32, u16), [f32; 4]>,
    x: u32,
    y: u32,
    row_h: u32,
}

/// View pixels: left, top, right, bottom.
type Rect = [i32; 4];

fn clip(r: Rect, size: IVec2) -> Option<Rect> {
    let r = [r[0].max(0), r[1].max(0), r[2].min(size.x), r[3].min(size.y)];
    (r[0] < r[2] && r[1] < r[3]).then_some(r)
}

/// What a view that moved by `step` shows for the first time with `depth` pixels past it.
fn exposed(step: IVec2, depth: IVec2, size: IVec2) -> [Rect; 2] {
    let side = |step: i32, depth: i32, size: i32| {
        if step > 0 {
            (size - depth - step, size - depth)
        } else {
            (depth, depth - step)
        }
    };
    let (x0, x1) = side(step.x, depth.x, size.x);
    let (y0, y1) = side(step.y, depth.y, size.y);
    [[x0, 0, x1, size.y], [0, y0, size.x, y1]]
}

/// Where `r` is in a picture of the view that wraps round, its corner at `off`: up to four
/// parts, each with how many times it wrapped (bit 0 across, bit 1 down).
fn wrapped(r: Rect, off: IVec2, size: IVec2) -> impl Iterator<Item = (u32, Rect)> {
    (0..4).filter_map(move |turn| {
        let by = off - IVec2::new(turn & 1, turn >> 1) * size;
        let r = [r[0] + by.x, r[1] + by.y, r[2] + by.x, r[3] + by.y];
        clip(r, size).map(|r| (turn as u32, r))
    })
}

fn set_scissor(pass: &mut wgpu::RenderPass, [x0, y0, x1, y1]: Rect) {
    let [x, y, w, h] = [x0, y0, x1 - x0, y1 - y0].map(|v| v as u32);
    pass.set_scissor_rect(x, y, w, h);
}

/// The view pixels `vertices` can touch.
fn bounds(vertices: &[Vertex], camera: &Camera) -> Rect {
    let (mut min, mut max) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    for v in vertices {
        let p = (Vec2::new(v.pos[0], v.pos[1]) - camera.origin) * camera.scale;
        (min, max) = (min.min(p), max.max(p));
    }
    let (min, max) = (min.floor().as_ivec2(), max.ceil().as_ivec2());
    [min.x - 1, min.y - 1, max.x + 1, max.y + 1]
}

/// What the ground and its classification keep over frames. Each is a picture the size of the
/// view that wraps round, so as the view moves only what it newly shows is drawn.
#[derive(Default)]
struct GroundCache {
    view: Option<GroundView>,
    tiles: Vec<(wgpu::BindGroup, [Vertex; 4])>,
    /// The world pixel at the corner of the ground's picture, and of its classification's.
    zero: [IVec2; 2],
    /// Rows to classify again since something moved under the ground, and the next, in world
    /// pixels.
    stale: i32,
    row: i32,
}

#[derive(Clone, Copy, PartialEq)]
struct GroundView {
    /// The view's corner, and the world pixel there.
    origin: Vec2,
    at: IVec2,
    scale: f32,
    filter: bool,
    map: net::MapId,
    water: f32,
}

/// What's to be drawn again of the ground, and classified again.
struct Redraw {
    ground: Vec<Rect>,
    water: Vec<Rect>,
}

impl GroundCache {
    fn update(
        &mut self,
        frame: &Frame,
        draws: &[Draw],
        textures: &HashMap<String, Slot>,
        camera: &Camera,
        view: GroundView,
        size: IVec2,
    ) -> Redraw {
        let mut tiles = Vec::with_capacity(self.tiles.len() + 8);
        // Light and shade behind the ground change all the time.
        let mut alive = false;
        for d in draws {
            let Some(Slot::Ready { group, .. }) = textures.get(frame.draw_tex(d)) else {
                continue;
            };
            if d.kind != Kind::Sprite || !d.clamp_uv {
                alive = true;
                continue;
            }
            for quad in frame.quads(d).as_chunks::<4>().0 {
                tiles.push((group.clone(), *quad));
            }
        }
        let old_tiles = std::mem::replace(&mut self.tiles, tiles);
        let old = self.view.replace(view);
        let all = [0, 0, size.x, size.y];
        // A view between pixels can't be moved by whole ones.
        let whole = |v: &GroundView| (v.origin * v.scale).distance(v.at.as_vec2()) < 0.05;
        let step = old
            .filter(|old| {
                let moved = GroundView {
                    origin: view.origin,
                    at: view.at,
                    ..*old
                };
                moved == view && (old.origin == view.origin || whole(old) && whole(&view))
            })
            .map(|old| view.at - old.at)
            .filter(|step| step.abs().cmplt(size).all());
        let Some(step) = step else {
            self.zero = [view.at; 2];
            self.stale = 0;
            return Redraw {
                ground: vec![all],
                water: vec![all],
            };
        };

        // `classify` looks about each pixel for foam, for a pond's green and for open water. Near
        // the view's edge it makes do with what's there, so it looks again as each comes in full.
        let depth = |x: f32, y: f32| (Vec2::new(x, y) * view.scale).ceil().as_ivec2() + 2;
        let reach = depth(112.0, 88.0);
        let depths = [4.0, 8.0, 12.0, 16.0, 20.0, 24.0].map(|d| depth(d, d));
        let mut ground = exposed(step, IVec2::ZERO, size).to_vec();
        let mut water = ground.clone();
        let depths = depths.into_iter().chain([reach]);
        water.extend(depths.flat_map(|d| exposed(step, d, size)));
        let mut used = vec![false; old_tiles.len()];
        let mut next = 0;
        let mut moved = alive;
        let mut change = |quad: &[Vertex; 4], classify: bool| {
            let r = bounds(quad, camera);
            ground.push(r);
            if classify && clip(r, size).is_some() {
                let [x0, y0, x1, y1] = r;
                water.push([x0 - reach.x, y0 - reach.y, x1 + reach.x, y1 + reach.y]);
            }
        };
        for tile in &self.tiles {
            let (group, quad) = tile;
            if let Some(i) = old_tiles[next..].iter().position(|old| old == tile) {
                next += i + 1;
                used[next - 1] = true;
                continue;
            }
            // A layer behind the ground that rolls or follows the view.
            let near = |old: &[Vertex; 4]| {
                let by = Vec2::from_slice(&old[0].pos) - Vec2::from_slice(&quad[0].pos);
                by.abs().max_element() < 32.0
            };
            let same = |(i, (g, old)): (usize, &(wgpu::BindGroup, [Vertex; 4]))| {
                !used[i] && g == group && near(old)
            };
            if let Some(i) = old_tiles.iter().enumerate().position(same) {
                used[i] = true;
                moved = true;
                change(&old_tiles[i].1, false);
                change(quad, false);
            } else {
                change(quad, true);
            }
        }
        for (_, (_, quad)) in used.iter().zip(&old_tiles).filter(|(used, _)| !**used) {
            change(quad, true);
        }

        // What shows through the ground barely changes what's water, so a band at a time will do.
        if moved {
            self.stale = size.y;
        }
        if self.stale > 0 {
            let top = (self.row - view.at.y).rem_euclid(size.y);
            let rows = (size.y / STALE_FRAMES + 1).min(size.y - top);
            water.push([0, top, size.x, top + rows]);
            self.row = view.at.y + top + rows;
            self.stale -= rows;
        }
        let settle = |rects: Vec<Rect>, zero: &mut IVec2| {
            let rects: Vec<Rect> = rects.into_iter().filter_map(|r| clip(r, size)).collect();
            let area = |r: &Rect| i64::from(r[2] - r[0]) * i64::from(r[3] - r[1]);
            if rects.iter().map(area).sum::<i64>() * 4 < area(&all) * 3 {
                return rects;
            }
            *zero = view.at;
            vec![all]
        };
        if alive {
            ground.push(all);
        }
        Redraw {
            ground: settle(ground, &mut self.zero[0]),
            water: settle(water, &mut self.zero[1]),
        }
    }

    /// Where the view's corner is in the ground's picture, and in its classification's.
    fn offsets(&self, at: IVec2, size: IVec2) -> [IVec2; 2] {
        self.zero.map(|zero| (at - zero).rem_euclid(size))
    }
}

/// What the water is drawn from.
struct Prepared {
    /// Where the water is (see `classify`).
    classes: wgpu::TextureView,
    waves: [wgpu::TextureView; 3],
    /// Screen pixels a texel of the waves is wide.
    step: u32,
    inputs: wgpu::BindGroup,
}

/// The daylight's textures: the back layers where nothing stands before them (alpha), their
/// bright parts smeared a little and then far away from the sun, and blurred a little and widely.
const OPEN: usize = 0;
const STREAKS: usize = 1;
const BEAMS: usize = 2;
const RIM: usize = 3;
const SPILL: usize = 4;
/// What a wood's arrival does to the view, at half its size: what the world is multiplied by
/// (and how bright the shafts are), and the foliage put over it.
const VEIL: usize = 5;
const VEIL_WOOD: usize = 6;
/// The passes after [`OPEN`]: what each reads, what it makes, and how (in [`LIGHT`]).
const DAYLIGHT_PASSES: [(usize, usize, &str); 4] = [
    (OPEN, STREAKS, "streaks"),
    (STREAKS, BEAMS, "beams"),
    (OPEN, RIM, "rim"),
    (RIM, SPILL, "spill"),
];

/// Daylight coming from the back layers through what stands before them.
#[derive(Clone, Copy)]
pub struct Daylight {
    /// Where the sun stands, in world pixels.
    pub sun: Vec2,
    /// How much of it the clouds let through, 0 to 1.
    pub strength: f32,
    /// How much of the view it's for, 0 to 1.
    pub amount: f32,
}

struct Targets {
    cache: GroundCache,
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// The world resolved, to sharpen into `color`.
    world: wgpu::TextureView,
    world_group: wgpu::BindGroup,
    /// The daylight's textures, by [`OPEN`] to [`SPILL`], each with a group to read it.
    light: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    /// The world as it last was on the map left behind.
    left: Option<wgpu::BindGroup>,
    ground: wgpu::TextureView,
    reflection: wgpu::TextureView,
    prepared: Option<Prepared>,
    ground_group: wgpu::BindGroup,
    /// The view's camera for each part of the ground's wrapped picture.
    turns: [(wgpu::Buffer, wgpu::BindGroup); 4],
}

/// Where an arrival over a chasm is drawn, before its light is put on it.
struct Stage {
    size: (u32, u32),
    color: wgpu::TextureView,
    scene: wgpu::TextureView,
    /// The void, half as large: its cliffs cost the most and are soft.
    void: wgpu::TextureView,
    void_group: wgpu::BindGroup,
    /// The views left and reached, finished once, as slabs overlap.
    shown: [(wgpu::TextureView, wgpu::BindGroup); 2],
    /// A quarter as large.
    light: [wgpu::TextureView; 3],
    /// What each of `Gfx::light` reads, then the finish.
    groups: [wgpu::BindGroup; 4],
}

/// A texture's levels, full size first, back to back, in its GPU format.
pub struct Levels {
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    count: u32,
    data: Vec<u8>,
}

impl Levels {
    pub fn rgba(img: &tq::tex::Rgba) -> Self {
        let mips = tq::tex::mips(img);
        let data = mips.iter().flat_map(|l| l.pixels.iter().copied()).collect();
        Self {
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            width: img.width,
            height: img.height,
            count: mips.len() as u32,
            data,
        }
    }
}

/// A camera and buffers for one frame drawn on top of the last.
struct Layer {
    camera: wgpu::Buffer,
    group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl Gfx {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, vfs: Arc<Vfs>) -> Self {
        let (requests, jobs) = channel::<String>();
        let (done, loaded) = channel();
        let jobs = Arc::new(Mutex::new(jobs));
        let bc = device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        for _ in 0..4 {
            let (jobs, done, vfs) = (jobs.clone(), done.clone(), vfs.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok(path) = jobs.lock().unwrap().recv() else {
                        break;
                    };
                    let img = if bc && let Some(copy) = vfs.hd(&path) {
                        let (w, h) = copy.original;
                        let size = Vec2::new(w as f32, h as f32);
                        let (u, v) = (
                            copy.border as f32 / copy.width as f32,
                            copy.border as f32 / copy.height as f32,
                        );
                        let levels = Levels {
                            format: wgpu::TextureFormat::Bc7RgbaUnormSrgb,
                            width: copy.width,
                            height: copy.height,
                            count: copy.width.max(copy.height).ilog2() + 1,
                            data: copy.data,
                        };
                        Some((levels, size, [u, v, 1.0 - u, 1.0 - v]))
                    } else {
                        vfs.picture(&path)
                            .filter(|img| img.width > 0 && img.height > 0)
                            .map(|img| {
                                let size = Vec2::new(img.width as f32, img.height as f32);
                                (Levels::rgba(&img), size, [0.0, 0.0, 1.0, 1.0])
                            })
                    };
                    if done.send((path, img)).is_err() {
                        break;
                    }
                }
            });
        }

        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[texture_entry(0)],
        });
        let sampler_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            }],
        });
        let camera_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let sampler_group = |mode| {
            let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: mode,
                address_mode_v: mode,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &sampler_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                }],
            })
        };
        let clamp = sampler_group(wgpu::AddressMode::ClampToEdge);
        let repeat = sampler_group(wgpu::AddressMode::Repeat);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[
                Some(&camera_layout),
                Some(&texture_layout),
                Some(&sampler_layout),
            ],
            immediate_size: 0,
        });
        let blend = Some(wgpu::BlendState::ALPHA_BLENDING);
        let additive = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::SrcAlpha,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        });
        let hide = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let occlude = Some(wgpu::BlendState {
            color: hide,
            alpha: hide,
        });
        // What `fs_raw` leaves to blending: its colour plus what's under it times its factor.
        let raw = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let raw_dual = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Src1,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        });
        let dual = device
            .features()
            .contains(wgpu::Features::DUAL_SOURCE_BLENDING)
            .then(|| {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: None,
                    source: wgpu::ShaderSource::Wgsl(
                        ["enable dual_source_blending;", SHADER, DUAL_SHADER]
                            .concat()
                            .into(),
                    ),
                })
            });
        let mut pipelines = HashMap::new();
        let mut opaque_cut = None;
        let mut shadows = Vec::new();
        let list = [
            (
                Kind::Sprite,
                "fs_sprite",
                blend,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::Orb,
                "fs_orb",
                blend,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::XpLiquid,
                "fs_xp_liquid",
                blend,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::Opaque,
                "fs_opaque",
                None,
                true,
                wgpu::CompareFunction::Less,
            ),
            (
                Kind::Opaque,
                "fs_opaque_cut",
                None,
                true,
                wgpu::CompareFunction::Less,
            ),
            (
                Kind::Alpha,
                "fs_alpha",
                blend,
                false,
                wgpu::CompareFunction::LessEqual,
            ),
            (
                Kind::AlphaDepth,
                "fs_alpha_depth",
                None,
                true,
                wgpu::CompareFunction::Less,
            ),
            (
                Kind::EffectAlpha,
                "fs_sprite",
                blend,
                false,
                wgpu::CompareFunction::LessEqual,
            ),
            (
                Kind::EffectAdd,
                "fs_sprite",
                additive,
                false,
                wgpu::CompareFunction::LessEqual,
            ),
            if dual.is_some() {
                (
                    Kind::EffectRaw,
                    "fs_raw_dual",
                    raw_dual,
                    false,
                    wgpu::CompareFunction::LessEqual,
                )
            } else {
                (
                    Kind::EffectRaw,
                    "fs_raw",
                    raw,
                    false,
                    wgpu::CompareFunction::LessEqual,
                )
            },
            (
                Kind::Soft,
                "fs_soft",
                blend,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::SoftAdd,
                "fs_soft",
                additive,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::Ground,
                "fs_ground",
                None,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::OutlineFoe,
                "fs_outline_foe",
                blend,
                false,
                wgpu::CompareFunction::Always,
            ),
            (
                Kind::OutlineFriend,
                "fs_outline_friend",
                blend,
                false,
                wgpu::CompareFunction::Always,
            ),
        ]
        .map(|(kind, fs, blend, depth_write, depth_cmp)| {
            (kind, fs, blend, depth_write, depth_cmp, None)
        });
        let soft = (0..SHADOW_TAPS).map(|bit| {
            (
                Kind::Shadow,
                "fs_shadow",
                blend,
                false,
                wgpu::CompareFunction::Always,
                Some(bit),
            )
        });
        for (kind, fs, blend, depth_write, depth_cmp, stencil) in list.into_iter().chain(soft) {
            // A tap draws on the ground where its bit is still clear and sets it, so shadows
            // that overlap darken once per tap, not once per role.
            let (face, read_mask, write_mask) = match stencil {
                Some(bit) => (
                    wgpu::StencilFaceState {
                        compare: wgpu::CompareFunction::Equal,
                        fail_op: wgpu::StencilOperation::Keep,
                        depth_fail_op: wgpu::StencilOperation::Keep,
                        pass_op: wgpu::StencilOperation::Invert,
                    },
                    GROUND_BIT | 1u32 << bit,
                    1u32 << bit,
                ),
                None if kind == Kind::Ground => (
                    wgpu::StencilFaceState {
                        compare: wgpu::CompareFunction::Always,
                        fail_op: wgpu::StencilOperation::Keep,
                        depth_fail_op: wgpu::StencilOperation::Keep,
                        pass_op: wgpu::StencilOperation::Replace,
                    },
                    0,
                    GROUND_BIT,
                ),
                None => (wgpu::StencilFaceState::IGNORE, 0xFF, 0xFF),
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(
                        if matches!(kind, Kind::OutlineFoe | Kind::OutlineFriend) {
                            "vs_outline"
                        } else {
                            "vs"
                        },
                    ),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4],
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: dual.as_ref().filter(|_| fs == "fs_raw_dual").unwrap_or(&shader),
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend,
                        write_mask: if matches!(kind, Kind::AlphaDepth | Kind::Ground) {
                            wgpu::ColorWrites::empty()
                        } else {
                            wgpu::ColorWrites::ALL
                        },
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(depth_cmp),
                    stencil: wgpu::StencilState {
                        front: face,
                        back: face,
                        read_mask,
                        write_mask,
                    },
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    // Cut-out edges of role meshes come out smooth, at their sharpened alpha.
                    alpha_to_coverage_enabled: fs == "fs_opaque",
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            });
            if fs == "fs_opaque_cut" {
                opaque_cut = Some(pipeline);
            } else if kind == Kind::Shadow {
                shadows.push(pipeline);
            } else {
                pipelines.insert(kind as u8, pipeline);
            }
        }
        let mut pipelines_1x = HashMap::new();
        for (kind, fs, blend) in [
            (Kind::Reflection, "fs_soft", blend),
            (Kind::Sprite, "fs_sprite", blend),
            (Kind::Orb, "fs_orb", blend),
            (Kind::XpLiquid, "fs_xp_liquid", blend),
            (Kind::Soft, "fs_soft", blend),
            (Kind::SoftAdd, "fs_soft", additive),
            (Kind::Occluder, "fs_occluder", occlude),
        ] {
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if kind == Kind::Reflection { "vs_reflect" } else { "vs" }),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4],
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
            pipelines_1x.insert(kind as u8, pipeline);
        }
        let quad_layout = [wgpu::VertexBufferLayout {
            array_stride: 8,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            }],
        }];
        let screen_pass = |source: &str,
                           layouts: &[Option<&wgpu::BindGroupLayout>],
                           samples: u32,
                           depth: bool,
                           quad: bool,
                           entry: &str,
                           formats: &[wgpu::TextureFormat]| {
            let targets: Vec<_> = formats.iter().map(|&f| Some(f.into())).collect();
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(if quad { "vs_quad" } else { "vs" }),
                    compilation_options: Default::default(),
                    buffers: if quad { &quad_layout } else { &[] },
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &targets,
                }),
                primitive: Default::default(),
                depth_stencil: depth.then_some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let water_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[texture_entry(0), texture_entry(1)],
        });
        let mask_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[0, 1, 2, 3].map(texture_entry),
        });
        let noise_texels = noise_texture();
        let noise = device
            .create_texture_with_data(
                &queue,
                &wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: NOISE_SIZE,
                        height: NOISE_SIZE,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &noise_texels,
            )
            .create_view(&Default::default());
        let heights = device
            .create_texture_with_data(
                &queue,
                &wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: HEIGHTS_SIZE,
                        height: HEIGHTS_SIZE,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &small_heights(&noise_texels),
            )
            .create_view(&Default::default());
        let carried_one = device
            .create_texture_with_data(
                &queue,
                &wgpu::TextureDescriptor {
                    label: Some("Sand carried fallback"),
                    size: wgpu::Extent3d {
                        width: 1,
                        height: 1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &[255],
            )
            .create_view(&Default::default());
        let noise_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &water_layout,
            entries: &[0, 1].map(|binding| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(&noise),
            }),
        });
        let mask_fallback = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &mask_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&noise),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&noise),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&carried_one),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&heights),
                },
            ],
        });
        let finish_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[0, 1, 2, 3, 4, 5, 6, 7].map(texture_entry),
        });
        let light_src = format!("{COMMON}{DAYLIGHT}");
        let daylight_passes = DAYLIGHT_PASSES
            .map(|(_, _, entry)| {
                screen_pass(
                    &light_src,
                    &[&texture_layout, &camera_layout, &sampler_layout].map(Some),
                    1,
                    false,
                    false,
                    entry,
                    &[LIGHT],
                )
            })
            .into();
        let finish_src = format!("{COMMON}{FINISH}");
        let finish_layouts = [
            &finish_layout,
            &camera_layout,
            &mask_layout,
            &sampler_layout,
        ]
        .map(Some);
        let finish = screen_pass(
            &finish_src,
            &finish_layouts,
            SAMPLES,
            false,
            false,
            "fs",
            &[COLOR],
        );
        let finish_1x = screen_pass(
            &finish_src,
            &finish_layouts,
            1,
            false,
            false,
            "fs",
            &[COLOR],
        );
        let slab = {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Slabs"),
                source: wgpu::ShaderSource::Wgsl(finish_src.as_str().into()),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &finish_layouts,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Slabs"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_slab"),
                    compilation_options: Default::default(),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: size_of::<Corner>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x2, 2 => Float32x4, 3 => Float32,
                            4 => Float32x3
                        ],
                    }],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_slab"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: LIGHT,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let light_pass = |entry, samples| {
            screen_pass(
                &finish_src,
                &finish_layouts,
                samples,
                false,
                false,
                entry,
                &[LIGHT],
            )
        };
        let void = light_pass("fs_void", 1);
        let fill = light_pass("fs_fill", SAMPLES);
        let show = light_pass("fs_show", 1);
        let veil = screen_pass(
            &finish_src,
            &finish_layouts,
            1,
            false,
            false,
            "fs_veil",
            &[LIGHT, LIGHT],
        );
        let light = ["fs_bright", "fs_rays", "fs_glow"].map(|entry| light_pass(entry, 1));
        let slab_corners = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Slabs"),
            size: 16,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let cached_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[0, 1, 2, 3, 4, 5, 6].map(texture_entry),
        });
        let make_lut = |label, dim, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: dim,
                        height: dim,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let cloud_shade = make_lut(
            "Cloud shade LUT",
            CLOUD_SHADE_SIZE,
            wgpu::TextureFormat::Rgba8Unorm,
        );
        let veil_inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &finish_layout,
            entries: &[0, 1, 2, 3, 4, 5, 6, 7].map(|binding| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(&cloud_shade),
            }),
        });
        let water_sky = make_lut(
            "Water sky LUT",
            WATER_SKY_SIZE,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        );
        let src = format!("{COMMON}{WATER}{CLOUDS}");
        let layouts = [
            &texture_layout,
            &camera_layout,
            &mask_layout,
            &sampler_layout,
        ]
        .map(Some);
        let cached_layouts = [
            &cached_layout,
            &camera_layout,
            &mask_layout,
            &sampler_layout,
        ]
        .map(Some);
        let sky_layouts = [&water_layout, &camera_layout, &mask_layout, &sampler_layout].map(Some);
        let cloud_shade_pipeline = screen_pass(
            &src,
            &sky_layouts,
            1,
            false,
            false,
            "cloud_lut",
            &[wgpu::TextureFormat::Rgba8Unorm],
        );
        let water_sky_pipeline = screen_pass(
            &src,
            &sky_layouts,
            1,
            false,
            false,
            "sky_lut",
            &[wgpu::TextureFormat::Rgba8UnormSrgb],
        );
        let prepare_water = screen_pass(
            &src,
            &layouts,
            1,
            false,
            true,
            "prepare",
            &[wgpu::TextureFormat::Rgba8Unorm],
        );
        let wipe = |entry, format| screen_pass(&src, &[], 1, false, false, entry, &[format]);
        let wipe_ground = wipe("wipe_ground", COLOR);
        let wipe_water = wipe("wipe_water", wgpu::TextureFormat::Rgba8Unorm);
        let waves = screen_pass(&src, &sky_layouts, 1, false, true, "waves", &WAVE_FORMATS);
        let water = screen_pass(&src, &cached_layouts, SAMPLES, true, false, "fs", &[COLOR]);
        let water_quads_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 4096,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: SCENE_FLOATS as u64 * 4,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let scene_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene.as_entire_binding(),
            }],
        });
        let atlas_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(GLYPH_ATLAS),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let atlas_view = atlas_tex.create_view(&Default::default());
        let atlas_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(GLYPH_ATLAS),
            layout: &texture_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&atlas_view),
            }],
        });
        let mut gfx = Self {
            device,
            queue,
            texture_layout,
            clamp,
            repeat,
            camera_layout,
            layers: Vec::new(),
            pipelines,
            pipelines_1x,
            textures: HashMap::new(),
            requests,
            loaded,
            targets: None,
            finish,
            finish_1x,
            slab,
            void,
            fill,
            show,
            light,
            stage: None,
            slab_corners,
            cloud_shade,
            cloud_shade_pipeline,
            cloud_shade_view: CloudView::default(),
            water_sky,
            water_sky_pipeline,
            water_sky_view: CloudView::default(),
            prepare_water,
            wipe_ground,
            wipe_water,
            waves,
            water,
            water_quads: Vec::new(),
            water_quads_buf,
            water_in_view: true,
            water_mask: None,
            finish_layout,
            daylight_passes,
            veil,
            veil_inputs,
            mask_layout,
            noise,
            heights,
            noise_group,
            mask_fallback,
            shadows,
            scene,
            scene_group,
            now: 0.0,
            blur: 0.0,
            pale: 0.0,
            front: None,
            daylight: None,
            slabs: None,
            finished: false,
            opaque_cut: opaque_cut.unwrap(),
            look: Graphics::default(),
            files: Default::default(),
            glyphs: GlyphAtlas {
                tex: atlas_tex,
                rects: HashMap::new(),
                x: 1,
                y: 1,
                row_h: 0,
            },
            tick: 0,
            waiting: 0,
            windows: HashMap::new(),
            clock: 0.0,
            flowing: false,
        };
        gfx.upload(
            "white",
            &tq::tex::Rgba {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
            },
        );
        gfx.textures.insert(
            GLYPH_ATLAS.to_string(),
            Slot::Ready {
                group: atlas_group,
                size: Vec2::splat(ATLAS_SIZE as f32),
                uv: [0.0, 0.0, 1.0, 1.0],
                used: 0,
            },
        );
        gfx
    }

    /// The textures read from the client's files, by path.
    pub fn loaded(&self) -> impl Iterator<Item = &String> {
        self.textures
            .iter()
            .filter(|(_, slot)| matches!(slot, Slot::Ready { .. }))
            .map(|(path, _)| path)
            .filter(|p| p.contains('/'))
    }

    /// The texture's size once loaded; asks for it otherwise.
    pub fn texture_size(&mut self, path: &str) -> Option<Vec2> {
        self.ground_tile(path).map(|(size, _)| size)
    }

    /// Makes a texture from pixels made here.
    pub fn upload(&mut self, key: &str, img: &tq::tex::Rgba) {
        self.upload_levels(key, &Levels::rgba(img));
    }

    pub fn upload_levels(&mut self, key: &str, levels: &Levels) {
        let size = Vec2::new(levels.width as f32, levels.height as f32);
        let slot = self.slot(levels, size, [0.0, 0.0, 1.0, 1.0]);
        self.textures.insert(key.to_string(), slot);
    }

    /// Packs a rasterized glyph into the shared glyph atlas and returns its UV rectangle.
    pub fn glyph_uv(
        &mut self,
        font: &'static str,
        px: f32,
        glyph: u16,
        rasterize: impl FnOnce() -> (u32, u32, Vec<u8>),
    ) -> [f32; 4] {
        let key = (font, px.to_bits(), glyph);
        if let Some(&uv) = self.glyphs.rects.get(&key) {
            return uv;
        }
        let (w, h, rgba) = rasterize();
        let a = &mut self.glyphs;
        if a.x + w + 1 > ATLAS_SIZE {
            a.x = 1;
            a.y += a.row_h + 1;
            a.row_h = 0;
        }
        if a.y + h + 1 > ATLAS_SIZE {
            a.rects.clear();
            a.x = 1;
            a.y = 1;
            a.row_h = 0;
        }
        let (gx, gy) = (a.x, a.y);
        a.x += w + 1;
        a.row_h = a.row_h.max(h);
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &a.tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: gx, y: gy, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let inv = 1.0 / ATLAS_SIZE as f32;
        let uv = [
            gx as f32 * inv,
            gy as f32 * inv,
            (gx + w) as f32 * inv,
            (gy + h) as f32 * inv,
        ];
        a.rects.insert(key, uv);
        uv
    }

    pub fn has(&self, key: &str) -> bool {
        matches!(self.textures.get(key), Some(Slot::Ready { .. }))
    }

    pub fn remove(&mut self, key: &str) {
        self.textures.remove(key);
    }

    pub fn textures(&self) -> usize {
        self.textures
            .values()
            .filter(|s| matches!(s, Slot::Ready { .. }))
            .count()
    }

    pub fn loading(&self) -> usize {
        self.textures
            .values()
            .filter(|s| matches!(s, Slot::Loading))
            .count()
    }

    pub fn receive(&mut self) {
        while let Ok((path, img)) = self.loaded.try_recv() {
            let slot = match img {
                Some((levels, size, uv)) => self.slot(&levels, size, uv),
                None => Slot::Missing,
            };
            self.files.insert(path.clone());
            self.textures.insert(path, slot);
        }
        if self.tick > 180 && self.tick.is_multiple_of(60) {
            let tick = self.tick;
            let files = &mut self.files;
            self.textures.retain(|k, s| {
                !matches!(s, Slot::Ready { used, .. } if tick - *used > 180 && files.remove(k))
            });
            self.windows.retain(|_, (shown, _)| tick - *shown <= 1);
        }
    }

    /// A ground tile's size and where its picture is in its texture.
    pub fn ground_tile(&mut self, path: &str) -> Option<(Vec2, [f32; 4])> {
        match self.textures.get_mut(path) {
            Some(Slot::Ready { size, uv, used, .. }) => {
                *used = self.tick;
                Some((*size, *uv))
            }
            Some(Slot::Loading) => {
                self.waiting += 1;
                None
            }
            Some(Slot::Missing) => None,
            None => {
                self.waiting += 1;
                self.textures.insert(path.to_string(), Slot::Loading);
                let _ = self.requests.send(path.to_string());
                None
            }
        }
    }

    /// Tells the windows the time, each frame before the first.
    pub fn set_clock(&mut self, now: f64) {
        if now != self.clock {
            self.flowing = (0.0..100.0).contains(&(now - self.clock));
            self.clock = now;
        }
    }

    /// Starts window `name` in `f`, a frame of quads over the world: see [`Gfx::end_window`].
    pub fn begin_window(&self, f: &Frame, name: &str) -> Window {
        Window {
            name: name.to_string(),
            waiting: self.waiting,
            draws: f.draws.len(),
            vertices: f.vertices.len(),
            indices: f.indices.len(),
            tex_buf: f.tex_buf.len(),
            last: f.draws.last().map(|d| d.count),
            has_3d: f.has_3d,
        }
    }

    /// Takes back what the window drew since [`Gfx::begin_window`] while any picture it asked for
    /// is still loading, so its frame, icons and words come in together and none stands in the
    /// air without the frame under it. Then it fades in, and stays while it's drawn each frame.
    pub fn end_window(&mut self, f: &mut Frame, w: Window) {
        if f.draws.len() == w.draws && f.draws.last().map(|d| d.count) == w.last {
            return;
        }
        let shown = self
            .windows
            .get(&w.name)
            .filter(|&&(tick, _)| self.tick - tick <= 1)
            .map(|&(_, since)| since);
        if shown.is_some() || self.waiting == w.waiting {
            let fresh = if self.flowing {
                self.clock
            } else {
                f64::NEG_INFINITY
            };
            let since = shown.unwrap_or(fresh);
            self.windows.insert(w.name, (self.tick, since));
            let come = ((self.clock - since) / WINDOW_FADE_MS) as f32;
            if come < 1.0 {
                let come = 1.0 - (1.0 - come) * (1.0 - come);
                for v in &mut f.vertices[w.vertices..] {
                    v.color[3] *= come;
                }
                // What is solid can't fade: it waits for the window to be nearly there.
                if come < 0.8 {
                    let solid = [Kind::Shadow, Kind::Opaque, Kind::AlphaDepth, Kind::Alpha];
                    for d in &mut f.draws[w.draws..] {
                        if solid.contains(&d.kind) {
                            d.count = 0;
                        }
                    }
                }
            }
            return;
        }
        f.draws.truncate(w.draws);
        if let (Some(d), Some(count)) = (f.draws.last_mut(), w.last) {
            d.count = count;
        }
        f.vertices.truncate(w.vertices);
        f.indices.truncate(w.indices);
        f.tex_buf.truncate(w.tex_buf);
        f.has_3d = w.has_3d;
    }

    pub fn look(&self) -> &Graphics {
        &self.look
    }

    /// Takes the panel's settings.
    pub fn set_look(&mut self, look: Graphics) {
        self.look = look;
    }

    /// Puts up the map's water: coverage and distance to shore. `mask` is only
    /// called for a map not already up.
    pub fn set_water(&mut self, map: net::MapId, size: (u32, u32), mask: impl FnOnce() -> Vec<u8>) {
        if self.water_mask.as_ref().is_some_and(|w| w.map == map) {
            return;
        }
        let (rgba, blocks, blocks_w, blocks_h) = enrich_water_mask(size, &mask());
        let (carried, carried_w, carried_h) = build_carried_map(size, &rgba);
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &rgba,
        );
        let view = tex.create_view(&Default::default());
        let carried_tex = self
            .device
            .create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: Some("Sand carried LUT"),
                    size: wgpu::Extent3d {
                        width: carried_w,
                        height: carried_h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &carried,
            )
            .create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.mask_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&self.noise),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&carried_tex),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.heights),
                },
            ],
        });
        self.water_mask = Some(WaterMask {
            map,
            group,
            size,
            blocks,
            blocks_w,
            blocks_h,
        });
    }

    fn finish_on(&self, camera: &Camera) -> bool {
        let g = &self.look;
        (camera.scale > 1.0 && g.sharpen > 0.0)
            || g.clouds > 0.0
            || g.sand > 0.0
            || g.grade > 0.0
            || self.blur > 0.0
            || self.pale > 0.0
            || self.front.is_some()
            || self.daylight.is_some()
    }

    fn slot(&self, levels: &Levels, size: Vec2, uv: [f32; 4]) -> Slot {
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: levels.width,
                    height: levels.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels.count,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: levels.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &levels.data,
        );
        let view = tex.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.texture_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        Slot::Ready {
            group,
            size,
            uv,
            used: self.tick,
        }
    }

    /// Quarter-size, the veil half: all that's read from them is smooth.
    fn light_targets(&self, size: (u32, u32)) -> Vec<(wgpu::TextureView, wgpu::BindGroup)> {
        [OPEN, STREAKS, BEAMS, RIM, SPILL, VEIL, VEIL_WOOD]
            .map(|i| {
                let part = if i >= VEIL { 2 } else { 4 };
                let view = self
                    .device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("Daylight"),
                        size: wgpu::Extent3d {
                            width: size.0.div_ceil(part),
                            height: size.1.div_ceil(part),
                            depth_or_array_layers: 1,
                        },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: if i == OPEN { COLOR } else { LIGHT },
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    })
                    .create_view(&Default::default());
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &self.texture_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    }],
                });
                (view, group)
            })
            .into()
    }

    fn world_target(
        &self,
        size: (u32, u32),
        light: &[(wgpu::TextureView, wgpu::BindGroup)],
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        let view = self
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COLOR,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.finish_layout,
            entries: &[
                (0, &view),
                (1, &self.cloud_shade),
                (2, &light[OPEN].0),
                (3, &light[BEAMS].0),
                (4, &light[RIM].0),
                (5, &light[SPILL].0),
                (6, &light[VEIL].0),
                (7, &light[VEIL_WOOD].0),
            ]
            .map(|(binding, view)| wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            }),
        });
        (view, group)
    }

    fn camera_buffer(&self) -> (wgpu::Buffer, wgpu::BindGroup) {
        let camera = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera.as_entire_binding(),
            }],
        });
        (camera, group)
    }

    /// Keeps the last frame's world for the gust in `front` to sweep over.
    pub fn keep_view(&mut self) {
        let Some(t) = &self.targets else {
            return;
        };
        let (world, group) = self.world_target(t.size, &t.light);
        let targets = self.targets.as_mut().unwrap();
        targets.world = world;
        let left = std::mem::replace(&mut targets.world_group, group);
        targets.left = self.finished.then_some(left);
    }

    /// Whether the view left behind is still to be seen.
    pub fn keeps_view(&self) -> bool {
        self.targets.as_ref().is_some_and(|t| t.left.is_some())
    }

    /// The world's last touch, over the whole of `pass`.
    fn draw_finish(&self, pass: &mut wgpu::RenderPass, targets: &Targets, one: bool) {
        pass.set_pipeline(if one { &self.finish_1x } else { &self.finish });
        let world = targets.left.as_ref().unwrap_or(&targets.world_group);
        let stage = self.stage.as_ref().filter(|_| self.slabs.is_some());
        self.bind_finish(pass, stage.map_or(world, |s| &s.groups[3]));
        pass.draw(0..3, 0..1);
    }

    fn bind_finish(&self, pass: &mut wgpu::RenderPass, input: &wgpu::BindGroup) {
        pass.set_bind_group(0, input, &[]);
        pass.set_bind_group(1, &self.scene_group, &[]);
        pass.set_bind_group(
            2,
            self.water_mask
                .as_ref()
                .map_or(&self.mask_fallback, |w| &w.group),
            &[],
        );
        pass.set_bind_group(3, &self.repeat, &[]);
    }

    fn new_stage(&self, size: (u32, u32)) -> Stage {
        let make = |(width, height): (u32, u32), sample_count| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("Stage"),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format: LIGHT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let scene = make(size, 1);
        let light = [(); 3].map(|()| make((size.0.div_ceil(4), size.1.div_ceil(4)), 1));
        let void = make((size.0.div_ceil(2), size.1.div_ceil(2)), 1);
        let [left, reached] = [(); 2].map(|()| make(size, 1));
        let reads = [
            [&left, &left],
            [&reached, &reached],
            [&void, &void],
            [&scene, &scene],
            [&light[0], &light[0]],
            [&light[1], &light[0]],
            [&scene, &light[2]],
        ];
        let [left_group, reached_group, void_group, groups @ ..] = reads.map(|views| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.finish_layout,
                // No daylight is read on the stage.
                entries: &[0, 1, 2, 3, 4, 5, 6, 7].map(|i| wgpu::BindGroupEntry {
                    binding: i as u32,
                    resource: wgpu::BindingResource::TextureView(
                        views.get(i).copied().unwrap_or(&self.cloud_shade),
                    ),
                }),
            })
        });
        Stage {
            size,
            color: make(size, SAMPLES),
            scene,
            void,
            void_group,
            shown: [(left, left_group), (reached, reached_group)],
            light,
            groups,
        }
    }

    /// The slabs over the void, and the light that comes up between them.
    fn draw_stage(&self, encoder: &mut wgpu::CommandEncoder) {
        let (Some(slabs), Some(stage), Some(targets)) = (&self.slabs, &self.stage, &self.targets)
        else {
            return;
        };
        let begin = |encoder: &mut wgpu::CommandEncoder, view, resolve_target| {
            encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Stage"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: match resolve_target {
                                Some(_) => wgpu::StoreOp::Discard,
                                None => wgpu::StoreOp::Store,
                            },
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime()
        };
        for ((view, _), group) in stage
            .shown
            .iter()
            .zip([targets.left.as_ref(), Some(&targets.world_group)])
        {
            let Some(group) = group else { continue };
            let mut pass = begin(encoder, view, None);
            pass.set_pipeline(&self.show);
            self.bind_finish(&mut pass, group);
            pass.draw(0..3, 0..1);
        }
        let mut pass = begin(encoder, &stage.void, None);
        pass.set_pipeline(&self.void);
        self.bind_finish(&mut pass, &targets.world_group);
        pass.draw(0..3, 0..1);
        drop(pass);
        let mut pass = begin(encoder, &stage.color, Some(&stage.scene));
        pass.set_pipeline(&self.fill);
        self.bind_finish(&mut pass, &stage.void_group);
        pass.draw(0..3, 0..1);
        let [(_, left), (_, reached)] = &stage.shown;
        pass.set_bind_group(0, reached, &[]);
        pass.set_pipeline(&self.slab);
        pass.set_vertex_buffer(0, self.slab_corners.slice(..));
        let [old, new, near] = slabs.starts;
        pass.draw(0..old, 0..1);
        if targets.left.is_some() {
            pass.set_bind_group(0, left, &[]);
            pass.draw(old..new, 0..1);
            pass.set_bind_group(0, reached, &[]);
        }
        pass.draw(new..near, 0..1);
        pass.draw(near..slabs.corners.len() as u32, 0..1);
        drop(pass);
        for (i, pipeline) in self.light.iter().enumerate() {
            let mut pass = begin(encoder, &stage.light[i], None);
            pass.set_pipeline(pipeline);
            self.bind_finish(&mut pass, &stage.groups[i]);
            pass.draw(0..3, 0..1);
        }
    }

    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        size: (u32, u32),
        layers: &[(&Camera, &Frame)],
    ) {
        self.tick += 1;
        let make_target = |size: (u32, u32), format, samples, usage| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let half = (size.0.div_ceil(2), size.1.div_ceil(2));
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let light = self.light_targets(size);
            let (world, world_group) = self.world_target(size, &light);
            let ground = make_target(size, COLOR, 1, wgpu::TextureUsages::TEXTURE_BINDING);
            // Half-resolution reflections: wave distortion hides 2x upsampling and cuts fillrate 4x.
            let reflection = make_target(half, COLOR, 1, wgpu::TextureUsages::TEXTURE_BINDING);
            let ground_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.texture_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&ground),
                }],
            });
            self.targets = Some(Targets {
                cache: GroundCache::default(),
                ground,
                reflection,
                prepared: None,
                ground_group,
                size,
                color: make_target(size, COLOR, SAMPLES, wgpu::TextureUsages::empty()),
                depth: make_target(size, DEPTH, SAMPLES, wgpu::TextureUsages::empty()),
                world,
                world_group,
                light,
                left: None,
                turns: std::array::from_fn(|_| self.camera_buffer()),
            });
        }
        while self.layers.len() < layers.len() {
            let buffer = |usage, size| {
                self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size,
                    usage,
                    mapped_at_creation: false,
                })
            };
            let (camera, group) = self.camera_buffer();
            self.layers.push(Layer {
                camera,
                group,
                vertices: buffer(
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    16 << 10,
                ),
                indices: buffer(
                    wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    8 << 10,
                ),
            });
        }
        let mut front = self.front;
        let left = self.targets.as_mut().unwrap();
        if front.is_none_or(|(gust, [gathered, passed])| match gust {
            // The new ground starts under the old.
            Gust::Chasm => passed > 0.2,
            _ => gathered >= 1.0,
        }) {
            left.left = None;
        } else if left.left.is_none() {
            // Nothing to sweep over: it has come already.
            front = front.map(|(gust, [_, passed])| (gust, [1.0, passed]));
        }
        // The view left behind keeps the light it had.
        let daylight = self.daylight.filter(|_| left.left.is_none());
        self.finished = layers.len() > 1
            && layers
                .first()
                .is_some_and(|(camera, _)| self.finish_on(camera));
        // A dragon is all in front of the world.
        let [gathered, passed] = front
            .filter(|(gust, _)| *gust != Gust::Dragon)
            .map_or([0.0; 2], |(_, sweep)| sweep);
        let arrival = front.map_or(0.0, |(gust, _)| match gust {
            Gust::Sand | Gust::Dragon => 0.0,
            Gust::Leaves => 1.0,
            Gust::Feathers => 2.0,
            Gust::Chasm => 3.0,
        });
        if self.slabs.is_none() {
            self.stage = None;
        } else if self.stage.as_ref().is_none_or(|s| s.size != size) {
            self.stage = Some(self.new_stage(size));
        }
        if let Some(slabs) = &self.slabs {
            let bytes: &[u8] = bytemuck::cast_slice(&slabs.corners);
            if bytes.len() as u64 > self.slab_corners.size() {
                self.slab_corners = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Slabs"),
                    size: bytes.len().next_power_of_two() as u64,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
            }
            self.queue.write_buffer(&self.slab_corners, 0, bytes);
        }
        // A layer by itself is a picture on nothing.
        let lone = layers.len() == 1;
        // The finish always reads them; without clouds they change nothing.
        let draw_clouds = !lone && layers.first().is_some_and(|(c, _)| self.finish_on(c));
        let draw_water =
            !lone && self.look.water > 0.0 && self.water_mask.is_some() && self.water_in_view;
        let (mut cloud_shade_stale, mut shade_min) = (false, Vec2::ZERO);
        let (mut water_sky_stale, mut sky_min) = (false, Vec2::ZERO);
        let mut wave_step = 2;
        if let Some((camera, frame)) = layers.first() {
            let mask = self.water_mask.as_ref().map_or((1, 1), |w| w.size);
            let g = &self.look;
            let sharpen = if camera.scale > 1.0 { g.sharpen } else { 0.0 };
            let has_reflections = if frame.reflections.is_empty() {
                0.0
            } else {
                1.0
            };
            // The clouds' pictures are in ground pixels, which are drawn at half height.
            let ground = camera.origin * Vec2::new(1.0, 2.0);
            let span = Vec2::new(size.0 as f32, size.1 as f32 * 2.0) / camera.scale;
            if draw_clouds {
                (cloud_shade_stale, shade_min) =
                    self.cloud_shade_view
                        .show(ground, span, camera.scale, self.now);
            }
            if draw_water {
                (water_sky_stale, sky_min) = self.water_sky_view.show(
                    ground - Vec2::new(0.0, 2400.0) - WATER_SKY_REACH,
                    span + 2.0 * WATER_SKY_REACH,
                    camera.scale,
                    self.now,
                );
            }
            wave_step = if camera.scale < HALF_WAVES_SCALE {
                1
            } else {
                2
            };
            let sky_span = self.water_sky_view.span.max(Vec2::ONE);
            let shade_span = self.cloud_shade_view.span.max(Vec2::ONE);
            let sun = daylight.map_or(Vec2::ZERO, |d| (d.sun - camera.origin) * camera.scale);
            let scene: [f32; SCENE_FLOATS] = [
                camera.origin.x,
                camera.origin.y,
                camera.scale,
                ((self.now / 1000.0) % 3600.0) as f32,
                g.sand,
                mask.0 as f32,
                mask.0 as f32,
                mask.1 as f32,
                g.water,
                g.clouds,
                g.grade,
                sharpen,
                self.blur * camera.scale,
                gathered,
                passed,
                has_reflections,
                sky_min.x,
                sky_min.y,
                1.0 / sky_span.x,
                1.0 / sky_span.y,
                arrival,
                wave_step as f32,
                self.pale,
                0.0,
                sun.x,
                sun.y,
                daylight.map_or(0.0, |d| d.strength),
                daylight.map_or(0.0, |d| d.amount),
                shade_min.x,
                shade_min.y,
                1.0 / shade_span.x,
                1.0 / shade_span.y,
                size.0 as f32,
                size.1 as f32,
                1.0 / size.0 as f32,
                1.0 / size.1 as f32,
                0.0,
                0.0,
                0.0,
                0.0,
            ];
            self.queue
                .write_buffer(&self.scene, 0, bytemuck::cast_slice(&scene));
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let filter = if self.look.filter { 1.0 } else { 0.0 };
        // World pixels a soft shadow's taps spread over.
        let penumbra = self.look.soft_shadows * 12.0;
        let camera_uniform = |origin: Vec2, scale: f32| {
            let (w, h) = (size.0 as f32, size.1 as f32);
            let (x, y) = (2.0 * scale / w, 2.0 * scale / h);
            [origin.x, origin.y, x, y, filter, penumbra, 0.0, 0.0]
        };
        for (n, (camera, frame)) in layers.iter().enumerate() {
            let cam = camera_uniform(camera.origin, camera.scale);
            let layer = &mut self.layers[n];
            self.queue
                .write_buffer(&layer.camera, 0, bytemuck::cast_slice(&cam));
            let vbytes: &[u8] = bytemuck::cast_slice(&frame.vertices);
            let vertex_bytes = vbytes.len() + frame.monster_vertices as usize * size_of::<Vertex>();
            let ibytes: &[u8] = bytemuck::cast_slice(&frame.indices);
            let grow = |buf: &mut wgpu::Buffer, len: usize, usage| {
                if len as u64 > buf.size() {
                    *buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                        label: None,
                        size: len.next_power_of_two() as u64,
                        usage,
                        mapped_at_creation: false,
                    });
                }
            };
            grow(
                &mut layer.vertices,
                vertex_bytes,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            );
            grow(
                &mut layer.indices,
                ibytes.len(),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            );
            if let Some(size) = wgpu::BufferSize::new(vertex_bytes as u64) {
                if frame.monster_vertices == 0 {
                    self.queue.write_buffer(&layer.vertices, 0, vbytes);
                } else {
                    // Expand repeated poses straight into upload memory, following the ordinary vertices.
                    let mut upload = self
                        .queue
                        .write_buffer_with(&layer.vertices, 0, size)
                        .unwrap();
                    let (mut ordinary, rest) = upload.slice(..).split_at(vbytes.len());
                    ordinary.copy_from_slice(vbytes);
                    let (rest, _) = rest.into_chunks::<{ size_of::<Vertex>() }>();
                    rest.write_iter(frame.placed_monsters().map(bytemuck::cast));
                }
                self.queue.write_buffer(&layer.indices, 0, ibytes);
            }
        }
        // When overlay layers (UI, HUD) are 2D-only, run `finish` and all overlays in one
        // 1x pass directly on `target` so the 4x MSAA world buffer stays tile-only (`Discard`).
        let overlay_1x = layers.len() > 1 && layers[1..].iter().all(|(_, f)| !f.has_3d);
        let msaa_layers = if overlay_1x { 1 } else { layers.len() };
        for (n, (camera, frame)) in layers.iter().take(msaa_layers).enumerate() {
            let last_layer = n + 1 == layers.len();

            // The world's ground is drawn first when there's water to put on it; the finish
            // (sharpening, clouds, dust, grade) goes over the whole world before the interface.
            let world = n == 0 && !lone;
            let water = world && draw_water;
            let finish = world && self.finish_on(camera);
            let ground = frame
                .ground
                .filter(|_| water)
                .unwrap_or(0)
                .min(frame.draws.len());
            let ground_2d = water
                && frame.draws[..ground].iter().all(|d| {
                    matches!(
                        d.kind,
                        Kind::Sprite | Kind::Orb | Kind::XpLiquid | Kind::Soft | Kind::SoftAdd
                    )
                });
            if world && cloud_shade_stale {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Cloud shade LUT"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.cloud_shade,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.cloud_shade_pipeline);
                pass.set_bind_group(0, &self.noise_group, &[]);
                pass.set_bind_group(1, &self.scene_group, &[]);
                pass.set_bind_group(
                    2,
                    self.water_mask
                        .as_ref()
                        .map_or(&self.mask_fallback, |w| &w.group),
                    &[],
                );
                pass.set_bind_group(3, &self.repeat, &[]);
                pass.draw(0..3, 0..1);
            }
            if finish && daylight.is_some() {
                self.draw_daylight(&mut encoder, n, frame);
            }
            if finish && arrival == 1.0 && gathered > 0.0 {
                self.draw_veil(&mut encoder);
            }
            if world && water_sky_stale {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Water sky LUT"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.water_sky,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.water_sky_pipeline);
                pass.set_bind_group(0, &self.noise_group, &[]);
                pass.set_bind_group(1, &self.scene_group, &[]);
                pass.set_bind_group(2, &self.water_mask.as_ref().unwrap().group, &[]);
                pass.set_bind_group(3, &self.repeat, &[]);
                pass.draw(0..3, 0..1);
            }
            if water && !frame.reflections.is_empty() {
                let targets = self.targets.as_ref().unwrap();
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Reflections"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.reflection,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                let layer = &self.layers[n];
                pass.set_pipeline(&self.pipelines_1x[&(Kind::Reflection as u8)]);
                pass.set_vertex_buffer(0, layer.vertices.slice(..));
                pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(0, &layer.group, &[]);
                for &(i, ref range, axis) in &frame.reflections {
                    let d = &frame.draws[i];
                    let Some(Slot::Ready { group, .. }) = self.textures.get(frame.draw_tex(d))
                    else {
                        continue;
                    };
                    pass.set_bind_group(1, group, &[]);
                    pass.set_bind_group(
                        2,
                        if d.clamp_uv {
                            &self.clamp
                        } else {
                            &self.repeat
                        },
                        &[],
                    );
                    pass.draw_indexed(range.clone(), frame.base(d), axis..axis + 1);
                }
            }
            let targets = self.targets.as_mut().unwrap();
            let view = IVec2::new(size.0 as i32, size.1 as i32);
            let at = (camera.origin * camera.scale).round().as_ivec2();
            let all = [0, 0, view.x, view.y];
            let redraw = if ground_2d {
                targets.cache.update(
                    frame,
                    &frame.draws[..ground],
                    &self.textures,
                    camera,
                    GroundView {
                        origin: camera.origin,
                        at,
                        scale: camera.scale,
                        filter: self.look.filter,
                        map: self.water_mask.as_ref().unwrap().map,
                        water: self.look.water,
                    },
                    view,
                )
            } else {
                if water {
                    targets.cache.view = None;
                    targets.cache.zero = [at; 2];
                }
                Redraw {
                    ground: Vec::new(),
                    water: vec![all],
                }
            };
            let [ground_at, water_at] = targets.cache.offsets(at, view);
            if water {
                let wrap = [ground_at.x, ground_at.y, water_at.x, water_at.y].map(|v| v as f32);
                self.queue.write_buffer(
                    &self.scene,
                    (SCENE_FLOATS as u64 - 4) * 4,
                    bytemuck::cast_slice(&wrap),
                );
            }
            let kept = |rects: &[Rect], clear| {
                if rects == [all] {
                    wgpu::LoadOp::Clear(clear)
                } else {
                    wgpu::LoadOp::Load
                }
            };
            if !redraw.ground.is_empty() {
                for (turn, (buffer, _)) in targets.turns.iter().enumerate() {
                    let off = ground_at - IVec2::new(turn as i32 & 1, turn as i32 >> 1) * view;
                    let origin = camera.origin - off.as_vec2() / camera.scale;
                    self.queue.write_buffer(
                        buffer,
                        0,
                        bytemuck::cast_slice(&camera_uniform(origin, camera.scale)),
                    );
                }
                let load = kept(&redraw.ground, wgpu::Color::BLACK);
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Ground"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.ground,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                let layer = &self.layers[n];
                pass.set_vertex_buffer(0, layer.vertices.slice(..));
                pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
                let draws: Vec<(&Draw, Rect)> = frame.draws[..ground]
                    .iter()
                    .map(|d| (d, bounds(frame.quads(d), camera)))
                    .collect();
                for &rect in &redraw.ground {
                    for (turn, part) in wrapped(rect, ground_at, view) {
                        set_scissor(&mut pass, part);
                        if load == wgpu::LoadOp::Load {
                            pass.set_pipeline(&self.wipe_ground);
                            pass.draw(0..3, 0..1);
                        }
                        pass.set_bind_group(0, &targets.turns[turn as usize].1, &[]);
                        let mut current = None;
                        for (d, [x0, y0, x1, y1]) in &draws {
                            if *x0 >= rect[2] || *y0 >= rect[3] || *x1 <= rect[0] || *y1 <= rect[1]
                            {
                                continue;
                            }
                            let Some(Slot::Ready { group, .. }) =
                                self.textures.get(frame.draw_tex(d))
                            else {
                                continue;
                            };
                            let state = (d.kind, d.clamp_uv);
                            if current != Some(state) {
                                pass.set_pipeline(&self.pipelines_1x[&(d.kind as u8)]);
                                pass.set_bind_group(
                                    2,
                                    if d.clamp_uv {
                                        &self.clamp
                                    } else {
                                        &self.repeat
                                    },
                                    &[],
                                );
                                current = Some(state);
                            }
                            pass.set_bind_group(1, group, &[]);
                            pass.draw_indexed(d.first..d.first + d.count, frame.base(d), 0..1);
                        }
                    }
                }
            }
            let parts = if ground_2d {
                [(ground..frame.draws.len(), false), (0..0, false)]
            } else {
                [
                    (0..if water { ground } else { frame.draws.len() }, water),
                    (ground..frame.draws.len(), false),
                ]
            };
            let part_count = if water && !ground_2d { 2 } else { 1 };
            let last_part = part_count - 1;
            for (i, (range, water_next)) in parts.into_iter().take(part_count).enumerate() {
                let draw_water = water && i == last_part;
                // Separate classification from animated shading even during motion. Combining
                // both in one MSAA shader cost 8 ms on Bird Island at 2560×1600.
                if draw_water {
                    let mask = self.water_mask.as_ref().unwrap();
                    water_block_quads(mask, camera, size, &mut self.water_quads);
                    let bytes: &[u8] = bytemuck::cast_slice(&self.water_quads);
                    if bytes.len() as u64 > self.water_quads_buf.size() {
                        self.water_quads_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: None,
                            size: bytes.len().next_power_of_two() as u64,
                            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        });
                    }
                    if !bytes.is_empty() {
                        self.queue.write_buffer(&self.water_quads_buf, 0, bytes);
                    }
                    let quads = self.water_quads.len() as u32;
                    // Another step is another scale, for which it's all drawn again anyway.
                    if targets
                        .prepared
                        .as_ref()
                        .is_some_and(|p| p.step != wave_step)
                    {
                        targets.prepared = None;
                    }
                    let prepared = targets.prepared.get_or_insert_with(|| {
                        let usage = wgpu::TextureUsages::TEXTURE_BINDING;
                        let classes = make_target(size, wgpu::TextureFormat::Rgba8Unorm, 1, usage);
                        let waves = WAVE_FORMATS.map(|format| {
                            let size = (size.0.div_ceil(wave_step), size.1.div_ceil(wave_step));
                            make_target(size, format, 1, usage)
                        });
                        let views = [
                            &targets.ground,
                            &targets.reflection,
                            &self.water_sky,
                            &classes,
                            &waves[0],
                            &waves[1],
                            &waves[2],
                        ];
                        let entries: Vec<_> = (0..)
                            .zip(views)
                            .map(|(binding, view)| wgpu::BindGroupEntry {
                                binding,
                                resource: wgpu::BindingResource::TextureView(view),
                            })
                            .collect();
                        let inputs = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: None,
                            layout: &self.water.get_bind_group_layout(0),
                            entries: &entries,
                        });
                        Prepared {
                            classes,
                            waves,
                            step: wave_step,
                            inputs,
                        }
                    });
                    if !redraw.water.is_empty() {
                        let load = kept(&redraw.water, wgpu::Color::TRANSPARENT);
                        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("Water classification"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &prepared.classes,
                                depth_slice: None,
                                resolve_target: None,
                                ops: wgpu::Operations {
                                    load,
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            ..Default::default()
                        });
                        pass.set_bind_group(0, &targets.ground_group, &[]);
                        pass.set_bind_group(1, &self.scene_group, &[]);
                        pass.set_bind_group(2, &mask.group, &[]);
                        pass.set_bind_group(3, &self.repeat, &[]);
                        pass.set_vertex_buffer(0, self.water_quads_buf.slice(..));
                        for &rect in &redraw.water {
                            for (turn, part) in wrapped(rect, water_at, view) {
                                set_scissor(&mut pass, part);
                                if load == wgpu::LoadOp::Load {
                                    pass.set_pipeline(&self.wipe_water);
                                    pass.draw(0..3, 0..1);
                                }
                                pass.set_pipeline(&self.prepare_water);
                                pass.draw(0..quads, turn..turn + 1);
                            }
                        }
                    }
                    let attachments = prepared.waves.each_ref().map(|view| {
                        Some(wgpu::RenderPassColorAttachment {
                            view,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                                store: wgpu::StoreOp::Store,
                            },
                        })
                    });
                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("Waves"),
                        color_attachments: &attachments,
                        ..Default::default()
                    });
                    pass.set_pipeline(&self.waves);
                    pass.set_bind_group(0, &self.noise_group, &[]);
                    pass.set_bind_group(1, &self.scene_group, &[]);
                    pass.set_bind_group(2, &mask.group, &[]);
                    pass.set_bind_group(3, &self.repeat, &[]);
                    pass.set_vertex_buffer(0, self.water_quads_buf.slice(..));
                    // The fifth turn is none: only the kept pictures wrap round.
                    pass.draw(0..quads, 4..5);
                }
                let resolve = if water_next {
                    Some(&targets.ground)
                } else if i == last_part && finish {
                    Some(&targets.world)
                } else if i == last_part && (last_layer || overlay_1x) {
                    Some(target)
                } else {
                    None
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.color,
                        depth_slice: None,
                        resolve_target: resolve,
                        ops: wgpu::Operations {
                            load: if lone {
                                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                            } else if n == 0 {
                                wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: if resolve.is_some() {
                                wgpu::StoreOp::Discard
                            } else {
                                wgpu::StoreOp::Store
                            },
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &targets.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }),
                    ..Default::default()
                });
                // Keep the multisampled water on tile until the foreground resolves.
                if draw_water {
                    let mask_group = &self.water_mask.as_ref().unwrap().group;
                    pass.set_bind_group(1, &self.scene_group, &[]);
                    pass.set_bind_group(2, mask_group, &[]);
                    pass.set_bind_group(3, &self.repeat, &[]);
                    pass.set_pipeline(&self.water);
                    pass.set_bind_group(0, &targets.prepared.as_ref().unwrap().inputs, &[]);
                    pass.draw(0..3, 0..1);
                }
                if !range.is_empty() {
                    let layer = &self.layers[n];
                    pass.set_vertex_buffer(0, layer.vertices.slice(..));
                    pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.set_bind_group(0, &layer.group, &[]);
                    pass.set_stencil_reference(GROUND_BIT);
                    let mut current = None;
                    let draws = &frame.draws[range];
                    let mut idx = 0;
                    while idx < draws.len() {
                        let d = &draws[idx];
                        if d.kind == Kind::Shadow {
                            let end = draws[idx..]
                                .iter()
                                .position(|x| x.kind != Kind::Shadow)
                                .map_or(draws.len(), |p| idx + p);
                            pass.set_bind_group(2, &self.repeat, &[]);
                            for (tap, pipeline) in self.shadows.iter().enumerate() {
                                pass.set_pipeline(pipeline);
                                let tap = tap as u32 + 1;
                                for sd in &draws[idx..end] {
                                    let Some(Slot::Ready { group, .. }) =
                                        self.textures.get(frame.draw_tex(sd))
                                    else {
                                        continue;
                                    };
                                    pass.set_bind_group(1, group, &[]);
                                    pass.draw_indexed(
                                        sd.first..sd.first + sd.count,
                                        frame.base(sd),
                                        tap..tap + 1,
                                    );
                                }
                            }
                            current = None;
                            idx = end;
                            continue;
                        }
                        idx += 1;
                        let Some(Slot::Ready { group, .. }) = self.textures.get(frame.draw_tex(d))
                        else {
                            continue;
                        };
                        let sampler = if d.clamp_uv {
                            &self.clamp
                        } else {
                            &self.repeat
                        };
                        let state = (d.kind, d.clamp_uv);
                        if current != Some(state) {
                            pass.set_pipeline(
                                if d.kind == Kind::Opaque && !self.look.smooth_edges {
                                    &self.opaque_cut
                                } else {
                                    &self.pipelines[&(d.kind as u8)]
                                },
                            );
                            pass.set_bind_group(2, sampler, &[]);
                            current = Some(state);
                        }
                        pass.set_bind_group(1, group, &[]);
                        let copies = match d.kind {
                            Kind::OutlineFoe | Kind::OutlineFriend => OUTLINE_TAPS,
                            _ => 1,
                        };
                        pass.draw_indexed(d.first..d.first + d.count, frame.base(d), 0..copies);
                    }
                }
                drop(pass);
            }
            if finish {
                self.draw_stage(&mut encoder);
            }
            if finish && !overlay_1x {
                let targets = self.targets.as_ref().unwrap();
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.color,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                self.draw_finish(&mut pass, targets, false);
            }
        }
        if overlay_1x {
            let finish = self.finish_on(layers[0].0);
            let targets = self.targets.as_ref().unwrap();
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if finish {
                            wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            if finish {
                self.draw_finish(&mut pass, targets, true);
            }
            for (n, (_, frame)) in layers.iter().enumerate().skip(1) {
                if frame.draws.is_empty() {
                    continue;
                }
                let layer = &self.layers[n];
                pass.set_vertex_buffer(0, layer.vertices.slice(..));
                pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(0, &layer.group, &[]);
                let mut current = None;
                for d in &frame.draws {
                    let Some(Slot::Ready { group, .. }) = self.textures.get(frame.draw_tex(d))
                    else {
                        continue;
                    };
                    let state = (d.kind, d.clamp_uv);
                    if current != Some(state) {
                        pass.set_pipeline(&self.pipelines_1x[&(d.kind as u8)]);
                        pass.set_bind_group(
                            2,
                            if d.clamp_uv {
                                &self.clamp
                            } else {
                                &self.repeat
                            },
                            &[],
                        );
                        current = Some(state);
                    }
                    pass.set_bind_group(1, group, &[]);
                    pass.draw_indexed(d.first..d.first + d.count, frame.base(d), 0..1);
                }
            }
        }
        self.queue.submit([encoder.finish()]);
    }

    /// What a wood's arrival does to the view: soft and slow to change, so drawn at half size.
    fn draw_veil(&self, encoder: &mut wgpu::CommandEncoder) {
        let light = &self.targets.as_ref().unwrap().light;
        let attach = |view| {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Veil"),
            color_attachments: &[attach(&light[VEIL].0), attach(&light[VEIL_WOOD].0)],
            ..Default::default()
        });
        pass.set_pipeline(&self.veil);
        self.bind_finish(&mut pass, &self.veil_inputs);
        pass.draw(0..3, 0..1);
    }

    /// Fills the daylight's textures for layer `n`: the back layers with all that stands before
    /// them cut out, and what light they give.
    fn draw_daylight(&self, encoder: &mut wgpu::CommandEncoder, n: usize, frame: &Frame) {
        let light = &self.targets.as_ref().unwrap().light;
        let onto = |view, encoder: &mut wgpu::CommandEncoder| {
            encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Daylight"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime()
        };
        let mut pass = onto(&light[OPEN].0, encoder);
        let layer = &self.layers[n];
        pass.set_vertex_buffer(0, layer.vertices.slice(..));
        pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(0, &layer.group, &[]);
        let mut current = None;
        for (i, d) in frame.draws.iter().enumerate() {
            let kind = match d.kind {
                Kind::Sprite if i < frame.sky => Kind::Soft,
                Kind::Sprite | Kind::Opaque | Kind::Alpha if i >= frame.sky => Kind::Occluder,
                _ => continue,
            };
            let Some(Slot::Ready { group, .. }) = self.textures.get(frame.draw_tex(d)) else {
                continue;
            };
            let state = (kind, d.clamp_uv);
            if current != Some(state) {
                pass.set_pipeline(&self.pipelines_1x[&(kind as u8)]);
                let sampler = if d.clamp_uv {
                    &self.clamp
                } else {
                    &self.repeat
                };
                pass.set_bind_group(2, sampler, &[]);
                current = Some(state);
            }
            pass.set_bind_group(1, group, &[]);
            pass.draw_indexed(d.first..d.first + d.count, frame.base(d), 0..1);
        }
        drop(pass);
        for ((from, to, _), pipeline) in DAYLIGHT_PASSES.iter().zip(&self.daylight_passes) {
            let mut pass = onto(&light[*to].0, encoder);
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &light[*from].1, &[]);
            pass.set_bind_group(1, &self.scene_group, &[]);
            pass.set_bind_group(2, &self.clamp, &[]);
            pass.draw(0..3, 0..1);
        }
    }

    pub fn screenshot(
        &mut self,
        size: (u32, u32),
        layers: &[(&Camera, &Frame)],
    ) -> Result<image::RgbaImage> {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.render(&tex.create_view(&Default::default()), size, layers);
        let row = (size.0 * 4).next_multiple_of(256);
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * size.1) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let (tx, rx) = channel();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely())?;
        rx.recv()
            .context("screenshot readback channel closed")?
            .context("map screenshot buffer")?;
        let data = buf.slice(..).get_mapped_range();
        let mut img = image::RgbaImage::new(size.0, size.1);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let at = (y * row + x * 4) as usize;
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([
                        data[at + 2],
                        data[at + 1],
                        data[at],
                        if layers.len() == 1 { data[at + 3] } else { 255 },
                    ]),
                );
            }
        }
        Ok(img)
    }
}

/// The device, with BC textures where the GPU has them, for the pack's upscaled copies, and
/// dual-source blending for effects.
pub fn device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue)> {
    let features = adapter.features()
        & (wgpu::Features::TEXTURE_COMPRESSION_BC | wgpu::Features::DUAL_SOURCE_BLENDING);
    let desc = wgpu::DeviceDescriptor {
        required_features: features,
        ..Default::default()
    };
    Ok(pollster::block_on(adapter.request_device(&desc))?)
}

pub fn surface_format(caps: &wgpu::SurfaceCapabilities) -> Result<wgpu::TextureFormat> {
    caps.formats
        .iter()
        .copied()
        .find(|f| *f == COLOR)
        .context("surface has no Bgra8UnormSrgb")
}

const NOISE_SIZE: u32 = 256;
const HEIGHTS_SIZE: u32 = 64;

/// The noise's height a quarter its size: the mean of the four texels round each texel's middle.
fn small_heights(noise: &[u8]) -> Vec<u8> {
    let step = NOISE_SIZE / HEIGHTS_SIZE;
    let height = |x: u32, y: u32| u32::from(noise[((y * NOISE_SIZE + x) * 4 + 2) as usize]);
    (0..HEIGHTS_SIZE * HEIGHTS_SIZE)
        .map(|i| {
            let (x, y) = (
                i % HEIGHTS_SIZE * step + step / 2,
                i / HEIGHTS_SIZE * step + step / 2,
            );
            let sum = height(x - 1, y - 1) + height(x, y - 1) + height(x - 1, y) + height(x, y);
            ((sum + 2) / 4) as u8
        })
        .collect()
}
/// Tiling gradient noise for what moves on its own: slope in red and green (0.5 flat),
/// height in blue, two octaves, both periodic over the texture.
fn noise_texture() -> Vec<u8> {
    let n = NOISE_SIZE as i32;
    let hash = |x: i32, y: i32| {
        let mut h = (x as u32).wrapping_mul(0x8da6_b343) ^ (y as u32).wrapping_mul(0xd816_3841);
        h = (h ^ (h >> 13)).wrapping_mul(0x5bd1_e995);
        h ^= h >> 15;
        let a = (h & 0xffff) as f32 / 65535.0 * std::f32::consts::TAU;
        (a.cos(), a.sin())
    };
    let octave = |x: f32, y: f32, cells: i32| {
        let (fx, fy) = (x * cells as f32 / n as f32, y * cells as f32 / n as f32);
        let (ix, iy) = (fx.floor() as i32, fy.floor() as i32);
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let corner = |dx: i32, dy: i32| {
            let g = hash((ix + dx).rem_euclid(cells), (iy + dy).rem_euclid(cells));
            g.0 * (tx - dx as f32) + g.1 * (ty - dy as f32)
        };
        let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
        let (u, v) = (ease(tx), ease(ty));
        let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * u;
        let bottom = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * u;
        top + (bottom - top) * v
    };
    let height = |x: f32, y: f32| 0.5 + 0.55 * octave(x, y, 8) + 0.3 * octave(x, y, 16);
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (x, y) = (x as f32, y as f32);
            let h = height(x, y);
            // Slope per texel, scaled so the steepest fit the byte.
            let dx = (height(x + 0.5, y) - height(x - 0.5, y)) * 12.0;
            let dy = (height(x, y + 0.5) - height(x, y - 0.5)) * 12.0;
            let byte = |v: f32| ((v.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
            out.extend([byte(dx * 0.5 + 0.5), byte(dy * 0.5 + 0.5), byte(h), 255]);
        }
    }
    out
}

/// Expands a 2-channel `(coverage, shore)` water mask into RGBA8 with two shader-skip flags:
/// B = 255 if a dry cell lies within the 6-step north-bank search footprint (skipping 6 texture
/// fetches in open water), A = 255 if the cell carries the 192 enclosed-water tag. Also builds
/// a 4x4 block occupancy grid for culling dry regions in water passes.
fn enrich_water_mask(size: (u32, u32), raw: &[u8]) -> (Vec<u8>, Vec<bool>, u32, u32) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let blocks_w = size.0.div_ceil(WATER_BLOCK);
    let blocks_h = size.1.div_ceil(WATER_BLOCK);
    let mut blocks = vec![false; (blocks_w * blocks_h) as usize];
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let r = raw[idx * 2];
            let g = raw[idx * 2 + 1];
            if r != 0 {
                // Dilate block occupancy by 1 cell so non-overlapping block quads cover
                // the entire bilinear mask filter footprint with zero interior overdraw.
                let bx0 = x.saturating_sub(1) / WATER_BLOCK as usize;
                let bx1 = (x + 1).min(w - 1) / WATER_BLOCK as usize;
                let by0 = y.saturating_sub(1) / WATER_BLOCK as usize;
                let by1 = (y + 1).min(h - 1) / WATER_BLOCK as usize;
                for by in by0..=by1 {
                    for bx in bx0..=bx1 {
                        blocks[by * blocks_w as usize + bx] = true;
                    }
                }
            }
            let mut near_north_bank = 0u8;
            // Production samples `mask` with a repeating sampler, while `g` is a non-wrapping
            // shore distance. Always check boundary cells using wrapped coordinates.
            let near_edge = x <= 3 || y <= 3 || x + 1 >= w || y + 1 >= h;
            if r != 0 && (g <= 96 || near_edge) {
                'bank: for dy in -3i32..=1 {
                    for dx in -3i32..=1 {
                        if (dx - dy).abs() > 2 {
                            continue;
                        }
                        let tx = (x as i32 + dx).rem_euclid(w as i32) as usize;
                        let ty = (y as i32 + dy).rem_euclid(h as i32) as usize;
                        if raw[(ty * w + tx) * 2] == 0 {
                            near_north_bank = 255;
                            break 'bank;
                        }
                    }
                }
            }
            let is_192 = if r == 192 { 255 } else { 0 };
            rgba[idx * 4..idx * 4 + 4].copy_from_slice(&[r, g, near_north_bank, is_192]);
        }
    }
    (rgba, blocks, blocks_w, blocks_h)
}

/// Precomputes `carried(w)` at half map resolution so the sandstorm pass uses 1 bilinear fetch
/// instead of 22 scattered mask fetches per screen pixel.
fn build_carried_map(size: (u32, u32), rgba: &[u8]) -> (Vec<u8>, u32, u32) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let cw = size.0.div_ceil(2).max(1);
    let ch = size.1.div_ceil(2).max(1);
    let mut out = vec![0u8; (cw * ch) as usize];
    if w == 0 || h == 0 {
        return (out, cw, ch);
    }
    let map_w = w as f32;
    let along = (
        1.0f32 / (1.0f32 + 0.04f32).sqrt(),
        0.2f32 / (1.0f32 + 0.04f32).sqrt(),
    );
    let dry_at = |wx: f32, wy: f32| -> f32 {
        let px = wx - 32.0 * map_w;
        let py = wy - 16.0;
        let cx = (px / 64.0 + py / 32.0).round().clamp(0.0, (w - 1) as f32) as usize;
        let cy = (py / 32.0 - px / 64.0).round().clamp(0.0, (h - 1) as f32) as usize;
        if rgba[(cy * w + cx) * 4] >= 26 {
            0.0
        } else {
            1.0
        }
    };
    let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
        let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let disc: [(f32, f32); 12] = std::array::from_fn(|i| {
        let a = i as f32 * 2.39996;
        let r = 260.0 * ((i as f32 + 0.5) / 12.0).sqrt();
        (a.cos() * r, a.sin() * 0.5 * r)
    });
    for oy in 0..ch {
        for ox in 0..cw {
            let cx = (ox as f32 * 2.0 + 0.5).min((w - 1) as f32);
            let cy = (oy as f32 * 2.0 + 0.5).min((h - 1) as f32);
            let wx = 32.0 * map_w + (cx - cy) * 32.0;
            let wy = 16.0 + (cx + cy) * 16.0;
            let mut land = 0.0;
            for i in 0..10 {
                let d = 150.0 * i as f32;
                land += dry_at(wx - along.0 * d, wy - along.1 * d);
            }
            let mut here = 0.0;
            for &(dx, dy) in &disc {
                here += dry_at(wx + dx, wy + dy);
            }
            let v = smoothstep(0.2, 1.0, land / 10.0) * smoothstep(0.3, 1.0, here / 12.0);
            out[(oy * cw + ox) as usize] = (v * 255.0 + 0.5) as u8;
        }
    }
    (out, cw, ch)
}

/// Only wet blocks need classification. Cleared pixels elsewhere copy the ground unchanged.
fn water_block_quads(mask: &WaterMask, camera: &Camera, size: (u32, u32), out: &mut Vec<[f32; 2]>) {
    water_block_quads_grid(
        mask.size,
        &mask.blocks,
        mask.blocks_w,
        mask.blocks_h,
        camera,
        size,
        out,
    )
}

fn water_block_quads_grid(
    mask_size: (u32, u32),
    blocks: &[bool],
    blocks_w: u32,
    blocks_h: u32,
    camera: &Camera,
    size: (u32, u32),
    out: &mut Vec<[f32; 2]>,
) {
    out.clear();
    if size.0 == 0 || size.1 == 0 || mask_size.0 == 0 || mask_size.1 == 0 {
        return;
    }
    let map_w = mask_size.0 as f32;
    let inv_w = 2.0 / size.0 as f32;
    let inv_h = 2.0 / size.1 as f32;
    let world_to_cell = |wx: f32, wy: f32| -> (f32, f32) {
        let px = wx - 32.0 * map_w;
        let py = wy - 16.0;
        (px / 64.0 + py / 32.0, py / 32.0 - px / 64.0)
    };
    let vw = size.0 as f32 / camera.scale;
    let vh = size.1 as f32 / camera.scale;
    let corners = [
        world_to_cell(camera.origin.x, camera.origin.y),
        world_to_cell(camera.origin.x + vw, camera.origin.y),
        world_to_cell(camera.origin.x, camera.origin.y + vh),
        world_to_cell(camera.origin.x + vw, camera.origin.y + vh),
    ];
    let min_cx = corners.iter().map(|c| c.0).fold(f32::INFINITY, f32::min);
    let max_cx = corners
        .iter()
        .map(|c| c.0)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_cy = corners.iter().map(|c| c.1).fold(f32::INFINITY, f32::min);
    let max_cy = corners
        .iter()
        .map(|c| c.1)
        .fold(f32::NEG_INFINITY, f32::max);
    let bx0 = ((min_cx - 1.0) / WATER_BLOCK as f32).floor().max(0.0) as u32;
    let bx1 = ((max_cx + 1.0) / WATER_BLOCK as f32)
        .floor()
        .min(blocks_w.saturating_sub(1) as f32);
    let by0 = ((min_cy - 1.0) / WATER_BLOCK as f32).floor().max(0.0) as u32;
    let by1 = ((max_cy + 1.0) / WATER_BLOCK as f32)
        .floor()
        .min(blocks_h.saturating_sub(1) as f32);
    if bx1 < bx0 as f32 || by1 < by0 as f32 {
        return;
    }
    let bx1 = bx1 as u32;
    let by1 = by1 as u32;
    let cell_to_ndc = |cx: f32, cy: f32| -> [f32; 2] {
        let wx = 32.0 * map_w + (cx - cy) * 32.0;
        let wy = 16.0 + (cx + cy) * 16.0;
        let sx = (wx - camera.origin.x) * camera.scale;
        let sy = (wy - camera.origin.y) * camera.scale;
        [sx * inv_w - 1.0, 1.0 - sy * inv_h]
    };
    for by in by0..=by1 {
        let row = (by * blocks_w) as usize;
        let y0 = if by == 0 {
            -1.0
        } else {
            (by * WATER_BLOCK) as f32
        };
        let y1 = if by + 1 == blocks_h {
            ((by + 1) * WATER_BLOCK) as f32 + 1.0
        } else {
            ((by + 1) * WATER_BLOCK) as f32
        };
        let mut bx = bx0;
        while bx <= bx1 {
            if !blocks[row + bx as usize] {
                bx += 1;
                continue;
            }
            let run_start = bx;
            while bx <= bx1 && blocks[row + bx as usize] {
                bx += 1;
            }
            let run_end = bx;
            let x0 = if run_start == 0 {
                -1.0
            } else {
                (run_start * WATER_BLOCK) as f32
            };
            let x1 = if run_end == blocks_w {
                (run_end * WATER_BLOCK) as f32 + 1.0
            } else {
                (run_end * WATER_BLOCK) as f32
            };
            let p0 = cell_to_ndc(x0, y0);
            let p1 = cell_to_ndc(x1, y0);
            let p2 = cell_to_ndc(x1, y1);
            let p3 = cell_to_ndc(x0, y1);
            out.extend_from_slice(&[p0, p1, p2, p0, p2, p3]);
        }
    }
}

/// Cumulus blown over the world, for the finish's shadows and the water's sky.
const CLOUDS: &str = r#"
// Precomputed `rot(turn) / size` and hourly drift `round(-(rot * (38, 15)) * speed * 3600 / size + drift)`
// for each cumulus layer, avoiding per-pixel trig and matrix construction.
const CLOUD_FRONT_M = mat2x2<f32>(1.3419610184e-05, 4.8985401065e-06, -4.8985401065e-06, 1.3419610184e-05);
const CLOUD_FRONT_H = vec2<f32>(-1.0, -1.0);
const CLOUD_WARP_X_M = mat2x2<f32>(3.9301695948e-05, 2.6887736828e-05, -2.6887736828e-05, 3.9301695948e-05);
const CLOUD_WARP_X_H = vec2<f32>(-3.0, -6.0);
const CLOUD_WARP_Y_M = mat2x2<f32>(-2.4040290695e-05, 4.1105207936e-05, -4.1105207936e-05, -2.4040290695e-05);
const CLOUD_WARP_Y_H = vec2<f32>(6.0, -3.0);
const CLOUD_BODY_0_M = mat2x2<f32>(1.0416666667e-04, 0.0, 0.0, 1.0416666667e-04);
const CLOUD_BODY_0_H = vec2<f32>(-14.0, -6.0);
const CLOUD_BODY_1_M = mat2x2<f32>(9.8607852484e-05, 1.9374073045e-04, -1.9374073045e-04, 9.8607852484e-05);
const CLOUD_BODY_1_H = vec2<f32>(1.0, -34.0);
const CLOUD_BODY_2_M = mat2x2<f32>(-3.0285273695e-04, 3.3895691463e-04, -3.3895691463e-04, -3.0285273695e-04);
const CLOUD_BODY_2_H = vec2<f32>(56.0, -26.0);
const CLOUD_PUFF_0_M = mat2x2<f32>(-5.0064296841e-04, -4.7432148909e-04, 4.7432148909e-04, -5.0064296841e-04);
const CLOUD_PUFF_0_H = vec2<f32>(49.0, 94.0);
const CLOUD_PUFF_1_M = mat2x2<f32>(7.8086111883e-04, -1.4724244262e-03, 1.4724244262e-03, 7.8086111883e-04);
const CLOUD_PUFF_1_H = vec2<f32>(-192.0, 155.0);

fn sky_sample(ground: vec2<f32>, m: mat2x2<f32>, hourly: vec2<f32>, th: f32) -> f32 {
    return height(m * ground + hourly * th);
}

/// How thick the cumulus is over a ground point: 0 in clear sky, about 1 in a cloud's heart.
/// A slow weather front decides where the sky is clear, broken or nearly overcast; warped noise
/// outlines each cloud, and `detail` adds the puffs that tear its edges and lump its middle.
/// Every layer is turned its own way, so neither the texture's grid nor its repeats show.
fn cumulus(ground: vec2<f32>, t: f32, detail: f32) -> f32 {
    let th = t * (1.0 / 3600.0);
    let front = sky_sample(ground, CLOUD_FRONT_M, CLOUD_FRONT_H, th);
    let cover = 0.25 + 0.4 * smoothstep(0.3, 0.7, front);
    let warp = vec2<f32>(
        sky_sample(ground, CLOUD_WARP_X_M, CLOUD_WARP_X_H, th),
        sky_sample(ground + 8000.0, CLOUD_WARP_Y_M, CLOUD_WARP_Y_H, th)) - 0.5;
    let q = ground + warp * 950.0;
    let body = sky_sample(q, CLOUD_BODY_0_M, CLOUD_BODY_0_H, th) * 0.5
        + sky_sample(q, CLOUD_BODY_1_M, CLOUD_BODY_1_H, th) * 0.3
        + sky_sample(q, CLOUD_BODY_2_M, CLOUD_BODY_2_H, th) * 0.2;
    // The noise sits about 0.5 +- 0.12: the more cover, the lower a cloud starts.
    let d = (body - 0.5 - 0.26 * (0.5 - cover)) / 0.12;
    if d <= 0.0 || detail <= 0.0 {
        return max(d, 0.0);
    }
    let puff = (1.0 - abs(sky_sample(q, CLOUD_PUFF_0_M, CLOUD_PUFF_0_H, th) * 2.0 - 1.0)) * 0.6
        + (1.0 - abs(sky_sample(q, CLOUD_PUFF_1_M, CLOUD_PUFF_1_H, th) * 2.0 - 1.0)) * 0.4;
    let torn = 1.0 - puff;
    return max(d - 0.22 * detail * torn, 0.0) * (1.0 - 0.45 * detail * torn);
}
"#;

/// Shared by the full-screen passes: the scene uniform and a full-screen triangle.
const COMMON: &str = r#"
struct Scene {
    /// Camera origin (world px), scale, seconds.
    view: vec4<f32>,
    /// Sandstorm, map width (cells), water mask size (cells).
    map: vec4<f32>,
    /// Water, clouds, grade, sharpening.
    look: vec4<f32>,
    /// Vertical motion blur (screen px), arrival gust progress, and reflection presence (> 0.5).
    motion: vec4<f32>,
    /// Sky reflection LUT bounds: origin (ground px), inverse span (1 / ground px).
    sky: vec4<f32>,
    /// What the arrival is in: 0 dust, 1 leaves, 2 feathers, 3 a chasm. Screen pixels a wave's texel is wide. How far
    /// the colour has drained.
    arrival: vec4<f32>,
    /// Daylight: where the sun stands (screen px), its strength, how much of the view it's for.
    sun: vec4<f32>,
    /// Cloud shade LUT bounds, as `sky`.
    shade: vec4<f32>,
    /// The view in screen px, and its inverse.
    size: vec4<f32>,
    /// Where the view's corner is in the wrapped pictures: the ground's, its classification's.
    wrap: vec4<f32>,
};
@group(1) @binding(0) var<uniform> scene: Scene;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

/// `turn` is a part of the classification's wrapped picture, or 4 for the view itself.
@vertex
fn vs_quad(@location(0) pos: vec2<f32>, @builtin(instance_index) turn: u32) -> @builtin(position) vec4<f32> {
    var by = vec2<f32>(0.0);
    if turn < 4u {
        by = scene.wrap.zw * scene.size.zw - vec2<f32>(f32(turn & 1u), f32(turn >> 1u));
    }
    return vec4<f32>(pos + by * vec2<f32>(2.0, -2.0), 0.0, 1.0);
}

/// The world point under a screen pixel.
fn world_at(px: vec2<f32>) -> vec2<f32> {
    return scene.view.xy + px / scene.view.z;
}

fn water_cell(w: vec2<f32>) -> vec2<f32> {
    let p = w - vec2<f32>(32.0 * scene.map.y, 16.0);
    return vec2<f32>(p.x / 64.0 + p.y / 32.0, p.y / 32.0 - p.x / 64.0);
}
"#;

/// What the finish lights a view with where the back layers shine through: see [`DAYLIGHT_PASSES`].
const DAYLIGHT: &str = r#"
@group(0) @binding(0) var open: texture_2d<f32>;
@group(2) @binding(0) var smp: sampler;

const TAPS = 14;

/// The light met going `reach` of the way to the sun, less of it the further off.
fn march(uv: vec2<f32>, reach: f32, fade: f32, bright: bool) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(open)) * 4.0;
    let way = (scene.sun.xy / size - uv) * reach / f32(TAPS);
    var sum = vec3<f32>(0.0);
    var all = 0.0;
    for (var i = 0; i < TAPS; i++) {
        let c = textureSampleLevel(open, smp, uv + way * f32(i), 0.0).rgb;
        let k = 1.0 - fade * f32(i) / f32(TAPS);
        let gap = select(1.0, smoothstep(0.22, 0.75, dot(c, vec3<f32>(0.2126, 0.7152, 0.0722))), bright);
        sum += c * gap * k;
        all += k;
    }
    return sum / all;
}

/// The mean over a disc, `radius` of the view's height wide.
fn disc(uv: vec2<f32>, radius: f32) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(open));
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < 28; i++) {
        let a = f32(i) * 2.39996;
        let off = vec2<f32>(cos(a) * size.y / size.x, sin(a)) * sqrt((f32(i) + 0.5) / 28.0);
        sum += textureSampleLevel(open, smp, uv + off * radius, 0.0);
    }
    return sum / 28.0;
}

fn uv_at(pos: vec4<f32>) -> vec2<f32> {
    return pos.xy / vec2<f32>(textureDimensions(open));
}

@fragment
fn streaks(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(march(uv_at(pos), 0.05, 0.0, true), 1.0);
}

@fragment
fn beams(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(march(uv_at(pos), 0.62, 0.75, false), 1.0);
}

@fragment
fn rim(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return disc(uv_at(pos), 0.045);
}

@fragment
fn spill(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return disc(uv_at(pos), 0.26);
}
"#;

/// The world's last touch: AMD FSR1's contrast-adaptive sharpening (RCAS), limited so it
/// never rings past its neighbours, then cloud shadows, a sandstorm's dust and the grade.
const FINISH: &str = r#"
@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(1) var cloud_shade: texture_2d<f32>;
@group(0) @binding(2) var open: texture_2d<f32>;
@group(0) @binding(3) var beams: texture_2d<f32>;
@group(0) @binding(4) var rim: texture_2d<f32>;
@group(0) @binding(5) var spill: texture_2d<f32>;
@group(0) @binding(6) var veil: texture_2d<f32>;
@group(0) @binding(7) var veil_wood: texture_2d<f32>;
@group(2) @binding(0) var mask: texture_2d<f32>;
@group(2) @binding(1) var noise_tex: texture_2d<f32>;
@group(2) @binding(2) var carried_tex: texture_2d<f32>;
@group(3) @binding(0) var smp: sampler;

fn layer(p: vec2<f32>) -> f32 {
    return textureSampleLevel(noise_tex, smp, p, 0.0).b;
}

/// Noise `size` px across its shapes, drawn out `stretch` times along the wind and blown at
/// `speed` px/s; `p` is along and across the wind.
fn blown(p: vec2<f32>, size: f32, stretch: f32, speed: f32, t: f32) -> f32 {
    return layer(vec2<f32>((p.x - speed * t) / stretch, p.y) / (size * 8.0));
}

/// Turns screen axes to along and across the wind, `air::WIND`.
fn downwind() -> mat2x2<f32> {
    let along = normalize(vec2<f32>(1.0, 0.2));
    return mat2x2<f32>(vec2<f32>(along.x, -along.y), vec2<f32>(along.y, along.x));
}

/// 1 on land, 0 on the map's water.
fn dry(w: vec2<f32>) -> f32 {
    let uv = clamp((water_cell(w) + 0.5) / scene.map.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    return 1.0 - step(0.1, textureSampleLevel(mask, smp, uv, 0.0).r);
}

/// How much sand the wind has picked up by `w`: precomputed per map cell into `carried_tex`.
fn carried(w: vec2<f32>) -> f32 {
    let uv = clamp((water_cell(w) + 0.5) / scene.map.zw, vec2<f32>(0.0), vec2<f32>(1.0));
    return textureSampleLevel(carried_tex, smp, uv, 0.0).r;
}

/// A sandstorm over the world: banks of dust rolling by nearer than the ground, wisps torn
/// off them, and thin streams of sand racing low. `edge` is 0 mid-screen, which is kept almost
/// clear, and 1 at the corners.
fn sandstorm(c: vec3<f32>, px: vec2<f32>, t: f32, storm: f32, edge: f32) -> vec3<f32> {
    let amount = storm * mix(0.05, 1.0, edge);
    if amount <= 0.002 {
        return c;
    }
    let turn = downwind();
    let ground = turn * (scene.view.xy + px);
    let near = turn * (scene.view.xy * 1.3 + px);

    let warp = vec2<f32>(blown(near, 420.0, 1.5, 130.0, t), blown(near + 1900.0, 420.0, 1.5, 170.0, t)) - 0.5;
    let q = near + warp * 420.0;
    let body = blown(q, 620.0, 1.8, 210.0, t) * 0.5
        + blown(q + 700.0, 270.0, 2.0, 330.0, t) * 0.3
        + blown(q + 311.0, 110.0, 2.6, 470.0, t) * 0.2;
    let bank = smoothstep(0.40, 0.68, body);
    // Thicker towards the sun than here: this side of the bank is in its own shade.
    let lit = clamp(0.5 + (body - blown(q + turn * vec2<f32>(-60.0, -90.0), 620.0, 1.8, 210.0, t)) * 3.2, 0.0, 1.0);

    let g = ground + vec2<f32>(0.0, warp.y * 130.0);
    let ridge = 1.0 - abs(blown(g, 46.0, 9.0, 620.0, t) * 2.0 - 1.0);
    let fine = 1.0 - abs(blown(g + 530.0, 21.0, 12.0, 840.0, t) * 2.0 - 1.0);
    let gusts = smoothstep(0.42, 0.66, blown(ground, 330.0, 2.0, 520.0, t));
    let streams = (pow(ridge, 14.0) * 0.6 + pow(fine, 12.0) * 0.4) * gusts;

    // Sunlight comes through the dust warm, and each bank throws its shade on the ground below.
    let over = q + turn * vec2<f32>(-110.0, -190.0);
    let shade = smoothstep(0.44, 0.66, blown(over, 620.0, 1.8, 210.0, t) * 0.62 + blown(over + 700.0, 270.0, 2.0, 330.0, t) * 0.38);
    let sun = c * mix(vec3<f32>(1.0), vec3<f32>(1.02, 0.91, 0.74) * mix(vec3<f32>(1.0), vec3<f32>(0.60, 0.53, 0.50), shade), amount);
    let dust = mix(vec3<f32>(0.30, 0.15, 0.055), vec3<f32>(0.96, 0.74, 0.43), lit);
    let veiled = mix(sun, dust, amount * (0.08 + 0.55 * bank));
    let blown_sand = vec3<f32>(0.93, 0.70, 0.39);
    return mix(veiled, blown_sand, streams * amount * 0.38);
}

/// The clock starts over each hour: what drifts goes a whole number of noise's repeats in it, and
/// what sways a whole number of turns.
const REPEAT = 1.0 / 3600.0;
const TURN = 6.2831853 / 3600.0;

/// Light from the back layers: it falls on what stands by an opening, wraps round its edges and
/// streams past them in shafts, and through the leaves overhead it dapples the rest.
fn daylight(c: vec3<f32>, px: vec2<f32>, size: vec2<f32>, w: vec2<f32>, t: f32) -> vec3<f32> {
    let half = 2.0 / size;
    let uv = clamp(px / size, half, 1.0 - half);
    let sky = textureSampleLevel(open, smp, uv, 0.0).a;
    let near = textureSampleLevel(rim, smp, uv, 0.0).rgb;
    let wide = textureSampleLevel(spill, smp, uv, 0.0).rgb;
    let sun = scene.sun.z;

    // Leaf shade lies flat on the ground, half as tall as wide, and sways.
    let flat = vec2<f32>(w.x, w.y * 2.0);
    let sway = vec2<f32>(sin(t * 178.0 * TURN), cos(t * 132.0 * TURN)) * 9.0
        + vec2<f32>(sin(t * 516.0 * TURN + w.x * 0.004), 0.0) * 4.0;
    let leaves = layer((flat + sway) / 620.0) * 0.55 + layer((flat.yx - sway * 1.7) / 270.0 + 0.37) * 0.45;
    let clearing = smoothstep(0.42, 0.60, layer(flat / 4300.0 + t * 4.0 * REPEAT));
    let dapple = smoothstep(0.50, 0.56, leaves) * (0.15 + 0.85 * clearing);
    let warm = vec3<f32>(1.0, 0.86, 0.60);

    // Shafts between the leaves up by the sun, thick or thin, slowly shifting.
    let from_sun = (px - scene.sun.xy) / size.y;
    let side = atan2(from_sun.x, from_sun.y);
    let slow = t * 22.0 * REPEAT;
    let gaps = smoothstep(0.37, 0.67, layer(vec2<f32>(side * 0.62 + slow, 0.13))) * 0.50
        + smoothstep(0.41, 0.65, layer(vec2<f32>(side * 1.5 - slow, 0.57))) * 0.32
        + smoothstep(0.44, 0.62, layer(vec2<f32>(side * 3.4 + slow, 0.83))) * 0.18;
    let dust = 0.72 + 0.56 * layer(px / size.y * vec2<f32>(0.20, 0.28) + vec2<f32>(-14.0, 7.0) * t * REPEAT);
    let shaft = textureSampleLevel(beams, smp, uv, 0.0).rgb * gaps * sun;

    // By an opening all is seen against the light: dark, but where the shafts and the glow of
    // the sky fall on it and round its edges.
    let glow = dot(wide, vec3<f32>(0.2126, 0.7152, 0.0722));
    var ground = c * mix(vec3<f32>(0.92, 0.94, 0.95), vec3<f32>(1.0) + warm * 0.27 * sun, dapple);
    ground *= 1.0 - 0.30 * smoothstep(0.0, 0.16, glow)
        + (glow * 0.8 + shaft * 2.3) * vec3<f32>(1.08, 0.98, 0.84) * sun;
    ground += near * vec3<f32>(1.0, 0.92, 0.70) * 0.13 * sun * (1.0 - clamp(ground, vec3<f32>(0.0), vec3<f32>(1.0)));
    // What's at the view's edges frames the light.
    ground *= 1.0 - 0.24 * smoothstep(0.55, 1.35, length(uv * 2.0 - 1.0));
    var col = mix(ground, c, sky);
    let beam = shaft * dust * vec3<f32>(1.0, 0.93, 0.74) * 0.66;
    col += beam * (1.0 - 0.80 * clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)));
    return mix(c, col, scene.sun.w);
}

/// Dust boiling up: a broad shape with rounder, finer puffs on it, creased where they meet.
/// Around 0.
fn billows(p: vec2<f32>) -> f32 {
    let turn = mat2x2<f32>(vec2<f32>(1.62, 1.22), vec2<f32>(-1.22, 1.62));
    var q = p;
    var sum = (layer(q) - 0.5) * 0.45;
    var part = 0.24;
    for (var i = 0; i < 3; i++) {
        q = turn * q + vec2<f32>(0.37, 0.71);
        sum += (abs(layer(q) - 0.5) - 0.085) * part;
        part *= 0.56;
    }
    return sum;
}

/// Low-frequency dust density for directional sun lighting (2 octaves).
fn billows_lit(p: vec2<f32>) -> f32 {
    let turn = mat2x2<f32>(vec2<f32>(1.62, 1.22), vec2<f32>(-1.22, 1.62));
    let q = turn * p + vec2<f32>(0.37, 0.71);
    return (layer(p) - 0.5) * 0.45 + (abs(layer(q) - 0.5) - 0.085) * 0.24;
}

/// The world as a lens finds focus on it again: `k` 1 is close and soft, 0 sharp.
fn focusing(px: vec2<f32>, size: vec2<f32>, k: f32) -> vec3<f32> {
    let at = (px / size - 0.5) * (1.0 - 0.07 * k) + 0.5;
    let spread = 0.011 * k * size.y / size;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 8; i++) {
        let a = f32(i) * 2.39996;
        let o = vec2<f32>(cos(a), sin(a)) * sqrt((f32(i) + 0.5) / 8.0) * spread;
        sum += textureSampleLevel(world, smp, clamp(at + o, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    }
    return sum / 8.0;
}

/// The gust a hero arrives in: three depths of dust, far to near, each nearer one larger, faster
/// and darker, lit from the sun behind them, sweep downwind over the view. `come` and `gone` are
/// how far their fronts and their tails are across it.
fn gust(c: vec3<f32>, px: vec2<f32>, size: vec2<f32>, t: f32, come: f32, gone: f32) -> vec3<f32> {
    let turn = downwind();
    let p = turn * (px / size.y);
    // 0 where the wind comes in to 1 where it leaves.
    let across = (turn * (px - size * 0.5)).x / size.x / 1.15 + 0.5;
    let sun = vec2<f32>(0.70, 0.14) * size;
    let glow = exp(-length(px - sun) / size.y * 1.9);
    let to_sun = turn * ((sun - px) / (length(sun - px) + 0.35 * size.y)) * 0.016;

    // Fine dust hangs in the air before and after.
    let thin = smoothstep(0.0, 0.7, come * 1.7 - across) * (1.0 - smoothstep(0.0, 0.9, gone * 1.9 - across));
    let air = mix(vec3<f32>(0.60, 0.35, 0.14), vec3<f32>(1.0, 0.80, 0.48), glow);
    var col = mix(c, c * vec3<f32>(1.0, 0.84, 0.62), thin);
    col = mix(col, air, thin * (0.42 + 0.3 * glow));

    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let speed = 0.55 + 0.55 * k;
        let grain = 0.24 - 0.055 * k;
        let late = 0.10 * k;
        let front_base = come * 3.5 - across - 0.95 - late;
        let tail_base = 0.95 + across - gone * (2.75 + late);
        if min(front_base, tail_base) < -0.55 {
            continue;
        }
        var q = vec2<f32>((p.x - speed * t) * 0.82, p.y) * grain + vec2<f32>(0.31, 0.57) * k;
        // It rolls over itself as it goes.
        q += vec2<f32>(layer(q * 0.9 + t * 0.021), layer(q * 0.9 + 0.43 - t * 0.017)) * 0.07;
        let n = billows(q);
        let front = front_base + n * 2.6;
        let tail = tail_base + n * 2.6;
        let thick = smoothstep(0.0, 0.75, min(front, tail));
        if thick <= 0.004 {
            continue;
        }
        let lit = clamp(0.45 + (billows_lit(q) - billows_lit(q + to_sun * 1.6)) * 5.0 + n * 1.5, 0.0, 1.0);
        let near = 1.0 - 0.17 * k;
        var dust = mix(vec3<f32>(0.26, 0.135, 0.058), vec3<f32>(0.58, 0.36, 0.165), smoothstep(0.0, 0.6, lit)) * near;
        dust = mix(dust, vec3<f32>(0.90, 0.68, 0.41), smoothstep(0.45, 1.1, lit) * 0.8);
        // The sun burns through, most where the dust is thin.
        dust += vec3<f32>(0.95, 0.58, 0.24) * glow * (0.14 + 0.75 * (1.0 - thick)) * (0.4 + 0.6 * lit);
        col = mix(col, dust, thick * (1.0 - 0.06 * k));
    }
    // Sand racing past the lens.
    let racing = pow(1.0 - abs(layer(vec2<f32>((p.x - 2.6 * t) * 0.10, p.y * 1.9)) * 2.0 - 1.0), 16.0)
        * smoothstep(0.45, 0.65, layer(vec2<f32>((p.x - 1.9 * t) * 0.2, p.y * 0.35)));
    return mix(col, vec3<f32>(1.0, 0.82, 0.54), racing * thin * 0.35);
}

fn scatter(p: vec2<f32>) -> vec4<f32> {
    var q = fract(p.xyxy * vec4<f32>(0.1031, 0.1030, 0.0973, 0.1099));
    q += dot(q, q.wzxy + 33.33);
    return fract((q.xxyz + q.yzzw) * q.zywx);
}

/// Gaps in the leaves far behind the lens's focus: discs of light `size` wide, a little
/// brighter at the rim, most of them faint.
fn gaps(p: vec2<f32>, size: f32, t: f32) -> f32 {
    let q = p / size;
    let home = floor(q);
    var sum = 0.0;
    for (var n = 0; n < 9; n++) {
        let id = home + vec2<f32>(f32(n % 3) - 1.0, f32(n / 3) - 1.0);
        let h = scatter(id + size * 531.0);
        let r = 0.42 + 0.30 * h.z;
        let d = length(q - id - h.xy) / r;
        // Most of the nine are too far to reach here.
        if d >= 1.0 {
            continue;
        }
        let twinkle = 0.7 + 0.3 * sin(t * (1.5 + 2.5 * h.x) + h.y * 6.28);
        sum += smoothstep(1.0, 0.78, d) * (0.80 + 0.20 * smoothstep(0.4, 0.95, d)) * pow(h.w, 5.0) * twinkle;
    }
    return sum;
}

/// The wood a hero arrives through: sunlit mist and foliage too near to focus on roll over the
/// view on the wind and off again, and the sun's shafts fall through all of it from the upper
/// left, as in the map's own paint, onto the ground they leave behind. `come` and `gone` as in
/// `gust`. It doesn't depend on the view, so `fs_veil` draws it at half size and `veiled` puts it
/// on: what the world is multiplied by and the shafts' brightness, and the foliage over it.
struct Veil {
    @location(0) over: vec4<f32>,
    @location(1) wood: vec4<f32>,
}

fn canopy(px: vec2<f32>, size: vec2<f32>, t: f32, come: f32, gone: f32) -> Veil {
    let p = (px - size * 0.5) / size.y;
    let wind = normalize(vec2<f32>(1.0, 0.34));
    let across = dot(p, wind) / (size.x / size.y * wind.x + wind.y) + 0.5;
    let fall = normalize(vec2<f32>(0.50, 0.87));

    // The sun is far off, so the shafts hardly spread.
    let from_sun = p + fall * 3.4;
    let side = dot(normalize(from_sun), vec2<f32>(fall.y, -fall.x)) * 3.4;
    let down = dot(p, fall);
    let slow = t * 0.016;
    let shafts = smoothstep(0.40, 0.74, layer(vec2<f32>(side * 0.27 + slow, 0.13 + slow * 0.5))) * 0.42
        + smoothstep(0.42, 0.72, layer(vec2<f32>(side * 0.62 - slow, 0.57 + slow))) * 0.36
        + smoothstep(0.44, 0.70, layer(vec2<f32>(side * 1.7 + slow, 0.83))) * 0.22;
    // They show where there's mist to catch them, and thin out on the way down.
    let mist = 0.45 + 1.1 * smoothstep(0.30, 0.70, layer((p - wind * t * 0.05) * vec2<f32>(0.22, 0.30)));
    let light = smoothstep(0.1, 1.0, come) * (1.0 - smoothstep(0.40, 1.0, gone));
    let beam = shafts * mist * smoothstep(0.95, -0.55, down);

    // On the ground the light lies in patches, warm, between cool shade.
    let patches = smoothstep(0.36, 0.66, layer(p * vec2<f32>(0.34, 0.62) + slow)) * smoothstep(0.0, 0.5, shafts + 0.15);
    let tint = mix(vec3<f32>(1.0), mix(vec3<f32>(0.62, 0.70, 0.66), vec3<f32>(1.65, 1.42, 0.98), patches), light * 0.75);
    // What's left of the world, and the foliage over it.
    var keep = 1.0;
    var leaves = vec3<f32>(0.0);

    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let late = 0.10 * k;
        let front_base = come * 3.5 - across - 0.95 - late;
        let tail_base = 0.95 + across - gone * (2.75 + late);
        if min(front_base, tail_base) < -0.55 {
            continue;
        }
        let drift = p - wind * t * (0.26 + 0.22 * k);
        var q = drift * (0.30 - 0.06 * k) + vec2<f32>(0.23, 0.61) * k;
        q += vec2<f32>(layer(q * 0.9 + t * 0.015), layer(q * 0.9 + 0.43 - t * 0.012)) * 0.06;
        let n = billows(q);
        let thick = smoothstep(0.0, 0.8, min(front_base, tail_base) + n * 2.6);
        if thick <= 0.004 {
            continue;
        }
        // Shade in the hollows, moss where light gets in, and the sun through the thin of it.
        let lit = clamp(0.42 + (billows_lit(q) - billows_lit(q - fall * 0.026)) * -4.6 + n * 1.4, 0.0, 1.0);
        let sunny = smoothstep(0.75, -0.75, down + 0.25 * p.x);
        var wood = mix(vec3<f32>(0.010, 0.020, 0.008), vec3<f32>(0.085, 0.125, 0.022), smoothstep(0.05, 0.6, lit));
        wood = mix(wood, vec3<f32>(0.62, 0.50, 0.11), smoothstep(0.45, 1.05, lit) * (0.25 + 0.75 * sunny));
        // Light between the leaves, thrown out of focus.
        let open = smoothstep(0.40, 0.70, layer(drift * 0.42 + 0.37 * k)) * (0.35 + 0.65 * sunny);
        if open > 0.0 {
            let discs = gaps(drift + 0.31 * k, 0.075 + 0.055 * k, t);
            wood += mix(vec3<f32>(0.42, 0.52, 0.12), vec3<f32>(1.05, 0.86, 0.42), open) * discs * open * (0.80 - 0.18 * k);
        }
        let a = thick * (0.94 - 0.10 * k);
        leaves = mix(leaves, wood * (1.0 - 0.14 * k), a);
        keep *= 1.0 - a;
    }
    let bright = beam * light * mix(0.66, 0.46, smoothstep(0.0, 0.6, gone));
    return Veil(vec4<f32>(tint * keep, bright), vec4<f32>(leaves, 1.0));
}

@fragment
fn fs_veil(@builtin(position) pos: vec4<f32>) -> Veil {
    return canopy(pos.xy * 2.0, scene.size.xy, scene.view.w, scene.motion.y, scene.motion.z);
}

fn veiled(c: vec3<f32>, px: vec2<f32>) -> vec3<f32> {
    let half = vec2<f32>(textureDimensions(veil));
    let uv = clamp(px / (2.0 * half), 0.5 / half, 1.0 - 0.5 / half);
    let over = textureSampleLevel(veil, smp, uv, 0.0);
    let col = c * over.rgb + textureSampleLevel(veil_wood, smp, uv, 0.0).rgb;
    // The shafts stand in front of it all.
    let gold = vec3<f32>(1.0, 0.76, 0.36);
    return col + gold * over.a * (1.0 - 0.55 * clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)));
}

/// The sky a hero arrives through: up into turquoise air and sunlit cloud, then down out
/// of it over a lake that glitters. The clouds climb the way the feathers fly, `air::FLIGHT`. `come` and `gone` as in `gust`.
fn heights(c: vec3<f32>, px: vec2<f32>, size: vec2<f32>, t: f32, come: f32, gone: f32) -> vec3<f32> {
    let p = (px - size * 0.5) / size.y;
    let wind = normalize(vec2<f32>(1.0, -0.42));
    let across = dot(p, wind) / (size.x / size.y * wind.x - wind.y) + 0.5;
    let sun = vec2<f32>(-0.42, -0.62);
    let far = length(p - sun);
    let to_sun = (sun - p) / (far + 0.3);
    let glow = exp(-far * 1.7);
    let light = smoothstep(0.1, 1.0, come) * (1.0 - smoothstep(0.45, 1.0, gone));

    // The lake's light plays on everything as the hero comes down to it.
    let ripple = 1.0 - abs(layer(p * vec2<f32>(0.55, 1.0) + vec2<f32>(t * 0.02, -t * 0.013))
        + layer(p * vec2<f32>(0.62, 1.1) - vec2<f32>(t * 0.017, 0.4 - t * 0.015)) - 1.0) * 2.0;
    var col = c * (1.0 + light * vec3<f32>(0.30, 0.42, 0.45) * pow(clamp(ripple, 0.0, 1.0), 9.0));

    // Clear air, deep below and bright by the sun.
    let front = come * 3.5 - across - 0.95;
    let tail = 0.95 + across - gone * 2.75;
    let open = smoothstep(-0.25, 0.55, min(front, tail) + (layer(p * 0.4 - wind * t * 0.05) - 0.5) * 1.2);
    let deep = smoothstep(-0.55, 0.65, p.y - 0.22 * p.x);
    var air = mix(vec3<f32>(0.045, 0.38, 0.50), vec3<f32>(0.002, 0.13, 0.20), deep);
    air += vec3<f32>(0.95, 0.70, 0.36) * glow * glow * 1.3;
    let glints = gaps(p - wind * t * 0.16, 0.085, t) * smoothstep(0.42, 0.68, layer(p * 0.4 + 0.2 - wind * t * 0.04));
    air += vec3<f32>(0.50, 0.85, 0.80) * glints * 0.30;
    col = mix(col, air, open * 0.97);

    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let late = 0.10 * k;
        let front_base = come * 3.5 - across - 0.95 - late;
        let tail_base = 0.95 + across - gone * (2.75 + late);
        if min(front_base, tail_base) < -0.55 {
            continue;
        }
        let drift = p - wind * t * (0.20 + 0.24 * k);
        var q = drift * vec2<f32>(0.25, 0.36) * (1.0 - 0.2 * k) + vec2<f32>(0.47, 0.19) * k;
        q += vec2<f32>(layer(q * 0.9 + t * 0.013), layer(q * 0.9 + 0.43 - t * 0.011)) * 0.06;
        let n = billows(q);
        // Banks with air between them, not a wall.
        let bank = smoothstep(-0.03, 0.17, n - 0.02 - 0.012 * k);
        let thick = bank * smoothstep(0.0, 0.8, min(front_base, tail_base) + n * 2.6);
        if thick <= 0.004 {
            continue;
        }
        let lit = clamp(0.50 + (billows_lit(q) - billows_lit(q + to_sun * 0.030)) * 5.0 + n * 0.9, 0.0, 1.0);
        var cloud = mix(vec3<f32>(0.015, 0.17, 0.26), vec3<f32>(0.13, 0.43, 0.50), smoothstep(0.05, 0.60, lit));
        cloud = mix(cloud, vec3<f32>(0.95, 0.80, 0.58), smoothstep(0.50, 1.05, lit) * (0.35 + 0.65 * glow));
        // The sun shines through where they're thin.
        cloud += vec3<f32>(1.0, 0.78, 0.48) * glow * (0.15 + 0.6 * (1.0 - bank));
        col = mix(col, cloud, thick * (0.90 - 0.14 * k));
    }
    let shine = light * glow * glow * 0.75;
    return col + vec3<f32>(1.0, 0.86, 0.62) * shine * (1.0 - 0.6 * clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)));
}

/// Where the void's light is: a little under the hero, who is mid-view.
const BOTTOM = vec2<f32>(0.5, 0.57);

/// How much of a chasm's own light is on the view: none as it starts and once the ground is whole.
fn unearthly() -> f32 {
    return smoothstep(0.03, 0.55, scene.motion.y) * (1.0 - smoothstep(0.45, 0.93, scene.motion.z));
}

/// The haze down a chasm: dawn at the bottom, violet around it, then night.
fn mist(px: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    let p = (px - size * BOTTOM) / size.y;
    let r = length(p * vec2<f32>(0.80, 1.10));
    return vec3<f32>(0.003, 0.003, 0.010) + vec3<f32>(0.105, 0.050, 0.190) * exp(-r * r * 6.0)
        + vec3<f32>(0.42, 0.17, 0.20) * exp(-r * r * 22.0) + vec3<f32>(0.75, 0.46, 0.20) * exp(-r * r * 70.0);
}

/// Broken rock, 0 to 1: beds lying across it, a few deep clefts down it, then ever finer grain.
fn crag(q: vec2<f32>) -> f32 {
    let bend = layer(q * 0.045) - 0.5;
    let turned = vec2<f32>(q.x * 0.8 - q.y * 0.6, q.x * 0.6 + q.y * 0.8);
    let beds = layer(vec2<f32>(q.x * 0.03 + 0.3, q.y * 0.16 + bend * 0.5));
    let cleft = smoothstep(0.0, 0.13, abs(layer(q * vec2<f32>(0.13, 0.035) + bend * 0.3) - 0.5));
    let lumps = layer(turned * 0.19 + 0.2) * 0.5 + layer(turned.yx * 0.43) * 0.3 + layer(turned * 1.07 + 0.4) * 0.2;
    return clamp(0.5 + (beds - 0.5) * 0.9 + (lumps - 0.5) * 1.5, 0.0, 1.0) * (0.45 + 0.55 * cleft);
}

/// The void Ape City's canyons stand over, as one falls down it towards dawn: ledge under ledge
/// of cliff going by, each a ragged ring that widens as it comes up past, sunk in ever more
/// mist. From the nearest in, until something hides the rest.
fn chasm(px: vec2<f32>, size: vec2<f32>, t: f32) -> vec3<f32> {
    let p = (px - size * BOTTOM) / size.y;
    let a = atan2(p.y, p.x) / 6.2831853;
    let flat = length(p * vec2<f32>(0.80, 1.10));
    let inward = -p / (length(p) + 1e-4);
    let glow = mist(px, size);
    // The dawn itself, past white, so it throws shafts.
    let dawn = vec3<f32>(3.4, 2.0, 0.95) * exp(-flat * flat * 60.0);
    var c = vec3<f32>(0.0);
    var clear = 1.0;
    let dive = t * 1.5;
    let whole = floor(dive);
    for (var i = 6; i >= 0; i--) {
        let id = whole - f32(i);
        let k = (f32(i) + fract(dive)) / 7.0;
        let wide = 0.13 * exp2(k * 3.9);
        let h = scatter(vec2<f32>(id, id * 0.37 + 3.0));
        let ragged = (layer(vec2<f32>(a + h.x, h.y)) - 0.5) * 1.5
            + (abs(layer(vec2<f32>(a * 2.0 + h.z, h.w)) - 0.5) - 0.1) * 1.1
            + (layer(vec2<f32>(a * 7.0 + h.y, h.x)) - 0.5) * 0.26
            + (layer(vec2<f32>(a * 23.0 + h.w, h.z)) - 0.5) * 0.09;
        let up = (flat / wide - 1.0 - ragged) * wide;
        if up <= 0.0 {
            continue;
        }
        // The same rock all the way up, larger as it nears: none of it smears.
        let q = p / wide * 6.0 + h.xy * 40.0;
        let here = crag(q);
        let slope = here - crag(q + inward * 0.35);
        let lit = clamp(0.40 + slope * 3.0, 0.04, 1.5);
        let low = exp(-up / wide * 2.2);
        let far = pow(1.0 - k, 1.35);
        let stone = mix(vec3<f32>(0.030, 0.017, 0.014), vec3<f32>(0.27, 0.165, 0.115), here * here);
        var rock = stone * lit * (vec3<f32>(0.95, 0.50, 0.42) * low * 1.7 + vec3<f32>(0.17, 0.125, 0.27));
        // The lip each ledge catches the dawn on.
        rock += vec3<f32>(1.0, 0.52, 0.26) * exp(-up / wide * 13.0) * here * here * (0.62 - 0.42 * k);
        rock *= 1.0 - 0.55 * smoothstep(0.35, 1.5, up / wide);
        let there = smoothstep(0.0, 0.004, up) * smoothstep(1.0, 0.93, k);
        c += clear * there * mix(rock, glow + dawn * far * far, clamp(far * 1.02, 0.0, 1.0));
        clear *= 1.0 - there;
        if clear < 0.02 {
            break;
        }
    }
    c += clear * (glow + dawn);

    // Mist curling up past the lens, lit by the bottom.
    for (var i = 0; i < 3; i++) {
        let k = fract(f32(i) / 3.0 + t * 0.32);
        let near = exp2(k * 2.6);
        let spin = 1.9 * f32(i) + 0.30 * k + 0.05 * t;
        let turn = mat2x2<f32>(cos(spin), sin(spin), -sin(spin), cos(spin));
        var q = turn * p / near * 0.62 + vec2<f32>(0.37, 0.19) * f32(i);
        q += vec2<f32>(layer(q * 1.1 + t * 0.02), layer(q * 1.1 + 0.4 - t * 0.017)) * 0.09;
        let n = billows(q);
        let puffs = smoothstep(-0.01, 0.22, n) * smoothstep(0.0, 0.3, k) * smoothstep(1.0, 0.6, k);
        let lit = clamp(0.5 + (billows_lit(q) - billows_lit(q + turn * inward * 0.03)) * 5.0, 0.0, 1.0);
        let cloud = mix(vec3<f32>(0.045, 0.030, 0.105), vec3<f32>(0.62, 0.32, 0.27), lit * exp(-flat * 2.3));
        c = mix(c, cloud, puffs * (0.34 + 0.3 * exp(-flat * 3.0)));
    }
    return c * (1.0 - 0.55 * smoothstep(0.45, 1.05, flat));
}

/// The finished world at a pixel, which needn't be whole.
fn picture(at: vec2<f32>) -> vec4<f32> {
    let p = vec2<i32>(at);
    let hi = vec2<i32>(textureDimensions(world)) - 1;
    let e = textureSampleLevel(world, smp, at / vec2<f32>(textureDimensions(world)), 0.0).rgb;
    var c = e;
    // The view left behind goes out of focus in an arrival's gust, the new one comes into it;
    // what's out of focus needs no sharpening.
    let chasm_opens = scene.arrival.x > 2.5;
    let soft = select(1.0, 0.0, chasm_opens) * smoothstep(0.0, 1.0, scene.motion.y) * pow(1.0 - scene.motion.z, 2.0);
    if soft > 0.01 {
        c = focusing(at, vec2<f32>(textureDimensions(world)), soft);
    } else if scene.look.w > 0.0 {
        let b = textureLoad(world, clamp(p + vec2(0, -1), vec2(0), hi), 0).rgb;
        let d = textureLoad(world, clamp(p + vec2(-1, 0), vec2(0), hi), 0).rgb;
        let f = textureLoad(world, clamp(p + vec2(1, 0), vec2(0), hi), 0).rgb;
        let h = textureLoad(world, clamp(p + vec2(0, 1), vec2(0), hi), 0).rgb;
        let mn = min(min(b, d), min(f, h));
        let mx = max(max(b, d), max(f, h));
        let hit_min = min(mn, e) / (4.0 * mx + 1e-5);
        let hit_max = (1.0 - max(mx, e)) / (4.0 * mn - 4.0 - 1e-5);
        let lobes = max(-hit_min, hit_max);
        let lobe = max(-0.1875, min(max(lobes.r, max(lobes.g, lobes.b)), 0.0)) * scene.look.w;
        c = (lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0);
    }

    // A shaken view smears along its travel.
    let blur = min(scene.motion.x, 12.0);
    if blur > 0.25 {
        var sum = c;
        for (var i = 1; i <= 4; i++) {
            let o = i32(round(blur * f32(i) / 8.0));
            sum += textureLoad(world, clamp(p + vec2(0, o), vec2(0), hi), 0).rgb
                + textureLoad(world, clamp(p - vec2(0, o), vec2(0), hi), 0).rgb;
        }
        c = sum / 9.0;
    }

    let size = vec2<f32>(textureDimensions(world));
    let w = world_at(at);
    let t = scene.view.w;
    let shade = textureSampleLevel(cloud_shade, smp, (vec2<f32>(w.x, w.y * 2.0) - scene.shade.xy) * scene.shade.zw, 0.0);
    c = c * (shade.rgb * (255.0 / 239.0))
        + vec3<f32>(0.5, 0.55, 0.66) * (dot(c, vec3<f32>(0.2126, 0.7152, 0.0722)) * shade.a);
    if scene.sun.w > 0.0 {
        c = daylight(c, at, size, w, t);
    }
    let uv = at / size * 2.0 - 1.0;
    let sand = scene.map.x;
    let come = scene.motion.y;
    let gone = scene.motion.z;
    if sand > 0.0 {
        c = sandstorm(c, at / scene.view.z, t, sand * carried(w), smoothstep(0.35, 1.15, length(uv)));
    }
    if come > 0.0 && !chasm_opens {
        if scene.arrival.x > 1.5 {
            c = heights(c, at, size, t, come, gone);
        } else if scene.arrival.x > 0.5 {
            c = veiled(c, at);
        } else {
            c = gust(c, at, size, t, come, gone);
        }
    }

    // The grade works on display values.
    let k = scene.look.z;
    var g = sqrt(max(c, vec3<f32>(0.0)));
    let luma = dot(g, vec3<f32>(0.299, 0.587, 0.114));
    let spread = max(g.r, max(g.g, g.b)) - min(g.r, min(g.g, g.b));
    g = mix(vec3<f32>(luma), g, 1.0 + k * 0.35 * (1.0 - spread));
    g = mix(g, g * g * (3.0 - 2.0 * g), k * 0.3);
    g += k * 0.035 * (vec3<f32>(1.0, 0.55, 0.1) * luma - vec3<f32>(0.25, 0.05, -0.35) * (1.0 - luma));
    g *= 1.0 - k * 0.3 * smoothstep(0.55, 1.45, length(uv));
    let pale = scene.arrival.z;
    g = mix(g, dot(g, vec3<f32>(0.299, 0.587, 0.114)) * vec3<f32>(0.82, 0.87, 0.95), 0.75 * pale);
    g *= 1.0 - pale * 0.45 * smoothstep(0.45, 1.4, length(uv));
    if sand > 0.0 || come > 0.0 || scene.sun.w > 0.0 {
        // Smooth dust and light would band without a dither.
        g += (fract(52.9829189 * fract(dot(at, vec2<f32>(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    }
    g = clamp(g, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(g * g, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if scene.motion.y > 0.0 && scene.arrival.x > 2.5 {
        return unveiled(pos.xy);
    }
    return picture(pos.xy);
}

/// A chasm's stage (`Gfx::draw_stage`) with its light on it, smeared a little along the fall.
fn unveiled(px: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(world));
    let uv = px / size;
    var c = textureSampleLevel(world, smp, uv, 0.0).rgb;
    let k = unearthly();
    if k <= 0.0 {
        return vec4<f32>(c, 1.0);
    }
    let away = uv - BOTTOM;
    let rush = away * smoothstep(0.16, 0.75, length(away)) * k * 0.014;
    for (var i = 1; i < 6; i++) {
        c += textureSampleLevel(world, smp, uv - rush * f32(i) / 5.0, 0.0).rgb;
    }
    c = c / 6.0 + textureSampleLevel(cloud_shade, smp, clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb * k;
    // Past what a screen can show, light rolls off to white and leaves the rest alone.
    let top = max(c.r, max(c.g, c.b));
    let over = max(top - 0.7, 0.0);
    let held = select(top, 0.7 + 0.3 * over / (over + 0.3), top > 0.7);
    let rolled = mix(c * held / max(top, 1e-4), vec3<f32>(held), 0.35 * smoothstep(0.9, 3.0, top));
    c = mix(c, rolled, smoothstep(0.0, 0.2, k));
    let g = sqrt(max(c, vec3<f32>(0.0))) + (fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715)))) - 0.5) / 255.0;
    return vec4<f32>(g * g, 1.0);
}

@fragment
fn fs_show(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return picture(pos.xy);
}

@fragment
fn fs_void(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(chasm(pos.xy * 2.0, vec2<f32>(textureDimensions(world)), scene.view.w), 1.0);
}

@fragment
fn fs_fill(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureSampleLevel(world, smp, pos.xy * 0.5 / vec2<f32>(textureDimensions(world)), 0.0);
}

/// What shines, at a quarter of the size.
@fragment
fn fs_bright(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = pos.xy * 4.0 / vec2<f32>(textureDimensions(world));
    let texel = 1.0 / vec2<f32>(textureDimensions(world));
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2<f32>(f32(i % 2), f32(i / 2)) * 2.0 - 1.0;
        let c = textureSampleLevel(world, smp, clamp(at + o * texel, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
        let top = max(c.r, max(c.g, c.b));
        sum += min(c * smoothstep(0.95, 1.7, top), vec3<f32>(3.0));
    }
    return vec4<f32>(sum / 4.0, 1.0);
}

const REACH: f32 = 0.62;
const STEPS: i32 = 14;

/// Shafts: each point gets what shines between it and the bottom.
@fragment
fn fs_rays(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy / vec2<f32>(textureDimensions(world));
    var sum = vec3<f32>(0.0);
    var weight = 1.0;
    for (var i = 0; i < STEPS; i++) {
        sum += textureSampleLevel(world, smp, mix(uv, BOTTOM, REACH * f32(i) / f32(STEPS)), 0.0).rgb * weight;
        weight *= 0.90;
    }
    return vec4<f32>(sum / f32(STEPS), 1.0);
}

/// The steps between those of `fs_rays`, and a glow round what shines.
@fragment
fn fs_glow(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(world));
    let uv = pos.xy / size;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < STEPS; i++) {
        sum += textureSampleLevel(world, smp, mix(uv, BOTTOM, REACH * f32(i) / f32(STEPS * STEPS)), 0.0).rgb;
    }
    var near = vec3<f32>(0.0);
    for (var i = 0; i < 24; i++) {
        let turn = f32(i) * 2.39996;
        let r = 0.034 * sqrt((f32(i) + 0.5) / 24.0);
        let at = uv + vec2<f32>(cos(turn), sin(turn)) * r * size.y / size;
        near += textureSampleLevel(cloud_shade, smp, clamp(at, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * (1.0 - 24.0 * r);
    }
    return vec4<f32>(sum / f32(STEPS) * 1.15 + near / 24.0 * 0.9, 1.0);
}

struct Slab {
    @builtin(position) pos: vec4<f32>,
    @location(0) painted: vec2<f32>,
    @location(1) lit: vec4<f32>,
    @location(2) loose: f32,
    @location(3) normal: vec3<f32>,
};

@vertex
fn vs_slab(@location(0) at: vec3<f32>, @location(1) painted: vec2<f32>, @location(2) lit: vec4<f32>, @location(3) loose: f32, @location(4) normal: vec3<f32>) -> Slab {
    return Slab(vec4<f32>(at.xy * at.z, 0.0, at.z), painted, lit, loose, normal);
}

const GOLD = vec3<f32>(1.0, 0.56, 0.20);

/// A slab of ground over the void (`chasm.rs`): the world as painted on top, cliff below; or a
/// spark or a puff of dust. Colour comes out times its alpha, so sparks add.
@fragment
fn fs_slab(in: Slab) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(world));
    let unit = size.y * 0.2;
    let rim = in.lit.x;
    let slope = vec2<f32>(dpdx(rim), dpdy(rim));
    let haze = in.lit.z;
    let deep = min(mist(in.pos.xy, size), vec3<f32>(0.55, 0.36, 0.34));
    let from_light = (in.pos.xy - size * BOTTOM) / size.y;
    let strange = unearthly();
    if rim < -2.5 {
        let d = length(in.painted);
        let n = billows(in.painted * 0.11 + in.lit.y * vec2<f32>(7.0, 3.0) + scene.view.w * 0.02);
        let thick = smoothstep(1.0, 0.25, d - n * 1.6) * in.lit.w;
        let dusty = mix(vec3<f32>(0.20, 0.125, 0.075), vec3<f32>(0.66, 0.47, 0.30), clamp(0.55 - in.painted.y * 0.35 + n * 2.0, 0.0, 1.0));
        return vec4<f32>(dusty, 1.0) * thick;
    }
    if rim < -1.5 {
        let d = length(in.painted);
        let hot = smoothstep(0.24, 0.06, d) * 7.0 + pow(max(1.0 - d, 0.0), 3.0) * 0.45;
        let hue = mix(vec3<f32>(1.0, 0.36, 0.10), vec3<f32>(1.0, 0.72, 0.34), in.lit.y);
        return vec4<f32>(hue * hot * in.lit.w, 0.0);
    }
    if rim < -0.5 {
        let q = in.painted / unit * 3.0;
        let here = crag(q);
        let e = 0.22;
        let bump = vec2<f32>(crag(q + vec2<f32>(e, 0.0)) - here, crag(q + vec2<f32>(0.0, e)) - here) / e;
        let n0 = normalize(in.normal);
        let along = normalize(cross(vec3<f32>(0.0, 0.85, 0.53), n0) + vec3<f32>(1e-4, 0.0, 0.0));
        let n = normalize(n0 - (along * bump.x + cross(n0, along) * bump.y) * 1.1);
        let stone = mix(vec3<f32>(0.060, 0.034, 0.024), vec3<f32>(0.52, 0.335, 0.190), smoothstep(0.10, 0.80, here));
        let hollow = 0.35 + 0.65 * smoothstep(0.08, 0.40, here);
        let sun = max(dot(n, normalize(vec3<f32>(-0.52, -0.55, -0.65))), 0.0);
        let below = max(dot(n, normalize(vec3<f32>(-from_light * 1.6, 0.35))), 0.0) * exp(-dot(from_light, from_light) * 2.2);
        let depth = in.painted.y / unit;
        let under_lip = smoothstep(0.0, 0.10, depth) * 0.5 + 0.5;
        var rock = stone * hollow * under_lip * (vec3<f32>(1.25, 1.05, 0.86) * sun * 1.35 + vec3<f32>(0.13, 0.11, 0.21));
        rock += stone * (0.35 + 0.65 * hollow) * vec3<f32>(1.0, 0.50, 0.32) * below * 1.9 * strange;
        // Edges the dawn is behind burn at the rim.
        let grazing = pow(1.0 - abs(n0.z), 3.0);
        rock += vec3<f32>(1.0, 0.45, 0.30) * grazing * exp(-dot(from_light, from_light) * 9.0) * 0.35 * strange;
        return vec4<f32>(mix(rock, deep, haze * 0.94) * in.lit.w, in.lit.w);
    }
    // Past the screen's edge the ground goes on as its mirror image.
    let turned = size - abs(size - abs(in.painted));
    var c = textureSampleLevel(world, smp, clamp(turned, vec2<f32>(0.5), size - 0.5) / size, 0.0).rgb;
    if in.loose <= 0.0 && haze <= 0.0 {
        return vec4<f32>(c * in.lit.w, in.lit.w);
    }
    let loose = min(in.loose, 1.0);
    let come = scene.motion.y;
    let settling = scene.motion.z > 0.0;
    // The sky it was painted under goes, and comes back.
    c *= in.lit.y * mix(vec3<f32>(1.0), vec3<f32>(0.70, 0.66, 0.84), loose * strange);

    // The broken edge, chamfered: its side to the sun bright, the other dark.
    let ragged = rim + (layer(in.painted / unit * 2.1) - 0.5) * unit * 0.022;
    let wide = unit * 0.020 * loose;
    let out = -slope / (length(slope) + 1e-5);
    let chamfer = smoothstep(wide * 3.4, wide * 1.2, ragged) * loose;
    c *= 1.0 + chamfer * clamp(dot(out, vec2<f32>(-0.62, -0.78)) * 0.9 - 0.12, -0.6, 0.8);

    // Light through the cracks: as they run, and again as each slab locks, then it cools.
    let running = smoothstep(0.0, 0.16, come) * (1.0 - smoothstep(0.34, 0.66, come));
    let heat = select(running, select(0.0, loose * loose, in.loose < 1.0), settling) * loose;
    // It wells up more in some places than others.
    let welling = smoothstep(0.34, 0.66, layer(in.painted / unit * 0.13 + scene.view.w * vec2<f32>(0.05, 0.09)));
    let crack = smoothstep(wide * 1.3, wide * 0.4, ragged) * loose;
    c = mix(c, vec3<f32>(0.030, 0.014, 0.014), crack * 0.92);
    c += GOLD * crack * heat * (0.05 + 3.2 * welling);
    c += GOLD * exp(-max(ragged, 0.0) / (unit * 0.075)) * heat * welling * 0.30;

    // Where the hero stands, the old ground burns away to the new from under them.
    var there = in.lit.w;
    if in.loose > 1.5 {
        let grain = layer(in.painted / unit * 0.55) * 0.7 + layer(in.painted / unit * 1.9) * 0.3;
        let when = clamp(1.0 - rim / (unit * 0.62), 0.0, 1.0) * 0.62 + (grain - 0.5) * 0.7 + 0.14;
        let past = in.lit.w * 1.25 - when;
        there = smoothstep(0.0, 0.02, past);
        c += vec3<f32>(1.0, 0.60, 0.26) * exp(-max(past, 0.0) * 26.0) * 3.4;
    }
    return vec4<f32>(mix(c, deep, haze * 0.94) * there, there);
}
"#;

/// Water over the ground: in the map's water cells, the pixels that are water-coloured ripple
/// and catch the sun; whatever's painted on the water (leaves, flowers, banks) stays still and
/// gets a ring of foam.
const WATER: &str = r#"
@group(0) @binding(0) var ground: texture_2d<f32>;
@group(0) @binding(1) var reflection: texture_2d<f32>;
@group(0) @binding(2) var water_sky: texture_2d<f32>;
@group(0) @binding(3) var prepared: texture_2d<f32>;
@group(0) @binding(4) var wave_bend: texture_2d<f32>;
@group(0) @binding(5) var wave_light: texture_2d<f32>;
@group(0) @binding(6) var wave_water: texture_2d<f32>;
@group(2) @binding(0) var mask: texture_2d<f32>;
@group(2) @binding(1) var noise_tex: texture_2d<f32>;
@group(2) @binding(3) var heights: texture_2d<f32>;
@group(3) @binding(0) var smp: sampler;

const WATER_VIEW = vec3<f32>(0.0, 0.86601907, 0.50001103);
const WATER_HALF = vec3<f32>(-0.11235341, 0.10711642, 0.98787791);
const POND_DIRS = array<vec2<f32>, 8>(
    vec2<f32>(1.00000000, 0.00000000),
    vec2<f32>(0.70710690, 0.70710667),
    vec2<f32>(0.00000033, 1.00000000),
    vec2<f32>(-0.70710643, 0.70710713),
    vec2<f32>(-1.00000000, 0.00000065),
    vec2<f32>(-0.70710736, -0.70710620),
    vec2<f32>(-0.00000098, -1.00000000),
    vec2<f32>(0.70710597, -0.70710759),
);

fn swell(p: vec2<f32>) -> vec3<f32> {
    let s = textureSampleLevel(noise_tex, smp, p, 0.0);
    return vec3<f32>(s.rg - 0.5, s.b);
}

fn height(p: vec2<f32>) -> f32 {
    return textureSampleLevel(noise_tex, smp, p, 0.0).b;
}

/// `height` for where it's read far apart.
fn rough_height(p: vec2<f32>) -> f32 {
    return textureSampleLevel(heights, smp, p, 0.0).r;
}

fn water_cells(w: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(mask, smp, (water_cell(w) + 0.5) / scene.map.zw, 0.0);
}

fn watery(c: vec3<f32>, pond: f32) -> f32 {
    if c.r >= max(c.g, c.b) {
        return 0.0;
    }
    let s = sqrt(max(c, vec3<f32>(0.0)));
    let hi = max(s.g, s.b);
    let span = hi - min(s.r, min(s.g, s.b));
    if span < 0.02 {
        return 0.0;
    }
    let hue = select(
        60.0 * (4.0 + (s.r - s.g) / span),
        60.0 * (2.0 + (s.b - s.r) / span),
        hi == s.g,
    );
    let saturation = span / max(hi, 1e-3);
    let start = mix(172.0, 143.0, pond);
    return smoothstep(start, start + 12.0, hue) * (1.0 - smoothstep(250.0, 265.0, hue)) * smoothstep(0.15, 0.3, saturation);
}

/// The texel of a wrapped picture that shows view pixel `p`.
fn wrapped(p: vec2<f32>, corner: vec2<f32>) -> vec2<i32> {
    let q = p + corner;
    return vec2<i32>(q - select(vec2<f32>(0.0), scene.size.xy, q >= scene.size.xy));
}

fn at(p: vec2<f32>) -> vec4<f32> {
    let q = clamp(trunc(p), vec2<f32>(0.0), scene.size.xy - 1.0);
    return textureLoad(ground, wrapped(q, scene.wrap.xy), 0);
}

fn at_linear(p: vec2<f32>) -> vec4<f32> {
    let q = clamp(p, vec2<f32>(0.5), scene.size.xy - 0.5);
    return textureSampleLevel(ground, smp, (q + scene.wrap.xy) * scene.size.zw, 0.0);
}

fn classify(pos: vec2<f32>, base: vec4<f32>, w: vec2<f32>, cells: vec4<f32>) -> vec4<f32> {
    let coverage = cells.x;
    let amount = scene.look.x * smoothstep(0.3, 0.7, coverage);
    if amount <= 0.002 {
        return vec4<f32>(0.0);
    }
    let s = scene.view.z;
    // Lily pads have teal highlights. Admit green water only where the surrounding
    // bed shares the cottage pond's green hue in several directions.
    var pond = 0.0;
    var w_base = -1.0;
    if base.g > base.b {
        let w1 = watery(base.rgb, 1.0);
        if amount * w1 <= 0.002 {
            return vec4<f32>(0.0);
        }
        var green = 0.0;
        for (var i = 0; i < 8; i++) {
            let c = sqrt(max(at(pos + POND_DIRS[i] * 24.0 * s).rgb, vec3<f32>(0.0)));
            let ratio = (c.b - c.r) / max(c.g - c.r, 0.025);
            green += smoothstep(0.40, 0.52, ratio) * (1.0 - smoothstep(0.68, 0.82, ratio));
        }
        pond = smoothstep(3.0, 6.0, green);
        if pond >= 1.0 {
            w_base = w1;
        }
    }
    let w_here = select(w_base, watery(base.rgb, pond), w_base < 0.0);
    let e = 1.5 * s;
    let w_soft = (w_here * 2.0
        + watery(at_linear(pos + vec2<f32>(e, 0.0)).rgb, pond)
        + watery(at_linear(pos - vec2<f32>(e, 0.0)).rgb, pond)
        + watery(at_linear(pos + vec2<f32>(0.0, e)).rgb, pond)
        + watery(at_linear(pos - vec2<f32>(0.0, e)).rgb, pond)) / 6.0;
    let wet = amount * w_soft;
    if wet <= 0.002 {
        return vec4<f32>(0.0);
    }
    // Blue fabric and roof tiles on blocked ground can pass the hue test.
    // Look beyond a doorway for a continuous expanse of blue.
    // Read the unfiltered tag so ordinary shore interpolation cannot trigger this.
    if cells.w > 0.0 && coverage < 1.0 && round(textureLoad(mask, vec2<i32>(round(water_cell(w))), 0).r * 255.0) == 192.0 {
        let dx = vec2<f32>(112.0 * s, 0.0);
        let dy = vec2<f32>(0.0, 88.0 * s);
        let spread = watery(at(pos + dx).rgb, 0.0) + watery(at(pos - dx).rgb, 0.0)
                   + watery(at(pos + dy).rgb, 0.0) + watery(at(pos - dy).rgb, 0.0);
        if spread < 1.5 { return vec4<f32>(0.0); }
    }
    // Foam where the water meets something painted on it.
    let r = 4.0 * s;
    let edge = 1.0 - min(min(watery(at_linear(pos + vec2<f32>(r, 0.0)).rgb, pond), watery(at_linear(pos - vec2<f32>(r, 0.0)).rgb, pond)),
        min(watery(at_linear(pos + vec2<f32>(0.0, r * 0.5)).rgb, pond), watery(at_linear(pos - vec2<f32>(0.0, r * 0.5)).rgb, pond)));
    // Rocks and low banks are painted into the ground. Find their waterline above
    // this pixel and mirror the strip beyond it, fading before the top of the view.
    var bank = 0.0;
    if cells.z > 0.0 {
        // Past five steps the mirrored bank has faded out.
        for (var i = 1; i <= 5; i++) {
            let offset = f32(i) * 14.0;
            if water_cells(w - vec2<f32>(0.0, offset)).x < 0.5 {
                bank = offset;
                break;
            }
        }
    }
    return vec4<f32>(wet, pond, edge, bank * (1.0 / 84.0));
}

@fragment
fn wipe_ground() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

@fragment
fn wipe_water() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}

@fragment
fn cloud_lut(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let ground = scene.shade.xy + pos.xy * (1.0 / 560.0) / scene.shade.zw;
    // Puffs a few screen px across would shimmer, so they go as the view zooms out.
    let thick = cumulus(ground, scene.view.w, smoothstep(0.05, 0.15, scene.view.z));
    // Shade is lit only by the sky, so it's cooler and flatter, faint at a cloud's edge and
    // deepest at its heart. The gaps get a touch of sun. What `FINISH` multiplies the colours
    // by, and how much of their light it spreads: with the clouds off, 1 and 0.
    let k = (1.0 - exp(-1.8 * thick)) * scene.look.y;
    let flatter = 0.2 * k;
    let sun = 1.0 + 0.06 * (scene.look.y - k);
    return vec4<f32>((1.0 - vec3<f32>(0.5, 0.45, 0.34) * k) * (1.0 - flatter) * sun * (239.0 / 255.0), flatter * sun);
}

@fragment
fn sky_lut(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let ground = scene.sky.xy + pos.xy * (1.0 / 128.0) / scene.sky.zw;
    let clouds = 1.0 - exp(-1.8 * cumulus(ground, scene.view.w, 0.0));
    return vec4<f32>(mix(vec3<f32>(0.11, 0.39, 0.68), vec3<f32>(0.85, 0.94, 1.0), clouds), 1.0);
}

@fragment
fn prepare(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let q = pos.xy - scene.wrap.zw;
    let p = q + select(vec2<f32>(0.0), scene.size.xy, q < vec2<f32>(0.0));
    let w = world_at(p);
    return classify(p, at(p), w, water_cells(w));
}

struct Waves {
    /// Slope without the finest ripples, and how far the waves carry those.
    @location(0) bend: vec4<f32>,
    /// Height of the finest ripples, light on the bed, sunlight, and foam washing ashore.
    @location(1) light: vec4<f32>,
    /// The water's own colour over the bed.
    @location(2) water: vec4<f32>,
};

/// All of the waves that's smooth from one screen pixel to the next, so half of them will do
/// where the view isn't far.
@fragment
fn waves(@builtin(position) pos: vec4<f32>) -> Waves {
    let w = world_at(pos.xy * scene.arrival.y);
    let shore = max(0.0, water_cells(w).y * 15.9375 - 0.5);
    let t = scene.view.w;
    let g = vec2<f32>(w.x, w.y * 2.0);
    // Broad wind fronts bend the shorter wave trains. Keep the bed fixed as they pass.
    let basin = swell(g / 6300.0 + vec2<f32>(0.31, 0.62));
    let wind = swell((g - vec2<f32>(34.0, 16.0) * t) / 4200.0 + basin.xy * 0.18);
    let gust = smoothstep(0.25, 0.72, wind.z);
    let deep = smoothstep(0.0, 8.0, shore * (0.6 + basin.z));
    let q = g + wind.xy * 110.0;
    let roll = swell(vec2<f32>(q.x - q.y * 0.24, q.y + q.x * 0.24 - t * 54.0) / vec2<f32>(2650.0, 1080.0));
    let p = q + roll.xy * 30.0;
    let a = swell(vec2<f32>(p.x, p.y - p.x * 0.13 - t * 32.0) / vec2<f32>(1050.0, 390.0));
    let b = swell(vec2<f32>(p.x + p.y * 0.54, p.y - p.x * 0.54 + t * 21.0) / vec2<f32>(490.0, 220.0));
    let chop = (0.35 + 0.85 * gust) * mix(0.55, 1.0, deep);
    let slope = roll.xy * vec2<f32>(0.18, 0.44) + chop * (
        a.xy * vec2<f32>(0.26, 0.64) + b.xy * vec2<f32>(0.22, 0.32));
    let ripples = chop * (0.35 + 0.65 * smoothstep(0.18, 0.88, scene.view.z));

    var light = 0.72 + 0.50 * roll.z + 0.35 * (a.z - 0.5);
    if deep < 0.999 {
        let net = 1.0 - abs(height((p + b.xy * 22.0) / 330.0 + t * vec2<f32>(0.018, -0.026)) * 2.0 - 1.0);
        let n2 = net * net;
        light *= 1.0 + (n2 * n2 * n2) * (1.0 - deep) * 0.48;
    }
    let depths = mix(vec3<f32>(0.004, 0.046, 0.115), vec3<f32>(0.006, 0.23, 0.275),
        smoothstep(0.19, 0.84, basin.z + wind.z * 0.35 - 0.18));
    let shallow = light * (1.0 - deep * 0.94);
    let sun = smoothstep(0.31, 0.72, wind.z + 0.3 * (roll.z - 0.5));
    // Compress and break the incoming crests as the water shoals.
    var wash = 0.0;
    if shore < 2.5 {
        let lace = height((g + b.xy * 24.0) / 120.0 - vec2<f32>(0.03, 0.045) * t);
        let crest = sin(shore * 3.6 + t * 2.1 + roll.z * 4.0 + a.z * 2.2 + lace * 1.6);
        wash = smoothstep(0.68, 1.0, crest) * (1.0 - smoothstep(0.1, 2.5, shore))
            * smoothstep(0.34, 0.73, b.z * 0.55 + lace * 0.45);
    }
    return Waves(
        vec4<f32>(slope, p + a.xy * 9.0 - g),
        vec4<f32>(ripples / 1.25, shallow * 0.5, sun, wash),
        vec4<f32>(vec3<f32>(0.004, 0.055, 0.026) * shallow + depths * (light * deep * 0.94), 1.0),
    );
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let base = at(pos.xy);
    let info = textureLoad(prepared, wrapped(trunc(pos.xy), scene.wrap.zw), 0);
    if info.x == 0.0 { return base; }
    let w = world_at(pos.xy);
    let wet = info.x;
    let pond = info.y;
    let edge = info.z;
    let offset = round(info.w * 6.0) * 14.0;
    let t = scene.view.w;
    let s = scene.view.z;
    let g = vec2<f32>(w.x, w.y * 2.0);
    let wave_size = ceil(scene.size.xy / scene.arrival.y);
    let wave_uv = clamp(pos.xy / scene.arrival.y, vec2<f32>(0.5), wave_size - 0.5) / wave_size;
    let bend = textureSampleLevel(wave_bend, smp, wave_uv, 0.0);
    let light = textureSampleLevel(wave_light, smp, wave_uv, 0.0);
    let water = textureSampleLevel(wave_water, smp, wave_uv, 0.0).rgb;
    let fine = swell((g + bend.zw - t * vec2<f32>(6.0, 15.0)) / vec2<f32>(230.0, 86.0));
    let n = normalize(vec3<f32>(-bend.xy - fine.xy * vec2<f32>(0.24, 0.48) * (light.x * 1.25), 1.0));

    let bent = at_linear(pos.xy + n.xy * vec2<f32>(9.0, 4.5) * s);
    let bed = mix(base.rgb, bent.rgb, watery(bent.rgb, pond));
    var col = bed * (vec3<f32>(1.6, 2.52, 2.24) * light.y) + water;

    let f1 = 1.0 - saturate(dot(n, WATER_VIEW));
    let f2 = f1 * f1;
    let fresnel = 0.02 + 0.98 * (f2 * f2 * f1);
    // The clouds whose shadows cross the land.
    let sky_uv = clamp(
        (g + vec2<f32>(0.0, -2400.0) + n.xy * 1800.0 - scene.sky.xy) * scene.sky.zw,
        vec2<f32>(0.5 / 128.0),
        vec2<f32>(127.5 / 128.0),
    );
    let sky = textureSampleLevel(water_sky, smp, sky_uv, 0.0).rgb;
    col = mix(col, sky, fresnel * 0.86);
    let distortion = n.xy * vec2<f32>(15.0, 24.0) * s;

    // Keep the bank interpolation next to the distorted lookup. Rounding
    // the distance through a texture can shift a bank texel at the boundary.
    if offset > 0.0 {
        var previous = 0.0;
        if offset > 14.0 {
            previous = water_cells(w - vec2<f32>(0.0, offset - 14.0)).x;
        } else {
            previous = max(water_cells(w).x, 0.5);
        }
        let sample_mask = water_cells(w - vec2<f32>(0.0, offset)).x;
        let dist = offset - 14.0 * (0.5 - sample_mask) / (previous - sample_mask);
        let source = pos.xy + distortion - vec2<f32>(0.0, 2.0 * dist * s);
        let bank = at_linear(source).rgb;
        let fade = (1.0 - smoothstep(8.0, 70.0, dist)) * smoothstep(0.0, 24.0 * s, source.y);
        col = mix(col, bank * vec3<f32>(0.48, 0.68, 0.74), fade * (1.0 - watery(bank, pond)) * 0.40);
    }
    // Alpha blending into a transparent target leaves premultiplied colour.
    if scene.motion.w > 0.5 {
        let half_texel = scene.size.zw;
        let uv = clamp((pos.xy + distortion) * scene.size.zw, half_texel, 1.0 - half_texel);
        let mirror = textureSampleLevel(reflection, smp, uv, 0.0);
        col += (mirror.rgb * vec3<f32>(0.64, 0.84, 0.92) - col * mirror.a) * (0.38 + fresnel * 0.55);
    }
    let spec = saturate(dot(n, WATER_HALF));
    if spec > 0.85 {
        let focus = mix(850.0, 1850.0, smoothstep(0.18, 0.88, s));
        let l = log2(spec);
        col += vec3<f32>(1.0, 0.93, 0.76) * (0.05 + light.z * light.z) *
            (exp2(l * 105.0) * 0.15 + exp2(l * focus) * (focus * 0.0009));
    }
    col += vec3<f32>(0.46, 0.76, 0.79) * (light.w * 0.56);
    if edge > 0.01 {
        let froth = smoothstep(0.45, 0.9, rough_height(g / 30.0 + t * vec2<f32>(0.06, -0.04)) * rough_height(g / 70.0 - t * 0.03) * 1.6);
        col += vec3<f32>(0.85, 0.92, 0.95) * edge * froth * 0.22;
    }

    return vec4<f32>(mix(base.rgb, col, wet), 1.0);
}
"#;

const SHADER: &str = r#"
struct Camera { origin: vec2<f32>, scale: vec2<f32>, options: vec4<f32> };
@group(0) @binding(0) var<uniform> cam: Camera;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(2) @binding(0) var smp: sampler;

struct Out {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) tap: u32,
) -> Out {
    var o: Out;
    // A soft shadow's taps, on a spiral over a disc flattened onto the ground.
    var xy = p.xy;
    if tap > 0u {
        let a = f32(tap) * 2.39996;
        // A shadow is sharp where it meets the feet and blurs with its caster's height,
        // which the role puts in the colour.
        let reach = cam.options.y * mix(0.1, 1.0, color.r);
        xy += vec2<f32>(cos(a), sin(a) * 0.5) * sqrt(f32(tap) / 7.0) * reach;
    }
    let s = (xy - cam.origin) * cam.scale;
    o.pos = vec4<f32>(s.x - 1.0, 1.0 - s.y, p.z, 1.0);
    o.uv = uv;
    o.color = color;
    return o;
}

// An outline's copy of a role: eight ways round it, at one width or twice it in world pixels.
@vertex
fn vs_outline(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) tap: u32,
) -> Out {
    let a = f32(tap % 8u) * 0.7853982;
    let xy = p.xy + vec2<f32>(cos(a), sin(a)) * f32(tap / 8u + 1u) * 1.25;
    let s = (xy - cam.origin) * cam.scale;
    return Out(vec4<f32>(s.x - 1.0, 1.0 - s.y, p.z, 1.0), uv, color);
}

@vertex
fn vs_reflect(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>, @builtin(instance_index) axis: u32) -> Out {
    let slope = axis & 3u;
    let rise = vec4<f32>(0.0, 64.0, -64.0, 256.0)[slope];
    let feet = f32(axis >> 2u) / 16.0 + rise * uv.x;
    let height = feet - p.y;
    let xy = vec2<f32>(p.x, feet + height);
    let s = (xy - cam.origin) * cam.scale;
    // Clip the 512px stone span to its arches, excluding deck and submerged pier bases.
    let depth = select(0.0, height / 90.0, slope == 3u);
    let fade = select(1.0 - smoothstep(24.0, 235.0, abs(height)), 1.0 - depth, slope == 3u);
    return Out(vec4<f32>(s.x - 1.0, 1.0 - s.y, depth, 1.0), uv, vec4<f32>(color.rgb, color.a * fade));
}

// Magnified textures go through AMD FSR1's edge-adaptive upscaler (EASU) instead of bilinear:
// a Lanczos-2 kernel stretched along the local edge, clamped to the four nearest texels.
// Colours are premultiplied so transparent texels don't darken silhouettes.
fn texel(p: vec2<f32>, dims: vec2<f32>) -> vec4<f32> {
    let c = textureSampleLevel(tex, smp, p / dims, 0.0);
    return vec4<f32>(c.rgb * c.a, c.a);
}

fn luma(c: vec4<f32>) -> f32 {
    let g = sqrt(c.rgb);
    return g.r * 0.5 + g.g + g.b * 0.5 + c.a;
}

fn edge(w: f32, a: f32, b: f32, c: f32, d: f32, e: f32, dir: ptr<function, vec2<f32>>, len: ptr<function, f32>) {
    let dx = d - b;
    let lx = clamp(abs(dx) / max(max(abs(d - c), abs(c - b)), 1e-5), 0.0, 1.0);
    let dy = e - a;
    let ly = clamp(abs(dy) / max(max(abs(e - c), abs(c - a)), 1e-5), 0.0, 1.0);
    *dir += vec2<f32>(dx, dy) * w;
    *len += (lx * lx + ly * ly) * w;
}

fn tap(acc: ptr<function, vec4<f32>>, sum: ptr<function, f32>, off: vec2<f32>, dir: vec2<f32>, len2: vec2<f32>, lob: f32, clp: f32, c: vec4<f32>) {
    let v = vec2<f32>(dot(off, dir), dot(off, vec2<f32>(-dir.y, dir.x))) * len2;
    let d2 = min(dot(v, v), clp);
    var wb = 0.4 * d2 - 1.0;
    var wa = lob * d2 - 1.0;
    wb *= wb;
    wa *= wa;
    let w = (1.5625 * wb - 0.5625) * wa;
    *acc += c * w;
    *sum += w;
}

fn easu(uv: vec2<f32>, dims: vec2<f32>) -> vec4<f32> {
    let p = uv * dims - 0.5;
    let f0 = floor(p) + 0.5;
    let pp = p - floor(p);
    //    b c
    //  e f g h
    //  i j k l
    //    n o
    let b = texel(f0 + vec2(0.0, -1.0), dims);
    let c = texel(f0 + vec2(1.0, -1.0), dims);
    let e = texel(f0 + vec2(-1.0, 0.0), dims);
    let f = texel(f0, dims);
    let g = texel(f0 + vec2(1.0, 0.0), dims);
    let h = texel(f0 + vec2(2.0, 0.0), dims);
    let i = texel(f0 + vec2(-1.0, 1.0), dims);
    let j = texel(f0 + vec2(0.0, 1.0), dims);
    let k = texel(f0 + vec2(1.0, 1.0), dims);
    let l = texel(f0 + vec2(2.0, 1.0), dims);
    let n = texel(f0 + vec2(0.0, 2.0), dims);
    let o = texel(f0 + vec2(1.0, 2.0), dims);
    let lb = luma(b); let lc = luma(c); let le = luma(e); let lf = luma(f);
    let lg = luma(g); let lh = luma(h); let li = luma(i); let lj = luma(j);
    let lk = luma(k); let ll = luma(l); let ln = luma(n); let lo = luma(o);

    var dir = vec2<f32>(0.0);
    var len = 0.0;
    edge((1.0 - pp.x) * (1.0 - pp.y), lb, le, lf, lg, lj, &dir, &len);
    edge(pp.x * (1.0 - pp.y), lc, lf, lg, lh, lk, &dir, &len);
    edge((1.0 - pp.x) * pp.y, lf, li, lj, lk, ln, &dir, &len);
    edge(pp.x * pp.y, lg, lj, lk, ll, lo, &dir, &len);

    let r2 = dot(dir, dir);
    if r2 < 1.0 / 32768.0 {
        dir = vec2<f32>(1.0, 0.0);
    } else {
        dir *= inverseSqrt(r2);
    }
    len *= 0.5;
    len *= len;
    let stretch = dot(dir, dir) / max(abs(dir.x), abs(dir.y));
    let len2 = vec2<f32>(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    let lob = 0.5 + (0.25 - 0.04 - 0.5) * len;
    let clp = 1.0 / lob;

    var acc = vec4<f32>(0.0);
    var sum = 0.0;
    tap(&acc, &sum, vec2(0.0, -1.0) - pp, dir, len2, lob, clp, b);
    tap(&acc, &sum, vec2(1.0, -1.0) - pp, dir, len2, lob, clp, c);
    tap(&acc, &sum, vec2(-1.0, 1.0) - pp, dir, len2, lob, clp, i);
    tap(&acc, &sum, vec2(0.0, 1.0) - pp, dir, len2, lob, clp, j);
    tap(&acc, &sum, vec2(0.0, 0.0) - pp, dir, len2, lob, clp, f);
    tap(&acc, &sum, vec2(-1.0, 0.0) - pp, dir, len2, lob, clp, e);
    tap(&acc, &sum, vec2(1.0, 1.0) - pp, dir, len2, lob, clp, k);
    tap(&acc, &sum, vec2(2.0, 1.0) - pp, dir, len2, lob, clp, l);
    tap(&acc, &sum, vec2(2.0, 0.0) - pp, dir, len2, lob, clp, h);
    tap(&acc, &sum, vec2(1.0, 0.0) - pp, dir, len2, lob, clp, g);
    tap(&acc, &sum, vec2(1.0, 2.0) - pp, dir, len2, lob, clp, o);
    tap(&acc, &sum, vec2(0.0, 2.0) - pp, dir, len2, lob, clp, n);
    let lo4 = min(min(f, g), min(j, k));
    let hi4 = max(max(f, g), max(j, k));
    let m = clamp(acc / sum, lo4, hi4);
    if m.a <= 0.0 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(m.rgb / m.a, m.a);
}

fn sample(uv: vec2<f32>) -> vec4<f32> {
    // Half a level sharper than plain trilinear, which reads soft.
    let linear = textureSampleBias(tex, smp, uv, -0.5);
    let dims = vec2<f32>(textureDimensions(tex));
    let st = uv * dims;
    // Texels per screen pixel; near 1:1 the stretched kernel would only blur.
    let footprint = max(length(dpdx(st)), length(dpdy(st)));
    if footprint > 0.75 || dims.x < 2.0 || cam.options.x < 0.5 {
        return linear;
    }
    return easu(uv, dims);
}

@fragment
fn fs_sprite(i: Out) -> @location(0) vec4<f32> {
    return sample(i.uv) * i.color;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let c1 = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(1.055 * pow(c1, vec3<f32>(1.0 / 2.4)) - 0.055, c1 * 12.92, c1 <= vec3<f32>(0.0031308));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let c1 = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(pow((c1 + 0.055) / 1.055, vec3<f32>(2.4)), c1 / 12.92, c1 <= vec3<f32>(0.04045));
}

// A D3DBLEND factor for source `s` with alpha `a` over `d`, on a target with no alpha.
fn d3d_factor(blend: f32, s: vec3<f32>, a: f32, d: f32) -> vec3<f32> {
    switch i32(round(blend)) {
        case 1, 8, 11: { return vec3<f32>(0.0); }
        case 2, 7: { return vec3<f32>(1.0); }
        case 3: { return s; }
        case 4: { return 1.0 - s; }
        case 6: { return vec3<f32>(1.0 - a); }
        case 9: { return vec3<f32>(d); }
        case 10: { return vec3<f32>(1.0 - d); }
        default: { return vec3<f32>(a); }
    }
}

// The original's blend over grey `d`, in sRGB values, faded towards `d`, in linear light.
fn raw_over(s: vec3<f32>, a: f32, blends: vec2<f32>, fade: f32, d: f32) -> vec3<f32> {
    let r = s * d3d_factor(blends.x, s, a, d) + d * d3d_factor(blends.y, s, a, d);
    return to_linear(mix(vec3<f32>(d), clamp(r, vec3<f32>(0.0), vec3<f32>(1.0)), fade));
}

// The target only adds a colour to what's under it times a factor, so both are fitted to the
// original's result over grey ground, dark to bright. Where the original brightens faster than
// that allows, as when adding, they fit its middle.
struct Raw { add: vec3<f32>, keep: vec3<f32> };

fn raw(i: Out, per_channel: bool) -> Raw {
    let c = sample(i.uv);
    let s = to_srgb(c.rgb);
    let grey = vec3<f32>(0.25, 0.4, 0.7);
    let under = to_linear(grey);
    let y0 = raw_over(s, c.a, i.color.rg, i.color.a, grey.x);
    let y1 = raw_over(s, c.a, i.color.rg, i.color.a, grey.y);
    let y2 = raw_over(s, c.a, i.color.rg, i.color.a, grey.z);
    var keep = clamp((y2 - y0) / (under.z - under.x), vec3<f32>(0.0), vec3<f32>(1.0));
    if !per_channel {
        keep = vec3<f32>(min(keep.r, min(keep.g, keep.b)));
    }
    let add = (y0 + y1 + y2 - keep * (under.x + under.y + under.z)) / 3.0;
    return Raw(clamp(add, vec3<f32>(0.0), vec3<f32>(1.0)), keep);
}

// Without a second colour output, one factor serves all channels: the least of theirs.
@fragment
fn fs_raw(i: Out) -> @location(0) vec4<f32> {
    let f = raw(i, false);
    return vec4<f32>(f.add, 1.0 - f.keep.r);
}

@fragment
fn fs_soft(i: Out) -> @location(0) vec4<f32> {
    return textureSample(tex, smp, i.uv) * i.color;
}

@fragment
fn fs_ground(i: Out) -> @location(0) vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.5) { discard; }
    return vec4<f32>(0.0);
}

@fragment
fn fs_occluder(i: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, textureSample(tex, smp, i.uv).a * i.color.a);
}

@fragment
fn fs_shadow(i: Out) -> @location(0) vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.1) { discard; }
    // Each tap's share of the client's one hard shadow, which took 0.35 off display values.
    return vec4<f32>(0.0, 0.0, 0.0, 1.0 - pow(0.65, 2.2 / 7.0));
}

// Alpha to coverage, with the cut-out at 0.1 sharpened to about a pixel wide.
@fragment
fn fs_opaque(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    let a = (c.a - 0.1) / max(fwidth(c.a), 1e-4) + 0.5;
    if (a <= 0.0) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, clamp(a, 0.0, 1.0));
}

// Sixteen overlapping copies at this alpha make a firm rim that fades at its edge.
fn outline(uv: vec2<f32>, rgb: vec3<f32>) -> vec4<f32> {
    if (textureSample(tex, smp, uv).a < 0.1) { discard; }
    return vec4<f32>(rgb, 0.3);
}

@fragment
fn fs_outline_foe(i: Out) -> @location(0) vec4<f32> {
    return outline(i.uv, vec3<f32>(0.80, 0.05, 0.04));
}

@fragment
fn fs_outline_friend(i: Out) -> @location(0) vec4<f32> {
    return outline(i.uv, vec3<f32>(0.06, 0.36, 1.0));
}

@fragment
fn fs_opaque_cut(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    if (c.a < 0.1) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, 1.0);
}

@fragment
fn fs_alpha_depth(i: Out) -> @location(0) vec4<f32> {
    if (sample(i.uv).a < 0.1 || i.color.a < 0.02) { discard; }
    return vec4<f32>(0.0);
}

@fragment
fn fs_alpha(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    let a = c.a * i.color.a;
    if (c.a < 0.1 || a < 0.02) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, a);
}

fn orb_hash(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn orb_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = orb_hash(i);
    let b = orb_hash(i + vec2<f32>(1.0, 0.0));
    let c = orb_hash(i + vec2<f32>(0.0, 1.0));
    let d = orb_hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn orb_fbm(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var s = 0.0;
    var amp = 0.5;
    let rot = mat2x2<f32>(0.80, -0.60, 0.60, 0.80);
    for (var k = 0; k < 4; k++) {
        s += amp * orb_noise(p);
        p = rot * p * 2.03 + vec2<f32>(13.7, 7.3);
        amp *= 0.5;
    }
    return s;
}

fn orb_bubbles(p: vec2<f32>, t: f32, seed: f32) -> f32 {
    var glow = 0.0;
    for (var layer = 0; layer < 2; layer++) {
        let fl = f32(layer);
        let scale = 3.8 + fl * 2.2;
        let speed = 0.09 + fl * 0.06;
        var q = p * scale;
        q.y += t * speed * scale;
        q.x += sin(q.y * 0.45 + t * (0.7 + fl * 0.3) + seed) * 0.18;
        let cell = floor(q);
        let f = fract(q) - 0.5;
        let h1 = orb_hash(cell + vec2<f32>(seed * 17.3 + fl * 31.1, fl * 11.7));
        if h1 > 0.92 {
            let h2 = orb_hash(cell + vec2<f32>(4.7, seed * 9.1 + fl));
            let off = vec2<f32>(h1 - 0.96, h2 - 0.5) * 0.44;
            let rad = 0.09 + fract(h2 * 13.7) * 0.08;
            let d = length(f - off);
            let rim = smoothstep(rad, rad * 0.62, d) * smoothstep(rad * 0.28, rad * 0.85, d);
            let spec = smoothstep(rad * 0.42, 0.0, length(f - off + vec2<f32>(rad * 0.28, rad * 0.28)));
            glow += (rim * 0.25 + spec * 0.42) * (1.0 - fl * 0.28);
        }
    }
    return min(glow, 1.0);
}

@fragment
fn fs_orb(i: Out) -> @location(0) vec4<f32> {
    let p = i.uv;
    let d = length(p);
    let aa = max(fwidth(d), 0.012);
    let mask = 1.0 - smoothstep(1.0 - aa, 1.0 + aa, d);
    if mask <= 0.001 {
        discard;
    }

    let level = clamp(i.color.r, 0.0, 1.0);
    let trail = clamp(i.color.g, level, 1.0);
    let slosh = i.color.b;
    let is_mana = i.color.a < 0.0;
    let t = select(i.color.a, -i.color.a - 1.0, is_mana);
    let seed = select(1.3, 4.7, is_mana);

    // Sphere normal; the glass bends what's behind it towards the centre.
    let z = sqrt(max(1.0 - d * d, 0.0));
    let n = vec3<f32>(p.x, p.y, z);
    let refr = p * (0.76 + 0.24 * z);
    let light = normalize(vec3<f32>(-0.46, -0.58, 0.67));
    let ndl = max(dot(n, light), 0.0);

    let col_deep = select(vec3<f32>(0.045, 0.002, 0.004), vec3<f32>(0.003, 0.010, 0.085), is_mana);
    let col_body = select(vec3<f32>(0.54, 0.012, 0.012), vec3<f32>(0.012, 0.10, 0.60), is_mana);
    let col_glow = select(vec3<f32>(1.0, 0.20, 0.045), vec3<f32>(0.10, 0.56, 1.0), is_mana);
    let col_surf = select(vec3<f32>(1.0, 0.36, 0.18), vec3<f32>(0.34, 0.78, 1.0), is_mana);
    let col_trail = select(vec3<f32>(0.92, 0.42, 0.08), vec3<f32>(0.28, 0.70, 0.95), is_mana);

    // The surface tilts and ripples only while the level moves.
    let fill_y = 1.0 - 2.0 * level;
    let trail_y = 1.0 - 2.0 * trail;
    let tilt = slosh * p.x * 0.16;
    let wave_amp = min(abs(slosh) * 0.014, 0.012);
    let wave = sin(p.x * 5.0 + t * 2.0 + seed) * wave_amp;
    let surf_y = fill_y + tilt + wave;
    let mid_vis = smoothstep(0.015, 0.09, level) * smoothstep(0.015, 0.09, 1.0 - level);

    // Empty glass above the liquid, lit from below.
    let inv_n = vec3<f32>(-n.x, -n.y, n.z);
    let cavity_lit = max(dot(inv_n, light), 0.0);
    var col = vec3<f32>(0.010, 0.013, 0.019) * (0.65 + 0.75 * z + 1.1 * cavity_lit);
    let above_dist = max(surf_y - p.y, 0.0);
    let up_bounce = exp(-above_dist * 4.5) * (0.12 + 0.12 * z) * smoothstep(0.0, 0.08, level);
    col += col_body * up_bounce * 0.50 + col_glow * up_bounce * 0.15;

    // The trail: what a hit took, still draining.
    let trail_edge = smoothstep(trail_y + tilt - 0.016, trail_y + tilt + 0.016, p.y)
        * (1.0 - smoothstep(surf_y - 0.014, surf_y + 0.014, p.y))
        * smoothstep(0.004, 0.02, trail - level);
    if trail_edge > 0.001 {
        let tw = orb_fbm(refr * 3.5 + vec2<f32>(0.0, t * 0.9));
        let trail_c = col_trail * (0.35 + 0.55 * z) * (0.65 + 0.65 * tw);
        col = mix(col, trail_c, trail_edge * 0.72);
    }

    // The liquid.
    let in_body = smoothstep(surf_y - 0.016, surf_y + 0.016, p.y);
    if in_body > 0.001 {
        let flow1 = refr * 2.55 + vec2<f32>(sin(t * 0.28 + seed) * 0.25, t * 0.22);
        let wx = orb_fbm(flow1 + vec2<f32>(seed, -seed));
        let wy = orb_fbm(flow1 + vec2<f32>(4.1 - seed, 2.9 + seed) + vec2<f32>(0.0, t * 0.14));
        let swirl1 = orb_fbm(refr * 3.15 + (vec2<f32>(wx, wy) - 0.5) * 2.1 + vec2<f32>(seed, t * 0.30));
        let swirl2 = orb_fbm(refr * 2.1 * 0.85 + vec2<f32>(-t * 0.09, t * 0.15) + vec2<f32>(wx * 0.8, wy * 0.8));
        let wisps = pow(clamp((swirl1 * 0.68 + swirl2 * 0.32 - 0.26) / 0.48, 0.0, 1.0), 1.2);

        // Light through the upper left gathers in the lower right.
        let c_dir = clamp(p.x * 0.40 + p.y * 0.91, 0.0, 1.0);
        let c_ring = exp(-pow(d - 0.56, 2.0) / 0.075);
        let caustic = pow(c_dir, 1.7) * c_ring * (0.55 + 0.88 * wisps);

        let thickness = pow(z, 0.88);
        let body_mix = clamp((0.12 + 0.52 * thickness + 0.36 * pow(ndl, 1.35)) * (0.52 + 0.78 * wisps), 0.0, 1.0);
        let glow_mix = clamp(caustic * 0.95 + pow(ndl, 3.0) * 0.22 * wisps, 0.0, 1.0);

        var liq = mix(col_deep, col_body, body_mix);
        liq = mix(liq, col_glow, glow_mix);

        let bub = orb_bubbles(refr, t, seed) * smoothstep(0.0, 0.14, p.y - surf_y) * (0.4 + 0.6 * z);
        liq += col_surf * bub * 0.18;

        col = mix(col, liq, in_body);

        let lip = exp(-pow((p.y - surf_y) / 0.018, 2.0)) * mid_vis * smoothstep(0.96, 0.72, d);
        col += col_surf * lip * 0.42;
    }

    // Edge shading, so the globe meets the ring without a dark band.
    let rim_t = clamp((d - 0.74) / 0.26, 0.0, 1.0);
    let overhang = clamp(0.80 + 0.20 * (-p.x * 0.45 - p.y * 0.88), 0.64, 1.0);
    let bezel_ao = 1.0 - rim_t * rim_t * 0.72 * overhang;
    col *= bezel_ao;

    // The glass: reflection arc, glint, Fresnel rim.
    let ang = atan2(p.y, p.x);
    let da = atan2(sin(ang + 2.32), cos(ang + 2.32));
    let win_arc = exp(-pow((d - 0.67) / 0.068, 2.0) - pow(da / 0.38, 2.0));
    let win_core = exp(-pow((d - 0.66) / 0.032, 2.0) - pow((da + 0.04) / 0.22, 2.0));
    let glint = exp(-(pow(p.x + 0.43, 2.0) + pow(p.y + 0.46, 2.0)) / 0.0022);
    let da2 = atan2(sin(ang - 0.82), cos(ang - 0.82));
    let sub_arc = exp(-pow((d - 0.76) / 0.045, 2.0) - pow(da2 / 0.42, 2.0)) * 0.14;
    let fresnel = pow(1.0 - z, 3.6);
    let edge_glass = smoothstep(0.76, 0.96, d) * (1.0 - smoothstep(0.95, 1.0, d));

    let spec_col = vec3<f32>(1.0, 0.98, 0.94);
    col += spec_col * (win_arc * 0.34 + win_core * 0.42 + glint * 0.72 + sub_arc);
    col += mix(spec_col, col_surf, 0.55) * fresnel * edge_glass * 0.30;

    let glass_wall = smoothstep(0.88, 0.99, d) * 0.68;
    col *= 1.0 - glass_wall;

    // Dither against banding.
    let pix = floor(i.pos.xy);
    let bayer = fract(dot(pix, vec2<f32>(0.7548776, 0.5698403))) - 0.5;
    col = max(col + vec3<f32>(bayer / 56.0), vec3<f32>(0.0));

    return vec4<f32>(col, mask);
}

@fragment
fn fs_xp_liquid(i: Out) -> @location(0) vec4<f32> {
    let p = i.uv;
    let end = i.color.r;
    let x = p.x / i.color.g;
    let t = i.color.b;
    let ready = i.color.a > 0.5 && i.color.a < 1.5;
    let casting = i.color.a > 1.5;
    let gold = vec3<f32>(0.84, 0.40, 0.062);
    let hot = vec3<f32>(1.0, 0.64, 0.14);
    let breath = 0.5 + 0.5 * sin(t * 2.4);
    let front = abs(2.0 * x - 1.0) - t * 2.8;
    let ignite = 1.0 - smoothstep(-0.18, 0.08, front);
    let hue = select(select(gold, hot, ready), mix(hot, vec3<f32>(0.94, 0.028, 0.012), ignite), casting);

    // Light refracts along the tube and pools at the curved leading edge.
    let lens = sqrt(max(1.0 - p.y * p.y, 0.0));
    let edge = end - p.x - min(end * 0.24, 2.6) * (1.0 - lens);
    let aa = max(fwidth(p.x) * 0.6, 0.5);
    let wall = 1.0 - smoothstep(0.63, 1.0, abs(p.y));
    let body = smoothstep(-aa, aa, edge) * wall;
    let drift = select(-0.065, 0.10, casting);
    let q = vec2<f32>(p.x * 0.006, p.y * 0.14);
    let current = orb_fbm(q * 0.72 + vec2<f32>(3.7 - t * 0.035, t * 0.055));
    let flow = orb_fbm(q + vec2<f32>(t * drift, current * 0.85 - t * 0.045));
    let glints = smoothstep(0.23, 0.78, mix(flow, current, 0.32));
    let reflection_y = (p.y + 0.40 + (current - 0.5) * 0.24) / 0.34;
    let reflection = exp(-reflection_y * reflection_y);
    let meniscus = exp(-abs(edge) * 0.37);
    let glow = select(0.14 + 0.025 * sin(t * 1.4), 0.0, ready || casting)
        * smoothstep(0.0, 12.0, end) * exp(-abs(edge) * 0.075);
    let light = 0.22 + 0.39 * lens + 0.42 * glints + glow;
    var lit = hue * (light + 0.27 * reflection) + vec3<f32>(1.0, 0.92, 0.73)
        * (reflection * (0.10 + 0.22 * glints) + meniscus * 0.44 + glow * lens);
    if ready {
        let sweep = exp(-abs(x - (t * 1.25 - 0.12)) * 13.0);
        lit += vec3<f32>(1.0, 0.87, 0.46) * lens * (0.10 + 0.14 * breath + 0.76 * sweep);
    } else if casting {
        let embers = glints * glints * (0.11 + 0.22 * lens);
        let flare = exp(-abs(front) * 8.0) + exp(-abs(edge) * 0.085) * lens;
        lit += vec3<f32>(1.0, 0.34, 0.035) * (embers + flare * 0.82);
    }
    let spill = (1.0 - body) * (1.0 - smoothstep(0.0, 15.0, abs(edge))) * wall * (0.18 + glow);
    // Keep a dim amber reservoir behind the ready window's retreating highlight.
    let reserve = select(0.0, (wall - body - spill) * 0.85, ready);
    let alpha = body + spill + reserve;
    // The brass casts a shadow at the fixed ends, independent of the moving fill.
    let rim = min(p.x, i.color.g - p.x);
    let shadow = 0.82 * exp(-rim / 9.0);
    let light_sum = lit * body + hue * spill + gold * reserve * (0.32 + 0.24 * reflection);
    return vec4<f32>(light_sum * (1.0 - shadow) / max(alpha, 0.001), alpha);
}
"#;

/// `fs_raw` with a factor for each channel, where the GPU blends with a second colour.
const DUAL_SHADER: &str = r#"
struct RawOut {
    @location(0) @blend_src(0) add: vec4<f32>,
    @location(0) @blend_src(1) keep: vec4<f32>,
};

@fragment
fn fs_raw_dual(i: Out) -> RawOut {
    let f = raw(i, true);
    return RawOut(vec4<f32>(f.add, 1.0 - dot(f.keep, vec3<f32>(1.0 / 3.0))), vec4<f32>(f.keep, 0.0));
}
"#;

#[cfg(test)]
mod water_tests {
    use super::*;

    fn bilinear_repeat(rgba: &[u8], w: usize, h: usize, cx: f32, cy: f32, ch: usize) -> f32 {
        let fx = cx.floor();
        let fy = cy.floor();
        let tx = cx - fx;
        let ty = cy - fy;
        let sample = |x: i32, y: i32| -> f32 {
            let x = x.rem_euclid(w as i32) as usize;
            let y = y.rem_euclid(h as i32) as usize;
            rgba[(y * w + x) * 4 + ch] as f32 / 255.0
        };
        let x0 = fx as i32;
        let y0 = fy as i32;
        let v00 = sample(x0, y0);
        let v10 = sample(x0 + 1, y0);
        let v01 = sample(x0, y0 + 1);
        let v11 = sample(x0 + 1, y0 + 1);
        let a = v00 + (v10 - v00) * tx;
        let b = v01 + (v11 - v01) * tx;
        a + (b - a) * ty
    }

    #[test]
    fn enrich_water_mask_north_bank_flag_has_no_false_negatives() {
        let (w, h) = (32usize, 32usize);
        let mut raw = vec![0u8; w * h * 2];
        // Pond reaching the top/left map edges (x=0, y=0) with an island and a 192-tagged corner,
        // while the opposite edges (x=31, y=31) are dry to test repeating-sampler wrap.
        for y in 0..28 {
            for x in 0..28 {
                if (12..15).contains(&x) && (12..15).contains(&y) {
                    continue;
                }
                let mut dist = 255u32;
                for dy in 0..h {
                    for dx in 0..w {
                        let dry = dx >= 28
                            || dy >= 28
                            || ((12..15).contains(&dx) && (12..15).contains(&dy));
                        if dry {
                            let d = ((x as i32 - dx as i32).pow(2) + (y as i32 - dy as i32).pow(2))
                                as f32;
                            dist = dist.min((d.sqrt() * 16.0).round() as u32);
                        }
                    }
                }
                let i = (y * w + x) * 2;
                raw[i] = if x == 4 && y == 4 { 192 } else { 255 };
                raw[i + 1] = dist.min(255) as u8;
            }
        }
        // Verify the top-left edge cell has non-wrapped shore distance > 96.
        assert!(raw[1] > 96);
        let (rgba, blocks, bw, bh) = enrich_water_mask((w as u32, h as u32), &raw);
        assert_eq!((bw, bh), (8, 8));
        assert_eq!(rgba[(4 * w + 4) * 4 + 3], 255);
        assert_eq!(rgba[(6 * w + 6) * 4 + 3], 0);
        // Top-left boundary cell wraps onto dry bottom-right edge and must keep north-bank flag.
        assert_eq!(rgba[2], 255);
        // Deep open water away from both shores and wrapped edges clears the north-bank flag.
        assert_eq!(rgba[(22 * w + 22) * 4 + 2], 0);
        assert!(blocks[0]);

        // Every sub-cell sample where the 6-step bank search finds a dry cell under repeating
        // texture sampling must have cells.z > 0.
        for sy in 0..(h * 4) {
            for sx in 0..(w * 4) {
                let cx = sx as f32 * 0.25;
                let cy = sy as f32 * 0.25;
                if bilinear_repeat(&rgba, w, h, cx, cy, 0) < 0.3 {
                    continue;
                }
                let mut found_bank = false;
                for step in 1..=6 {
                    let d = (step as f32 * 14.0) / 32.0;
                    if bilinear_repeat(&rgba, w, h, cx - d, cy - d, 0) < 0.5 {
                        found_bank = true;
                        break;
                    }
                }
                if found_bank {
                    assert!(
                        bilinear_repeat(&rgba, w, h, cx, cy, 2) > 0.0,
                        "false negative at ({cx}, {cy})"
                    );
                }
            }
        }
    }

    #[test]
    fn water_block_quads_cull_dry_views_and_dilate_at_block_edges() {
        let size = (64u32, 64u32);
        let mut raw = vec![0u8; (size.0 * size.1 * 2) as usize];
        // Put a single wet cell at (21, 21) (interior of 4x4 block (5, 5)).
        let idx = (21 * size.0 + 21) as usize * 2;
        raw[idx] = 255;
        let (_, blocks, bw, bh) = enrich_water_mask(size, &raw);
        let viewport = (1280, 720);
        let mut verts = Vec::new();

        // Dry viewport far from (21, 21).
        let dry_cam = Camera {
            origin: Vec2::new(0.0, 0.0),
            scale: 1.0,
        };
        water_block_quads_grid(size, &blocks, bw, bh, &dry_cam, viewport, &mut verts);
        assert!(verts.is_empty());

        // Camera centered on cell (21, 21): wx = 32*64 = 2048, wy = 16 + 42*16 = 688.
        let wet_cam = Camera {
            origin: Vec2::new(2048.0 - 640.0, 688.0 - 360.0),
            scale: 1.0,
        };
        water_block_quads_grid(size, &blocks, bw, bh, &wet_cam, viewport, &mut verts);
        assert_eq!(verts.len(), 6);
        raw[idx] = 0;
        raw[((20 * size.0 + 20) * 2) as usize] = 255;
        let (_, blocks, bw, bh) = enrich_water_mask(size, &raw);
        water_block_quads_grid(size, &blocks, bw, bh, &wet_cam, viewport, &mut verts);
        // The filter reaches four blocks, merged into two disjoint runs.
        assert_eq!(verts.len(), 12);
    }

    #[test]
    fn a_wrapped_picture_keeps_every_pixel_as_the_view_moves() {
        let size = IVec2::new(7, 5);
        let mut picture = vec![IVec2::MAX; 35];
        let mut at = IVec2::new(-3, 11);
        let zero = at;
        let mut draw = |rects: &[Rect], at: IVec2| {
            let off = (at - zero).rem_euclid(size);
            for (turn, part) in rects.iter().flat_map(|&r| wrapped(r, off, size)) {
                let turn = IVec2::new(turn as i32 & 1, turn as i32 >> 1);
                for y in part[1]..part[3] {
                    for x in part[0]..part[2] {
                        let p = IVec2::new(x, y);
                        picture[(y * size.x + x) as usize] = at + p - off + turn * size;
                    }
                }
            }
            for y in 0..size.y {
                for x in 0..size.x {
                    let q = (IVec2::new(x, y) + off).rem_euclid(size);
                    let kept = picture[(q.y * size.x + q.x) as usize];
                    assert_eq!(kept, at + IVec2::new(x, y));
                }
            }
        };
        draw(&[[0, 0, size.x, size.y]], at);
        for step in [(2, 0), (0, -3), (-6, 4), (1, 1), (0, 0), (5, -4), (-3, -2)] {
            let step = IVec2::from(step);
            at += step;
            draw(&exposed(step, IVec2::ZERO, size), at);
        }
    }

    #[test]
    fn a_kept_cloud_picture_covers_the_view_till_it_is_drawn_again() {
        let mut clouds = CloudView::default();
        let span = Vec2::new(1440.0, 1800.0);
        let mut drawn = 0;
        for i in 0..600 {
            let now = 1000.0 + i as f64 * 1000.0 / 60.0;
            // Standing, running, then a dash.
            let x = [0.0, 5.0, 40.0][i / 200] * (i % 200) as f32;
            let min = Vec2::new(x, -x);
            let (stale, corner) = clouds.show(min, span, 1.5, now);
            drawn += stale as u32;
            assert!(corner.cmple(min).all() && (corner + clouds.span).cmpge(min + span).all());
        }
        assert!((100..250).contains(&drawn), "drawn {drawn} times");
        assert!(clouds.show(Vec2::ZERO, span, 1.5, 0.0).0, "time went back");
        assert!(clouds.show(Vec2::ZERO, span, 1.6, 0.0).0, "zoomed");
    }

    #[test]
    fn rgba8_bank_packing_is_exact() {
        for step in 0..=6 {
            let bank = (step * 14) as f32;
            let quantized = ((bank / 84.0) * 255.0).round() / 255.0;
            let decoded = (quantized * 6.0).round() * 14.0;
            assert_eq!(decoded, bank);
        }
    }

    #[test]
    fn fast_watery_matches_reference() {
        let smoothstep = |e0: f32, e1: f32, x: f32| -> f32 {
            let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let reference = |c: [f32; 3], pond: f32| -> f32 {
            let s = [
                c[0].max(0.0).sqrt(),
                c[1].max(0.0).sqrt(),
                c[2].max(0.0).sqrt(),
            ];
            let hi = s[0].max(s[1].max(s[2]));
            let span = hi - s[0].min(s[1].min(s[2]));
            if span < 0.02 {
                return 0.0;
            }
            let mut hue = if hi == s[0] {
                60.0 * (s[1] - s[2]) / span
            } else if hi == s[1] {
                60.0 * (2.0 + (s[2] - s[0]) / span)
            } else {
                60.0 * (4.0 + (s[0] - s[1]) / span)
            };
            hue = (hue + 360.0) % 360.0;
            let sat = span / hi.max(1e-3);
            let start = 172.0 + (143.0 - 172.0) * pond;
            smoothstep(start, start + 8.0, hue)
                * (1.0 - smoothstep(250.0, 265.0, hue))
                * smoothstep(0.15, 0.3, sat)
        };
        let fast = |c: [f32; 3], pond: f32| -> f32 {
            if c[0] >= c[1].max(c[2]) {
                return 0.0;
            }
            let s = [
                c[0].max(0.0).sqrt(),
                c[1].max(0.0).sqrt(),
                c[2].max(0.0).sqrt(),
            ];
            let hi = s[1].max(s[2]);
            let span = hi - s[0].min(s[1].min(s[2]));
            if span < 0.02 {
                return 0.0;
            }
            let hue = if hi == s[1] {
                60.0 * (2.0 + (s[2] - s[0]) / span)
            } else {
                60.0 * (4.0 + (s[0] - s[1]) / span)
            };
            let sat = span / hi.max(1e-3);
            let start = 172.0 + (143.0 - 172.0) * pond;
            smoothstep(start, start + 8.0, hue)
                * (1.0 - smoothstep(250.0, 265.0, hue))
                * smoothstep(0.15, 0.3, sat)
        };
        for pond in [0.0, 0.5, 1.0] {
            for r in (0..=10).map(|v| v as f32 / 10.0) {
                for g in (0..=10).map(|v| v as f32 / 10.0) {
                    for b in (0..=10).map(|v| v as f32 / 10.0) {
                        let a = reference([r, g, b], pond);
                        let f = fast([r, g, b], pond);
                        assert!(
                            (a - f).abs() < 1e-5,
                            "mismatch at ({r},{g},{b}) pond={pond}: {a} vs {f}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    #[test]
    fn a_window_waits_for_its_pictures_then_stays() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let (device, queue) = device(&adapter).unwrap();
        let root = std::env::temp_dir().join(format!("fetih-window-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["c3.wdf", "data.wdf"] {
            let empty = [*b"PFDW", 0u32.to_le_bytes(), 12u32.to_le_bytes()].concat();
            std::fs::write(root.join(name), empty).unwrap();
        }
        let vfs = Vfs::open(&root).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let mut gfx = Gfx::new(device, queue, Arc::new(vfs));
        for path in ["frame", "icon"] {
            gfx.textures.insert(path.into(), Slot::Loading);
        }
        let uv = [0.0, 0.0, 1.0, 1.0];
        let window = |gfx: &mut Gfx, f: &mut Frame, pictures: &[&str]| {
            f.clear();
            f.quad("white", Vec2::ZERO, Vec2::ONE, uv, [1.0; 4]);
            let w = gfx.begin_window(f, "sheet");
            for p in pictures {
                if gfx.texture_size(p).is_some() {
                    f.quad(p, Vec2::ZERO, Vec2::ONE, uv, [1.0; 4]);
                }
            }
            // Joins the draw before the window.
            f.quad("white", Vec2::ONE, Vec2::ONE, uv, [1.0; 4]);
            f.glyph(GLYPH_ATLAS, Vec2::ONE, Vec2::ONE, uv, [1.0; 4]);
            gfx.end_window(f, w);
            f.draws.len()
        };
        let mut f = Frame::default();
        assert_eq!(window(&mut gfx, &mut f, &["frame"]), 1);
        assert_eq!((f.draws[0].count, f.indices.len()), (6, 6));
        let picture = tq::tex::Rgba {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
        };
        gfx.upload("frame", &picture);
        assert_eq!(window(&mut gfx, &mut f, &["frame"]), 4);
        gfx.tick += 1;
        assert_eq!(window(&mut gfx, &mut f, &["frame", "icon"]), 4);
        gfx.tick += 2;
        assert_eq!(window(&mut gfx, &mut f, &["frame", "icon"]), 1);
    }

    /// Effects drawn over grey and coloured ground come out about as the original's blending of
    /// the same sRGB values does, where a GPU is at hand.
    #[test]
    fn raw_effects_blend_like_the_original() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
            return;
        };
        let (device, queue) = device(&adapter).unwrap();
        let dual = device
            .features()
            .contains(wgpu::Features::DUAL_SOURCE_BLENDING);
        let root = std::env::temp_dir().join(format!("fetih-raw-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["c3.wdf", "data.wdf"] {
            let empty = [*b"PFDW", 0u32.to_le_bytes(), 12u32.to_le_bytes()].concat();
            std::fs::write(root.join(name), empty).unwrap();
        }
        let vfs = Vfs::open(&root).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let mut gfx = Gfx::new(device, queue, Arc::new(vfs));
        // Art in sRGB values with alpha, its source and destination blends, and how far off
        // it may come out. Adding can't be matched over both dark and bright ground.
        let effects: [([f32; 4], u8, u8, f32); 5] = [
            ([0.9, 0.6, 0.2, 0.5], 5, 6, if dual { 0.03 } else { 0.08 }),
            ([0.15, 0.1, 0.3, 0.7], 5, 6, if dual { 0.03 } else { 0.08 }),
            ([0.3, 0.5, 0.8, 0.6], 5, 7, 0.14),
            ([0.5, 0.4, 0.2, 1.0], 3, 7, 0.14),
            ([0.4, 0.7, 0.2, 1.0], 8, 4, if dual { 0.03 } else { 0.2 }),
        ];
        let grounds = [
            [0.25, 0.25, 0.25],
            [0.5, 0.5, 0.5],
            [0.7, 0.7, 0.7],
            [0.45, 0.55, 0.3],
            [0.6, 0.45, 0.35],
        ];
        let to_linear = |c: f32| {
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        let cell = 8.0;
        let mut frame = Frame::default();
        for (g, ground) in grounds.iter().enumerate() {
            let [r, gr, b] = ground.map(to_linear);
            let at = Vec2::new(0.0, g as f32 * cell);
            let size = Vec2::new(effects.len() as f32 * cell, cell);
            frame.quad("white", at, size, [0.0, 0.0, 1.0, 1.0], [r, gr, b, 1.0]);
        }
        for (e, &(art, asb, adb, _)) in effects.iter().enumerate() {
            let pixels = art.map(|c| (c * 255.0).round() as u8).to_vec();
            let art_key = format!("art{e}");
            gfx.upload(
                &art_key,
                &tq::tex::Rgba {
                    width: 1,
                    height: 1,
                    pixels,
                },
            );
            for g in 0..grounds.len() {
                let at = Vec2::new(e as f32, g as f32) * cell;
                let verts = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|uv| Vertex {
                    pos: [at.x + uv[0] * cell, at.y + uv[1] * cell, 0.0],
                    uv,
                    color: [f32::from(asb), f32::from(adb), 1.0, 1.0],
                });
                frame.effect(
                    &art_key,
                    Blend::Raw,
                    true,
                    None,
                    &verts,
                    &[0, 1, 2, 2, 1, 3],
                );
            }
        }
        let size = (
            (effects.len() as f32 * cell) as u32,
            (grounds.len() as f32 * cell) as u32,
        );
        let camera = Camera {
            origin: Vec2::ZERO,
            scale: 1.0,
        };
        let img = gfx.screenshot(size, &[(&camera, &frame)]).unwrap();
        for (g, ground) in grounds.iter().enumerate() {
            for (e, &(art, asb, adb, within)) in effects.iter().enumerate() {
                let got = img.get_pixel(e as u32 * 8 + 4, g as u32 * 8 + 4);
                for ch in 0..3 {
                    let (s, a, d) = (art[ch], art[3], ground[ch]);
                    let factor = |blend| match blend {
                        3 => s,
                        4 => 1.0 - s,
                        5 => a,
                        6 => 1.0 - a,
                        7 => 1.0,
                        _ => 0.0,
                    };
                    let want = (s * factor(asb) + d * factor(adb)).clamp(0.0, 1.0);
                    let off = (f32::from(got[ch]) / 255.0 - want).abs();
                    assert!(off <= within, "effect {e} over ground {g}: {off} off");
                }
            }
        }
    }
}
