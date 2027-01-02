//! A hero's page and the guide's figures on the website, drawn in the visitor's browser by the game's own code.
//! `build.sh` compiles it to WebAssembly; `web/sheet-worker.js` runs it.
#![cfg(target_arch = "wasm32")]

use std::sync::Arc;

use anyhow::{Context, Result};
use client::Gfx;
use client::profile::{Figures, Page, Picture, Tip, Tree, Wares};
use raw_window_handle::{DisplayHandle, HandleError, HasDisplayHandle};
use wasm_bindgen::prelude::*;
use web_sys::{ImageBitmap, OffscreenCanvas};

#[wasm_bindgen]
extern "C" {
    /// The bytes of a pack's file (`tq::Vfs::web`), if there is one.
    #[wasm_bindgen(js_namespace = globalThis)]
    fn ask(path: &str) -> Option<Vec<u8>>;
}

/// What draws on the screen, which `wgpu` wants named for WebGL.
#[derive(Debug)]
struct Browser;

impl HasDisplayHandle for Browser {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(DisplayHandle::web())
    }
}

/// The surface is seen as it is, so what the GPU blended in linear light and multiplied by its
/// alpha is written as a browser wants it: multiplied after its gamma.
const SHOW: &str = "
@group(0) @binding(0) var drawn: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}
@fragment fn fs(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let c = textureLoad(drawn, vec2<i32>(at.xy), 0);
    let rgb = c.rgb / max(c.a, 0.001);
    let low = rgb * 12.92;
    let high = 1.055 * pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return vec4<f32>(min(select(high, low, rgb <= vec3<f32>(0.0031308)), vec3<f32>(1.0)) * c.a, c.a);
}";
const DRAWN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const SHOWN: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

struct Screen {
    canvas: OffscreenCanvas,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    show: wgpu::RenderPipeline,
    /// What pictures are drawn on, of the last one's size.
    drawn: Option<wgpu::Texture>,
}

#[wasm_bindgen]
pub struct Sheet {
    screen: Screen,
    page: Page,
    tips: Vec<Tip>,
}

/// The guide's monsters and NPCs.
#[wasm_bindgen]
pub struct Cast {
    screen: Screen,
    figures: Figures,
}

/// The game's windows of the guide's items.
#[wasm_bindgen]
pub struct Shelf {
    screen: Screen,
    wares: Wares,
}

fn js<T>(result: Result<T>) -> Result<T, JsError> {
    result.map_err(|e| JsError::new(&format!("{e:#}")))
}

/// A hero's skill tree.
#[wasm_bindgen]
pub struct Board {
    screen: Screen,
    tree: Tree,
}

/// Opens the page of `hero`, a `net::Character` as JSON, with what it carries if `bag` tells: the
/// bag's slots and the silver.
#[wasm_bindgen]
pub async fn open(
    canvas: OffscreenCanvas,
    hero: String,
    bag: Option<String>,
    lang: String,
) -> Result<Sheet, JsError> {
    tell_panics();
    data::set_lang(data::Lang::by_code(&lang).ok_or_else(|| JsError::new("unknown language"))?);
    let open = async {
        let hero = serde_json::from_str(&hero)?;
        let (screen, vfs, gfx) = Screen::new(canvas).await?;
        let mut page = Page::new(vfs, gfx, &hero)?;
        if let Some(bag) = bag {
            let (bag, silver): (Vec<_>, _) = serde_json::from_str(&bag)?;
            page.carry(&bag, silver);
        }
        Ok(Sheet {
            page,
            screen,
            tips: Vec::new(),
        })
    };
    js(open.await)
}

