mod debug;
mod effect;
mod gfx;
mod hero;
mod kit;
mod monster;
mod role;
mod skill;
mod sound;
mod text;
mod ui;
mod world;
mod zoomnum;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use glam::{IVec2, Mat4, Vec2, Vec3};
use tq::{Vfs, cursor::CursorArt, item::{is_arrow, is_bow}};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::{CursorIcon, CustomCursor, Window, WindowId};

use effect::{ArrowArt, EffectDb};
use gfx::{Camera, Frame, Gfx};
use hero::Hero;
use monster::{Kind, Monster, Rng};
use role::{Look, Model, Pose, RoleDb};
use sound::Sound;
use ui::{Gear, Hit, Inventory, Stack, Ui};
use world::World;
use zoomnum::{KillCount, ZoomNum};

const APP_NAME: &str = "Fetih Online";
const PACK_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.local/pack");

struct Args {
    client: PathBuf,
    map: u32,
    cell: Option<IVec2>,
    shot: Option<PathBuf>,
    frames: Option<PathBuf>,
    /// Adds every texture the shot loaded to this file, a path a line (`pack` bakes the
    /// interface's, `assets/ui.txt`).
    textures: Option<PathBuf>,
    hd: bool,
    size: (u32, u32),
    script: String,
    zoom: f32,
    profession: String,
    level: u8,
}

fn args() -> Result<Args> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut a = Args {
        client: PathBuf::from(home).join("Developer/co-clients/win/5939"),
        map: 1002,
        cell: None,
        shot: None,
        frames: None,
        textures: None,
        hd: true,
        size: (1280, 800),
        script: String::new(),
        zoom: 1.0,
        profession: "InternTrojan".into(),
        level: 1,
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
            "--textures" => a.textures = Some(value()?.into()),
            "--no-hd" => a.hd = false,
            "--size" => {
                let p = pair(&value()?.replace('x', ","))?;
                a.size = (p.x as u32, p.y as u32);
            }
            "--script" => a.script = value()?,
            "--zoom" => a.zoom = value()?.parse()?,
            "--class" => a.profession = value()?,
            "--level" => a.level = value()?.parse::<std::num::NonZeroU8>()?.get(),
            other => bail!(
                "unknown flag {other}\nflags: --client DIR --class NAME --level N --map ID --cell X,Y --shot OUT.png --frames DIR --no-hd --size WxH --zoom Z --script \"walk X,Y; run X,Y; jump X,Y; leap X,Y; turn X,Y; hunt; wait MS; key i|s|space|a|f1..f10|f12; press CONTROL; mouse X,Y; pointer X,Y; aim; devtext TEXT; click; altclick; rclick; down; up; esc\""
            ),
        }
    }
    Ok(a)
}

fn pair(s: &str) -> Result<IVec2> {
    let (x, y) = s.split_once(',').context("expected X,Y")?;
    Ok(IVec2::new(x.trim().parse()?, y.trim().parse()?))
}

struct GroundItem {
    item: Stack,
    cell: IVec2,
}

struct Arrow {
    target: usize,
    damage: u32,
    art: ArrowArt,
    from: Vec2,
    origin: Vec2,
    release: f64,
    launched: bool,
}

/// What a spell is cast at: a monster, a cell, or the hero (a heal, or an area around him).
#[derive(Clone, Copy, PartialEq)]
enum Aim {
    Monster(usize),
    Cell(IVec2),
    Hero,
}

/// A spell on its way: the caster's motion from `start`, its trace from `start + intone`,
/// what it lands on picked at `land` (`None` is the hero), and hurt or healed at `wound`.
struct Cast {
    id: u32,
    aim: Aim,
    from: Vec2,
    start: f64,
    flight: f64,
    land: f64,
    wound: f64,
    targets: Option<Vec<Option<usize>>>,
    wounded: bool,
    /// Its effects have played out.
    done: bool,
}

enum LandingAction {
    Attack,
    Gesture(u32),
}

impl Arrow {
    fn destination(monster: &Monster) -> Vec2 {
        monster.pos - Vec2::new(0.0, monster.lift + 60.0)
    }

