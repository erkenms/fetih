use std::collections::HashMap;
use std::ops::Range;
use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::{IVec2, Vec2, Vec4, Vec4Swizzles};
use tq::Vfs;
use wgpu::util::DeviceExt;

use crate::air::Gust;
use crate::chasm::{Corner, Slabs};

const COLOR: wgpu::TextureFormat = if WEB {
    wgpu::TextureFormat::Rgba8UnormSrgb
} else {
    wgpu::TextureFormat::Bgra8UnormSrgb
};
/// Light past white, for what shines.
const LIGHT: wgpu::TextureFormat = if WEB {
    wgpu::TextureFormat::Rgba8Unorm
} else {
    wgpu::TextureFormat::Rgba16Float
};
/// Packed HDR format for chasm stage buffers when supported (32-bit vs 64-bit `Rgba16Float`),
/// cutting tile and memory bandwidth in half without losing highlight range.
fn stage_format(device: &wgpu::Device) -> wgpu::TextureFormat {
    if device
        .features()
        .contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE)
    {
        wgpu::TextureFormat::Rg11b10Ufloat
    } else {
        LIGHT
    }
}
/// Drawn by WebGL, which has no storage buffers and not every texture format: pages on the
/// website, with no world.
const WEB: bool = cfg!(all(target_arch = "wasm32", not(feature = "game")));
/// Where there are no threads.
const ALONE: bool = cfg!(target_arch = "wasm32");
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const SAMPLES: u32 = 4;
const SHADOW_MASK: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const SHADOW_RADIUS: f32 = 12.0;
/// Copies of a hovered role drawn round it for its outline: eight ways, at two widths.
const OUTLINE_TAPS: u32 = 16;
/// Copies of a role that its shadow is blurred of.
const SHADE_TAPS: u32 = 16;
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
#[derive(Clone)]
pub struct Batch {
    pub texture: String,
    pub first: u32,
    pub opaque: u32,
    pub count: u32,
    pub shadow: bool,
    pub water: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Reflection,
    Sprite,
    /// A picture of a plant, moved by the wind texel by texel.
    Plant,
    Orb,
    OrbShield,
    XpLiquid,
    /// The liquid of a life bar.
    Tube,
    Shadow,
    Silhouette,
    Penumbra,
    Opaque,
    /// Role cut-outs without alpha to coverage.
    OpaqueCut,
    /// A body of water: the LoveStone.
    Water,
    Alpha,
    /// Depth prepass for translucent roles so only their nearest surface blends.
    AlphaDepth,
    EffectAlpha,
    EffectAdd,
    /// The heart of flowers under the LoveStone.
    Pool,
    EffectRaw,
    EffectRawAlpha,
    EffectRawAdd,
    Soft,
    SoftAdd,
    /// Motion-blurred 2D sheet (dragon arrival), smeared along `Place`'s UV delta in one pass.
    Smear,
    /// What stands before the sky, taken out of the light that comes from it.
    Occluder,
    /// Marks the stencil where the ground is solid; roles' shadows fall only there.
    Ground,
    /// The hovered role's outline, red for a foe, blue for a friend, drawn just under it.
    OutlineFoe,
    OutlineFriend,
    /// Counts in the stencil where the hovered role is: its outline stays off it.
    OutlineHole,
    /// A role as a soft, dark shade of itself: many faint copies, a little apart.
    Shade,
}

/// The stencil's bits that `Kind::OutlineHole` counts in.
const HOLE_BITS: u32 = 0x7F;
/// Set on solid ground and cleared as its shadow is drawn.
const GROUND_BIT: u32 = 0x80;

/// How an effect meets what's under it.
#[derive(Clone, Copy, PartialEq)]
pub enum Blend {
    Over,
    Add,
    /// As the original blends sRGB values, where linear light leaves dim or thin art too faint:
    /// `color.r` and `color.g` are the source and destination blends, as Direct3D numbers them.
    Raw,
    /// A picture with a pool in it, whose water moves: red is the seconds.
    Pool,
}

/// What fills a life bar.
#[derive(Clone, Copy)]
pub enum Fluid {
    Blood,
    Mana,
    Shield,
}

/// `light` as the blue of a [`Blend::Raw`] vertex, for its texture to be drawn in that light.
pub fn lit_in(light: [f32; 3]) -> f32 {
    let n = (light.iter()).fold(0, |n, c| n << 5 | (c.clamp(0.0, 1.0) * 31.0).round() as u32);
    -(n as f32) - 1.0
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
    kind: Kind,
    clamp_uv: bool,
    /// Its texture's name in [`Frame::names`].
    name: (u32, u32),
    first: u32,
    count: u32,
    /// Its [`Place`], counted from one; 0 leaves the vertices where they are.
    place: u32,
}

impl Draw {
    fn range(&self) -> Range<u32> {
        self.first..self.first + self.count
    }
}

/// Where the vertex shader puts a draw's vertices, as its `Place`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Place {
    at: [f32; 2],
    /// Depth is a vertex's own, times `scale`, from `depth` on.
    depth: f32,
    scale: f32,
    light: f32,
    /// The line a reflection is mirrored at, and how it rises across the texture.
    feet: f32,
    slope: u32,
    /// The size of a plant's picture.
    more: u32,
}

impl Place {
    const STILL: Self = Self {
        at: [0.0; 2],
        depth: 0.0,
        scale: 1.0,
        light: 1.0,
        feet: 0.0,
        slope: 0,
        more: 0,
    };
}

/// Copies of a draw an instance index can tell apart, below its place.
const COPIES: u32 = 32;

#[derive(Default)]
pub struct RoleMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    pub shadow_bounds: Option<(Vec2, Vec2)>,
    /// A box round all its vertices but the shadow's, also those of no triangle.
    pub around: (Vec2, Vec2),
    /// How far down the ground it stands on or is over is.
    pub feet: f32,
    /// The parts of the world that show, seen from where it is to be drawn, if it need not be
    /// built for others.
    pub views: Vec<(Vec2, Vec2)>,
    /// Off all its `views`: only its shadow is built.
    pub hidden: bool,
    /// The box round its triangles but the shadow's, once asked for.
    close: OnceLock<Option<(Vec2, Vec2)>>,
}

/// The least and the greatest place of `vertices` on the screen, all numbers of one at once.
pub fn around(vertices: &[Vertex]) -> (Vec2, Vec2) {
    let (mut min, mut max) = (Vec4::INFINITY, Vec4::NEG_INFINITY);
    for v in vertices {
        let at = Vec4::new(v.pos[0], v.pos[1], v.pos[2], v.uv[0]);
        (min, max) = (min.min(at), max.max(at));
    }
    (min.xy(), max.xy())
}

impl RoleMesh {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.batches.clear();
        self.shadow_bounds = None;
        self.close = OnceLock::new();
        self.views.clear();
        self.hidden = false;
    }

    /// The box round its triangles but the shadow's, if it has any.
    pub fn close_box(&self) -> Option<(Vec2, Vec2)> {
        *self.close.get_or_init(|| {
            let corners = self.lit().flatten().flatten().map(|&i| {
                let [x, y, _] = self.vertices[i as usize].pos;
                (Vec2::new(x, y), Vec2::new(x, y))
            });
            corners.reduce(|(min, max), (p, _)| (min.min(p), max.max(p)))
        })
    }

    /// Whether it may be off all its views if it stands at `feet`.
    pub fn hides(&self, feet: Vec2) -> bool {
        let shows = |(min, max): &(Vec2, Vec2)| feet.cmpge(*min).all() && feet.cmple(*max).all();
        !self.views.is_empty() && !self.views.iter().any(shows)
    }

    /// Ends a batch: the indices from `first` on.
    pub fn close(&mut self, texture: &str, first: usize, opaque: bool, shadow: bool) {
        let count = (self.indices.len() - first) as u32;
        self.batches.push(Batch {
            texture: texture.to_owned(),
            first: first as u32,
            opaque: if opaque { count } else { 0 },
            count,
            shadow,
            water: false,
        });
    }

    /// The triangles that aren't its shadow's, by batch.
    pub fn lit(&self) -> impl Iterator<Item = &[[u32; 3]]> {
        self.batches.iter().filter(|b| !b.shadow).map(|b| {
            let indices = &self.indices[b.first as usize..][..b.count as usize];
            indices.as_chunks().0
        })
    }
}

/// `mesh`, emptied to be built again, or a new one where the mouse may still ask for the old.
pub fn anew(mesh: &mut Arc<RoleMesh>) -> &mut RoleMesh {
    if Arc::get_mut(mesh).is_none() {
        *mesh = Arc::default();
    }
    let mesh = Arc::get_mut(mesh).expect("nobody else has it");
    mesh.clear();
    mesh
}

#[derive(Default)]
pub struct MonsterMesh {
    pub mesh: Arc<RoleMesh>,
    pub min: Vec2,
    pub max: Vec2,
    /// Where it is to be drawn.
    pub stands: Vec<Vec2>,
    first: Option<u32>,
}

pub const WHOLE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// How far below a role's feet the water that mirrors it may be: painted banks have no altitude.
pub const BANK: f32 = 32.0;

/// Whether what fills the box from `lo` to `hi` and stands at `feet` is too far off `view` for it,
/// its shadow or its reflection to show, or for the mouse to be near it.
pub fn off_view((min, max): (Vec2, Vec2), lo: Vec2, mut hi: Vec2, feet: f32) -> bool {
    const MARGIN: f32 = 160.0;
    hi.y = hi.y.max(2.0 * (feet + BANK) - lo.y);
    !((lo - MARGIN).cmple(max).all() && (hi + MARGIN).cmpge(min).all())
}

/// Counted from here on, an index is one of the frame's figures'.
const FIGURES: u32 = 1 << 31;

/// One frame's geometry, back to front.
#[derive(Default)]
pub struct Frame {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    draws: Vec<Draw>,
    places: Vec<Place>,
    /// Whole meshes drawn as they are, with the vertices before each, and the room all take.
    figures: Vec<(Arc<RoleMesh>, u32)>,
    figure_room: [u32; 2],
    /// No quad joins the draws before this: they may be moved.
    cut: usize,
    /// What water reflects: a draw, its indices and its mirrored place.
    reflections: Vec<(usize, Range<u32>, u32)>,
    names: String,
    /// True if the frame contains 3D/depth-tested draws (roles, effects).
    has_3d: bool,
    /// View depth at the middle of the depth range; the world's camera sets it.
    pub depth_origin: f32,
    /// The part of the world that shows, if only that need be drawn.
    pub view: Option<(Vec2, Vec2)>,
    pub monsters: Vec<MonsterMesh>,
    reused_indices: usize,
    /// Draws before this are the back layers.
    sky: usize,
    /// Bounds of all projected shadows, before the blur.
    shadows: Option<(Vec2, Vec2)>,
    /// Draws before this are the ground, which water is drawn into.
    ground: Option<usize>,
    pub role: RoleMesh,
    /// How much brighter than it is the next role is drawn, as one just struck.
    pub glow: f32,
    /// Pixels to a unit, if quads are to start and end on whole pixels.
    pub snap: f32,
    /// Whether it follows a view that zooms: words stand and grow between pixels.
    pub sliding: bool,
    /// Active window origin `(logical, physical)`. Rounding relative to it keeps
    /// internal cell sizes, borders, and item boxes constant while dragging.
    snap_origin: Option<(Vec2, Vec2)>,
}

impl Frame {
    /// Its draw calls and triangles.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.draws.len(),
            (self.indices.len() + self.figure_room[1] as usize + self.reused_indices) / 3,
        )
    }

    /// Ends the draws so far, and says where what comes next begins.
    pub fn mark(&mut self) -> [usize; 3] {
        [self.cut(), self.vertices.len(), self.indices.len()]
    }

    /// Lays what was drawn since [`Frame::mark`] in black instead, once at each of `stamps`: how
    /// far it moves, and how dark it is where it was solid.
    pub fn stamp(&mut self, mark: [usize; 3], stamps: impl Iterator<Item = (Vec2, f32)>) {
        let [first, vertex, index] = mark;
        let draws = self.draws.split_off(first);
        let vertices = self.vertices.split_off(vertex);
        let indices = self.indices.split_off(index);
        for (by, dark) in stamps {
            let more = (self.vertices.len() - vertex) as u32;
            let start = (self.indices.len() - index) as u32;
            self.vertices.extend(vertices.iter().map(|v| Vertex {
                pos: [v.pos[0] + by.x, v.pos[1] + by.y, v.pos[2]],
                color: [0.0, 0.0, 0.0, dark * v.color[3]],
                ..*v
            }));
            self.indices.extend(indices.iter().map(|i| i + more));
            for d in &draws {
                let d = Draw {
                    first: d.first + start,
                    ..*d
                };
                // One picture's stamps are one draw.
                match self.draws[first..].last_mut() {
                    Some(last) if draws.len() == 1 => last.count += d.count,
                    _ => self.draws.push(d),
                }
            }
        }
    }

    /// Ends the draws so far, and says how many there are.
    pub fn cut(&mut self) -> usize {
        self.cut = self.draws.len();
        self.cut
    }

    /// Puts the draws from `first` on in the order of `ranges`, which hold them all.
    pub fn reorder(&mut self, first: usize, ranges: impl Iterator<Item = Range<usize>>) {
        let old: Vec<_> = self.draws.drain(first..).collect();
        for range in ranges {
            self.draws
                .extend(&old[range.start - first..range.end - first]);
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
        self.places.clear();
        self.figures.clear();
        self.figure_room = [0; 2];
        self.view = None;
        self.cut = 0;
        self.reflections.clear();
        self.reused_indices = 0;
        for m in &mut self.monsters {
            m.first = None;
        }
        self.names.clear();
        self.has_3d = false;
        self.sky = 0;
        self.ground = None;
        self.shadows = None;
        self.snap_origin = None;
    }

    fn texture(&self, d: &Draw) -> &str {
        &self.names[d.name.0 as usize..d.name.1 as usize]
    }

    /// Adds a draw of the indices from `first` on.
    fn push(&mut self, kind: Kind, texture: &str, clamp_uv: bool, first: u32) {
        let start = self.names.len() as u32;
        self.names.push_str(texture);
        self.draws.push(Draw {
            kind,
            clamp_uv,
            name: (start, self.names.len() as u32),
            first,
            count: self.indices.len() as u32 - first,
            place: 0,
        });
    }

    fn put(&mut self, place: Place) -> u32 {
        self.places.push(place);
        self.places.len() as u32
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

    fn reflect(&mut self, draw: usize, indices: Range<u32>, feet: f32, slope: u32) {
        let place = match self.draws[draw].place {
            0 => Place::STILL,
            _ if self.draws[draw].kind == Kind::Plant => Place::STILL,
            i => self.places[i as usize - 1],
        };
        let place = self.put(Place {
            feet,
            slope,
            ..place
        });
        self.reflections.push((draw, indices, place));
    }

    pub fn reflect_role(&mut self, start: usize, feet: f32) {
        for i in start..self.draws.len() {
            let d = self.draws[i];
            if matches!(d.kind, Kind::Opaque | Kind::Alpha) {
                self.reflect(i, d.range(), feet, 0);
            }
        }
    }

    pub fn reflect_sprite(&mut self, feet: f32, quads: u32) {
        let texture = self.texture(self.draws.last().unwrap());
        // Twin City's railings are painted into the bank. These cutouts only hide passersby.
        if texture.starts_with("data/map/mapobj/newplain/city/ct") {
            return;
        }
        // Only the near rails and piers face the water. Offsets measure the
        // waterline at the left edge from the bottom of each padded texture.
        let (offset, slope) = match texture.rsplit('/').next().unwrap() {
            "cbridge04.dds" => (14.0, 2),
            "cbridge05.dds" => (28.0, 2),
            "cbridge06.dds" => (40.0, 2),
            "cbridge07.dds" => (-2.0, 2),
            "cbridge08.dds" | "cbridge09.dds" => (63.0, 1),
            "cbridge10.dds" => (69.0, 1),
            "cbridge11.dds" => (53.0, 1),
            "wbridge04.dds" | "wbridge05.dds" | "wbridge06.dds" | "wbridge07.dds" => (9.0, 2),
            "bridge05.dds" => (340.0, 3),
            "bridge06.dds" => (298.0, 3),
            "bridge07.dds" => (308.0, 3),
            name if name.starts_with("cbridge") || name.starts_with("wbridge") => return,
            _ => (0.0, 0),
        };
        // Adjacent sprites sharing a texture can be batched into one draw.
        let end = self.indices.len() as u32;
        self.reflect(
            self.draws.len() - 1,
            end - 6 * quads..end,
            feet - offset,
            slope,
        );
    }

    pub fn sprite(&mut self, texture: &str, pos: Vec2, size: Vec2) {
        self.quad(texture, pos, size, WHOLE, [1.0; 4]);
    }

    /// Locks pixel snapping relative to `at` (snapped to a whole pixel), returning the previous origin.
    pub fn set_snap_origin(&mut self, at: Vec2) -> Option<(Vec2, Vec2)> {
        let origin = (self.snap > 0.0).then(|| (at, (at * self.snap).round()));
        std::mem::replace(&mut self.snap_origin, origin)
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
        self.quad_points(texture, corners(pos, size), uv, color);
    }

    /// A glass orb (`fs_orb`): `params` is `[level, trail, slosh, time]`, time negative for mana
    /// (`t = -time - 1`).
    pub fn orb(&mut self, pos: Vec2, size: Vec2, params: [f32; 4]) {
        let quad = tinted(corners(pos, size), [-1.0, -1.0, 1.0, 1.0], params);
        self.quads_of(Kind::Orb, "white", quad);
    }

    /// A bar of the orbs' liquid (`fs_tube`): `level` of it full, drained from `trail`.
    pub fn tube(&mut self, pos: Vec2, size: Vec2, fluid: Fluid, [level, trail, time]: [f32; 3]) {
        let (pos, size) = self.snap_rect(pos, size);
        let long = 2.0 * size.x / size.y;
        let params = [level, trail, 1000.0 * fluid as u32 as f32 + long, time];
        let quad = tinted(corners(pos, size), [0.0, -1.0, long, 1.0], params);
        self.quads_of(Kind::Tube, "white", quad);
    }

    /// A crescent of `texture` in an orb's right side (`fs_orb_shield`): `params` is `[width,
    /// time, glow]`, a glow over 1 a flash.
    pub fn orb_shield(
        &mut self,
        texture: &str,
        pos: Vec2,
        size: Vec2,
        [width, time, glow]: [f32; 3],
    ) {
        let params = [width, time, glow, 1.0];
        let quad = tinted(corners(pos, size), [-1.0, -1.0, 1.0, 1.0], params);
        self.quads_of(Kind::OrbShield, texture, quad);
        self.draws.last_mut().unwrap().clamp_uv = false;
    }

    pub fn xp_liquid(&mut self, pos: Vec2, size: Vec2, ratio: f32, time: f32) {
        let end = size.x * ratio;
        let shown = Vec2::new((end + 16.0).min(size.x), size.y);
        let params = [end, size.x, time, 0.0];
        let quad = tinted(corners(pos, shown), [0.0, -1.0, shown.x, 1.0], params);
        self.quads_of(Kind::XpLiquid, "white", quad);
    }

    pub(crate) fn diamond(&mut self, center: Vec2, half: Vec2, color: [f32; 4]) {
        let points = [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|p| center + half * p);
        self.quad_points("white", points, WHOLE, color);
    }

    pub(crate) fn quad_points(
        &mut self,
        texture: &str,
        points: [Vec2; 4],
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        self.quad_list(texture, [(points, uv)], color);
    }

    /// Quads of one texture and colour, by their corners.
    pub fn quad_list(
        &mut self,
        texture: &str,
        quads: impl IntoIterator<Item = ([Vec2; 4], [f32; 4])>,
        color: [f32; 4],
    ) {
        let quads = quads.into_iter();
        let verts = quads.flat_map(|(points, uv)| tinted(points, uv, color));
        self.quads_of(Kind::Sprite, texture, verts);
    }

    /// Quads of a smooth texture, four corners a quad, sampled without sharpening: cheap to
    /// cover the view with.
    pub fn soft(&mut self, texture: &str, soft: Soft, verts: &[Vertex]) {
        let kind = match soft {
            Soft::Over => Kind::Soft,
            Soft::Light => Kind::SoftAdd,
            Soft::Ground => Kind::Ground,
        };
        if !verts.is_empty() {
            self.quads_of(kind, texture, verts.iter().copied());
        }
    }

    /// A plant's picture at `pos`, growing from `root` in it, at `t` seconds; `gust` says how
    /// hard the wind blows at a point. Says how many quads it is.
    pub fn plant(
        &mut self,
        texture: &str,
        (pos, size): (Vec2, Vec2),
        root: Vec2,
        kind: u32,
        t: f64,
        gust: impl Fn(Vec2) -> f32,
    ) -> u32 {
        // The gust comes over it from side to side.
        const SIDE: u32 = 2;
        let first = self.grid_verts(SIDE, SIDE, |x, y| {
            let uv = Vec2::new(x as f32, y as f32) / SIDE as f32;
            let at = pos + size * uv;
            Vertex {
                pos: at.extend(gust(at)).into(),
                uv: uv.into(),
                color: [1.0; 4],
            }
        });
        let foot = pos + root;
        let place = self.put(Place {
            depth: foot.x,
            scale: foot.y,
            feet: t as f32,
            slope: kind | (root.y.clamp(1.0, size.y) as u32) << 3,
            more: size.x as u32 | (size.y as u32) << 16,
            ..Place::STILL
        });
        self.push(Kind::Plant, texture, true, first);
        self.draws.last_mut().unwrap().place = place;
        SIDE * SIDE
    }

    /// Shared-vertex soft grid, batched with adjacent `Soft::Over` draws of the same texture.
    pub fn soft_grid(
        &mut self,
        texture: &str,
        cols: u32,
        rows: u32,
        vertex: impl Fn(u32, u32) -> Vertex,
    ) {
        let first = self.grid_verts(cols, rows, vertex);
        self.batch(Kind::Soft, texture, first);
    }

    /// Shared-vertex motion-blurred grid. When `tile` is false, `smear` is a UV delta (wrapping U,
    /// transparent outside V in 0..=1). When `tile` is true, `smear` is a screen-pixel delta
    /// clamped to each 4×4 atlas cell, repeated `copies` times along `step`.
    #[allow(clippy::too_many_arguments)]
    pub fn smear_grid(
        &mut self,
        texture: &str,
        smear: Vec2,
        tile: bool,
        copies: u32,
        step: Vec2,
        cols: u32,
        rows: u32,
        vertex: impl Fn(u32, u32) -> Vertex,
    ) {
        let first = self.indices.len() as u32;
        for n in 0..copies {
            let shift = step * ((n as f32 + 0.5) / copies as f32 - 0.5);
            self.grid_verts(cols, rows, |x, y| {
                let mut v = vertex(x, y);
                v.pos[0] += shift.x;
                v.pos[1] += shift.y;
                v
            });
        }
        if self.indices.len() as u32 == first {
            return;
        }
        let place = self.put(Place {
            depth: smear.x,
            feet: smear.y,
            slope: u32::from(tile),
            ..Place::STILL
        });
        self.push(Kind::Smear, texture, tile, first);
        self.draws.last_mut().unwrap().place = place;
    }

    fn grid_verts(&mut self, cols: u32, rows: u32, vertex: impl Fn(u32, u32) -> Vertex) -> u32 {
        let first = self.indices.len() as u32;
        let base = self.vertices.len() as u32;
        let stride = cols + 1;
        self.vertices.reserve((stride * (rows + 1)) as usize);
        self.indices.reserve((6 * cols * rows) as usize);
        for y in 0..=rows {
            for x in 0..=cols {
                self.vertices.push(vertex(x, y));
            }
        }
        for y in 0..rows {
            for x in 0..cols {
                let i = base + y * stride + x;
                self.indices
                    .extend([i, i + 1, i + stride + 1, i, i + stride + 1, i + stride]);
            }
        }
        first
    }

    /// Quads, four corners each, joined to the last draw where it's alike.
    fn quads_of(&mut self, kind: Kind, texture: &str, verts: impl IntoIterator<Item = Vertex>) {
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        self.vertices.extend(verts);
        for quad in (base..self.vertices.len() as u32).step_by(4) {
            self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| quad + i));
        }
        self.batch(kind, texture, first);
    }

    fn batch(&mut self, kind: Kind, texture: &str, first: u32) {
        if self.indices.len() as u32 == first {
            return;
        }
        if let Some(last) = self.draws[self.cut..].last()
            && last.kind == kind
            && last.first + last.count == first
            && self.texture(last) == texture
        {
            self.draws.last_mut().unwrap().count = self.indices.len() as u32 - last.first;
        } else {
            self.push(kind, texture, true, first);
        }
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
        let kind = match blend {
            Blend::Over => Kind::EffectAlpha,
            Blend::Add => Kind::EffectAdd,
            Blend::Pool => Kind::Pool,
            Blend::Raw => match verts.first().map(|v| (v.color[0] as u8, v.color[1] as u8)) {
                Some((5, 6)) if verts.iter().all(|v| v.color[0] == 5.0 && v.color[1] == 6.0) => {
                    Kind::EffectRawAlpha
                }
                Some((5, 2 | 7))
                    if verts
                        .iter()
                        .all(|v| v.color[0] == 5.0 && (v.color[1] == 2.0 || v.color[1] == 7.0)) =>
                {
                    Kind::EffectRawAdd
                }
                _ => Kind::EffectRaw,
            },
        };
        if let Some(last) = self.draws[self.cut..].last()
            && last.kind == kind
            && last.clamp_uv == clamp_uv
            && last.place == 0
            && last.first + last.count == first
            && self.texture(last) == texture
        {
            self.draws.last_mut().unwrap().count = self.indices.len() as u32 - last.first;
        } else {
            self.push(kind, texture, clamp_uv, first);
        }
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
    /// is on: its copies, shifted round it in one colour, go after its shadow and before it, with
    /// its own shape cut out of them, so only a rim shows even where another role hides it.
    pub fn outline(&mut self, from: usize, foe: bool) {
        let kind = if foe {
            Kind::OutlineFoe
        } else {
            Kind::OutlineFriend
        };
        // The painted water has holes, which the body doesn't.
        let start = self.names.len() as u32;
        self.names.push_str("white");
        let white = (start, self.names.len() as u32);
        let role = &self.draws[from..];
        let copies = |kind| {
            role.iter()
                .filter(|d| matches!(d.kind, Kind::Opaque | Kind::Water | Kind::Alpha))
                .map(move |d| Draw {
                    kind,
                    name: if d.kind == Kind::Water { white } else { d.name },
                    ..*d
                })
        };
        let shells: Vec<Draw> = copies(Kind::OutlineHole).chain(copies(kind)).collect();
        let at = from
            + role
                .iter()
                .take_while(|d| matches!(d.kind, Kind::Shadow | Kind::Penumbra))
                .count();
        for r in &mut self.reflections {
            if r.0 >= at {
                r.0 += shells.len();
            }
        }
        self.draws.splice(at..at, shells);
    }

    /// [`Frame::outline`] of a role and of the board `texture`, which the interface draws over it.
    pub fn outline_with(
        &mut self,
        from: usize,
        foe: bool,
        texture: &str,
        (at, size): (Vec2, Vec2),
        depth: f32,
    ) {
        let z = depth_at(self.depth_origin, depth);
        let board = tinted(corners(at, size), WHOLE, [1.0; 4]).map(|mut v| {
            v.pos[2] = z;
            v
        });
        self.quads_of(Kind::Alpha, texture, board);
        self.outline(from, foe);
        self.draws.pop();
    }

    /// How many draws and vertices there are, for [`Frame::shade`].
    pub fn marks(&self) -> (usize, usize) {
        (self.draws.len(), self.vertices.len())
    }

    /// Makes the see-through role drawn since `from` a shade that stands at `feet`: soft, dark,
    /// swaying like smoke and thinner toward the ground. `back` puts it that much farther off.
    pub fn shade(&mut self, (draw, vertex): (usize, usize), feet: f32, back: f32, now: f64) {
        let t = (now / 1000.0 % 3600.0) as f32;
        for v in &mut self.vertices[vertex..] {
            let high = (feet - v.pos[1]).max(0.0);
            v.pos[0] += (high * 0.07 - t * 2.6).sin() * (high * 0.025).min(3.0);
            v.pos[2] += back;
            v.color[3] *= 0.6 + 0.4 * (high / 45.0).min(1.0);
        }
        let role = self.draws.split_off(draw);
        let role = role.into_iter().filter(|d| d.kind != Kind::AlphaDepth);
        self.draws.extend(role.map(|d| match d.kind {
            Kind::Alpha => Draw {
                kind: Kind::Shade,
                ..d
            },
            _ => d,
        }));
    }

    /// Where in the buffers the indices counted `range` are.
    fn placed(&self, range: &Range<u32>) -> Range<u32> {
        match range.start.checked_sub(FIGURES) {
            Some(start) => {
                let start = self.indices.len() as u32 + start;
                start..start + range.len() as u32
            }
            None => range.clone(),
        }
    }

    /// Takes `mesh` in as it is, and says where its indices begin.
    fn share(&mut self, mesh: &Arc<RoleMesh>) -> u32 {
        let [vertices, indices] = self.figure_room;
        self.figures.push((Arc::clone(mesh), vertices));
        self.figure_room = [
            vertices + mesh.vertices.len() as u32,
            indices + mesh.indices.len() as u32,
        ];
        FIGURES + indices
    }

    /// Draws `mesh`, whose indices from `first` on are in already.
    fn mesh(&mut self, mesh: &RoleMesh, first: u32, at: Vec2, depth: f32) {
        let light = 1.0 + std::mem::take(&mut self.glow);
        let place = self.put(Place {
            at: at.into(),
            depth: 0.5 + (depth - self.depth_origin) / DEPTH_SPAN,
            scale: 1.0 / DEPTH_SPAN,
            light,
            ..Place::STILL
        });
        self.has_3d |= !mesh.batches.is_empty();
        if let Some((lo, hi)) = self.cast(mesh, at) {
            let quad = tinted(corners(lo, hi - lo), [-1., -1., 1., 1.], [1.; 4]);
            self.quads_of(Kind::Penumbra, "", quad);
        }
        for pass in [Kind::Shadow, Kind::Opaque, Kind::AlphaDepth, Kind::Alpha] {
            for b in &mesh.batches {
                let (start, count) = match pass {
                    Kind::Shadow if b.shadow => (0, b.count),
                    Kind::Opaque if !b.shadow => (0, b.opaque),
                    Kind::Alpha | Kind::AlphaDepth if !b.shadow => (b.opaque, b.count - b.opaque),
                    _ => continue,
                };
                if count > 0 {
                    let kind = if b.water && pass == Kind::Opaque {
                        Kind::Water
                    } else {
                        pass
                    };
                    self.push(kind, &b.texture, false, self.indices.len() as u32);
                    let draw = self.draws.last_mut().unwrap();
                    draw.first = first + b.first + start;
                    (draw.count, draw.place) = (count, place);
                }
            }
        }
    }

    /// Counts the shadow of `mesh` to those cast on the ground, and says where it falls.
    fn cast(&mut self, mesh: &RoleMesh, at: Vec2) -> Option<(Vec2, Vec2)> {
        let (lo, hi) = (mesh.shadow_bounds).filter(|_| self.ground.is_some())?;
        let (lo, hi) = (lo + at, hi + at);
        let (min, max) = self.shadows.get_or_insert((lo, hi));
        *min = min.min(lo);
        *max = max.max(hi);
        Some((lo, hi))
    }

    /// Whether `mesh` is too far off the view for it, its shadow or its reflection to show. If
    /// so, only the reach of its shadow counts, which the shadows' picture is sized by.
    fn unseen(&mut self, mesh: &RoleMesh, at: Vec2) -> bool {
        let Some(view) = self.view else {
            return false;
        };
        let (mut lo, mut hi) = mesh.around;
        if let Some((a, b)) = mesh.shadow_bounds {
            (lo, hi) = (lo.min(a), hi.max(b));
        }
        if !mesh.hidden && !off_view(view, lo + at, hi + at, mesh.feet + at.y) {
            return false;
        }
        self.cast(mesh, at);
        self.glow = 0.0;
        true
    }

    /// Draws a copy of `mesh`, for what is drawn after to change.
    pub fn figure(&mut self, mesh: &RoleMesh, depth: f32) {
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        self.vertices.extend_from_slice(&mesh.vertices);
        self.indices.extend(mesh.indices.iter().map(|i| i + base));
        self.mesh(mesh, first, Vec2::ZERO, depth);
    }

    /// Draws `mesh` itself in the world; a window's may still fade.
    pub fn whole_figure(&mut self, mesh: &Arc<RoleMesh>, depth: f32) {
        if self.ground.is_none() {
            return self.figure(mesh, depth);
        }
        if self.unseen(mesh, Vec2::ZERO) {
            return;
        }
        let first = self.share(mesh);
        self.mesh(mesh, first, Vec2::ZERO, depth);
    }

    pub fn take_role(&mut self, depth: f32) {
        let mut mesh = std::mem::take(&mut self.role);
        self.figure(&mesh, depth);
        mesh.clear();
        self.role = mesh;
    }

    pub fn monster(&mut self, slot: usize, at: Vec2, depth: f32) {
        let mesh = Arc::clone(&self.monsters[slot].mesh);
        if self.unseen(&mesh, at) {
            return;
        }
        let first = match self.monsters[slot].first {
            Some(first) => {
                self.reused_indices += mesh.indices.len();
                first
            }
            None => self.share(&mesh),
        };
        self.mesh(&mesh, first, at, depth);
        self.monsters[slot].first = Some(first);
    }
}