/// Opens the skill tree of `hero`, as [`open`] does its page.
#[wasm_bindgen]
pub async fn board(
    canvas: OffscreenCanvas,
    hero: String,
    lang: String,
    width: f32,
    height: f32,
) -> Result<Board, JsError> {
    tell_panics();
    data::set_lang(data::Lang::by_code(&lang).ok_or_else(|| JsError::new("unknown language"))?);
    let board = async {
        let hero = serde_json::from_str(&hero)?;
        let (screen, vfs, gfx) = Screen::new(canvas).await?;
        let tree = Tree::new(vfs, gfx, &hero, [width, height].into())?;
        Ok(Board { screen, tree })
    };
    js(board.await)
}

#[wasm_bindgen]
pub async fn cast(canvas: OffscreenCanvas) -> Result<Cast, JsError> {
    tell_panics();
    let cast = async {
        let (screen, vfs, gfx) = Screen::new(canvas).await?;
        let figures = Figures::new(vfs, gfx)?;
        Ok(Cast { screen, figures })
    };
    js(cast.await)
}

#[wasm_bindgen]
pub async fn shelf(canvas: OffscreenCanvas, lang: String) -> Result<Shelf, JsError> {
    tell_panics();
    data::set_lang(data::Lang::by_code(&lang).ok_or_else(|| JsError::new("unknown language"))?);
    let shelf = async {
        let (screen, vfs, gfx) = Screen::new(canvas).await?;
        let wares = Wares::new(vfs, gfx)?;
        Ok(Shelf { screen, wares })
    };
    js(shelf.await)
}

fn tell_panics() {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&info.to_string().into());
    }));
}

impl Screen {
    async fn new(canvas: OffscreenCanvas) -> Result<(Self, Arc<tq::Vfs>, Gfx)> {
        // Every browser has WebGL.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_with_display_handle(Box::new(Browser))
        });
        let surface =
            instance.create_surface(wgpu::SurfaceTarget::OffscreenCanvas(canvas.clone()))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await?;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHOW.into()),
        });
        let show = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: None,
                compilation_options: Default::default(),
                targets: &[Some(SHOWN.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let vfs = Arc::new(tq::Vfs::web(ask));
        let gfx = Gfx::new(device.clone(), queue.clone(), vfs.clone());
        let screen = Self {
            canvas,
            surface,
            device,
            queue,
            show,
            drawn: None,
        };
        Ok((screen, vfs, gfx))
    }

    fn show(&mut self, gfx: &mut Gfx, picture: &Picture) -> Result<ImageBitmap> {
        let (width, height) = picture.size;
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        if self.drawn.as_ref().is_none_or(|d| d.size() != size) {
            self.canvas.set_width(width);
            self.canvas.set_height(height);
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
            self.surface.configure(
                &self.device,
                &wgpu::SurfaceConfiguration {
                    usage,
                    format: SHOWN,
                    width,
                    height,
                    present_mode: wgpu::PresentMode::Fifo,
                    desired_maximum_frame_latency: 2,
                    // It says opaque, but shows the alpha all the same.
                    alpha_mode: wgpu::CompositeAlphaMode::Auto,
                    view_formats: Vec::new(),
                },
            );
            self.drawn = Some(self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DRAWN,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }));
        }
        let drawn = self.drawn.as_ref().context("drawn")?;
        let drawn = drawn.create_view(&Default::default());
        let layer = (&picture.camera, &picture.frame);
        gfx.render(&drawn, picture.size, &[layer]);

        let (wgpu::CurrentSurfaceTexture::Success(onto)
        | wgpu::CurrentSurfaceTexture::Suboptimal(onto)) = self.surface.get_current_texture()
        else {
            anyhow::bail!("no surface");
        };
        let view = onto.texture.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.show.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&drawn),
            }],
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: Default::default(),
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.show);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.queue.submit([encoder.finish()]);
        onto.present();
        self.canvas
            .transfer_to_image_bitmap()
            .map_err(|e| anyhow::anyhow!("{e:?}"))
    }
}

#[wasm_bindgen]
impl Sheet {
    /// The page at `now` (ms), once all it shows is loaded.
    pub fn draw(&mut self, now: f64) -> Result<Option<ImageBitmap>, JsError> {
        let picture = self.page.draw(now);
        if self.page.gfx.loading() > 0 {
            return Ok(None);
        }
        js(self.screen.show(&mut self.page.gfx, &picture).map(Some))
    }