    // S2DBMGetPos flies at 1600 px/s.
    fn flight(&self, to: Vec2, now: f64) -> (Vec2, f32) {
        let delta = to - self.origin;
        let length = delta.length().max(1.0);
        let travelled = ((now - self.release) as f32).max(0.0) * 1.6;
        (self.origin + delta * (travelled / length).min(1.0), travelled / length)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pointer {
    Normal,
    Attack,
    Pickup,
    Button,
}

fn cursor_art(vfs: &Vfs) -> [Option<CursorArt>; 4] {
    // Cursor.ini maps the button command (12). The other three are loaded by name.
    let ini = vfs.read("ini/Cursor.ini").unwrap_or_default();
    let button = String::from_utf8_lossy(&ini).lines().find_map(|line| {
        let mut fields = line.split_ascii_whitespace();
        let path = fields.next()?;
        fields.next()?.split('-').any(|cmd| cmd == "12").then_some(path.to_owned())
    });
    [
        "Data/Cursor/Normal.ani",
        "Data/Cursor/pk.ani",
        "Data/Cursor/pickup.ani",
        button.as_deref().unwrap_or("Data/Cursor/Button.cur"),
    ]
    .map(|path| {
        CursorArt::load(vfs, path)
            .map_err(|err| eprintln!("{path}: {err:#}"))
            .ok()
    })
}

struct Game {
    cursors: [Option<CursorArt>; 4],
    pointer: (Pointer, f64),
    vfs: Arc<Vfs>,
    db: RoleDb,
    effects: EffectDb,
    world: World,
    hero: Hero,
    model: Model,
    ui: Ui,
    debug: debug::Debug,
    sound: Sound,
    map_icons: HashMap<String, Vec<String>>,
    ground: Vec<GroundItem>,
    pickup: Option<IVec2>,
    kinds: HashMap<String, Kind>,
    monsters: Vec<Monster>,
    rng: Rng,
    /// The monster the hero is after, and the blow on its way: when it lands, and on whom.
    target: Option<usize>,
    landing_action: Option<LandingAction>,
    strike: Option<(f64, usize, Vec2)>,
    arrow: Option<Arrow>,
    /// The spell the hero walks within reach of its aim to cast.
    spell: Option<(u32, Aim)>,
    casts: Vec<Cast>,
    /// When each spell may be cast again (`CoolDown`).
    cooldowns: HashMap<u32, f64>,
    next_swing: f64,
    hunted: u32,
    kills: KillCount,
    minimap: Option<Receiver<tq::tex::Rgba>>,
    frame: Frame,
    /// Names, bars and bubbles over the scene, at full size.
    ui_frame: Frame,
    /// The windows, at `ui_scale`.
    hud_frame: Frame,
    zoom: f32,
    stats: String,
    quit: bool,
}

/// A bag to try the looks with until items drop.
const STARTER: [u32; 40] = [
    131159, 133159, 134159, 135159, 136159, 139259, 130309, 111159, 112159, 113159, 114159,
    117159, 118159, 123159, 410209, 421309, 430209, 450309, 460209, 480209, 490209, 500209,
    510309, 530309, 560309, 561309, 580309, 601309, 610309, 120259, 150259, 160249, 152279,
    900309, 420003, 360001, 380001, 1000000, 1050000, 1050000,
];
const HAIR: u32 = 321;
/// Who lives around the hero until a server says otherwise.
const SPAWNS: [&str; 4] = ["Pheasant", "Turtledove", "Robin", "Apparition"];
const SPAWN_COUNT: usize = 8;
/// The interface is `UI_HEIGHT` units tall on any screen, a unit `height / UI_HEIGHT` pixels in
/// twentieths (so a glyph size recurs), so the HUD takes the same share of every screen
/// whatever its pixels or inches; the system's scale factor only sizes the debug panel.
const UI_HEIGHT: f32 = 1060.0;
/// The world shows `WORLD_HEIGHT` of its pixels top to bottom at zoom 1, on any screen.
const WORLD_HEIGHT: f32 = 900.0;

fn ui_scale(height: u32) -> f32 {
    ((height as f32 / UI_HEIGHT) * 20.0).round().max(10.0) / 20.0
}
/// Shortest time between swings, however quick the motion.
const SWING_MS: f32 = 800.0;
const MELEE_TARGET_RANGE: i32 = 6;
const QUICK_KEYS: [KeyCode; ui::QUICK] = [KeyCode::KeyQ, KeyCode::KeyW, KeyCode::KeyE, KeyCode::KeyR, KeyCode::KeyT];

fn look(inv: &Inventory) -> Look {
    let round = |id: u32| id / 10 * 10;
    let right = inv.worn(Gear::Right);
    let left = inv.worn(Gear::Left).filter(|&id| !is_arrow(id));
    let solo = |id| match id / 1000 {
        611 => 675,
        613 => 677,
        kind => kind,
    };
    let stance = match (right, left) {
        (Some(r), Some(l)) if Gear::of(l) == Some(Gear::Left) => match r / 10_000 {
            40..=49 | 56 => 700 + r / 10_000,
            _ => solo(r),
        },
        (Some(r), Some(l)) => Gear::dual_stance(r, l).unwrap_or(solo(r)),
        (Some(r), None) => solo(r),
        (None, Some(_)) => 700,
        _ => 0,
    };
    Look {
        body: 3,
        armor: inv.worn(Gear::Body).map_or(0, round),
        head: inv.worn(Gear::Head).map_or(119_000 + HAIR, round),
        stance,
        // An accessory shows instead of what it dresses.
        right: right.map(|w| inv.worn(Gear::RightAccessory).unwrap_or(w)),
        left: left.map(|w| inv.worn(Gear::LeftAccessory).unwrap_or(w)),
    }
}

impl Game {
    fn new(args: &Args) -> Result<Self> {
        // Upscaled copies from `pack`, until the game ships with its pack.
        let vfs = Arc::new(Vfs::open(&args.client)?.with_pack(Path::new(PACK_DIR)));
        let db = RoleDb::load(&vfs)?;
        let effects = EffectDb::load(&vfs)?;
        let world = World::load(&vfs, args.map)?;
        let cell = world.nearest_walkable(args.cell.unwrap_or(IVec2::new(300, 278)));
        let mut ui = Ui::new(&vfs)?;
        ui.scale = ui_scale(args.size.1);
        let profession = ui.profession(&args.profession)
            .with_context(|| format!("unknown class {}", args.profession))?;
        let mut hero = Hero::new(&world, cell, profession, u32::from(args.level));
        let kit: Vec<u32> = STARTER.into_iter().filter(|id| ui.items.contains_key(id)).collect();
        for (slot, id) in ui.inv.bag.iter_mut().zip(kit) {
            *slot = Some(Stack { id, amount: if is_arrow(id) { 20 } else { 1 } });
        }
        for (slot, candidates) in [(Gear::Body, &[130259, 132003][..]), (Gear::Right, &[420309][..])] {
            if let Some(id) = candidates.iter().copied().find(|id| {
                ui.items.get(id).is_some_and(|item| hero.meets_requirements(item))
            }) {
                ui.inv.worn[slot as usize] = Some(Stack { id, amount: 1 });
            }
        }
        let stats = hero.stats(ui.worn_items());
        hero.hp = stats.max_hp;
        hero.mp = stats.max_mp;
        // `CHero::AddMagic` puts a new spell in the first free slot.
        hero.skills = skill::STARTER.iter().map(|&id| skill::Skill { id, level: 0 }).collect();
        for (slot, skill) in ui.quick.iter_mut().zip(&hero.skills) {
            *slot = Some(skill.id);
        }
        let model = Model::load(&vfs, &db, &look(&ui.inv))?;
        let headless = args.shot.is_some() || args.frames.is_some();
        let sound = Sound::load(&vfs, args.map, headless);
        let map_icons = tq::map::ani(
            &vfs.read("ani/MapItemIcon.Ani")
                .context("no ani/MapItemIcon.Ani")?,
        );
        let minimap = Some(bake_minimap(&vfs, &world));
        let kinds = monster::kinds(&vfs)?;
        let mut game = Self {
            cursors: cursor_art(&vfs),
            pointer: (Pointer::Normal, 0.0),
            vfs,
            db,
            effects,
            world,
            hero,
            model,
            ui,
            debug: debug::Debug::default(),
            sound,
            map_icons,
            ground: Vec::new(),
            pickup: None,
            kinds,
            monsters: Vec::new(),
            rng: Rng(0x2537),
            target: None,
            landing_action: None,
            strike: None,
            arrow: None,
            spell: None,
            casts: Vec::new(),
            cooldowns: HashMap::new(),
            next_swing: 0.0,
            hunted: 0,
            kills: KillCount::new(),
            minimap,
            frame: Frame::default(),
            ui_frame: Frame::default(),
            hud_frame: Frame::default(),
            stats: String::new(),
            quit: false,
            zoom: args.zoom,
        };
        game.debug.graphics.hd = args.hd;
        game.spawn_monsters();
        game.debug.reset_map(game.world.id, cell, game.world.tile(cell));
        Ok(game)
    }

    fn spawn_monsters(&mut self) {
        self.monsters.clear();
        self.target = None;
        self.landing_action = None;
        self.strike = None;
        self.arrow = None;
        self.spell = None;
        self.casts.clear();
        let centre = self.hero.cell;
        for name in SPAWNS.iter().cycle().take(SPAWN_COUNT) {
            let Some(kind) = self.kinds.get(*name) else { continue };
            for _ in 0..30 {
                let off = IVec2::new(self.rng.below(25) as i32 - 12, self.rng.below(25) as i32 - 12);
                let cell = centre + off;
                if off.abs().max_element() < 4
                    || !self.world.walkable(cell)
                    || self.monsters.iter().any(|m| m.cell == cell)
                    || self.world.path(centre, cell).last() != Some(&cell)
                {
                    continue;
                }
                match Monster::new(&self.vfs, &self.db, &self.world, kind, cell) {
                    Ok(m) => self.monsters.push(m),
                    Err(e) => eprintln!("{name}: {e}"),
                }
                break;
            }
        }
    }

    /// The live monster drawn under a world point, nearest its feet.
    fn monster_at(&self, p: Vec2) -> Option<usize> {
        self.monsters
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive() && m.covers(p))
            .min_by(|a, b| a.1.pos.distance_squared(p).total_cmp(&b.1.pos.distance_squared(p)))
            .map(|(i, _)| i)
    }

    /// A plain click on the map: a monster to fight, else an item to pick up.
    fn click_world(&mut self, p: Vec2) -> bool {
        self.landing_action = None;
        self.spell = None;
        if let Some(i) = self.monster_at(p) {
            self.target = Some(i);
            self.pickup = None;
            return true;
        }
        self.target = None;
        self.click_ground(p)
    }

    fn hit_monster(&mut self, i: usize, damage: u32, from: Vec2, now: f64) {
        let m = &mut self.monsters[i];
        if !m.alive() {
            return;
        }
        let dealt = damage.min(m.hp);
        let killed = m.hurt(now, damage, from, &self.world, &self.vfs, &self.db);
        let dx = self.rng.below(2 * zoomnum::SPREAD) as f32 - zoomnum::SPREAD as f32;
        m.numbers.push(ZoomNum { value: damage, start: now, dx, color: zoomnum::HERO_BLOW });
        self.sound.action(&self.vfs, m.look(), 999, if killed { 330 } else { 320 });
        self.hero.gain_exp(dealt as u64, self.ui.worn_items());
        if killed {
            self.hunted += 1;
            if self.kills.set(self.hunted, now) {
                self.sound.play(&self.vfs, "sound/KOflash.wav");
            }
            if self.target == Some(i) {
                self.target = None;
            }
        }
    }

    fn attack_range(&self, bow: Option<u32>, ammo: Option<Stack>) -> i32 {
        if let Some(bow) = bow.and_then(|id| self.ui.items.get(&id))
            && let Some(ammo) = ammo.and_then(|s| self.ui.items.get(&s.id))
        {
            return bow.attack_range.midpoint(ammo.attack_range).max(1) as i32;
        }
        hero::MELEE_RANGE
    }

    fn bow(&self) -> Option<u32> {
        self.ui.inv.worn(Gear::Right).filter(|&id| is_bow(id))
    }

    fn attack_nearest(&mut self, now: f64) -> bool {
        let range = if let Some(bow) = self.bow() {
            let Some(ammo) = self.ui.available_arrows(&self.hero) else { return false };
            self.attack_range(Some(bow), Some(ammo))
        } else {
            MELEE_TARGET_RANGE
        };
        let Some((i, _)) = self.monsters.iter().enumerate()
            .filter(|(_, m)| m.alive())
            .filter_map(|(i, m)| {
                let gap = m.cell - self.hero.cell;
                (gap.abs().max_element() <= range).then_some((i, gap.length_squared()))
            })
            .min_by_key(|&(_, distance)| distance)
        else {
            return false;
        };
        self.hero.halt();
        self.hero.stop_gesture(now);
        self.target = Some(i);
        self.spell = None;
        self.pickup = None;
        true
    }

    /// A right click: an item's use over the windows.
    fn right_click(&mut self, p: Vec2, now: f64) {
        let hit = self.ui.use_item(&self.hero);
        if hit != Hit::Missed {
            self.hit(hit, p, now);
        }
    }

    /// A spell's key, the mouse at `p`: the spell, walked to within its distance first, on the
    /// monster under the mouse, on the cell for an area spell with target flag 4, and on the
    /// hero for a heal or another area spell.
    fn aim_spell(&mut self, id: u32, p: Vec2) -> bool {
        let Some((_, magic, _)) = self.spell_rank(id) else { return false };
        let aim = match magic.sort {
            skill::HEAL => Aim::Hero,
            skill::AREA if magic.target & skill::AT_CELL != 0 => Aim::Cell(self.world.world_to_cell(p)),
            skill::AREA => Aim::Hero,
            skill::ATTACK => match self.monster_at(p) {
                Some(i) => Aim::Monster(i),
                None => return false,
            },
            _ => return false,
        };
        self.landing_action = None;
        self.pickup = None;
        self.target = None;
        self.spell = Some((id, aim));
        true
    }

    /// The hero's spell and its level's numbers.
    fn spell_rank(&self, id: u32) -> Option<(skill::Skill, &skill::Magic, &skill::Rank)> {
        let skill = *self.hero.skills.iter().find(|s| s.id == id)?;
        let magic = self.ui.magics.get(&id)?;
        Some((skill, magic, magic.ranks.get(skill.level)?))
    }

    fn aim_cell(&self, aim: Aim) -> Option<IVec2> {
        match aim {
            Aim::Monster(i) => self.monsters[i].alive().then_some(self.monsters[i].cell),
            Aim::Cell(cell) => Some(cell),
            Aim::Hero => Some(self.hero.cell),
        }
    }

    fn aim_pos(&self, aim: Aim) -> Vec2 {
        match aim {
            Aim::Monster(i) => self.monsters[i].pos,
            Aim::Cell(cell) => self.world.cell_to_world(cell),
            Aim::Hero => self.hero.pos,
        }
    }

    /// Casts the chosen spell once its aim is within reach, the hero free and the spell cool.
    fn cast_spell(&mut self, now: f64) {
        let Some((id, aim)) = self.spell else { return };
        let (Some(cell), Some((_, magic, rank))) = (self.aim_cell(aim), self.spell_rank(id)) else {
            self.spell = None;
            return;
        };
        let to = self.aim_pos(aim);
        let flight = magic.flight_ms(to.distance(self.hero.pos));
        let land = now + magic.intone_ms + flight + magic.target_delay;
        let (action, intone, wound, cooldown) = (magic.action, magic.intone_ms, magic.wound_delay, magic.cooldown);
        let (reach, mana) = (rank.distance, rank.mana);
        if (cell - self.hero.cell).abs().max_element() > reach
            || self.hero.busy()
            || now < self.next_swing
            || now < self.cooldowns.get(&id).copied().unwrap_or(0.0)
        {
            return;
        }
        self.spell = None;
        if self.hero.mp < mana {
            return;
        }
        self.hero.mp -= mana;
        self.cooldowns.insert(id, now + cooldown);
        let ms = self.hero.cast(now, to, action, &self.vfs, &self.db, &mut self.model);
        self.next_swing = now + (ms as f64).max(intone).max(SWING_MS as f64);
        self.sound.action(&self.vfs, 3, self.model.stance(), action);
        self.ui.cast(id, now, self.next_swing.max(now + cooldown));
        self.casts.push(Cast {
            id,
            aim,
            from: self.hero.pos,
            start: now,
            flight,
            land,
            wound: land + wound,
            targets: None,
            wounded: false,
            done: false,
        });
    }

    /// Where each spell on its way lands and what it does there: its power and the hero's
    /// magic attack in damage, or its power in life for a heal.
    fn spells_land(&mut self, now: f64) {
        for c in 0..self.casts.len() {
            let Cast { id, aim, land, wound, .. } = self.casts[c];
            let Some((_, magic, rank)) = self.spell_rank(id) else { continue };
            let (sort, power, reach) = (magic.sort, rank.power, rank.range);
            if self.casts[c].targets.is_none() && now >= land {
                let targets = match (sort, self.aim_cell(aim)) {
                    (skill::HEAL, _) => vec![None],
                    (skill::AREA, Some(centre)) => {
                        let mut near: Vec<usize> = (0..self.monsters.len())
                            .filter(|&i| self.monsters[i].alive() && (self.monsters[i].cell - centre).abs().max_element() <= reach)
                            .collect();
                        near.sort_by_key(|&i| (self.monsters[i].cell - centre).length_squared());
                        near.into_iter().take(28).map(Some).collect()
                    }
                    (_, Some(_)) => match aim {
                        Aim::Monster(i) => vec![Some(i)],
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                let sound = magic.sound.clone();
                self.sound.play(&self.vfs, &sound);
                self.casts[c].targets = Some(targets);
            }
            if self.casts[c].wounded || now < wound {
                continue;
            }
            self.casts[c].wounded = true;
            for target in self.casts[c].targets.clone().unwrap_or_default() {
                match target {
                    None => {
                        let max = self.hero.stats(self.ui.worn_items()).max_hp;
                        self.hero.hp = (self.hero.hp + power).min(max);
                    }
                    Some(i) => {
                        let damage = (self.hero.stats(self.ui.worn_items()).magic_attack + power).max(1);
                        let from = self.hero.pos;
                        self.hit_monster(i, damage, from, now);
                    }
                }
            }
        }
        // Done once its effects have played, or a while after where they can't be seen.
        self.casts.retain(|c| !c.done && now < c.wound + 5000.0);
    }

    fn fight(&mut self, now: f64, bow: Option<u32>, ammo: Option<Stack>, range: i32) {
        if let Some((at, i, from)) = self.strike
            && now >= at
        {
            self.strike = None;
            let monster = &self.monsters[i];
            let cell = self.world.world_to_cell(from);
            if monster.alive() && (monster.cell - cell).abs().max_element() <= hero::MELEE_RANGE {
                let s = self.hero.stats(self.ui.worn_items());
                let damage = self.rng.range(s.min_attack, s.max_attack).max(1);
                self.hit_monster(i, damage, from, now);
            }
        }
        if let Some(arrow) = &mut self.arrow {
            let monster = &self.monsters[arrow.target];
            if !monster.alive() {
                self.arrow = None;
            } else if now >= arrow.release {
                if !arrow.launched {
                    arrow.launched = true;
                    if let Some(path) = &arrow.art.sound {
                        self.sound.play(&self.vfs, path);
                    }
                }
                if arrow.flight(Arrow::destination(monster), now).1 >= 1.0 {
                    let arrow = self.arrow.take().unwrap();
                    self.hit_monster(arrow.target, arrow.damage, arrow.from, now);
                }
            }
        }
        let Some(i) = self.target else { return };
        let monster = &self.monsters[i];
        if (monster.cell - self.hero.cell).abs().max_element() > range
            || self.hero.busy()
            || now < self.next_swing
            || self.arrow.is_some()
            || (bow.is_some() && ammo.is_none())
        {
            return;
        }
        let (action, ms) = self.hero.attack(now, monster.pos, &self.vfs, &self.db, &mut self.model, &mut self.rng);
        self.next_swing = now + ms.max(SWING_MS) as f64;
        self.sound.action(&self.vfs, 3, self.model.stance(), action);
        if let Some((bow, ammo)) = bow.zip(ammo) {
            let stats = self.hero.stats(self.ui.worn_items());
            let damage = self.rng.range(stats.min_attack, stats.max_attack).max(1);
            self.ui.inv.spend_arrow();
            // CMagicEffect::ProcessArrow waits for the bow draw before launching the mesh.
            let release = now + 800.0;
            let pose = self.hero.pose(release.min(now + ms as f64), &mut self.model, &self.vfs, &self.db);
            let origin = self.model.bow_grip(&pose)
                .unwrap_or_else(|| pose.feet - Vec2::new(0.0, pose.lift + 60.0));
            self.arrow = Some(Arrow {
                target: i,
                damage,
                art: self.effects.arrow(bow, ammo.id),
                from: self.hero.pos,
                origin,
                release,
                launched: false,
            });
        } else {
            self.strike = Some((now + ms as f64 / 2.0, i, self.hero.pos));
        }
    }

    fn change_map(&mut self, map_id: u32, cell: Option<IVec2>, now: f64) -> Result<()> {
        let world = World::load(&self.vfs, map_id)?;
        let cell = match cell {
            Some(cell) => {
                anyhow::ensure!(world.tile(cell).is_some(), "Cell is outside map {map_id}");
                let landing = world.nearest_walkable(cell);
                anyhow::ensure!(world.walkable(landing), "No walkable landing cell near {},{}", cell.x, cell.y);
                landing
            }
            None => world.entry_cell().context("Map has no walkable cells")?,
        };
        self.hero.teleport(&world, cell, now);
        self.world = world;
        self.ground.clear();
        self.pickup = None;
        self.sound.set_map(&self.vfs, map_id);
        self.minimap = Some(bake_minimap(&self.vfs, &self.world));
        self.spawn_monsters();
        self.debug.reset_map(map_id, cell, self.world.tile(cell));
        Ok(())
    }

    fn update(&mut self, now: f64) {
        for m in &mut self.monsters {
            m.update(now, &self.world, &self.vfs, &self.db, &mut self.rng);
        }
        // A spell is cast from its distance, bow or not.
        let bow = self.bow().filter(|_| self.spell.is_none());
        let ammo = if bow.is_some() && self.target.is_some() && self.arrow.is_none() {
            self.ui.ready_arrows(&self.hero)
        } else {
            self.ui.inv.arrows()
        };
        let range = self.attack_range(bow, ammo);
        let mut chase = None;
        if let Some((id, aim)) = self.spell {
            match (self.aim_cell(aim), self.spell_rank(id).map(|(_, _, rank)| rank.distance)) {
                (Some(cell), Some(reach)) if (cell - self.hero.cell).abs().max_element() > reach => {
                    chase = Some((cell, reach));
                }
                (Some(_), Some(_)) => self.hero.halt(),
                _ => self.spell = None,
            }
        } else if let Some(i) = self.target {
            let target = &self.monsters[i];
            if !target.alive() || (bow.is_some() && ammo.is_none() && self.arrow.is_none()) {
                self.hero.halt();
                self.target = None;
            } else if (target.cell - self.hero.cell).abs().max_element() <= range {
                self.hero.halt();
            } else if bow.is_none() || ammo.is_some() {
                chase = Some((target.cell, range));
            }
        }
        let prev = self.hero.cell;
        if let Some(action) = self
            .hero
            .update(now, &self.world, chase, &self.vfs, &self.db, &mut self.model)
        {
            self.sound
                .action(&self.vfs, 3, self.model.stance(), action);
        }
        if self.hero.cell != prev
            && let Some(portal) = self.world.portal(prev, self.hero.cell)
            && let Err(e) = self.change_map(portal.dest_map, Some(portal.dest_cell), now)
        {
            eprintln!("portal to map {} failed: {e}", portal.dest_map);
        }
        if let Some((cell, range)) = chase
            && !self.hero.busy()
            && (cell - self.hero.cell).abs().max_element() > range
        {
            self.hero.halt();
            self.target = None;
            self.spell = None;
        }
        self.sound.update(&self.vfs, self.hero.cell, now);
        self.fight(now, bow, ammo, range);
        self.cast_spell(now);
        self.spells_land(now);
        if !self.hero.airborne() && let Some(action) = self.landing_action.take() {
            self.perform_action(action, now);
        }
        if self.kills.update(now) {
            self.sound.play(&self.vfs, "sound/KOflash.wav");
        }
        if !self.hero.busy()
            && let Some(target) = self.pickup
        {
            self.pickup = None;
            if self.hero.cell == target {
                self.try_pickup(target, now);
            }
        }
    }

    fn ground_pos(&self, cell: IVec2) -> Vec2 {
        self.world.cell_to_world(cell) - Vec2::new(0.0, self.world.stacked(cell) as f32)
    }

    /// Closest ground item within 32 px (`CMapItemManager::GetFocusItem`).
    fn ground_at(&self, world_pos: Vec2) -> Option<usize> {
        const RADIUS_SQ: f32 = 32.0 * 32.0;
        self.ground
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let d2 = self.ground_pos(g.cell).distance_squared(world_pos);
                (d2 < RADIUS_SQ).then_some((i, d2))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn drop_cell(&self, near: IVec2) -> Option<IVec2> {
        let center = if (near - self.hero.cell).abs().max_element() <= 8 {
            near
        } else {
            self.hero.cell
        };
        for r in 0i32..=4 {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx.abs() != r && dy.abs() != r {
                        continue;
                    }
                    let c = center + IVec2::new(dx, dy);
                    if self.world.walkable(c) && !self.ground.iter().any(|g| g.cell == c) {
                        return Some(c);
                    }
                }
            }
        }
        None
    }

    fn drop_item(&mut self, slot: usize, world_pos: Vec2) {
        let Some(item) = self.ui.inv.bag[slot] else {
            return;
        };
        let Some(cell) = self.drop_cell(self.world.world_to_cell(world_pos)) else {
            return;
        };
        self.ui.inv.bag[slot] = None;
        self.ground.push(GroundItem { item, cell });
        self.sound.drop_item(&self.vfs, item.id);
    }

    fn try_pickup(&mut self, cell: IVec2, now: f64) -> bool {
        let Some(i) = self.ground.iter().position(|g| g.cell == cell) else {
            return false;
        };
        let Some(slot) = self.ui.inv.bag.iter_mut().find(|s| s.is_none()) else {
            return false;
        };
        let g = self.ground.remove(i);
        *slot = Some(g.item);
        self.hero.start_pick(now, &self.vfs, &self.db, &mut self.model);
        true
    }

    fn click_ground(&mut self, world_pos: Vec2) -> bool {
        let Some(i) = self.ground_at(world_pos) else {
            return false;
        };
        let cell = self.ground[i].cell;
        self.pickup = Some(cell);
        if self.hero.cell != cell {
            self.hero.walk_to(&self.world, cell);
        } else {
            self.hero.halt();
        }
        true
    }

    fn draw_ground_item(
        map_icons: &HashMap<String, Vec<String>>,
        world: &World,
        gfx: &mut Gfx,
        f: &mut Frame,
        g: &GroundItem,
        now: f64,
    ) {
        let Some(frames) = map_icons
            .get(&g.item.id.to_string())
            .or_else(|| map_icons.get(&(3_000_000 + g.item.id).to_string()))
            .or_else(|| map_icons.get("default"))
            .filter(|fs| !fs.is_empty())
        else {
            return;
        };
        let path = &frames[(now as u64 / 100) as usize % frames.len()];
        if let Some(size) = gfx.texture_size(path) {
            let pos = (world.cell_to_world(g.cell) - Vec2::new(0.0, world.stacked(g.cell) as f32) - size / 2.0).round();
            f.sprite(path, pos, size);
        }
        for other in frames {
            gfx.texture_size(other);
        }
    }

    fn camera(&self, size: (u32, u32)) -> Camera {
        let scale = self.zoom * size.1 as f32 / WORLD_HEIGHT;
        let half = Vec2::new(size.0 as f32, size.1 as f32) / (2.0 * scale);
        let origin = ((self.hero.pos - Vec2::new(0.0, 50.0) - half) * scale).round() / scale;
        Camera { origin, scale }
    }

    fn view_size(&self, size: (u32, u32), dpi: f32) -> (u32, (u32, u32)) {
        let dock = self.debug.width(size.0, dpi);
        (dock, (size.0 - dock, size.1))
    }

    fn set_mouse(&mut self, mouse: Vec2, dock: u32) {
        self.ui.mouse = (mouse - Vec2::X * dock as f32) / self.ui.scale;
    }

    fn game_mouse(&self, camera: &Camera) -> Option<Vec2> {
        (self.ui.mouse.x >= 0.0).then(|| camera.origin + self.ui.mouse * self.ui.scale / camera.scale)
    }

    fn debug_press(&mut self, mouse: Vec2, dock: u32, dpi: f32, camera: &Camera, now: f64) -> bool {
        if self.debug.open && self.debug.inspect_key && !self.ui.over_ui() && let Some(p) = self.game_mouse(camera) {
            self.debug_inspect(p);
            return true;
        }
        if mouse.x < dock as f32 {
            self.ui.blur_chat();
            if let Some(action) = self.debug.click(mouse / dpi) {
                self.debug_action(action, now);
            }
            return true;
        }
        self.debug.blur();
        if self.debug_minimap_press(now) {
            return true;
        }
        false
    }

    fn debug_key(&mut self, code: Option<KeyCode>, text: Option<&str>, select: bool, shift: bool, repeat: bool, now: f64) -> bool {
        if code == Some(KeyCode::F12) {
            if !repeat {
                self.toggle_debug();
            }
            return true;
        }
        self.debug_field_key(code, now) || self.debug.key(code, text, select, shift)
    }

    fn build_view(&mut self, gfx: &mut Gfx, camera: &Camera, size: (u32, u32), dock: u32, dpi: f32, now: f64) {
        gfx.set_look(self.debug.graphics);
        gfx.now = now;
        let w = &self.world;
        gfx.set_water(w.id, (w.width as u32, w.height as u32), || w.water_mask());
        self.build(gfx, camera, size, now);
        let pixels = Vec2::new(size.0 as f32, size.1 as f32);
        let ui = ui_scale(size.1);
        self.build_ui(gfx, camera, pixels / ui, ui, now);
        let world_mouse = self.game_mouse(camera).filter(|_| !self.ui.over_ui());
        self.build_debug(gfx, Vec2::new(dock as f32, pixels.y) / dpi, dpi, world_mouse);
        self.draw_debug_scene(gfx, camera, pixels / dpi, dpi, world_mouse);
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
                    && let Some((_, uv)) = gfx.ground_tile(path)
                {
                    let at = w.tile_origin + tile * Vec2::new(tx as f32, ty as f32);
                    f.quad(path, at, tile + 0.5 / camera.scale, uv, [1.0; 4]);
                }
            }
        }

        f.end_ground();

        let margin = Vec2::splat(800.0);
        let visible: Vec<&world::Sprite> = w
            .sprites
            .iter()
            .filter(|s| s.pos.cmpge(view_min - margin).all() && s.pos.cmple(view_max).all())
            .collect();
        let visible_effects: Vec<&world::MapEffect> = w
            .effects
            .iter()
            .filter(|e| e.pos.cmpge(view_min - margin).all() && e.pos.cmple(view_max + margin).all())
            .collect();
        let hero_cell = self.hero.visual_cell(w);
        // The hero (None) and the monsters in view, each with the part whose base it stands on.
        let mut roles: Vec<(IVec2, Option<usize>)> = vec![(hero_cell, None)];
        for (i, m) in self.monsters.iter().enumerate() {
            if m.shown(now) && m.pos.cmpge(view_min - margin / 4.0).all() && m.pos.cmple(view_max + margin / 2.0).all() {
                roles.push((w.world_to_cell(m.pos), Some(i)));
            }
        }
        let hosts: Vec<Option<usize>> = roles
            .iter()
            .map(|(c, _)| visible.iter().position(|s| s.part && s.base.contains(*c)))
            .collect();
        let item_margin = Vec2::splat(64.0);
        let mut hosted_items: Vec<(usize, &GroundItem)> = Vec::new();
        let mut hero_items: Vec<&GroundItem> = Vec::new();
        let mut free_items: Vec<&GroundItem> = Vec::new();
        for g in &self.ground {
            let p = w.cell_to_world(g.cell) - Vec2::new(0.0, w.stacked(g.cell) as f32);
            if !(p.cmpge(view_min - item_margin).all() && p.cmple(view_max + item_margin).all()) {
                continue;
            }
            if let Some(h) = visible.iter().position(|s| s.part && s.base.contains(g.cell)) {
                hosted_items.push((h, g));
            } else if g.cell == hero_cell {
                hero_items.push(g);
            } else {
                free_items.push(g);
            }
        }
        let mut bases: Vec<world::Base> = visible.iter().map(|s| s.base).collect();
        let eff_start = bases.len();
        bases.extend(visible_effects.iter().map(|e| e.base));
        let item_start = bases.len();
        bases.extend(free_items.iter().map(|g| world::Base::new(g.cell.x, g.cell.y, (1, 1))));
        let arrow_draw = self.arrow.as_ref().filter(|arrow| arrow.launched).map(|arrow| {
            let monster = &self.monsters[arrow.target];
            let to = Arrow::destination(monster);
            let (pos, progress) = arrow.flight(to, now);
            let cell = w.world_to_cell(arrow.from.lerp(monster.pos, progress.min(1.0)));
            let slot = bases.len();
            bases.push(world::Base::new(cell.x, cell.y, (1, 1)));
            (slot, arrow, pos, role::facing(to - arrow.origin))
        });
        // Each spell's effects on whom they play (`None` the hero), from what age, and whether
        // once; then its trace in flight, at where it has got to.
        let mut cast_fx: Vec<(usize, Option<usize>, String, f64, bool)> = Vec::new();
        let mut traces: Vec<(String, Vec2, f32, f64)> = Vec::new();
        for (c, cast) in self.casts.iter().enumerate() {
            let Some(magic) = self.ui.magics.get(&cast.id) else { continue };
            let age = now - cast.start;
            // An `IntoneEffect` without an `IntoneDuration` plays once.
            if age < magic.intone_ms || magic.intone_ms == 0.0 {
                cast_fx.push((c, None, magic.intone_effect.clone(), age, magic.intone_ms == 0.0));
            }
            cast_fx.push((c, None, magic.caster_effect.clone(), age, true));
            let flown = age - magic.intone_ms;
            if !magic.trace_effect.is_empty() && flown >= 0.0 && flown < cast.flight {
                let (high, low) = magic.trace_heights;
                let from = cast.from - Vec2::new(0.0, high);
                let to = match cast.aim {
                    Aim::Monster(i) => self.monsters[i].pos,
                    Aim::Cell(cell) => w.cell_to_world(cell),
                    Aim::Hero => self.hero.pos,
                } - Vec2::new(0.0, low);
                let at = from.lerp(to, (flown / cast.flight) as f32);
                traces.push((magic.trace_effect.clone(), at, role::facing(to - from), flown));
            }
            for &target in cast.targets.iter().flatten() {
                cast_fx.push((c, target, magic.target_effect.clone(), now - cast.land, true));
            }
        }
        let mut playing = vec![false; self.casts.len()];
        let role_start = bases.len();
        // Where each role is drawn: right after its host part, or at its own base.
        let mut slots = Vec::with_capacity(roles.len());
        for (&(c, _), host) in roles.iter().zip(&hosts) {
            slots.push(host.unwrap_or_else(|| {
                bases.push(world::Base::new(c.x, c.y, (1, 1)));
                bases.len() - 1
            }));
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
                for &(h, g) in &hosted_items {
                    if h == i {
                        Self::draw_ground_item(&self.map_icons, w, gfx, f, g, now);
                    }
                }
            } else if i >= eff_start && i < item_start {
                let e = visible_effects[i - eff_start];
                self.effects.draw(&self.vfs, gfx, f, &e.name, e.pos, now);
            } else if let Some((slot, arrow, pos, angle)) = arrow_draw
                && i == slot
            {
                let age = now - arrow.release;
                for name in std::iter::once(arrow.art.model.as_str()).chain(arrow.art.trail.as_deref()) {
                    self.effects.draw_attached(
                        // ProcessArrow creates a small C3DMapSimpleObj, drawn at 65%.
                        &self.vfs, gfx, f, name, Vec3::ONE, Mat4::IDENTITY, angle, pos, 0.65, None, age,
                    );
                }
            } else if i >= item_start && i < role_start {
                Self::draw_ground_item(&self.map_icons, w, gfx, f, free_items[i - item_start], now);
            }
            for (&slot, &(_, role)) in slots.iter().zip(&roles) {
                if slot != i {
                    continue;
                }
                match role {
                    None => {
                        for g in &hero_items {
                            Self::draw_ground_item(&self.map_icons, w, gfx, f, g, now);
                        }
                        draw_hero(
                            &mut self.hero,
                            &mut self.model,
                            &mut self.effects,
                            &self.vfs,
                            &self.db,
                            gfx,
                            f,
                            now,
                        );
                        for (c, _, name, age, once) in cast_fx.iter().filter(|fx| fx.1.is_none()) {
                            if *once {
                                playing[*c] |= self.effects.draw_once(&self.vfs, gfx, f, name, self.hero.pos, *age);
                            } else {
                                self.effects.draw(&self.vfs, gfx, f, name, self.hero.pos, *age);
                            }
                        }
                    }
                    Some(i) => {
                        let m = &mut self.monsters[i];
                        let pose = m.pose(now, &self.vfs, &self.db);
                        let model = m.model();
                        model.build(&pose, &gfx.look().clone(), &mut f.role_vertices, &mut f.role_indices, &mut f.role_batches);
                        let v = &f.role_vertices;
                        let at = |i: u32| Vec2::new(v[i as usize].pos[0], v[i as usize].pos[1]);
                        let hull = f
                            .role_batches
                            .iter()
                            .filter(|b| !b.shadow)
                            .flat_map(|b| f.role_indices[b.first as usize..(b.first + b.count) as usize].as_chunks::<3>().0)
                            .map(|t| [at(t[0]), at(t[1]), at(t[2])])
                            .collect();
                        m.set_hull(hull);
                        for b in &f.role_batches {
                            gfx.texture_size(&b.texture);
                        }
                        f.take_role();
                        for (c, _, name, age, _) in cast_fx.iter().filter(|fx| fx.1 == Some(i)) {
                            playing[*c] |= self.effects.draw_once(&self.vfs, gfx, f, name, m.pos, *age);
                        }
                    }
                }
            }
        }
        for (name, pos, angle, age) in &traces {
            self.effects.draw_attached(&self.vfs, gfx, f, name, Vec3::ONE, Mat4::IDENTITY, *angle, *pos, 1.0, None, *age);
        }
        for (cast, playing) in self.casts.iter_mut().zip(playing) {
            cast.done |= cast.wounded && !playing;
        }
        // `CPlayer::Show` hands `CZoomNum` a point 100 px over the feet, and it draws 3D quads
        // there in the scene, so the zoom sizes them with everything else.
        for m in &self.monsters {
            for n in &m.numbers {
                n.draw(&self.effects, gfx, f, m.pos - Vec2::new(0.0, zoomnum::ABOVE_FEET), now);
            }
        }
    }

    /// The windows, the figure on the equipment page, then the tip.
    fn build_ui(&mut self, gfx: &mut Gfx, camera: &Camera, screen: Vec2, dpi: f32, now: f64) {
        if let Some(rx) = &self.minimap {
            if let Ok(img) = rx.try_recv() {
                gfx.upload("minimap", &img);
                self.minimap = None;
            } else {
                gfx.remove("minimap");
            }
        }
        let ui_dpi = dpi;
        let f = &mut self.hud_frame;
        self.ui.build(gfx, f, screen, ui_dpi, now, &self.world, &self.hero);
        self.ui_frame.clear();
        if self.ui.inv.worn(Gear::Right).is_some_and(is_bow) {
            self.ui.arrow_count(gfx, &mut self.ui_frame, screen, dpi);
        }
        let hero_head = ((self.hero.bubble_world_pos() - camera.origin) * camera.scale / dpi).round();
        self.ui.speech_bubble(gfx, &mut self.ui_frame, hero_head, self.hero.dir(), screen, dpi, now);
        if let Some(feet) = self.ui.figure() {
            let frames = self.model.frames(&self.vfs, &self.db, 100) as f32;
            let pose = Pose {
                action: 100,
                frame: (now as f32 / 66.0) % frames,
                facing_deg: 0.0,
                feet,
                lift: 0.0,
                ground: 0.0,
                scale: 1.0,
            };
            self.model
                .build(&pose, &gfx.look().clone(), &mut f.role_vertices, &mut f.role_indices, &mut f.role_batches);
            f.role_batches.retain(|b| !b.shadow);
            for b in &f.role_batches {
                gfx.texture_size(&b.texture);
            }
            let layer = f.take_role();
            draw_role_effects(&self.model, &pose, &mut self.effects, &self.vfs, gfx, f, layer, now);
        }
        self.ui.overlay(gfx, f, &self.hero, ui_dpi);
        let to_screen = |p: Vec2| ((p - camera.origin) * camera.scale / dpi).round();
        let world_mouse = camera.origin + self.ui.mouse * ui_dpi / camera.scale;
        let free = self.ui.mouse.x >= 0.0 && !self.ui.over_ui() && !self.ui.dragging();
        // `C2DMapItem::Show`: the name 32 px over the cell, which the zoom moves but doesn't size.
        if let Some(i) = free.then(|| self.ground_at(world_mouse)).flatten() {
            let g = &self.ground[i];
            let top = to_screen(self.world.cell_to_world(g.cell) - Vec2::new(0.0, 32.0));
            self.ui.ground_label(gfx, &mut self.ui_frame, g.item.id, top, dpi);
        }
        let focus = free.then(|| self.monster_at(world_mouse)).flatten();
        if let Some(m) = focus.map(|i| &self.monsters[i]) {
            // Over the figure's own top rather than `CPlayer::ShowLife`'s zoom height, which
            // lands in tall models and floats over small ones: the bar (`ShowLife`'s 50 × 4 px
            // and colours, zoomed), then the name, each a few pixels clear of what's under it.
            let head = to_screen(m.pos - Vec2::new(0.0, m.lift + m.height()));
            let size = (Vec2::new(50.0, 4.0) * camera.scale / dpi).round();
            let at = Vec2::new(head.x - (size.x / 2.0).round(), head.y - 4.0 - size.y);
            self.ui.block(gfx, &mut self.ui_frame, at, size, argb(0x557f7f7f));
            let fill = (size.x * m.hp as f32 / m.kind.life as f32).round();
            self.ui.block(gfx, &mut self.ui_frame, at, Vec2::new(fill, size.y), argb(0xffb80303));
            // `CPlayer::ShowName`: coloured by level against the hero's; a name too dark to read
            // gets a 0xaaaaaa shadow.
            let (hero, lv) = (self.hero.level, m.kind.level);
            let color = if lv >= hero + 5 {
                0xff000000
            } else if lv > hero {
                0xffff0000
            } else if hero < lv + 5 {
                0xffffffff
            } else {
                0xff00ff00
            };
            let shadow = if lv >= hero + 5 { 0xffaaaaaa } else { 0xff000000 };
            let top = Vec2::new(head.x, at.y - 2.0 - text::PX);
            self.ui.role_name(gfx, &mut self.ui_frame, &m.kind.name, argb(color), argb(shadow), top, dpi);
        }
        self.kills.draw(&self.effects, gfx, &mut self.ui_frame, screen, now);
        self.ui.note(gfx, &mut self.ui_frame, &self.stats, dpi);
    }

    fn pointer_frame(&mut self, camera: &Camera, now: f64) -> Option<(usize, usize)> {
        let world_mouse = self.game_mouse(camera)?;
        let kind = if self.ui.dragging() {
            Pointer::Normal
        } else if self.ui.over_button() {
            Pointer::Button
        } else if self.ui.over_ui() {
            Pointer::Normal
        } else if self.monster_at(world_mouse).is_some() {
            Pointer::Attack
        } else if self.ground_at(world_mouse).is_some() {
            Pointer::Pickup
        } else {
            Pointer::Normal
        };
        if kind != self.pointer.0 {
            self.pointer = (kind, now);
        }
        let kind = if self.cursors[kind as usize].is_some() { kind } else { Pointer::Normal };
        let art = self.cursors[kind as usize].as_ref()?;
        Some((kind as usize, art.frame_at(now - self.pointer.1)))
    }

    fn hit(&mut self, hit: Hit, world_mouse: Vec2, now: f64) {
        match hit {
            Hit::Click => self.sound.click(&self.vfs),
            Hit::ToggleRun => {
                self.hero.run = !self.hero.run;
                self.sound.click(&self.vfs);
            }
            Hit::Gear => {
                if let Ok(m) = Model::load(&self.vfs, &self.db, &look(&self.ui.inv)) {
                    self.model = m;
                }
                let stats = self.hero.stats(self.ui.worn_items());
                self.hero.clamp_vitals(&stats);
            }
            Hit::Gesture(action) => {
                self.perform_action(LandingAction::Gesture(action), now);
            }
            Hit::Walk(pos, leap) => {
                self.pickup = None;
                self.target = None;
                self.landing_action = None;
                self.hero.travel_to(pos, leap);
            }
            Hit::Drop(slot) => self.drop_item(slot, world_mouse),
            Hit::Quit => self.quit = true,
            Hit::Missed | Hit::Handled => {}
        }
    }

    fn gesture(&mut self, action: u32, now: f64) -> bool {
        if !self.hero.gesture(action, now, &self.vfs, &self.db, &mut self.model) {
            return false;
        }
        self.target = None;
        self.pickup = None;
        self.sound.action(&self.vfs, 3, self.model.stance(), action);
        true
    }

    fn perform_action(&mut self, action: LandingAction, now: f64) -> bool {
        if self.hero.airborne() {
            self.hero.halt();
            self.target = None;
            self.pickup = None;
            self.landing_action = Some(action);
            return true;
        }
        match action {
            LandingAction::Attack => self.attack_nearest(now),
            LandingAction::Gesture(action) => self.gesture(action, now),
        }
    }

    /// A key off the chat; `mouse` is where the mouse is in the world, if it's over it.
    fn shortcut(&mut self, key: KeyCode, mouse: Option<Vec2>, now: f64) -> bool {
        if self.ui.shortcuts_blocked() {
            return false;
        }
        let hit = match key {
            KeyCode::KeyI => self.ui.activate("130-1007"),
            KeyCode::KeyS => self.ui.toggle_status(),
            KeyCode::Space => return self.perform_action(LandingAction::Gesture(hero::SIT), now),
            KeyCode::KeyA => return self.perform_action(LandingAction::Attack, now),
            key if let Some(k) = QUICK_KEYS.iter().position(|&q| q == key) => {
                let (Some(id), Some(p)) = (self.ui.quick[k], mouse) else { return false };
                return self.aim_spell(id, p);
            }
            _ => return false,
        };
        self.hit(hit, Vec2::ZERO, now);
        false
    }
}

