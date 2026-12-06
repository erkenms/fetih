mod gfx;
mod hero;
mod role;
mod text;
mod world;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use glam::{IVec2, Vec2};
use tq::Vfs;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{Window, WindowId};

use gfx::{Camera, Frame, Gfx};
use hero::Hero;
use role::{Look, Model, RoleDb};
use world::World;

struct Args {
    client: PathBuf,
    map: u32,
    cell: Option<IVec2>,
    shot: Option<PathBuf>,
    frames: Option<PathBuf>,
    size: (u32, u32),
    script: String,
    zoom: f32,
    look: Option<[u32; 3]>,
}

fn args() -> Result<Args> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut a = Args {
        client: PathBuf::from(home).join("Developer/co-clients/win/5939"),
        map: 1002,
        cell: None,
        shot: None,
        frames: None,
        size: (1280, 800),
        script: String::new(),
        zoom: 1.0,
        look: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = || it.next().with_context(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--client" => a.client = value()?.into(),
            "--map" => a.map = value()?.parse()?,
            "--cell" => a.cell = Some(pair(&value()?)?),
            "--shot" => a.shot = Some(value()?.into()),
            "--frames" => a.frames = Some(value()?.into()),
            "--size" => {
                let p = pair(&value()?.replace('x', ","))?;
                a.size = (p.x as u32, p.y as u32);
            }
            "--script" => a.script = value()?,
            "--zoom" => a.zoom = value()?.parse()?,
            "--look" => {
                let v: Vec<u32> = value()?
                    .split(',')
                    .map(|n| n.trim().parse())
                    .collect::<Result<_, _>>()?;
                a.look = Some([v[0], v[1], v[2]]);
            }
            other => bail!(
                "unknown flag {other}\nflags: --client DIR --map ID --cell X,Y --shot OUT.png --frames DIR --size WxH --zoom Z --look ARMOR,HAIR,WEAPON --script \"walk X,Y; run X,Y; jump X,Y; turn X,Y; wait MS\""
            ),
        }
    }
    Ok(a)
}

fn pair(s: &str) -> Result<IVec2> {
    let (x, y) = s.split_once(',').context("expected X,Y")?;
    Ok(IVec2::new(x.trim().parse()?, y.trim().parse()?))
}

struct Game {
    vfs: Arc<Vfs>,
    db: RoleDb,
    world: World,
    hero: Hero,
    model: Model,
    looks: Looks,
    frame: Frame,
    zoom: f32,
}

struct Looks {
    armors: Vec<u32>,
    hairs: Vec<u32>,
    weapons: Vec<u32>,
    pick: [usize; 3],
}

impl Game {
    fn new(args: &Args) -> Result<Self> {
        let vfs = Arc::new(Vfs::open(&args.client)?);
        let db = RoleDb::load(&vfs)?;
        let world = World::load(&vfs, args.map)?;
        let cell = world.nearest_walkable(args.cell.unwrap_or(IVec2::new(300, 278)));
        let hero = Hero::new(&world, cell);
        let mut looks = Looks::new(&vfs)?;
        if let Some([a, h, w]) = args.look {
            looks.pick = [
                looks.armors.iter().position(|&k| k == a).unwrap_or(0),
                looks.hairs.iter().position(|&k| k == h).unwrap_or(0),
                looks.weapons.iter().position(|&k| k == w).unwrap_or(0),
            ];
        }
        let model = Model::load(&vfs, &db, &looks.current())?;
        Ok(Self {
            vfs,
            db,
            world,
            hero,
            model,
            looks,
            frame: Frame::default(),
            zoom: args.zoom,
        })
    }

    fn update(&mut self, now: f64) {
        self.hero
            .update(now, &self.world, &self.vfs, &self.db, &mut self.model);
    }

    fn camera(&self, size: (u32, u32), dpi: f32) -> Camera {
        let scale = self.zoom * dpi;
        let half = Vec2::new(size.0 as f32, size.1 as f32) / (2.0 * scale);
        let origin = ((self.hero.pos - Vec2::new(0.0, 50.0) - half) * scale).round() / scale;
        Camera { origin, scale }
    }

