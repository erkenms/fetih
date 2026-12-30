//! Films a staged scene on a virtual clock. `tools/film.py` adds this to a copy of the client.
use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// What `Sound` would have played: path, gain, speed and delay (ms).
pub static HEARD: Mutex<Vec<(String, f32, f32, u64)>> = Mutex::new(Vec::new());
/// What the hero wears, whatever is in its bag.
pub static WORN: Mutex<Option<Look>> = Mutex::new(None);
static HUD: AtomicU32 = AtomicU32::new(0);
static LARGER: AtomicU32 = AtomicU32::new(0);
static HIDDEN: AtomicU32 = AtomicU32::new(0);
/// Zoom, focus x and y, as bits.
static VIEW: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

pub fn hides_hero() -> bool {
    HIDDEN.load(Ordering::Relaxed) == 1
}

pub fn shows_hud() -> bool {
    HUD.load(Ordering::Relaxed) == 1
}

/// Keep the names legible as the camera pulls back.
pub fn ui_scale(size: (u32, u32), usual: f32) -> f32 {
    if shows_hud() { usual * LARGER.load(Ordering::Relaxed) as f32 / 100.0 } else { size.1 as f32 / 860.0 }
}

pub fn camera(size: (u32, u32)) -> Camera {
    let [zoom, x, y] = [0, 1, 2].map(|i| f32::from_bits(VIEW[i].load(Ordering::Relaxed)));
    let scale = zoom * size.1 as f32 / WORLD_HEIGHT;
    let view = Vec2::new(size.0 as f32, size.1 as f32) / scale;
    Camera {
        origin: Vec2::new(x, y) - view / 2.0,
        scale,
    }
}

#[derive(Clone)]
struct Cue {
    at: f64,
    who: String,
    verb: String,
    rest: Vec<String>,
}

struct Key {
    at: f64,
    target: String,
    zoom: f32,
    off: Vec2,
}

struct Mob {
    id: u32,
    next: f64,
    blow: f64,
    prey: Option<String>,
    /// Never nearer to its prey than this.
    gap: f32,
}

fn point(text: &str) -> Option<Vec2> {
    let (x, y) = text.split_once(',')?;
    Some(Vec2::new(x.parse().ok()?, y.parse().ok()?))
}

fn cell(text: &str) -> IVec2 {
    point(text)
        .unwrap_or_else(|| panic!("no cell {text}"))
        .round()
        .as_ivec2()
}

fn option<T: std::str::FromStr>(words: &[String], name: &str) -> Option<T> {
    let value = words
        .iter()
        .find_map(|w| w.strip_prefix(name)?.strip_prefix('='))?;
    value.parse().ok()
}

fn look(words: &[String]) -> net::Look {
    let id = |name| option::<u32>(words, name);
    let (right, left) = (id("right"), id("left"));
    let round = |id: u32| id / 10 * 10;
    let armor = id("armor").map_or(0, round);
    let hair = data::get().item(id("armor").unwrap_or(0)).and_then(|i| i.hair);
    net::Look {
        body: id("body").unwrap_or(3),
        armor,
        head: id("head")
            .map(round)
            .or(hair.map(|h| 119_000 + h))
            .unwrap_or(119_000 + rules::hero::Look::resolved_hair(id("hair").unwrap_or(0))),
        stance: rules::hero::stance(right, left),
        right,
        left,
        mount: id("mount").map(rules::gear::steed_mount_id),
    }
}

fn who_id(names: &[String], who: &str) -> u32 {
    let at = names.iter().position(|n| n == who);
    100 + at.unwrap_or_else(|| panic!("no actor {who}")) as u32
}

impl Game {
    fn film_actor(&mut self, names: &[String], who: &str) -> (&mut Hero, &mut Model) {
        if who == "me" {
            return (&mut self.hero, &mut self.model);
        }
        let p = self.online.peer_mut(who_id(names, who)).unwrap();
        (&mut p.hero, &mut p.model)
    }

    fn film_target(&mut self, names: &[String], target: &str) -> Vec2 {
        match point(target) {
            Some(cell) => self.world.point_at(cell),
            None => self.film_actor(names, target).0.pos,
        }
    }
}