/// A client colour, `0xAARRGGBB`.
fn argb(c: u32) -> [f32; 4] {
    let ch = |s: u32| ((c >> s) & 0xff) as f32 / 255.0;
    [ch(16), ch(8), ch(0), ch(24)]
}

fn bake_minimap(vfs: &Arc<Vfs>, world: &World) -> Receiver<tq::tex::Rgba> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (vfs, tw, th, tiles) = (vfs.clone(), world.tiles_w, world.tiles_h, world.tiles.clone());
    std::thread::spawn(move || {
        let _ = tx.send(world::bake_minimap(&vfs, tw, th, &tiles));
    });
    rx
}

#[allow(clippy::too_many_arguments)]
fn draw_hero(
    hero: &mut Hero,
    model: &mut Model,
    effects: &mut EffectDb,
    vfs: &Vfs,
    db: &RoleDb,
    gfx: &mut Gfx,
    f: &mut Frame,
    now: f64,
) {
    let pose = hero.pose(now, model, vfs, db);
    let layer = draw_model(model, &pose, gfx, f);
    draw_role_effects(model, &pose, effects, vfs, gfx, f, layer, now);
}

fn draw_model(model: &mut Model, pose: &Pose, gfx: &mut Gfx, f: &mut Frame) -> u32 {
    model.build(pose, &gfx.look().clone(), &mut f.role_vertices, &mut f.role_indices, &mut f.role_batches);
    for b in &f.role_batches {
        gfx.texture_size(&b.texture);
    }
    f.take_role()
}

