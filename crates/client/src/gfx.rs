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
    loaded: Receiver<(String, Option<tq::tex::Rgba>)>,
    depth: Option<(wgpu::TextureView, (u32, u32))>,
    tick: u64,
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
        for _ in 0..4 {
            let (jobs, done, vfs) = (jobs.clone(), done.clone(), vfs.clone());
            std::thread::spawn(move || {
                while let Ok(path) = jobs.lock().unwrap().recv() {
                    let img = vfs.read(&path).and_then(|d| tq::tex::decode(&d).ok());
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
                visibility: wgpu::ShaderStages::VERTEX,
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
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });
            pipelines.insert(kind as u8, pipeline);
        }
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
            depth: None,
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
        let slot = self.slot(img);
        self.textures.insert(key.to_string(), slot);
    }

    /// Makes a texture with a box-filtered mipmap chain so minified views don't moiré.
    pub fn upload_mipmapped(&mut self, key: &str, img: &tq::tex::Rgba) {
        let mut levels = vec![(img.width, img.height, img.pixels.clone())];
        while let &(w, h, ref prev) = levels.last().unwrap()
            && (w > 1 || h > 1)
        {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let mut next = vec![0u8; (nw * nh * 4) as usize];
            for y in 0..nh {
                for x in 0..nw {
                    let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let sx = (x * 2 + dx).min(w - 1);
                            let sy = (y * 2 + dy).min(h - 1);
                            let i = ((sy * w + sx) * 4) as usize;
                            r += prev[i] as u32;
                            g += prev[i + 1] as u32;
                            b += prev[i + 2] as u32;
                            a += prev[i + 3] as u32;
                        }
                    }
                    let o = ((y * nw + x) * 4) as usize;
                    next[o..o + 4].copy_from_slice(&[(r / 4) as u8, (g / 4) as u8, (b / 4) as u8, (a / 4) as u8]);
                }
            }
            levels.push((nw, nh, next));
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: img.width,
                height: img.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: levels.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        for (mip, (w, h, data)) in levels.iter().enumerate() {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: mip as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w * 4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: *w,
                    height: *h,
                    depth_or_array_layers: 1,
                },
            );
        }
        let view = tex.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.texture_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        self.textures.insert(
            key.to_string(),
            Slot::Ready {
                group,
                size: Vec2::new(img.width as f32, img.height as f32),
                used: self.tick,
            },
        );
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
                Some(img) if img.width > 0 && img.height > 0 => self.slot(&img),
                _ => Slot::Missing,
            };
            self.textures.insert(path, slot);
        }
        if self.textures.len() > 3000 {
            let tick = self.tick;
            self.textures
                .retain(|_, s| !matches!(s, Slot::Ready { used, .. } if tick - *used > 600));
        }
    }

    fn slot(&self, img: &tq::tex::Rgba) -> Slot {
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: img.width,
                    height: img.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &img.pixels,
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
            size: Vec2::new(img.width as f32, img.height as f32),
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
        if self.depth.as_ref().is_none_or(|d| d.1 != size) {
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
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.depth = Some((tex.create_view(&Default::default()), size));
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
                16,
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

            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: if n == 0 {
                            wgpu::LoadOp::Clear(wgpu::Color::BLACK)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth.as_ref().unwrap().0,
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
            if frame.indices.is_empty() || width == 0 {
                continue;
            }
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
                    pass.set_pipeline(&self.pipelines[&(d.kind as u8)]);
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

const SHADER: &str = r#"
struct Camera { origin: vec2<f32>, scale: vec2<f32> };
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

@fragment
fn fs_sprite(i: Out) -> @location(0) vec4<f32> {
    return textureSample(tex, smp, i.uv) * i.color;
}

@fragment
fn fs_shadow(i: Out) -> @location(0) vec4<f32> {
    if (textureSample(tex, smp, i.uv).a < 0.1) { discard; }
    return vec4<f32>(0.0, 0.0, 0.0, 0.35);
}

@fragment
fn fs_opaque(i: Out) -> @location(0) vec4<f32> {
    let c = textureSample(tex, smp, i.uv);
    if (c.a < 0.1) { discard; }
    return vec4<f32>(c.rgb, 1.0);
}

@fragment
fn fs_alpha(i: Out) -> @location(0) vec4<f32> {
    let c = textureSample(tex, smp, i.uv);
    if (c.a < 0.02) { discard; }
    return c;
}
"#;