pub fn corners(pos: Vec2, size: Vec2) -> [Vec2; 4] {
    [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y].map(|p| pos + size * p)
}

/// A quad's corners in one colour, showing a texture between `uv` (u0, v0, u1, v1).
pub(crate) fn tinted(points: [Vec2; 4], uv: [f32; 4], color: [f32; 4]) -> [Vertex; 4] {
    let [u0, v0, u1, v1] = uv;
    let uvs = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    std::array::from_fn(|i| Vertex {
        pos: [points[i].x, points[i].y, 0.0],
        uv: uvs[i],
        color,
    })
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
    let mesh = Arc::get_mut(&mut frame.monsters[0].mesh).unwrap();
    mesh.vertices = vec![Vertex::zeroed(); 3];
    mesh.indices = vec![0, 1, 2];
    mesh.batches.push(Batch {
        texture: "test".into(),
        first: 0,
        count: 3,
        opaque: 3,
        shadow: false,
        water: false,
    });
    for _ in 0..2 {
        frame.clear();
        frame.monster(0, Vec2::X, 0.0);
        frame.sprite("tile", Vec2::ZERO, Vec2::ONE);
        frame.monster(0, Vec2::Y, 1.0);
        assert_eq!(frame.counts(), (3, 4));
        assert_eq!((frame.figure_room, frame.indices.len()), ([3, 3], 6));
        assert_eq!([0, 1, 2].map(|i| frame.draws[i].place), [1, 0, 2]);
        assert_eq!(frame.draws[0].range(), frame.draws[2].range());
        for (place, (at, depth)) in frame
            .places
            .iter()
            .zip([([1.0, 0.0], 0.0), ([0.0, 1.0], 1.0)])
        {
            assert_eq!((place.at, place.depth), (at, depth_at(0.0, depth)));
        }
    }
}

#[test]
fn batched_sprites_keep_separate_reflection_axes() {
    let mut frame = Frame::default();
    for y in [10.0, 20.0] {
        frame.sprite("tree", Vec2::Y * y, Vec2::ONE);
        frame.reflect_sprite(y + 1.0, 1);
    }
    assert_eq!(frame.draws.len(), 1);
    assert_eq!(frame.reflections, [(0, 0..6, 1), (0, 6..12, 2)]);
    assert_eq!([0, 1].map(|i| frame.places[i].feet), [11.0, 21.0]);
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
        /// The number it was made as.
        id: u32,
        size: Vec2,
        /// The picture within the texture (u0, v0, u1, v1), inside a border of its neighbours.
        uv: [f32; 4],
        /// Read from the client's files, so it can go when it's long unused.
        file: bool,
        used: u64,
    },
    Missing,
}

/// Something made on a thread of its own, which whoever needs it sooner waits for or makes.
type Later<T> = Arc<LazyLock<T, Box<dyn FnOnce() -> T + Send>>>;
type Pipeline = Later<wgpu::RenderPipeline>;

fn later<T>(make: impl FnOnce() -> T + Send + 'static) -> Later<T> {
    Arc::new(LazyLock::new(Box::new(make)))
}

/// How a pipeline draws, but for its fragment shader.
struct How {
    vs: &'static str,
    corners: &'static [wgpu::VertexBufferLayout<'static>],
    onto: &'static [wgpu::TextureFormat],
    blend: Option<wgpu::BlendState>,
    writes: wgpu::ColorWrites,
    samples: u32,
    depth: Option<wgpu::DepthStencilState>,
}

impl Default for How {
    fn default() -> Self {
        Self {
            vs: "vs",
            corners: &[],
            onto: &[COLOR],
            blend: None,
            writes: wgpu::ColorWrites::ALL,
            samples: 1,
            depth: None,
        }
    }
}

impl How {
    fn make(
        self,
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        module: &wgpu::ShaderModule,
        fs: &str,
    ) -> wgpu::RenderPipeline {
        let target = |&format| {
            Some(wgpu::ColorTargetState {
                format,
                blend: self.blend,
                write_mask: self.writes,
            })
        };
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(fs),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module,
                entry_point: Some(self.vs),
                compilation_options: Default::default(),
                buffers: self.corners,
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &self.onto.iter().map(target).collect::<Vec<_>>(),
            }),
            primitive: Default::default(),
            depth_stencil: self.depth,
            multisample: wgpu::MultisampleState {
                count: self.samples,
                // Cut-out edges of role meshes come out smooth, at their sharpened alpha.
                alpha_to_coverage_enabled: fs == "fs_opaque",
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
}

const fn corners_of<T>(
    attributes: &'static [wgpu::VertexAttribute],
) -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<T>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes,
    }
}

const VERTICES: &[wgpu::VertexBufferLayout] = &[corners_of::<Vertex>(
    &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4],
)];
const WATER_QUADS: &[wgpu::VertexBufferLayout] = &[corners_of::<[f32; 2]>(
    &wgpu::vertex_attr_array![0 => Float32x2],
)];
const SLAB_CORNERS: &[wgpu::VertexBufferLayout] = &[corners_of::<Corner>(
    &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x4, 3 => Float32, 4 => Float32x3],
)];

/// Every pipeline, each made when a thread gets to it or a draw needs it.
struct Pipelines {
    /// By kind and samples a pixel; the single ones are for flat pictures.
    draws: HashMap<(Kind, u32), Pipeline>,
    /// The world's last touch, straight onto the view, and onto many samples a pixel.
    finish: Pipeline,
    finish_over: Pipeline,
    slab: Pipeline,
    void: Pipeline,
    fill: Pipeline,
    show: Pipeline,
    /// What shines in a stage, its shafts, and those with its glow.
    light: [Pipeline; 3],
    veil: Pipeline,
    daylight: [Pipeline; 2],
    cloud_shade: Pipeline,
    water_sky: Pipeline,
    prepare_water: Pipeline,
    /// Clear part of the kept ground and of its classification.
    wipe_ground: Pipeline,
    wipe_water: Pipeline,
    waves: Pipeline,
    water: Pipeline,
}

struct Layouts {
    /// Bind groups of so many textures: one, two, what the finish reads, and what the water does.
    texture: wgpu::BindGroupLayout,
    pair: wgpu::BindGroupLayout,
    finish: wgpu::BindGroupLayout,
    water: wgpu::BindGroupLayout,
    /// Water mask, noise, precomputed sandstorm carried factor, and heights.
    mask: wgpu::BindGroupLayout,
    sampler: wgpu::BindGroupLayout,
    scene: wgpu::BindGroupLayout,
    /// A camera and its frame's places.
    camera: wgpu::BindGroupLayout,
}

impl Layouts {
    fn new(device: &wgpu::Device) -> Self {
        let layout = |visibility, types: &[wgpu::BindingType]| {
            let entries: Vec<_> = (0..)
                .zip(types)
                .map(|(binding, &ty)| wgpu::BindGroupLayoutEntry {
                    binding,
                    visibility,
                    ty,
                    count: None,
                })
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: None,
                entries: &entries,
            })
        };
        let texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let buffer = |ty| wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let uniform = buffer(wgpu::BufferBindingType::Uniform);
        let places = if WEB {
            uniform
        } else {
            buffer(wgpu::BufferBindingType::Storage { read_only: true })
        };
        let fragment = wgpu::ShaderStages::FRAGMENT;
        let vertex = wgpu::ShaderStages::VERTEX;
        let textures = |n| layout(fragment, &vec![texture; n]);
        Self {
            texture: textures(1),
            pair: textures(2),
            finish: textures(7),
            water: textures(7),
            mask: textures(4),
            sampler: layout(
                fragment,
                &[wgpu::BindingType::Sampler(
                    wgpu::SamplerBindingType::Filtering,
                )],
            ),
            scene: layout(vertex | fragment, &[uniform]),
            camera: layout(vertex | fragment, &[uniform, places]),
        }
    }
}

impl Pipelines {
    fn new(device: &wgpu::Device, layouts: &Layouts) -> Self {
        use wgpu::CompareFunction::{Always, Equal, Less, LessEqual};
        use wgpu::{BlendComponent, BlendFactor, BlendState, StencilOperation as Stencil};
        let module = |source: String| {
            let device = device.clone();
            // A browser refuses slopes taken under an `if` on what a whole drawing has the same.
            let source = ["diagnostic(off, derivative_uniformity);\n", &source].concat();
            later(move || {
                device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: None,
                    source: wgpu::ShaderSource::Wgsl(source.into()),
                })
            })
        };
        let layout = |groups: &[&wgpu::BindGroupLayout]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &groups.iter().map(|&g| Some(g)).collect::<Vec<_>>(),
                immediate_size: 0,
            })
        };
        let Layouts {
            texture,
            pair,
            finish,
            water,
            mask,
            sampler,
            scene,
            camera,
        } = layouts;
        let source = if WEB {
            SHADER.replace(PLACES, PLACES_WEB)
        } else {
            SHADER.into()
        };
        let sprites = (module(source), layout(&[camera, texture, sampler]));
        let lit_mod = module([COMMON, DAYLIGHT].concat());
        let lit = (lit_mod.clone(), layout(&[texture, scene, sampler]));
        let lit_pair = (lit_mod, layout(&[pair, scene, sampler]));
        let finishes = (
            module([COMMON, FINISH].concat()),
            layout(&[finish, scene, mask, sampler]),
        );
        let waters = module([COMMON, WATER, CLOUDS].concat());
        let on_ground = (waters.clone(), layout(&[texture, scene, mask, sampler]));
        let on_water = (waters.clone(), layout(&[water, scene, mask, sampler]));
        let alone = (waters, layout(&[]));
        // In the order they're made: first what the first screen is drawn with, last what's rare.
        let mut todo = Vec::new();
        let mut later = |from: &(Later<wgpu::ShaderModule>, wgpu::PipelineLayout), fs, how: How| {
            let ((module, layout), device) = (from.clone(), device.clone());
            let pipeline = later(move || how.make(&device, &layout, &module, fs));
            todo.push(pipeline.clone());
            pipeline
        };

        let blend = |src_factor, dst_factor| BlendComponent {
            src_factor,
            dst_factor,
            operation: wgpu::BlendOperation::Add,
        };
        let over = Some(BlendState::ALPHA_BLENDING);
        let additive = Some(BlendState {
            color: blend(BlendFactor::SrcAlpha, BlendFactor::One),
            alpha: blend(BlendFactor::One, BlendFactor::One),
        });
        let hide = blend(BlendFactor::Zero, BlendFactor::OneMinusSrcAlpha);
        let occlude = Some(BlendState {
            color: hide,
            alpha: hide,
        });
        let mut draws = HashMap::new();
        for (kind, fs, blend) in [
            (Kind::Sprite, "fs_sprite", over),
            (Kind::Orb, "fs_orb", over),
            (Kind::OrbShield, "fs_orb_shield", over),
            (Kind::Soft, "fs_soft", over),
            (Kind::SoftAdd, "fs_soft", additive),
            (
                Kind::Smear,
                "fs_smear",
                Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            ),
            (Kind::Reflection, "fs_soft", over),
            (Kind::Occluder, "fs_occluder", occlude),
            (Kind::XpLiquid, "fs_xp_liquid", over),
            (Kind::Tube, "fs_tube", over),
        ] {
            let how = How {
                vs: match kind {
                    Kind::Reflection => "vs_reflect",
                    Kind::Smear => "vs_smear",
                    _ => "vs",
                },
                corners: VERTICES,
                blend,
                ..Default::default()
            };
            draws.insert((kind, 1), later(&sprites, fs, how));
        }
        let finish = later(&finishes, "fs", How::default());
        let screen = |onto| How {
            onto,
            ..Default::default()
        };
        let quads = |onto| How {
            vs: "vs_quad",
            corners: WATER_QUADS,
            ..screen(onto)
        };
        let cloud_shade = later(&on_ground, "cloud_lut", screen(&[CLOUD_SHADE]));
        let water_sky = later(&on_ground, "sky_lut", screen(&[WATER_SKY]));
        let prepare_water = later(&on_ground, "prepare", quads(&[CLASSES]));
        let waves = later(&on_ground, "waves", quads(&WAVE_FORMATS));
        let depth = |compare, face, read_mask, write_mask| {
            Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(compare == Less),
                depth_compare: Some(compare),
                stencil: wgpu::StencilState {
                    front: face,
                    back: face,
                    read_mask,
                    write_mask,
                },
                bias: Default::default(),
            })
        };
        let plain = |compare| depth(compare, wgpu::StencilFaceState::IGNORE, 0xFF, 0xFF);
        let how = How {
            samples: SAMPLES,
            depth: plain(Always),
            ..Default::default()
        };
        let water = later(&on_water, "fs", how);

        let marks = |compare, pass_op| wgpu::StencilFaceState {
            compare,
            fail_op: Stencil::Keep,
            depth_fail_op: Stencil::Keep,
            pass_op,
        };
        // What `fs_raw*` leaves to blending: its colour plus what's under it times its factor.
        let mut raw = (
            "fs_raw",
            "fs_raw_alpha",
            "fs_raw_add",
            Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        );
        let mut raws = sprites.clone();
        let dual = wgpu::Features::DUAL_SOURCE_BLENDING;
        if device.features().contains(dual) {
            raw = (
                "fs_raw_dual",
                "fs_raw_alpha_dual",
                "fs_raw_add_dual",
                Some(BlendState {
                    color: blend(BlendFactor::One, BlendFactor::Src1),
                    alpha: BlendComponent::OVER,
                }),
            );
            raws.0 = module(["enable dual_source_blending;", SHADER, DUAL_SHADER].concat());
        }
        for (kind, fs, blend, compare) in [
            (Kind::Shadow, "fs_shadow", over, Always),
            (Kind::Penumbra, "fs_penumbra", over, Always),
            (Kind::Opaque, "fs_opaque", None, Less),
            (Kind::Ground, "fs_ground", None, Always),
            (Kind::Sprite, "fs_sprite", over, Always),
            (Kind::Plant, "fs_plant", over, Always),
            (Kind::EffectAlpha, "fs_sprite", over, LessEqual),
            (Kind::EffectAdd, "fs_sprite", additive, LessEqual),
            (Kind::Pool, "fs_pool", over, LessEqual),
            (Kind::EffectRaw, raw.0, raw.3, LessEqual),
            (Kind::EffectRawAlpha, raw.1, raw.3, LessEqual),
            (Kind::EffectRawAdd, raw.2, raw.3, LessEqual),
            (Kind::AlphaDepth, "fs_alpha_depth", None, Less),
            (Kind::Alpha, "fs_alpha", over, LessEqual),
            (Kind::Soft, "fs_soft", over, Always),
            (Kind::SoftAdd, "fs_soft", additive, Always),
            (
                Kind::Smear,
                "fs_smear",
                Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                Always,
            ),
            (Kind::OutlineFoe, "fs_outline_foe", over, LessEqual),
            (Kind::OutlineFriend, "fs_outline_friend", over, LessEqual),
            (Kind::OutlineHole, "fs_alpha_depth", None, Always),
            (Kind::OpaqueCut, "fs_opaque_cut", None, Less),
            (Kind::Water, "fs_water", None, Less),
            (Kind::Shade, "fs_shade", over, LessEqual),
            (Kind::Orb, "fs_orb", over, Always),
            (Kind::OrbShield, "fs_orb_shield", over, Always),
            (Kind::XpLiquid, "fs_xp_liquid", over, Always),
            (Kind::Tube, "fs_tube", over, Always),
        ] {
            let how = How {
                vs: match kind {
                    Kind::OutlineFoe | Kind::OutlineFriend => "vs_outline",
                    Kind::Shade => "vs_shade",
                    Kind::Penumbra => "vs_penumbra",
                    Kind::Smear => "vs_smear",
                    Kind::Plant => "vs_plant",
                    _ => "vs",
                },
                corners: VERTICES,
                blend,
                writes: match kind {
                    Kind::AlphaDepth | Kind::Ground | Kind::OutlineHole => {
                        wgpu::ColorWrites::empty()
                    }
                    _ => wgpu::ColorWrites::ALL,
                },
                samples: SAMPLES,
                depth: match kind {
                    Kind::Ground => depth(compare, marks(Always, Stencil::Replace), 0, GROUND_BIT),
                    Kind::Shadow | Kind::Penumbra => {
                        depth(compare, marks(Equal, Stencil::Zero), GROUND_BIT, GROUND_BIT)
                    }
                    Kind::OutlineHole => depth(
                        compare,
                        marks(Always, Stencil::IncrementClamp),
                        0,
                        HOLE_BITS,
                    ),
                    // Against `GROUND_BIT`, which has none of the hole's bits.
                    Kind::OutlineFoe | Kind::OutlineFriend => {
                        depth(compare, marks(Equal, Stencil::Keep), HOLE_BITS, 0)
                    }
                    _ => plain(compare),
                },
                ..Default::default()
            };
            let from = if matches!(
                kind,
                Kind::EffectRaw | Kind::EffectRawAlpha | Kind::EffectRawAdd
            ) {
                &raws
            } else {
                &sprites
            };
            draws.insert((kind, SAMPLES), later(from, fs, how));
        }
        let max = BlendComponent {
            operation: wgpu::BlendOperation::Max,
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
        };
        let mask = How {
            vs: "vs_silhouette",
            corners: VERTICES,
            blend: Some(BlendState {
                color: max,
                alpha: max,
            }),
            samples: SAMPLES,
            ..screen(&[SHADOW_MASK])
        };
        draws.insert(
            (Kind::Silhouette, SAMPLES),
            later(&sprites, "fs_silhouette", mask),
        );
        let across = How {
            vs: "vs_across",
            corners: VERTICES,
            ..screen(&[SHADOW_MASK])
        };
        draws.insert((Kind::Penumbra, 1), later(&sprites, "fs_across", across));
        let stage_fmt = stage_format(device);
        let stage_screen: &[wgpu::TextureFormat] = if stage_fmt == LIGHT {
            &[LIGHT]
        } else {
            &[wgpu::TextureFormat::Rg11b10Ufloat]
        };
        let made = Self {
            draws,
            finish,
            cloud_shade,
            water_sky,
            prepare_water,
            waves,
            water,
            wipe_ground: later(&alone, "wipe_ground", screen(&[COLOR])),
            wipe_water: later(&alone, "wipe_water", screen(&[CLASSES])),
            veil: later(&finishes, "fs_veil", screen(&[LIGHT, LIGHT])),
            slab: later(
                &finishes,
                "fs_slab",
                How {
                    vs: "vs_slab",
                    corners: SLAB_CORNERS,
                    blend: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    ..screen(stage_screen)
                },
            ),
            fill: later(&finishes, "fs_fill", screen(stage_screen)),
            void: later(&finishes, "fs_void", screen(stage_screen)),
            show: later(&finishes, "fs_show", screen(&[COLOR])),
            light: ["fs_bright", "fs_rays", "fs_glow"]
                .map(|fs| later(&finishes, fs, screen(stage_screen))),
            daylight: [
                later(&lit, "streaks_rim", screen(&[COLOR, COLOR])),
                later(&lit_pair, "beams_spill", screen(&[COLOR])),
            ],
            finish_over: later(
                &finishes,
                "fs",
                How {
                    samples: SAMPLES,
                    ..Default::default()
                },
            ),
        };
        // A browser makes them beside the game by itself, once it is asked.
        if ALONE && !WEB {
            todo.iter()
                .for_each(|pipeline| _ = LazyLock::force(pipeline));
        }
        let todo = Arc::new(Mutex::new(todo.into_iter()));
        for () in std::iter::repeat_n((), PIPELINE_THREADS) {
            let todo = todo.clone();
            let next = move || todo.lock().unwrap().next();
            std::thread::spawn(move || {
                while let Some(pipeline) = next() {
                    LazyLock::force(&pipeline);
                }
            });
        }
        made
    }
}

/// A picture of the clouds, kept as [`CloudView`] says.
struct Clouds {
    picture: wgpu::TextureView,
    view: CloudView,
}

pub struct Gfx {
    pub device: wgpu::Device,
    queue: wgpu::Queue,
    layouts: Layouts,
    pipelines: Pipelines,
    clamp: wgpu::BindGroup,
    repeat: wgpu::BindGroup,
    layers: Vec<Layer>,
    belt: Belt,
    textures: HashMap<String, Slot>,
    /// Number of entries in `textures` currently in `Slot::Loading`.
    loading_count: usize,
    /// Textures made so far, which tells them apart.
    made: u32,
    requests: Sender<String>,
    /// Those asked for, which a browser loads itself ([`Gfx::load`]).
    jobs: Arc<Mutex<Receiver<String>>>,
    done: Sender<(String, Option<Made>)>,
    copies: Copies,
    loaded: Receiver<(String, Option<Made>)>,
    /// One for each texture that a thread has loaded and nobody received yet.
    ahead: Receiver<()>,
    /// What fills the textures that came, for the next frame to copy first.
    fills: Vec<Fill>,
    targets: Option<Targets>,
    stage: Option<Stage>,
    slab_corners: wgpu::Buffer,
    cloud_shade: Clouds,
    water_sky: Clouds,
    water_quads: Vec<[f32; 2]>,
    water_quads_buf: wgpu::Buffer,
    /// Cache key `(map, origin_bits, scale_bits, viewport)` for `water_quads_buf`.
    water_quads_key: Option<(net::MapId, [u32; 2], u32, (u32, u32))>,
    /// Scratch buffer for uploading `Place::STILL` + `frame.places` without per-frame allocation.
    places_scratch: Vec<Place>,
    /// Whether the current viewport overlaps any water cell.
    pub water_in_view: bool,
    /// The map whose water mask is up, and the mask.
    water_mask: Option<WaterMask>,
    /// The finish's inputs for the veil, which reads none of them.
    veil_inputs: wgpu::BindGroup,
    noise: wgpu::TextureView,
    /// The noise's height, small enough for the GPU's cache where foam reads it far apart.
    heights: wgpu::TextureView,
    noise_group: wgpu::BindGroup,
    mask_fallback: wgpu::BindGroup,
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
    look: Graphics,
    glyphs: GlyphAtlas,
    tick: u64,
    /// Pictures asked for while still loading, counted up: a window that asked for one waits.
    waiting: u64,
    /// The windows shown, by name, with the last tick each was, as one shown stays, and since
    /// when it is.
    windows: HashMap<&'static str, (u64, f64)>,
    clock: f64,
    /// Whether frames follow each other closely enough for a window to fade in.
    flowing: bool,
}

