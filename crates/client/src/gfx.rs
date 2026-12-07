use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use bytemuck::{Pod, Zeroable};
use glam::Vec2;
use tq::Vfs;
use wgpu::util::DeviceExt;

pub const COLOR: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8UnormSrgb;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24PlusStencil8;
const SAMPLES: u32 = 4;
/// Each role gets 1/BANDS of the depth range; more bands leave hair fighting the scalp.
const BANDS: f32 = 256.0;

fn role_depth(layer: u32, view_y: f32) -> f32 {
    let depth = ((view_y + 500.0) / 1000.0).clamp(0.0, 1.0);
    1.0 - (layer as f32 + 1.0 - depth) / BANDS
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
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
    Sprite,
    Shadow,
    Opaque,
    Alpha,
    EffectAlpha,
    EffectAdd,
}

struct Draw {
    kind: Kind,
    texture: String,
    first: u32,
    count: u32,
}

/// One frame's geometry, back to front.
#[derive(Default)]
pub struct Frame {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    draws: Vec<Draw>,
    layer: u32,
    pub role_vertices: Vec<Vertex>,
    pub role_indices: Vec<u32>,
    pub role_batches: Vec<Batch>,
}

impl Frame {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
        self.draws.clear();
        self.layer = 0;
    }

    pub fn sprite(&mut self, texture: &str, pos: Vec2, size: Vec2) {
        self.quad(texture, pos, size, [0.0, 0.0, 1.0, 1.0], [1.0; 4]);
    }

    /// A tinted rectangle showing the texture between `uv` (u0, v0, u1, v1).
    pub fn quad(&mut self, texture: &str, pos: Vec2, size: Vec2, uv: [f32; 4], color: [f32; 4]) {
        let corners = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        self.quad_points(texture, corners.map(|p| pos + size * p), uv, color);
    }

    pub(crate) fn diamond(&mut self, center: Vec2, half: Vec2, color: [f32; 4]) {
        let points = [Vec2::NEG_Y, Vec2::X, Vec2::Y, Vec2::NEG_X].map(|p| center + half * p);
        self.quad_points("white", points, [0.0, 0.0, 1.0, 1.0], color);
    }

    fn quad_points(&mut self, texture: &str, points: [Vec2; 4], uv: [f32; 4], color: [f32; 4]) {
        let base = self.vertices.len() as u32;
        for (p, (x, y)) in points.into_iter().zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]) {
            self.vertices.push(Vertex {
                pos: [p.x, p.y, 0.0],
                uv: [
                    uv[0] + (uv[2] - uv[0]) * x,
                    uv[1] + (uv[3] - uv[1]) * y,
                ],
                color,
            });
        }
        let first = self.indices.len() as u32;
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        if let Some(last) = self.draws.last_mut()
            && last.kind == Kind::Sprite
            && last.texture == texture
            && last.first + last.count == first
        {
            last.count += 6;
            return;
        }
        self.draws.push(Draw {
            kind: Kind::Sprite,
            texture: texture.to_string(),
            first,
            count: 6,
        });
    }

    /// Attached effects share the role's depth band. Standalone effects use painter's order.
    pub fn effect(
        &mut self,
        texture: &str,
        additive: bool,
        role_layer: Option<u32>,
        verts: &[Vertex],
        tris: &[u32],
    ) {
        if tris.is_empty() {
            return;
        }
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        self.vertices.extend(verts.iter().copied().map(|mut v| {
            v.pos[2] = role_layer.map_or(0.0, |layer| role_depth(layer, v.pos[2]));
            v
        }));
        self.indices.extend(tris.iter().map(|&i| base + i));
        self.draws.push(Draw {
            kind: if additive {
                Kind::EffectAdd
            } else {
                Kind::EffectAlpha
            },
            texture: texture.to_string(),
            first,
            count: tris.len() as u32,
        });
    }

    /// Moves the role geometry built into `role_*` into the frame, in its own depth band.
    pub fn take_role(&mut self) -> u32 {
        let layer = self.layer;
        self.layer += 1;
        let base = self.vertices.len() as u32;
        let first = self.indices.len() as u32;
        self.vertices
            .extend(self.role_vertices.drain(..).map(|mut v| {
                v.pos[2] = role_depth(layer, v.pos[2]);
                v
            }));
        self.indices
            .extend(self.role_indices.drain(..).map(|i| i + base));
        let batches = std::mem::take(&mut self.role_batches);
        for pass in [Kind::Shadow, Kind::Opaque, Kind::Alpha] {
            for b in &batches {
                let (start, count) = match pass {
                    Kind::Shadow if b.shadow => (0, b.count),
                    Kind::Opaque if !b.shadow => (0, b.opaque),
                    Kind::Alpha if !b.shadow => (b.opaque, b.count - b.opaque),
                    _ => continue,
                };
                if count > 0 {
                    self.draws.push(Draw {
                        kind: pass,
                        texture: b.texture.clone(),
                        first: first + b.first + start,
                        count,
                    });
                }
            }
        }
        layer
    }
}