    fn build(&mut self, gfx: &mut Gfx, camera: &Camera, size: (u32, u32), now: f64) {
        let view_min = camera.origin;
        let view_max = camera.origin + Vec2::new(size.0 as f32, size.1 as f32) / camera.scale;
        let f = &mut self.frame;
        f.clear();

        let w = &self.world;
        let tile = Vec2::splat(w.tile_px);
        let t0 = ((view_min - w.tile_origin) / tile)
            .floor()
            .as_ivec2()
            .max(IVec2::ZERO);
        let t1 = ((view_max - w.tile_origin) / tile)
            .ceil()
            .as_ivec2()
            .min(IVec2::new(w.tiles_w, w.tiles_h));
        for ty in t0.y..t1.y {
            for tx in t0.x..t1.x {
                if let Some(path) = &w.tiles[(ty * w.tiles_w + tx) as usize]
                    && gfx.texture_size(path).is_some()
                {
                    f.sprite(
                        path,
                        w.tile_origin + tile * Vec2::new(tx as f32, ty as f32),
                        tile + 0.5 / camera.scale,
                    );
                }
            }
        }

        let margin = Vec2::splat(800.0);
        let visible: Vec<&world::Sprite> = w
            .sprites
            .iter()
            .filter(|s| s.pos.cmpge(view_min - margin).all() && s.pos.cmple(view_max).all())
            .collect();
        let hero_cell = self.hero.visual_cell(w);
        let host = visible
            .iter()
            .position(|s| s.part && s.base.contains(hero_cell));
        let mut bases: Vec<world::Base> = visible.iter().map(|s| s.base).collect();
        if host.is_none() {
            bases.push(world::Base::new(hero_cell.x, hero_cell.y, (1, 1)));
        }
        for i in world::order(&bases) {
            if let Some(s) = visible.get(i) {
                let at = if s.frames.len() > 1 && s.interval > 0 {
                    (now / s.interval as f64) as usize % s.frames.len()
                } else {
                    0
                };
                if let Some(size) = gfx.texture_size(&s.frames[at]) {
                    if (s.pos + size).cmpgt(view_min).all() {
                        f.sprite(&s.frames[at], s.pos, size);
                    }
                    for other in &s.frames {
                        gfx.texture_size(other);
                    }
                }
            }
            // A role standing on a part's base is drawn right after that part.
            if i == host.unwrap_or(visible.len()) {
                draw_hero(
                    &mut self.hero,
                    &mut self.model,
                    &self.vfs,
                    &self.db,
                    gfx,
                    f,
                    now,
                );
            }
        }
    }

    fn cycle(&mut self, which: usize) {
        self.looks.pick[which] += 1;
        if let Ok(m) = Model::load(&self.vfs, &self.db, &self.looks.current()) {
            self.model = m;
        }
    }
}

fn draw_hero(
    hero: &mut Hero,
    model: &mut Model,
    vfs: &Vfs,
    db: &RoleDb,
    gfx: &mut Gfx,
    f: &mut Frame,
    now: f64,
) {
    let pose = hero.pose(now, model, vfs, db);
    model.build(
        &pose,
        &mut f.role_vertices,
        &mut f.role_indices,
        &mut f.role_batches,
    );
    for b in &f.role_batches {
        gfx.texture_size(&b.texture);
    }
    f.take_role();
}