const WINDOW_FADE_MS: f64 = 110.0;

/// Where a window's draws begin in a [`Frame`], to take them back while it waits for a picture.
pub struct Window {
    name: &'static str,
    waiting: u64,
    draws: usize,
    vertices: usize,
    indices: usize,
    names: usize,
    /// How many indices the draw before had, which the window's first quad may have joined.
    last: Option<u32>,
    has_3d: bool,
}

const CLOUD_SHADE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const WATER_SKY: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
/// Where the water is (see `classify`).
const CLASSES: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// Threads that make the pipelines.
const PIPELINE_THREADS: usize = if ALONE { 0 } else { 3 };
const LOADERS: usize = if ALONE { 0 } else { 4 };
/// How many loaded textures may wait to be received: more than a frame takes, but not a map's.
const WAITING: usize = 64;
/// The floats of the shaders' `Scene`.
const SCENE_FLOATS: usize = 40;
const ATLAS_SIZE: u32 = 2048;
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
    wet: WetBlocks,
}

/// A map's water: coverage and distance to shore, and where a sandstorm carries sand over it.
pub struct Water {
    rgba: Vec<u8>,
    wet: WetBlocks,
    carried: (Vec<u8>, (u32, u32)),
}

impl Water {
    /// From `World::water_mask`.
    pub fn new(size: (u32, u32), mask: &[u8], sandstorm: bool) -> Self {
        let (rgba, wet) = enrich_water_mask(size, mask);
        let carried = if sandstorm {
            build_carried_map(size, &rgba, &wet)
        } else {
            (vec![255], (1, 1))
        };
        Self { rgba, wet, carried }
    }
}

/// Which blocks of a map's cells hold water, to skip dry screen regions in water passes.
struct WetBlocks {
    /// The map's, in cells.
    size: (u32, u32),
    across: u32,
    down: u32,
    wet: Vec<bool>,
}

static NEXT_GLYPH_ATLAS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

fn next_glyph_atlas() -> u32 {
    NEXT_GLYPH_ATLAS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

struct GlyphAtlas {
    /// Counts the times it filled up and was begun anew.
    age: u32,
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
    /// Its tiles, each with the number of its texture.
    tiles: Vec<(u32, [Vertex; 4])>,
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
            let Some(Slot::Ready { id, .. }) = textures.get(frame.texture(d)) else {
                continue;
            };
            if d.kind != Kind::Sprite || !d.clamp_uv {
                alive = true;
                continue;
            }
            tiles.extend(frame.quads(d).as_chunks().0.iter().map(|&quad| (*id, quad)));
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
            if !alive {
                ground.push(r);
            }
            if classify && clip(r, size).is_some() {
                let [x0, y0, x1, y1] = r;
                water.push([x0 - reach.x, y0 - reach.y, x1 + reach.x, y1 + reach.y]);
            }
        };
        let mut by_id: Option<HashMap<u32, Vec<usize>>> = None;
        for tile in &self.tiles {
            let (group, quad) = tile;
            if let Some(old) = old_tiles.get(next)
                && old == tile
            {
                used[next] = true;
                next += 1;
                continue;
            }
            let index = by_id.get_or_insert_with(|| {
                let mut map: HashMap<u32, Vec<usize>> = HashMap::with_capacity(old_tiles.len());
                for (i, (g, _)) in old_tiles.iter().enumerate() {
                    if !used[i] {
                        map.entry(*g).or_default().push(i);
                    }
                }
                map
            });
            let mut exact = None;
            let mut near_hit = None;
            if let Some(candidates) = index.get(group) {
                for &i in candidates {
                    if used[i] {
                        continue;
                    }
                    let old = &old_tiles[i].1;
                    // One before the last found has changed places with it.
                    if i >= next && old == quad {
                        exact = Some(i);
                        break;
                    }
                    if near_hit.is_none() {
                        let by = Vec2::from_slice(&old[0].pos) - Vec2::from_slice(&quad[0].pos);
                        if by.abs().max_element() < 32.0 {
                            near_hit = Some(i);
                        }
                    }
                }
            }
            if let Some(i) = exact {
                used[i] = true;
                next = i + 1;
                continue;
            }
            if let Some(i) = near_hit {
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
        let merge = |mut rects: Vec<Rect>| {
            loop {
                let mut changed = false;
                let mut i = 0;
                while i < rects.len() {
                    let mut j = i + 1;
                    while j < rects.len() {
                        let (a, b) = (rects[i], rects[j]);
                        let combined =
                            if a[0] <= b[0] && a[1] <= b[1] && a[2] >= b[2] && a[3] >= b[3] {
                                Some(a)
                            } else if b[0] <= a[0] && b[1] <= a[1] && b[2] >= a[2] && b[3] >= a[3] {
                                Some(b)
                            } else if a[1] == b[1] && a[3] == b[3] && a[0] <= b[2] && b[0] <= a[2] {
                                Some([a[0].min(b[0]), a[1], a[2].max(b[2]), a[3]])
                            } else if a[0] == b[0] && a[2] == b[2] && a[1] <= b[3] && b[1] <= a[3] {
                                Some([a[0], a[1].min(b[1]), a[2], a[3].max(b[3])])
                            } else {
                                None
                            };
                        if let Some(m) = combined {
                            rects[i] = m;
                            rects.swap_remove(j);
                            changed = true;
                        } else {
                            j += 1;
                        }
                    }
                    i += 1;
                }
                if !changed {
                    break;
                }
            }
            rects
        };
        let settle = |rects: Vec<Rect>, zero: &mut IVec2| {
            let rects = merge(rects.into_iter().filter_map(|r| clip(r, size)).collect());
            let area = |r: &Rect| i64::from(r[2] - r[0]) * i64::from(r[3] - r[1]);
            if rects.iter().map(area).sum::<i64>() * 4 < area(&all) * 3 {
                return rects;
            }
            *zero = view.at;
            vec![all]
        };
        if alive {
            ground.clear();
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
    classes: wgpu::TextureView,
    waves: [wgpu::TextureView; 3],
    /// Screen pixels a texel of the waves is wide.
    step: u32,
    inputs: wgpu::BindGroup,
}

/// The daylight's textures: the back layers where nothing stands before them (alpha), their
/// bright parts smeared a little and then far away from the sun (with wide spill in alpha),
/// and blurred nearby (with its luminance in alpha).
const OPEN: usize = 0;
const STREAKS: usize = 1;
const BEAMS: usize = 2;
const RIM: usize = 3;
/// What a wood's arrival does to the view, at half its size: what the world is multiplied by
/// (and how bright the shafts are), and the foliage put over it.
const VEIL: usize = 4;
const VEIL_WOOD: usize = 5;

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
    shadows: Option<Shadows>,
    cache: GroundCache,
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// The world resolved, to sharpen into `color`.
    world: wgpu::TextureView,
    world_group: wgpu::BindGroup,
    /// The daylight's textures, by [`OPEN`] to [`VEIL_WOOD`], each with a group to read it.
    light: [(wgpu::TextureView, wgpu::BindGroup); 6],
    /// `STREAKS` and `RIM` bound together for the `beams_spill` pass.
    daylight_pair: wgpu::BindGroup,
    /// The world as it last was on the map left behind.
    left: Option<wgpu::BindGroup>,
    ground: wgpu::TextureView,
    reflection: wgpu::TextureView,
    prepared: Option<Prepared>,
    ground_group: wgpu::BindGroup,
    /// The view's camera for each part of the ground's wrapped picture.
    turns: [Eye; 4],
}

struct Shadows {
    size: (u32, u32),
    samples: wgpu::TextureView,
    mask: (wgpu::TextureView, wgpu::BindGroup),
    across: (wgpu::TextureView, wgpu::BindGroup),
}

impl Shadows {
    fn new(gfx: &Gfx, size: (u32, u32)) -> Self {
        let device = &gfx.device;
        let layer = || {
            let view = target(device, size, SHADOW_MASK);
            let group = reads(device, &gfx.layouts.texture, &[&view]);
            (view, group)
        };
        Self {
            size,
            samples: sampled_target(device, size, SHADOW_MASK, wgpu::TextureUsages::TRANSIENT),
            mask: layer(),
            across: layer(),
        }
    }
}

/// Where an arrival over a chasm is drawn, before its light is put on it.
struct Stage {
    size: (u32, u32),
    scene: wgpu::TextureView,
    /// The void, a quarter as large: its cliffs cost the most and are soft.
    void: wgpu::TextureView,
    void_group: wgpu::BindGroup,
    /// The views left and reached, finished once, as slabs overlap.
    shown: [(wgpu::TextureView, wgpu::BindGroup); 2],
    /// Whether `shown[0]` already holds the baked view left behind.
    left_baked: bool,
    /// Bright pass at quarter-size, rays and glow at eighth-size.
    light: [wgpu::TextureView; 3],
    /// What each of `Pipelines::light` reads, then the finish.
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

    fn picture(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
        let size = (self.width, self.height);
        picture(device, queue, size, (self.format, self.count), &self.data)
    }

    /// The texture, and what fills it: `Queue::write_texture` would keep a frame being drawn
    /// waiting while it copies.
    fn staged(&self, device: &wgpu::Device) -> (wgpu::TextureView, Fill) {
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let to = device.create_texture(&wgpu::TextureDescriptor {
            mip_level_count: self.count,
            ..texture_of((self.width, self.height), self.format, usage)
        });
        let sizes = staged_levels(&to).map(|l| u64::from(l.rows * l.wide));
        let from = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: sizes.sum(),
            usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        let mut mapped = from.slice(..).get_mapped_range_mut();
        let (mut data, mut at) = (&self.data[..], 0);
        for level in staged_levels(&to) {
            for _ in 0..level.rows {
                let line;
                (line, data) = data.split_at(level.row as usize);
                mapped.slice(at..at + line.len()).copy_from_slice(line);
                at += level.wide as usize;
            }
        }
        drop(mapped);
        from.unmap();
        (to.create_view(&Default::default()), Fill { from, to })
    }
}

/// A new texture and the buffer with its levels.
struct Fill {
    from: wgpu::Buffer,
    to: wgpu::Texture,
}

impl Fill {
    fn copy(&self, commands: &mut wgpu::CommandEncoder) {
        let mut offset = 0;
        for (mip_level, level) in (0..).zip(staged_levels(&self.to)) {
            commands.copy_buffer_to_texture(
                wgpu::TexelCopyBufferInfo {
                    buffer: &self.from,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset,
                        bytes_per_row: Some(level.wide),
                        rows_per_image: None,
                    },
                },
                wgpu::TexelCopyTextureInfo {
                    mip_level,
                    ..self.to.as_image_copy()
                },
                level.size,
            );
            offset += u64::from(level.rows * level.wide);
        }
    }
}

/// How a texture's level lies in a buffer.
struct Staged {
    /// In whole blocks.
    size: wgpu::Extent3d,
    rows: u32,
    /// A row's bytes, and with what pads it.
    row: u32,
    wide: u32,
}

fn staged_levels(texture: &wgpu::Texture) -> impl Iterator<Item = Staged> {
    let format = texture.format();
    let (block, _) = format.block_dimensions();
    let block_bytes = format.block_copy_size(None).unwrap();
    (0..texture.mip_level_count()).map(move |level| {
        let blocks = |n: u32| (n >> level).max(1).div_ceil(block);
        let (across, rows) = (blocks(texture.width()), blocks(texture.height()));
        let row = across * block_bytes;
        Staged {
            size: wgpu::Extent3d {
                width: across * block,
                height: rows * block,
                depth_or_array_layers: 1,
            },
            rows,
            row,
            wide: row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
        }
    })
}

/// A texture's levels, the size it's drawn at, which an upscaled copy keeps, and where the
/// picture is in it.
type Loaded = (Levels, Vec2, [f32; 4]);

/// A loaded texture, and what is to fill it before it is drawn.
struct Made {
    group: wgpu::BindGroup,
    fill: Option<Fill>,
    size: Vec2,
    uv: [f32; 4],
}

impl Made {
    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        (levels, size, uv): Loaded,
    ) -> Self {
        let (view, fill) = if ALONE {
            (levels.picture(device, queue), None)
        } else {
            let (view, fill) = levels.staged(device);
            (view, Some(fill))
        };
        Self {
            group: reads(device, layout, &[&view]),
            fill,
            size,
            uv,
        }
    }
}

/// How a device takes the pack's upscaled copies.
#[derive(Clone, Copy, PartialEq)]
enum Copies {
    Packed,
    /// For a processor that draws.
    Unpacked,
    /// It has no BC7: the pictures' original size, which takes less memory than unpacked ones.
    Shrunk,
}

fn load(vfs: &Vfs, path: &str, copies: Copies) -> Option<Loaded> {
    if copies != Copies::Shrunk
        && let Some(copy) = vfs.hd(path)
    {
        let (w, h) = copy.original;
        let (u, v) = (
            copy.border as f32 / copy.width as f32,
            copy.border as f32 / copy.height as f32,
        );
        let count = copy.width.max(copy.height).ilog2() + 1;
        // A browser takes only whole blocks.
        let whole = !ALONE || copy.width % 4 == 0 && copy.height % 4 == 0;
        let (format, data) = if copies == Copies::Packed && whole {
            (wgpu::TextureFormat::Bc7RgbaUnormSrgb, copy.data)
        } else {
            let levels = (0..count).map(|l| Some(copy.unpacked(l)?.2));
            let data = levels.collect::<Option<Vec<_>>>()?.concat();
            (wgpu::TextureFormat::Rgba8UnormSrgb, data)
        };
        let levels = Levels {
            format,
            width: copy.width,
            height: copy.height,
            count,
            data,
        };
        return Some((
            levels,
            Vec2::new(w as f32, h as f32),
            [u, v, 1.0 - u, 1.0 - v],
        ));
    }
    let img = vfs.picture(path)?;
    let size = Vec2::new(img.width as f32, img.height as f32);
    (img.width > 0 && img.height > 0).then(|| (Levels::rgba(&img), size, WHOLE))
}

/// A camera and the places of the frame seen through it.
struct Eye {
    camera: wgpu::Buffer,
    places: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl Eye {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, places: wgpu::Buffer) -> Self {
        let camera = buffer(device, wgpu::BufferUsages::UNIFORM, 32);
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: places.as_entire_binding(),
                },
            ],
        });
        Self {
            camera,
            places,
            group,
        }
    }
}

/// A camera and buffers for one frame drawn on top of the last.
struct Layer {
    eye: Eye,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

fn buffer(device: &wgpu::Device, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: usage | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Makes `to` a larger buffer if it has no room for `size` bytes.
fn room(device: &wgpu::Device, to: &mut wgpu::Buffer, size: usize) {
    if size as u64 > to.size() {
        *to = buffer(device, to.usage(), size.next_power_of_two() as u64);
    }
}

/// Buffers that the frames' geometry goes through, written by the CPU and read by the GPU in turn.
#[derive(Clone, Default)]
struct Belt(Arc<Mutex<Vec<wgpu::Buffer>>>);

impl Belt {
    /// A buffer of at least `size` bytes to write into. Small ones, as a new one costs as much
    /// time as it is large.
    fn take(&self, device: &wgpu::Device, size: u64) -> wgpu::Buffer {
        let mut free = self.0.lock().unwrap();
        let fits = free.iter().position(|b| b.size() >= size);
        fits.map(|i| free.swap_remove(i)).unwrap_or_else(|| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: size.max(2 << 20),
                usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: true,
            })
        })
    }

    /// Takes a frame's buffers back once the GPU has read them, and lets one go if another frame
    /// like it would leave some over.
    fn give(&self, lent: Vec<wgpu::Buffer>) {
        let mut free = self.0.lock().unwrap();
        if free.len() > lent.len() {
            free.pop();
        }
        drop(free);
        for buffer in lent {
            let (free, back) = (Arc::clone(&self.0), buffer.clone());
            buffer.map_async(wgpu::MapMode::Write, .., move |mapped| {
                if mapped.is_ok() {
                    free.lock().unwrap().push(back);
                }
            });
        }
    }
}

/// Writes pieces one after the other into a buffer, through those of a [`Belt`].
struct Writer<'a> {
    belt: &'a Belt,
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    commands: &'a mut wgpu::CommandEncoder,
    lent: Vec<wgpu::Buffer>,
    /// What is written into now, and how much of it is, and is on its way.
    now: Option<(wgpu::Buffer, wgpu::BufferViewMut, usize, usize)>,
}

impl Writer<'_> {
    /// Writes `piece` for `to` from its byte `at` on.
    fn piece(&mut self, to: &wgpu::Buffer, at: &mut usize, piece: &[u8]) {
        let size = piece.len();
        if size == 0 {
            return;
        }
        if cfg!(target_arch = "wasm32") {
            // A browser's mapped buffer is copied whole, there and back.
            self.queue.write_buffer(to, *at as u64, piece);
            *at += size;
            return;
        }
        if (self.now.as_ref())
            .is_none_or(|(buffer, _, used, _)| used + size > buffer.size() as usize)
        {
            self.send(to, *at);
            self.end();
            let buffer = self.belt.take(self.device, size as u64);
            let view = buffer.get_mapped_range_mut(..);
            self.now = Some((buffer, view, 0, 0));
        }
        let (_, view, used, _) = self.now.as_mut().unwrap();
        view.slice(*used..*used + size).copy_from_slice(piece);
        *used += size;
        *at += size;
    }

    /// Sends off what was written since, which ends at byte `at` of `to`.
    fn send(&mut self, to: &wgpu::Buffer, at: usize) {
        if let Some((buffer, _, used, sent)) = &mut self.now
            && used > sent
        {
            let size = (*used - *sent) as u64;
            self.commands
                .copy_buffer_to_buffer(buffer, *sent as u64, to, at as u64 - size, size);
            *sent = *used;
        }
    }

    fn end(&mut self) {
        if let Some((buffer, view, ..)) = self.now.take() {
            drop(view);
            buffer.unmap();
            self.lent.push(buffer);
        }
    }
}

/// Writes `data` at the start of `to`, or of a larger buffer in its place.
fn fill(device: &wgpu::Device, queue: &wgpu::Queue, to: &mut wgpu::Buffer, data: &[u8]) {
    if data.is_empty() {
        return;
    }
    room(device, to, data.len());
    queue.write_buffer(to, 0, data);
}

fn texture_of(
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    }
}

/// A texture to draw on and then read.
fn target(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
    let texture = device.create_texture(&texture_of(size, format, usage));
    texture.create_view(&Default::default())
}

/// A texture of many samples a pixel, to draw on.
fn sampled_target(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        sample_count: SAMPLES,
        ..texture_of(size, format, usage | wgpu::TextureUsages::RENDER_ATTACHMENT)
    });
    texture.create_view(&Default::default())
}

/// A texture of `data`, which never changes.
fn picture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: (u32, u32),
    (format, levels): (wgpu::TextureFormat, u32),
    data: &[u8],
) -> wgpu::TextureView {
    let what = wgpu::TextureDescriptor {
        mip_level_count: levels,
        ..texture_of(size, format, wgpu::TextureUsages::TEXTURE_BINDING)
    };
    let order = wgpu::util::TextureDataOrder::LayerMajor;
    let texture = device.create_texture_with_data(queue, &what, order, data);
    texture.create_view(&Default::default())
}

/// A group to read `views` with, at the bindings from 0 on.
fn reads(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    views: &[&wgpu::TextureView],
) -> wgpu::BindGroup {
    let entries: Vec<_> = (0..)
        .zip(views)
        .map(|(binding, view)| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        })
        .collect();
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    })
}

/// Starts a pass onto `views`, cleared first or as they are. What's resolved isn't kept.
fn begin(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    views: &[&wgpu::TextureView],
    clear: Option<wgpu::Color>,
    resolve_target: Option<&wgpu::TextureView>,
    depth: Option<&wgpu::TextureView>,
) -> wgpu::RenderPass<'static> {
    let store = match resolve_target {
        Some(_) => wgpu::StoreOp::Discard,
        None => wgpu::StoreOp::Store,
    };
    let mut attachments = [const { None }; 3];
    debug_assert!(views.len() <= attachments.len());
    for (slot, &view) in attachments.iter_mut().zip(views) {
        *slot = Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target,
            ops: wgpu::Operations {
                load: clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear),
                store,
            },
        });
    }
    encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &attachments[..views.len()],
            depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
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
        })
        .forget_lifetime()
}

const BLACK: Option<wgpu::Color> = Some(wgpu::Color::BLACK);
const NOTHING: Option<wgpu::Color> = Some(wgpu::Color::TRANSPARENT);

/// A frame to draw: its layer's number and, for each of its draws, its texture once that's here.
struct Shown<'a> {
    n: usize,
    frame: &'a Frame,
    shadows: Option<&'a Shadows>,
    textures: Vec<Option<&'a wgpu::BindGroup>>,
}