    /// The textures it waits for, asked for as `copy/PATH`.
    pub fn asked(&self) -> Vec<String> {
        self.page.gfx.asked()
    }

    pub fn load(&self, path: String) {
        self.page.load(path);
    }

    /// Finds the items on the page as last drawn, and gives their names.
    pub fn names(&mut self) -> Vec<String> {
        self.tips = self.page.tips();
        self.tips.iter().map(|t| t.name.to_owned()).collect()
    }

    pub fn rect(&self, i: usize) -> Vec<f32> {
        self.tips[i].rect.to_vec()
    }

    /// What the game tells of item `i`, once all it shows is loaded.
    pub fn tip(&mut self, i: usize) -> Result<Option<ImageBitmap>, JsError> {
        let picture = self.page.tip(&self.tips[i]);
        if self.page.gfx.loading() > 0 {
            return Ok(None);
        }
        js(self.screen.show(&mut self.page.gfx, &picture).map(Some))
    }
}

#[wasm_bindgen]
impl Board {
    /// The mouse is at `x`, `y` now, and has dragged by `dx`, `dy` and zoomed.
    pub fn point(&mut self, x: f32, y: f32, dx: f32, dy: f32, zoom: f32) {
        self.tree.point([x, y].into(), [dx, dy].into(), zoom);
    }

    /// The tree at `now` (ms), once all it shows is loaded.
    pub fn draw(&mut self, now: f64) -> Result<Option<ImageBitmap>, JsError> {
        let picture = self.tree.draw(now);
        if self.tree.gfx.loading() > 0 {
            return Ok(None);
        }
        js(self.screen.show(&mut self.tree.gfx, &picture).map(Some))
    }

    /// The node under the mouse as last drawn.
    pub fn node(&self) -> Option<usize> {
        self.tree.node()
    }

    /// What the game tells of that node, once all it shows is loaded.
    pub fn tip(&mut self) -> Result<Option<ImageBitmap>, JsError> {
        let picture = self.tree.tip();
        if self.tree.gfx.loading() > 0 {
            return Ok(None);
        }
        js(self.screen.show(&mut self.tree.gfx, &picture).map(Some))
    }

    /// The textures it waits for, asked for as `copy/PATH`.
    pub fn asked(&self) -> Vec<String> {
        self.tree.gfx.asked()
    }

    pub fn load(&self, path: String) {
        self.tree.load(path);
    }
}

#[wasm_bindgen]
impl Cast {
    /// The figure `name` at `now` (ms), once all it shows is loaded.
    pub fn draw(&mut self, name: &str, now: f64) -> Result<Option<ImageBitmap>, JsError> {
        let picture = js(self.figures.draw(name, now))?;
        if self.figures.gfx.loading() > 0 {
            return Ok(None);
        }
        js(self.screen.show(&mut self.figures.gfx, &picture).map(Some))
    }

    /// The textures it waits for, asked for as `copy/PATH`.
    pub fn asked(&self) -> Vec<String> {
        self.figures.gfx.asked()
    }

    pub fn load(&self, path: String) {
        self.figures.load(path);
    }
}

#[wasm_bindgen]
impl Shelf {
    /// The window of item `id`, once all it shows is loaded.
    pub fn draw(&mut self, id: u32) -> Result<Option<ImageBitmap>, JsError> {
        let picture = js(self.wares.draw(id))?;
        if self.wares.gfx.loading() > 0 {
            return Ok(None);
        }
        js(self.screen.show(&mut self.wares.gfx, &picture).map(Some))
    }

    /// The textures it waits for, asked for as `copy/PATH`.
    pub fn asked(&self) -> Vec<String> {
        self.wares.gfx.asked()
    }

    pub fn load(&self, path: String) {
        self.wares.load(path);
    }
}