impl Looks {
    fn new(vfs: &Vfs) -> Result<Self> {
        let keys = |file: &str, lo: u32, hi: u32| -> Result<Vec<u32>> {
            let mut k: Vec<u32> = tq::dbc::parts(&vfs.read(file).context("no role table")?)?
                .into_keys()
                .filter(|k| (lo..hi).contains(k))
                .collect();
            k.sort();
            Ok(k)
        };
        let armors = keys("ini/armor.dbc", 3_130_000, 3_140_000)?
            .into_iter()
            .map(|k| k - 3_000_000)
            .collect();
        let hairs = keys("ini/armet.dbc", 3_119_000, 3_120_000)?
            .into_iter()
            .map(|k| k - 3_119_000)
            .collect();
        let weapons = keys("ini/weapon.dbc", 410_000, 900_000)?;
        let at = |v: &Vec<u32>, k: u32| v.iter().position(|&x| x == k).unwrap_or(0);
        let pick = [at(&armors, 130_250), at(&hairs, 321), at(&weapons, 420_309)];
        Ok(Self {
            armors,
            hairs,
            weapons,
            pick,
        })
    }

    fn current(&self) -> Look {
        let at = |v: &Vec<u32>, i: usize| v.get(i % v.len().max(1)).copied().unwrap_or(0);
        Look {
            body: 3,
            armor: at(&self.armors, self.pick[0]),
            hair: at(&self.hairs, self.pick[1]),
            weapon: Some(at(&self.weapons, self.pick[2])),
        }
    }
}

fn main() -> Result<()> {
    let args = args()?;
    let mut game = Game::new(&args)?;
    if args.shot.is_some() || args.frames.is_some() {
        return headless(&args, &mut game);
    }
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        game,
        state: None,
        start: Instant::now(),
        mouse: Vec2::ZERO,
        held: false,
        last: None,
        mods: ModifiersState::empty(),
        fps: (0, Instant::now()),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

fn headless(args: &Args, game: &mut Game) -> Result<()> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).context("no GPU")?;
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default(), None))?;
    let mut gfx = Gfx::new(device, queue, game.vfs.clone());
    let mut commands: Vec<(String, Vec<i32>)> = args
        .script
        .split(';')
        .filter_map(|c| {
            let mut it = c.split_whitespace();
            let name = it.next()?.to_string();
            let nums = it
                .flat_map(|s| s.split(','))
                .filter_map(|n| n.parse().ok())
                .collect();
            Some((name, nums))
        })
        .collect();
    commands.reverse();
    let dt = 1000.0 / 144.0;
    let mut now = 0.0f64;
    let mut wait_until = 0.0;
    let mut index = 0;
    if let Some(dir) = &args.frames {
        std::fs::create_dir_all(dir)?;
    }
    loop {
        if !game.hero.busy() && now >= wait_until {
            let Some((name, n)) = commands.pop() else {
                break;
            };
            let target = IVec2::new(*n.first().unwrap_or(&0), *n.get(1).unwrap_or(&0));
            match name.as_str() {
                "walk" | "run" => {
                    game.hero.run = name == "run";
                    game.hero.walk_to(target);
                }
                "jump" => game.hero.jump_to(target),
                "turn" => game.hero.turn_to(&game.world, target),
                "wait" => wait_until = now + n.first().copied().unwrap_or(0) as f64,
                other => bail!("unknown script command {other}"),
            }
        }
        game.update(now);
        if let Some(dir) = &args.frames {
            let img = settle(&mut gfx, game, args.size, now)?;
            img.save(dir.join(format!("{index:05}.png")))?;
            index += 1;
        }
        now += dt;
        if now > 600_000.0 {
            bail!("script did not finish");
        }
    }
    if let Some(out) = &args.shot {
        settle(&mut gfx, game, args.size, now)?.save(out)?;
        println!(
            "{} at cell {},{}",
            out.display(),
            game.hero.cell.x,
            game.hero.cell.y
        );
    }
    Ok(())
}

/// Renders once every texture the view needs has loaded.
fn settle(gfx: &mut Gfx, game: &mut Game, size: (u32, u32), now: f64) -> Result<image::RgbaImage> {
    let camera = game.camera(size, 1.0);
    for _ in 0..1000 {
        game.build(gfx, &camera, size, now);
        if gfx.loading() == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        gfx.receive();
    }
    game.build(gfx, &camera, size, now);
    gfx.screenshot(size, &[(&camera, &game.frame)])
}

struct WindowState {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gfx: Gfx,
}