impl Gfx {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, vfs: Arc<Vfs>) -> Self {
        let layouts = Layouts::new(&device);
        let pipelines = Pipelines::new(&device, &layouts);
        let (requests, jobs) = channel::<String>();
        let (done, loaded) = channel();
        let (wait, ahead) = sync_channel(WAITING);
        let jobs = Arc::new(Mutex::new(jobs));
        let bc = wgpu::Features::TEXTURE_COMPRESSION_BC;
        let copies = if WEB || device.adapter_info().device_type == wgpu::DeviceType::Cpu {
            Copies::Unpacked
        } else if device.features().contains(bc) {
            Copies::Packed
        } else {
            Copies::Shrunk
        };
        for () in std::iter::repeat_n((), LOADERS) {
            let (jobs, done, vfs) = (jobs.clone(), done.clone(), vfs.clone());
            let (device, queue, wait) = (device.clone(), queue.clone(), wait.clone());
            let layout = layouts.texture.clone();
            let next = move || jobs.lock().unwrap().recv();
            std::thread::spawn(move || {
                while let Ok(path) = next() {
                    let loaded = load(&vfs, &path, copies);
                    if wait.send(()).is_err() {
                        break;
                    }
                    let made = loaded.map(|l| Made::new(&device, &queue, &layout, l));
                    if done.send((path, made)).is_err() {
                        break;
                    }
                }
            });
        }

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
                layout: &layouts.sampler,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                }],
            })
        };
        let r8 = (wgpu::TextureFormat::R8Unorm, 1);
        let texels = noise_texture();
        let size = (NOISE_SIZE, NOISE_SIZE);
        let noise = picture(
            &device,
            &queue,
            size,
            (wgpu::TextureFormat::Rgba8Unorm, 1),
            &texels,
        );
        let size = (HEIGHTS_SIZE, HEIGHTS_SIZE);
        let heights = picture(&device, &queue, size, r8, &small_heights(&texels));
        let carried = picture(&device, &queue, (1, 1), r8, &[255]);
        let clouds = |size, format| Clouds {
            picture: target(&device, (size, size), format),
            view: CloudView::default(),
        };
        let cloud_shade = clouds(CLOUD_SHADE_SIZE, CLOUD_SHADE);
        let scene = buffer(
            &device,
            wgpu::BufferUsages::UNIFORM,
            SCENE_FLOATS as u64 * 4,
        );
        let atlas = device.create_texture(&texture_of(
            (ATLAS_SIZE, ATLAS_SIZE),
            wgpu::TextureFormat::Rgba8UnormSrgb,
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        ));
        let atlas_slot = Slot::Ready {
            group: reads(
                &device,
                &layouts.texture,
                &[&atlas.create_view(&Default::default())],
            ),
            id: 0,
            size: Vec2::splat(ATLAS_SIZE as f32),
            uv: WHOLE,
            file: false,
            used: 0,
        };
        let mut gfx = Self {
            clamp: sampler_group(wgpu::AddressMode::ClampToEdge),
            repeat: sampler_group(wgpu::AddressMode::Repeat),
            layers: Vec::new(),
            belt: Belt::default(),
            textures: HashMap::from([(GLYPH_ATLAS.to_string(), atlas_slot)]),
            loading_count: 0,
            made: 0,
            requests,
            jobs,
            done,
            copies,
            loaded,
            ahead,
            fills: Vec::new(),
            targets: None,
            stage: None,
            slab_corners: buffer(&device, wgpu::BufferUsages::VERTEX, 16),
            veil_inputs: reads(&device, &layouts.finish, &[&cloud_shade.picture; 7]),
            cloud_shade,
            water_sky: clouds(WATER_SKY_SIZE, WATER_SKY),
            water_quads: Vec::new(),
            water_quads_buf: buffer(&device, wgpu::BufferUsages::VERTEX, 4096),
            water_quads_key: None,
            places_scratch: Vec::new(),
            water_in_view: true,
            water_mask: None,
            noise_group: reads(&device, &layouts.texture, &[&noise]),
            mask_fallback: reads(
                &device,
                &layouts.mask,
                &[&noise, &noise, &carried, &heights],
            ),
            noise,
            heights,
            scene_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &layouts.scene,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene.as_entire_binding(),
                }],
            }),
            scene,
            now: 0.0,
            blur: 0.0,
            pale: 0.0,
            front: None,
            daylight: None,
            slabs: None,
            finished: false,
            look: Graphics::default(),
            glyphs: GlyphAtlas {
                age: next_glyph_atlas(),
                tex: atlas,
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
            device,
            queue,
            layouts,
            pipelines,
        };
        let white = tq::tex::Rgba {
            width: 1,
            height: 1,
            pixels: vec![255; 4],
        };
        gfx.upload("white", &white);
        gfx
    }

    /// The textures asked for since the last call, for [`Gfx::load`].
    pub fn asked(&self) -> Vec<String> {
        self.jobs.lock().unwrap().try_iter().collect()
    }

    /// Loads a texture here, where no thread does.
    pub fn load(&self, vfs: &Vfs, path: String) {
        let loaded = load(vfs, &path, self.copies);
        let made = loaded.map(|l| Made::new(&self.device, &self.queue, &self.layouts.texture, l));
        let _ = self.done.send((path, made));
    }

    /// The textures read from the client's files, by path.
    pub fn loaded(&self) -> impl Iterator<Item = &String> {
        self.textures
            .iter()
            .filter(|(path, slot)| path.contains('/') && matches!(slot, Slot::Ready { .. }))
            .map(|(path, _)| path)
    }

    /// The texture's size once loaded; asks for it otherwise.
    pub fn texture_size(&mut self, path: &str) -> Option<Vec2> {
        self.ground_tile(path).map(|(size, _)| size)
    }

    /// Makes a texture from pixels made here.
    pub fn upload(&mut self, key: &str, img: &tq::tex::Rgba) {
        self.upload_levels(key, &Levels::rgba(img));
    }

    fn insert_slot(&mut self, key: String, slot: Slot) {
        let now_loading = matches!(slot, Slot::Loading);
        let was_loading = matches!(self.textures.insert(key, slot), Some(Slot::Loading));
        match (was_loading, now_loading) {
            (false, true) => self.loading_count += 1,
            (true, false) => self.loading_count -= 1,
            _ => {}
        }
    }

    pub fn upload_levels(&mut self, key: &str, levels: &Levels) {
        let size = Vec2::new(levels.width as f32, levels.height as f32);
        let view = levels.picture(&self.device, &self.queue);
        let group = reads(&self.device, &self.layouts.texture, &[&view]);
        let slot = self.slot(group, size, WHOLE, false);
        self.insert_slot(key.to_string(), slot);
    }

    /// Which glyph atlas this is: a glyph's place holds until it changes.
    pub fn glyph_atlas(&self) -> u32 {
        self.glyphs.age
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
        let (width, height, rgba) = rasterize();
        let a = &mut self.glyphs;
        if a.x + width + 1 > ATLAS_SIZE {
            a.x = 1;
            a.y += a.row_h + 1;
            a.row_h = 0;
        }
        if a.y + height + 1 > ATLAS_SIZE {
            a.rects.clear();
            a.age = next_glyph_atlas();
            (a.x, a.y, a.row_h) = (1, 1, 0);
        }
        let (x, y) = (a.x, a.y);
        a.x += width + 1;
        a.row_h = a.row_h.max(height);
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                origin: wgpu::Origin3d { x, y, z: 0 },
                ..a.tex.as_image_copy()
            },
            &rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let uv = [x, y, x + width, y + height].map(|v| v as f32 / ATLAS_SIZE as f32);
        a.rects.insert(key, uv);
        uv
    }

    pub fn has(&self, key: &str) -> bool {
        matches!(self.textures.get(key), Some(Slot::Ready { .. }))
    }

    pub fn remove(&mut self, key: &str) {
        if matches!(self.textures.remove(key), Some(Slot::Loading)) {
            self.loading_count -= 1;
        }
    }

    pub fn textures(&self) -> usize {
        self.textures
            .values()
            .filter(|s| matches!(s, Slot::Ready { .. }))
            .count()
    }

    pub fn loading(&self) -> usize {
        self.loading_count
    }

    pub fn receive(&mut self) {
        // The graphics card copies them in the frame that they come in.
        const FRAME_BYTES: u64 = 16 << 20;
        let mut bytes = 0;
        while bytes < FRAME_BYTES
            && let Ok((path, made)) = self.loaded.try_recv()
        {
            let _ = self.ahead.try_recv();
            let slot = match made {
                Some(made) => {
                    if self.tick > 0
                        && let Some(fill) = &made.fill
                    {
                        bytes += fill.from.size();
                    }
                    self.fills.extend(made.fill);
                    self.slot(made.group, made.size, made.uv, true)
                }
                None => Slot::Missing,
            };
            self.insert_slot(path, slot);
        }
        const EVICT_TICKS: u64 = 3600;
        if self.tick > EVICT_TICKS && self.tick.is_multiple_of(120) {
            let tick = self.tick;
            self.textures.retain(
                |_, s| !matches!(s, Slot::Ready { used, file: true, .. } if tick - *used > EVICT_TICKS),
            );
            self.windows.retain(|_, (shown, _)| tick - *shown <= 1);
        }
    }

    /// A ground tile's size and where its picture is in its texture.
    pub fn ground_tile(&mut self, path: &str) -> Option<(Vec2, [f32; 4])> {
        match self.textures.get_mut(path) {
            Some(Slot::Ready { size, uv, used, .. }) => {
                *used = self.tick;
                return Some((*size, *uv));
            }
            Some(Slot::Missing) => return None,
            Some(Slot::Loading) => {}
            None => {
                self.insert_slot(path.to_string(), Slot::Loading);
                let _ = self.requests.send(path.to_string());
            }
        }
        self.waiting += 1;
        None
    }

    /// Tells the windows the time, each frame before the first.
    pub fn set_clock(&mut self, now: f64) {
        if now != self.clock {
            self.flowing = (0.0..100.0).contains(&(now - self.clock));
            self.clock = now;
        }
    }

    /// Starts window `name` in `f`, a frame of quads over the world: see [`Gfx::end_window`].
    pub fn begin_window(&self, f: &Frame, name: &'static str) -> Window {
        Window {
            name,
            waiting: self.waiting,
            draws: f.draws.len(),
            vertices: f.vertices.len(),
            indices: f.indices.len(),
            names: f.names.len(),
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
                    let solid = [
                        Kind::Penumbra,
                        Kind::Shadow,
                        Kind::Opaque,
                        Kind::Water,
                        Kind::AlphaDepth,
                        Kind::Alpha,
                    ];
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
        f.names.truncate(w.names);
        f.has_3d = w.has_3d;
    }

    pub fn look(&self) -> &Graphics {
        &self.look
    }

    /// Takes the panel's settings.
    pub fn set_look(&mut self, look: Graphics) {
        self.look = look;
    }

    /// Puts up the map's water. `water` is only called for a map not already up.
    pub fn set_water(&mut self, map: net::MapId, water: impl FnOnce() -> Water) {
        if self.water_mask.as_ref().is_some_and(|w| w.map == map) {
            return;
        }
        let Water { rgba, wet, carried } = water();
        let (carried, carried_size) = carried;
        let size = wet.size;
        let picture =
            |size, format, data: &[u8]| picture(&self.device, &self.queue, size, (format, 1), data);
        let mask = picture(size, wgpu::TextureFormat::Rgba8Unorm, &rgba);
        let carried = picture(carried_size, wgpu::TextureFormat::R8Unorm, &carried);
        let views = [&mask, &self.noise, &carried, &self.heights];
        let group = reads(&self.device, &self.layouts.mask, &views);
        self.water_mask = Some(WaterMask { map, group, wet });
        self.water_quads_key = None;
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

    fn slot(&mut self, group: wgpu::BindGroup, size: Vec2, uv: [f32; 4], file: bool) -> Slot {
        self.made += 1;
        Slot::Ready {
            group,
            id: self.made,
            size,
            uv,
            file,
            used: self.tick,
        }
    }

    fn world_target(
        &self,
        size: (u32, u32),
        light: &[(wgpu::TextureView, wgpu::BindGroup); 6],
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        let view = target(&self.device, size, COLOR);
        let [open, _, beams, rim, veil, wood] = light.each_ref().map(|(view, _)| view);
        let views = [
            &view,
            &self.cloud_shade.picture,
            open,
            beams,
            rim,
            veil,
            wood,
        ];
        let group = reads(&self.device, &self.layouts.finish, &views);
        (view, group)
    }

    fn new_targets(&self, size: (u32, u32)) -> Targets {
        let part = |n| (size.0.div_ceil(n), size.1.div_ceil(n));
        let device = &self.device;
        // Quarter-size for `OPEN` and the arrival veil, eighth-size for `STREAKS`/`RIM`, sixteenth-size for `BEAMS`/`SPILL`.
        let light = [OPEN, STREAKS, BEAMS, RIM, VEIL, VEIL_WOOD].map(|i| {
            let (scale, format) = match i {
                OPEN => (4, COLOR),
                STREAKS | RIM => (8, COLOR),
                BEAMS => (16, COLOR),
                _ => (4, LIGHT),
            };
            let view = target(device, part(scale), format);
            let group = reads(device, &self.layouts.texture, &[&view]);
            (view, group)
        });
        let daylight_pair = reads(
            device,
            &self.layouts.pair,
            &[&light[STREAKS].0, &light[RIM].0],
        );
        let (world, world_group) = self.world_target(size, &light);
        let ground = target(device, size, COLOR);
        let still = buffer(device, PLACES_USAGE, PLACES_LEAST);
        self.queue
            .write_buffer(&still, 0, bytemuck::bytes_of(&Place::STILL));
        Targets {
            shadows: None,
            cache: GroundCache::default(),
            ground_group: reads(device, &self.layouts.texture, &[&ground]),
            ground,
            // Half-resolution reflections: wave distortion hides 2x upsampling and cuts fillrate 4x.
            reflection: target(device, part(2), COLOR),
            prepared: None,
            size,
            color: sampled_target(device, size, COLOR, wgpu::TextureUsages::empty()),
            depth: sampled_target(device, size, DEPTH, wgpu::TextureUsages::TRANSIENT),
            world,
            world_group,
            light,
            daylight_pair,
            left: None,
            turns: [(); 4].map(|()| Eye::new(device, &self.layouts.camera, still.clone())),
        }
    }

    /// Keeps the last frame's world for the gust in `front` to sweep over.
    pub fn keep_view(&mut self) {
        if let Some(s) = &mut self.stage {
            s.left_baked = false;
        }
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

    /// Binds the scene, the map's water and what `input` holds.
    fn bind_scene(&self, pass: &mut wgpu::RenderPass, input: &wgpu::BindGroup) {
        let mask = self.water_mask.as_ref();
        pass.set_bind_group(0, input, &[]);
        pass.set_bind_group(1, &self.scene_group, &[]);
        pass.set_bind_group(2, mask.map_or(&self.mask_fallback, |w| &w.group), &[]);
        pass.set_bind_group(3, &self.repeat, &[]);
    }

    /// Fills `pass` with what `pipeline` makes of the scene and `input`.
    fn cover(&self, pass: &mut wgpu::RenderPass, pipeline: &Pipeline, input: &wgpu::BindGroup) {
        pass.set_pipeline(pipeline);
        self.bind_scene(pass, input);
        pass.draw(0..3, 0..1);
    }

    /// The world's last touch, over the whole of `pass`.
    fn draw_finish(&self, pass: &mut wgpu::RenderPass, targets: &Targets, pipeline: &Pipeline) {
        let world = targets.left.as_ref().unwrap_or(&targets.world_group);
        let stage = self.stage.as_ref().filter(|_| self.slabs.is_some());
        self.cover(pass, pipeline, stage.map_or(world, |s| &s.groups[3]));
    }

    fn new_stage(&self, size: (u32, u32)) -> Stage {
        let fmt = stage_format(&self.device);
        let part = |n, format| {
            target(
                &self.device,
                (size.0.div_ceil(n), size.1.div_ceil(n)),
                format,
            )
        };
        let scene = part(1, fmt);
        let light = [part(4, fmt), part(8, fmt), part(8, fmt)];
        let void = part(4, fmt);
        let [left, reached] = [(); 2].map(|()| part(1, COLOR));
        // No daylight is read on the stage.
        let group = |first, second| {
            let mut views = [&self.cloud_shade.picture; 7];
            views[..2].copy_from_slice(&[first, second]);
            reads(&self.device, &self.layouts.finish, &views)
        };
        let groups = [
            group(&scene, &scene),
            group(&light[0], &light[0]),
            group(&light[1], &light[0]),
            group(&scene, &light[2]),
        ];
        let [left_group, reached_group, void_group] = [&left, &reached, &void].map(|v| group(v, v));
        Stage {
            size,
            scene,
            void,
            void_group,
            shown: [(left, left_group), (reached, reached_group)],
            left_baked: false,
            light,
            groups,
        }
    }

    /// The slabs over the void, and the light that comes up between them.
    fn draw_stage(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        bake_left: bool,
        gathered: f32,
        passed: f32,
    ) {
        let (Some(slabs), Some(stage)) = (&self.slabs, &self.stage) else {
            return;
        };
        let [old, new, near] = slabs.starts;
        let has_new = new < near;
        let show_void = !(targets.left.is_some() && gathered < 0.27);
        let pipelines = &self.pipelines;
        let mut begin = |view, resolve| begin(encoder, "Stage", &[view], BLACK, resolve, None);
        let [(left_view, left), (reached_view, reached)] = &stage.shown;
        if bake_left && let Some(world) = &targets.left {
            self.cover(&mut begin(left_view, None), &pipelines.show, world);
        }
        let world = &targets.world_group;
        if has_new {
            self.cover(&mut begin(reached_view, None), &pipelines.show, world);
        }
        if show_void {
            self.cover(&mut begin(&stage.void, None), &pipelines.void, world);
        }
        let mut pass = begin(&stage.scene, None);
        if show_void {
            self.cover(&mut pass, &pipelines.fill, &stage.void_group);
        }
        self.bind_scene(&mut pass, reached);
        pass.set_pipeline(&pipelines.slab);
        pass.set_vertex_buffer(0, self.slab_corners.slice(..));
        if show_void {
            pass.draw(0..old, 0..1);
        }
        if targets.left.is_some() {
            pass.set_bind_group(0, left, &[]);
            pass.draw(old..new, 0..1);
            pass.set_bind_group(0, reached, &[]);
        }
        if has_new {
            pass.draw(new..near, 0..1);
        }
        pass.draw(near..slabs.corners.len() as u32, 0..1);
        drop(pass);
        if gathered > 0.03 && passed < 0.93 {
            for ((view, pipeline), input) in
                stage.light.iter().zip(&pipelines.light).zip(&stage.groups)
            {
                self.cover(&mut begin(view, None), pipeline, input);
            }
        }
    }

    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        size: (u32, u32),
        layers: &[(&Camera, &Frame)],
    ) {
        self.tick += 1;
        let mut targets = match self.targets.take() {
            Some(targets) if targets.size == size => targets,
            _ => self.new_targets(size),
        };
        let view = IVec2::new(size.0 as i32, size.1 as i32);
        let filter = if self.look.filter { 1.0 } else { 0.0 };
        let (camera, frame) = layers[0];
        let radius = self.look.soft_shadows * SHADOW_RADIUS;
        let bounds = frame.shadows.filter(|_| radius > 0.);
        let mask_scale = if let Some((lo, hi)) = bounds {
            // Centre the mask on the view and keep only as much as the casters cover.
            // Up to eight texels of blur on each side, including just outside the view.
            let centre = camera.origin + view.as_vec2() * (0.5 / camera.scale);
            let reach = Vec2::new(1.0, 0.5) * radius * camera.scale;
            let scale = (Vec2::splat(8.) / reach).min(Vec2::ONE);
            let half = (centre - lo).max(hi - centre) * camera.scale;
            let span = (2.0 * half).min(view.as_vec2()) * scale;
            let limit = self.device.limits().max_texture_dimension_2d;
            let (w, h) = targets.shadows.as_ref().map_or((0, 0), |s| s.size);
            let extent = |v: f32, previous: u32| {
                let need = (v.ceil() as u32 + 20).next_multiple_of(256).min(limit);
                if (need..=need + 256).contains(&previous) {
                    previous
                } else {
                    need
                }
            };
            let size = (extent(span.x, w), extent(span.y, h));
            if targets.shadows.as_ref().is_none_or(|s| s.size != size) {
                targets.shadows = Some(Shadows::new(self, size));
            }
            view.as_vec2() * scale / Vec2::new(size.0 as f32, size.1 as f32)
        } else {
            Vec2::ONE
        };
        let camera_uniform = |origin: Vec2, scale: f32| {
            let across = 2.0 * scale / view.as_vec2();
            let to = [origin.x, origin.y, across.x, across.y];
            [to, [filter, radius, mask_scale.x, mask_scale.y]]
        };
        let mut commands = self.device.create_command_encoder(&Default::default());
        // Takes back what the last frame gave, if the GPU has read it.
        let _ = self.device.poll(wgpu::PollType::Poll);
        let belt = self.belt.clone();
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let mut writer = Writer {
            belt: &belt,
            device: &device,
            queue: &queue,
            commands: &mut commands,
            lent: Vec::new(),
            now: None,
        };
        for (n, (camera, frame)) in layers.iter().enumerate() {
            self.places_scratch.clear();
            self.places_scratch.push(Place::STILL);
            self.places_scratch.extend_from_slice(&frame.places);
            let places = std::mem::take(&mut self.places_scratch);
            self.upload_layer(&mut writer, n, frame, bytemuck::cast_slice(&places));
            self.places_scratch = places;
            let cam = camera_uniform(camera.origin, camera.scale);
            let to = &self.layers[n].eye.camera;
            self.queue.write_buffer(to, 0, bytemuck::cast_slice(&cam));
        }
        writer.end();
        let lent = writer.lent;

        let mut front = self.front;
        if front.is_none_or(|(gust, [gathered, passed])| match gust {
            // The new ground starts under the old.
            Gust::Chasm => passed > 0.2,
            _ => gathered >= 1.0,
        }) {
            targets.left = None;
        } else if targets.left.is_none() {
            // Nothing to sweep over: it has come already.
            front = front.map(|(gust, [_, passed])| (gust, [1.0, passed]));
        }
        // The view left behind keeps the light it had.
        let daylight = self.daylight.filter(|_| targets.left.is_none());
        // A dragon is all in front of the world.
        let (arrival, [gathered, passed]) = match front {
            None | Some((Gust::Dragon, _)) => (0.0, [0.0; 2]),
            Some((Gust::Sand, sweep)) => (0.0, sweep),
            Some((Gust::Leaves, sweep)) => (1.0, sweep),
            Some((Gust::Feathers, sweep)) => (2.0, sweep),
            Some((Gust::Chasm, sweep)) => (3.0, sweep),
        };
        let mut bake_left = false;
        if let Some(slabs) = &self.slabs {
            if self.stage.as_ref().is_none_or(|s| s.size != size) {
                self.stage = Some(self.new_stage(size));
            }
            if let Some(stage) = &mut self.stage
                && targets.left.is_some()
                && !stage.left_baked
            {
                stage.left_baked = true;
                bake_left = true;
            }
            let corners = bytemuck::cast_slice(&slabs.corners);
            fill(&self.device, &self.queue, &mut self.slab_corners, corners);
        } else {
            self.stage = None;
        }

        // The world is the first layer; a layer by itself is a picture on nothing.
        let lone = layers.len() == 1;
        // The finish (sharpening, clouds, dust, grade) goes over the whole world before the
        // interface.
        let finish = !lone && self.finish_on(camera);
        self.finished = finish;
        // While only the frozen previous view is shown (gather phase of non-chasm arrivals, or
        // chasm before the new ground starts rising), skip rendering the hidden new world.
        let skip_world = finish
            && ((targets.left.is_some() && self.slabs.is_none())
                || self
                    .slabs
                    .as_ref()
                    .is_some_and(|s| s.starts[1] == s.starts[2]));
        let water = !lone
            && !skip_world
            && self.look.water > 0.0
            && self.water_mask.is_some()
            && self.water_in_view;
        // The clouds' pictures are in ground pixels, which are drawn at half height.
        let from = camera.origin * Vec2::new(1.0, 2.0);
        let span = Vec2::new(size.0 as f32, size.1 as f32 * 2.0) / camera.scale;
        let (mut shade_stale, mut shade_min) = (false, Vec2::ZERO);
        // The finish only reads cloud_shade when clouds are enabled.
        if finish && !skip_world && self.look.clouds > 0.0 {
            let clouds = &mut self.cloud_shade.view;
            (shade_stale, shade_min) = clouds.show(from, span, camera.scale, self.now);
        } else if finish {
            shade_min = self.cloud_shade.view.min;
        }
        let (mut sky_stale, mut sky_min) = (false, Vec2::ZERO);
        if water {
            let from = from - Vec2::new(0.0, 2400.0) - WATER_SKY_REACH;
            let span = span + 2.0 * WATER_SKY_REACH;
            let clouds = &mut self.water_sky.view;
            (sky_stale, sky_min) = clouds.show(from, span, camera.scale, self.now);
        }
        // With water in view, the ground it is drawn into comes first.
        let ground = frame.ground.filter(|_| water).unwrap_or(0);
        let ground = ground.min(frame.draws.len());
        let flat = |d: &Draw| {
            use Kind::{Soft, SoftAdd, Sprite};
            matches!(d.kind, Sprite | Soft | SoftAdd)
        };
        let ground_2d = water && frame.draws[..ground].iter().all(flat);
        let at = (camera.origin * camera.scale).round().as_ivec2();
        let mut redraw = Redraw {
            ground: Vec::new(),
            water: vec![[0, 0, view.x, view.y]],
        };
        if ground_2d {
            let now = GroundView {
                origin: camera.origin,
                at,
                scale: camera.scale,
                filter: self.look.filter,
                map: self.water_mask.as_ref().unwrap().map,
                water: self.look.water,
            };
            let draws = &frame.draws[..ground];
            redraw = targets
                .cache
                .update(frame, draws, &self.textures, camera, now, view);
        } else if water {
            targets.cache.view = None;
            targets.cache.zero = [at; 2];
        }
        let wrap = targets.cache.offsets(at, view);
        if !redraw.ground.is_empty() {
            for (turn, eye) in (0..).zip(&targets.turns) {
                let off = wrap[0] - IVec2::new(turn & 1, turn >> 1) * view;
                let origin = camera.origin - off.as_vec2() / camera.scale;
                let cam = camera_uniform(origin, camera.scale);
                self.queue
                    .write_buffer(&eye.camera, 0, bytemuck::cast_slice(&cam));
            }
        }
        let wave_step: u32 = if camera.scale < HALF_WAVES_SCALE {
            1
        } else {
            2
        };
        if water {
            let mask = self.water_mask.as_ref().unwrap();
            let key = (
                mask.map,
                [camera.origin.x.to_bits(), camera.origin.y.to_bits()],
                camera.scale.to_bits(),
                size,
            );
            if self.water_quads_key != Some(key) {
                self.water_quads_key = Some(key);
                water_block_quads(&mask.wet, camera, size, &mut self.water_quads);
                let quads = bytemuck::cast_slice(&self.water_quads);
                fill(&self.device, &self.queue, &mut self.water_quads_buf, quads);
            }
            // Another step is another scale, for which it's all drawn again anyway.
            if targets
                .prepared
                .as_ref()
                .is_none_or(|p| p.step != wave_step)
            {
                targets.prepared = Some(self.new_prepared(&targets, wave_step));
            }
        }

        let g = &self.look;
        let mask = self.water_mask.as_ref().map_or((1, 1), |w| w.wet.size);
        let mask = [mask.0 as f32, mask.1 as f32];
        let sky_across = self.water_sky.view.span.max(Vec2::ONE).recip();
        let shade_across = self.cloud_shade.view.span.max(Vec2::ONE).recip();
        let sun = daylight.map_or(Vec2::ZERO, |d| (d.sun - camera.origin) * camera.scale);
        let (strength, amount) = daylight.map_or((0.0, 0.0), |d| (d.strength, d.amount));
        let wrap_at = if water {
            wrap.map(|v| v.as_vec2())
        } else {
            [Vec2::ZERO; 2]
        };
        let pixels = view.as_vec2();
        let seconds = ((self.now / 1000.0) % 3600.0) as f32;
        let sharpen = if camera.scale > 1.0 { g.sharpen } else { 0.0 };
        let reflects = if frame.reflections.is_empty() {
            0.0
        } else {
            1.0
        };
        let blur = self.blur * camera.scale;
        // As the shaders' `Scene`.
        let scene: [[f32; 4]; SCENE_FLOATS / 4] = [
            [camera.origin.x, camera.origin.y, camera.scale, seconds],
            [g.sand, mask[0], mask[0], mask[1]],
            [g.water, g.clouds, g.grade, sharpen],
            [blur, gathered, passed, reflects],
            [sky_min.x, sky_min.y, sky_across.x, sky_across.y],
            [arrival, wave_step as f32, self.pale, 0.0],
            [sun.x, sun.y, strength, amount],
            [shade_min.x, shade_min.y, shade_across.x, shade_across.y],
            [pixels.x, pixels.y, 1.0 / pixels.x, 1.0 / pixels.y],
            [wrap_at[0].x, wrap_at[0].y, wrap_at[1].x, wrap_at[1].y],
        ];
        self.queue
            .write_buffer(&self.scene, 0, bytemuck::cast_slice(&scene));

        let shown: Vec<Shown> = layers
            .iter()
            .enumerate()
            .map(|(n, &(_, frame))| Shown {
                n,
                frame,
                shadows: targets
                    .shadows
                    .as_ref()
                    .filter(|_| bounds.is_some() && n == 0),
                textures: frame
                    .draws
                    .iter()
                    .map(|d| match self.textures.get(frame.texture(d)) {
                        Some(Slot::Ready { group, .. }) => Some(group),
                        _ => None,
                    })
                    .collect(),
            })
            .collect();
        let world = &shown[0];
        let encoder = &mut commands;
        self.fills.drain(..).for_each(|fill| fill.copy(encoder));
        let pipelines = &self.pipelines;
        if !skip_world && let Some(shadows) = world.shadows {
            self.draw_shadows(encoder, world, shadows);
        }
        if shade_stale {
            let onto = &self.cloud_shade.picture;
            let mut pass = begin(encoder, "Cloud shade", &[onto], BLACK, None, None);
            self.cover(&mut pass, &pipelines.cloud_shade, &self.noise_group);
        }
        if finish && !skip_world && daylight.is_some() {
            self.draw_daylight(encoder, &targets, world);
        }
        if finish && arrival < 2.5 && gathered > 0.0 {
            // Atmospheric arrival veils (dust, canopy, high clouds) are soft, so quarter-size.
            let onto = [&targets.light[VEIL].0, &targets.light[VEIL_WOOD].0];
            let mut pass = begin(encoder, "Veil", &onto, NOTHING, None, None);
            self.cover(&mut pass, &pipelines.veil, &self.veil_inputs);
        }
        if sky_stale {
            let onto = &self.water_sky.picture;
            let mut pass = begin(encoder, "Water sky", &[onto], BLACK, None, None);
            self.cover(&mut pass, &pipelines.water_sky, &self.noise_group);
        }
        // When the layers over the world (UI, HUD) are flat, `finish` and all of them go in one
        // 1x pass right onto `target`, so the 4x MSAA world buffer stays tile-only (`Discard`).
        let flat_overlay = !lone && layers[1..].iter().all(|(_, f)| !f.has_3d);
        let back = if lone { NOTHING } else { BLACK };
        if !skip_world {
            if water {
                if !frame.reflections.is_empty() {
                    self.draw_reflections(encoder, &targets, world);
                }
                if ground_2d {
                    self.draw_ground(encoder, &targets, world, camera, &redraw.ground, wrap[0]);
                } else {
                    let onto = Some(&targets.ground);
                    let mut pass = self.begin_world(encoder, &targets, back, onto);
                    self.draw_range(&mut pass, world, 0..ground);
                }
                self.draw_waves(encoder, &targets, &redraw.water, wrap[1]);
            }
            let resolve = if finish {
                Some(&targets.world)
            } else {
                (lone || flat_overlay).then_some(target)
            };
            let mut pass = self.begin_world(encoder, &targets, back, resolve);
            if water {
                // Keep the multisampled water on tile until the foreground resolves.
                let inputs = &targets.prepared.as_ref().unwrap().inputs;
                self.cover(&mut pass, &pipelines.water, inputs);
            }
            self.draw_range(&mut pass, world, ground..frame.draws.len());
            drop(pass);
        }
        if finish {
            self.draw_stage(encoder, &targets, bake_left, gathered, passed);
        }
        if flat_overlay {
            let clear = if finish { BLACK } else { None };
            let mut pass = begin(encoder, "Overlay", &[target], clear, None, None);
            if finish {
                self.draw_finish(&mut pass, &targets, &pipelines.finish);
            }
            for over in &shown[1..] {
                let draws = (0..).zip(&over.frame.draws).map(|(i, d)| (i, d.kind));
                self.draw_list(&mut pass, over, &self.layers[over.n].eye, 1, draws);
            }
        } else if !lone {
            if finish {
                let onto = &[&targets.color];
                let mut pass = begin(encoder, "Finish", onto, BLACK, None, None);
                self.draw_finish(&mut pass, &targets, &pipelines.finish_over);
            }
            for over in &shown[1..] {
                let resolve = (over.n + 1 == layers.len()).then_some(target);
                let mut pass = self.begin_world(encoder, &targets, None, resolve);
                self.draw_range(&mut pass, over, 0..over.frame.draws.len());
            }
        }
        self.queue.submit([commands.finish()]);
        self.targets = Some(targets);
        self.belt.give(lent);
    }

    /// Puts frame `n`'s vertices, indices and places where the GPU reads them.
    fn upload_layer(&mut self, writer: &mut Writer, n: usize, frame: &Frame, places: &[u8]) {
        let (device, queue) = (&self.device, &self.queue);
        let layout = &self.layouts.camera;
        if n == self.layers.len() {
            let places = buffer(device, PLACES_USAGE, PLACES_LEAST);
            self.layers.push(Layer {
                eye: Eye::new(device, layout, places),
                vertices: buffer(device, wgpu::BufferUsages::VERTEX, 16 << 10),
                indices: buffer(device, wgpu::BufferUsages::INDEX, 8 << 10),
            });
        }
        let layer = &mut self.layers[n];
        let held = layer.eye.places.size();
        fill(device, queue, &mut layer.eye.places, places);
        if layer.eye.places.size() != held {
            layer.eye = Eye::new(device, layout, layer.eye.places.clone());
        }
        let own = frame.vertices.len() as u32;
        let size = (frame.vertices.len() + frame.figure_room[0] as usize) * size_of::<Vertex>();
        let indices = (frame.indices.len() + frame.figure_room[1] as usize) * size_of::<u32>();
        room(device, &mut layer.vertices, size);
        room(device, &mut layer.indices, indices);
        let figures = || frame.figures.iter();
        let mut at = 0;
        for v in std::iter::once(&frame.vertices).chain(figures().map(|(m, _)| &m.vertices)) {
            writer.piece(&layer.vertices, &mut at, bytemuck::cast_slice(v));
        }
        writer.send(&layer.vertices, at);
        at = 0;
        let figures = figures().map(|(m, at)| (&m.indices, own + at));
        writer.piece(
            &layer.indices,
            &mut at,
            bytemuck::cast_slice(&frame.indices),
        );
        let mut moved: Vec<u32> = Vec::new();
        for (i, base) in figures {
            moved.clear();
            moved.extend(i.iter().map(|i| i + base));
            writer.piece(&layer.indices, &mut at, bytemuck::cast_slice(&moved));
        }
        writer.send(&layer.indices, at);
    }

    fn new_prepared(&self, targets: &Targets, step: u32) -> Prepared {
        let (width, height) = targets.size;
        let classes = target(&self.device, targets.size, CLASSES);
        let part = (width.div_ceil(step), height.div_ceil(step));
        let waves = WAVE_FORMATS.map(|format| target(&self.device, part, format));
        let views = [
            &targets.ground,
            &targets.reflection,
            &self.water_sky.picture,
            &classes,
            &waves[0],
            &waves[1],
            &waves[2],
        ];
        Prepared {
            inputs: reads(&self.device, &self.layouts.water, &views),
            classes,
            waves,
            step,
        }
    }

    /// Starts a pass onto the many-sampled view, with depth and shadows of its own.
    fn begin_world(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        clear: Option<wgpu::Color>,
        resolve: Option<&wgpu::TextureView>,
    ) -> wgpu::RenderPass<'static> {
        let depth = Some(&targets.depth);
        begin(encoder, "World", &[&targets.color], clear, resolve, depth)
    }

    fn bind_layer(&self, pass: &mut wgpu::RenderPass, n: usize, eye: &Eye) {
        let layer = &self.layers[n];
        pass.set_vertex_buffer(0, layer.vertices.slice(..));
        pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_bind_group(0, &eye.group, &[]);
    }

    fn sampler(&self, clamp: bool) -> &wgpu::BindGroup {
        if clamp { &self.clamp } else { &self.repeat }
    }

    /// Draws a frame's draws as the kinds that `draws` gives with their numbers.
    fn draw_list(
        &self,
        pass: &mut wgpu::RenderPass,
        shown: &Shown,
        eye: &Eye,
        samples: u32,
        draws: impl Iterator<Item = (usize, Kind)>,
    ) {
        self.bind_layer(pass, shown.n, eye);
        let mut state = None;
        let mut texture = None;
        for (i, kind) in draws {
            let d = &shown.frame.draws[i];
            let group = if kind == Kind::Penumbra {
                let shadows = shown.shadows.unwrap();
                if samples == 1 {
                    &shadows.mask.1
                } else {
                    &shadows.across.1
                }
            } else if let Some(group) = shown.textures[i] {
                group
            } else {
                continue;
            };
            if state != Some((kind, d.clamp_uv)) {
                state = Some((kind, d.clamp_uv));
                pass.set_pipeline(&self.pipelines.draws[&(kind, samples)]);
                pass.set_bind_group(2, self.sampler(d.clamp_uv), &[]);
            }
            if !texture.is_some_and(|t| std::ptr::eq(t, group)) {
                texture = Some(group);
                pass.set_bind_group(1, group, &[]);
            }
            let copies = match kind {
                Kind::OutlineFoe | Kind::OutlineFriend => OUTLINE_TAPS,
                Kind::Shade => SHADE_TAPS,
                _ => 1,
            };
            let place = d.place * COPIES;
            pass.draw_indexed(shown.frame.placed(&d.range()), 0, place..place + copies);
        }
    }

    /// Draws the frame's draws in `range`, of many samples a pixel.
    fn draw_range(&self, pass: &mut wgpu::RenderPass, shown: &Shown, range: Range<usize>) {
        pass.set_stencil_reference(GROUND_BIT);
        let eye = &self.layers[shown.n].eye;
        let draws = range.filter_map(|i| {
            let kind = match shown.frame.draws[i].kind {
                Kind::Shadow if shown.shadows.is_some() || shown.frame.ground.is_none() => {
                    return None;
                }
                Kind::Penumbra if shown.shadows.is_none() => return None,
                Kind::Opaque if !self.look.smooth_edges => Kind::OpaqueCut,
                kind => kind,
            };
            Some((i, kind))
        });
        self.draw_list(pass, shown, eye, SAMPLES, draws);
    }

    fn draw_shadows(&self, encoder: &mut wgpu::CommandEncoder, world: &Shown, shadows: &Shadows) {
        let eye = &self.layers[world.n].eye;
        let draws = |kind, as_kind| {
            world
                .frame
                .draws
                .iter()
                .enumerate()
                .filter_map(move |(i, d)| (d.kind == kind).then_some((i, as_kind)))
        };
        let onto = [&shadows.samples];
        let resolve = Some(&shadows.mask.0);
        let mut pass = begin(encoder, "Silhouettes", &onto, NOTHING, resolve, None);
        let meshes = draws(Kind::Shadow, Kind::Silhouette);
        self.draw_list(&mut pass, world, eye, SAMPLES, meshes);
        drop(pass);
        // Blur only each caster's patch. The vertical pass goes in the caster's
        // place in the world, so sprites in front still cover it.
        let onto = [&shadows.across.0];
        let mut pass = begin(encoder, "Shadows across", &onto, NOTHING, None, None);
        let patches = draws(Kind::Penumbra, Kind::Penumbra);
        self.draw_list(&mut pass, world, eye, 1, patches);
    }

    fn draw_reflections(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        world: &Shown,
    ) {
        let onto = &[&targets.reflection];
        let mut pass = begin(encoder, "Reflections", onto, NOTHING, None, None);
        self.bind_layer(&mut pass, world.n, &self.layers[world.n].eye);
        pass.set_pipeline(&self.pipelines.draws[&(Kind::Reflection, 1)]);
        let mut last_tex: Option<&wgpu::BindGroup> = None;
        let mut last_clamp: Option<bool> = None;
        for (i, range, place) in &world.frame.reflections {
            if let Some(group) = world.textures[*i] {
                if !last_tex.is_some_and(|t| std::ptr::eq(t, group)) {
                    last_tex = Some(group);
                    pass.set_bind_group(1, group, &[]);
                }
                let clamp = world.frame.draws[*i].clamp_uv;
                if last_clamp != Some(clamp) {
                    last_clamp = Some(clamp);
                    pass.set_bind_group(2, self.sampler(clamp), &[]);
                }
                let place = place * COPIES;
                pass.draw_indexed(world.frame.placed(range), 0, place..place + 1);
            }
        }
    }

    /// Draws `parts` of the view again on the ground's kept picture, the view's corner at `off`.
    fn draw_ground(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        world: &Shown,
        camera: &Camera,
        parts: &[Rect],
        off: IVec2,
    ) {
        if parts.is_empty() {
            return;
        }
        let frame = world.frame;
        let view = IVec2::new(targets.size.0 as i32, targets.size.1 as i32);
        let whole = parts == [[0, 0, view.x, view.y]];
        let clear = if whole { BLACK } else { None };
        let mut pass = begin(encoder, "Ground", &[&targets.ground], clear, None, None);
        let ground = frame.ground.unwrap_or(0).min(frame.draws.len());
        let places: Vec<Rect> = frame.draws[..ground]
            .iter()
            .map(|d| bounds(frame.quads(d), camera))
            .collect();
        for &rect in parts {
            let within = |i: &usize| {
                let [x0, y0, x1, y1] = places[*i];
                x0 < rect[2] && y0 < rect[3] && x1 > rect[0] && y1 > rect[1]
            };
            for (turn, part) in wrapped(rect, off, view) {
                set_scissor(&mut pass, part);
                if !whole {
                    pass.set_pipeline(&self.pipelines.wipe_ground);
                    pass.draw(0..3, 0..1);
                }
                let draws = (0..ground).filter(within).map(|i| (i, frame.draws[i].kind));
                let eye = &targets.turns[turn as usize];
                self.draw_list(&mut pass, world, eye, 1, draws);
            }
        }
    }

    /// Classifies the ground again in `parts` of the view, whose corner is at `off` in the kept
    /// classification, and makes this frame's waves. Separate classification from animated
    /// shading even during motion: combining both in one MSAA shader cost 8 ms on Bird Island
    /// at 2560×1600.
    fn draw_waves(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        targets: &Targets,
        parts: &[Rect],
        off: IVec2,
    ) {
        let prepared = targets.prepared.as_ref().unwrap();
        let quads = self.water_quads.len() as u32;
        let view = IVec2::new(targets.size.0 as i32, targets.size.1 as i32);
        if !parts.is_empty() {
            let whole = parts == [[0, 0, view.x, view.y]];
            let clear = if whole { NOTHING } else { None };
            let onto = &[&prepared.classes];
            let mut pass = begin(encoder, "Water classification", onto, clear, None, None);
            self.bind_scene(&mut pass, &targets.ground_group);
            pass.set_vertex_buffer(0, self.water_quads_buf.slice(..));
            for (turn, part) in parts.iter().flat_map(|&r| wrapped(r, off, view)) {
                set_scissor(&mut pass, part);
                if !whole {
                    pass.set_pipeline(&self.pipelines.wipe_water);
                    pass.draw(0..3, 0..1);
                }
                pass.set_pipeline(&self.pipelines.prepare_water);
                pass.draw(0..quads, turn..turn + 1);
            }
        }
        let onto = &prepared.waves.each_ref();
        let mut pass = begin(encoder, "Waves", onto, NOTHING, None, None);
        pass.set_pipeline(&self.pipelines.waves);
        self.bind_scene(&mut pass, &self.noise_group);
        pass.set_vertex_buffer(0, self.water_quads_buf.slice(..));
        // The fifth turn is none: only the kept pictures wrap round.
        pass.draw(0..quads, 4..5);
    }

    /// Fills the daylight's textures: the back layers with all that stands before them cut out,
    /// and what light they give.
    fn draw_daylight(&self, encoder: &mut wgpu::CommandEncoder, targets: &Targets, world: &Shown) {
        let light = &targets.light;
        let draws = (0..).zip(&world.frame.draws).filter_map(|(i, d)| {
            let kind = match d.kind {
                Kind::Sprite if i < world.frame.sky => Kind::Soft,
                Kind::Sprite | Kind::Plant | Kind::Opaque | Kind::Water | Kind::Alpha
                    if i >= world.frame.sky =>
                {
                    Kind::Occluder
                }
                _ => return None,
            };
            Some((i, kind))
        });
        let eye = &self.layers[world.n].eye;
        let mut open = begin(encoder, "Daylight", &[&light[OPEN].0], NOTHING, None, None);
        self.draw_list(&mut open, world, eye, 1, draws);
        drop(open);

        let mut pass = begin(
            encoder,
            "Daylight",
            &[&light[STREAKS].0, &light[RIM].0],
            NOTHING,
            None,
            None,
        );
        pass.set_pipeline(&self.pipelines.daylight[0]);
        pass.set_bind_group(0, &light[OPEN].1, &[]);
        pass.set_bind_group(1, &self.scene_group, &[]);
        pass.set_bind_group(2, &self.clamp, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);

        let mut pass = begin(encoder, "Daylight", &[&light[BEAMS].0], NOTHING, None, None);
        pass.set_pipeline(&self.pipelines.daylight[1]);
        pass.set_bind_group(0, &targets.daylight_pair, &[]);
        pass.set_bind_group(1, &self.scene_group, &[]);
        pass.set_bind_group(2, &self.clamp, &[]);
        pass.draw(0..3, 0..1);
    }

    pub fn screenshot(
        &mut self,
        size: (u32, u32),
        layers: &[(&Camera, &Frame)],
    ) -> Result<image::RgbaImage> {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let tex = self.device.create_texture(&texture_of(size, COLOR, usage));
        self.render(&tex.create_view(&Default::default()), size, layers);
        let row = (size.0 * 4).next_multiple_of(256);
        let usage = wgpu::BufferUsages::MAP_READ;
        let buf = buffer(&self.device, usage, u64::from(row * size.1));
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
            tex.size(),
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
        let opaque = if layers.len() == 1 { 0 } else { 255 };
        let pixels = data
            .chunks_exact(row as usize)
            .flat_map(|line| line[..size.0 as usize * 4].as_chunks::<4>().0)
            .flat_map(|&[b, g, r, a]| [r, g, b, a | opaque])
            .collect();
        image::RgbaImage::from_raw(size.0, size.1, pixels).context("screenshot size")
    }
}