pub struct Camera {
    pub origin: Vec2,
    pub scale: f32,
}

/// The renderer's settings, as the developer panel sets them.
#[derive(Clone, Copy, PartialEq)]
pub struct Graphics {
    /// Textures upscaled by Real-ESRGAN, where there's a copy.
    pub hd: bool,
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
}

impl Default for Graphics {
    fn default() -> Self {
        Self { hd: true, filter: true, smooth_edges: true, sharpen: 0.85, smoothing: 2, light: 0.6, rim: 0.35 }
    }
}

enum Slot {
    Loading,
    Ready {
        group: wgpu::BindGroup,
        size: Vec2,
        used: u64,
    },
    Missing,
}

pub struct Gfx {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    texture_layout: wgpu::BindGroupLayout,
    clamp: wgpu::BindGroup,
    repeat: wgpu::BindGroup,
    camera_layout: wgpu::BindGroupLayout,
    layers: Vec<Layer>,
    pipelines: HashMap<u8, wgpu::RenderPipeline>,
    textures: HashMap<String, Slot>,
    requests: Sender<String>,
    /// Each texture's levels and the size it's drawn at, which an upscaled copy keeps.
    loaded: Receiver<(String, Option<(Mips, Vec2)>)>,
    hd: Option<crate::hd::Hd>,
    targets: Option<Targets>,
    sharpen: wgpu::RenderPipeline,
    sharpen_amount: wgpu::Buffer,
    sharpen_group: wgpu::BindGroup,
    /// Role cut-outs without alpha to coverage.
    opaque_cut: wgpu::RenderPipeline,
    look: Graphics,
    /// Textures read from the client's files, which an upscaled copy can stand in for.
    files: std::collections::HashSet<String>,
    tick: u64,
}

struct Targets {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// The world resolved, to sharpen into `color`.
    world: wgpu::TextureView,
    world_group: wgpu::BindGroup,
}

/// A texture's levels, full size first, each (width, height, sRGB pixels).
type Mips = Vec<(u32, u32, Vec<u8>)>;

/// Halves the image down to 1×1, averaging in linear light with premultiplied alpha
/// so transparent texels neither darken nor bleed into what's left.
fn mips(img: &tq::tex::Rgba) -> Mips {
    let to_linear: Vec<f32> = (0..256)
        .map(|v| {
            let c = v as f32 / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        })
        .collect();
    let to_srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0 + 0.5) as u8
    };
    let mut levels = vec![(img.width, img.height, img.pixels.clone())];
    let mut linear: Vec<[f32; 4]> = img
        .pixels
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            [to_linear[p[0] as usize] * a, to_linear[p[1] as usize] * a, to_linear[p[2] as usize] * a, a]
        })
        .collect();
    let (mut w, mut h) = (img.width, img.height);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![[0.0f32; 4]; (nw * nh) as usize];
        let mut bytes = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let p = linear[((y * 2 + dy).min(h - 1) * w + (x * 2 + dx).min(w - 1)) as usize];
                    for c in 0..4 {
                        sum[c] += p[c] * 0.25;
                    }
                }
                let i = (y * nw + x) as usize;
                next[i] = sum;
                let a = sum[3];
                let un = |c: f32| if a > 0.0 { to_srgb(c / a) } else { 0 };
                bytes[i * 4..i * 4 + 4].copy_from_slice(&[un(sum[0]), un(sum[1]), un(sum[2]), (a * 255.0 + 0.5) as u8]);
            }
        }
        levels.push((nw, nh, bytes));
        linear = next;
        (w, h) = (nw, nh);
    }
    levels
}