struct App {
    game: Game,
    state: Option<WindowState>,
    start: Instant,
    mouse: Vec2,
    held: bool,
    last: Option<(IVec2, IVec2)>,
    mods: ModifiersState,
    fps: (u32, Instant),
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn cursor_cell(&self) -> Option<IVec2> {
        let s = self.state.as_ref()?;
        let size = (s.config.width, s.config.height);
        let camera = self.game.camera(size, s.window.scale_factor() as f32);
        let world = camera.origin + self.mouse / camera.scale;
        Some(self.game.world.world_to_cell(world))
    }

    fn click(&mut self) {
        let Some(cell) = self.cursor_cell() else {
            return;
        };
        let g = &mut self.game;
        if self.mods.shift_key() {
            g.hero.turn_to(&g.world, cell);
        } else if self.mods.control_key() || self.mods.super_key() {
            g.hero.jump_to(cell);
        } else {
            g.hero.walk_to(cell);
        }
        self.last = Some((cell, g.hero.cell));
    }

    /// Holding the button steers: a new cursor cell or a finished step asks again.
    fn steer(&mut self) {
        if !self.held || self.mods.shift_key() {
            return;
        }
        let jump = self.mods.control_key() || self.mods.super_key();
        let cell = self.cursor_cell();
        let moved = cell.map(|c| (c, self.game.hero.cell)) != self.last;
        if (jump && !self.game.hero.busy()) || (!jump && moved) {
            self.click();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("fetih")
                    .with_inner_size(winit::dpi::LogicalSize::new(1280, 800)),
            )
            .expect("window"),
        );
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default(), None)).expect("device");
        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: gfx::surface_format(&caps).expect("format"),
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);
        let gfx = Gfx::new(device, queue, self.game.vfs.clone());
        self.state = Some(WindowState {
            window,
            surface,
            config,
            gfx,
        });
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(s) = &mut self.state {
                    s.config.width = size.width.max(1);
                    s.config.height = size.height.max(1);
                    s.surface.configure(&s.gfx.device, &s.config);
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = Vec2::new(position.x as f32, position.y as f32)
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                self.held = state == ElementState::Pressed;
                if self.held {
                    self.click();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 0.1,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.002,
                };
                self.game.zoom = (self.game.zoom * (1.0 + d)).clamp(0.5, 3.0);
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.physical_key {
                    PhysicalKey::Code(KeyCode::KeyR) => self.game.hero.run = !self.game.hero.run,
                    PhysicalKey::Code(KeyCode::Digit1) => self.game.cycle(0),
                    PhysicalKey::Code(KeyCode::Digit2) => self.game.cycle(1),
                    PhysicalKey::Code(KeyCode::Digit3) => self.game.cycle(2),
                    PhysicalKey::Code(KeyCode::Escape) => el.exit(),
                    _ => {}
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(s) = &self.state {
            s.window.request_redraw();
        }
    }
}

impl App {
    fn redraw(&mut self) {
        let now = self.now();
        self.steer();
        self.game.update(now);
        let Some(s) = &mut self.state else { return };
        s.gfx.receive();
        let size = (s.config.width, s.config.height);
        let camera = self.game.camera(size, s.window.scale_factor() as f32);
        self.game.build(&mut s.gfx, &camera, size, now);
        let Ok(out) = s.surface.get_current_texture() else {
            s.surface.configure(&s.gfx.device, &s.config);
            return;
        };
        let view = out.texture.create_view(&Default::default());
        s.gfx.render(&view, size, &[(&camera, &self.game.frame)]);
        out.present();

        self.fps.0 += 1;
        if self.fps.1.elapsed().as_secs_f32() >= 1.0 {
            let h = &self.game.hero;
            s.window.set_title(&format!(
                "fetih · map {} · {},{} · {} fps · {}",
                self.game.world.id,
                h.cell.x,
                h.cell.y,
                self.fps.0,
                if h.run { "run" } else { "walk" }
            ));
            self.fps = (0, Instant::now());
        }
    }
}