pub fn run(args: &Args, scene: &str) -> Result<()> {
    let text = std::fs::read_to_string(scene)?;
    let lines: Vec<Vec<String>> = text
        .lines()
        .map(|l| l.split('#').next().unwrap().split_whitespace().map(str::to_owned).collect())
        .filter(|l: &Vec<String>| !l.is_empty())
        .collect();
    let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<f64>().ok());
    let fps = env("FILM_FPS").unwrap_or(60.0);
    let blur = env("FILM_BLUR").unwrap_or(1.0).max(1.0) as usize;
    let wipe = text.lines().find_map(|l| l.trim().strip_prefix("#! old "));
    let right = wipe.is_some_and(|w| w.starts_with("right"));
    let edge: Vec<(f64, f64)> = wipe.unwrap_or_default().split_whitespace()
        .filter_map(|p| p.split_once(':'))
        .map(|(time, width)| Ok((time.parse::<f64>()? * 1000., width.parse()?)))
        .collect::<Result<_>>()?;
    let mut game = Game::new(args)?;
    let (mut gfx, _) = offscreen(&game.vfs)?;
    let mut original = wipe.map(|_| gfx.original(game.vfs.clone()));
    let (mut names, mut cues, mut keys) = (Vec::<String>::new(), Vec::new(), Vec::new());
    let (mut mobs, mut length, mut lag) = (Vec::<Mob>::new(), 10_000.0, 260.0);
    HIDDEN.store(1, Ordering::Relaxed);
    game.ui.prefs.status = false;
    game.ui.prefs.kills = false;
    let mut bite = 0;
    let mut next_id = 1000;
    let mut stalls: Vec<(u32, String, String)> = Vec::new();
    let mut lines = std::collections::VecDeque::from(lines);
    while let Some(l) = lines.pop_front() {
        let mut more = Vec::new();
        let words = &l[1..];
        match l[0].as_str() {
            "map" => {
                let map = words[0].parse().map_err(anyhow::Error::msg)?;
                game.change_map(map, Some(cell(&words[1])), 0.0)?;
                game.apply(net::Down::Entered(map), 0.0);
            }
            "length" => length = words[0].parse::<f64>()? * 1000.0,
            "hud" => {
                HUD.store(1, Ordering::Relaxed);
                game.ui.prefs.kills = true;
                LARGER.store(words.get(1).map_or(Ok(100), |p| p.parse())?, Ordering::Relaxed);
            }
            // bag SILVER ITEM[xAMOUNT]...
            "bag" => {
                game.ui.silver = words[0].parse()?;
                for w in &words[1..] {
                    let (id, amount) = w.split_once('x').unwrap_or((w, "1"));
                    let id = id.parse()?;
                    let cell = game.ui.inv.free_spot(id).context("full bag")?;
                    game.ui.inv.bag[cell] = Some(Stack::from([id, amount.parse()?, 0]));
                }
            }
            // slots ITEM...: the bar's first slots
            "slots" => {
                for (slot, w) in game.ui.bar.slots.iter_mut().zip(words) {
                    *slot = Some(crate::ui::bar::Quick::Item(w.parse()?));
                }
            }
            // bite DAMAGE: what a blow of the mobs does to `me`
            "bite" => bite = words[0].parse()?,
            // stall NUMBER NAME LOOK : WORDS
            "stall" => {
                let number: u32 = words[0].parse()?;
                let post = data::get().npcs.iter().find(|n| n.key == format!("market_booth_{number}"));
                let [x, y] = post.context("stall")?.place.at;
                let hawk = words.iter().skip_while(|w| *w != ":").skip(1).cloned().collect::<Vec<_>>().join(" ");
                stalls.push((number, words[1].clone(), hawk));
                let mut line = vec!["actor".to_owned(), words[1].clone(), format!("{},{y}", x + 3), format!("{},{y}", x + 9)];
                line.extend(words[2..].iter().take_while(|w| *w != ":").cloned());
                line.push("sit".into());
                more.push(line);
            }
            "lag" => lag = words[0].parse()?,
            "npcs" => {
                for (i, n) in data::get().npcs.iter().enumerate() {
                    if n.place.map == game.world.id && !words.contains(&n.key) {
                        game.apply(
                            net::Down::NpcAppear {
                                id: 50_000 + i as u32,
                                key: n.key.clone(),
                                name: None,
                                look: n.look,
                                dir: n.dir,
                                cell: n.place.at,
                            },
                            0.0,
                        );
                    }
                }
            }
            // guards: those at their posts
            "guards" => {
                let map = game.world.id;
                for s in data::get().spawns.iter().filter(|s| s.map == map && s.spread == 0) {
                    next_id += 1;
                    let life = game.kinds.get(&s.monster).context("guard")?.life;
                    let kind = s.monster.clone();
                    let facing = f32::from(s.dir) * 45.0;
                    game.apply(net::Down::MonsterAppear { id: next_id, kind, from: s.at, cell: s.at, hp: life, life, facing }, 0.0);
                }
            }
            // me CLASS X,Y FACE [look]
            "me" => {
                HIDDEN.store(0, Ordering::Relaxed);
                game.become_class(words[0].parse()?, gm::Preset::Maxed);
                game.hero.name = option(words, "name").unwrap_or_else(|| "ShadowFury".to_owned());
                game.hero.teleport(&game.world, cell(&words[1]), 0.0);
                let to = game.world.point_at(point(&words[2]).unwrap());
                game.hero.turn_to(to);
                let look = look(words);
                game.hero.body = look.body;
                game.model = Model::load(&game.vfs, &game.db, &look)?;
                *WORN.lock().unwrap() = Some(look);
            }
            // actor NAME X,Y FACE [look] [sit]
            "actor" => {
                names.push(words[0].clone());
                if !game.world.walkable(cell(&words[1])) {
                    eprintln!("{} can't stand on {}", words[0], words[1]);
                }
                let look = look(words);
                let id = who_id(&names, &words[0]);
                game.apply(
                    net::Down::Appear {
                        id,
                        donated: 0,
                        flower_mark: None,
                        name: words[0].clone(),
                        role: net::Role::Player,
                        profession: 15,
                        level: 130,
                        look,
                        face: 0,
                        spouse: None,
                        cell: cell(&words[1]).to_array(),
                        gesture: 0,
                        dead: false,
                        effects: net::Effects {
                            mounted: look.mount.is_some(),
                            mount_speed: 1.5,
                            life: 100,
                            ..Default::default()
                        },
                        infamy: Default::default(),
                    },
                    0.0,
                );
                let to = game.world.point_at(point(&words[2]).unwrap());
                let sits = words.iter().any(|w| w == "sit");
                let p = game.online.peer_mut(id).context("actor")?;
                p.hero.remote = false;
                p.hero.turn_to(to);
                for t in 0..100 {
                    let _ = p.hero.update(-500.0 + f64::from(t) * 4.0, &game.world, None, &game.db, &mut p.model);
                }
                if sits {
                    cues.push(Cue { at: -1200.0, who: words[0].clone(), verb: "act".into(), rest: vec!["250".into()] });
                }
            }
            // mob KIND X,Y FACE
            "mob" => {
                next_id += 1;
                let at = cell(&words[1]);
                let to = game.world.point_at(point(&words[2]).unwrap());
                let facing = role::facing(to - game.world.cell_to_world(at));
                let life = game.kinds.get(&words[0]).context("kind")?.life;
                game.apply(
                    net::Down::MonsterAppear {
                        id: next_id,
                        kind: words[0].clone(),
                        from: at.to_array(),
                        cell: at.to_array(),
                        hp: life,
                        life,
                        facing,
                    },
                    -((next_id * 7919 % 3000) as f64),
                );
                mobs.push(Mob {
                    id: next_id,
                    next: 0.0,
                    blow: 0.0,
                    prey: None,
                    gap: 2.0 + (next_id * 31 % 10) as f32 / 10.0,
                });
            }
            "cam" => keys.push(Key {
                at: words[0].parse::<f64>()? * 1000.0,
                target: words[1].clone(),
                zoom: words[2].parse()?,
                off: words.get(3).and_then(|w| point(w)).unwrap_or_default(),
            }),
            at => cues.push(Cue {
                at: at.parse::<f64>().with_context(|| format!("line {at}"))? * 1000.0,
                who: words[0].clone(),
                verb: words[1].clone(),
                rest: words[2..].to_vec(),
            }),
        }
        lines.extend(more);
    }
    let flag = |game: &Game, number: u32| game.online.npcs.iter().find(|n| n.booth == Some(number)).map(|n| n.id);
    for (i, (number, name, hawk)) in stalls.iter().enumerate() {
        let npc = flag(&game, *number).context("npcs come before stalls")?;
        game.apply(net::Down::BoothSign { npc, sign: Some((who_id(&names, name), hawk.clone())) }, 0.0);
        let n = game.online.npcs.iter_mut().find(|n| n.id == npc).unwrap();
        // Each has called out at another time.
        n.hawk_at = -13_500.0 + (i * 2_700 % 12_000) as f64;
    }
    cues.sort_by(|a, b| a.at.total_cmp(&b.at));
    if keys.is_empty() {
        bail!("no cam");
    }
    game.region_title = RegionTitle::new(game.world.id);
    let mut focus: Vec<(Vec2, Vec2)> = Vec::new();
    for key in &keys {
        focus.push((game.film_target(&names, &key.target), Vec2::ZERO));
    }
    let start = env("FILM_FROM").unwrap_or(0.0) * 1000.0;
    let end = env("FILM_TO").map_or(length, |s| s * 1000.0);
    let every = env("FILM_EVERY").unwrap_or(1.0) as u64;
    let mut out = std::io::BufWriter::new(std::io::stdout());
    let mut heard = String::new();
    let sub = (240.0 / fps).round().max(1.0) as u32 * blur as u32;
    let step = 1000.0 / fps / f64::from(sub);
    let mut hits: Vec<(f64, u32, String)> = Vec::new();
    let mut felled: HashSet<u32> = HashSet::new();
    let mut bites: Vec<(f64, u32)> = Vec::new();
    let mut bolts: Vec<(f64, u32, u32)> = Vec::new();
    let mut seen = String::new();
    let warm = 1500.0f64;
    let frames = ((end + warm) / (1000.0 / fps)).round() as u64;
    let mut index = 0;
    let away = Vec2::splat(-1.0);
    let mut mouse = (away, away, 0.0, 1.0);
    let mut sum: Vec<u16> = Vec::new();
    let mut held = None;
    for frame in 0..frames {
        for k in 0..sub {
            // The scene begins at 0; it has stood a while by then, so nothing pops in.
            let now = frame as f64 * 1000.0 / fps + f64::from(k) * step;
            let t = now - warm;
            while cues.first().is_some_and(|c| c.at <= t) {
                let c = cues.remove(0);
                let arg = c.rest.first().cloned().unwrap_or_default();
                let world_point = point(&arg).map(|p| game.world.point_at(p));
                match c.verb.as_str() {
                    "jump" => {
                        if !game.world.walkable(cell(&arg)) {
                            eprintln!("{} can't land on {arg}", c.who);
                        }
                        let (hero, _) = game.film_actor(&names, &c.who);
                        hero.jump_to(cell(&arg));
                        let focus = Vec2::from_array([1, 2].map(|i| f32::from_bits(VIEW[i].load(Ordering::Relaxed))));
                        if hero.pos.distance(focus) < 600.0 {
                            HEARD.lock().unwrap().push(("sound/jump.wav".into(), 0.12, 1.0, 0));
                        }
                    }
                    "run" | "walk" => {
                        let way: Vec<Vec2> = c.rest.iter().filter_map(|w| point(w)).map(|p| game.world.point_at(p)).collect();
                        let (hero, _) = game.film_actor(&names, &c.who);
                        hero.stop_gesture(now);
                        hero.run = c.verb == "run";
                        if way.len() == 1 {
                            hero.walk_to_point(way[0]);
                        } else {
                            hero.run_along(way);
                        }
                    }
                    "turn" => {
                        let to = match world_point {
                            Some(to) => to,
                            None => game.film_target(&names, &arg),
                        };
                        game.film_actor(&names, &c.who).0.turn_to(to);
                    }
                    "halt" => game.film_actor(&names, &c.who).0.halt(),
                    "act" => {
                        let id = if c.who == "me" { game.online.id } else { who_id(&names, &c.who) };
                        game.apply(net::Down::Gestured { id, action: arg.parse()? }, now);
                    }
                    "look" => {
                        let look = look(&c.rest);
                        let id = who_id(&names, &c.who);
                        game.apply(net::Down::Looked { id, look }, now);
                    }
                    "fx" => {
                        let target = (c.who != "me").then(|| Target::Peer(who_id(&names, &c.who)));
                        game.hit_fx.push((target, arg, now));
                    }
                    "firework" => {
                        let name: &'static str = Box::leak(arg.into_boxed_str());
                        let at = game.world.point_at(point(&c.rest[1]).unwrap());
                        game.fireworks.push((name, at, now));
                    }
                    "sound" => game.sound.play(&game.vfs, &arg),
                    "hold" => game.next_cast = 0.0,
                    "flies" => {
                        let on = arg == "on";
                        let (hero, _) = game.film_actor(&names, &c.who);
                        hero.fly_until = if on { f64::INFINITY } else { 0.0 };
                    }
                    // me cast KEY X,Y
                    "cast" => {
                        let id = data::get().skills.get(&arg).with_context(|| arg.clone())?.kind;
                        game.cooldowns.clear();
                        game.next_cast = 0.0;
                        game.hero.mp = 100_000;
                        game.hero.stop_gesture(now);
                        let aim = c.rest.get(1).and_then(|p| point(p));
                        // Or at `mob`, the nearest to it.
                        let near = |at: Vec2| {
                            let at = game.world.point_at(at);
                            let far = |i: &usize| game.monsters[*i].pos.distance_squared(at);
                            (0..game.monsters.len()).filter(|&i| game.monsters[i].alive()).min_by(|a, b| far(a).total_cmp(&far(b)))
                        };
                        let role = aim.filter(|_| c.rest.get(2).is_some_and(|w| w == "mob")).and_then(near);
                        if let (Some(i), Some(share)) = (role, c.rest.get(3)) {
                            bolts.push((now + 550.0, game.monsters[i].id, share.parse()?));
                        }
                        let aim = aim.map_or(Aim::Hero, Aim::Ground);
                        game.spell = Some((id, role.map_or(aim, |i| Aim::Role(Target::Monster(i)))));
                    }
                    // NAME swing ACTION X,Y MS
                    "swing" => {
                        let to = game.world.point_at(point(&c.rest[1]).unwrap());
                        let gap = c.rest.get(2).and_then(|g| g.parse().ok()).unwrap_or(800.0);
                        let p = game.online.peer_mut(who_id(&names, &c.who)).unwrap();
                        let facing = role::facing(to - p.hero.pos);
                        p.hero.swing(now, arg.parse()?, (facing, 2.0), gap, &game.db, &mut p.model);
                    }
                    "prey" => {
                        // WHO is `mobs` or `mobs:FROM-TO`.
                        let (a, b) = c.who.split_once(':').and_then(|(_, r)| r.split_once('-')).map_or((0, usize::MAX), |(a, b)| (a.parse().unwrap(), b.parse().unwrap()));
                        for (i, m) in mobs.iter_mut().enumerate() {
                            if (a..=b).contains(&i) {
                                m.prey = Some(arg.clone()).filter(|p| p != "none");
                                m.next = now + (m.id * 7919 % 600) as f64;
                                m.blow = m.next + 600.0;
                            }
                        }
                    }
                    // mobs hurt X,Y|NAME CELLS PERCENT, or slash the same: along the line from `me`
                    "hurt" | "slash" => {
                        let at = game.film_target(&names, &arg);
                        let at = game.world.cell_at(at);
                        let from = if c.verb == "slash" { game.world.cell_at(game.hero.pos) } else { at };
                        let off = |p: Vec2| {
                            let way = at - from;
                            p.distance(from + way * ((p - from).dot(way) / way.length_squared().max(1.0)).clamp(0.0, 1.0))
                        };
                        let (cells, share): (f32, u32) = (c.rest[1].parse()?, c.rest[2].parse()?);
                        for m in &mobs {
                            let i = game.monsters.iter().position(|o| o.id == m.id).unwrap();
                            let o = &game.monsters[i];
                            if felled.contains(&m.id) || off(game.world.cell_at(o.pos)) > cells {
                                continue;
                            }
                            let damage = o.kind.life * share / 100 + m.id * 37 % 211;
                            let hp = if share >= 100 { 0 } else { o.hp.saturating_sub(damage) };
                            let dealt = o.hp - hp;
                            if hp == 0 {
                                felled.insert(m.id);
                            }
                            let me = game.online.id;
                            game.apply(net::Down::MonsterHurt { id: m.id, by: me, damage, dealt, hp, from: None, poison: false, fatal: false }, now);
                        }
                    }
                    // me place SKILL X,Y: what the server would lay there
                    "place" => {
                        next_id += 1;
                        let skill = data::get().skills.get(&arg).with_context(|| arg.clone())?.kind;
                        let at = cell(&c.rest[1]);
                        let by = game.online.id;
                        game.apply(net::Down::Placed { id: next_id, by, skill, cell: at.to_array(), toward: [1.0, 0.0], gear: 0 }, now);
                    }
                    // me life PERCENT
                    "life" => {
                        let most = game.hero.stats(game.ui.worn_items()).max_hp;
                        game.hero.hp = most * arg.parse::<u32>()? / 100;
                    }
                    // me drink ITEM
                    "drink" => {
                        let id = arg.parse()?;
                        let (life, _) = rules::gear::potion(id).context("potion")?;
                        let most = game.hero.stats(game.ui.worn_items()).max_hp;
                        game.hero.hp = (game.hero.hp + life).min(most);
                        let slot = game.ui.inv.bag.iter_mut().flatten().find(|s| s.id == id).context("none left")?;
                        slot.amount -= 1;
                    }
                    "say" => {
                        let id = who_id(&names, &c.who);
                        let body = c.rest.join(" ");
                        game.online.peer_mut(id).unwrap().bubble = (!body.is_empty()).then_some((body, now));
                    }
                    "drop" => {
                        next_id += 1;
                        game.apply(net::Down::GroundItem { id: next_id, type_id: arg.parse()?, cell: cell(&c.rest[1]).to_array(), plus: 0 }, now);
                    }
                    // me shop NAME ITEM:CELL:PRICE...
                    "shop" => {
                        let (number, name, hawk) = stalls.iter().find(|s| s.1 == arg).context("shop")?;
                        let items = c.rest[1..].iter().map(|w| {
                            let n: Vec<u32> = w.split(':').map(|n| n.parse().unwrap()).collect();
                            net::BoothItemView { cell: n[1] as usize, stack: [n[0], 1, 0], price: n[2] }
                        });
                        let view = net::BoothView {
                            owner: who_id(&names, name),
                            owner_name: name.clone(),
                            npc: flag(&game, *number).unwrap(),
                            number: *number,
                            hawk: hawk.clone(),
                            mine: false,
                            items: items.collect(),
                            locked: Vec::new(),
                            can_restore: false,
                        };
                        game.apply(net::Down::BoothOpen(view), now);
                    }
                    "shut" => game.apply(net::Down::BoothClose, now),
                    // me mouse X,Y [MS], in the interface's own pixels
                    "mouse" => {
                        let ms = c.rest.get(1).and_then(|w| w.parse().ok()).unwrap_or(1.0);
                        mouse = (game.ui.mouse, point(&arg).unwrap(), now, ms);
                    }
                    // NAME chat CHANNEL WORDS
                    "chat" => {
                        let body = c.rest[1..].join(" ");
                        game.apply(net::Down::Said { channel: arg.parse()?, from: c.who.clone(), to: String::new(), body }, now);
                    }
                    "gone" => {
                        let id = who_id(&names, &c.who);
                        game.apply(net::Down::Gone(id), now);
                    }
                    other => bail!("no verb {other}"),
                }
            }
            // The horde: each walks up to its prey and swings.
            for m in &mut mobs {
                let Some(prey) = m.prey.clone().filter(|_| now >= m.next && !felled.contains(&m.id)) else { continue };
                let to = {
                    let p = game.film_target(&names, &prey);
                    game.world.cell_at(p)
                };
                let i = game.monsters.iter().position(|o| o.id == m.id).unwrap();
                let at = game.world.cell_at(game.monsters[i].pos);
                let far = at.distance(to);
                // Those in front of it on the picture stand off, not to hide it.
                let gap = m.gap + 1.8 * (at - to).normalize_or_zero().dot(Vec2::splat(0.7)).max(0.0);
                if far > gap {
                    let step = at + (to - at).normalize() * (far - gap + 0.4).min(2.0);
                    let free = |c: IVec2| {
                        game.world.walkable(c)
                            && !game.monsters.iter().enumerate().any(|(j, o)| {
                                let off = |c: IVec2| (o.cell - c).abs().max_element();
                                j != i && o.alive() && off(c) < 2 && off(c) <= off(game.monsters[i].cell)
                            })
                    };
                    let want = step.round().as_ivec2();
                    let ways = (-1..=1).flat_map(|x| (-1..=1).map(move |y| want + IVec2::new(x, y)));
                    let to = ways.filter(|&c| free(c)).min_by_key(|c| (c.as_vec2().distance_squared(step) * 100.0) as i32);
                    if let Some(c) = to.filter(|&c| c != game.monsters[i].cell) {
                        game.apply(net::Down::MonsterWalk { id: m.id, cell: c.to_array() }, now);
                    }
                    m.next = now + 330.0 + (m.id * 131 % 90) as f64;
                } else if now >= m.blow {
                    let hero = if prey == "me" { game.online.id } else { who_id(&names, &prey) };
                    game.apply(net::Down::MonsterAttack { id: m.id, target: net::Target::Hero(hero), ms: 420.0 }, now);
                    if prey == "me" && bite > 0 {
                        bites.push((now + 420.0, m.id));
                    }
                    m.blow = now + 1300.0 + (m.id * 977 % 900) as f64;
                    m.next = now + 700.0;
                } else {
                    m.next = now + 120.0;
                }
            }
            for (_, by) in bites.extract_if(.., |b| b.0 <= now) {
                if felled.contains(&by) {
                    continue;
                }
                let damage = bite + by * 37 % (bite / 4).max(1);
                let through = game.status.absorb(damage, now);
                let hp = game.hero.hp.saturating_sub(through).max(1);
                let id = game.online.id;
                game.apply(net::Down::Struck { id, by: net::Target::Monster(by), damage: through, absorbed: damage - through, hp }, now);
            }
            for (_, id, share) in bolts.extract_if(.., |b| b.0 <= now) {
                let i = game.monsters.iter().position(|o| o.id == id).unwrap();
                let o = &game.monsters[i];
                let (damage, had) = (o.kind.life * share / 100 + 37, o.hp);
                let hp = had.saturating_sub(damage);
                if hp == 0 {
                    felled.insert(id);
                }
                let me = game.online.id;
                game.apply(net::Down::MonsterHurt { id, by: me, damage, dealt: had - hp, hp, from: None, poison: false, fatal: false }, now);
            }
            // Whom an arrow reaches the server would say.
            let known: Vec<(f64, u32)> = hits.iter().map(|h| (h.0, h.1)).collect();
            for cast in &game.casts {
                for a in &cast.arrows {
                    let Target::Monster(i) = a.target else { continue };
                    let m = &game.monsters[i];
                    if known.iter().any(|&(r, id)| r == a.release && id == m.id) {
                        continue;
                    }
                    hits.push((a.release, m.id, String::new()));
                }
            }
            for a in game.casts.iter().flat_map(|c| &c.arrows).filter(|a| a.launched && now >= a.release) {
                let Target::Monster(i) = a.target else { continue };
                let m = &game.monsters[i];
                let to = arrow_destination(m.pos, m.lift);
                if a.flight(to, now + step).1 >= 0.97
                    && let Some(h) = hits.iter_mut().find(|h| h.0 == a.release && h.1 == m.id && h.2.is_empty())
                {
                    h.2 = "lands".into();
                }
            }
            let landed: Vec<u32> = hits.iter_mut().filter(|h| h.2 == "lands").map(|h| { h.2 = "done".into(); h.1 }).collect();
            for id in landed {
                if felled.contains(&id) {
                    continue;
                }
                let i = game.monsters.iter().position(|o| o.id == id).unwrap();
                let damage = game.monsters[i].kind.life * 2 + id * 37 % 211;
                felled.insert(id);
                let me = game.online.id;
                let dealt = game.monsters[i].hp;
                game.apply(net::Down::MonsterHurt { id, by: me, damage, dealt, hp: 0, from: None, poison: false, fatal: false }, now);
            }
            if t < 0.0 {
                HEARD.lock().unwrap().clear();
            }
            // The camera.
            let dt = (step / 1000.0) as f32;
            for (i, key) in keys.iter().enumerate() {
                let to = game.film_target(&names, &key.target);
                let (at, speed) = &mut focus[i];
                if point(&key.target).is_some() || lag <= 0.0 || t < -400.0 {
                    (*at, *speed) = (to, Vec2::ZERO);
                    continue;
                }
                let w = 2000.0 / lag as f32;
                *speed += ((to - *at) * w * w - *speed * 2.0 * w) * dt;
                *at += *speed * dt;
            }
            let next = keys.iter().position(|k| k.at > t).unwrap_or(keys.len());
            let view = |i: usize| (focus[i].0 + keys[i].off, keys[i].zoom);
            let (at, zoom) = if next == 0 {
                view(0)
            } else if next == keys.len() {
                view(next - 1)
            } else {
                let (a, b) = (&keys[next - 1], &keys[next]);
                let x = ((t - a.at) / (b.at - a.at)) as f32;
                let s = x * x * x * (x * (6.0 * x - 15.0) + 10.0);
                let ((p, z), (q, y)) = (view(next - 1), view(next));
                let zoom = z * (y / z).powf(s);
                (p.lerp(q, s), zoom)
            };
            for (slot, v) in VIEW.iter().zip([zoom, at.x, at.y - 50.0]) {
                slot.store(v.to_bits(), Ordering::Relaxed);
            }
            if hides_hero() {
                // What depends on where the player stands goes by the camera.
                let c = game.world.world_to_cell(at);
                game.hero.cell = c;
                game.hero.pos = at;
            }
            let (from, to, since, ms) = mouse;
            let x = ((now - since) / ms).clamp(0.0, 1.0) as f32;
            game.ui.mouse = from.lerp(to, x * x * (3.0 - 2.0 * x));
            game.region_title.playing = None;
            game.update(now);
            for (path, gain, speed, delay) in HEARD.lock().unwrap().drain(..) {
                if t >= start {
                    heard += &format!("{:.1} {path} {gain} {speed}\n", t - start + delay as f64);
                }
            }
            let shutter = sub as usize / 2;
            let shown = if blur > 1 {
                (k as usize) < shutter && (k as usize) % (shutter / blur).max(1) == 0
            } else {
                k == 0
            };
            if t < start || frame % every != 0 || !shown {
                if t < 0.0 && k == 0 && frame % 10 == 0 {
                    game.build_view(&mut gfx, &camera(args.size), args.size, now);
                    gfx.receive();
                }
                continue;
            }
            if let Some(path) = std::env::var_os("FILM_SEEN") {
                // Where the one the film is about stands on the picture.
                let c = camera(args.size);
                let who = std::env::var("FILM_WHO").unwrap_or_else(|_| "me".to_owned());
                let p = (game.film_target(&names, &who) - c.origin) * c.scale;
                seen += &format!("{:.3} {:.0} {:.0}\n", t / 1000.0, p.x, p.y);
                std::fs::write(path, &seen)?;
            }
            if let Some(path) = std::env::var_os("FILM_CELLS") {
                // For choosing where to stand: x, y, height, and where on the picture.
                let c = camera(args.size);
                let mut list = String::new();
                for y in 0..game.world.height {
                    for x in 0..game.world.width {
                        let at = IVec2::new(x as i32, y as i32);
                        let up = game.world.stacked(at);
                        let p = (game.world.cell_to_world(at) - Vec2::Y * up as f32 - c.origin) * c.scale;
                        if game.world.walkable(at) && p.cmpge(Vec2::ZERO).all() && p.x < args.size.0 as f32 && p.y < args.size.1 as f32 {
                            list += &format!("{x} {y} {up} {} {}\n", p.x, p.y);
                        }
                    }
                }
                std::fs::write(path, list)?;
            }
            let share = edge.windows(2).find(|pair| t < pair[1].0).map_or(0., |pair| {
                let ((a, from), (b, to)) = (pair[0], pair[1]);
                let x = ((t - a) / (b - a)).clamp(0., 1.);
                from + (to - from) * x * x * (3. - 2. * x)
            });
            // The original was capped at 30 Hz. Only its side of the wipe holds frames.
            let tick = (frame as f64 * 30. / fps).floor() as u64;
            if share > 0. && held.as_ref().is_none_or(|(last, _)| *last != tick) {
                held = Some((tick, shoot(original.as_mut().unwrap(), &mut game, args.size, now)?));
            }
            let mut image = if share >= 1. {
                held.as_ref().unwrap().1.clone()
            } else {
                shoot(&mut gfx, &mut game, args.size, now)?
            };
            if share > 0. && share < 1. {
                let old = &held.as_ref().unwrap().1;
                let width = args.size.0 as usize;
                let cut = (share * width as f64).round() as usize;
                let span = if right { width - cut..width } else { 0..cut };
                for (row, before) in image.chunks_exact_mut(width * 4).zip(old.chunks_exact(width * 4)) {
                    let bytes = span.start * 4..span.end * 4;
                    row[bytes.clone()].copy_from_slice(&before[bytes]);
                }
            }
            if blur > 1 {
                sum.resize(image.as_raw().len(), 0);
                for (s, &b) in sum.iter_mut().zip(image.as_raw()) {
                    *s += u16::from(b);
                }
                index += 1;
                if index == blur {
                    let bytes: Vec<u8> = sum.iter().map(|&s| (s / blur as u16) as u8).collect();
                    std::io::Write::write_all(&mut out, &bytes)?;
                    sum.fill(0);
                    index = 0;
                }
            } else {
                std::io::Write::write_all(&mut out, image.as_raw())?;
            }
        }
    }
    std::io::Write::flush(&mut out)?;
    if let Some(path) = std::env::var_os("FILM_HEARD") {
        std::fs::write(path, heard)?;
    }
    Ok(())
}

fn shoot(gfx: &mut Gfx, game: &mut Game, size: (u32, u32), now: f64) -> Result<image::RgbaImage> {
    let camera = camera(size);
    let since = Instant::now();
    loop {
        gfx.receive();
        game.build_view(gfx, &camera, size, now);
        if gfx.loading() == 0 {
            break;
        }
        anyhow::ensure!(since.elapsed().as_secs() < 60, "textures never came");
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    let ui = game.ui_camera();
    // A layer alone would be a picture on nothing, without water or light.
    let mut image = gfx.screenshot(size, &game.layers(&(&camera, None), &ui))?;
    if game.ui.mouse.x >= 0.0
        && let Some((kind, index)) = game.pointer_frame(&camera, now)
    {
        let frame = &game.cursors[kind].as_ref().unwrap().frames[index];
        let pos = (game.ui.mouse * game.ui.scale).round();
        image::imageops::overlay(
            &mut image,
            &frame.image,
            pos.x as i64 - i64::from(frame.hotspot[0]),
            pos.y as i64 - i64::from(frame.hotspot[1]),
        );
    }
    Ok(image)
}