/// The device, with BC textures where the GPU has them, for the pack's upscaled copies, and
/// dual-source blending for effects.
pub fn device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue)> {
    Ok(pollster::block_on(
        adapter.request_device(&wanted(adapter)),
    )?)
}

pub fn wanted(adapter: &wgpu::Adapter) -> wgpu::DeviceDescriptor<'static> {
    let features = adapter.features()
        & (wgpu::Features::TEXTURE_COMPRESSION_BC
            | wgpu::Features::DUAL_SOURCE_BLENDING
            | wgpu::Features::RG11B10UFLOAT_RENDERABLE);
    wgpu::DeviceDescriptor {
        required_features: features,
        ..Default::default()
    }
}

/// What a window's pictures are in, and what else they are seen as: a browser's canvas takes no
/// sRGB, but may be drawn on as if it were.
pub fn surface_format(
    caps: &wgpu::SurfaceCapabilities,
) -> Result<(wgpu::TextureFormat, Vec<wgpu::TextureFormat>)> {
    let (format, seen) = if ALONE {
        (COLOR.remove_srgb_suffix(), vec![COLOR])
    } else {
        (COLOR, Vec::new())
    };
    anyhow::ensure!(caps.formats.contains(&format), "surface has no {format:?}");
    Ok((format, seen))
}

/// How a window's picture is drawn on.
pub fn shown_as() -> wgpu::TextureViewDescriptor<'static> {
    wgpu::TextureViewDescriptor {
        format: Some(COLOR),
        ..Default::default()
    }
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
fn enrich_water_mask(size: (u32, u32), raw: &[u8]) -> (Vec<u8>, WetBlocks) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let (across, down) = (size.0.div_ceil(WATER_BLOCK), size.1.div_ceil(WATER_BLOCK));
    let mut wet = vec![false; (across * down) as usize];
    let mut rgba = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let r = raw[idx * 2];
            let g = raw[idx * 2 + 1];
            // Land's shore distance is 0 too.
            if r == 0 {
                continue;
            }
            // Dilate block occupancy by 1 cell so non-overlapping block quads cover
            // the entire bilinear mask filter footprint with zero interior overdraw.
            let bx0 = x.saturating_sub(1) / WATER_BLOCK as usize;
            let bx1 = (x + 1).min(w - 1) / WATER_BLOCK as usize;
            let by0 = y.saturating_sub(1) / WATER_BLOCK as usize;
            let by1 = (y + 1).min(h - 1) / WATER_BLOCK as usize;
            for by in by0..=by1 {
                for bx in bx0..=bx1 {
                    wet[by * across as usize + bx] = true;
                }
            }
            let mut near_north_bank = 0u8;
            // Production samples `mask` with a repeating sampler, while `g` is a non-wrapping
            // shore distance. Always check boundary cells using wrapped coordinates.
            let near_edge = x <= 3 || y <= 3 || x + 1 >= w || y + 1 >= h;
            if g <= 96 || near_edge {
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
    let blocks = WetBlocks {
        size,
        across,
        down,
        wet,
    };
    (rgba, blocks)
}