#[allow(clippy::too_many_arguments)]
fn draw_role_effects(
    model: &Model,
    pose: &Pose,
    effects: &mut EffectDb,
    vfs: &Vfs,
    gfx: &mut Gfx,
    f: &mut Frame,
    layer: u32,
    now: f64,
) {
    let origin = Vec2::new(pose.feet.x, pose.feet.y - pose.lift);
    for (part, id) in model.glow_parts() {
        let Some(id) = id else { continue };
        for eff in effects.role_effects(model.look(), pose.action, id) {
            let (p, dummy) = match &eff.attach {
                Some((p, d)) => (p.as_str(), Some(d.as_str())),
                None => (part, None),
            };
            let parent = model.part_matrix(p, dummy);
            effects.draw_attached(
                vfs,
                gfx,
                f,
                &eff.name,
                eff.scale,
                parent,
                pose.facing_deg,
                origin,
                pose.scale,
                Some(layer),
                now,
            );
        }
    }
}

fn main() -> Result<()> {
    let args = args()?;
    #[cfg(target_os = "macos")]
    if args.shot.is_none() && args.frames.is_none() {
        launch_macos_bundle()?;
    }
    let mut game = Game::new(&args)?;
    if args.shot.is_some() || args.frames.is_some() {
        return headless(&args, &mut game);
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSProcessInfo, NSString};

        // Winit builds the About, Hide, and Quit labels from NSProcessInfo.
        unsafe { NSProcessInfo::processInfo().setProcessName(&NSString::from_str(APP_NAME)) };
    }
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App {
        game,
        state: None,
        start: Instant::now(),
        mouse: Vec2::ZERO,
        held: false,
        mods: ModifiersState::empty(),
        fps: (0, 0.0, 0.0, 0.0),
    };
    event_loop.run_app(&mut app)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn launch_macos_bundle() -> Result<()> {
    use std::os::unix::{fs::symlink, process::CommandExt};

    let executable = std::env::current_exe()?;
    if executable.ancestors().nth(3).and_then(Path::extension) == Some("app".as_ref()) {
        return Ok(());
    }

    // Launch Services takes the Dock and Cmd-Tab name from the enclosing app bundle.
    let contents = executable
        .parent()
        .context("client executable has no parent directory")?
        .join(format!("{APP_NAME}.app/Contents"));
    let binaries = contents.join("MacOS");
    std::fs::create_dir_all(&binaries)?;
    let pid = std::process::id();
    let plist = contents.join(format!("Info.{pid}.plist"));
    std::fs::write(&plist, include_bytes!("../Info.plist"))?;
    std::fs::rename(plist, contents.join("Info.plist"))?;

    let link = binaries.join(format!("client.{pid}"));
    let bundled = binaries.join("client");
    symlink(executable, &link)?;
    std::fs::rename(link, &bundled)?;
    Err(std::process::Command::new(bundled)
        .args(std::env::args_os().skip(1))
        .exec())
    .context("launch Fetih Online.app")
}