/// A camera and buffers for one frame drawn on top of the last.
struct Layer {
    camera: wgpu::Buffer,
    group: wgpu::BindGroup,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
}

impl Gfx {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, vfs: Arc<Vfs>, hd: Option<crate::hd::Hd>) -> Self {
        let (requests, jobs) = channel::<String>();
        let (done, loaded) = channel();
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..4 {
            let (jobs, done, vfs) = (jobs.clone(), done.clone(), vfs.clone());
            let cache = hd.as_ref().map(|hd| hd.cache.clone());
            std::thread::spawn(move || {
                while let Ok(path) = jobs.lock().unwrap().recv() {
                    let original = vfs
                        .read(&path)
                        .and_then(|d| tq::tex::decode(&d).ok())
                        .filter(|img| img.width > 0 && img.height > 0);
                    let img = original.map(|img| {
                        let size = Vec2::new(img.width as f32, img.height as f32);
                        let copy = cache.as_ref().and_then(|cache| {
                            let copy = cache.load(&path);
                            if copy.is_none() {
                                cache.request(&vfs, &path, &img);
                            }
                            copy
                        });
                        (mips(copy.as_ref().unwrap_or(&img)), size)
                    });
                    if done.send((path, img)).is_err() {
                        break;
                    }
                }
            });
        }

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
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
                mipmap_filter: wgpu::FilterMode::Linear,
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
            bind_group_layouts: &[&camera_layout, &texture_layout, &sampler_layout],
            push_constant_ranges: &[],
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
        let mut pipelines = HashMap::new();
        let mut opaque_cut = None;
        for (kind, fs, blend, depth_write, depth_cmp, stencil) in [
            (
                Kind::Sprite,
                "fs_sprite",
                blend,
                false,
                wgpu::CompareFunction::Always,
                false,
            ),
            (
                Kind::Shadow,
                "fs_shadow",
                blend,
                false,
                wgpu::CompareFunction::Always,
                true,
            ),
            (
                Kind::Opaque,
                "fs_opaque",
                None,
                true,
                wgpu::CompareFunction::Less,
                false,
            ),
            (
                Kind::Opaque,
                "fs_opaque_cut",
                None,
                true,
                wgpu::CompareFunction::Less,
                false,
            ),
            (
                Kind::Alpha,
                "fs_alpha",
                blend,
                false,
                wgpu::CompareFunction::Less,
                false,
            ),
            (
                Kind::EffectAlpha,
                "fs_sprite",
                blend,
                false,
                wgpu::CompareFunction::LessEqual,
                false,
            ),
            (
                Kind::EffectAdd,
                "fs_sprite",
                additive,
                false,
                wgpu::CompareFunction::LessEqual,
                false,
            ),
        ] {
            let face = if stencil {
                wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::IncrementClamp,
                }
            } else {
                wgpu::StencilFaceState::IGNORE
            };
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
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
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: depth_write,
                    depth_compare: depth_cmp,
                    stencil: wgpu::StencilState {
                        front: face,
                        back: face,
                        read_mask: 0xFF,
                        write_mask: 0xFF,
                    },
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    // Cut-out edges of role meshes come out smooth, at their sharpened alpha.
                    alpha_to_coverage_enabled: fs == "fs_opaque",
                    ..Default::default()
                },
                multiview: None,
                cache: None,
            });
            if fs == "fs_opaque_cut" {
                opaque_cut = Some(pipeline);
            } else {
                pipelines.insert(kind as u8, pipeline);
            }
        }
        let sharpen = {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: None,
                source: wgpu::ShaderSource::Wgsl(SHARPEN.into()),
            });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &[&texture_layout, &camera_layout],
                push_constant_ranges: &[],
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(COLOR.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                multiview: None,
                cache: None,
            })
        };
        let sharpen_amount = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sharpen_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: sharpen_amount.as_entire_binding(),
            }],
        });
        Self {
            device,
            queue,
            texture_layout,
            clamp,
            repeat,
            camera_layout,
            layers: Vec::new(),
            pipelines,
            textures: HashMap::new(),
            requests,
            loaded,
            targets: None,
            sharpen,
            sharpen_amount,
            sharpen_group,
            opaque_cut: opaque_cut.unwrap(),
            look: Graphics::default(),
            files: Default::default(),
            hd,
            tick: 0,
        }
    }

    /// The texture's size once loaded; asks for it otherwise.
    pub fn texture_size(&mut self, path: &str) -> Option<Vec2> {
        match self.textures.get_mut(path) {
            Some(Slot::Ready { size, used, .. }) => {
                *used = self.tick;
                Some(*size)
            }
            Some(_) => None,
            None => {
                self.textures.insert(path.to_string(), Slot::Loading);
                let _ = self.requests.send(path.to_string());
                None
            }
        }
    }

    /// Makes a texture from pixels made here, such as text.
    pub fn upload(&mut self, key: &str, img: &tq::tex::Rgba) {
        let slot = self.slot(&mips(img), Vec2::new(img.width as f32, img.height as f32));
        self.textures.insert(key.to_string(), slot);
    }

    pub fn has(&self, key: &str) -> bool {
        matches!(self.textures.get(key), Some(Slot::Ready { .. }))
    }

    pub fn remove(&mut self, key: &str) {
        self.textures.remove(key);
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
                Some((levels, size)) => self.slot(&levels, size),
                None => Slot::Missing,
            };
            self.files.insert(path.clone());
            self.textures.insert(path, slot);
        }
        // A finished copy is loaded over the original, which stays up until it lands.
        if let Some(hd) = &self.hd {
            while let Ok(path) = hd.done.try_recv() {
                if self.textures.contains_key(&path) {
                    let _ = self.requests.send(path);
                }
            }
        }
        if self.textures.len() > 3000 {
            let tick = self.tick;
            self.textures
                .retain(|_, s| !matches!(s, Slot::Ready { used, .. } if tick - *used > 600));
        }
    }

    /// A ground tile's size, as `texture_size`; its neighbours (3×3, itself in the middle)
    /// go with it to the upscaler.
    pub fn ground_tile(&mut self, path: &str, grid: impl FnOnce() -> [Option<String>; 9]) -> Option<Vec2> {
        if !self.textures.contains_key(path)
            && let Some(hd) = &self.hd
        {
            hd.cache.surround(path, grid());
        }
        self.texture_size(path)
    }

    pub fn look(&self) -> &Graphics {
        &self.look
    }

    /// Takes the panel's settings; turning upscaled textures on or off reloads every file's
    /// texture, the old one shown until the new one lands.
    pub fn set_look(&mut self, look: Graphics) {
        let hd = look.hd != self.look.hd;
        self.look = look;
        if hd && let Some(cache) = self.hd.as_ref().map(|hd| &hd.cache) {
            cache.enable(look.hd);
            for path in &self.files {
                if matches!(self.textures.get(path), Some(Slot::Ready { .. })) {
                    let _ = self.requests.send(path.clone());
                }
            }
        }
    }

    /// Textures waiting for their upscaled copy.
    pub fn upscaling(&self) -> usize {
        self.hd.as_ref().map_or(0, |hd| hd.cache.pending())
    }

    fn slot(&self, levels: &Mips, size: Vec2) -> Slot {
        let (width, height, _) = levels[0];
        let data: Vec<u8> = levels.iter().flat_map(|l| l.2.iter().copied()).collect();
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels.len() as u32,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &data,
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
            used: self.tick,
        }
    }

    pub fn render(
        &mut self,
        target: &wgpu::TextureView,
        size: (u32, u32),
        layers: &[(&Camera, &Frame)],
        dock: u32,
    ) {
        self.tick += 1;
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            let target = |format, samples, usage| {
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
            let world = target(COLOR, 1, wgpu::TextureUsages::TEXTURE_BINDING);
            let world_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.texture_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&world),
                }],
            });
            self.targets = Some(Targets {
                size,
                color: target(COLOR, SAMPLES, wgpu::TextureUsages::empty()),
                depth: target(DEPTH, SAMPLES, wgpu::TextureUsages::empty()),
                world,
                world_group,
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
            let camera = buffer(
                wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                32,
            );
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.camera_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                }],
            });
            self.layers.push(Layer {
                camera,
                group,
                vertices: buffer(
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    1 << 20,
                ),
                indices: buffer(
                    wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                    1 << 20,
                ),
            });
        }
        self.queue.write_buffer(&self.sharpen_amount, 0, bytemuck::cast_slice(&[self.look.sharpen, 0.0, 0.0, 0.0]));
        let mut encoder = self.device.create_command_encoder(&Default::default());
        for (n, (camera, frame)) in layers.iter().enumerate() {
            let panel = n + 1 == layers.len();
            let x = if panel { 0 } else { dock };
            let width = if panel { dock } else { size.0 - dock };
            let cam = [
                camera.origin.x - x as f32 / camera.scale,
                camera.origin.y,
                2.0 * camera.scale / size.0 as f32,
                2.0 * camera.scale / size.1 as f32,
                if self.look.filter { 1.0 } else { 0.0 },
                0.0,
                0.0,
                0.0,
            ];
            let layer = &mut self.layers[n];
            self.queue
                .write_buffer(&layer.camera, 0, bytemuck::cast_slice(&cam));
            let vbytes: &[u8] = bytemuck::cast_slice(&frame.vertices);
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
                vbytes.len(),
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            );
            grow(
                &mut layer.indices,
                ibytes.len(),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            );
            if !vbytes.is_empty() {
                self.queue.write_buffer(&layer.vertices, 0, vbytes);
                self.queue.write_buffer(&layer.indices, 0, ibytes);
            }

            // A magnified world is sharpened before anything is drawn over it.
            let sharpen = n == 0 && camera.scale > 1.0 && !panel && self.look.sharpen > 0.0;
            let targets = self.targets.as_ref().unwrap();
            let resolve = if sharpen {
                Some(&targets.world)
            } else {
                panel.then_some(target)
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.color,
                    resolve_target: resolve,
                    ops: wgpu::Operations {
                        load: if n == 0 {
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
            if !frame.indices.is_empty() && width > 0 {
                pass.set_scissor_rect(x, 0, width, size.1);
                let layer = &self.layers[n];
                pass.set_vertex_buffer(0, layer.vertices.slice(..));
                pass.set_index_buffer(layer.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.set_bind_group(0, &layer.group, &[]);
                pass.set_stencil_reference(0);
                let mut current: Option<Kind> = None;
                for d in &frame.draws {
                    let Some(Slot::Ready { group, .. }) = self.textures.get(&d.texture) else {
                        continue;
                    };
                    if current != Some(d.kind) {
                        pass.set_pipeline(if d.kind == Kind::Opaque && !self.look.smooth_edges {
                        &self.opaque_cut
                    } else {
                        &self.pipelines[&(d.kind as u8)]
                    });
                        pass.set_bind_group(
                            2,
                            if d.kind == Kind::Sprite {
                                &self.clamp
                            } else {
                                &self.repeat
                            },
                            &[],
                        );
                        current = Some(d.kind);
                    }
                    pass.set_bind_group(1, group, &[]);
                    pass.draw_indexed(d.first..d.first + d.count, 0, 0..1);
                }
            }
            drop(pass);
            if sharpen {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &targets.color,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.sharpen);
                pass.set_bind_group(1, &self.sharpen_group, &[]);
                pass.set_bind_group(0, &targets.world_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
    }

    pub fn screenshot(
        &mut self,
        size: (u32, u32),
        layers: &[(&Camera, &Frame)],
        dock: u32,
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
        self.render(&tex.create_view(&Default::default()), size, layers, dock);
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
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device.poll(wgpu::Maintain::Wait);
        let data = buf.slice(..).get_mapped_range();
        let mut img = image::RgbaImage::new(size.0, size.1);
        for y in 0..size.1 {
            for x in 0..size.0 {
                let at = (y * row + x * 4) as usize;
                img.put_pixel(
                    x,
                    y,
                    image::Rgba([data[at + 2], data[at + 1], data[at], 255]),
                );
            }
        }
        Ok(img)
    }
}

pub fn surface_format(caps: &wgpu::SurfaceCapabilities) -> Result<wgpu::TextureFormat> {
    caps.formats
        .iter()
        .copied()
        .find(|f| *f == COLOR)
        .context("surface has no Bgra8UnormSrgb")
}

/// AMD FSR1's contrast-adaptive sharpening (RCAS), limited so it never rings past its neighbours.
const SHARPEN: &str = r#"
@group(0) @binding(0) var world: texture_2d<f32>;
@group(1) @binding(0) var<uniform> amount: vec4<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let hi = vec2<i32>(textureDimensions(world)) - 1;
    let e = textureLoad(world, p, 0).rgb;
    let b = textureLoad(world, clamp(p + vec2(0, -1), vec2(0), hi), 0).rgb;
    let d = textureLoad(world, clamp(p + vec2(-1, 0), vec2(0), hi), 0).rgb;
    let f = textureLoad(world, clamp(p + vec2(1, 0), vec2(0), hi), 0).rgb;
    let h = textureLoad(world, clamp(p + vec2(0, 1), vec2(0), hi), 0).rgb;
    let mn = min(min(b, d), min(f, h));
    let mx = max(max(b, d), max(f, h));
    let hit_min = min(mn, e) / (4.0 * mx + 1e-5);
    let hit_max = (1.0 - max(mx, e)) / (4.0 * mn - 4.0 - 1e-5);
    let lobes = max(-hit_min, hit_max);
    let lobe = max(-0.1875, min(max(lobes.r, max(lobes.g, lobes.b)), 0.0)) * amount.x;
    return vec4<f32>((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), 1.0);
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
fn vs(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) color: vec4<f32>) -> Out {
    var o: Out;
    let s = (p.xy - cam.origin) * cam.scale;
    o.pos = vec4<f32>(s.x - 1.0, 1.0 - s.y, p.z, 1.0);
    o.uv = uv;
    o.color = color;
    return o;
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

@fragment
fn fs_shadow(i: Out) -> @location(0) vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.1) { discard; }
    return vec4<f32>(0.0, 0.0, 0.0, 0.35);
}

// Alpha to coverage, with the cut-out at 0.1 sharpened to about a pixel wide.
@fragment
fn fs_opaque(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    let a = (c.a - 0.1) / max(fwidth(c.a), 1e-4) + 0.5;
    if (a <= 0.0) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, clamp(a, 0.0, 1.0));
}

@fragment
fn fs_opaque_cut(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    if (c.a < 0.1) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, 1.0);
}

@fragment
fn fs_alpha(i: Out) -> @location(0) vec4<f32> {
    let c = sample(i.uv);
    if (c.a < 0.02) { discard; }
    return vec4<f32>(c.rgb * i.color.rgb, c.a);
}
"#;