/// Precomputes `carried(w)` at half map resolution so the sandstorm pass uses 1 bilinear fetch
/// instead of 22 scattered mask fetches per screen pixel.
fn build_carried_map(size: (u32, u32), rgba: &[u8], wet: &WetBlocks) -> (Vec<u8>, (u32, u32)) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let cw = size.0.div_ceil(2).max(1);
    let ch = size.1.div_ceil(2).max(1);
    let mut out = vec![255u8; (cw * ch) as usize];
    if w == 0 || h == 0 || wet.wet.iter().all(|&b| !b) {
        return (out, (cw, ch));
    }
    // 2D prefix sum over wet blocks: O(1) check whether any water lies within upwind + disc reach.
    let (aw, ah) = (wet.across as usize, wet.down as usize);
    let mut sat = vec![0u32; (aw + 1) * (ah + 1)];
    for by in 0..ah {
        let mut row = 0u32;
        for bx in 0..aw {
            row += u32::from(wet.wet[by * aw + bx]);
            sat[(by + 1) * (aw + 1) + (bx + 1)] = sat[by * (aw + 1) + (bx + 1)] + row;
        }
    }
    let has_wet = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let s = aw + 1;
        sat[(y1 + 1) * s + (x1 + 1)] + sat[y0 * s + x0]
            > sat[y0 * s + (x1 + 1)] + sat[(y1 + 1) * s + x0]
    };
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
    // Upwind reaches up to ~25 cells (-cx, +cy); disc reaches ~9 cells in all directions.
    let pad = 7usize;
    for oy in 0..ch {
        let by = (oy as usize * 2) / WATER_BLOCK as usize;
        let y0 = by.saturating_sub(3);
        let y1 = (by + pad).min(ah - 1);
        for ox in 0..cw {
            let bx = (ox as usize * 2) / WATER_BLOCK as usize;
            let x0 = bx.saturating_sub(pad);
            let x1 = (bx + 3).min(aw - 1);
            if !has_wet(x0, y0, x1, y1) {
                continue;
            }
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
    (out, (cw, ch))
}

/// Only wet blocks need classification. Cleared pixels elsewhere copy the ground unchanged.
fn water_block_quads(
    blocks: &WetBlocks,
    camera: &Camera,
    size: (u32, u32),
    out: &mut Vec<[f32; 2]>,
) {
    out.clear();
    if size.0 == 0 || size.1 == 0 || blocks.wet.is_empty() {
        return;
    }
    let view = Vec2::new(size.0 as f32, size.1 as f32);
    let middle = Vec2::new(32.0 * blocks.size.0 as f32, 16.0);
    let cell = |w: Vec2| {
        let p = (w - middle) / Vec2::new(64.0, 32.0);
        Vec2::new(p.x + p.y, p.y - p.x)
    };
    let (near, far) = (camera.origin, camera.origin + view / camera.scale);
    let min = Vec2::new(cell(near).x, cell(Vec2::new(far.x, near.y)).y);
    let max = Vec2::new(cell(far).x, cell(Vec2::new(near.x, far.y)).y);
    let block = |cell: Vec2| (cell / WATER_BLOCK as f32).floor().as_ivec2();
    let last = IVec2::new(blocks.across as i32, blocks.down as i32) - 1;
    let (min, max) = (
        block(min - 1.0).max(IVec2::ZERO),
        block(max + 1.0).min(last),
    );
    if min.cmpgt(max).any() {
        return;
    }
    // Blocks at the map's rim reach a cell past it.
    let edge = |n: i32, last: i32| {
        let rim = if n == 0 {
            -1.0
        } else {
            (n > last) as u32 as f32
        };
        (n * WATER_BLOCK as i32) as f32 + rim
    };
    let corner = |x: f32, y: f32| {
        let at = middle + Vec2::new((x - y) * 32.0, (x + y) * 16.0);
        let p = (at - camera.origin) * camera.scale * 2.0 / view;
        [p.x - 1.0, 1.0 - p.y]
    };
    for y in min.y..=max.y {
        let (y0, y1) = (edge(y, last.y), edge(y + 1, last.y));
        let row = (y * (last.x + 1)) as usize;
        // Merging runs gives adjacent rows different edge endpoints. Rasterization
        // can then leave a dotted line of unwritten wave texels between them.
        for x in min.x..=max.x {
            if blocks.wet[row + x as usize] {
                let (x0, x1) = (edge(x, last.x), edge(x + 1, last.x));
                let [a, b] = [corner(x0, y0), corner(x1, y1)];
                out.extend([a, corner(x1, y0), b, a, b, corner(x0, y1)]);
            }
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

/// Precomputed 12-tap Vogel spiral offsets: `(cos(i * 2.39996), sin(i * 2.39996)) * sqrt((i + 0.5) / 12)`.
const VOGEL_12 = array<vec2<f32>, 12>(
    vec2<f32>( 0.204124,  0.000000),
    vec2<f32>(-0.260725,  0.238794),
    vec2<f32>( 0.039815, -0.454695),
    vec2<f32>( 0.340147,  0.419485),
    vec2<f32>(-0.577807, -0.202821),
    vec2<f32>( 0.625607, -0.258746),
    vec2<f32>(-0.422792,  0.602423),
    vec2<f32>( 0.031523, -0.790051),
    vec2<f32>( 0.484776,  0.688081),
    vec2<f32>(-0.831577, -0.316180),
    vec2<f32>( 0.875705, -0.329209),
    vec2<f32>(-0.622382,  0.755561),
);

/// The world point under a screen pixel.
fn world_at(px: vec2<f32>) -> vec2<f32> {
    return scene.view.xy + px / scene.view.z;
}

fn water_cell(w: vec2<f32>) -> vec2<f32> {
    let p = w - vec2<f32>(32.0 * scene.map.y, 16.0);
    return vec2<f32>(p.x / 64.0 + p.y / 32.0, p.y / 32.0 - p.x / 64.0);
}
"#;

/// What the finish lights a view with where the back layers shine through.
const DAYLIGHT: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var rim_tex: texture_2d<f32>;
@group(2) @binding(0) var smp: sampler;

const LUMA = vec3<f32>(0.2126, 0.7152, 0.0722);
const STREAKS_TAPS = 8;
const BEAMS_TAPS = 12;
const DISC_TAPS = 12;

struct NearLight {
    @location(0) streaks: vec4<f32>,
    @location(1) rim: vec4<f32>,
};

@fragment
fn streaks_rim(@builtin(position) pos: vec4<f32>) -> NearLight {
    let uv = pos.xy * 8.0 * scene.size.zw;
    let way = (scene.sun.xy * scene.size.zw - uv) * (0.05 / f32(STREAKS_TAPS));
    var streak = vec3<f32>(0.0);
    for (var i = 0; i < STREAKS_TAPS; i++) {
        let c = textureSampleLevel(src, smp, uv + way * f32(i), 0.0).rgb;
        streak += c * smoothstep(0.22, 0.75, dot(c, LUMA));
    }
    streak *= 1.0 / f32(STREAKS_TAPS);

    let scale = vec2<f32>(scene.size.y * scene.size.z, 1.0) * 0.045;
    var rim = vec3<f32>(0.0);
    for (var i = 0; i < DISC_TAPS; i++) {
        rim += textureSampleLevel(src, smp, uv + VOGEL_12[i] * scale, 0.0).rgb;
    }
    rim *= 1.0 / f32(DISC_TAPS);
    return NearLight(vec4<f32>(streak, 1.0), vec4<f32>(rim, sqrt(max(dot(rim, LUMA), 0.0))));
}

@fragment
fn beams_spill(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy * 16.0 * scene.size.zw;
    let way = (scene.sun.xy * scene.size.zw - uv) * (0.62 / f32(BEAMS_TAPS));
    var beam = vec3<f32>(0.0);
    var all = 0.0;
    for (var i = 0; i < BEAMS_TAPS; i++) {
        let k = 1.0 - (0.75 / f32(BEAMS_TAPS)) * f32(i);
        beam += textureSampleLevel(src, smp, uv + way * f32(i), 0.0).rgb * k;
        all += k;
    }
    beam /= all;

    let scale = vec2<f32>(scene.size.y * scene.size.z, 1.0) * 0.26;
    var glow = 0.0;
    for (var i = 0; i < DISC_TAPS; i++) {
        let g = textureSampleLevel(rim_tex, smp, uv + VOGEL_12[i] * scale, 0.0).a;
        glow += g * g;
    }
    return vec4<f32>(beam, sqrt(glow * (1.0 / f32(DISC_TAPS))));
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
@group(0) @binding(5) var veil: texture_2d<f32>;
@group(0) @binding(6) var veil_wood: texture_2d<f32>;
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
    let beam_spill = textureSampleLevel(beams, smp, uv, 0.0);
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
    let shaft = beam_spill.rgb * gaps * sun;

    // By an opening all is seen against the light: dark, but where the shafts and the glow of
    // the sky fall on it and round its edges.
    let glow = beam_spill.a * beam_spill.a;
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

/// Noise height (.x) and UV gradient (.yz), scaled to match ~6-texel finite differences.
fn noise_grad(p: vec2<f32>) -> vec3<f32> {
    let s = textureSampleLevel(noise_tex, smp, p, 0.0);
    return vec3<f32>(s.b, (s.rg - 0.5) * 34.0);
}

/// Dust boiling up: 4-octave value (.x) plus 2-octave gradient (.yz) for directional sun lighting.
fn billows_grad(p: vec2<f32>) -> vec3<f32> {
    let turn = mat2x2<f32>(vec2<f32>(1.62, 1.22), vec2<f32>(-1.22, 1.62));
    let s0 = noise_grad(p);
    let q1 = turn * p + vec2<f32>(0.37, 0.71);
    let s1 = noise_grad(q1);
    let d1 = s1.x - 0.5;
    let g1 = s1.yz * (0.24 * d1 * inverseSqrt(d1 * d1 + 0.005));
    let grad = s0.yz * 0.45 + vec2<f32>(1.62 * g1.x + 1.22 * g1.y, -1.22 * g1.x + 1.62 * g1.y);
    var sum = (s0.x - 0.5) * 0.45 + (abs(d1) - 0.085) * 0.24;
    let q2 = turn * q1 + vec2<f32>(0.37, 0.71);
    sum += (abs(layer(q2) - 0.5) - 0.085) * (0.24 * 0.56);
    let q3 = turn * q2 + vec2<f32>(0.37, 0.71);
    sum += (abs(layer(q3) - 0.5) - 0.085) * (0.24 * 0.56 * 0.56);
    return vec3<f32>(sum, grad);
}

const FOCUS_4 = array<vec2<f32>, 4>(
    vec2<f32>( 0.3536,  0.1464),
    vec2<f32>(-0.1464,  0.6124),
    vec2<f32>(-0.7906, -0.3274),
    vec2<f32>( 0.3585, -0.8654),
);

/// The world as a lens finds focus on it again: `k` 1 is close and soft, 0 sharp.
fn focusing(px: vec2<f32>, size: vec2<f32>, k: f32) -> vec3<f32> {
    let at = (px / size - 0.5) * (1.0 - 0.07 * k) + 0.5;
    let spread = 0.011 * k * size.y / size;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        sum += textureSampleLevel(world, smp, clamp(at + FOCUS_4[i] * spread, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb;
    }
    return sum * 0.25;
}

/// Shared wave-front distance across a 3-layer arrival veil (`come` / `gone` sweep).
fn veil_edge(across: f32, come: f32, gone: f32, k: f32) -> f32 {
    let late = 0.10 * k;
    return min(come * 3.5 - across - 0.95 - late, 0.95 + across - gone * (2.75 + late));
}

/// Warped billowing sample for one arrival veil layer: returns `(value, grad.x, grad.y)`.
fn veil_billows(q0: vec2<f32>, t: f32, rate: vec2<f32>, amp: f32) -> vec3<f32> {
    let q = q0 + vec2<f32>(layer(q0 * 0.9 + t * rate.x), layer(q0 * 0.9 + 0.43 - t * rate.y)) * amp;
    return billows_grad(q);
}

/// The gust a hero arrives in: three depths of dust, far to near, each nearer one larger, faster
/// and darker, lit from the sun behind them, sweep downwind over the view. `come` and `gone` are
/// how far their fronts and their tails are across it.
fn gust_veil(px: vec2<f32>, size: vec2<f32>, t: f32, come: f32, gone: f32) -> Veil {
    let turn = downwind();
    let p = turn * (px / size.y);
    let across = (turn * (px - size * 0.5)).x / size.x / 1.15 + 0.5;
    let sun = vec2<f32>(0.70, 0.14) * size;
    let glow = exp(-length(px - sun) / size.y * 1.9);
    let to_sun = turn * ((sun - px) / (length(sun - px) + 0.35 * size.y)) * 0.016;

    // Fine dust hangs in the air before and after.
    let thin = smoothstep(0.0, 0.7, come * 1.7 - across) * (1.0 - smoothstep(0.0, 0.9, gone * 1.9 - across));
    let air = mix(vec3<f32>(0.60, 0.35, 0.14), vec3<f32>(1.0, 0.80, 0.48), glow);
    let tint = mix(vec3<f32>(1.0), vec3<f32>(1.0, 0.84, 0.62), thin);
    let a0 = thin * (0.42 + 0.3 * glow);
    var keep = 1.0 - a0;
    var over = air * a0;

    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let edge = veil_edge(across, come, gone, k);
        if edge < -0.55 {
            continue;
        }
        let speed = 0.55 + 0.55 * k;
        let grain = 0.24 - 0.055 * k;
        let q = vec2<f32>((p.x - speed * t) * 0.82, p.y) * grain + vec2<f32>(0.31, 0.57) * k;
        let bg = veil_billows(q, t, vec2<f32>(0.021, 0.017), 0.07);
        let n = bg.x;
        let thick = smoothstep(0.0, 0.75, edge + n * 2.6);
        if thick <= 0.004 {
            continue;
        }
        let lit = clamp(0.45 - dot(bg.yz, to_sun * 1.6) * 5.0 + n * 1.5, 0.0, 1.0);
        let near = 1.0 - 0.17 * k;
        var dust = mix(vec3<f32>(0.26, 0.135, 0.058), vec3<f32>(0.58, 0.36, 0.165), smoothstep(0.0, 0.6, lit)) * near;
        dust = mix(dust, vec3<f32>(0.90, 0.68, 0.41), smoothstep(0.45, 1.1, lit) * 0.8);
        dust += vec3<f32>(0.95, 0.58, 0.24) * glow * (0.14 + 0.75 * (1.0 - thick)) * (0.4 + 0.6 * lit);
        let a = thick * (1.0 - 0.06 * k);
        over = mix(over, dust, a);
        keep *= 1.0 - a;
    }
    return Veil(vec4<f32>(tint * keep, thin), vec4<f32>(over, 1.0));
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

/// Atmospheric arrival veils (`gust`, `canopy`, `heights`) don't depend on the world's pixels, so
/// `fs_veil` draws them at quarter size: `over` holds `(world_mult, highlight_or_thin)` and `wood`
/// holds the premultiplied veil colour added over the world.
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
    let mist = 0.45 + 1.1 * smoothstep(0.30, 0.70, layer((p - wind * t * 0.05) * vec2<f32>(0.22, 0.30)));
    let light = smoothstep(0.1, 1.0, come) * (1.0 - smoothstep(0.40, 1.0, gone));
    let beam = shafts * mist * smoothstep(0.95, -0.55, down);

    let patches = smoothstep(0.36, 0.66, layer(p * vec2<f32>(0.34, 0.62) + slow)) * smoothstep(0.0, 0.5, shafts + 0.15);
    let tint = mix(vec3<f32>(1.0), mix(vec3<f32>(0.62, 0.70, 0.66), vec3<f32>(1.65, 1.42, 0.98), patches), light * 0.75);
    var keep = 1.0;
    var leaves = vec3<f32>(0.0);

    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let edge = veil_edge(across, come, gone, k);
        if edge < -0.55 {
            continue;
        }
        let drift = p - wind * t * (0.26 + 0.22 * k);
        let q = drift * (0.30 - 0.06 * k) + vec2<f32>(0.23, 0.61) * k;
        let bg = veil_billows(q, t, vec2<f32>(0.015, 0.012), 0.06);
        let n = bg.x;
        let thick = smoothstep(0.0, 0.8, edge + n * 2.6);
        if thick <= 0.004 {
            continue;
        }
        let lit = clamp(0.42 - dot(bg.yz, fall * 0.026) * 4.6 + n * 1.4, 0.0, 1.0);
        let sunny = smoothstep(0.75, -0.75, down + 0.25 * p.x);
        var wood = mix(vec3<f32>(0.010, 0.020, 0.008), vec3<f32>(0.085, 0.125, 0.022), smoothstep(0.05, 0.6, lit));
        wood = mix(wood, vec3<f32>(0.62, 0.50, 0.11), smoothstep(0.45, 1.05, lit) * (0.25 + 0.75 * sunny));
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

/// The sky a hero arrives through: up into turquoise air and sunlit cloud, then down out
/// of it over a lake that glitters. The clouds climb the way the feathers fly, `air::FLIGHT`.
fn heights_veil(px: vec2<f32>, size: vec2<f32>, t: f32, come: f32, gone: f32) -> Veil {
    let p = (px - size * 0.5) / size.y;
    let wind = normalize(vec2<f32>(1.0, -0.42));
    let across = dot(p, wind) / (size.x / size.y * wind.x - wind.y) + 0.5;
    let sun = vec2<f32>(-0.42, -0.62);
    let far = length(p - sun);
    let to_sun = (sun - p) / (far + 0.3);
    let glow = exp(-far * 1.7);
    let light = smoothstep(0.1, 1.0, come) * (1.0 - smoothstep(0.45, 1.0, gone));

    let ripple = 1.0 - abs(layer(p * vec2<f32>(0.55, 1.0) + vec2<f32>(t * 0.02, -t * 0.013))
        + layer(p * vec2<f32>(0.62, 1.1) - vec2<f32>(t * 0.017, 0.4 - t * 0.015)) - 1.0) * 2.0;
    let tint = 1.0 + light * vec3<f32>(0.30, 0.42, 0.45) * pow(clamp(ripple, 0.0, 1.0), 9.0);

    let open = smoothstep(-0.25, 0.55, veil_edge(across, come, gone, 0.0) + (layer(p * 0.4 - wind * t * 0.05) - 0.5) * 1.2);
    let deep = smoothstep(-0.55, 0.65, p.y - 0.22 * p.x);
    var air = mix(vec3<f32>(0.045, 0.38, 0.50), vec3<f32>(0.002, 0.13, 0.20), deep);
    air += vec3<f32>(0.95, 0.70, 0.36) * glow * glow * 1.3;
    let glints = gaps(p - wind * t * 0.16, 0.085, t) * smoothstep(0.42, 0.68, layer(p * 0.4 + 0.2 - wind * t * 0.04));
    air += vec3<f32>(0.50, 0.85, 0.80) * glints * 0.30;
    let a0 = open * 0.97;
    var keep = 1.0 - a0;
    var over = air * a0;

    for (var i = 0; i < 3; i++) {
        let k = f32(i);
        let edge = veil_edge(across, come, gone, k);
        if edge < -0.55 {
            continue;
        }
        let drift = p - wind * t * (0.20 + 0.24 * k);
        let q = drift * vec2<f32>(0.25, 0.36) * (1.0 - 0.2 * k) + vec2<f32>(0.47, 0.19) * k;
        let bg = veil_billows(q, t, vec2<f32>(0.013, 0.011), 0.06);
        let n = bg.x;
        let bank = smoothstep(-0.03, 0.17, n - 0.02 - 0.012 * k);
        let thick = bank * smoothstep(0.0, 0.8, edge + n * 2.6);
        if thick <= 0.004 {
            continue;
        }
        let lit = clamp(0.50 - dot(bg.yz, to_sun * 0.030) * 5.0 + n * 0.9, 0.0, 1.0);
        var cloud = mix(vec3<f32>(0.015, 0.17, 0.26), vec3<f32>(0.13, 0.43, 0.50), smoothstep(0.05, 0.60, lit));
        cloud = mix(cloud, vec3<f32>(0.95, 0.80, 0.58), smoothstep(0.50, 1.05, lit) * (0.35 + 0.65 * glow));
        cloud += vec3<f32>(1.0, 0.78, 0.48) * glow * (0.15 + 0.6 * (1.0 - bank));
        let a = thick * (0.90 - 0.14 * k);
        over = mix(over, cloud, a);
        keep *= 1.0 - a;
    }
    return Veil(vec4<f32>(tint * keep, light * glow * glow * 0.75), vec4<f32>(over, 1.0));
}

@fragment
fn fs_veil(@builtin(position) pos: vec4<f32>) -> Veil {
    let px = pos.xy * 4.0;
    let size = scene.size.xy;
    let t = scene.view.w;
    let come = scene.motion.y;
    let gone = scene.motion.z;
    if scene.arrival.x > 1.5 {
        return heights_veil(px, size, t, come, gone);
    }
    if scene.arrival.x > 0.5 {
        return canopy(px, size, t, come, gone);
    }
    return gust_veil(px, size, t, come, gone);
}

fn finish_veil(col_in: vec3<f32>, over_a: f32, px: vec2<f32>, size: vec2<f32>, t: f32) -> vec3<f32> {
    var col = col_in;
    if scene.arrival.x > 1.5 {
        col += vec3<f32>(1.0, 0.86, 0.62) * over_a * (1.0 - 0.6 * clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)));
    } else if scene.arrival.x > 0.5 {
        col += vec3<f32>(1.0, 0.76, 0.36) * over_a * (1.0 - 0.55 * clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)));
    } else if over_a > 0.004 {
        // Sand racing past the lens stays crisp at full resolution (2 noise taps).
        let p = downwind() * (px / size.y);
        let racing = pow(1.0 - abs(layer(vec2<f32>((p.x - 2.6 * t) * 0.10, p.y * 1.9)) * 2.0 - 1.0), 16.0)
            * smoothstep(0.45, 0.65, layer(vec2<f32>((p.x - 1.9 * t) * 0.2, p.y * 0.35)));
        col = mix(col, vec3<f32>(1.0, 0.82, 0.54), racing * over_a * 0.35);
    }
    return col;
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

/// Broken rock height (.x) and gradient (.yz) in one pass using precomputed noise slopes.
fn crag_grad(q: vec2<f32>) -> vec3<f32> {
    let turned = vec2<f32>(q.x * 0.8 - q.y * 0.6, q.x * 0.6 + q.y * 0.8);
    let sb = noise_grad(vec2<f32>(q.x * 0.03 + 0.3, q.y * 0.16));
    let sc = noise_grad(q * vec2<f32>(0.13, 0.035) + (sb.x - 0.5) * 0.25);
    let dc = sc.x - 0.5;
    let ac = abs(dc);
    let cleft = smoothstep(0.0, 0.13, ac);
    let u = clamp(ac / 0.13, 0.0, 1.0);
    let ds = (6.0 * u * (1.0 - u) / 0.13) * select(-1.0, 1.0, dc >= 0.0);
    let gc = sc.yz * vec2<f32>(0.13, 0.035) * ds;

    let s0 = noise_grad(turned * 0.19 + 0.2);
    let s1 = noise_grad(turned.yx * 0.43);
    let lumps = s0.x * 0.6 + s1.x * 0.4;
    let gt = s0.yz * (0.6 * 0.19 * 0.85) + s1.zy * (0.4 * 0.43 * 0.45);
    let gl = vec2<f32>(gt.x * 0.8 + gt.y * 0.6, -gt.x * 0.6 + gt.y * 0.8);

    let base_raw = 0.5 + (sb.x - 0.5) * 0.9 + (lumps - 0.5) * 1.5;
    let base = clamp(base_raw, 0.0, 1.0);
    let gb = (sb.yz * vec2<f32>(0.03, 0.16) * 0.9 + gl * 1.5) * select(0.0, 1.0, base_raw > 0.0 && base_raw < 1.0);
    let cm = 0.45 + 0.55 * cleft;
    return vec3<f32>(base * cm, gb * cm + base * 0.55 * gc);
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
        let far = pow(1.0 - k, 1.35);
        let there = smoothstep(0.0, 0.004, up) * smoothstep(1.0, 0.93, k);
        let mist_k = clamp(far * 1.02, 0.0, 1.0);
        if mist_k >= 0.99 {
            c += clear * there * (glow + dawn * far * far);
        } else {
            // The same rock all the way up, larger as it nears: none of it smears.
            let q = p / wide * 6.0 + h.xy * 40.0;
            let cg = crag_grad(q);
            let here = cg.x;
            let slope = -dot(cg.yz, inward * 0.35);
            let lit = clamp(0.40 + slope * 3.0, 0.04, 1.5);
            let low = exp(-up / wide * 2.2);
            let stone = mix(vec3<f32>(0.030, 0.017, 0.014), vec3<f32>(0.27, 0.165, 0.115), here * here);
            var rock = stone * lit * (vec3<f32>(0.95, 0.50, 0.42) * low * 1.7 + vec3<f32>(0.17, 0.125, 0.27));
            // The lip each ledge catches the dawn on.
            rock += vec3<f32>(1.0, 0.52, 0.26) * exp(-up / wide * 13.0) * here * here * (0.62 - 0.42 * k);
            rock *= 1.0 - 0.55 * smoothstep(0.35, 1.5, up / wide);
            c += clear * there * mix(rock, glow + dawn * far * far, mist_k);
        }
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
        let bg = billows_grad(q);
        let puffs = smoothstep(-0.01, 0.22, bg.x) * smoothstep(0.0, 0.3, k) * smoothstep(1.0, 0.6, k);
        let lit = clamp(0.5 - dot(bg.yz, turn * inward * 0.03) * 5.0, 0.0, 1.0);
        let cloud = mix(vec3<f32>(0.045, 0.030, 0.105), vec3<f32>(0.62, 0.32, 0.27), lit * exp(-flat * 2.3));
        c = mix(c, cloud, puffs * (0.34 + 0.3 * exp(-flat * 3.0)));
    }
    return c * (1.0 - 0.55 * smoothstep(0.45, 1.05, flat));
}

/// The finished world at a pixel, which needn't be whole.
fn picture(at: vec2<f32>) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(world));
    let t = scene.view.w;
    let uv = at / size * 2.0 - 1.0;
    let sand = scene.map.x;
    let come = scene.motion.y;
    let gone = scene.motion.z;
    let chasm_opens = scene.arrival.x > 2.5;
    let has_veil = come > 0.0 && !chasm_opens;
    var veil_over = vec4<f32>(1.0, 1.0, 1.0, 0.0);
    var veil_add = vec3<f32>(0.0);
    if has_veil {
        let dim = vec2<f32>(textureDimensions(veil));
        let vuv = clamp(at / (4.0 * dim), 0.5 / dim, 1.0 - 0.5 / dim);
        veil_over = textureSampleLevel(veil, smp, vuv, 0.0);
        veil_add = textureSampleLevel(veil_wood, smp, vuv, 0.0).rgb;
    }
    var c = veil_add;
    if !has_veil || max(veil_over.r, max(veil_over.g, veil_over.b)) > 0.002 {
        let p = vec2<i32>(at);
        let hi = vec2<i32>(textureDimensions(world)) - 1;
        // The view left behind goes out of focus in an arrival's gust, the new one comes into it;
        // what's out of focus needs no sharpening.
        let soft = select(1.0, 0.0, chasm_opens) * smoothstep(0.0, 1.0, come) * pow(1.0 - gone, 2.0);
        var wcol: vec3<f32>;
        if soft > 0.01 {
            wcol = focusing(at, size, soft);
        } else {
            let e = textureSampleLevel(world, smp, at / size, 0.0).rgb;
            wcol = e;
            if scene.look.w > 0.0 {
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
                wcol = (lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0);
            }
        }

        // A shaken view smears along its travel.
        let blur = min(scene.motion.x, 12.0);
        if blur > 0.25 {
            var sum = wcol;
            for (var i = 1; i <= 4; i++) {
                let o = i32(round(blur * f32(i) / 8.0));
                sum += textureLoad(world, clamp(p + vec2(0, o), vec2(0), hi), 0).rgb
                    + textureLoad(world, clamp(p - vec2(0, o), vec2(0), hi), 0).rgb;
            }
            wcol = sum / 9.0;
        }

        let w = world_at(at);
        if scene.look.y > 0.0 {
            let shade = textureSampleLevel(cloud_shade, smp, (vec2<f32>(w.x, w.y * 2.0) - scene.shade.xy) * scene.shade.zw, 0.0);
            wcol = wcol * (shade.rgb * (255.0 / 239.0))
                + vec3<f32>(0.5, 0.55, 0.66) * (dot(wcol, vec3<f32>(0.2126, 0.7152, 0.0722)) * shade.a);
        }
        if scene.sun.w > 0.0 {
            wcol = daylight(wcol, at, size, w, t);
        }
        if sand > 0.0 {
            wcol = sandstorm(wcol, at / scene.view.z, t, sand * carried(w), smoothstep(0.35, 1.15, length(uv)));
        }
        c = wcol * veil_over.rgb + veil_add;
    }
    if has_veil {
        c = finish_veil(c, veil_over.a, at, size, t);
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
    let uv = px * scene.size.zw;
    var c = textureSampleLevel(world, smp, uv, 0.0).rgb;
    let k = unearthly();
    if k <= 0.0 {
        return vec4<f32>(c, 1.0);
    }
    let away = uv - BOTTOM;
    let dist = length(away);
    if dist > 0.16 {
        let rush = away * smoothstep(0.16, 0.75, dist) * k * 0.014;
        for (var i = 1; i < 4; i++) {
            c += textureSampleLevel(world, smp, uv - rush * f32(i) / 3.0, 0.0).rgb;
        }
        c *= 0.25;
    }
    c += textureSampleLevel(cloud_shade, smp, clamp(uv, vec2<f32>(0.002), vec2<f32>(0.998)), 0.0).rgb * k;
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
    return vec4<f32>(chasm(pos.xy * 4.0, scene.size.xy, scene.view.w), 1.0);
}

@fragment
fn fs_fill(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let dim = vec2<f32>(textureDimensions(world));
    return textureSampleLevel(world, smp, clamp(pos.xy / (4.0 * dim), 0.5 / dim, 1.0 - 0.5 / dim), 0.0);
}

/// What shines, at a quarter of the size.
@fragment
fn fs_bright(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let at = pos.xy * 4.0 * scene.size.zw;
    let texel = scene.size.zw;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2<f32>(f32(i % 2), f32(i / 2)) * 2.0 - 1.0;
        let c = textureSampleLevel(world, smp, clamp(at + o * texel, vec2<f32>(0.0), vec2<f32>(1.0)), 0.0).rgb;
        let top = max(c.r, max(c.g, c.b));
        sum += min(c * smoothstep(0.95, 1.7, top), vec3<f32>(3.0));
    }
    return vec4<f32>(sum * 0.25, 1.0);
}

const REACH: f32 = 0.62;
const STEPS: i32 = 10;

/// Shafts: each eighth-size point gets what shines between it and the bottom.
@fragment
fn fs_rays(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy * 8.0 * scene.size.zw;
    var sum = vec3<f32>(0.0);
    var weight = 1.0;
    for (var i = 0; i < STEPS; i++) {
        sum += textureSampleLevel(world, smp, mix(uv, BOTTOM, REACH * f32(i) / f32(STEPS)), 0.0).rgb * weight;
        weight *= 0.87;
    }
    return vec4<f32>(sum / f32(STEPS), 1.0);
}