fn headless(args: &Args, game: &mut Game) -> Result<()> {
    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).context("no GPU")?;
    let (device, queue) = gfx::device(&adapter)?;
    let mut gfx = Gfx::new(device, queue, game.vfs.clone());
    let mut commands: Vec<(String, Option<String>, Vec<i32>)> = args
        .script
        .split(';')
        .filter_map(|c| {
            let trimmed = c.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (name, rest) = match trimmed.split_once(char::is_whitespace) {
                Some((n, r)) => (n.to_string(), Some(r.trim().to_string())),
                None => (trimmed.to_string(), None),
            };
            let nums = rest
                .iter()
                .flat_map(|s| s.split(','))
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            Some((name, rest, nums))
        })
        .collect();
    commands.reverse();
    let dt = 1000.0 / 144.0;
    let mut now = 0.0f64;
    let mut wait_until = 0.0;
    let mut index = 0;
    let mut show_cursor = false;
    let mut mouse = Vec2::ZERO;
    let mut held = false;
    if let Some(dir) = &args.frames {
        std::fs::create_dir_all(dir)?;
    }
    while !game.quit {
        let idle = !game.hero.busy()
            && game.target.is_none()
            && game.arrow.is_none()
            && game.spell.is_none()
            && game.casts.is_empty();
        if now >= wait_until && commands.is_empty() {
            held = false;
            if idle {
                break;
            }
        }
        let input_command = commands.last().is_some_and(|(name, _, _)| {
            matches!(name.as_str(), "mouse" | "pointer" | "aim" | "devtext" | "click" | "altclick" | "down" | "up" | "key")
                || (held && name == "wait")
        });
        if now >= wait_until && (input_command || idle)
            && let Some((name, text, n)) = commands.pop()
        {
            let target = IVec2::new(*n.first().unwrap_or(&0), *n.get(1).unwrap_or(&0));
            let (dock, viewport) = game.view_size(args.size, 1.0);
            let camera = game.camera(viewport);
            game.set_mouse(mouse, dock);
            match name.as_str() {
                "walk" | "run" => {
                    game.hero.run = name == "run";
                    game.hero.walk_to(&game.world, target);
                }
                "jump" => game.hero.jump_to(target),
                "leap" => game.hero.travel_to(game.world.cell_to_world(target), true),
                "esc" => {
                    if !game.debug_key(Some(KeyCode::Escape), None, false, false, false, now) {
                        game.ui.toggle_exit();
                    }
                }
                "turn" => game.hero.turn_to(game.world.cell_to_world(target)),
                "key" => {
                    let name = text.as_deref().unwrap_or_default();
                    let key = match name {
                        "i" => KeyCode::KeyI,
                        "s" => KeyCode::KeyS,
                        "space" => KeyCode::Space,
                        "a" => KeyCode::KeyA,
                        "q" => KeyCode::KeyQ,
                        "w" => KeyCode::KeyW,
                        "e" => KeyCode::KeyE,
                        "r" => KeyCode::KeyR,
                        "t" => KeyCode::KeyT,
                        "f12" => KeyCode::F12,
                        "enter" => KeyCode::Enter,
                        "up" => KeyCode::ArrowUp,
                        "down" => KeyCode::ArrowDown,
                        _ => bail!("unknown shortcut {name}"),
                    };
                    if game.debug_key(Some(key), None, false, false, false, now) || game.shortcut(key, game.game_mouse(&camera), now) {
                        held = false;
                    }
                }
                "press" => {
                    let key = text.unwrap_or_default();
                    let hit = game.ui.activate(&key);
                    game.hit(hit, Vec2::ZERO, now);
                }
                "say" => {
                    game.ui.focus_chat();
                    game.ui.chat_text(&text.unwrap_or_default());
                    game.ui.submit_chat(&game.hero.name, now);
                }
                "type" => {
                    game.ui.focus_chat();
                    game.ui.chat_text(&text.unwrap_or_default());
                }
                "devtext" => {
                    anyhow::ensure!(game.debug_key(None, text.as_deref(), false, false, false, now), "No focused developer field");
                }
                "mouse" | "pointer" => {
                    mouse = if name == "mouse" { target.as_vec2() * game.ui.scale + Vec2::X * dock as f32 } else { target.as_vec2() };
                    game.set_mouse(mouse, dock);
                    show_cursor = true;
                    game.build_view(&mut gfx, &camera, viewport, dock, 1.0, now);
                    game.pointer_frame(&camera, now);
                }
                "aim" => {
                    let hero = game.hero.pos;
                    if let Some(m) = game.monsters.iter().filter(|m| m.alive())
                        .min_by(|a, b| a.pos.distance_squared(hero).total_cmp(&b.pos.distance_squared(hero)))
                    {
                        let body = m.pos - Vec2::new(0.0, m.lift + m.height() / 2.0);
                        mouse = (body - camera.origin) * camera.scale + Vec2::X * dock as f32;
                        game.set_mouse(mouse, dock);
                        show_cursor = true;
                        // Drawn, the monster has the shape a key's spell finds it by.
                        game.build_view(&mut gfx, &camera, viewport, dock, 1.0, now);
                    }
                }
                "rdown" => {
                    game.ui.press_rows();
                }
                "rup" => game.ui.release_rows(),
                "rclick" => {
                    if let Some(pos) = game.game_mouse(&camera) {
                        game.build_view(&mut gfx, &camera, viewport, dock, 1.0, now);
                        game.right_click(pos, now);
                    }
                }
                "down" | "up" | "click" | "altclick" => {
                    game.debug.inspect_key = name == "altclick";
                    let world_mouse = game.game_mouse(&camera);
                    game.build_view(&mut gfx, &camera, viewport, dock, 1.0, now);
                    if name != "up" {
                        if game.debug_press(mouse, dock, 1.0, &camera, now) {
                            held = false;
                        } else if let Some(pos) = world_mouse {
                            let hit = game.ui.press();
                            if hit == Hit::Missed {
                                if !game.click_world(pos) {
                                    game.pickup = None;
                                    game.target = None;
                                    game.hero.walk_to_point(pos);
                                    held = name == "down";
                                }
                            } else {
                                game.hit(hit, pos, now);
                            }
                        }
                    }
                    if name != "down" {
                        held = false;
                        if !game.debug_release(world_mouse) {
                            if let Some(pos) = world_mouse {
                                game.build_view(&mut gfx, &camera, viewport, dock, 1.0, now);
                                let hit = game.ui.release(&game.hero);
                                game.hit(hit, pos, now);
                            } else {
                                game.ui.cancel_pointer();
                            }
                        }
                    }
                    if show_cursor {
                        game.pointer_frame(&camera, now);
                    }
                }
                "hp" => {
                    let stats = game.hero.stats(game.ui.worn_items());
                    game.hero.hp = n.first().copied().unwrap_or(0).max(0) as u32;
                    game.hero.clamp_vitals(&stats);
                }
                "mp" => {
                    let stats = game.hero.stats(game.ui.worn_items());
                    game.hero.mp = n.first().copied().unwrap_or(0).max(0) as u32;
                    game.hero.clamp_vitals(&stats);
                }
                "exp" => {
                    let amount = n.first().copied().unwrap_or(0).max(0) as u64;
                    game.hero.gain_exp(amount, game.ui.worn_items());
                }
                "level" => {
                    let level = n.first().copied().unwrap_or(1).max(1) as u32;
                    if game.ui.worn_items().any(|item| item.level > level) {
                        bail!("remove equipment that requires a higher level first");
                    }
                    game.hero.level = level;
                    let stats = game.hero.stats(game.ui.worn_items());
                    game.hero.hp = stats.max_hp;
                    game.hero.mp = stats.max_mp;
                }
                "hunt" => {
                    game.spell = None;
                    let hero = game.hero.pos;
                    game.target = (0..game.monsters.len())
                        .filter(|&i| game.monsters[i].alive())
                        .min_by(|&a, &b| {
                            let d = |i: usize| game.monsters[i].pos.distance_squared(hero);
                            d(a).total_cmp(&d(b))
                        });
                }
                "wait" => wait_until = now + n.first().copied().unwrap_or(0) as f64,
                other => bail!("unknown script command {other}"),
            }
        }
        let (dock, viewport) = game.view_size(args.size, 1.0);
        game.set_mouse(mouse, dock);
        if held && let Some(pos) = game.game_mouse(&game.camera(viewport)) {
            game.hero.walk_to_point(pos);
        }
        game.update(now);
        if let Some(dir) = &args.frames {
            let img = settle(&mut gfx, game, args.size, now, show_cursor)?;
            img.save(dir.join(format!("{index:05}.png")))?;
            index += 1;
        }
        now += dt;
        if now > 600_000.0 {
            bail!("script did not finish");
        }
    }
    if let Some(out) = &args.shot {
        settle(&mut gfx, game, args.size, now, show_cursor)?.save(out)?;
        if let Some(list) = &args.textures {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().create(true).append(true).open(list)?;
            for path in gfx.loaded() {
                writeln!(file, "{path}")?;
            }
        }
        println!(
            "{} on map {} at cell {},{}",
            out.display(),
            game.world.id,
            game.hero.cell.x,
            game.hero.cell.y
        );
    }
    Ok(())
}