/// The steps between those of `fs_rays`, and a glow round what shines, at eighth-size.
@fragment
fn fs_glow(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = pos.xy * 8.0 * scene.size.zw;
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < STEPS; i++) {
        sum += textureSampleLevel(world, smp, mix(uv, BOTTOM, REACH * f32(i) / f32(STEPS * STEPS)), 0.0).rgb;
    }
    let scale = vec2<f32>(scene.size.y * scene.size.z, 1.0) * 0.034;
    var near = vec3<f32>(0.0);
    for (var i = 0; i < 12; i++) {
        let o = VOGEL_12[i];
        let r = 0.034 * length(o);
        let at = uv + o * scale;
        near += textureSampleLevel(cloud_shade, smp, clamp(at, vec2<f32>(0.001), vec2<f32>(0.999)), 0.0).rgb * (1.0 - 24.0 * r);
    }
    return vec4<f32>(sum / f32(STEPS) * 1.15 + near * (0.9 / 12.0), 1.0);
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
        if d > 1.2 {
            return vec4<f32>(0.0);
        }
        let qp = in.painted * 0.11 + in.lit.y * vec2<f32>(7.0, 3.0) + scene.view.w * 0.02;
        let q1 = mat2x2<f32>(vec2<f32>(1.62, 1.22), vec2<f32>(-1.22, 1.62)) * qp + vec2<f32>(0.37, 0.71);
        let n = (layer(qp) - 0.5) * 0.45 + (abs(layer(q1) - 0.5) - 0.085) * 0.24;
        let thick = smoothstep(1.0, 0.25, d - n * 1.6) * in.lit.w;
        let dusty = mix(vec3<f32>(0.20, 0.125, 0.075), vec3<f32>(0.66, 0.47, 0.30), clamp(0.55 - in.painted.y * 0.35 + n * 2.0, 0.0, 1.0));
        return vec4<f32>(dusty, 1.0) * thick;
    }
    if rim < -1.5 {
        let d = length(in.painted);
        if d >= 1.0 {
            return vec4<f32>(0.0);
        }
        let hot = smoothstep(0.24, 0.06, d) * 7.0 + pow(1.0 - d, 3.0) * 0.45;
        let hue = mix(vec3<f32>(1.0, 0.36, 0.10), vec3<f32>(1.0, 0.72, 0.34), in.lit.y);
        return vec4<f32>(hue * hot * in.lit.w, 0.0);
    }
    if rim < -0.5 {
        let q = in.painted / unit * 3.0;
        let cg = crag_grad(q);
        let here = cg.x;
        let bump = cg.yz;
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

const PLACES: &str = "var<storage, read> places: array<Place>";
/// As many as WebGL surely takes.
const PLACES_WEB: &str = "var<uniform> places: array<Place, 512>";
const PLACES_USAGE: wgpu::BufferUsages = if WEB {
    wgpu::BufferUsages::UNIFORM
} else {
    wgpu::BufferUsages::STORAGE
};
const PLACES_LEAST: u64 = if WEB { 512 * 32 } else { 1 << 10 };

const SHADER: &str = r#"
struct Camera { origin: vec2<f32>, scale: vec2<f32>, options: vec4<f32> };
// Where a draw's vertices go: moved by `at`, their depth `scale` times their own from `depth` on.
struct Place { at: vec2<f32>, depth: f32, scale: f32, light: f32, feet: f32, slope: u32, more: u32 };
@group(0) @binding(0) var<uniform> cam: Camera;
// An instance's place is its index over 32; what's left over is which copy it is.
@group(0) @binding(1) var<storage, read> places: array<Place>;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(2) @binding(0) var smp: sampler;

struct Out {
    @invariant @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

fn placed(place: Place, xy: vec2<f32>, z: f32, uv: vec2<f32>, color: vec4<f32>) -> Out {
    let s = (xy - cam.origin) * cam.scale;
    let depth = clamp(z * place.scale + place.depth, 0.0, 1.0);
    return Out(vec4<f32>(s.x - 1.0, 1.0 - s.y, depth, 1.0), uv, vec4<f32>(color.rgb * place.light, color.a));
}

@vertex
fn vs(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
) -> Out {
    let place = places[instance / 32u];
    return placed(place, p.xy + place.at, p.z, uv, color);
}

@vertex
fn vs_silhouette(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
) -> Out {
    let place = places[instance / 32u];
    var o = placed(place, p.xy + place.at, p.z, uv, color);
    o.pos = vec4<f32>(o.pos.xy * cam.options.zw, 0.0, 1.0);
    o.color = color;
    return o;
}

fn shadow_patch(p: vec2<f32>, side: vec2<f32>) -> Out {
    let reach = vec2<f32>(1.0, 0.5) * cam.options.y;
    let xy = p + side * reach;
    let pos = ((xy - cam.origin) * cam.scale - 1.0) * vec2<f32>(1.0, -1.0);
    let uv = pos * cam.options.zw * vec2<f32>(0.5, -0.5) + 0.5;
    return Out(vec4<f32>(pos, 0.0, 1.0), uv, vec4<f32>(1.0));
}

@vertex
fn vs_across(@location(0) p: vec3<f32>, @location(1) side: vec2<f32>) -> Out {
    var o = shadow_patch(p.xy, side);
    o.pos = vec4<f32>(o.pos.xy * cam.options.zw, 0.0, 1.0);
    return o;
}

@vertex
fn vs_penumbra(@location(0) p: vec3<f32>, @location(1) side: vec2<f32>) -> Out {
    return shadow_patch(p.xy, side);
}

// An outline's copy of a role: eight ways round it, at one width or twice it in world pixels.
@vertex
fn vs_outline(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
) -> Out {
    let place = places[instance / 32u];
    let tap = instance % 32u;
    let a = f32(tap % 8u) * 0.7853982;
    let xy = p.xy + place.at + vec2<f32>(cos(a), sin(a)) * f32(tap / 8u + 1u) * 1.25;
    return placed(place, xy, p.z, uv, color);
}

// A shade's copy of a role: `SHADE_TAPS` of them, thickest in the middle.
@vertex
fn vs_shade(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
) -> Out {
    let place = places[instance / 32u];
    let tap = f32(instance % 32u);
    let a = tap * 2.3999632;
    let xy = p.xy + place.at + vec2<f32>(cos(a), sin(a)) * 2.6 * sqrt(-log(1.0 - (tap + 0.5) / 17.0));
    return placed(place, xy, p.z, uv, color);
}

@vertex
fn vs_reflect(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>, @builtin(instance_index) instance: u32) -> Out {
    let place = places[instance / 32u];
    let slope = place.slope;
    let rise = vec4<f32>(0.0, 64.0, -64.0, 256.0)[slope];
    let feet = place.feet + rise * uv.x;
    let height = feet - p.y - place.at.y;
    let xy = vec2<f32>(p.x + place.at.x, feet + height);
    let s = (xy - cam.origin) * cam.scale;
    // Clip the 512px stone span to its arches, excluding deck and submerged pier bases.
    let depth = select(0.0, height / 90.0, slope == 3u);
    let fade = select(1.0 - smoothstep(24.0, 235.0, abs(height)), 1.0 - depth, slope == 3u);
    return Out(vec4<f32>(s.x - 1.0, 1.0 - s.y, depth, 1.0), uv, vec4<f32>(color.rgb * place.light, color.a * fade));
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
    let f = texel(f0, dims);
    let g = texel(f0 + vec2(1.0, 0.0), dims);
    let j = texel(f0 + vec2(0.0, 1.0), dims);
    let k = texel(f0 + vec2(1.0, 1.0), dims);
    let lo4 = min(min(f, g), min(j, k));
    let hi4 = max(max(f, g), max(j, k));
    if all(hi4 - lo4 <= vec4<f32>(1e-4)) {
        if lo4.a <= 0.0 {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(lo4.rgb / lo4.a, lo4.a);
    }
    let pp = p - floor(p);
    //    b c
    //  e f g h
    //  i j k l
    //    n o
    let b = texel(f0 + vec2(0.0, -1.0), dims);
    let c = texel(f0 + vec2(1.0, -1.0), dims);
    let e = texel(f0 + vec2(-1.0, 0.0), dims);
    let h = texel(f0 + vec2(2.0, 0.0), dims);
    let i = texel(f0 + vec2(-1.0, 1.0), dims);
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

/// How much of a picture's colour is its pool's blue.
fn pool_blue(c: vec3<f32>) -> f32 {
    let s = sqrt(max(c, vec3<f32>(0.0)));
    let most = max(s.r, max(s.g, s.b));
    let span = most - min(s.r, min(s.g, s.b));
    return smoothstep(0.02, 0.10, s.b - s.g) * smoothstep(0.15, 0.35, span / max(most, 0.001));
}

fn pool_at(uv: vec2<f32>, level: f32) -> f32 {
    return pool_blue(textureSampleLevel(tex, smp, uv, level).rgb);
}

/// The slope of a small pool's waves at `g`, in ground pixels from its whirl.
fn pool_slope(g: vec2<f32>, t: f32) -> vec2<f32> {
    let q = g + 11.0 * vec2<f32>(sin(g.y * 0.031 + 0.23 * t), sin(g.x * 0.027 - 0.19 * t));
    var n = vec2<f32>(0.0);
    n += vec2<f32>(0.8, 0.6) * cos(dot(q, vec2<f32>(0.056, 0.042)) - 0.42 * t) * 0.040;
    n += vec2<f32>(-0.5, 0.87) * cos(dot(q, vec2<f32>(-0.050, 0.087)) - 0.55 * t + 1.7) * 0.040;
    n += vec2<f32>(0.3, 0.95) * cos(dot(q, vec2<f32>(0.070, 0.222)) - 0.85 * t + 3.9) * 0.025;
    // The arms that run in to the whirl, and up it.
    let away = max(length(g), 7.0);
    let out = g / away;
    let wave = whirl_phase(vec3<f32>(g, 0.0), t);
    let arm = sin(wave) + 0.45 * sin(2.0 * wave + 1.3);
    let steep = (out * (-5.5 / (away - 5.3)) + vec2<f32>(-out.y, out.x) * 3.0 / away) * away / 6.5;
    return n + steep * arm * 0.30 * exp(-away / 95.0) * smoothstep(7.0, 24.0, away);
}

/// How far the whirl's strands have turned at `q`, up from the water: in over the pool, then up.
fn whirl_phase(q: vec3<f32>, t: f32) -> f32 {
    let turn = atan2(q.y, q.x);
    let high = max(q.z, 0.0);
    let near = select(log(high + 1.6), log(70.0 / max(length(q.xy) - 5.3, 1.0)), high < 0.01);
    return 3.0 * turn + 5.5 * near + 0.085 * high - 1.9 * t + 0.5 * sin(turn + 0.31 * t);
}

/// How far `q` is outside the whirl, which spreads at its foot until it is the pool.
fn whirl(q: vec3<f32>, t: f32) -> f32 {
    let up = q.z / WHIRL_HIGH;
    let wide = (1.8 + 4.0 * (1.0 - up) + 70.0 / (q.z + 1.6)) * (1.0 - 0.75 * smoothstep(0.55, 1.0, up));
    let wave = whirl_phase(q, t);
    let strands = (cos(wave) + 0.3 * cos(2.0 * wave + 0.8)) * 0.24 * smoothstep(0.0, 9.0, q.z);
    return length(q.xy) - wide * (1.0 + strands);
}
/// The pale veins in it, like the LoveStone's, which run with its strands.
fn whirl_veins(q: vec3<f32>, t: f32) -> f32 {
    let wave = whirl_phase(q, t);
    let along = 0.06 * q.z + 0.045 * length(q.xy);
    let a = 0.5 * wave + 1.5 * sin(along * 2.1 - 0.7 * t + 0.33 * wave) + 0.6 * sin(along * 5.3 + 0.9 * t);
    let b = 0.5 * wave + 2.0 + 1.9 * sin(along * 1.4 + 0.5 * t) + 0.5 * sin(along * 7.1 - 1.1 * t);
    let fine = pow(1.0 - abs(sin(a)), 3.0) + 0.6 * pow(1.0 - abs(sin(b)), 4.0);
    return fine * (0.62 + 0.38 * sin(along * 3.1 - 0.9 * t + 0.33 * wave + 1.0));
}
/// From the water to the LoveStone's end, which draws it up.
const WHIRL_HIGH = 152.0;

// A picture with a pool painted in it: what is blue in its middle becomes dark water, which the
// stone above draws up in a whirl.
@fragment
fn fs_pool(i: Out) -> @location(0) vec4<f32> {
    let t = i.color.r;
    let base = sample(i.uv);
    let inside = smoothstep(vec2<f32>(0.12, 0.15), vec2<f32>(0.14, 0.17), i.uv)
        * (1.0 - smoothstep(vec2<f32>(0.86, 0.60), vec2<f32>(0.88, 0.62), i.uv));
    let spring = vec2<f32>(0.5, 0.478);
    let g = (i.uv - spring) * vec2<f32>(510.0, 680.0);
    // The waves wash a little up the wall.
    let wash = 0.0035 + 0.0035 * sin(1.3 * t + g.x * 0.045 + 1.2 * sin(0.5 * t - g.x * 0.021));
    let wet = max(pool_blue(base.rgb), smoothstep(0.1, 0.6, pool_at(i.uv + vec2<f32>(0.0, wash), 2.0))) * inside.x * inside.y;
    var c = base.rgb;

    // The whirl, met along the line of sight.
    let eye = vec3<f32>(0.0, 0.866, 0.5);
    let p = (i.uv - spring) * vec2<f32>(510.0, 340.0);
    let fine = max(fwidth(p.x), 0.05);
    var there = 0.0;
    var high = 0.0;
    var body = vec3<f32>(0.0);
    var n = vec3<f32>(0.0, 0.0, 1.0);
    if abs(p.x) < 48.0 && p.y > -0.866 * WHIRL_HIGH && p.y < 26.0 {
        let foot = vec3<f32>(g, 0.0);
        let first = max((14.0 - g.y) / 0.866, 0.0) + 6.0;
        let last = select(0.0, first - 46.0, g.y < -50.0);
        let stride = (first - last) / 56.0;
        var s = first;
        var least = 1e3;
        var at = first;
        for (var k = 0; k <= 56; k++) {
            s = first - f32(k) * stride;
            let gap = whirl(foot + eye * s, t);
            if gap < least {
                least = gap;
                at = s;
            }
            if gap < 0.0 { break; }
        }
        if least < 0.0 {
            var far = at;
            var near = at + stride;
            for (var k = 0; k < 6; k++) {
                let half = (near + far) * 0.5;
                if whirl(foot + eye * half, t) < 0.0 { far = half; } else { near = half; }
            }
            at = far;
        }
        there = 1.0 - saturate(least / (fine * 1.2));
        if there > 0.0 {
            let q = foot + eye * at;
            high = q.z;
            let e = 0.25;
            let here = whirl(q, t);
            n = normalize(vec3<f32>(
                whirl(q + vec3<f32>(e, 0.0, 0.0), t) - here,
                whirl(q + vec3<f32>(0.0, e, 0.0), t) - here,
                whirl(q + vec3<f32>(0.0, 0.0, e), t) - here,
            ));
            // The stone's own blues, paler toward it.
            let up = saturate(high / WHIRL_HIGH);
            let lit = saturate(dot(n, vec3<f32>(-0.57, 0.46, 0.68)));
            body = mix(vec3<f32>(0.002, 0.022, 0.105), vec3<f32>(0.003, 0.070, 0.38), pow(up, 0.8));
            body *= 0.35 + 1.15 * lit;
            body += vec3<f32>(0.09, 0.46, 0.95) * max(whirl_veins(q, t), 0.0) * (0.45 + 0.55 * lit);
            let rim = 1.0 - saturate(dot(n, eye));
            body += vec3<f32>(0.03, 0.17, 0.52) * rim * rim * 0.45;
            let shine = saturate(dot(n, normalize(vec3<f32>(-0.57, 1.33, 1.18))));
            body += vec3<f32>(0.34, 0.66, 0.95) * pow(shine, 50.0) * 0.22;
            there *= 1.0 - smoothstep(0.96, 1.0, up);
        }
    }
    // Thin enough higher up that a little of what is behind it shows.
    let raised = there * smoothstep(0.5, 13.0, high) * (1.0 - 0.12 * smoothstep(20.0, 90.0, high));

    if wet > 0.0 {
        // How far the shore is: 0 at it, 1 a good way out.
        var out = 0.0;
        var off = vec2<f32>(0.0);
        for (var k = 0; k < 8; k++) {
            let a = f32(k) * 0.7854 + 0.3;
            let d = vec2<f32>(cos(a), sin(a)) * vec2<f32>(1.0, 0.75);
            let near = pool_at(i.uv + d * 0.016, 2.0) + pool_at(i.uv + d * 0.040, 3.0);
            out += near;
            off += d * near;
        }
        out = smoothstep(0.45, 1.0, out / 16.0);

        var slope = pool_slope(g, t);
        // What comes back from the walls.
        slope += off / max(length(off), 0.3) * cos(out * 9.0 - 2.1 * t + g.x * 0.02) * (1.0 - out) * smoothstep(0.05, 0.40, out) * 0.24;
        n = normalize(mix(vec3<f32>(-slope, 1.0), n / max(n.z, 0.15) + vec3<f32>(-slope, 0.0) * (1.0 - smoothstep(1.0, 8.0, high)), there));

        // Dark as a well, with paler veils that drift deep in it.
        c = mix(vec3<f32>(0.005, 0.026, 0.066), vec3<f32>(0.001, 0.008, 0.040), out);
        let q = g * 0.021 + n.xy * 1.2;
        let veil = sin(q.x * 1.3 + 1.7 * sin(q.y * 0.9 + 0.11 * t) + 0.07 * t)
            * cos(q.y * 1.5 - 1.5 * sin(q.x * 0.8 - 0.09 * t));
        c += vec3<f32>(0.002, 0.026, 0.100) * smoothstep(-0.2, 1.0, veil) * (0.3 + 0.7 * out);

        // The bank above, mirrored.
        var bank = 0.0;
        for (var k = 1; k <= 14; k++) {
            if pool_at(i.uv - vec2<f32>(0.0, f32(k) * 0.012), 1.0) < 0.5 {
                bank = f32(k) * 0.012;
                break;
            }
        }
        if bank > 0.0 {
            var near = bank - 0.012;
            for (var k = 0; k < 4; k++) {
                let half = (near + bank) * 0.5;
                if pool_at(i.uv - vec2<f32>(0.0, half), 1.0) < 0.5 { bank = half; } else { near = half; }
            }
            let at = i.uv + n.xy * vec2<f32>(0.050, 0.030) - vec2<f32>(0.0, 2.0 * bank + 0.004);
            // Softer the farther from the bank, and smeared down as still water does.
            let soft = 2.6 + 10.0 * bank;
            let mirror = (textureSampleLevel(tex, smp, at, soft)
                + textureSampleLevel(tex, smp, at - vec2<f32>(0.0, 0.012), soft)
                + textureSampleLevel(tex, smp, at + vec2<f32>(0.0, 0.010), soft)) / 3.0;
            let seen = (1.0 - pool_blue(mirror.rgb)) * mirror.a * exp(-bank * 10.0);
            c = mix(c, mirror.rgb * vec3<f32>(0.22, 0.32, 0.52), 0.55 * seen);
        }
        // The LoveStone's light lies on it.
        let side = (g.x + n.x * 120.0) / 30.0;
        c += vec3<f32>(0.004, 0.045, 0.190) * exp(-side * side) * (0.55 + 2.2 * n.y) * (0.35 + 0.65 * out);
        // The sky on the slopes that face it.
        let f = saturate(-n.y * 2.6 - n.x * 1.3);
        c += vec3<f32>(0.07, 0.20, 0.42) * f * f * 2.4;
        // Wet shade under the bank, and a thin line where the water laps at it.
        c *= 0.45 + 0.55 * smoothstep(0.0, 0.5, out);
        let lap = smoothstep(0.02, 0.12, out) * (1.0 - smoothstep(0.12, 0.34, out));
        c += vec3<f32>(0.035, 0.075, 0.130) * lap * exp(-bank * 40.0) * step(0.001, bank) * (0.5 + 0.5 * sin(0.8 * t + g.x * 0.06 + g.y * 0.04 + n.x * 9.0));
        // The same veins that go up the whirl, in the arms that run to it.
        c += vec3<f32>(0.02, 0.15, 0.40) * max(whirl_veins(vec3<f32>(g, 0.0), t), 0.0) * exp(-length(g) / 62.0) * out;
        // Light where the water leaves the pool.
        let heart = exp(-dot(g, g) / 420.0);
        c += vec3<f32>(0.004, 0.050, 0.200) * heart;
        // The painted water's blue still on the leaves and the stone at its edge goes dark.
        let shore = smoothstep(0.02, 0.3, pool_at(i.uv, 2.0));
        let dry = vec3<f32>(base.rg, min(base.b, max(base.r, base.g * 0.7))) * (1.0 - 0.55 * shore);
        c = mix(dry, c, wet);
    }

    // Low down it is still the pool.
    c = mix(c, body, raised);
    let shown = max(base.a, raised);
    return vec4<f32>(c, shown * i.color.a);
}

struct Plant {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    // From the root, in world pixels, and how hard the wind blows there.
    @location(1) at: vec3<f32>,
    @location(2) @interpolate(flat) t: f32,
    @location(3) @interpolate(flat) seed: u32,
    @location(4) @interpolate(flat) kind: u32,
    @location(5) @interpolate(flat) size: vec3<f32>,
};

// See `Frame::plant` for what its place holds.
@vertex
fn vs_plant(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @builtin(instance_index) instance: u32,
) -> Plant {
    let place = places[instance / 32u];
    let root = vec2<f32>(place.depth, place.scale);
    let s = (p.xy - cam.origin) * cam.scale;
    let seed = bitcast<u32>(i32(root.x) * 7919 + i32(root.y));
    let size = vec3<u32>(place.more & 0xffffu, place.more >> 16u, place.slope >> 3u);
    return Plant(
        vec4<f32>(s.x - 1.0, 1.0 - s.y, 0.0, 1.0),
        uv,
        vec3<f32>(p.xy - root, p.z),
        place.feet,
        seed,
        place.slope & 7u,
        vec3<f32>(size),
    );
}

const BARE = 1u;
const WILLOW = 2u;
const PALM = 3u;
const GRASS = 4u;
const FLOWER = 5u;

// Nearly a sine of so many turns.
fn wave(turns: vec4<f32>) -> vec4<f32> {
    let x = abs(fract(turns) * 2.0 - 1.0);
    return x * x * (6.0 - 4.0 * x) - 1.0;
}

// Points `step` apart swing each on its own, about `rate` times a second, and take along what's
// between them.
fn swing(p: vec2<f32>, step: f32, rate: f32, t: f32, seed: u32) -> vec2<f32> {
    let g = p / step;
    let c = vec2<i32>(floor(g));
    let f = smoothstep(vec2<f32>(0.0), vec2<f32>(1.0), fract(g));
    let x = vec4<u32>(vec4<i32>(c.x, c.x + 1, c.x, c.x + 1));
    let y = vec4<u32>(vec4<i32>(c.y, c.y, c.y + 1, c.y + 1));
    var h = (x * 0x9E3779B9u) ^ (y * 0x85EBCA6Bu) ^ vec4<u32>(seed * 0x27D4EB2Fu);
    h = (h ^ (h >> vec4<u32>(15u))) * 0x2C1B3C6Du;
    h = (h ^ (h >> vec4<u32>(12u))) * 0x297A2D39u;
    h ^= h >> vec4<u32>(15u);
    let r = vec4<f32>(h & vec4<u32>(0xffffu)) / 65535.0;
    let q = vec4<f32>(h >> vec4<u32>(16u)) / 65535.0;
    let turns = t * rate * (0.7 + 0.6 * r);
    let across = 0.65 * wave(turns + q) + 0.35 * wave(turns * 1.71 + r * 7.0);
    let down = 0.65 * wave(turns * 1.13 + r * 5.0) + 0.35 * wave(turns * 1.57 + q * 3.0);
    let w = vec4<f32>((1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y);
    return vec2<f32>(dot(w, across), dot(w, down));
}

// How much a colour is the plant's own: its shadow is painted on the ground, black and half clear.
fn solid(c: vec4<f32>) -> f32 {
    let light = max(c.r, max(c.g, c.b)) * c.a;
    return max(smoothstep(0.5, 0.62, c.a), smoothstep(0.006, 0.02, light));
}

@fragment
fn fs_plant(i: Plant) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(tex));
    let footprint = dpdx(i.uv.x) * dims.x;
    // What's within 8 world pixels.
    let near = textureSampleLevel(tex, smp, i.uv, 3.0 + log2(dims.x / i.size.x));
    if near.a < 0.003 {
        return vec4<f32>(0.0);
    }
    let height = i.size.z;
    let side = abs(i.at.x) / height;
    let up = max(-i.at.y / height, 0.0);
    let blow = 0.13 + 0.87 * i.at.z;
    var d = vec2<f32>(0.0);
    var light = 0.0;
    if i.kind == GRASS {
        // Each blade bends from the root it fans out of.
        let fan = vec2<f32>(60.0 * i.at.x / height / (up + 0.45), 4.0 * up);
        let a = swing(fan, 24.0, 0.65, i.t, i.seed);
        let b = swing(fan, 8.0, 1.3, i.t, i.seed + 1u);
        let bend = pow(up, 1.6) * height;
        d.x = bend * (0.045 * i.at.z + blow * (0.08 * a.x + 0.025 * b.x));
        d.y = 0.25 * abs(d.x) + 0.03 * bend * blow * b.y;
        light = 0.12 * up * blow * (a.y + b.y);
    } else {
        // All of it leans, its boughs sway apart, then the twigs on them and single leaves.
        // Wood is grey next to leaves.
        let hue = sqrt(near.rgb);
        let grey = min(hue.r, min(hue.g, hue.b));
        let leafy = smoothstep(0.10, 0.32, max(hue.r, max(hue.g, hue.b)) - grey);
        let k = height / 430.0;
        let turns = 0.33 * i.t + f32(i.seed % 97u) / 97.0;
        let lean = 2.6 * i.at.z + 1.3 * blow * wave(vec4<f32>(turns)).x;
        d.x = k * lean * pow(up, 1.6);
        // How far out of the trunk it is. What's below the root is ground.
        let trunk = select(0.41, 0.0, i.kind == FLOWER);
        let out = (side + 0.75 * max(up - trunk, 0.0)) * smoothstep(-0.12, 0.04, -i.at.y / height);
        if out > 0.06 {
            let bough = blow * sqrt(k) * smoothstep(0.08, 0.62, out);
            let a = swing(i.at.xy, 105.0 * sqrt(k), 0.42 / sqrt(sqrt(k)), i.t, i.seed);
            d += bough * vec2<f32>(3.8, 2.2) * a;
            let twig = blow * smoothstep(0.06, 0.34, out);
            let b = swing(i.at.xy, 32.0, 0.8, i.t, i.seed + 1u);
            d += twig * (0.2 + 0.8 * leafy) * vec2<f32>(1.7, 1.2) * b;
            if leafy > 0.0 {
                let c = swing(i.at.xy, 9.0, 1.7, i.t, i.seed + 2u);
                d += twig * leafy * 0.5 * c;
                light = twig * leafy * (0.08 * b.y + 0.28 * smoothstep(0.0, 0.7, c.x) - 0.08);
            }
        }
        if i.kind == BARE {
            d *= 0.6;
        } else if i.kind == PALM {
            d *= 1.5;
        } else if i.kind == WILLOW {
            // Its strands hang from the crown, and the lower they are the later they swing.
            let low = smoothstep(0.85, 0.1, up);
            let e = swing(vec2<f32>(i.at.x, 0.12 * i.at.y), 15.0, 0.55, i.t - 0.5 * low, i.seed + 3u);
            d += leafy * low * (blow * vec2<f32>(6.0, 1.0) * e + vec2<f32>(3.5 * i.at.z, 0.0));
        }
    }
    let uv = i.uv - d / i.size.xy;
    // As `sample`, but `uv` jumps from pixel to pixel.
    let level = log2(footprint) - 0.5;
    var moved = vec4<f32>(0.0);
    if any(uv != saturate(uv)) {
        // Nothing comes in from past the picture's edges.
    } else if footprint > 0.75 || cam.options.x < 0.5 {
        moved = textureSampleLevel(tex, smp, uv, level);
    } else {
        moved = easu(uv, dims);
    }
    let color = moved.rgb * (1.0 + light);
    let own = solid(moved);
    if own >= 1.0 {
        return vec4<f32>(color, moved.a);
    }
    // The ground and the shadow on it stay.
    let still = textureSampleLevel(tex, smp, i.uv, level);
    let ground = (1.0 - own) * (1.0 - solid(still));
    let a = mix(moved.a, still.a, ground);
    return vec4<f32>(mix(color * moved.a, still.rgb * still.a, ground) / max(a, 1e-4), a);
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let c1 = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let s1 = sqrt(c1);
    let s2 = sqrt(s1);
    let poly = -0.0786283 + 0.8237085 * s1 + 0.3065177 * s2 - 0.0520507 * c1;
    return select(poly, c1 * 12.92, c1 <= vec3<f32>(0.0031308));
}

fn to_linear_hi(x: vec3<f32>) -> vec3<f32> {
    return 0.0009658 + x * (0.0308499 + x * (0.5416781 + x * (0.5702651 - 0.1462300 * x)));
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let x = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    return select(to_linear_hi(x), x * (1.0 / 12.92), x <= vec3<f32>(0.04045));
}

// A D3DBLEND factor for source `s` with alpha `a` over `d`, on a target with no alpha.
fn d3d_factor(blend: i32, s: vec3<f32>, a: f32, d: f32) -> vec3<f32> {
    switch blend {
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
fn raw_over(s: vec3<f32>, a: f32, asb: i32, adb: i32, fade: f32, d: f32) -> vec3<f32> {
    let r = s * d3d_factor(asb, s, a, d) + d * d3d_factor(adb, s, a, d);
    return to_linear(mix(vec3<f32>(d), clamp(r, vec3<f32>(0.0), vec3<f32>(1.0)), fade));
}

const RAW_GREY: vec3<f32> = vec3<f32>(0.25, 0.4, 0.7);
// `to_linear_hi(RAW_GREY)`: matching these makes zero-alpha / zero-colour inputs exact no-ops.
const RAW_UNDER: vec3<f32> = vec3<f32>(0.05087235, 0.13272775, 0.44847413);
const RAW_INV_SPAN: f32 = 1.0 / (0.44847413 - 0.05087235);
const RAW_SUM_UNDER: f32 = 0.05087235 + 0.13272775 + 0.44847413;

// The target only adds a colour to what's under it times a factor, so both are fitted to the
// original's result over grey ground, dark to bright. Where the original brightens faster than
// that allows, as when adding, they fit its middle.
struct Raw { add: vec3<f32>, keep: vec3<f32> };

fn raw_fit(y0: vec3<f32>, y1: vec3<f32>, y2: vec3<f32>, per_channel: bool) -> Raw {
    var keep = clamp((y2 - y0) * RAW_INV_SPAN, vec3<f32>(0.0), vec3<f32>(1.0));
    if !per_channel {
        keep = vec3<f32>(min(keep.r, min(keep.g, keep.b)));
    }
    let add = (y0 + y1 + y2 - keep * RAW_SUM_UNDER) * (1.0 / 3.0);
    return Raw(clamp(add, vec3<f32>(0.0), vec3<f32>(1.0)), keep);
}

// At a blue below 0 its light takes the colour `lit_in` packed there, and its white a little.
fn raw_texel(i: Out) -> vec4<f32> {
    let c = textureSampleBias(tex, smp, i.uv, -0.5);
    if i.color.b >= 0.0 {
        return c;
    }
    let n = u32(round(-i.color.b)) - 1u;
    let tint = vec3<f32>(vec3<u32>(n >> 10u, n >> 5u, n) & vec3<u32>(31u)) / 31.0;
    let low = min(c.r, min(c.g, c.b));
    let high = max(c.r, max(c.g, c.b));
    return vec4<f32>(tint * high + (1.0 - tint) * low * 0.35, c.a);
}

fn raw(i: Out, per_channel: bool) -> Raw {
    let c = raw_texel(i);
    let asb = i32(round(i.color.r));
    let adb = i32(round(i.color.g));
    let s = to_srgb(c.rgb);
    let y0 = raw_over(s, c.a, asb, adb, i.color.a, RAW_GREY.x);
    let y1 = raw_over(s, c.a, asb, adb, i.color.a, RAW_GREY.y);
    let y2 = raw_over(s, c.a, asb, adb, i.color.a, RAW_GREY.z);
    return raw_fit(y0, y1, y2, per_channel);
}

fn raw_alpha(i: Out, per_channel: bool) -> Raw {
    let c = raw_texel(i);
    let k = c.a * i.color.a;
    let inv_k = 1.0 - k;
    let sa = to_srgb(c.rgb) * k;
    let y0 = to_linear(sa + vec3<f32>(RAW_GREY.x * inv_k));
    let y1 = to_linear(sa + vec3<f32>(RAW_GREY.y * inv_k));
    let y2 = to_linear(sa + vec3<f32>(RAW_GREY.z * inv_k));
    return raw_fit(y0, y1, y2, per_channel);
}

fn raw_add(i: Out, per_channel: bool) -> Raw {
    let c = raw_texel(i);
    let sa = to_srgb(c.rgb) * c.a;
    let fade = i.color.a;
    let y0 = to_linear_hi(vec3<f32>(RAW_GREY.x) + min(sa, vec3<f32>(1.0 - RAW_GREY.x)) * fade);
    let y1 = to_linear_hi(vec3<f32>(RAW_GREY.y) + min(sa, vec3<f32>(1.0 - RAW_GREY.y)) * fade);
    let y2 = to_linear_hi(vec3<f32>(RAW_GREY.z) + min(sa, vec3<f32>(1.0 - RAW_GREY.z)) * fade);
    return raw_fit(y0, y1, y2, per_channel);
}

// Without a second colour output, one factor serves all channels: the least of theirs.
@fragment
fn fs_raw(i: Out) -> @location(0) vec4<f32> {
    let f = raw(i, false);
    return vec4<f32>(f.add, 1.0 - f.keep.r);
}

@fragment
fn fs_raw_alpha(i: Out) -> @location(0) vec4<f32> {
    let f = raw_alpha(i, false);
    return vec4<f32>(f.add, 1.0 - f.keep.r);
}

@fragment
fn fs_raw_add(i: Out) -> @location(0) vec4<f32> {
    let f = raw_add(i, false);
    return vec4<f32>(f.add, 1.0 - f.keep.r);
}

@fragment
fn fs_soft(i: Out) -> @location(0) vec4<f32> {
    return textureSample(tex, smp, i.uv) * i.color;
}

struct SmearOut {
    @invariant @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) smear: vec2<f32>,
    @location(3) @interpolate(flat) mode: u32,
};

@vertex
fn vs_smear(
    @location(0) p: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @builtin(instance_index) instance: u32,
) -> SmearOut {
    let place = places[instance / 32u];
    let s = (p.xy + place.at - cam.origin) * cam.scale;
    return SmearOut(
        vec4<f32>(s.x - 1.0, 1.0 - s.y, 0.0, 1.0),
        uv,
        color,
        vec2<f32>(place.depth, place.feet),
        place.slope,
    );
}

@fragment
fn fs_smear(i: SmearOut) -> @location(0) vec4<f32> {
    if i.mode == 1u {
        // 5-tap screen-space directional blur clamped to the 4×4 atlas cell, bridging wide stamp steps.
        let duv = dpdx(i.uv) * i.smear.x + dpdy(i.uv) * i.smear.y;
        let step_uv = duv / max(1.0, length(duv) / 0.18);
        let cell = floor(i.uv * 4.0) * 0.25;
        let lo = cell + 0.001;
        let hi = cell + 0.249;
        var sum = vec4<f32>(0.0);
        for (var n = 0; n < 5; n++) {
            let t = (f32(n) + 0.5) / 5.0 - 0.5;
            let uv = i.uv + step_uv * t;
            let c = textureSampleLevel(tex, smp, clamp(uv, lo, hi), 0.0);
            let a = c.a * select(0.0, 1.0, all(uv >= cell) && all(uv <= cell + 0.25));
            sum += vec4<f32>(c.rgb * a, a);
        }
        return (sum * 0.2) * vec4<f32>(i.color.rgb * i.color.a, i.color.a);
    }
    // 7-tap directional motion blur along `i.smear`; V outside [0, 1] is transparent so the
    // dragon's crest and belly edges blur cleanly in a single pass instead of 14 full-screen draws.
    var sum = vec4<f32>(0.0);
    for (var n = 0; n < 7; n++) {
        let t = (f32(n) + 0.5) / 7.0 - 0.5;
        let uv = i.uv + i.smear * t;
        let c = textureSampleLevel(tex, smp, uv, 0.0);
        let a = c.a * select(0.0, 1.0, uv.y >= 0.0 && uv.y <= 1.0);
        sum += vec4<f32>(c.rgb * a, a);
    }
    return (sum * (1.0 / 7.0)) * vec4<f32>(i.color.rgb * i.color.a, i.color.a);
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

// The original takes 0.35 off display values, here in linear light.
fn shade(coverage: f32) -> vec4<f32> {
    return vec4<f32>(0.0, 0.0, 0.0, 1.0 - pow(0.65, 2.2 * saturate(coverage)));
}

@fragment
fn fs_shadow(i: Out) -> @location(0) vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.1) { discard; }
    return shade(i.color.a);
}

// Cumulative coverage up to four heights. Max blending keeps the lowest
// caster at each sample, even where a foot, a cloak and a weapon overlap.
@fragment
fn fs_silhouette(i: Out) -> @location(0) vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.1) { discard; }
    return i.color.a * saturate(vec4<f32>(1.0, 2.0, 3.0, 4.0) - i.color.r * 3.0);
}

// Each band gets its own Gaussian. The ground is seen at half height.
fn shadow_blur(uv: vec2<f32>, axis: vec2<f32>, across: bool) -> vec4<f32> {
    let size = vec2<f32>(textureDimensions(tex));
    let radius = dot(axis, cam.options.y * cam.scale * cam.options.zw * size * vec2<f32>(0.5, 0.25));
    let sigma = max(vec4<f32>(0.06, 0.18, 0.30, 0.42) * radius, vec4<f32>(0.01));
    let falloff = -0.5 / (sigma * sigma);
    let step = axis / size;
    var sum = textureSampleLevel(tex, smp, uv, 0.0);
    if across { sum -= vec4<f32>(0.0, sum.rgb); }
    var total = vec4<f32>(1.0);
    for (var k = 1; k <= i32(ceil(radius)); k++) {
        let w = exp(falloff * f32(k*k));
        let offset = step * f32(k);
        var c = textureSampleLevel(tex, smp, uv + offset, 0.0)
              + textureSampleLevel(tex, smp, uv - offset, 0.0);
        if across { c -= vec4<f32>(0.0, c.rgb); }
        sum += w * c;
        total += 2.0 * w;
    }
    return sum / total;
}

@fragment
fn fs_across(i: Out) -> @location(0) vec4<f32> {
    return shadow_blur(i.uv, vec2<f32>(1.0, 0.0), true);
}

@fragment
fn fs_penumbra(i: Out) -> @location(0) vec4<f32> {
    let bands = shadow_blur(i.uv, vec2<f32>(0.0, 1.0), false);
    return shade(dot(bands, vec4<f32>(1.0)));
}

// Alpha to coverage, with the cut-out at 0.1 sharpened to about a pixel wide.
@fragment
fn fs_opaque(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    let a = (c.a - 0.1) / max(fwidth(c.a), 1e-4) + 0.5;
    if (a <= 0.0) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, clamp(a, 0.0, 1.0));
}