/// Renders once every texture the view needs has loaded.
fn settle(
    gfx: &mut Gfx,
    game: &mut Game,
    size: (u32, u32),
    now: f64,
    show_cursor: bool,
) -> Result<image::RgbaImage> {
    let (dock, viewport) = game.view_size(size, 1.0);
    let camera = game.camera(viewport);
    let start = Instant::now();
    loop {
        gfx.receive();
        game.build_view(gfx, &camera, viewport, dock, 1.0, now);
        if gfx.loading() == 0 && game.minimap.is_none() || start.elapsed().as_secs() > 5 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    game.build_view(gfx, &camera, viewport, dock, 1.0, now);
    let debug = Camera { origin: Vec2::ZERO, scale: 1.0 };
    let ui = Camera { origin: Vec2::ZERO, scale: ui_scale(size.1) };
    let mut image = gfx.screenshot(size, &[(&camera, &game.frame), (&ui, &game.ui_frame), (&ui, &game.hud_frame), (&debug, &game.debug.frame)], dock)?;
    if show_cursor && let Some((kind, index)) = game.pointer_frame(&camera, now) {
        let frame = &game.cursors[kind].as_ref().unwrap().frames[index];
        let pos = (game.ui.mouse * game.ui.scale + Vec2::X * dock as f32).round();
        image::imageops::overlay(
            &mut image,
            &frame.image,
            pos.x as i64 - i64::from(frame.hotspot[0]),
            pos.y as i64 - i64::from(frame.hotspot[1]),
        );
    }
    Ok(image)
}

struct WindowState {
    cursors: [Vec<CustomCursor>; 4],
    cursor: Option<(usize, usize)>,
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
    mods: ModifiersState,
    fps: (u32, f64, f64, f64),
}

impl App {
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    fn cursor_world(&self) -> Option<Vec2> {
        let s = self.state.as_ref()?;
        let size = (s.config.width, s.config.height);
        let dpi = s.window.scale_factor() as f32;
        let (dock, viewport) = self.game.view_size(size, dpi);
        let p = self.mouse - Vec2::X * dock as f32;
        let camera = self.game.camera(viewport);
        (p.x >= 0.0).then(|| camera.origin + p / camera.scale)
    }

    fn click(&mut self) {
        let Some(pos) = self.cursor_world() else {
            return;
        };
        let g = &mut self.game;
        g.pickup = None;
        g.target = None;
        g.landing_action = None;
        if self.mods.shift_key() {
            g.hero.turn_to(pos);
        } else if self.mods.control_key() || self.mods.super_key() {
            g.hero.jump_to(g.world.world_to_cell(pos));
        } else {
            g.hero.walk_to_point(pos);
        }
    }

    fn steer(&mut self) {
        if !self.held || self.mods.shift_key() {
            return;
        }
        let jump = self.mods.control_key() || self.mods.super_key();
        if jump {
            if !self.game.hero.busy() {
                self.click();
            }
        } else if let Some(pos) = self.cursor_world() {
            self.game.hero.walk_to_point(pos);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title(APP_NAME)
            .with_inner_size(winit::dpi::LogicalSize::new(1280, 800))
            .with_min_inner_size(winit::dpi::LogicalSize::new(660, 590))
            .with_maximized(true);
        let icon = std::fs::read(Path::new(PACK_DIR).join("icon.png")).ok();
        #[cfg(target_os = "macos")]
        if let Some(icon) = icon {
            use objc2_app_kit::{NSApplication, NSImage, NSImageNameApplicationIcon};
            use objc2_foundation::{MainThreadMarker, NSData};

            let main_thread = MainThreadMarker::new().expect("AppKit main thread");
            let data = NSData::with_bytes(&icon);
            if let Some(icon) = NSImage::initWithData(main_thread.alloc(), &data) {
                // SAFETY: The application and image are accessed on the AppKit main thread.
                unsafe {
                    icon.setName(Some(NSImageNameApplicationIcon));
                    NSApplication::sharedApplication(main_thread).setApplicationIconImage(Some(&icon));
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let attributes = if let Some(image) = icon.and_then(|png| {
            image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok()
        }) {
            let make_icon = |size| {
                let pixels = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
                winit::window::Icon::from_rgba(pixels.into_rgba8().into_raw(), size, size)
                    .expect("window icon")
            };
            #[cfg(target_os = "windows")]
            {
                use winit::platform::windows::WindowAttributesExtWindows;

                attributes
                    .with_window_icon(Some(make_icon(32)))
                    .with_taskbar_icon(Some(make_icon(256)))
            }
            #[cfg(not(target_os = "windows"))]
            attributes.with_window_icon(Some(make_icon(128)))
        } else {
            attributes
        };
        let window = Arc::new(el.create_window(attributes).expect("window"));
        let instance = wgpu::Instance::default();
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("adapter");
        let (device, queue) = gfx::device(&adapter).expect("device");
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
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let gfx = Gfx::new(device, queue, self.game.vfs.clone());
        let cursors = std::array::from_fn(|kind| {
            self.game.cursors[kind].iter().flat_map(|art| &art.frames).map(|frame| {
                let src = CustomCursor::from_rgba(
                    frame.image.as_raw().clone(),
                    frame.image.width() as u16,
                    frame.image.height() as u16,
                    frame.hotspot[0],
                    frame.hotspot[1],
                ).expect("client cursor");
                el.create_custom_cursor(src)
            }).collect()
        });
        self.state = Some(WindowState {
            cursors,
            cursor: None,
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
                // macOS reports a passing size far past any texture while it goes full screen.
                if let Some(s) = &mut self.state {
                    let max = s.gfx.device.limits().max_texture_dimension_2d;
                    s.config.width = size.width.clamp(1, max);
                    s.config.height = size.height.clamp(1, max);
                    s.surface.configure(&s.gfx.device, &s.config);
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.game.debug.inspect_key = self.mods.alt_key();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.mouse = Vec2::new(position.x as f32, position.y as f32);
                if let Some(s) = &self.state {
                    let dpi = s.window.scale_factor() as f32;
                    let dock = self.game.debug.width(s.config.width, dpi);
                    self.game.set_mouse(self.mouse, dock);
                }
            }
            WindowEvent::CursorLeft { .. } | WindowEvent::Focused(false) => {
                self.mouse = -Vec2::ONE;
                self.held = false;
                self.game.ui.cancel_pointer();
                self.game.debug.cancel_drag();
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let now = self.now();
                let Some(s) = &self.state else { return };
                let dpi = s.window.scale_factor() as f32;
                let (dock, size) = self.game.view_size((s.config.width, s.config.height), dpi);
                let camera = self.game.camera(size);
                self.game.set_mouse(self.mouse, dock);
                let world_mouse = self.game.game_mouse(&camera);
                if state == ElementState::Pressed {
                    if self.game.debug_press(self.mouse, dock, dpi, &camera, now) {
                        self.held = false;
                        return;
                    }
                    let Some(world_mouse) = world_mouse else { return };
                    let hit = self.game.ui.press();
                    if hit == Hit::Missed {
                        let plain = !self.mods.shift_key()
                            && !self.mods.control_key()
                            && !self.mods.super_key();
                        if plain && self.game.click_world(world_mouse) {
                            self.held = false;
                        } else {
                            self.held = true;
                            self.click();
                        }
                    } else {
                        self.held = false;
                        let hit = match hit {
                            Hit::Walk(p, _) => Hit::Walk(p, self.mods.control_key() || self.mods.super_key()),
                            hit => hit,
                        };
                        self.game.hit(hit, world_mouse, now);
                    }
                } else {
                    self.held = false;
                    if self.game.debug_release(world_mouse) {
                        return;
                    }
                    if let Some(world_mouse) = world_mouse {
                        let hit = self.game.ui.release(&self.game.hero);
                        self.game.hit(hit, world_mouse, now);
                    } else {
                        self.game.ui.cancel_pointer();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                let now = self.now();
                let Some(world_mouse) = self.cursor_world() else { return };
                if !self.game.ui.press_rows() {
                    self.game.right_click(world_mouse, now);
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Right,
                ..
            } => self.game.ui.release_rows(),
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y.signum() as i32,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 20.0).round() as i32,
                };
                if self.cursor_world().is_none() {
                    if let Some(s) = &self.state {
                        self.game.debug.scroll(self.mouse / s.window.scale_factor() as f32, lines);
                    }
                    return;
                }
                if lines != 0 && self.game.ui.scroll_chat(lines) {
                    return;
                }
                let d = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 0.1,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 * 0.002,
                };
                self.game.zoom = (self.game.zoom * (1.0 + d)).clamp(0.5, 3.0);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let code = match event.physical_key {
                    PhysicalKey::Code(code) => Some(code),
                    _ => None,
                };
                if code == Some(KeyCode::KeyI) && self.mods.super_key() && self.mods.alt_key() {
                    if !event.repeat {
                        self.game.toggle_debug();
                    }
                    self.held = false;
                    return;
                }
                let select = self.mods.control_key() || self.mods.super_key();
                let text = (!select && !self.mods.alt_key()).then_some(event.text.as_deref()).flatten();
                if self.game.debug_key(code, text, select, self.mods.shift_key(), event.repeat, self.now()) {
                    self.held = false;
                    return;
                }
                if self.game.ui.chat_focused() {
                    if let PhysicalKey::Code(code) = event.physical_key {
                        let now = self.now();
                        if self.game.ui.chat_key(code, &self.game.hero.name, now) {
                            self.game.sound.click(&self.game.vfs);
                        }
                        if matches!(
                            code,
                            KeyCode::Escape
                                | KeyCode::Enter
                                | KeyCode::NumpadEnter
                                | KeyCode::Tab
                                | KeyCode::Backspace
                                | KeyCode::Delete
                                | KeyCode::ArrowLeft
                                | KeyCode::ArrowRight
                                | KeyCode::Home
                                | KeyCode::End
                        ) {
                            return;
                        }
                    }
                    if !self.mods.control_key()
                        && !self.mods.super_key()
                        && !self.mods.alt_key()
                        && let Some(t) = event.text.as_deref()
                    {
                        self.game.ui.chat_text(t);
                    }
                } else if !event.repeat {
                    match event.physical_key {
                        PhysicalKey::Code(KeyCode::Escape) => self.game.ui.toggle_exit(),
                        PhysicalKey::Code(KeyCode::Enter | KeyCode::NumpadEnter) => {
                            self.game.ui.focus_chat();
                        }
                        PhysicalKey::Code(code)
                            if !self.mods.control_key() && !self.mods.super_key() && !self.mods.alt_key() =>
                        {
                            if self.game.shortcut(code, self.cursor_world(), self.now()) {
                                self.held = false;
                            }
                        }
                        _ => {}
                    }
                }
            }
            WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
        if self.game.quit {
            el.exit();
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
        let Some(s) = &mut self.state else { return };
        // Waiting for the drawable first keeps `now` in step with the display.
        let Ok(out) = s.surface.get_current_texture() else {
            s.surface.configure(&s.gfx.device, &s.config);
            return;
        };
        let now = self.now();
        self.steer();
        self.game.update(now);
        let Some(s) = &mut self.state else { return };
        s.gfx.receive();
        let size = (s.config.width, s.config.height);
        let dpi = s.window.scale_factor() as f32;
        let (dock, viewport) = self.game.view_size(size, dpi);
        self.game.set_mouse(self.mouse, dock);
        let camera = self.game.camera(viewport);
        self.game.build_view(&mut s.gfx, &camera, viewport, dock, dpi, now);
        let cursor = self.game.pointer_frame(&camera, now);
        if s.cursor != cursor {
            if let Some((kind, index)) = cursor {
                s.window.set_cursor(s.cursors[kind][index].clone());
            } else {
                s.window.set_cursor(CursorIcon::Default);
            }
            s.cursor = cursor;
        }
        let ui = Camera { origin: Vec2::ZERO, scale: ui_scale(viewport.1) };
        let debug = Camera { origin: Vec2::ZERO, scale: dpi };
        let view = out.texture.create_view(&Default::default());
        s.gfx.render(&view, size, &[(&camera, &self.game.frame), (&ui, &self.game.ui_frame), (&ui, &self.game.hud_frame), (&debug, &self.game.debug.frame)], dock);
        out.present();

        // Frames and the slowest one, each second; the title stays put, as setting it costs a hitch.
        let (frames, since, worst, last) = &mut self.fps;
        *frames += 1;
        *worst = worst.max(now - *last);
        *last = now;
        if now - *since >= 1000.0 {
            self.game.stats = format!("{frames} fps, slowest {worst:.0} ms");
            (*frames, *since, *worst) = (0, now, 0.0);
        }
    }
}

#[cfg(test)]
fn test_game() -> Option<Game> {
    let client = PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
        .join("Developer/co-clients/win/5939");
    if !client.join("c3.wdf").exists() {
        return None;
    }
    Some(Game::new(&Args {
        client,
        map: 1002,
        cell: None,
        shot: Some(PathBuf::new()),
        frames: None,
        textures: None,
        hd: false,
        size: (960, 600),
        script: String::new(),
        zoom: 1.0,
        profession: "InternTrojan".into(),
        level: 1,
    }).unwrap())
}

#[test]
fn sit_persists_until_the_attack_shortcut_picks_a_live_target_within_six_paces() {
    let Some(mut game) = test_game() else { return };
    game.monsters.truncate(4);
    let origin = game.hero.cell;
    for (monster, gap) in game.monsters.iter_mut().zip([1, 7, 6, 5]) {
        monster.cell = origin + IVec2::new(gap, 0);
    }
    game.monsters[0].hp = 0;
    game.monsters[2].hp = 0;
    game.monsters[3].hp = 0;

    game.ui.focus_chat();
    assert!(!game.shortcut(KeyCode::Space, None, 0.0));
    game.ui.chat_key(KeyCode::Escape, &game.hero.name, 0.0);
    assert!(game.shortcut(KeyCode::Space, None, 0.0));
    game.update(2000.0);
    assert_eq!(game.hero.pose(2000.0, &mut game.model, &game.vfs, &game.db).action, hero::SIT);
    assert!(!game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert!(game.target.is_none());

    game.monsters[2].hp = 1;
    assert!(game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert_eq!(game.target, Some(2));
    assert_ne!(game.hero.pose(2000.0, &mut game.model, &game.vfs, &game.db).action, hero::SIT);
    game.monsters[3].hp = 1;
    assert!(game.shortcut(KeyCode::KeyA, None, 2000.0));
    assert_eq!(game.target, Some(3));
}

#[test]
fn airborne_attack_selects_from_the_landing_cell_with_current_monster_positions() {
    let Some(mut game) = test_game() else { return };
    let origin = game.hero.cell;
    let landing = origin + IVec2::new(7, 0);
    assert_eq!(game.world.jump_target(origin, landing), Some(landing));
    game.hero.jump_to(landing);
    game.update(0.0);
    assert!(game.hero.airborne());
    assert_eq!(game.hero.cell, origin);

    game.monsters.truncate(4);
    for (monster, cell) in game.monsters.iter_mut().zip([
        origin + IVec2::Y,
        landing,
        landing + IVec2::Y,
        landing + IVec2::Y * 2,
    ]) {
        monster.cell = cell;
        monster.pos = game.world.cell_to_world(cell);
        monster.hp = 100;
        monster.hurt(1.0, 1, monster.pos, &game.world, &game.vfs, &game.db);
    }
    assert!(game.shortcut(KeyCode::KeyA, None, 1.0));
    assert!(game.target.is_none());
    game.monsters[1].cell = origin;
    game.monsters[1].pos = game.world.cell_to_world(origin);
    game.monsters[2].hp = 0;

    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
    assert_eq!(game.target, Some(3));
}

#[test]
fn airborne_space_sits_at_touchdown_and_replaces_the_queued_attack() {
    let Some(mut game) = test_game() else { return };
    let landing = game.hero.cell + IVec2::new(7, 0);
    game.hero.jump_to(landing);
    game.update(0.0);
    assert!(game.hero.airborne());
    assert!(game.shortcut(KeyCode::KeyA, None, 1.0));
    assert!(game.shortcut(KeyCode::Space, None, 2.0));
    game.update(10.0);
    assert!(game.hero.airborne());
    assert_ne!(game.hero.pose(10.0, &mut game.model, &game.vfs, &game.db).action, hero::SIT);

    game.update(2000.0);
    assert_eq!(game.hero.cell, landing);
    assert!(game.target.is_none());
    let pose = game.hero.pose(2000.0, &mut game.model, &game.vfs, &game.db);
    assert_eq!((pose.action, pose.frame), (hero::SIT, 0.0));
}

#[test]
fn melee_strike_misses_a_monster_that_moves_out_of_reach() {
    let Some(mut game) = test_game() else { return };
    game.monsters.truncate(1);
    let monster = &mut game.monsters[0];
    monster.cell = game.hero.cell + IVec2::Y;
    monster.pos = game.world.cell_to_world(monster.cell);
    assert!(game.shortcut(KeyCode::KeyA, None, 0.0));
    game.update(0.0);
    let (impact, _, _) = game.strike.unwrap();

    let monster = &mut game.monsters[0];
    let hp = monster.hp;
    monster.cell += IVec2::Y * 5;
    monster.pos = game.world.cell_to_world(monster.cell);
    game.update(impact);
    assert_eq!(game.monsters[0].hp, hp);
    assert!(game.strike.is_none());
}

#[test]
fn last_arrow_hits_after_flight_and_the_bow_stops_when_empty() {
    let Some(mut game) = test_game() else { return };
    game.hero.profession = game.ui.profession("InternArcher").unwrap();
    let bow = 500209;
    let ammo = Stack { id: 1050000, amount: 1 };
    game.ui.inv.worn[Gear::Right as usize] = Some(Stack { id: bow, amount: 1 });
    game.ui.inv.bag = [None; ui::BAG];
    game.ui.inv.bag[0] = Some(ammo);
    game.model = Model::load(&game.vfs, &game.db, &look(&game.ui.inv)).unwrap();

    let origin = game.hero.cell;
    let target = 0;
    assert_eq!(game.attack_range(Some(bow), Some(ammo)), 23);
    game.monsters.truncate(1);
    game.monsters[target].cell = origin + IVec2::new(24, 0);
    assert!(!game.shortcut(KeyCode::KeyA, None, 0.0));
    assert_eq!(game.ui.inv.bag[0], Some(ammo));
    assert!(game.ui.inv.arrows().is_none());

    game.monsters[target].cell = origin + IVec2::new(23, 0);
    game.monsters[target].pos = game.world.cell_to_world(game.monsters[target].cell);
    game.monsters[target].hp = 10_000;
    assert!(game.shortcut(KeyCode::KeyA, None, 0.0));
    assert_eq!(game.target, Some(target));
    game.update(0.0);
    let arrow = game.arrow.as_ref().unwrap();
    assert_eq!(arrow.release, 800.0);
    assert_eq!(arrow.art.trail.as_deref(), Some("arrow500209"));
    let pose = game.hero.pose(arrow.release, &mut game.model, &game.vfs, &game.db);
    let to = Arrow::destination(&game.monsters[target]);
    assert_eq!(arrow.flight(to, arrow.release).0, game.model.bow_grip(&pose).unwrap());
    assert_eq!(game.hero.cell, origin);
    assert!(game.ui.inv.bag[0].is_none() && game.ui.inv.arrows().is_none());

    game.update(800.0);
    assert!(game.arrow.as_ref().unwrap().launched);
    assert_eq!(game.monsters[target].hp, 10_000);

    game.update(2000.0);
    assert!(game.arrow.is_none());
    assert!(game.monsters[target].hp < 10_000);
    let hp = game.monsters[target].hp;
    game.update(2010.0);
    assert!(game.target.is_none() && game.strike.is_none());
    assert_eq!(game.monsters[target].hp, hp);
    assert_eq!(game.hero.cell, origin);
}

#[test]
fn a_skill_key_casts_its_slot_on_the_monster_under_the_mouse() {
    let Some(mut game) = test_game() else { return };
    let id = game.ui.quick[0].unwrap();
    assert_eq!(game.ui.magics[&id].sort, skill::ATTACK);
    let i = game.monsters.iter().position(|m| m.alive()).unwrap();
    let body = game.monsters[i].pos - Vec2::new(0.0, game.monsters[i].lift + game.monsters[i].height() / 2.0);
    // Drawing sets the shape a monster is hit by.
    game.monsters[i].set_hull(vec![[body - Vec2::splat(20.0), body + Vec2::new(20.0, -20.0), body + Vec2::new(0.0, 20.0)]]);

    assert!(!game.shortcut(KeyCode::KeyQ, None, 0.0));
    assert!(!game.shortcut(KeyCode::KeyQ, Some(body + Vec2::splat(500.0)), 0.0));
    assert!(game.spell.is_none());
    assert!(game.shortcut(KeyCode::KeyQ, Some(body), 0.0));
    assert!(matches!(game.spell, Some((cast, Aim::Monster(m))) if cast == id && m == i));
}