// Sixteen overlapping copies at this alpha make a firm rim that fades at its edge. The power
// makes them together about as see-through as the role is.
fn outline(i: Out, rgb: vec3<f32>) -> vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.1) { discard; }
    return vec4<f32>(rgb, 0.3 * pow(saturate(i.color.a), 1.5));
}

@fragment
fn fs_outline_foe(i: Out) -> @location(0) vec4<f32> {
    return outline(i, vec3<f32>(0.80, 0.05, 0.04));
}

@fragment
fn fs_outline_friend(i: Out) -> @location(0) vec4<f32> {
    return outline(i, vec3<f32>(0.06, 0.36, 1.0));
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

// One of a shade's copies: what it wears still shows, dimly, in a cold violet.
@fragment
fn fs_shade(i: Out) -> @location(0) vec4<f32> {
    let c = textureSampleBias(tex, smp, i.uv, 2.0);
    if (c.a < 0.1) { discard; }
    let lit = c.rgb * i.color.rgb;
    let gray = dot(lit, vec3<f32>(0.3, 0.6, 0.1));
    let rgb = vec3<f32>(0.004, 0.003, 0.010) + mix(vec3<f32>(gray), lit, 0.5) * vec3<f32>(0.20, 0.17, 0.30);
    return vec4<f32>(rgb, 1.0 - pow(1.0 - saturate(i.color.a), 1.0 / 16.0));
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
fn fs_orb_shield(i: Out) -> @location(0) vec4<f32> {
    let p = i.uv;
    let d = length(p);
    let t = i.color.g;
    let glow = min(i.color.b, 1.0);
    let flash = max(i.color.b - 1.0, 0.0);

    // Two sheets of the skill's water run up the globe, the far one bending the near one.
    let s = sqrt(max(1.0 - p.y * p.y, 0.0001));
    let globe = vec2<f32>(asin(clamp(p.x / s, -1.0, 1.0)), asin(clamp(p.y, -1.0, 1.0)));
    let far = textureSample(tex, smp, globe * vec2<f32>(0.36, 0.34) + vec2<f32>(-t * 0.021, t * 0.050));
    let bend = (far.a - 0.4) * 0.10;
    let near = textureSample(tex, smp, globe * vec2<f32>(0.52, 0.50) + vec2<f32>(t * 0.017, t * 0.105) + bend);

    // How far inside the crescent, from its inner edge, a meridian of the globe.
    let k = 1.0 - i.color.r;
    let lean = k * p.y / s;
    let inside = (p.x - k * s) / sqrt(1.0 + lean * lean) + (near.a - 0.4) * 0.025;
    let body = smoothstep(-0.012, 0.012, inside);

    let web = smoothstep(0.35, 0.95, near.a * 0.75 + far.a * 0.40);
    var col = mix(vec3<f32>(0.001, 0.022, 0.10), vec3<f32>(0.004, 0.20, 0.50), smoothstep(0.1, 0.7, far.a));
    col += near.rgb * vec3<f32>(0.4, 1.25, 0.9) * near.a * 0.75;
    col += vec3<f32>(0.30, 0.86, 1.0) * web * web;
    // Lit from within along the glass, which darkens where it turns under the brass.
    col *= 0.75 + 0.55 * smoothstep(0.55, 0.88, d) - 0.55 * smoothstep(0.88, 1.0, d);

    // Its edge burns, and lights the liquid beside it.
    let tips = smoothstep(1.0, 0.84, abs(p.y));
    let edge = min(exp(-abs(inside) / 0.022) * tips * (0.65 + 0.6 * near.a), 1.0);
    col = mix(col, vec3<f32>(0.55, 0.96, 1.0), edge * 0.9);
    col += vec3<f32>(0.40, 0.85, 1.0) * flash * (0.10 + 0.9 * web);
    let spill = exp(-max(-inside, 0.0) / 0.085) * tips * (0.34 + 0.4 * flash);
    let solid = max(body, edge);
    let a = max(solid, spill);
    col = mix(vec3<f32>(0.02, 0.50, 0.95), col, solid / max(a, 0.001));
    let aa = max(fwidth(d), 0.012);
    let mask = 1.0 - smoothstep(1.0 - aa, 1.0 + aa, d);
    return vec4<f32>(col, a * mask * glow);
}

// A glass tube of the orbs' liquid, lying down. `uv` is in halves of its height: along it, and -1
// to 1 across. Red is how full it is, green what it drains from, blue a thousand for each fluid
// and the tube's length, alpha the seconds.
@fragment
fn fs_tube(i: Out) -> @location(0) vec4<f32> {
    let kind = i32(floor(i.color.b / 1000.0));
    let long = i.color.b - f32(kind) * 1000.0;
    let t = i.color.a;
    let p = i.uv;
    let end = i.color.r * long;
    let trail = max(i.color.g, i.color.r) * long;
    var deep = vec3<f32>(0.022, 0.001, 0.002);
    var body = vec3<f32>(0.44, 0.006, 0.006);
    var glow = vec3<f32>(1.0, 0.13, 0.03);
    if kind == 1 {
        deep = vec3<f32>(0.002, 0.008, 0.050);
        body = vec3<f32>(0.010, 0.10, 0.56);
        glow = vec3<f32>(0.10, 0.56, 1.0);
    } else if kind == 2 {
        deep = vec3<f32>(0.03, 0.10, 0.16);
        body = vec3<f32>(0.16, 0.42, 0.58);
        glow = vec3<f32>(0.62, 0.90, 1.0);
    }

    let lens = sqrt(max(1.0 - p.y * p.y * 0.96, 0.0));
    let n = vec3<f32>(0.0, p.y, lens);
    let lit = max(dot(n, normalize(vec3<f32>(0.0, -0.62, 0.78))), 0.0);
    // The glass is darker where the frame holds it.
    let held = 0.45 + 0.55 * smoothstep(0.0, 3.5, min(p.x, long - p.x));

    var col = vec3<f32>(0.010, 0.009, 0.011) * (0.7 + 1.6 * max(p.y, 0.0));
    let aa = max(fwidth(p.x) * 0.7, 0.02);
    let bulge = 0.45 * (1.0 - lens);

    let lost = smoothstep(-aa, aa, trail - bulge - p.x);
    col = mix(col, vec3<f32>(0.80, 0.42, 0.14) * (0.25 + 0.85 * lit), lost * 0.8);

    let wet = smoothstep(-aa, aa, end - bulge - p.x);
    if wet > 0.0 {
        let q = vec2<f32>(p.x * 0.34, p.y * 0.62 * (0.8 + 0.2 * lens)) + f32(kind) * 7.3;
        let bend = vec2<f32>(
            orb_fbm(q + vec2<f32>(-t * 0.10, t * 0.13)),
            orb_fbm(q * 1.2 + vec2<f32>(4.1 + t * 0.08, 2.9)),
        );
        let swirl = orb_fbm(q * 1.5 + (bend - 0.5) * 2.6 + vec2<f32>(-t * 0.16, 0.0));
        let wisps = smoothstep(0.24, 0.66, swirl);
        var liquid = mix(deep, body, clamp((0.06 + 0.94 * pow(lit, 1.6)) * (0.18 + 0.95 * wisps), 0.0, 1.0));
        // Light through the top gathers along the foot.
        let gathered = exp(-pow((p.y - 0.52) / 0.30, 2.0)) * (0.25 + 0.75 * wisps);
        liquid = mix(liquid, glow, clamp(gathered * 0.16 + pow(lit, 8.0) * 0.10 * wisps, 0.0, 1.0));
        // Its edge catches the light.
        let lip = exp(-pow((p.x - end + bulge + 0.25) / 0.30, 2.0)) * step(0.5, long - end);
        liquid += glow * lip * 0.35 * lens;
        col = mix(col, liquid, wet);
    }
    col *= held * (1.0 - 0.45 * pow(abs(p.y), 4.0));
    // The glass over it all.
    let shine = exp(-pow((p.y + 0.56) / 0.17, 2.0));
    let along = 0.55 + 0.45 * orb_noise(vec2<f32>(p.x * 0.22, 3.0));
    col += vec3<f32>(1.0, 0.93, 0.86) * shine * along * held * (0.022 + 0.030 * wet);
    return vec4<f32>(col, 1.0);
}

@fragment
fn fs_xp_liquid(i: Out) -> @location(0) vec4<f32> {
    let p = i.uv;
    let end = i.color.r;
    let t = i.color.b;
    let hue = vec3<f32>(0.84, 0.40, 0.062);

    // Light refracts along the tube and pools at the curved leading edge.
    let lens = sqrt(max(1.0 - p.y * p.y, 0.0));
    let edge = end - p.x - min(end * 0.24, 2.6) * (1.0 - lens);
    let aa = max(fwidth(p.x) * 0.6, 0.5);
    let wall = 1.0 - smoothstep(0.63, 1.0, abs(p.y));
    let body = smoothstep(-aa, aa, edge) * wall;
    let q = vec2<f32>(p.x * 0.006, p.y * 0.14);
    let current = orb_fbm(q * 0.72 + vec2<f32>(3.7 - t * 0.035, t * 0.055));
    let flow = orb_fbm(q + vec2<f32>(t * -0.065, current * 0.85 - t * 0.045));
    let glints = smoothstep(0.23, 0.78, mix(flow, current, 0.32));
    let reflection_y = (p.y + 0.40 + (current - 0.5) * 0.24) / 0.34;
    let reflection = exp(-reflection_y * reflection_y);
    let meniscus = exp(-abs(edge) * 0.37);
    let glow = (0.14 + 0.025 * sin(t * 1.4))
        * smoothstep(0.0, 12.0, end) * exp(-abs(edge) * 0.075);
    let light = 0.22 + 0.39 * lens + 0.42 * glints + glow;
    var lit = hue * (light + 0.27 * reflection) + vec3<f32>(1.0, 0.92, 0.73)
        * (reflection * (0.10 + 0.22 * glints) + meniscus * 0.44 + glow * lens);
    let spill = (1.0 - body) * (1.0 - smoothstep(0.0, 15.0, abs(edge))) * wall * (0.18 + glow);
    let alpha = body + spill;
    // The brass casts a shadow at the fixed ends, independent of the moving fill.
    let rim = min(p.x, i.color.g - p.x);
    let shadow = 0.82 * exp(-rim / 9.0);
    let light_sum = lit * body + hue * spill;
    return vec4<f32>(light_sum * (1.0 - shadow) / max(alpha, 0.001), alpha);
}

/// Which way the water slides at `p`: streams from several sides that join, part and turn.
fn water_way(p: vec2<f32>, t: f32) -> vec2<f32> {
    let a = vec2<f32>(4.1, 2.3) * p + vec2<f32>(0.11, -0.07) * t;
    let b = vec2<f32>(-2.7, 3.9) * p + vec2<f32>(-0.06, 0.09) * t + 2.1;
    let c = vec2<f32>(6.3, -5.2) * p.yx + vec2<f32>(0.05, 0.08) * t + 4.4;
    return 0.5 * vec2<f32>(
        sin(a.x + a.y) + 0.8 * cos(b.x - b.y) + 0.6 * sin(c.x),
        cos(a.x - a.y) - 0.8 * sin(b.x + b.y) + 0.6 * cos(c.y),
    );
}

/// The painted water. Its picture's edges don't quite meet, so another part of it covers them.
fn water_paint(p: vec2<f32>) -> vec4<f32> {
    let to_edge = abs(fract(p) - 0.5);
    let over = smoothstep(0.34, 0.48, max(to_edge.x, to_edge.y));
    let here = textureSampleBias(tex, smp, p, -0.5);
    return mix(here, textureSampleBias(tex, smp, p + vec2<f32>(0.47, 0.53), -0.5), over);
}

/// The painted water, each place of it sliding its own `way`: two copies take turns, each
/// starting over while only the other shows, and not everywhere at once. What two together lose in
/// contrast is given back.
fn water_sheet(p: vec2<f32>, way: vec2<f32>, turns: f32) -> vec4<f32> {
    let turn = turns + 0.15 * sin(p.x * 7.0 + p.y * 4.0) + 0.15 * cos(p.y * 8.0 - p.x * 5.0);
    let u = fract(turn);
    let v = fract(turn + 0.5);
    let one = water_paint(p - way * (u - 0.5));
    let two = water_paint(p + vec2<f32>(0.37, 0.61) - way * (v - 0.5));
    let w = smoothstep(0.1, 0.9, abs(2.0 * u - 1.0));
    let mean = vec4<f32>(0.01, 0.13, 0.75, 0.4);
    let back = inverseSqrt(w * w + (1.0 - w) * (1.0 - w));
    return max(mean + (mix(one, two, w) - mean) * back, vec4<f32>(0.0));
}

// A body of water that stands in the air and turns: the LoveStone. `uv` and blue are the place in
// it, across, down from -1 to 1 and through, red and green the way it faces on the screen to the
// right and down, alpha the seconds.
@fragment
fn fs_water(i: Out) -> @location(0) vec4<f32> {
    let t = i.color.a - 1.0;
    let side = i.color.rg * 2.0 - 1.0;
    let face = vec3<f32>(side, sqrt(max(1.0 - dot(side, side), 0.0)));
    let p = vec3<f32>(i.uv, i.color.b * 2.0 - 1.0);

    // The far side, seen through it, by where this is on the screen: it turns in 24 seconds, as
    // `online::LOVE_STONE_TURN_MS` says. By the way it faces, the model's edges would show.
    let angle = t * 6.2831853 / 24.0;
    let far_at = vec2<f32>(-0.75 * (p.x * cos(angle) - p.z * sin(angle)), 0.8 * p.y);
    let far = water_sheet(
        mat2x2<f32>(0.34, 0.47, -0.47, 0.34) * far_at, water_way(far_at + 3.7, -t) * 0.16, t * 0.10);
    // The near one turns with it: painted from two sides that melt into one another.
    let turn = mat2x2<f32>(0.52, -0.30, 0.30, 0.52);
    let bend = (far.a - 0.4) * 0.06;
    let front = water_sheet(turn * p.xy + bend, water_way(p.xy, t) * 0.20, t * 0.13 + 0.3);
    let flank = water_sheet(turn * p.zy + bend + 0.43, water_way(p.zy + 1.9, t) * 0.20, t * 0.13);
    let near = mix(front, flank, smoothstep(0.3, 0.7, p.x * p.x / max(p.x * p.x + p.z * p.z, 0.0001)));

    // As in the orbs, light from the upper left gathers at the lower right.
    let ndl = max(dot(face, vec3<f32>(-0.46, -0.58, 0.67)), 0.0);
    let gathered = pow(saturate(0.25 + 0.75 * side.x + 0.55 * side.y), 2.0) * (1.0 - 0.5 * face.z);
    let web = smoothstep(0.35, 0.95, near.a * 0.75 + far.a * 0.40);
    var c = mix(vec3<f32>(0.002, 0.030, 0.22), vec3<f32>(0.006, 0.20, 0.72), smoothstep(0.1, 0.7, far.a));
    c += near.rgb * vec3<f32>(0.4, 1.1, 0.9) * near.a * 0.8;
    c += vec3<f32>(0.34, 0.80, 1.0) * web * web;
    c *= 0.45 + 0.75 * ndl + 0.75 * gathered;
    return vec4<f32>(c, 1.0);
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

@fragment
fn fs_raw_alpha_dual(i: Out) -> RawOut {
    let f = raw_alpha(i, true);
    return RawOut(vec4<f32>(f.add, 1.0 - dot(f.keep, vec3<f32>(1.0 / 3.0))), vec4<f32>(f.keep, 0.0));
}

@fragment
fn fs_raw_add_dual(i: Out) -> RawOut {
    let f = raw_add(i, true);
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
        let (rgba, blocks) = enrich_water_mask((w as u32, h as u32), &raw);
        assert_eq!((blocks.across, blocks.down), (8, 8));
        assert_eq!(rgba[(4 * w + 4) * 4 + 3], 255);
        assert_eq!(rgba[(6 * w + 6) * 4 + 3], 0);
        // Top-left boundary cell wraps onto dry bottom-right edge and must keep north-bank flag.
        assert_eq!(rgba[2], 255);
        // Deep open water away from both shores and wrapped edges clears the north-bank flag.
        assert_eq!(rgba[(22 * w + 22) * 4 + 2], 0);
        assert!(blocks.wet[0]);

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
        let (_, blocks) = enrich_water_mask(size, &raw);
        let viewport = (1280, 720);
        let mut verts = Vec::new();

        // Dry viewport far from (21, 21).
        let dry_cam = Camera {
            origin: Vec2::new(0.0, 0.0),
            scale: 1.0,
        };
        water_block_quads(&blocks, &dry_cam, viewport, &mut verts);
        assert!(verts.is_empty());

        // Camera centered on cell (21, 21): wx = 32*64 = 2048, wy = 16 + 42*16 = 688.
        let wet_cam = Camera {
            origin: Vec2::new(2048.0 - 640.0, 688.0 - 360.0),
            scale: 1.0,
        };
        water_block_quads(&blocks, &wet_cam, viewport, &mut verts);
        assert_eq!(verts.len(), 6);
        raw[idx] = 0;
        raw[((20 * size.0 + 20) * 2) as usize] = 255;
        let (_, blocks) = enrich_water_mask(size, &raw);
        water_block_quads(&blocks, &wet_cam, viewport, &mut verts);
        // The filter reaches four blocks. Both rows share the same edge vertices.
        assert_eq!(verts.len(), 24);
        assert_eq!(verts[5], verts[12]);
        assert_eq!(verts[2], verts[13]);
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
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    /// A renderer with no files to read, where a GPU is at hand.
    fn gfx(name: &str) -> Option<Gfx> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let (device, queue) = device(&adapter).unwrap();
        let root = std::env::temp_dir().join(format!("fetih-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["c3.wdf", "data.wdf"] {
            let empty = [*b"PFDW", 0u32.to_le_bytes(), 12u32.to_le_bytes()].concat();
            std::fs::write(root.join(name), empty).unwrap();
        }
        let vfs = Vfs::open(&root).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        Some(Gfx::new(device, queue, Arc::new(vfs)))
    }

    #[test]
    fn soft_shadows_have_one_smooth_edge_and_stay_on_ground() {
        let Some(mut gfx) = gfx("shadows") else {
            return;
        };
        let mut frame = Frame::default();
        let rect = |x, y, w, h| corners(Vec2::new(x, y), Vec2::new(w, h));
        frame.quad("white", Vec2::ZERO, Vec2::new(96., 64.), WHOLE, [1.; 4]);
        frame.end_ground();
        let ground = tinted(rect(0., 0., 80., 64.), WHOLE, [1.; 4]);
        frame.soft("white", Soft::Ground, &ground);
        // Twice in the same place must give the same darkness.
        for (y, height) in [(8., 0.), (36., 1.), (36., 1.)] {
            let mesh = &mut frame.role;
            mesh.vertices
                .extend(tinted(rect(24., y, 64., 20.), WHOLE, [height; 4]));
            mesh.indices.extend([0, 1, 2, 0, 2, 3]);
            mesh.close("white", 0, true, true);
            mesh.shadow_bounds = Some((Vec2::new(24., y), Vec2::new(88., y + 20.)));
            frame.take_role(0.);
        }
        let camera = Camera {
            origin: Vec2::ZERO,
            scale: 3.,
        };
        let mut edge = |softness| {
            gfx.look.soft_shadows = softness;
            let img = gfx.screenshot((288, 192), &[(&camera, &frame)]).unwrap();
            let pixel = |x, y| img.get_pixel(x, y)[0];
            assert_eq!(pixel(246, 138), 255);
            assert!((162..=170).contains(&pixel(150, 138)));
            if softness >= 0.6 {
                for x in 32..112 {
                    let step = i16::from(pixel(x, 138)) - i16::from(pixel(x + 1, 138));
                    assert!((-1..=7).contains(&step), "edge at {x} stepped by {step}");
                }
            }
            let width = |y| {
                (32..112)
                    .filter(|&x| (172..250).contains(&pixel(x, y)))
                    .count()
            };
            (width(54), width(138))
        };
        assert_eq!(edge(0.), (0, 0));
        let (feet, head) = edge(0.6);
        assert!(feet < head && head > 14);
        assert!(edge(1.).1 > head);
    }

    #[test]
    fn a_window_waits_for_its_pictures_then_stays() {
        let Some(mut gfx) = gfx("window") else {
            return;
        };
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
        let Some(mut gfx) = gfx("raw") else {
            return;
        };
        let dual = gfx
            .device
            .features()
            .contains(wgpu::Features::DUAL_SOURCE_BLENDING);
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
