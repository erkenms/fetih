//! What the world does, played by heroes of its own.

use super::*;
use std::net::TcpListener;
use std::path::Path;

use crate::outbox::Frames;
use net::{Aim, Command, PkMode, Step, Target};
use std::cell::RefCell;

/// Too far off to be true: a caster is taken to stand in the middle of its cell.
const HERE: net::Point = [-9.0; 2];

fn map(key: &str) -> MapId {
    MapId::by_key(key).unwrap()
}

fn start() -> data::Place {
    data::get().home()
}

/// The id of the NPC `data/npcs.toml` names `key`.
fn npc(world: &World, key: &str) -> u32 {
    world.npcs.values().find(|n| n.key == key).unwrap().id
}

/// What a hero's client hears, decoded as it's asked for.
pub(super) struct Inbox(pub(super) Frames, RefCell<VecDeque<u8>>);

impl Inbox {
    fn try_recv(&self) -> Result<Down, &'static str> {
        let mut bytes = self.1.borrow_mut();
        bytes.extend(self.0.now());
        if bytes.is_empty() {
            return Err("nothing said");
        }
        Ok(net::recv(&mut *bytes).unwrap())
    }

    fn try_iter(&self) -> impl Iterator<Item = Down> + '_ {
        std::iter::from_fn(|| self.try_recv().ok())
    }

    /// Whether it says what `is` looks for, up to which it is heard.
    fn hears(&self, is: impl FnMut(Down) -> bool) -> bool {
        self.try_iter().any(is)
    }

    fn forget(&self) {
        self.try_iter().for_each(drop);
    }
}

fn join(world: &mut World, id: u32, name: &str) -> Inbox {
    join_as(world, id, name, net::Role::Player)
}

fn join_as(world: &mut World, id: u32, name: &str, role: net::Role) -> Inbox {
    join_class(world, id, name, role, 10)
}

pub(super) fn join_class(
    world: &mut World,
    id: u32,
    name: &str,
    role: net::Role,
    profession: u8,
) -> Inbox {
    let email = format!("{name}@example.org");
    let account = world
        .db
        .0
        .query_row(
            "INSERT INTO account (email, password, role) VALUES (?, '', ?)
             ON CONFLICT (email) DO UPDATE SET role = excluded.role RETURNING id",
            rusqlite::params![email, role.number()],
            |r| r.get(0),
        )
        .unwrap();
    let name = match world.db.owned(name, account).unwrap() {
        Some(name) => name,
        None => {
            let made = world.db.create(name, account, profession, 3, 0);
            let name = made.unwrap().unwrap();
            let bare = "DELETE FROM item WHERE hero = ?1 AND worn = 0";
            world.db.0.execute(bare, [&name]).unwrap();
            name
        }
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let _peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    let (out, frames) = crate::outbox::outbox();
    let inbox = Inbox(frames, RefCell::default());
    world.joined(id, account, &name, out.into(), stream, false);
    // As if it had taken its own region's skills.
    let p = world.player(id);
    for kind in rules::tree::class_skills(p.hero.profession) {
        if !p.hero.skills.iter().any(|&(k, _)| k == kind) {
            p.hero.skills.push((kind, 0));
        }
    }
    inbox
}

/// What heroes' clients send.
impl World {
    fn commands(&mut self, by: u32, command: Command) {
        self.handle(by, Up::Command(command));
    }

    fn swings(&mut self, by: u32, target: Target) {
        let (action, guards) = (0, false);
        let from = self.players[&by].cell().as_vec2().to_array();
        self.handle(
            by,
            Up::Swing {
                target,
                action,
                from,
                guards,
            },
        );
    }

    fn casts(&mut self, by: u32, skill: u32, aim: Aim) {
        let (from, guards) = (HERE, false);
        self.handle(
            by,
            Up::Cast {
                skill,
                aim,
                from,
                guards,
            },
        );
    }

    fn moves(&mut self, by: u32, to: IVec2, step: Step) {
        let at = to.as_vec2().to_array();
        self.handle(by, Up::Move { at, step });
    }

    fn replies(&mut self, by: u32, option: u8) {
        let input = String::new();
        self.handle(by, Up::NpcReply { option, input });
    }

    fn says(&mut self, by: u32, channel: u8, to: &str, body: &str) {
        let (to, body) = (to.into(), body.into());
        self.handle(
            by,
            Up::Say {
                channel,
                to,
                body,
                seq: 0,
            },
        );
    }

    fn put(&mut self, id: u32, map: MapId, cell: IVec2) {
        self.relocate(id, map, cell.to_array());
    }

    fn hero(&self, id: u32) -> &net::Hero {
        &self.players[&id].hero
    }

    fn status(&self, id: u32) -> &rules::status::Status {
        &self.players[&id].fight.status
    }

    /// Hero `name` as the database has it.
    fn saved(&self, name: &str) -> net::Hero {
        self.db.hero(name).unwrap().unwrap()
    }
}

/// How many blows an inbox tells hero `id` took.
fn struck(inbox: &Inbox, id: u32) -> usize {
    let hits = inbox.try_iter();
    hits.filter(|m| matches!(m, Down::Struck { id: i, .. } if *i == id))
        .count()
}

/// `world` with a copy of the data it edits, in a folder of its own named after `test`.
fn own_data(world: World, test: &str) -> (World, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("fetih-{test}-{}", std::process::id()));
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let langs = data::Lang::ALL.map(|lang| dir.join("lang").join(lang.code()));
    for dir in &langs {
        std::fs::create_dir_all(dir).unwrap();
    }
    for file in ["maps.toml", "spawns.toml"] {
        std::fs::copy(data.join(file), dir.join(file)).unwrap();
    }
    for dir in langs.iter().chain([&dir]) {
        std::fs::write(dir.join("npcs.toml"), "").unwrap();
    }
    (world.with_data_dir(dir.clone()).unwrap(), dir)
}

/// A living monster that fights back, and of which `is` holds.
fn prey(world: &World, is: impl Fn(&Monster) -> bool) -> u32 {
    let fights = |m: &Monster| m.hp > 0 && !m.kind.passive && !m.kind.guard;
    let mut all = world.monsters.iter();
    *all.find(|(_, m)| fights(m) && is(m)).unwrap().0
}

type Editable = (
    Vec<(u32, net::NpcEdit, net::Cell)>,
    Vec<(u32, net::SpawnArea)>,
    Vec<(u32, net::PortalEdit)>,
    Option<(MapId, net::Cell)>,
);

/// What a game master was last told it can edit: NPCs, spawns, portals and the revive point.
fn editable(gm: &Inbox) -> Editable {
    let told = |m| match m {
        Down::Editable {
            npcs,
            spawns,
            portals,
            revive,
            ..
        } => Some((npcs, spawns, portals, revive)),
        _ => None,
    };
    gm.try_iter().filter_map(told).last().unwrap()
}

/// Numbers below what is asked, the same each run.
fn random(seed: u64) -> impl FnMut(i32) -> i32 {
    let mut s = seed;
    move |below| {
        s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let z = (s ^ (s >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % below as u64) as i32
    }
}

/// The last page an NPC has shown.
fn dialog(inbox: &Inbox) -> net::NpcDialog {
    let page = |m| match m {
        Down::NpcDialog(d) => Some(d),
        _ => None,
    };
    inbox.try_iter().filter_map(page).last().unwrap()
}

/// Makes game master `id` a fresh hero of `profession` and `level`.
fn becomes(world: &mut World, id: u32, profession: u8, level: u32) {
    let (exp, hp, mp) = (0, 100, 0);
    let to = Command::Become {
        profession,
        level,
        exp,
        hp,
        mp,
    };
    world.commands(id, to);
}

/// Changes hero `id` as nothing in the world would.
fn edit(world: &mut World, id: u32, change: impl FnOnce(&mut net::Hero)) {
    let p = world.player(id);
    change(&mut p.hero);
    p.refit();
}

pub(super) fn new_world() -> Option<World> {
    let path = tq::pack_dir();
    if !path.exists() {
        return None;
    }
    let db = Db::open(Path::new(":memory:")).unwrap();
    Some(World::new(Vfs::pack(&path).unwrap(), db).unwrap())
}

#[test]
fn monster_steps_around_a_wall_to_attack_range() {
    let mut map = open_map(9, 9);
    for row in 1..map.height {
        map.blocked[(row * map.width + 4) as usize] = true;
    }
    let home = IVec2::new(2, 4);
    let hero = IVec2::new(6, 4);
    let mut cell = home;
    for _ in 0..7 {
        let next = map
            .monster_step(cell, hero, 1, (home, LEASH), &held([]))
            .unwrap();
        assert_eq!(far(cell, next), 1);
        assert!(map.walkable(next));
        cell = next;
    }
    assert_eq!(far(cell, hero), 1);
    assert_eq!(
        map.monster_step(cell, hero, 1, (home, LEASH), &held([])),
        None
    );
    assert_eq!(
        map.monster_step(
            home,
            home + IVec2::X * (LEASH + 2),
            1,
            (home, LEASH),
            &held([])
        ),
        None
    );

    map.blocked[4] = true;
    assert_eq!(
        map.monster_step(home, hero, 1, (home, LEASH), &held([])),
        None
    );
}

fn shown(m: &Monster, now: f64) -> ([i32; 2], [i32; 2], f32) {
    match monster_appear(m, 7, now) {
        Down::MonsterAppear {
            from, cell, facing, ..
        } => (from, cell, facing),
        _ => unreachable!(),
    }
}

#[test]
fn a_monster_comes_into_sight_facing_and_walking_the_way_it_went() {
    let spawn = Spawn {
        map: start().map,
        at: IVec2::new(10, 10),
        spread: 2,
        amount: 1,
        respawn_ms: 1000.0,
        kind: &data::get().monsters["pheasant"],
        dir: 0,
        toml: None,
        once: false,
        camp: None,
        walled_from: Vec::new(),
    };
    let mut m = Monster::new(0, &spawn, spawn.at, 0.0);
    let east = rules::geo::facing(IVec2::new(10, 10), IVec2::new(11, 10));
    assert_ne!(east, 0.0);

    m.go(IVec2::new(11, 10), Gait::Walk, 5_000.0);
    assert_eq!(shown(&m, 5_000.0), ([10, 10], [11, 10], east));
    assert_eq!(
        shown(&m, 5_000.0 + STEP_MS - 1.0),
        ([10, 10], [11, 10], east)
    );
    // Its step done, it stands where it got to, still facing that way.
    assert_eq!(
        shown(&m, 5_000.0 + STEP_MS + 2_000.0),
        ([11, 10], [11, 10], east)
    );

    m.go(IVec2::new(13, 12), Gait::Run(300.0), 9_000.0);
    let (from, _, facing) = shown(&m, 9_100.0);
    assert_eq!(from, [11, 10]);
    assert_eq!(
        facing,
        rules::geo::facing(IVec2::new(11, 10), IVec2::new(13, 12))
    );

    // Born again, it stands where it rose, facing as it was.
    m.go(IVec2::new(10, 10), Gait::Born, 12_000.0);
    assert_eq!(shown(&m, 12_000.0).0, [10, 10]);
}

fn held(cells: impl IntoIterator<Item = IVec2>) -> Held {
    let mut held = Held::new(IVec2::ZERO, 64);
    cells.into_iter().for_each(|c| held.insert(c));
    held
}

fn open_map(width: i32, height: i32) -> Map {
    Map {
        width,
        height,
        blocked: vec![false; (width * height) as usize],
        altitude: vec![0; (width * height) as usize],
        water: vec![false; (width * height) as usize],
        region: vec![0; (width * height) as usize],
        landings: OnceLock::new(),
    }
}

/// Steps each of `monsters` toward `hero` in turn, as the tick does, until none moves.
fn crowd(map: &Map, hero: IVec2, monsters: &mut [(IVec2, IVec2)]) -> usize {
    for round in 0..60 {
        let mut moved = false;
        for i in 0..monsters.len() {
            let (cell, home) = monsters[i];
            let others = (0..monsters.len()).filter(|&j| j != i);
            let taken = held(others.map(|j| monsters[j].0).chain([hero]));
            if let Some(next) = map.monster_step(cell, hero, 1, (home, LEASH), &taken) {
                assert_eq!(far(cell, next), 1);
                assert!(!taken.contains(next), "{next} is held");
                assert!(!taken.squeezes(cell, next), "{cell} squeezes to {next}");
                monsters[i].0 = next;
                moved = true;
            }
        }
        if !moved {
            return round;
        }
    }
    panic!("the crowd never settles");
}

#[test]
fn monsters_ring_a_hero_and_wait_behind_when_the_ring_is_full() {
    let map = open_map(25, 25);
    let hero = IVec2::new(12, 12);
    let mut monsters: Vec<_> = (0..12)
        .map(|i| {
            let at = IVec2::new(6 + i, 3 + i % 3);
            (at, at)
        })
        .collect();
    crowd(&map, hero, &mut monsters);
    let cells: HashSet<IVec2> = monsters.iter().map(|m| m.0).collect();
    assert_eq!(
        cells.len(),
        monsters.len(),
        "two share a cell: {monsters:?}"
    );
    assert!(!cells.contains(&hero));
    let ring = cells.iter().filter(|&&c| far(c, hero) == 1).count();
    assert_eq!(ring, 8, "every cell round the hero is taken");
    assert!(cells.iter().all(|&c| far(c, hero) <= 2), "{cells:?}");
}

#[test]
fn monsters_queue_through_a_doorway_one_at_a_time() {
    // A wall down x = 8 with a door at y = 6; the hero waits past it.
    let mut map = open_map(17, 13);
    for y in 0..13 {
        if y != 6 {
            map.blocked[(y * 17 + 8) as usize] = true;
        }
    }
    let hero = IVec2::new(12, 6);
    let mut monsters: Vec<_> = [IVec2::new(2, 5), IVec2::new(2, 6), IVec2::new(2, 7)]
        .map(|at| (at, at))
        .to_vec();
    crowd(&map, hero, &mut monsters);
    let cells: HashSet<IVec2> = monsters.iter().map(|m| m.0).collect();
    assert_eq!(cells.len(), 3);
    assert!(cells.iter().all(|&c| far(c, hero) == 1), "{cells:?}");
}

#[test]
fn a_monster_never_squeezes_between_two_others() {
    let map = open_map(9, 9);
    let from = IVec2::new(4, 4);
    let taken = held([IVec2::new(5, 4), IVec2::new(4, 5)]);
    let next = map
        .monster_step(from, IVec2::new(8, 8), 1, (from, LEASH), &taken)
        .unwrap();
    assert!(!taken.contains(next) && next != IVec2::new(5, 5), "{next}");
    // Walled in by others, it waits.
    let around = held(NEIGHBORS.map(|d| from + d));
    assert_eq!(
        map.monster_step(from, IVec2::new(8, 8), 1, (from, LEASH), &around),
        None
    );
}

#[test]
fn heroes_come_in_beside_one_who_stands_where_they_left_off() {
    let Some(mut world) = new_world() else { return };
    let _first = join(&mut world, 1, "First");
    let _second = join(&mut world, 2, "Second");
    let (a, b) = (world.players[&1].cell(), world.players[&2].cell());
    assert_eq!(world.hero(1).map, world.hero(2).map);
    assert_ne!(a, b, "both came in on {a}");
    assert!(far(a, b) <= ARRIVAL);
    assert!(world.walkable(world.hero(2).map, b));
}

#[test]
fn a_thrown_role_lands_short_of_one_in_the_way() {
    let Some(mut world) = new_world() else { return };
    let _a = join(&mut world, 1, "Thrown");
    let _b = join(&mut world, 2, "Standing");
    let map = world.hero(1).map;
    let from = world.players[&1].cell();
    let Some(to) = (2..6)
        .map(|d| from + IVec2::X * d)
        .take_while(|&c| world.walkable(map, c))
        .last()
    else {
        return;
    };
    world.place_player(2, map, to.as_vec2());
    let landed = world.landing(map, Target::Hero(1), from.as_vec2(), to.as_vec2());
    let landed = rules::geo::cell(landed);
    assert_ne!(landed, to);
    assert!(world.walkable(map, landed));
    assert!(far(landed, from) < far(to, from));
}

#[test]
fn game_masters_edit_cells_and_place_npcs_on_blocked_ground() {
    let Some(world) = new_world() else { return };
    let (mut world, dir) = own_data(world, "cells");
    let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
    let names = || data::Lang::ALL.map(|lang| read(&format!("lang/{}/npcs.toml", lang.code())));
    let original = read("maps.toml");
    let gm = join_as(&mut world, 1, "Editor", net::Role::GameMaster);
    let player = join(&mut world, 2, "Observer");
    let (map, at) = (world.hero(1).map, world.players[&1].cell());
    let free =
        |c: &IVec2| world.walkable(map, *c) && !world.cells[&map].contains_key(&c.to_array());
    let mut nearby = NEIGHBORS.into_iter().map(|d| at + d).filter(free);
    let (near, other) = (nearby.next().unwrap(), nearby.next().unwrap());
    let cell = near.to_array();
    let open = |world: &mut World| [near, other].map(|c| world.walkable(map, c));
    let cells = vec![cell, other.to_array(), cell];
    let block = || Command::SetBlocked {
        map,
        cells: cells.clone(),
        blocked: true,
    };

    // Only a game master blocks cells, undoes that and does it again.
    world.commands(2, block());
    assert_eq!(open(&mut world), [true; 2]);
    world.commands(1, block());
    assert_eq!(open(&mut world), [false; 2]);
    let grid = world.map(map).unwrap();
    assert_eq!(grid.region[grid.at(near).unwrap()], 0);
    assert!(
        player
            .hears(|m| matches!(m, Down::Cells { changes, .. } if changes.contains(&(cell, true))))
    );
    world.commands(2, Command::Undo);
    assert_eq!(open(&mut world), [false; 2]);
    world.commands(1, Command::Undo);
    assert_eq!(open(&mut world), [true; 2]);
    assert_eq!(read("maps.toml"), original);
    world.commands(1, Command::Redo);
    assert_eq!(open(&mut world), [false; 2]);
    assert!(world.set_blocked(1, map, vec![[-1, 0]], false).is_err());

    // An NPC may stand on a blocked cell, but not off the map.
    let edit = net::NpcEdit {
        key: String::new(),
        name: " Guide ".into(),
        look: 1,
        dir: 9,
        face: Some(3),
        shop: false,
    };
    assert!(world.add_editor_npc(1, edit.clone(), [-1, 0]).is_err());
    world.add_editor_npc(1, edit.clone(), cell).unwrap();
    let id = *world.npcs.keys().max().unwrap();
    let npc = &world.npcs[&id];
    assert_eq!((npc.cell, npc.dir, npc.face), (near, 1, Some(3)));
    assert_eq!(npc.name, "Guide");
    let key = npc.key.clone();
    let line = format!("{key} = \"Guide\"\n");
    let named = [line.clone(), format!("# {line}")];
    assert_eq!(names(), named);
    // A copy can't share its key.
    let copy = net::NpcEdit {
        key: key.clone(),
        ..edit
    };
    world.add_editor_npc(1, copy, cell).unwrap();
    assert_ne!(world.npcs[&(id + 1)].key, key);
    world.history(1, false).unwrap();
    assert_eq!(names(), named);

    let (_, edit, _) = editable(&gm).0.into_iter().find(|n| n.0 == id).unwrap();
    assert!(world.place_npc(1, id, edit.clone(), [-1, 0]).is_err());
    world.place_npc(1, id, edit.clone(), at.to_array()).unwrap();
    world.place_npc(1, id, edit, cell).unwrap();
    let mut reloaded = new_world().unwrap().with_data_dir(dir.clone()).unwrap();
    assert!(!reloaded.walkable(map, near));
    world.remove_npc(1, id).unwrap();
    assert_eq!(names(), ["", ""]);
    for (redo, stands) in [(false, near), (false, at), (true, near)] {
        world.history(1, redo).unwrap();
        assert_eq!(names()[0], line);
        assert_eq!(world.npcs[&id].cell, stands);
    }

    // A new edit leaves nothing to do again, and one made to the file by hand is kept.
    world.set_blocked(1, map, cells, false).unwrap();
    assert!(world.history(1, true).is_err());
    assert_eq!(read("maps.toml"), original);
    std::fs::write(dir.join("maps.toml"), "# external edit").unwrap();
    assert!(world.history(1, false).is_err());
    assert_eq!(open(&mut world), [true; 2]);
    assert_eq!(read("maps.toml"), "# external edit");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn undo_redo_restores_spawn_indices_portals_and_points() {
    let Some(world) = new_world() else { return };
    let (mut world, dir) = own_data(world, "history");
    let files = || {
        ["maps", "spawns"]
            .map(|f| std::fs::read_to_string(dir.join(f.to_owned() + ".toml")).unwrap())
    };
    let original = files();
    let _gm = join_as(&mut world, 1, "Mapper", net::Role::GameMaster);
    let start = world.home();
    let map = start.map;
    // The first two spawns in the file, and the map's portals and revive point.
    let [first, second] = [0, 1].map(|n| {
        let mut spawns = world.spawns.iter();
        spawns
            .position(|s| s.map == map && s.toml == Some(n))
            .unwrap()
    });
    let state = |world: &mut World| {
        let places = [first, second].map(|n| world.spawns[n].toml);
        (places, world.portals(map), world.map_revives[&map])
    };
    let before = state(&mut world);
    let (to, land) = (self::map("job_center"), [51, 70]);
    let portal = net::PortalEdit {
        at: start.at,
        to,
        land,
    };
    world.remove_spawn(1, first as u32).unwrap();
    world.place_portal(1, None, portal).unwrap();
    world.set_revive(1, Some((to, land))).unwrap();
    let after = state(&mut world);
    assert_eq!(after.0, [None, Some(0)]);
    assert_eq!(after.1.len(), before.1.len() + 1);
    assert_eq!(after.2, Some(data::Place { map: to, at: land }));
    for (redo, wanted) in [(false, &before), (true, &after)] {
        for _ in 0..3 {
            world.history(1, redo).unwrap();
        }
        assert_eq!(state(&mut world), *wanted);
        assert_eq!(files() == original, !redo);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn game_masters_move_npcs_and_change_spawns() {
    let Some(mut world) = new_world() else { return };
    let gm = join_as(&mut world, 1, "Placer", net::Role::GameMaster);
    let (npcs, spawns, ..) = editable(&gm);
    let (id, npc, _) = npcs[0].clone();
    let key = "moved".into();
    let cell = world.hero(1).cell;
    world.commands(
        1,
        Command::PlaceNpc {
            id,
            npc: net::NpcEdit { key, ..npc },
            cell,
        },
    );
    let npc = &world.npcs[&id];
    assert_eq!(
        (npc.key.as_str(), npc.cell),
        ("moved", IVec2::from_array(cell))
    );
    assert!(gm.hears(|m| matches!(m, Down::NpcAppear { id: n, .. } if n == id)));

    // Those after one taken out move up in the file.
    let (first, (second, area)) = (spawns[0].0, spawns[1].clone());
    let from = |world: &World, spawn: u32| {
        world
            .monsters
            .values()
            .filter(|m| m.spawn == spawn as usize)
            .count()
    };
    world.commands(1, Command::RemoveSpawn(first));
    assert_eq!(world.spawns[second as usize].toml, Some(0));
    assert_eq!(from(&world, first), 0);
    let spawn = net::SpawnArea { amount: 2, ..area };
    world.commands(
        1,
        Command::PlaceSpawn {
            id: Some(second),
            spawn,
        },
    );
    assert_eq!(from(&world, second), 2);

    // One a game master makes doesn't come back.
    let monsters = world.monsters.len();
    let monster = "pheasant".into();
    world.commands(1, Command::SpawnMonster { monster, cell });
    assert_eq!(world.monsters.len(), monsters + 1);
    let one = *world.monsters.keys().max().unwrap();
    world.hurt_monster(1, one, u32::MAX, None, net::Harm::Blow, false);
    world.tick(world.now() + 6000.0);
    assert!(!world.monsters.contains_key(&one));
}

#[test]
fn game_masters_edit_portals_and_map_spawn_points() {
    let Some(mut world) = new_world() else { return };
    let gm = join_as(&mut world, 1, "Portaler", net::Role::GameMaster);
    let player = join(&mut world, 2, "Walker");
    let (to, land) = (map("job_center"), [51, 70]);
    let at = world.hero(1).cell;
    let portal = net::PortalEdit { at, to, land };
    world.commands(1, Command::PlacePortal { id: None, portal });
    assert!(player.hears(|m| matches!(m, Down::Portals(l) if l.contains(&portal))));
    let id = editable(&gm).2.last().unwrap().0;
    let from = world.hero(2).map;
    for (stunned_until, reached) in [(world.now() + 60_000.0, from), (0.0, to)] {
        world.player(2).fight.status.stunned_until = stunned_until;
        world.handle(
            2,
            Up::Portal {
                map: to,
                cell: land,
            },
        );
        assert_eq!(world.hero(2).map, reached);
    }

    world.commands(1, Command::SetRevive(Some((to, land))));
    world.commands(1, Command::RemovePortal(id));
    let (.., portals, revive) = editable(&gm);
    assert_eq!(revive, Some((to, land)));
    assert!(portals.iter().all(|p| p.0 != id));
}

#[test]
fn visibility_crosses_blocks_and_clears_when_roles_leave() {
    let Some(mut world) = new_world() else { return };
    let one = join(&mut world, 1, "Walker");
    let two = join(&mut world, 2, "Neighbor");
    let map = start().map;
    world.maps.insert(map, Some(open_map(100, 100)));
    let outside = IVec2::new(VIEW - 1, VIEW);
    let inside = IVec2::new(VIEW, VIEW);
    let edge = IVec2::new(VIEW * 2, VIEW);
    let beyond = edge + IVec2::X * VIEW;
    one.forget();
    world.put(1, map, outside);
    world.put(2, map, edge);
    let monster = *world.monsters.keys().next().unwrap();
    world.move_monster(monster, edge, Gait::Walk);
    let item = world.next_ground;
    let stack = [data::get().items["meteor"], 1, 0];
    world.put_ground(map, edge, stack, None, None, world.now());
    // Which of the hero, the monster and the item come into sight, and which go out of it.
    let sees = |inbox: &Inbox| {
        let mut seen = [[false; 3]; 2];
        for m in inbox.try_iter() {
            match m {
                Down::Appear { id: 2, .. } => seen[0][0] = true,
                Down::MonsterAppear { id, .. } if id == monster => seen[0][1] = true,
                Down::GroundItem { id, .. } if id == item => seen[0][2] = true,
                Down::Gone(2) => seen[1][0] = true,
                Down::MonsterGone(id) if id == monster => seen[1][1] = true,
                Down::GroundGone(id) if id == item => seen[1][2] = true,
                _ => {}
            }
        }
        seen
    };
    assert_eq!(sees(&one)[0], [false; 3]);
    let p = &world.players[&1];
    assert!(!p.heroes.contains(&2) && !p.monsters.contains(&monster) && !p.ground.contains(&item));

    two.forget();
    world.moves(1, inside, Step::Run);
    assert_eq!(sees(&one), [[true; 3], [false; 3]]);
    assert!(two.hears(|msg| matches!(msg, Down::Appear { id: 1, .. })));

    world.move_monster(monster, beyond, Gait::Walk);
    assert_eq!(sees(&one), [[false; 3], [false, true, false]]);
    assert!(
        world
            .monster_blocks
            .near(map, edge, 0)
            .all(|(id, _)| id != monster)
    );
    world.move_monster(monster, edge, Gait::Walk);
    let west = rules::geo::facing(beyond, edge);
    assert!(one.hears(|msg| matches!(
        msg,
        Down::MonsterAppear { id, from, facing, .. }
            if id == monster && from == beyond.to_array() && facing == west
    )));
    world.move_monster(monster, edge, Gait::Born);
    for inbox in [&one, &two] {
        assert!(inbox.hears(|msg| matches!(msg, Down::MonsterBorn { id, .. } if id == monster)));
    }

    world.put(2, self::map("market"), inside);
    world.moves(1, outside, Step::Run);
    assert_eq!(sees(&one)[1], [true; 3]);
    world.remove_ground(item);
    assert!(!world.ground_occupied(map, edge));
    world.left(1);
    for (id, cell) in [(2, edge), (1, outside)] {
        assert!(world.player_blocks.near(map, cell, 0).all(|(i, _)| i != id));
    }
}

#[test]
fn a_team_hears_how_its_members_are_when_that_changes() {
    let Some(mut world) = new_world() else { return };
    let leader = join(&mut world, 1, "Captain");
    let _member = join(&mut world, 2, "Hunter");
    let bystander = join(&mut world, 3, "Bystander");
    world.handle(1, Up::Team(TeamAction::Create));
    world.handle(1, Up::Team(TeamAction::Invite(2)));
    world.handle(2, Up::Team(TeamAction::Accept(1)));
    let max = world.players[&2].stats().max_hp;
    world.player(2).hero.hp = max / 2;
    let life = |rx: &Inbox| {
        let of = |msg| match msg {
            Down::TeamStates(states) => states.iter().find(|s| s.id == 2).map(|s| s.life),
            _ => None,
        };
        rx.try_iter().filter_map(of).last()
    };
    let now = world.now();
    world.tick_teams(now);
    assert_eq!(life(&leader), Some((max / 2 * 100).div_ceil(max) as u8));
    world.tick_teams(now + TEAM_STATES_MS);
    assert_eq!(life(&leader), None, "nothing changed");
    assert_eq!(life(&bystander), None);
}

#[test]
fn team_requests_gate_membership_and_kills_give_no_team_exp() {
    use TeamAction::*;
    let Some(mut world) = new_world() else { return };
    let leader = join(&mut world, 1, "Captain");
    let member = join(&mut world, 2, "Hunter");
    let bystander = join(&mut world, 3, "Bystander");
    let team = |world: &mut World, id, act| {
        world.handle(id, Up::Team(act));
        world.players[&2].team
    };
    let asked = |inbox: &Inbox, by, invites| {
        inbox.hears(
            |m| matches!(m, Down::TeamRequest { from, invite, .. } if from == by && invite == invites),
        )
    };
    let roster = |ids: &[u32]| {
        member.hears(|msg| {
            matches!(msg, Down::TeamRoster { members, .. } if members.iter().map(|p| &p.id).eq(ids))
        })
    };
    let said = |inbox: &Inbox| {
        inbox.hears(|m| {
            matches!(
                m,
                Down::Said {
                    channel: net::TEAM_CHAT,
                    ..
                }
            )
        })
    };
    team(&mut world, 1, Create);
    assert_eq!(team(&mut world, 2, Accept(1)), None, "nobody asked it");
    team(&mut world, 1, Invite(2));
    assert!(asked(&member, 1, true));
    world.tick(world.now() + REQUEST_MS);
    assert_eq!(team(&mut world, 2, Accept(1)), None, "too late");
    team(&mut world, 2, Join(1));
    assert!(asked(&leader, 2, false));
    assert_eq!(team(&mut world, 1, Accept(2)), Some(1));
    assert!(roster(&[1, 2]));

    // The team shares loot only by its rule, and never the rare.
    let now = world.now();
    let stack = [data::get().items["stancher"], 1, 0];
    let item = world.next_ground;
    let cell = IVec2::from_array(start().at);
    let owner = world.hero(1).name.clone();
    world.put_ground(start().map, cell, stack, Some(owner.clone()), None, now);
    world.handle(2, Up::PickUp(item));
    assert!(world.ground.contains_key(&item));
    team(&mut world, 1, Toggle(TeamRule::Items));
    world.handle(3, Up::PickUp(item));
    assert!(world.ground.contains_key(&item));
    world.handle(2, Up::PickUp(item));
    assert_eq!(world.hero(2).bag[0], Some(stack));
    let meteor = [data::get().items["meteor"], 1, 0];
    assert!(!world.shares_loot(&world.players[&2], &owner, meteor));
    team(&mut world, 1, Toggle(TeamRule::Recruiting));
    team(&mut world, 3, Join(1));
    assert!(!asked(&leader, 3, false));

    world.says(1, net::TEAM_CHAT, "", "Ready");
    assert!(said(&member) && !said(&bystander));
    let prey = prey(&world, |m| m.map == start().map);
    let near = world.monsters[&prey].cell;
    world.relocate(2, start().map, near.to_array());
    let had = [1, 2, 3].map(|id| world.hero(id).exp);
    world.hurt_monster(1, prey, u32::MAX, None, net::Harm::Blow, false);
    let got = [1, 2, 3].map(|id| world.hero(id).exp - had[id as usize - 1]);
    assert!(got[0] > 0 && got[0] == got[1] && got[2] == 0, "{got:?}");

    // Only its leader kicks; distance parts nobody.
    team(&mut world, 2, Kick(1));
    assert_eq!(world.team_members(1), [1, 2]);
    world.relocate(2, map("phoenix_castle"), [193, 266]);
    world.says(1, net::TEAM_CHAT, "", "Still here");
    assert!(said(&member));
    world.left(1);
    assert!(roster(&[2]));
    assert_eq!(team(&mut world, 2, Dismiss), None);
}

#[test]
fn donations_pay_once_and_rank_offline_heroes() {
    let Some(mut world) = new_world() else { return };
    let first = join(&mut world, 1, "First");
    let second = join(&mut world, 2, "Second");
    world.player(1).hero.silver = 300_000;
    world.player(2).hero.silver = 330_000;
    for amount in [0, net::MIN_DONATION - 1, 300_001] {
        world.handle(1, Up::Donate(amount));
    }
    assert_eq!(world.hero(1).silver, 300_000);
    assert!(world.donors.is_empty());
    world.handle(1, Up::Donate(30_000));
    world.handle(1, Up::Donate(270_000));
    world.handle(1, Up::Donate(30_000));
    let saved = world.saved("First");
    assert_eq!((saved.silver, saved.donated), (0, 300_000));
    let told: Vec<_> = second.try_iter().collect();
    assert!(told.iter().any(|m| matches!(m, Down::Title(1, 1))));
    assert!(!told.iter().any(|m| matches!(m, Down::Donors(_))));
    world.handle(2, Up::Donate(300_000));
    assert_eq!(world.donors[0].name, "First");
    world.handle(2, Up::Donate(30_000));
    assert!(!first.hears(|m| matches!(m, Down::Donors(_) | Down::Nobility { rank: 2, .. })));
    world.handle(1, Up::Donors);
    let told: Vec<_> = first.try_iter().collect();
    let place = |m: &Down| {
        matches!(
            m,
            Down::Nobility {
                rank: 2,
                total: 300_000
            }
        )
    };
    assert!(told.iter().any(place));
    assert!(
        told.iter()
            .any(|m| matches!(m, Down::Donors(top) if top[0].name == "Second"))
    );
    world.players.clear();
    let donors = world.db.donors().unwrap();
    assert_eq!(donors.len(), 2);
    assert_eq!(donors[0].name, "Second");
    assert_eq!(donors[1].total, 300_000);
}

#[test]
fn presents_are_spent_ranked_and_kept() {
    let Some(mut world) = new_world() else { return };
    let _man = join(&mut world, 1, "Giver");
    let woman = join(&mut world, 2, "Lady");
    let watcher = join(&mut world, 3, "Onlooker");
    world.player(2).hero.body = 1;
    let item = |key: &str, count| {
        let kind = data::Present::by_key(key).unwrap();
        let what = Some(data::PresentStack { kind, count });
        let mut items = data::get().all_items();
        items.find(|i| i.present == what).unwrap().id
    };
    let bag = &mut world.player(1).hero.bag;
    bag[0] = Some([item("lily", 99), 1, 0]);
    bag[1] = Some([item("kiss", 9), 1, 0]);
    bag[2] = Some([1050000, 20, 0]);
    woman.forget();
    watcher.forget();
    let give = |world: &mut World, to, slot| world.handle(1, Up::Gift { to, slot });

    // Not to a man, not a man's gift to a woman, only presents, and no free one below its level.
    for (to, slot) in [(3, 0), (1, 0), (2, 1), (2, 2), (2, 7), (9, 0)] {
        give(&mut world, to, Some(slot));
    }
    give(&mut world, 2, None);
    assert!(!woman.hears(|m| matches!(m, Down::Gift { .. })));

    give(&mut world, 2, Some(0));
    give(&mut world, 2, Some(0));
    assert_eq!(world.hero(1).bag[0], None);
    assert!(world.hero(1).bag[1].is_some());
    edit(&mut world, 1, |hero| hero.level = net::FREE_GIFT_LEVEL);
    give(&mut world, 2, None);
    give(&mut world, 2, None);
    let gifts = |m| match m {
        Down::Gifts(g) => Some(g),
        _ => None,
    };
    let counts = [1, 99, 0, 0];
    assert_eq!(
        woman.try_iter().filter_map(gifts).last().unwrap(),
        net::Gifts {
            today: counts,
            total: counts,
            senders: vec![("Giver".into(), counts)],
            free: true,
            suits: [true, true, false, false],
            suit: None,
        }
    );
    let seen: Vec<_> = watcher.try_iter().collect();
    let given = seen
        .iter()
        .filter(|m| matches!(m, Down::Gift { from: 1, to: 2, .. }));
    assert_eq!(given.count(), 2);
    assert!(
        seen.iter()
            .any(|m| matches!(m, Down::FlowerMark(2, Some(mark)) if mark.tier == 1 && mark.today))
    );

    // Putting on a Flower Fairy suit updates her look when #1, and is refused otherwise.
    world.handle(2, Up::FlowerSuit(Some(data::Present::Orchid)));
    assert_eq!(world.player(2).flower_suit, None);
    world.handle(2, Up::FlowerSuit(Some(data::Present::Lily)));
    assert_eq!(world.player(2).flower_suit, Some(data::Present::Lily));
    assert_eq!(world.player(2).look.armor, rules::hero::FLOWER_SUITS[1].0);

    // The next day starts today's counts again, and gives another free one.
    let day = world.gifts.day;
    world.epoch_ms += 24.0 * 3_600_000.0;
    world.tick_gifts(world.now());
    assert_eq!(world.gifts.day, day + 1);
    give(&mut world, 2, None);
    let saved = world.saved("Giver");
    assert_eq!((saved.bag[0], saved.gift_day), (None, day + 1));
    let board = gift::Board::load(&world.db, day + 1).unwrap();
    for present in data::Present::ALL {
        assert_eq!(board.top(present), world.gifts.top(present));
    }
    assert_eq!(board.top(data::Present::RedRose), [("Lady".to_string(), 2)]);
    let lady = world.hero(2);
    assert_eq!(board.mark(lady), world.gifts.mark(lady));
}

#[test]
fn view_equip_sends_active_gear_and_blocks_invisible_targets() {
    let Some(mut world) = new_world() else { return };
    let one = join(&mut world, 1, "Viewer");
    let _two = join(&mut world, 2, "Target");
    let now = world.now();
    let right = net::Gear::Right as usize;
    let (weapon, alt_weapon) = ([410003, 1, 0], [420003, 1, 0]);
    edit(&mut world, 2, |hero| {
        hero.worn[right] = Some(weapon);
        hero.alt = vec![None; net::WORN_SLOTS];
        hero.alt[right] = Some(alt_weapon);
        hero.alt_pos = vec![[0, 0]; net::WORN_SLOTS];
        hero.alt_pos[right] = [1, 2];
        hero.alt_on = true;
    });

    world.player(2).fight.status.invisible_until = now + 5000.0;
    world.handle(1, Up::ViewEquip { hero: 2 });
    assert!(one.hears(|m| matches!(m, Down::Refuse(line) if line.key == "cannot_view_equip")));

    // It sees the set that is worn.
    world.player(2).fight.status.invisible_until = 0.0;
    world.handle(1, Up::ViewEquip { hero: 2 });
    let shown = one.try_iter().find_map(|m| match m {
        Down::PeerEquip(info) => Some(info),
        _ => None,
    });
    let shown = shown.unwrap();
    assert_eq!(shown.name, "Target");
    assert_eq!(
        (shown.worn[right], shown.worn_pos[right]),
        (Some(alt_weapon), [1, 2])
    );
}

#[test]
fn silver_trades_require_both_players_to_accept_the_current_offer() {
    let Some(mut world) = new_world() else { return };
    let _one = join(&mut world, 1, "Seller");
    let _two = join(&mut world, 2, "Buyer");
    world.player(1).hero.silver = 100;
    world.player(2).hero.silver = 30;
    world.handle(1, Up::TradeAsk { hero: 2 });
    world.handle(2, Up::TradeAsk { hero: 1 });
    let opening = world.trade_revision;
    world.handle(1, Up::TradeSilver(101));
    assert_eq!(world.trade_revision, opening);
    world.handle(1, Up::TradeSilver(75));
    let first = world.trade_revision;
    world.handle(1, Up::TradeAgree(first));
    world.handle(2, Up::TradeSilver(10));
    let revised = world.trade_revision;
    world.handle(2, Up::TradeAgree(revised));
    world.handle(1, Up::TradeAgree(first));
    assert_eq!(world.hero(1).silver, 100);
    assert_eq!(world.hero(2).silver, 30);
    world.handle(1, Up::TradeAgree(revised));
    assert_eq!(world.saved("Seller").silver, 35);
    assert_eq!(world.saved("Buyer").silver, 95);
    assert!(world.players[&1].trade.is_none() && world.players[&2].trade.is_none());
}

#[test]
fn everyone_near_sees_a_firework() {
    let Some(mut world) = new_world() else { return };
    let one = join(&mut world, 1, "First");
    let two = join(&mut world, 2, "Second");
    let item = data::get().items["my_wish"];
    world.player(1).hero.bag[0] = Some([item, 1, 0]);
    world.handle(1, Up::Use(net::Spot::Bag(0)));
    assert_eq!(world.hero(1).bag[0], None);
    for hero in [&one, &two] {
        assert!(hero.hears(|msg| matches!(msg, Down::Firework { item: i, .. } if i == item)));
    }
}

#[test]
fn shared_loot_and_trade_keep_one_copy_across_relogins() {
    let Some(mut world) = new_world() else { return };
    let one = join_as(&mut world, 1, "First", net::Role::GameMaster);
    let two = join(&mut world, 2, "Second");
    let (map, cell) = (start().map, start().at);
    let stack = [data::get().items["meteor"], 1, 0];
    let spawn = || Command::SpawnItem { stack, cell };
    let empty = |name: &str, world: &World| world.saved(name).bag.iter().all(Option::is_none);
    // Only a game master's panel makes items.
    world.commands(2, spawn());
    assert!(world.ground.is_empty());

    world.commands(1, spawn());
    let item = *world.ground.keys().next().unwrap();
    assert!(two.hears(|msg| matches!(msg, Down::GroundItem { id, .. } if id == item)));
    world.handle(1, Up::PickUp(item));
    world.handle(2, Up::PickUp(item));
    assert_eq!(
        (world.hero(1).bag[0], world.hero(2).bag[0]),
        (Some(stack), None)
    );
    for inbox in [&one, &two] {
        assert!(inbox.hears(|msg| matches!(msg, Down::GroundGone(id) if id == item)));
    }

    let drop = |slot| Up::Drop { slot, near: cell };
    world.handle(1, drop(0));
    let item = *world.ground.keys().next().unwrap();
    assert!(empty("First", &world));
    world.handle(2, Up::PickUp(item));
    world.handle(1, Up::PickUp(item));
    assert_eq!(
        (world.hero(1).bag[0], world.hero(2).bag[0]),
        (None, Some(stack))
    );

    world.handle(1, Up::TradeAsk { hero: 2 });
    world.handle(2, Up::TradeAsk { hero: 1 });
    // It must lie inside the grid.
    for (cell, lies) in [(net::TRADE_COLUMNS * net::TRADE_ROWS, false), (7, true)] {
        world.handle(2, Up::TradeOffer { slot: 0, cell });
        assert_eq!(world.players[&2].is_offered(0), lies);
    }
    world.handle(2, drop(0));
    assert!(world.ground.is_empty());
    let revision = world.trade_revision;
    world.handle(2, Up::TradeAgree(revision));
    world.handle(1, Up::TradeAgree(revision));
    // What it no longer has, it can't move or wear.
    let (from, to) = (net::Spot::Bag(0), net::Spot::Bag(1));
    world.handle(2, Up::Swap { from, to });
    world.handle(2, Up::Use(from));
    assert_eq!(world.hero(2).bag[1], None);
    assert_eq!(world.saved("First").bag[0], Some(stack));
    assert!(empty("Second", &world));

    // A kill's loot is its owner's for a while.
    let now = world.now();
    let item = world.next_ground;
    let stack = [data::get().items["stancher"], 1, 0];
    let owner = world.hero(1).name.clone();
    world.put_ground(map, IVec2::from_array(cell), stack, Some(owner), None, now);
    world.handle(2, Up::PickUp(item));
    assert!(world.ground.contains_key(&item));
    world.ground.get_mut(&item).unwrap().expires -= LOOT_OWNER_MS;
    world.handle(2, Up::PickUp(item));
    assert_eq!(world.saved("Second").bag[0], Some(stack));

    world.commands(1, spawn());
    world.tick(world.now() + GROUND_MS);
    assert!(world.ground.is_empty());

    // Poison leaves a monster its last life; it dies once, by whose blow it was.
    let prey = prey(&world, |m| m.map == map);
    let (at, life) = (world.monsters[&prey].cell, world.monsters[&prey].hp);
    assert!(life > 1);
    for id in [1, 2] {
        world.put(id, map, at);
    }
    let mut hurt = |by, harm| {
        two.forget();
        world.hurt_monster(by, prey, u32::MAX, None, harm, false);
        assert!(world.ground.is_empty());
        two.try_iter().find_map(|msg| match msg {
            Down::MonsterHurt {
                by,
                hp,
                dealt,
                harm,
                ..
            } => Some((by, hp, dealt, harm)),
            _ => None,
        })
    };
    assert_eq!(
        hurt(2, net::Harm::Poison),
        Some((2, 1, life - 1, net::Harm::Poison))
    );
    assert_eq!(hurt(1, net::Harm::Blow), Some((1, 0, 1, net::Harm::Blow)));
    assert_eq!(hurt(2, net::Harm::Blow), None);

    world.left(2);
    let joined = join(&mut world, 3, "Second");
    assert!(joined.hears(|msg| {
        matches!(msg, Down::Welcome { hero, .. } if hero.silver == 0 && hero.bag[0] == Some(stack))
    }));
}

/// A fighting map's cell, and one `gap` from it; the heroes there attack anyone.
fn arena(world: &mut World, gap: i32) -> (MapId, IVec2, IVec2) {
    for p in world.players.values_mut() {
        p.hero.pk_mode = PkMode::Pk;
    }
    let map = map("phoenix_castle");
    let from = IVec2::new(193, 266);
    let to = (-gap..=gap)
        .flat_map(|x| (-gap..=gap).map(move |y| from + IVec2::new(x, y)))
        .find(|&c| far(from, c) == gap && world.walkable(map, c))
        .unwrap();
    (map, from, to)
}

/// Heroes 1 and 2, `gap` cells apart where they may fight.
fn face(world: &mut World, gap: i32) {
    let (map, from, to) = arena(world, gap);
    world.put(1, map, from);
    world.put(2, map, to);
}

/// Puts player 1 next to the NPC `key`.
fn stand_by(world: &mut World, key: &str) {
    let npc = &world.npcs[&npc(world, key)];
    let (map, at) = (npc.map, npc.cell + IVec2::X);
    world.put(1, map, at);
}

/// Lets what's on its way land.
fn land(world: &mut World) {
    let later = world.now() + 3000.0;
    world.fight_tick(later);
}

/// The guard by `at`, alone on its map but for heroes.
fn lone_guard(world: &mut World, map: MapId, at: IVec2) -> u32 {
    world.map(map);
    let guard = *world
        .monsters
        .iter()
        .filter(|(_, m)| m.map == map && m.kind.guard)
        .min_by_key(|(_, m)| far(m.home, at))
        .unwrap()
        .0;
    let others: Vec<u32> = world
        .monsters
        .keys()
        .copied()
        .filter(|&m| m != guard)
        .collect();
    for m in others {
        world.remove_monster(m);
    }
    guard
}

#[test]
fn every_spawn_has_open_ground_to_live_on() {
    let Some(mut world) = new_world() else { return };
    for i in 0..world.spawns.len() {
        let s = world.spawns[i].clone();
        let cells = (-s.spread..=s.spread)
            .flat_map(|y| (-s.spread..=s.spread).map(move |x| IVec2::new(x, y)))
            .filter(|&d| world.walkable(s.map, s.at + d))
            .count();
        let all = (2 * s.spread + 1).pow(2) as usize;
        assert!(cells * 3 >= all, "{} {} at {}", s.map, s.kind.key, s.at);
    }
}

#[test]
fn only_configured_items_drop_once_even_for_bosses() {
    let Some(mut world) = new_world() else { return };
    let _hero = join(&mut world, 1, "Slayer");
    let meteor = data::get().items["meteor"];
    for boss in [false, true] {
        let (&id, _) = world
            .monsters
            .iter()
            .find(|(_, m)| {
                let kind = m.kind;
                kind.boss == boss && !kind.passive && !kind.guard
            })
            .unwrap();
        let mut kind = world.monsters[&id].kind.clone();
        kind.drops = vec![
            data::ItemDrop {
                item: meteor,
                numerator: 1,
                denominator: 1,
            },
            data::ItemDrop {
                item: data::get().items["dragon_ball"],
                numerator: 0,
                denominator: 100,
            },
        ];
        world.monster(id).kind = Box::leak(Box::new(kind));
        let next = world.next_ground;
        world.hurt_monster(1, id, u32::MAX, None, net::Harm::Blow, false);
        assert_eq!(world.next_ground, next + 1);
        let item = &world.ground[&next];
        assert_eq!(item.stack, [meteor, 1, 0]);
        assert_eq!(item.owner.as_ref(), Some(&world.hero(1).name));
    }
}

#[test]
fn messengers_call_their_camp_and_aides_bring_their_king() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Raider");
    let castle = map("phoenix_castle");
    world.map(castle);
    let of = |world: &World, kind: &str| {
        let mut ids: Vec<u32> = world
            .monsters
            .iter()
            .filter(|(_, m)| m.hp > 0 && m.kind.key == kind)
            .map(|(&id, _)| id)
            .collect();
        ids.sort();
        ids
    };
    let id = of(&world, "bandit_messenger")[0];
    let cell = world.monsters[&id].cell;
    world.put(1, castle, cell + IVec2::X * 2);
    let now = world.now();
    let after = |world: &World| {
        let hunters = world.monsters.values().filter(|m| m.target == Some(1));
        hunters.count()
    };
    world.monster(id).target = Some(1);
    for bolts in 1..4 {
        world.send_one(id, 1, now);
        assert_eq!(after(&world), 1 + bolts, "each bolt sends one more");
    }

    for (n, id) in of(&world, "bandit_aide").into_iter().enumerate() {
        world.put(1, castle, world.monsters[&id].cell);
        let now = world.now();
        world.hurt_monster(1, id, u32::MAX, None, net::Harm::Blow, false);
        world.fight_tick(now + KING_COMES_MS + 100.0);
        let kings = usize::from(n as u32 + 1 >= AIDES);
        assert_eq!(of(&world, "bandit_king").len(), kings, "after {}", n + 1);
    }
    assert!(inbox.hears(|m| matches!(m, Down::KingCame { king, .. } if king == "bandit_king")));
    // With no one to fight, it goes.
    let king = of(&world, "bandit_king")[0];
    world.relocate(1, castle, castle.get().revive.unwrap().at);
    let leaves = world.monsters[&king].leaves;
    world.monster(king).target = None;
    world.tick(leaves - 1.0);
    assert!(world.monsters.contains_key(&king));
    world.tick(leaves);
    assert!(!world.monsters.contains_key(&king));
}

#[test]
fn every_guard_stands_on_open_ground() {
    let Some(mut world) = new_world() else { return };
    for i in 0..world.spawns.len() {
        let s = world.spawns[i].clone();
        if s.kind.guard {
            assert!(world.walkable(s.map, s.at), "{} {}", s.map, s.at);
            // It can walk off its post.
            assert!(
                NEIGHBORS
                    .iter()
                    .any(|&d| world.can_step(s.map, s.at, s.at + d)),
                "{} {}",
                s.map,
                s.at
            );
        }
    }
}

/// Runs fights and guards for `secs` from `now`, calling `each` before every tick, and gives
/// when that ends.
fn watch(world: &mut World, now: f64, secs: u32, mut each: impl FnMut(&mut World, u32)) -> f64 {
    for tick in 0..secs * 10 {
        each(world, tick);
        let now = now + f64::from(tick) * 100.0;
        world.fight_tick(now);
        let guards: Vec<u32> = world
            .monsters
            .iter()
            .filter(|(_, m)| m.hp > 0 && m.kind.guard)
            .map(|(&id, _)| id)
            .collect();
        for id in guards {
            world.keep_watch(id, now);
        }
    }
    now + f64::from(secs) * 1000.0
}

/// The desert's field before its east door, whose guard stands here.
const DOOR: IVec2 = IVec2::new(549, 654);

#[test]
fn a_guard_strikes_down_only_the_flashing_and_returns_to_its_post() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Outlaw");
    let desert = map("desert_city");
    let guard = lone_guard(&mut world, desert, DOOR);
    world.put(1, desert, DOOR + IVec2::X * 8);
    world.player(1).hero.protected_until = 0;
    let now = world.now();
    let now = watch(&mut world, now, 20, |_, _| {});
    assert_eq!(world.monsters[&guard].cell, DOOR, "it keeps its post");
    assert!(!world.players[&1].dead(), "the innocent are safe");

    world.turn_criminal(1, now);
    inbox.forget();
    let now = watch(&mut world, now, 5, |_, _| {});
    assert!(world.players[&1].dead());
    assert!(!world.players[&1].infamy(now).crime, "it paid for it");
    let heard: Vec<Down> = inbox.try_iter().collect();
    assert!(heard.iter().any(|m| matches!(m, Down::MonsterSay { .. })));
    assert!(heard.iter().any(|m| matches!(m, Down::MonsterRush { .. })));

    let now = watch(&mut world, now, 20, |_, _| {});
    assert_eq!(world.monsters[&guard].cell, DOOR);
    // It gets its life back there.
    world.monster(guard).hp = 1;
    watch(&mut world, now, 15, |_, _| {});
    assert_eq!(world.monsters[&guard].hp, world.monsters[&guard].kind.life);
}

#[test]
fn guards_catch_a_hero_that_runs() {
    let Some(mut world) = new_world() else { return };
    let _inbox = join(&mut world, 1, "Runner");
    let desert = map("desert_city");
    lone_guard(&mut world, desert, DOOR);
    world.put(1, desert, DOOR + IVec2::X * 8);
    world.player(1).hero.protected_until = 0;
    let now = world.now();
    world.turn_criminal(1, now);
    watch(&mut world, now, 12, |world, tick| {
        // Two cells each 200 ms, as a hero on foot.
        let to = world.players[&1].cell() + IVec2::X * 2;
        if tick % 2 == 0 && !world.players[&1].dead() && world.walkable(desert, to) {
            world.place_player(1, desert, to.as_vec2());
            world.refresh(1);
        }
    });
    assert!(world.players[&1].dead());
}

#[test]
fn guards_call_each_other_and_clear_monsters_for_nothing() {
    let Some(mut world) = new_world() else { return };
    let _inbox = join(&mut world, 1, "Outlaw");
    let desert = map("desert_city");
    let guard = lone_guard(&mut world, desert, DOOR);
    let spawn = |world: &mut World, kind: &str, at: IVec2| {
        let spawn = world.spawns.len();
        let model = world.spawns[0].clone();
        world.spawns.push(Spawn {
            map: desert,
            at,
            spread: 0,
            kind: &data::get().monsters[kind],
            ..model
        });
        let id = world.next_monster;
        world.add_monster(spawn, world.now());
        id
    };
    let fellow = spawn(&mut world, "gate_guard", DOOR + IVec2::new(0, 24));
    let prey = spawn(&mut world, "pheasant", DOOR + IVec2::new(7, 1));
    world.put(1, desert, DOOR + IVec2::X * 14);
    let ground = world.ground.len();
    let now = world.now();
    let now = watch(&mut world, now, 4, |_, _| {});
    assert_eq!(world.monsters[&prey].hp, 0);
    assert_eq!(world.ground.len(), ground);
    assert_eq!(world.hero(1).exp, 0);

    // Out of the fellow's sight, it comes for who the other guard spots.
    let now = watch(&mut world, now, 15, |_, _| {});
    assert_eq!(world.monsters[&guard].cell, DOOR);
    world.put(1, desert, DOOR + IVec2::new(9, 0));
    world.player(1).hero.protected_until = 0;
    world.player(1).fight.status.vortex_until = f64::INFINITY;
    world.turn_criminal(1, now);
    watch(&mut world, now, 5, |_, _| {});
    let at = world.players[&1].cell();
    for id in [guard, fellow] {
        assert!(far(world.monsters[&id].cell, at) <= 2);
    }
    assert_ne!(world.monsters[&guard].cell, world.monsters[&fellow].cell);
}

#[test]
fn only_free_pk_mode_attacks_a_guard_for_a_crime_and_pk_points() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Rebel");
    let desert = map("desert_city");
    let guard = lone_guard(&mut world, desert, DOOR);
    world.put(1, desert, DOOR + IVec2::X);
    let swing = |world: &mut World, mode, guards| {
        let p = world.player(1);
        (p.hero.pk_mode, p.fight.next_swing) = (mode, 0.0);
        let from = p.cell().as_vec2().to_array();
        world.handle(
            1,
            Up::Swing {
                target: Target::Monster(guard),
                action: 0,
                from,
                guards,
            },
        );
        world.fight_tick(world.now() + 1000.0);
        let crime = world.players[&1].infamy(world.now()).crime;
        (world.monsters[&guard].hp < 5000, crime)
    };
    assert_eq!(swing(&mut world, PkMode::Capture, true), (false, false));
    assert_eq!(swing(&mut world, PkMode::Pk, false), (false, false));
    assert_eq!(swing(&mut world, PkMode::Pk, true), (true, true));
    assert!(inbox.hears(|m| matches!(m, Down::GuardChase { id, on: true } if id == guard)));
    // Once it's after the hero, the hero fights it back without Ctrl.
    let hp = world.monsters[&guard].hp;
    swing(&mut world, PkMode::Pk, false);
    assert!(world.monsters[&guard].hp < hp);
    assert_eq!(world.hero(1).pk_points, 0);
    world.monster(guard).hp = 1;
    swing(&mut world, PkMode::Pk, true);
    assert_eq!(world.monsters[&guard].hp, 0);
    assert_eq!(world.hero(1).pk_points, rules::pk::GUARD_POINTS);
}

#[test]
fn tree_ranks_teach_skills_and_outlast_a_login() {
    let Some(mut world) = new_world() else { return };
    let _one = join_class(&mut world, 1, "Sapling", net::Role::Player, 100);
    world.player(1).hero.skills = rules::skill::starter();
    let raise = |w: &mut World, id, key: &str| {
        let mut to = w.hero(id).tree.clone();
        *to.0.entry(key.into()).or_default() += 1;
        w.handle(id, Up::Tree(to));
    };
    raise(&mut world, 1, "fire");
    assert!(world.players[&1].known(1000).is_none());
    raise(&mut world, 1, "thunder");
    raise(&mut world, 1, "thunder");
    assert_eq!(world.players[&1].known(1000).unwrap().0, 1);
    world.left(1);
    let _again = join(&mut world, 2, "Sapling");
    assert_eq!(world.hero(2).tree.spent(), 2);
    assert_eq!(world.players[&2].known(1000).unwrap().0, 1);
    // What it learned stays learned.
    world.handle(2, Up::Tree(net::Tree::default()));
    assert_eq!(world.hero(2).tree.spent(), 2);
}

#[test]
fn tree_thorns_strike_back_and_regeneration_heals() {
    let Some((mut world, one, _)) = duel(1, &[], &[]) else {
        return;
    };
    edit(&mut world, 2, |hero| {
        hero.tree.0.insert("warrior_beyond".into(), 7);
        hero.tree.0.insert("monk_w5".into(), 1);
    });
    let struck = (0..20).any(|_| {
        whole(&mut world);
        swing_at_two(&mut world);
        struck(&one, 1) > 0
    });
    assert!(struck, "thorns sent a blow back");
    world.player(2).hero.hp = 1;
    // The blows' own ticks may have healed it ahead of time.
    world.player(2).fight.regen_at = world.now();
    let later = world.now() + 5000.0;
    world.fight_tick(later);
    let own = world.players[&2].stats().max_hp / 100;
    assert_eq!(world.hero(2).hp, 1 + own + 15);
}

/// Heroes 1 and 2, `gap` cells apart where they may fight; 1 knows `skills` at their first
/// level and holds the first weapons of kinds `hands`.
fn duel(gap: i32, skills: &[u32], hands: &[u32]) -> Option<(World, Inbox, Inbox)> {
    let mut world = new_world()?;
    let one = join(&mut world, 1, "Duelist");
    let two = join(&mut world, 2, "Rival");
    let (map, from, to) = arena(&mut world, gap);
    world.put(1, map, from);
    world.put(2, map, to);
    edit(&mut world, 2, |hero| hero.level = 100);
    edit(&mut world, 1, |hero| hero.level = 100);
    arm(&mut world, skills, hands);
    whole(&mut world);
    one.forget();
    two.forget();
    Some((world, one, two))
}

/// Hero 1 knows only `skills`, at their first level, and holds the first weapons of kinds
/// `hands`.
fn arm(world: &mut World, skills: &[u32], hands: &[u32]) {
    let hero = &mut world.player(1).hero;
    hero.skills = skills.iter().map(|&id| (id, 0)).collect();
    for (i, slot) in [rules::gear::Gear::Right, rules::gear::Gear::Left]
        .into_iter()
        .enumerate()
    {
        hero.worn[slot as usize] = hands.get(i).map(|&family| {
            let item = data::get()
                .all_items()
                .map(|i| i.id)
                .filter(|id| id / 1000 == family)
                .min()
                .unwrap();
            [item, 500, 0]
        });
    }
}

/// Both duelists at full life and mana, ready, their statuses gone.
fn whole(world: &mut World) {
    for p in world.players.values_mut() {
        p.refit();
        p.fight.status.reset();
        p.fight.rest();
        let max = p.stats();
        (p.hero.hp, p.hero.mp) = (max.max_hp, max.max_mp);
    }
}

fn swing_at_two(world: &mut World) {
    world.swings(1, Target::Hero(2));
    land(world);
}

fn cast_at_two(world: &mut World, skill: u32) {
    let aim = Aim::Role(Target::Hero(2));
    world.casts(1, skill, aim);
    land(world);
}

#[test]
fn an_axe_breaks_armor_and_a_hook_bleeds() {
    let Some((mut world, ..)) = duel(1, &[], &[]) else {
        return;
    };
    arm(&mut world, &[], &[450]);
    for times in 1..=6 {
        whole(&mut world);
        swing_at_two(&mut world);
        assert_eq!(world.status(2).sundered.0, times.min(5));
    }
    assert!(world.players[&2].fight.bleed.is_none());
    arm(&mut world, &[], &[430]);
    whole(&mut world);
    swing_at_two(&mut world);
    assert!(world.players[&2].fight.bleed.is_some());
}

#[test]
fn a_hold_is_not_renewed_at_once_and_azure_shield_ends_it() {
    use rules::skill::*;
    let Some((mut world, ..)) = duel(1, &[AZURE_SHIELD], &[]) else {
        return;
    };
    let now = world.now();
    let two = Target::Hero(2);
    world.hold(1, two, (SNARE, 0), 2, true, now);
    let st = world.status(2);
    assert!(st.held(now) && !st.stunned(now));
    world.hold(1, two, (DASH_ID, 0), 2, false, now + 4000.0);
    assert!(!world.status(2).held(now + 4000.0));
    world.hold(1, two, (DASH_ID, 0), 60, false, now + 5100.0);
    assert!(world.status(2).stunned(now + 5100.0));
    cast_at_two(&mut world, AZURE_SHIELD);
    assert!(!world.status(2).stunned(now + 5100.0));
}

#[test]
fn skills_move_whom_they_strike_and_their_caster() {
    use rules::skill::*;
    let gap = |w: &World| far(w.players[&1].cell(), w.players[&2].cell());
    let Some((mut world, ..)) = duel(6, &[10435], &[610, 610]) else {
        return;
    };
    cast_at_two(&mut world, 10435);
    assert_eq!(gap(&world), 1);
    let mut held = 0;
    for _ in 0..200 {
        whole(&mut world);
        cast_at_two(&mut world, 10435);
        held += u32::from(world.status(2).stunned_until > 0.0);
    }
    assert_eq!(held, 200);
    let (mut world, ..) = duel(3, &[10313], &[500, 1050]).unwrap();
    cast_at_two(&mut world, 10313);
    assert!(gap(&world) > 3);
    let arrows = world.hero(1).worn[rules::gear::Gear::Left as usize];
    assert_eq!(arrows.unwrap()[1], 499);
    let (mut world, ..) = duel(6, &[10315], &[]).unwrap();
    let before = world.hero(2).hp;
    cast_at_two(&mut world, 10315);
    assert!(gap(&world) <= 1 && world.hero(2).hp < before);
    let heaven = duel(6, &[HEAVEN_BLADE_ID], &[]).unwrap();
    let (mut world, one, _) = heaven;
    let (mut hit, mut missed) = (0, 0);
    for _ in 0..200 {
        whole(&mut world);
        cast_at_two(&mut world, HEAVEN_BLADE_ID);
        for msg in one.try_iter() {
            hit += u32::from(matches!(msg, Down::SkillImpact { .. }));
            missed += u32::from(matches!(msg, Down::Miss { .. }));
        }
    }
    assert_eq!((hit, missed), (200, 0));
}

#[test]
fn azure_shield_absorbs() {
    use rules::skill::*;
    let Some((mut world, ..)) = duel(1, &[AZURE_SHIELD], &[]) else {
        return;
    };
    cast_at_two(&mut world, AZURE_SHIELD);
    let now = world.now();
    assert!(world.status(2).barrier(now).is_some());
    (world.player(2).fight.status).shield(400, now + 9000.0, true, now);
    let life = world.hero(2).hp;
    world.take_blow(2, Target::Hero(1), 100, now);
    let p = &world.players[&2];
    assert_eq!((p.hero.hp, p.fight.status.barrier(now)), (life, Some(300)));
}

#[test]
fn breath_focus_gives_back_half_a_missed_skills_mana() {
    use rules::skill::*;
    let costly = data::get()
        .skills
        .values()
        .find(|s| {
            s.sort == AREA && s.target & AT_CELL != 0 && s.ranks[0].mana > 0 && s.kind != PERVADE_ID
        })
        .unwrap();
    let Some((mut world, ..)) = duel(6, &[costly.kind, BREATH_FOCUS_ID], &[]) else {
        return;
    };
    let mana = costly.ranks[0].mana;
    let p = world.player(1);
    p.hero.mp = mana;
    world.missed(1, costly.kind, 0, Aim::Me);
    assert_eq!(world.hero(1).mp, mana + mana / 2);
    world.player(1).hero.mp = mana;
    world.missed(1, HEAVEN_BLADE_ID, 0, Aim::Me);
    assert_eq!(world.hero(1).mp, mana);
}

#[test]
fn prayer_stores_lucky_time_until_the_hero_moves_and_outlasts_a_login() {
    use rules::skill::BLESS;
    let Some((mut world, ..)) = duel(2, &[BLESS], &[]) else {
        return;
    };
    world.casts(1, BLESS, Aim::Me);
    let now = world.now();
    world.fight_tick(now);
    world.fight_tick(now);
    let luck = |w: &World, id| w.status(id).luck;
    assert!(luck(&world, 1).prays() && luck(&world, 2).near());
    assert!(luck(&world, 1).left(now + 10_000.0) > 29_000.0);
    world.handle(1, Up::Gesture(0));
    world.fight_tick(now + 10_000.0);
    world.fight_tick(now + 10_000.0);
    assert!(!luck(&world, 1).prays() && !luck(&world, 2).near());
    world.player(1).fight.status.luck = rules::status::Luck::new(60_000.0, world.now());
    world.left(1);
    let _again = join(&mut world, 3, "Duelist");
    assert!(luck(&world, 3).left(world.now()) > 50_000.0);
}

#[test]
fn a_login_ends_no_cooldown_and_clears_no_blue_name() {
    let Some((mut world, ..)) = duel(2, &[], &[]) else {
        return;
    };
    let until = world.now() + 60_000.0;
    let p = world.player(1);
    p.fight.status.cool(7, until);
    p.crime_until = until;
    world.left(1);
    let _again = join(&mut world, 3, "Duelist");
    assert_eq!(world.status(1).cooldown(7), until);
    assert_eq!(world.players[&1].crime_until, until);
}

#[test]
fn a_flashing_hero_lingers_after_disconnect_until_its_name_stops_flashing() {
    let Some((mut world, _, two)) = duel(2, &[], &[]) else {
        return;
    };
    let until = world.now() + rules::pk::CRIME_MS;
    world.player(1).crime_until = until;
    two.forget();

    // Disconnecting while flashing keeps the hero in the world and vulnerable.
    world.left(1);
    assert!(world.players.contains_key(&1));
    assert!(!world.players[&1].online());
    assert!(!two.hears(|m| matches!(m, Down::Gone(1))));

    world.hurt_hero(2, 1, 50, true, false, world.now());
    assert!(world.hero(1).hp < world.players[&1].stats().max_hp);

    // Its player comes back to the same hero, and nobody sees any of that.
    let back = join(&mut world, 3, "Duelist");
    assert!(world.players[&1].online() && !world.players.contains_key(&3));
    assert!(back.hears(|m| matches!(m, Down::Welcome { id: 1, .. })));
    assert!(back.hears(|m| matches!(m, Down::Appear { id: 2, .. })));
    assert!(!two.hears(|m| matches!(m, Down::Gone(1) | Down::Appear { id: 1, .. })));
    world.hear(Event::Left { conn: 1 });
    assert!(
        world.players[&1].online(),
        "its old connection no longer speaks for it"
    );
    world.hear(Event::Left { conn: 3 });
    assert!(!world.players[&1].online());

    // Once its name stops flashing, it leaves the world.
    world.tick(until);
    assert!(!world.players.contains_key(&1));
    assert!(two.hears(|m| matches!(m, Down::Gone(1))));

    // A hero whose name is not flashing leaves at once.
    let one = join(&mut world, 3, "Duelist");
    one.forget();
    world.left(2);
    assert!(!world.players.contains_key(&2));
    assert!(one.hears(|m| matches!(m, Down::Gone(2))));
}

#[test]
fn a_game_master_no_more_loses_the_role_by_a_login_over_its_own() {
    let Some((mut world, ..)) = duel(2, &[], &[]) else {
        return;
    };
    world.player(1).hero.role = net::Role::GameMaster;
    let _again = join(&mut world, 3, "Duelist");
    assert!(!world.players.contains_key(&3));
    assert_eq!(world.hero(1).role, net::Role::Player);
}

#[test]
fn a_flood_of_chat_is_not_passed_on() {
    let Some((mut world, _, two)) = duel(2, &[], &[]) else {
        return;
    };
    two.forget();
    for _ in 0..50 {
        world.says(1, net::WORLD_CHAT, "", "hi");
    }
    let said = two.try_iter().filter(|m| matches!(m, Down::Said { .. }));
    assert_eq!(said.count(), 8);
}

#[test]
fn a_stunned_hero_neither_swings_nor_casts() {
    const THUNDER: u32 = 1000;
    let Some((mut world, _, two)) = duel(1, &[THUNDER], &[]) else {
        return;
    };
    world.player(1).fight.status.stunned_until = world.now() + 60_000.0;
    world.swings(1, Target::Hero(2));
    cast_at_two(&mut world, THUNDER);
    assert_eq!(struck(&two, 2), 0);
}

#[test]
fn passives_cannot_be_aimed() {
    let passives = [11990, 12110];
    let Some((mut world, ..)) = duel(3, &passives, &[]) else {
        return;
    };
    let hp = world.hero(2).hp;
    for skill in passives {
        cast_at_two(&mut world, skill);
        assert_eq!(world.players[&1].fight.next_swing, 0.0);
    }
    assert_eq!(world.hero(2).hp, hp);
}

#[test]
fn market_accepts_support_but_rejects_offensive_ground_casts_before_payment() {
    let Some(mut world) = new_world() else { return };
    let _one = join_class(&mut world, 1, "Market", net::Role::Player, 100);
    let map = map("market");
    let at = world.nearest_walkable(map, IVec2::new(100, 100)).unwrap();
    world.put(1, map, at);
    let p = world.player(1);
    p.hero.mp = 500;
    world.casts(1, 1150, Aim::Ground(at.as_vec2().to_array()));
    assert_eq!(world.hero(1).mp, 500);
    world.casts(1, 1005, Aim::Me);
    assert!(world.hero(1).mp < 500);
}

#[test]
fn the_server_decides_what_a_spell_does() {
    const THUNDER: u32 = 1000;
    const CURE: u32 = 1005;
    const FIRE_METEOR: u32 = 1045;
    let Some(mut world) = new_world() else { return };
    let caster = join_class(&mut world, 1, "Caster", net::Role::Player, 100);
    let target = join(&mut world, 2, "Target");
    let foe = Aim::Role(Target::Hero(2));
    // How often it is struck by `casts` of `skill`, the first when it is ready again.
    let strikes = |world: &mut World, skill, casts| {
        world.player(1).fight.rest();
        for _ in 0..casts {
            world.casts(1, skill, foe);
        }
        land(world);
        struck(&target, 2)
    };
    assert_eq!(
        strikes(&mut world, THUNDER, 1),
        0,
        "heroes may not fight here"
    );

    face(&mut world, 8);
    world.player(2).hero.protected_until = world.now() as u64 + 5000;
    assert_eq!(strikes(&mut world, THUNDER, 1), 0, "it is protected");

    world.player(2).hero.protected_until = 0;
    let (hp, mp) = (world.hero(2).hp, world.hero(1).mp);
    caster.forget();
    assert_eq!(strikes(&mut world, THUNDER, 2), 1, "the second is too soon");
    assert!(world.hero(1).mp < mp, "it pays for it");
    let damage = caster.try_iter().find_map(|msg| match msg {
        Down::SkillImpact {
            id: 2,
            by: 1,
            impact: net::SkillImpact::Damage(n),
            ..
        } => Some(n),
        _ => None,
    });
    assert_eq!(world.hero(2).hp, hp - damage.unwrap());

    assert_eq!(strikes(&mut world, FIRE_METEOR, 1), 0, "it doesn't know it");

    let max = world.players[&2].stats().max_hp;
    world.player(2).hero.hp = 1;
    world.player(1).fight.status.cooldowns.clear();
    strikes(&mut world, CURE, 1);
    assert!((2..=max).contains(&world.hero(2).hp));

    world.kill_hero(2, world.now());
    world.player(1).fight.status.cooldowns.clear();
    assert_eq!(strikes(&mut world, THUNDER, 1), 0, "it is dead");
}

#[test]
fn practice_targets_stand_still_and_never_hit_back() {
    let Some(mut world) = new_world() else { return };
    // Keep only passive practice targets so nearby roaming monsters do not flake the test.
    world.monsters.retain(|_, m| m.kind.passive);
    let _hero = join(&mut world, 1, "Trainee");
    for key in ["dummy"] {
        let id = *world
            .monsters
            .iter()
            .find(|(_, m)| m.kind.key == key)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("no {key} by the start"));
        let (map, cell) = (world.monsters[&id].map, world.monsters[&id].cell);
        world.put(1, map, cell);
        let (hp, exp) = (world.hero(1).hp, world.hero(1).exp);
        world.hurt_monster(1, id, 500, None, net::Harm::Blow, false);
        for step in 1..40 {
            world.tick(world.now() + f64::from(step) * 100.0);
        }
        let m = &world.monsters[&id];
        assert!(
            m.hp < m.kind.life && m.target.is_none() && m.cell == cell,
            "{key} stays put"
        );
        assert_eq!(
            (world.hero(1).hp, world.hero(1).exp),
            (hp, exp),
            "{key} neither hurts nor pays"
        );
    }
}

#[test]
fn monsters_hurt_heroes_and_only_kills_give_experience() {
    let Some(mut world) = new_world() else { return };
    let hero = join(&mut world, 1, "Hunter");
    let monster = prey(&world, |_| true);
    let (map, at, life) = {
        let m = &world.monsters[&monster];
        (m.map, m.cell, m.hp)
    };
    world.put(1, map, at);
    world.swings(1, Target::Monster(monster));
    land(&mut world);
    assert!(world.monsters[&monster].hp < life);
    assert_eq!(world.hero(1).exp, 0);
    world.monster(monster).hp = life;
    let needed = rules::hero::level_exp(1);
    world.earn(1, needed + 5);
    assert_eq!((world.hero(1).level, world.hero(1).exp), (2, 5));
    let bite = |world: &mut World| {
        let now = world.now();
        world.monster_swings(monster, Target::Hero(1), rules::skill::MONSTER_BLOW_MS, now);
        land(world);
    };
    let hp = world.hero(1).hp;
    bite(&mut world);
    assert!(world.hero(1).hp < hp);
    let by = Target::Monster(monster);
    assert!(hero.hears(|msg| matches!(msg, Down::Struck { id: 1, by: b, .. } if b == by)));
    world.fight_tick(world.now());
    assert!(hero.hears(|msg| matches!(msg, Down::Vitals { .. })));

    // Life gone, it dies by the server's word.
    world.player(1).hero.hp = 1;
    world.player(1).hero.protected_until = 0;
    bite(&mut world);
    assert!(world.players[&1].dead());
    assert!(world.saved("Hunter").died_at > 0);
}

#[test]
fn city_scrolls_follow_live_revive_points() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Traveler");
    let shop = &world.npcs[&npc(&world, "twin_city_pharmacist")]
        .shop
        .clone();
    // Reads one of so many, and gives how many are left and where that leads.
    let read = |world: &mut World, scroll, count| {
        world.player(1).hero.bag[0] = Some([scroll, count, 0]);
        world.handle(1, Up::Use(net::Spot::Bag(0)));
        let hero = world.hero(1);
        let at = data::Place {
            map: hero.map,
            at: hero.cell,
        };
        (hero.bag[0].map_or(0, |s| s[1]), at)
    };
    for (key, city) in [
        ("twin_city_gate", "twin_city"),
        ("castle_gate", "phoenix_castle"),
        ("ape_city_gate", "ape_city"),
        ("bird_island_gate", "bird_island"),
        ("desert_city_gate", "desert_city"),
    ] {
        let dest = map(city).get().revive.unwrap();
        let scroll = data::get().items[key];
        assert!(shop.contains(&scroll), "{key}");
        assert_eq!(read(&mut world, scroll, 1), (0, dest), "{key}");
        assert!(inbox.hears(
            |m| matches!(m, Down::Place { map, at, .. } if (map, at) == (dest.map, dest.at.map(|n| n as f32)))
        ));
    }
    let (city, scroll) = (map("ape_city"), data::get().items["ape_city_gate"]);
    world.map_revives.insert(city, None);
    let (left, at) = read(&mut world, scroll, 2);
    assert_eq!((left, at.map), (2, map("desert_city")));
    world.map_revives.insert(city, Some(start()));
    assert_eq!(read(&mut world, scroll, 2), (1, start()));
}

#[test]
fn heroes_may_only_wear_and_drink_what_they_have() {
    let Some(mut world) = new_world() else { return };
    let _gm = join_as(&mut world, 1, "Maker", net::Role::GameMaster);
    let _player = join(&mut world, 2, "Plain");
    let potion = [data::get().items["stancher"], 1, 0];
    for (id, has) in [(2, None), (1, Some(potion))] {
        world.commands(id, Command::Give(potion));
        assert_eq!(world.hero(id).bag[0], has);
    }
    // It works over time, and the next one waits.
    let max = world.players[&1].stats().max_hp;
    let mut life = vec![1];
    world.player(1).hero.hp = 1;
    world.handle(1, Up::Use(net::Spot::Bag(0)));
    assert_eq!((world.hero(1).hp, world.hero(1).bag[0]), (1, None));
    let drunk = world.now();
    for after in [600.0, 5100.0] {
        world.fight_tick(drunk + after);
        life.push(world.hero(1).hp);
    }
    assert!(
        life[0] < life[1] && life[1] < life[2] && life[2] <= max,
        "{life:?}"
    );
    world.commands(1, Command::Give(potion));
    world.handle(1, Up::Use(net::Spot::Bag(0)));
    assert_eq!(world.hero(1).bag[0], Some(potion));

    becomes(&mut world, 2, 10, 130);
    assert_eq!(world.hero(2).level, 1);
    becomes(&mut world, 1, 15, 130);
    assert_eq!((world.hero(1).profession, world.hero(1).level), (15, 130));
    world.commands(1, Command::Refill);
    let p = &world.players[&1];
    assert_eq!((p.hero.hp, p.hero.mp), (p.stats().max_hp, p.stats().max_mp));
}

#[test]
fn the_alternate_set_is_worn_over_the_main_one_and_kept() {
    let Some(mut world) = new_world() else { return };
    let _gm = join_as(&mut world, 1, "Maker", net::Role::GameMaster);
    let head = net::Gear::Head;
    let [main, alt] = [[111009, 1, 0], [111019, 1, 0]];
    becomes(&mut world, 1, 25, 130);
    world.commands(1, Command::Give(main));
    world.commands(1, Command::Give(alt));
    let wears = |world: &World| world.players[&1].inv().worn(head);
    world.handle(1, Up::Use(net::Spot::Bag(0)));
    world.handle(1, Up::WearAlt(true));
    assert_eq!(wears(&world), Some(main[0]));
    let (from, to) = (net::Spot::Bag(2), net::Spot::Alt(head));
    world.handle(1, Up::Swap { from, to });
    assert_eq!(wears(&world), Some(alt[0]));

    world.db.save(&world.players[&1].hero).unwrap();
    let kept = world.saved("Maker");
    assert!(kept.alt_on);
    assert_eq!((kept.worn[0], kept.alt[0]), (Some(main), Some(alt)));
    world.handle(1, Up::WearAlt(false));
    assert_eq!(wears(&world), Some(main[0]));
}

#[test]
fn ghosts_can_only_walk_after_rising() {
    let Some(mut world) = new_world() else { return };
    let _hero = join(&mut world, 1, "Walker");
    let (map, from, _) = arena(&mut world, 1);
    world.put(1, map, from);
    let (to, diagonal) = (from + IVec2::X, from + IVec2::ONE);
    let goes = |world: &mut World, dead_ms, savings, cell, step| {
        let now = world.now();
        let p = world.player(1);
        p.hero.died_at = (now - dead_ms) as u64;
        (p.moved_at, p.move_savings) = (now, savings);
        world.moves(1, cell, step);
        world.players[&1].cell() == cell
    };
    let enough = 2.0 * GHOST_CELL_MS;
    assert!(
        !goes(&mut world, 0.0, enough, to, Step::Walk),
        "it lies there"
    );
    for step in [Step::Jump, Step::Run, Step::Charge] {
        assert!(!goes(&mut world, GHOST_MS, enough, to, step), "{step:?}");
    }
    assert!(
        !goes(&mut world, GHOST_MS, RUN_CELL_MS, to, Step::Walk),
        "a ghost is slow"
    );
    assert!(goes(&mut world, GHOST_MS, enough, to, Step::Walk));
    // Two steps cost it no more than the straight way between.
    world.moves(1, diagonal, Step::Walk);
    let p = &world.players[&1];
    assert_eq!(p.cell(), diagonal);
    assert!(p.move_savings >= (2.0 - std::f64::consts::SQRT_2) * GHOST_CELL_MS - 0.01);
}

#[test]
fn only_ghosts_taoists_and_monks_hear_the_dead() {
    let Some(mut world) = new_world() else { return };
    let _speaker = join(&mut world, 1, "Speaker");
    let living = join(&mut world, 2, "Living");
    let ghost = join(&mut world, 3, "Ghost");
    let monk = join_class(&mut world, 4, "Monk", net::Role::Player, 65);
    let tao = join_class(&mut world, 5, "Tao", net::Role::Player, 142);
    for (id, p) in &mut world.players {
        p.team = Some(1);
        if matches!(*id, 1 | 3) {
            p.hero.died_at = 1;
        }
    }
    let say = |channel, to: &str| Up::Say {
        channel,
        to: to.into(),
        body: "Hello".into(),
        seq: 0,
    };
    let heard = |rx: &Inbox| rx.hears(|m| matches!(m, Down::Said { .. }));
    for channel in [net::TALK_CHAT, net::GHOST_CHAT] {
        world.handle(1, say(channel, ""));
        assert!(!heard(&living));
        for rx in [&ghost, &monk, &tao] {
            assert!(rx.hears(|msg| matches!(
                msg,
                Down::Said {
                    channel: net::GHOST_CHAT,
                    ..
                }
            )));
        }
    }
    for channel in [net::WORLD_CHAT, net::BROADCAST_CHAT, net::TEAM_CHAT] {
        world.handle(1, say(channel, ""));
    }
    world.handle(1, say(net::WHISPER_CHAT, "Monk"));
    assert!(!heard(&living) && !heard(&ghost) && !heard(&monk) && !heard(&tao));
    world.player(1).hero.died_at = 0;
    for id in [1, 4, 5] {
        world.handle(id, say(net::GHOST_CHAT, ""));
    }
    assert!(!heard(&living) && !heard(&ghost) && !heard(&monk) && !heard(&tao));
    world.handle(1, say(net::TALK_CHAT, ""));
    assert!(heard(&living));
}

#[test]
fn whispers_report_offline_targets_and_exchange_details_across_maps() {
    let Some(mut world) = new_world() else { return };
    let alice = join(&mut world, 1, "Alice");
    let bob = join(&mut world, 2, "Bob");
    let b = &mut world.player(2).hero;
    (b.level, b.face, b.map) = (85, 12, map("market"));
    b.donated = 2_500_000;
    let (name, total, woman) = ("Bob".into(), 2_500_000, false);
    world.donors.push(net::Donor { name, total, woman });
    let details = |inbox: &Inbox| {
        inbox.try_iter().find_map(|m| match m {
            Down::WhisperDetails(d) => Some(d),
            _ => None,
        })
    };

    world.says(1, net::WHISPER_CHAT, "GhostNobody", "hello");
    let d = details(&alice).unwrap();
    assert!(d.name == "GhostNobody" && !d.online);
    assert!(alice.hears(|m| matches!(m, Down::Refuse(line) if line.key == "whisper_unknown")));

    // One online hears it, and each learns who the other is.
    world.says(1, net::WHISPER_CHAT, "bob", "hi");
    let d = details(&alice).unwrap();
    assert!(d.online && d.name == "Bob");
    assert_eq!((d.id, d.level, d.face, d.title), (2, 85, 12, 6));
    let heard: Vec<_> = bob.try_iter().collect();
    assert!(heard.iter().any(|m| matches!(
        m,
        Down::Said { channel: net::WHISPER_CHAT, from, to, body, .. }
            if from == "Alice" && to == "Bob" && body == "hi"
    )));
    assert!(
        heard
            .iter()
            .any(|m| matches!(m, Down::WhisperDetails(d) if d.name == "Alice"))
    );

    // Its gear can be looked at from another map.
    world.handle(1, Up::ViewEquip { hero: 2 });
    assert!(alice.hears(|m| matches!(m, Down::PeerEquip(e) if e.name == "Bob")));
}

#[test]
fn only_a_previewing_gm_can_move_without_time_saved() {
    let Some(mut world) = new_world() else { return };
    let _gm = join_as(&mut world, 1, "Tester", net::Role::GameMaster);
    let _player = join(&mut world, 2, "Runner");
    let (map, from, to) = arena(&mut world, 1);
    for (id, preview, allowed) in [(2, true, false), (1, true, true), (1, false, false)] {
        world.put(id, map, from);
        world.commands(id, Command::SpeedPreview(preview));
        let now = world.now();
        let p = world.player(id);
        (p.moved_at, p.move_savings) = (now, 0.0);
        let step = |step| Up::Move {
            at: to.as_vec2().to_array(),
            step,
        };
        world.handle(id, step(Step::Charge));
        assert_eq!(world.players[&id].cell(), from);
        world.handle(id, step(Step::Run));
        assert_eq!(world.players[&id].cell(), if allowed { to } else { from });
    }
}

#[test]
fn a_hero_moves_no_quicker_than_it_runs() {
    let Some(mut world) = new_world() else { return };
    let _hero = join(&mut world, 1, "Runner");
    let (map, from, _) = arena(&mut world, 1);
    world.put(1, map, from);
    let mut cell = from;
    let mut moved = 0;
    for _ in 0..200 {
        let Some(next) = NEIGHBORS
            .iter()
            .map(|&d| cell + d)
            .find(|&c| c != cell && world.walkable(map, c) && far(c, from) >= far(cell, from))
        else {
            break;
        };
        world.moves(1, next, Step::Run);
        if world.players[&1].cell() != next {
            break;
        }
        (cell, moved) = (next, moved + 1);
    }
    assert!(moved > 0 && moved < 40, "moved {moved} cells at once");
}

#[test]
fn swings_and_the_death_lifecycle() {
    let Some(mut world) = new_world() else { return };
    let one = join(&mut world, 1, "First");
    let two = join(&mut world, 2, "Second");
    face(&mut world, 6);
    world.swings(1, Target::Hero(2));
    land(&mut world);
    assert_eq!(struck(&two, 2), 0, "out of reach");
    face(&mut world, 1);
    world.player(1).fight.rest();
    one.forget();
    world.swings(1, Target::Hero(2));
    world.swings(1, Target::Hero(2));
    land(&mut world);
    assert_eq!([struck(&one, 2), struck(&two, 2)], [1, 1]);

    world.kill_hero(2, world.now());
    assert!(two.hears(|msg| matches!(msg, Down::Died(2))));
    world.handle(2, Up::Revive);
    assert!(world.players[&2].dead());
    let died_at = world.saved("Second").died_at;
    assert!(died_at > 0);

    // It is still dead when it comes back, and has the other client's place.
    let back = join(&mut world, 3, "second");
    assert!(back.hears(|m| matches!(m, Down::Welcome { hero, .. } if hero.died_at == died_at)));
    assert!(two.hears(|msg| matches!(msg, Down::Replaced)));
    edit(&mut world, 1, |hero| {
        (hero.profession, hero.level, hero.mp) = (135, 130, 5000);
        hero.skills.push((1100, 0));
    });
    world.player(1).fight.rest();
    world.casts(1, 1100, Aim::Role(Target::Hero(2)));
    assert!(back.hears(|msg| matches!(msg, Down::Revived(2))));
    world.left(2);
    let _inbox = join(&mut world, 4, "Second");
    assert!(!world.players[&4].dead());
    assert!(!world.players[&4].hurtable(world.now()));
}

#[test]
fn a_game_master_editing_the_world_cannot_be_hurt() {
    let Some(mut world) = new_world() else { return };
    let _gm = join_as(&mut world, 1, "Mapper", net::Role::GameMaster);
    let _player = join_as(&mut world, 2, "Player", net::Role::Player);
    for id in [1, 2] {
        world.player(id).hero.protected_until = 0;
        world.commands(id, Command::Editing(true));
    }
    assert!(!world.players[&1].hurtable(world.now()));
    assert!(world.players[&2].hurtable(world.now()));
    world.commands(1, Command::Editing(false));
    assert!(world.players[&1].hurtable(world.now()));
}

#[test]
fn pk_modes_pick_targets_and_crimes_turn_names() {
    use rules::pk::*;
    let Some(mut world) = new_world() else { return };
    let one = join(&mut world, 1, "First");
    let two = join(&mut world, 2, "Second");
    face(&mut world, 1);
    let swing = |world: &mut World, by, at| {
        let life = world.hero(at).hp;
        world.player(by).fight.rest();
        world.swings(by, Target::Hero(at));
        land(world);
        world.hero(at).hp < life
    };
    // Whether it hears the first hero's name turn.
    let turns = |inbox: &Inbox, points, crime| {
        let name = net::Infamy { points, crime };
        inbox.hears(|m| matches!(m, Down::Infamy { id: 1, infamy } if infamy == name))
    };
    for mode in [PkMode::Peace, PkMode::Capture] {
        world.handle(1, Up::PkMode(mode));
        assert!(!swing(&mut world, 1, 2), "{mode:?} spares a white name");
    }
    world.handle(1, Up::PkMode(PkMode::Team));
    for id in [1, 2] {
        world.player(id).team = Some(1);
    }
    assert!(!swing(&mut world, 1, 2), "team mode spares teammates");
    world.player(2).team = None;
    assert!(swing(&mut world, 1, 2));
    assert!(turns(&two, 0, true));

    // A blue name may be captured, and attacking it is no crime.
    world.handle(2, Up::PkMode(PkMode::Capture));
    assert!(swing(&mut world, 2, 1));
    assert!(!world.players[&2].infamy(world.now()).crime);

    world.player(2).hero.hp = 1;
    swing(&mut world, 1, 2);
    assert!(world.players[&2].dead());
    assert_eq!(world.hero(1).pk_points, KILL_POINTS);

    // Points go with time, quicker in jail.
    let now = world.now();
    world.fight_tick(now + CRIME_MS + 5000.0);
    assert!(turns(&one, KILL_POINTS, false));
    world.fight_tick(now + DECAY_MS);
    assert_eq!(world.hero(1).pk_points, KILL_POINTS - DECAY);
    world.player(1).hero.map = map("jail");
    world.fight_tick(now + 2.0 * DECAY_MS);
    assert_eq!(world.hero(1).pk_points, KILL_POINTS - DECAY - JAIL_DECAY);
}

#[test]
fn black_names_rise_in_jail_where_nobody_cares_and_the_warden_frees_the_reformed() {
    use rules::pk::{BLACK, RED};
    let Some(mut world) = new_world() else { return };
    let _one = join(&mut world, 1, "First");
    let two = join(&mut world, 2, "Second");
    face(&mut world, 1);
    let kill = |world: &mut World, by, id| {
        world.player(id).hero.hp = 1;
        world.player(by).fight.rest();
        world.swings(by, Target::Hero(id));
        land(world);
    };
    world.handle(2, Up::Team(TeamAction::Create));
    world.player(2).hero.pk_points = BLACK;
    kill(&mut world, 1, 2);
    assert_eq!(world.hero(1).pk_points, 0, "a black name is no innocent");
    let p = &world.players[&2];
    assert!(p.jailed() && !p.dead() && p.team.is_none());
    assert!(two.hears(|m| matches!(m, Down::Revived(2))));
    world.handle(2, Up::Team(TeamAction::Create));
    assert!(world.players[&2].team.is_none());

    // In jail a kill earns nothing, the dead rise there, and a white name stays white.
    let jail = jail();
    world.relocate(1, jail.map, jail.at);
    kill(&mut world, 2, 1);
    assert!(world.players[&1].dead());
    world.player(1).hero.died_at -= u64::from(net::revive_ms(world.player(1).hero.map)) + 5000;
    world.handle(1, Up::Revive);
    assert!(!world.players[&1].dead() && world.players[&1].jailed());
    assert_eq!(world.hero(2).pk_points, BLACK);
    assert!(!world.players[&2].infamy(world.now()).crime);

    // The warden frees who is black no more; Captain Ali takes only white names to visit.
    let city = map("twin_city");
    world.player(2).hero.silver = 5000;
    for (key, map, at, points, to) in [
        ("jail_warden", jail.map, [35, 70], BLACK, jail.map),
        ("jail_warden", jail.map, [35, 70], BLACK - 1, city),
        ("captain_ali", city, [384, 253], RED, city),
        ("captain_ali", city, [384, 253], RED - 1, jail.map),
    ] {
        world.relocate(2, map, at);
        world.player(2).hero.pk_points = points;
        world.handle(2, Up::NpcTalk(npc(&world, key)));
        world.replies(2, 1);
        assert_eq!(world.hero(2).map, to, "{key} at {points}");
    }
}

#[test]
fn npc_dialog_visibility_branching_input_and_range() {
    let Some(mut world) = new_world() else { return };
    let (map, at) = (start().map, IVec2::from_array(start().at) + IVec2::X * 2);
    let guide = |_: &_, option, input: &str| {
        let page = npc::DialogBuilder::new();
        let mut page = match option {
            0 => page
                .text("Welcome!")
                .option(1, "Bana soru sor.")
                .close("Goodbye.")
                .build(),
            1 => net::NpcDialog {
                input: Some(net::DialogInput {
                    id: 2,
                    max_len: 16,
                    prompt: "Name".into(),
                }),
                ..page.text("Type your name:").close("Cancel").build()
            },
            2 => page
                .text(net::Line::new(format!("Hello, {input}!")))
                .build(),
            _ => return Reply::Close,
        };
        page.face = Some(1);
        Reply::Show(page)
    };
    world.add_npc(Npc::new(9001, "Guide", 28, 0, map, at, guide));

    let inbox = join(&mut world, 1, "Hero");
    assert!(inbox.hears(
        |m| matches!(m, Down::NpcAppear { id: 9001, name: Some(name), look: 28, .. } if name == "Guide")
    ));
    inbox.forget();
    let hear = || inbox.try_recv().unwrap();
    let shown = || match hear() {
        Down::NpcDialog(d) => d,
        _ => panic!("no dialog"),
    };

    world.handle(1, Up::NpcTalk(9001));
    assert!(matches!(hear(), Down::NpcGreet { .. }));
    let page = shown();
    assert_eq!((page.face, page.options.len()), (Some(1), 2));
    assert_eq!(page.text, ["Welcome!".into()]);
    world.replies(1, 1);
    let field = shown().input.unwrap();
    assert_eq!((field.id, field.max_len), (2, 16));
    // What is typed is cleaned.
    let input = "Ali\n".into();
    world.handle(1, Up::NpcReply { option: 2, input });
    assert_eq!(shown().text, ["Hello, Ali!".into()]);
    world.replies(1, npc::CLOSE_OPTION);
    assert!(matches!(hear(), Down::NpcDialogClose));
    assert!(world.players[&1].talking_npc.is_none());

    // In view an open dialog stays open; out of view it closes, and the NPC is too far to talk.
    world.handle(1, Up::NpcTalk(9001));
    inbox.forget();
    for (apart, talks) in [(VIEW / 2..=VIEW, true), (VIEW + 1..=VIEW + 12, false)] {
        let wide = -VIEW - 12..=VIEW + 12;
        let cell = wide
            .clone()
            .flat_map(|dx| wide.clone().map(move |dy| at + IVec2::new(dx, dy)))
            .find(|&c| apart.contains(&far(c, at)) && world.walkable(map, c))
            .unwrap();
        world.place_player(1, map, cell.as_vec2());
        world.refresh(1);
        assert_eq!(inbox.hears(|m| matches!(m, Down::NpcDialogClose)), !talks);
        assert_eq!(world.players[&1].talking_npc, talks.then_some(9001));
        world.handle(1, Up::NpcTalk(9001));
        let refused = |m: Down| matches!(m, Down::Refuse(line) if line == "need_nearer".into());
        assert_eq!(inbox.hears(refused), !talks);
        assert_eq!(world.players[&1].talking_npc, talks.then_some(9001));
    }
}

#[test]
fn the_archer_master_is_an_assassin_at_night() {
    // Hours in UTC.
    let night = |hour: f64| npc::assassin_hours(hour * 3_600_000.0);
    assert!(!night(17.99) && night(18.0) && night(23.0) && night(26.99) && !night(27.0));
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Watcher");
    world.relocate(1, map("job_center"), [38, 53]);
    let archer = npc(&world, "archer_god");
    let seen = |inbox: &Inbox| -> Vec<(u32, u32)> {
        let shadow = |m| match m {
            Down::NpcShadow { id, look } => Some((id, look)),
            _ => None,
        };
        inbox.try_iter().filter_map(shadow).collect()
    };
    world.turn_archer_master(true);
    world.turn_archer_master(true);
    assert_eq!(seen(&inbox), [(archer, 5101)]);
    assert!(matches!(
        world.npcs[&archer].appearance(),
        Down::NpcAppear { look: 5101, .. }
    ));
    // A game master still edits its day look.
    assert_eq!(world.npcs[&archer].edit().look, 5001);
    world.turn_archer_master(false);
    assert_eq!(seen(&inbox), [(archer, 5001)]);
}

#[test]
fn class_masters_promote_their_own_for_a_level_and_an_item() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Climber");
    world.relocate(1, map("job_center"), [56, 45]);
    // The options a master shows a hero of a rank and level, and its rank once it picks one.
    let ask = |world: &mut World, master: &str, (profession, level), pick| {
        let hero = &mut world.player(1).hero;
        (hero.profession, hero.level) = (profession, level);
        world.handle(1, Up::NpcTalk(npc(world, master)));
        let options = dialog(&inbox).options.len();
        world.replies(1, pick);
        (options, world.hero(1).profession)
    };
    let (trojan, pirate, taoist) = ("trojan_star", "pirate_lord", "taoist_moon");
    assert_eq!(ask(&mut world, trojan, (10, 14), 11), (1, 10), "too low");
    assert_eq!(
        ask(&mut world, pirate, (10, 15), 11),
        (1, 10),
        "not its class"
    );
    // The first is free, and a second press of the same option does nothing more.
    let points = world.hero(1).tree.left(10, 130);
    assert_eq!(ask(&mut world, trojan, (10, 130), 11).1, 11);
    world.replies(1, 11);
    assert_eq!(world.hero(1).profession, 11);
    assert_eq!(world.hero(1).tree.left(11, 130), points + 5);

    // The third takes one Emerald.
    let emerald = Some([data::get().items["emerald"], 1, 0]);
    assert_eq!(ask(&mut world, trojan, (12, 70), 13), (1, 12));
    let bag = &mut world.player(1).hero.bag;
    *bag = vec![None; net::BAG_SLOTS];
    (bag[3], bag[4]) = (emerald, emerald);
    assert_eq!(ask(&mut world, trojan, (12, 70), 13).1, 13);
    assert_eq!(world.hero(1).bag[3..5], [None, emerald]);
    assert_eq!(world.saved("Climber").profession, 13);

    // A taoist picks a path; the last rank goes no further.
    assert_eq!(ask(&mut world, taoist, (101, 40), 112), (3, 101));
    assert_eq!(ask(&mut world, taoist, (101, 40), 132), (3, 132));
    assert_eq!(ask(&mut world, pirate, (75, 130), 75).0, 1);
}

#[test]
fn subclass_masters_take_heroes_on_for_study_points() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Student");
    let ask = |world: &mut World, level, study| {
        let hero = &mut world.player(1).hero;
        (hero.level, hero.subclasses.study) = (level, study);
        stand_by(world, "sage_master");
        let master = npc(world, "sage_master");
        world.handle(1, Up::NpcTalk(master));
        for _ in 0..2 {
            let input = String::new();
            world.handle(1, Up::NpcReply { option: 1, input });
        }
        inbox.forget();
        world.hero(1).subclasses.clone()
    };
    assert!(ask(&mut world, 69, 1000).joined.is_empty());
    assert!(ask(&mut world, 70, 799).joined.is_empty());
    // Joined once, and paid for once, however often it's picked.
    for left in [200, 1000] {
        let own = ask(&mut world, 70, 1000);
        assert_eq!((own.joined.len(), own.study), (1, left));
        assert_eq!(own.get("sage").unwrap().level, 1);
    }
    let hero = world.hero(1);
    let gifts = rules::hero::gifts(&hero.subclasses, &net::Tree::default(), []);
    assert_eq!(gifts[data::Gift::Penetration], 1);
}

#[test]
fn teleporter_npcs_charge_fare_and_relocate() {
    let Some(mut world) = new_world() else { return };
    let inbox = join(&mut world, 1, "Traveler");
    let city = "twin_city_conductor";
    let sees = |inbox: &Inbox, who: &str| {
        inbox.hears(|m| matches!(m, Down::NpcAppear { key, name: None, .. } if key == who))
    };
    let (twin_city, market) = (map("twin_city"), map("market"));
    let talk = |world: &mut World, key: &str| world.handle(1, Up::NpcTalk(npc(world, key)));
    inbox.forget();
    stand_by(&mut world, city);
    assert!(sees(&inbox, city));

    // To the market costs 100.
    talk(&mut world, city);
    let page = dialog(&inbox);
    assert_eq!((page.face, page.options.len()), (Some(1), 7));
    world.replies(1, 6);
    let told = &dialog(&inbox).text[0];
    assert_eq!(told.key, "fare_missing");
    assert_eq!(told.with, [net::Arg::Number(100)]);
    assert_eq!(world.hero(1).map, twin_city);
    world.player(1).hero.silver = 250;
    talk(&mut world, city);
    inbox.forget();
    world.replies(1, 6);
    assert!(inbox.hears(|m| matches!(m, Down::Inventory { silver: 150, .. })));
    assert!(inbox.hears(|m| matches!(m, Down::Place { map, .. } if map == market)));
    assert!(inbox.hears(|m| matches!(m, Down::Entered(m) if m == market)));
    assert!(sees(&inbox, "market_controller"));
    assert_eq!(world.hero(1).map, market);
    assert_eq!(world.saved("Traveler").silver, 150);

    // Back where it came from is free: Twin City, then the Desert City.
    let desert = map("desert_city");
    for from in [twin_city, desert] {
        if from == desert {
            world.player(1).hero.silver = 100;
            stand_by(&mut world, "desert_city_conductor");
            talk(&mut world, "desert_city_conductor");
            world.replies(1, 3);
            assert_eq!(world.hero(1).map, market);
            assert_eq!(world.players[&1].hero.market_from, Some(desert));
        }
        let silver = world.hero(1).silver;
        world.place_player(1, market, Vec2::new(215.0, 218.0));
        world.refresh(1);
        inbox.forget();
        talk(&mut world, "market_controller");
        dialog(&inbox);
        world.replies(1, 1);
        let home = world.map_revives[&from].unwrap();
        assert!(inbox.hears(
            |m| matches!(m, Down::Place { map, at, .. } if (map, at) == (home.map, home.at.map(|n| n as f32)))
        ));
        let hero = world.hero(1);
        assert_eq!(
            (hero.map, hero.cell, hero.silver),
            (home.map, home.at, silver)
        );
        assert_eq!(world.players[&1].hero.market_from, None);
    }
}

#[test]
fn market_booth_lists_from_bag_and_bank_sells_and_restores_unsold() {
    use net::{BankSlot::*, BoothAction::*};
    let Some(mut w) = new_world() else { return };
    let [b1, b2] = ["market_booth_44", "market_booth_43"].map(|key| npc(&w, key));
    let booths = w
        .npcs
        .values()
        .filter(|n| matches!(n.job, Some(Job::Booth(_))));
    let booths: Vec<_> = booths.map(|n| (n.map, n.cell)).collect();
    assert_eq!(booths.len(), 144);
    for (map, cell) in booths {
        assert!(w.map(map).unwrap().walkable(cell), "{cell} is blocked");
    }

    let seller = join(&mut w, 1, "Vendor");
    let buyer = join(&mut w, 2, "Shopper");
    let meteor = [1088001, 1, 0]; // 1 by 1
    let armor = [130009, 1, 0]; // 2 by 3
    let h = &mut w.player(1).hero;
    (h.silver, h.bag[0]) = (1000, Some(meteor));
    h.bank.tabs[0].slots[0] = Some(armor);
    w.player(2).hero.silver = 5000;
    stand_by(&mut w, "market_booth_44");
    let near = w.npcs[&b1].cell.as_vec2();
    w.place_player(2, map("market"), near);
    w.refresh(1);
    w.refresh(2);
    seller.forget();
    buyer.forget();
    let act = |w: &mut World, act| w.handle(1, Up::Booth(act));
    let list = |w: &mut World, cell, source, stack, price| {
        w.handle(
            1,
            Up::Booth(Add {
                cell,
                source,
                stack,
                price,
            }),
        );
        w.players[&1].booth.as_ref().unwrap().items.len()
    };

    // Opening it gets the seller off its steed and sits it down; a gesture doesn't close it.
    w.player(1).fight.status.mounted = true;
    w.handle(1, Up::NpcTalk(b1));
    assert!(!w.status(1).mounted);
    assert_eq!(w.players[&1].gesture, rules::hero::SIT);
    assert!(w.players[&1].booth.is_some());
    w.handle(1, Up::Gesture(160));
    assert_eq!(w.players[&1].gesture, 160);
    assert!(w.players[&1].booth.is_some());
    let sign = |hawk: &str| {
        buyer.hears(|m| {
            matches!(m, Down::BoothSign { npc, sign: Some((1, msg)) } if npc == b1 && msg.contains(hawk))
        })
    };
    assert!(sign(""));
    act(&mut w, OpenBank);
    assert!(seller.hears(|m| matches!(m, Down::BankOpen(_))));

    assert_eq!(list(&mut w, 0, Bag(0), meteor, 1200), 1);
    assert_eq!(list(&mut w, 2, Tab(0, 0), armor, 2500), 2);
    assert_eq!(list(&mut w, 3, Bag(0), meteor, 500), 2, "it is taken");
    // What is for sale stays where it is.
    let near = near.as_ivec2().to_array();
    w.handle(1, Up::Drop { slot: 0, near });
    assert_eq!(w.hero(1).bag[0], Some(meteor));
    let (from, to) = (Tab(0, 0), Tab(0, 50));
    let stack = armor;
    w.handle(1, Up::Bank(net::BankAction::Move { from, to, stack }));
    assert_eq!(w.hero(1).bank.tabs[0].slots[0], Some(armor));

    buyer.forget();
    act(&mut w, Hawk("Cheap Meteor!".into()));
    assert!(sign("Cheap Meteor!"));
    act(&mut w, Move { from: 0, to: 1 });
    let (cell, price) = (2, 2000);
    act(&mut w, Reprice { cell, price });
    w.handle(2, Up::NpcTalk(b1));
    let owner = 1;
    w.handle(
        2,
        Up::Booth(Buy {
            owner,
            cell,
            stack,
            price,
        }),
    );
    assert_eq!((w.hero(1).silver, w.hero(2).silver), (2900, 3000));
    assert_eq!(w.hero(1).bank.tabs[0].slots[0], None);
    assert!(w.hero(2).bag.contains(&Some(armor)));
    assert_eq!(w.players[&1].booth.as_ref().unwrap().items.len(), 1);
    assert_eq!(w.hero(1).last_booth.len(), 1);

    // What didn't sell can be put up again at another.
    w.save_all();
    act(&mut w, Close);
    assert!(w.players[&1].booth.is_none());
    stand_by(&mut w, "market_booth_43");
    w.handle(1, Up::NpcTalk(b2));
    act(&mut w, RestoreLast);
    let items = &w.players[&1].booth.as_ref().unwrap().items;
    let [item] = items[..] else {
        panic!("{items:?}")
    };
    assert_eq!((item.cell, item.stack, item.price), (1, meteor, 1200));
}

#[test]
fn shared_bank_persists_and_checks_transfers() {
    use net::{BankAction::*, BankSlot::*};
    let Some(mut w) = new_world() else { return };
    let banks: Vec<_> = w
        .npcs
        .values()
        .filter(|n| matches!(n.job, Some(Job::Bank)))
        .map(|n| {
            assert!(n.shop.is_empty());
            (n.map, n.cell)
        })
        .collect();
    assert!(!banks.is_empty());
    for (map, cell) in banks {
        assert!(w.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
    }
    let inbox = join(&mut w, 1, "Saver");
    let stack = [130009, 1, 0];
    let h = &mut w.player(1).hero;
    h.silver = 900_000;
    h.bag[0] = Some(stack);
    let transfer = |from, to| Up::Bank(Move { from, to, stack });
    w.handle(1, Up::Bank(Deposit(100_000)));
    assert_eq!(w.hero(1).bank.silver, 0);
    stand_by(&mut w, "twin_city_accessories");
    w.handle(1, Up::NpcTalk(npc(&w, "twin_city_accessories")));
    assert!(
        inbox.hears(|msg| matches!(msg, Down::ShopOpen { items, .. } if items.contains(&151013)))
    );
    w.handle(1, Up::Bank(Deposit(100_000)));
    assert_eq!(w.hero(1).bank.silver, 0);
    stand_by(&mut w, "twin_city_bank");
    w.handle(1, Up::NpcTalk(npc(&w, "twin_city_bank")));
    assert!(inbox.hears(
        |msg| matches!(msg, Down::BankOpen(b) if b.tabs.len() == 1 && b.tabs[0].slots.len() == 100)
    ));
    w.handle(1, Up::Bank(Deposit(150_000)));
    w.handle(1, Up::Bank(Buy { number: 2 }));
    let h = w.hero(1);
    assert_eq!((h.silver, h.bank.silver), (725_000, 150_000));
    w.handle(1, Up::Bank(Deposit(600_000)));
    w.handle(1, Up::Bank(Buy { number: 3 }));
    let h = w.hero(1);
    assert_eq!((h.silver, h.bank.silver), (100_000, 750_000));
    w.handle(1, Up::Bank(Rename(1, "Armor".into())));
    w.handle(1, transfer(Bag(0), Tab(1, 79)));
    w.handle(1, transfer(Bag(0), Tab(3, 0)));
    assert_eq!(w.hero(1).bag[0], Some(stack));
    w.handle(1, transfer(Bag(0), Tab(1, 78)));
    w.player(1).hero.bag[0] = Some(stack);
    w.handle(1, transfer(Bag(0), Tab(1, 67)));
    assert_eq!(w.hero(1).bag[0], Some(stack));
    w.player(1).hero.bag[0] = None;
    w.handle(1, transfer(Tab(1, 78), Tab(1, 67)));
    w.handle(1, Up::Bank(Rename(1, "  ".into())));
    w.handle(1, transfer(Tab(1, 67), Tab(0, 0)));
    w.handle(1, transfer(Tab(0, 0), Tab(1, 67)));
    let saved = w.saved("Saver");
    assert_eq!(saved.bag.first().copied().flatten(), None);
    assert_eq!(saved.bank.tabs[1].slots[67], Some(stack));
    assert_eq!(saved.bank.tabs[1].name, "Armor");
    w.relocate(1, map("phoenix_castle"), [228, 246]);
    w.handle(1, transfer(Tab(1, 67), Bag(0)));
    assert_eq!(w.hero(1).bag[0], None);
    w.handle(1, Up::NpcTalk(npc(&w, "phoenix_castle_bank")));
    w.handle(1, transfer(Tab(1, 67), Bag(0)));
    w.handle(1, Up::Bank(Withdraw(650_000)));
    for number in 4..=9 {
        w.handle(1, Up::Bank(Buy { number }));
    }
    let saved = w.saved("Saver");
    assert_eq!(saved.bank.tabs.len(), 8);
    assert_eq!(saved.bank.tabs[1].slots[67], None);
    assert_eq!(saved.bag[0], Some(stack));
    assert_eq!((saved.silver, saved.bank.silver), (625_000, 100_000));
}

#[test]
fn beautician_changes_face_and_persists() {
    let Some(mut w) = new_world() else { return };
    let id = npc(&w, "beautician");
    let (map, cell) = (w.npcs[&id].map, w.npcs[&id].cell);
    assert!(matches!(w.npcs[&id].job, Some(Job::Beautician)));
    assert!(w.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
    let inbox = join(&mut w, 1, "Stylist");
    w.player(1).hero.face = 0;
    stand_by(&mut w, "beautician");
    let pick = |w: &mut World, silver, face| {
        w.player(1).hero.silver = silver;
        w.handle(1, Up::SetFace(face));
        (w.hero(1).face, w.hero(1).silver)
    };
    assert_eq!(pick(&mut w, 700, 10), (0, 700), "it hasn't asked yet");
    w.handle(1, Up::NpcTalk(id));
    assert!(inbox.hears(|m| matches!(m, Down::FaceOpen)));
    for face in [201, 0, 108, 103, 109, 154] {
        assert_eq!(
            pick(&mut w, 700, face),
            (0, 700),
            "{face} is no male trojan's"
        );
    }
    assert_eq!(pick(&mut w, 499, 10), (0, 499));
    assert_eq!(pick(&mut w, 700, 10), (10, 200));
    assert!(inbox.hears(|m| matches!(m, Down::FaceChanged { id: 1, face: 10 })));
    assert_eq!(w.saved("Stylist").face, 10);
}

#[test]
fn barber_changes_hair_and_dyes_change_color() {
    let Some(mut w) = new_world() else { return };
    let id = npc(&w, "twin_city_barber");
    let (map, cell) = (w.npcs[&id].map, w.npcs[&id].cell);
    assert!(matches!(w.npcs[&id].job, Some(Job::Barber)));
    assert!(w.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
    let inbox = join(&mut w, 1, "Haircut");
    stand_by(&mut w, "twin_city_barber");
    w.handle(1, Up::NpcTalk(id));
    assert_eq!(
        dialog(&inbox).options.len(),
        8,
        "six styles, next and leave"
    );
    // Style 42 for 500, in the black it had.
    for (silver, hair, left) in [(0, 0, 0), (700, 342, 200)] {
        w.player(1).hero.silver = silver;
        w.replies(1, 142);
        assert_eq!((w.hero(1).hair, w.hero(1).silver), (hair, left));
        assert_eq!(w.saved("Haircut").hair, hair);
    }
    assert_eq!(w.players[&1].look.head, 119_342);
    assert!(inbox.hears(|m| matches!(m, Down::HairChanged { id: 1, hair: 342 })));
    // Red, violet and white; the colour it has already isn't used up.
    for (dye, hair, left) in [
        (1_060_080, 542, 0),
        (1_060_040, 942, 0),
        (1_060_090, 442, 0),
        (1_060_090, 442, 1),
    ] {
        w.player(1).hero.bag[0] = Some([dye, 1, 0]);
        w.handle(1, Up::Use(net::Spot::Bag(0)));
        assert_eq!(w.hero(1).hair, hair);
        assert_eq!(w.players[&1].look.head, 119_000 + hair);
        assert_eq!(w.hero(1).bag[0].iter().count(), left);
    }
    w.save_all();
    assert_eq!(w.saved("Haircut").hair, 442);
}

#[test]
fn a_bound_item_stays_with_its_hero() {
    use net::BoothAction::{Add, Close};
    let Some(mut w) = new_world() else { return };
    let _one = join(&mut w, 1, "Owner");
    let _two = join(&mut w, 2, "Friend");
    let sword = [130009, 1, rules::gear::BOUND | 3];
    w.player(1).hero.bag[0] = Some(sword);

    // No shop, trade or stall takes it.
    let smith = "twin_city_blacksmith";
    stand_by(&mut w, smith);
    let silver = w.hero(1).silver;
    let npc = npc(&w, smith);
    w.handle(1, Up::ShopSell { npc, slot: 0 });
    assert_eq!((w.hero(1).bag[0], w.hero(1).silver), (Some(sword), silver));
    let (map, at) = (w.hero(1).map, w.players[&1].cell());
    w.put(2, map, at);
    w.handle(1, Up::TradeAsk { hero: 2 });
    w.handle(2, Up::TradeAsk { hero: 1 });
    assert!(w.players[&1].trade.is_some());
    w.handle(1, Up::TradeOffer { slot: 0, cell: 0 });
    assert!(!w.players[&1].is_offered(0));
    w.handle(1, Up::TradeCancel);
    stand_by(&mut w, "market_booth_44");
    w.handle(1, Up::NpcTalk(self::npc(&w, "market_booth_44")));
    let (cell, source, stack, price) = (0, net::BankSlot::Bag(0), sword, 10);
    w.handle(
        1,
        Up::Booth(Add {
            cell,
            source,
            stack,
            price,
        }),
    );
    assert!(w.players[&1].booth.as_ref().unwrap().items.is_empty());
    w.handle(1, Up::Booth(Close));

    // Blessed further, it is bound still.
    let gem = data::get().items["super_tortoise_gem"];
    let hero = &mut w.player(1).hero;
    hero.bag[3] = Some([gem, 3, 0]);
    assert!(bless(hero, 0, sword, gem));
    let sword = [130009, 1, rules::gear::BOUND | 5];
    assert_eq!((hero.bag[0], hero.bag[3]), (Some(sword), None));

    // It lasts through a save, and dropped, it is gone rather than on the ground.
    w.db.save(&w.players[&1].hero).unwrap();
    assert_eq!(w.saved("Owner").bag[0], Some(sword));
    let near = w.hero(1).cell;
    w.handle(1, Up::Drop { slot: 0, near });
    assert_eq!(w.hero(1).bag[0], None);
    assert!(w.ground.is_empty());
}

#[test]
fn ethereal_blesses_bagged_gear_for_gems_and_blessings_soften_blows() {
    let Some(mut w) = new_world() else { return };
    let inbox = join(&mut w, 1, "Pious");
    let _foe = join(&mut w, 2, "Foe");
    let gem = data::get().items["super_tortoise_gem"];
    let armor = |bless| [130009, 1, bless];
    w.player(1).hero.bag = vec![None; net::BAG_SLOTS];
    let bag = &mut w.player(1).hero.bag;
    (bag[0], bag[2], bag[3]) = (Some(armor(0)), Some([gem, 4, 0]), Some([gem, 1, 0]));
    let ask = |stack| Up::Bless { slot: 0, stack };

    w.handle(1, ask(armor(0)));
    assert_eq!(w.hero(1).bag[0], Some(armor(0)), "not at Ethereal");

    let ethereal = npc(&w, "ethereal");
    let (map, at) = (w.npcs[&ethereal].map, w.npcs[&ethereal].cell);
    w.put(1, map, at);
    w.handle(1, Up::NpcTalk(ethereal));
    assert!(inbox.hears(|m| matches!(m, Down::BlessOpen)));
    w.handle(1, ask(armor(0)));
    assert!(inbox.hears(|m| matches!(m, Down::Blessed)));
    let bag = &w.hero(1).bag;
    assert_eq!((bag[0], bag[2], bag[3]), (Some(armor(1)), None, None));
    w.handle(1, ask(armor(1)));
    assert_eq!(w.hero(1).bag[0], Some(armor(1)), "no gems left");

    let bag = &mut w.player(1).hero.bag;
    bag[2] = Some([gem, 10, 0]);
    w.handle(1, ask(armor(0)));
    assert_eq!(w.hero(1).bag[2], Some([gem, 10, 0]), "a stale ask");
    for bless in [1, 3, 5, 7] {
        w.handle(1, ask(armor(bless)));
    }
    let bag = &w.hero(1).bag;
    assert_eq!((bag[0], bag[2]), (Some(armor(7)), Some([gem, 1, 0])));
    let saved = w.saved("Pious");
    assert_eq!(saved.bag[0], Some(armor(7)));

    let mut took = |bless| {
        let p = w.player(1);
        p.fight.rest();
        p.hero.worn = vec![None; net::WORN_SLOTS];
        p.hero.worn[rules::gear::Gear::Body as usize] = Some(armor(bless));
        p.hero.hp = 1_000_000;
        p.refit();
        let now = w.now();
        w.hurt_hero(2, 1, 100_000, false, false, now)
    };
    let (plain, blessed) = (took(0), took(7));
    assert!(blessed.abs_diff(plain * 93 / 100) <= 5);
}

#[test]
fn marriage_and_divorce_follow_rules_and_persist() {
    let Some(mut w) = new_world() else { return };
    let [mm, ls] = ["matchmaker", "love_stone"].map(|key| npc(&w, key));
    for (id, city, cell, divorce) in [
        (mm, "desert_city", IVec2::new(462, 589), false),
        (ls, "market", IVec2::new(192, 193), true),
    ] {
        let n = &w.npcs[&id];
        assert_eq!((n.map, n.cell), (map(city), cell));
        assert!(matches!(n.job, Some(&Job::Marriage { divorce: d }) if d == divorce));
    }

    let [in1, in2, in3] = [(1, "Adam", 3), (2, "Eve", 1), (3, "Bob", 4)].map(|(id, name, body)| {
        let inbox = join(&mut w, id, name);
        w.player(id).hero.body = body;
        w.put(id, map("desert_city"), w.npcs[&mm].cell);
        inbox
    });
    [&in1, &in2, &in3].into_iter().for_each(Inbox::forget);
    let picks = |w: &mut World, option| {
        w.replies(1, option);
        dialog(&in1)
    };
    let says = |w: &mut World, option| picks(w, option).text[0].key.clone();
    let propose = |w: &mut World| {
        w.replies(1, OPT_MARRY_ASK);
        w.replies(1, OPT_CANDIDATE_BASE);
    };
    let answer = |w: &mut World, accept| w.handle(2, Up::MarryReply { from: 1, accept });
    // Whom each is married to, in the world and as saved.
    let married = |w: &World, to: [Option<&str>; 2]| {
        for ((id, name), to) in [(1, "Adam"), (2, "Eve")].into_iter().zip(to) {
            assert_eq!(w.saved(name).spouse.as_deref(), to);
            assert!(
                w.players
                    .get(&id)
                    .is_none_or(|p| p.hero.spouse.as_deref() == to)
            );
        }
    };
    let both = [Some("Eve"), Some("Adam")];

    // It must be of age itself, and so must one of the other sex near it.
    w.handle(1, Up::NpcTalk(mm));
    assert_eq!(says(&mut w, OPT_MARRY_ASK), "marry_level");
    for id in [1, 3] {
        edit(&mut w, id, |hero| hero.level = 20);
    }
    assert_eq!(says(&mut w, OPT_MARRY_ASK), "marry_none_near");
    edit(&mut w, 2, |hero| hero.level = 20);
    let pick = picks(&mut w, OPT_MARRY_ASK);
    assert_eq!(pick.text[0].key, "marry_pick");
    assert_eq!(pick.options.len(), 2, "Eve, and leaving");
    assert_eq!(pick.options[0].text.say(), "Eve");

    // Declined, then let run out.
    w.replies(1, OPT_CANDIDATE_BASE);
    assert!(in2.hears(|m| matches!(m, Down::MarryRequest { from: 1, .. })));
    answer(&mut w, false);
    assert!(in1.hears(|m| matches!(m, Down::Notice(l) if l.key == "marry_declined")));
    married(&w, [None, None]);
    propose(&mut w);
    w.tick(w.now() + REQUEST_MS);
    assert!(in2.hears(|m| matches!(m, Down::MarryRequestGone(1))));
    answer(&mut w, true);
    married(&w, [None, None]);

    propose(&mut w);
    answer(&mut w, true);
    married(&w, both);
    for (inbox, me, to) in [(&in1, 1, "Eve"), (&in2, 2, "Adam")] {
        assert!(
            inbox.hears(
                |m| matches!(m, Down::Spouse { id, spouse: Some(s) } if id == me && s == to)
            )
        );
    }

    // Only the Love Stone divorces, for three Meteors.
    let divorces = |d: &net::NpcDialog| d.options.iter().any(|o| o.id == OPT_DIVORCE_ASK);
    w.handle(1, Up::NpcTalk(mm));
    let told = dialog(&in1);
    assert!(told.text[0].key == "marry_already" && !divorces(&told));
    for id in [1, 2] {
        w.put(id, map("market"), w.npcs[&ls].cell);
    }
    w.handle(1, Up::NpcTalk(ls));
    assert!(divorces(&dialog(&in1)));
    assert_eq!(says(&mut w, OPT_DIVORCE_ASK), "divorce_confirm");
    assert_eq!(says(&mut w, OPT_DIVORCE_YES), "divorce_meteors");
    w.player(1).hero.bag[0] = Some([METEOR_ID, 2, 0]);
    assert_eq!(says(&mut w, OPT_DIVORCE_YES), "divorce_meteors");
    married(&w, both);
    w.player(1).hero.bag[1] = Some([METEOR_ID, 1, 0]);
    assert_eq!(says(&mut w, OPT_DIVORCE_YES), "divorce_done");
    assert_eq!(w.hero(1).bag[..2], [None, None]);
    married(&w, [None, None]);
    assert!(in2.hears(|m| matches!(m, Down::Notice(l) if l.key == "divorce_told")));

    // Married again, and divorced while Eve is away.
    w.handle(1, Up::NpcTalk(ls));
    propose(&mut w);
    answer(&mut w, true);
    married(&w, both);
    w.left(2);
    w.player(1).hero.bag[0] = Some([METEOR_ID, 4, 0]);
    w.handle(1, Up::NpcTalk(ls));
    w.replies(1, OPT_DIVORCE_ASK);
    assert_eq!(says(&mut w, OPT_DIVORCE_YES), "divorce_done");
    assert_eq!(w.hero(1).bag[0], Some([METEOR_ID, 1, 0]));
    married(&w, [None, None]);
}

#[test]
fn shop_npcs_open_buy_sell_and_complete_counterparts() {
    let Some(mut world) = new_world() else { return };
    let shops = world.npcs.values().filter(|n| !n.shop.is_empty());
    let shops: Vec<_> = shops.map(|n| (n.map, n.cell)).collect();
    assert!(shops.len() >= 24);
    for (map, cell) in shops {
        assert!(world.map(map).unwrap().at(cell).is_some(), "{map} {cell:?}");
    }
    for (shop, item) in [
        ("phoenix_castle_blacksmith", 613033),
        ("twin_city_accessories", 151013),
    ] {
        assert!(world.npcs[&npc(&world, shop)].shop.contains(&item));
    }

    let npc = npc(&world, "twin_city_blacksmith");
    let inbox = join(&mut world, 1, "Shopper");
    stand_by(&mut world, "twin_city_blacksmith");
    inbox.forget();
    let hear = || inbox.try_recv().unwrap();
    let holds = |world: &World, silver, bag: [Option<net::Stack>; 2]| {
        assert!(matches!(hear(), Down::Inventory { silver: s, .. } if s == silver));
        assert_eq!(world.hero(1).bag[..2], bag);
    };
    world.handle(1, Up::NpcTalk(npc));
    assert!(matches!(hear(), Down::NpcGreet { id, .. } if id == npc));
    let (arrows, blade) = (1050000, 410003);
    let Down::ShopOpen { npc: at, items } = hear() else {
        panic!("no shop")
    };
    assert!(at == npc && items.contains(&blade) && items.contains(&arrows));

    let buy = |world: &mut World, item| {
        world.handle(
            1,
            Up::ShopBuy {
                npc,
                item,
                lent: false,
            },
        )
    };
    buy(&mut world, arrows);
    assert!(matches!(hear(), Down::Refuse(line) if line.key == NO_SILVER));
    let price = |item| data::get().item(item).unwrap().price;
    world.player(1).hero.silver = price(arrows) + price(blade);
    buy(&mut world, arrows);
    let quiver = Some([arrows, 20, 0]);
    holds(&world, price(blade), [quiver, None]);
    buy(&mut world, blade);
    holds(&world, 0, [quiver, Some([blade, 1, 0])]);
    // Sold back for a third.
    world.handle(1, Up::ShopSell { npc, slot: 1 });
    holds(&world, price(blade) / 3, [quiver, None]);
    assert_eq!(world.saved("Shopper").silver, price(blade) / 3);
}

/// One process plays everyone's game, so no message, however strange, may bring it down.
#[test]
fn strange_messages_never_bring_the_server_down() {
    let Some(mut world) = new_world() else { return };
    let _odd = join(&mut world, 1, "Odd");
    let _even = join(&mut world, 2, "Even");
    let near = ["twin_city_bank", "twin_city_accessories"];
    let mut seed = 0x9e37_79b9_u32;
    let mut byte = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 24) as u8
    };
    let mut heard = std::collections::HashSet::new();
    for i in 0..40_000 {
        if i % 200 == 0 {
            whole(&mut world);
            stand_by(&mut world, near[i / 200 % near.len()]);
            edit(&mut world, 1, |hero| {
                (hero.level, hero.silver) = (100, 1_000_000);
                (hero.bag[0], hero.bag[4]) = (Some([130009, 1, 0]), Some([410009, 1, 0]));
            });
            let now = world.now() + i as f64 * 10.0;
            world.tick(now);
        }
        // Mostly small numbers, as slots, ids and choices are.
        let mut bytes: Vec<u8> = (0..32)
            .map(|_| if byte() % 4 > 0 { byte() % 8 } else { byte() })
            .collect();
        bytes[0] = byte() % 64;
        let Ok(msg) = postcard::from_bytes::<Up>(&bytes) else {
            continue;
        };
        heard.insert(bytes[0]);
        let said = msg.clone();
        let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.handle(1, msg);
        }));
        assert!(handled.is_ok(), "{said:?}");
    }
    assert!(heard.len() > 30, "only {} kinds of message", heard.len());
    assert!(world.players.contains_key(&2));
}

/// Trading, banking, selling at a stall, dropping and wearing, in any order, neither make
/// nor lose an item or a coin.
#[test]
fn nothing_is_copied_or_lost_between_heroes() {
    let Some(mut world) = new_world() else { return };
    let _one = join(&mut world, 1, "One");
    let _two = join(&mut world, 2, "Two");
    let bank = &world.npcs[&npc(&world, "twin_city_bank")];
    let banker = bank.id;
    let bank = (bank.map, (bank.cell + IVec2::X).to_array());
    let flag = world
        .npcs
        .values()
        .find(|n| matches!(n.job, Some(Job::Booth(_))))
        .unwrap();
    let (flag, market) = (flag.id, (flag.map, (flag.cell + IVec2::X * 2).to_array()));
    for id in [1, 2] {
        let hero = &mut world.player(id).hero;
        (hero.level, hero.silver, hero.bank.silver) = (100, 5_000, 5_000);
        hero.bag.fill(None);
        // Its starter gear is bound, and gone when dropped.
        hero.worn.fill(None);
        let bless = id;
        for (slot, item) in [(0, 410009), (2, 130009), (4, 410009), (6, 1088001)] {
            hero.bag[slot] = Some([item, 1, bless]);
        }
        world.player(id).refit();
    }
    // Each hero's items differ in their blessing, so a copy can't hide as another's.
    let wealth = |world: &World| {
        let mut stacks: Vec<net::Stack> = world.ground.values().map(|g| g.stack).collect();
        let mut silver = 0;
        for p in world.players.values() {
            let h = &p.hero;
            silver += u64::from(h.silver) + h.bank.silver;
            let tabs = h.bank.tabs.iter().flat_map(|t| &t.slots);
            let all = h.bag.iter().chain(&h.worn).chain(&h.alt).chain(tabs);
            stacks.extend(all.flatten());
        }
        stacks.sort();
        (stacks, silver)
    };
    let before = wealth(&world);
    let mut seed = 0x2545_f491_u32;
    let mut pick = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as usize % n
    };
    let mut now = world.now();
    let (mut traded, mut sold, mut dropped, mut banked) = (0, 0, 0, 0);
    for i in 0..150_000 {
        if i % 100 == 0 {
            whole(&mut world);
            let (map, cell) = if i / 100 % 2 == 0 { bank } else { market };
            for id in [1, 2] {
                world.relocate(id, map, cell);
            }
            if i / 100 % 2 == 0 {
                world.handle(1, Up::NpcTalk(banker));
                world.handle(2, Up::NpcTalk(banker));
            } else {
                world.handle(1 + (i / 200 % 2) as u32, Up::NpcTalk(flag));
            }
        }
        now += 5.0;
        if i % 20 == 0 {
            world.tick(now);
        }
        let me = 1 + pick(2) as u32;
        let you = 3 - me;
        let hero = world.hero(me);
        let full: Vec<usize> = (0..hero.bag.len())
            .filter(|&i| hero.bag[i].is_some())
            .collect();
        let bag = match full.len() {
            n if n > 0 && pick(4) > 0 => full[pick(n)],
            _ => pick(12),
        };
        let place = if pick(2) == 0 {
            net::BankSlot::Bag(bag)
        } else {
            net::BankSlot::Tab(pick(2), pick(12))
        };
        let to = if pick(2) == 0 {
            net::BankSlot::Bag(pick(12))
        } else {
            net::BankSlot::Tab(pick(2), pick(12))
        };
        let held = match place {
            net::BankSlot::Bag(slot) => hero.bag[slot],
            net::BankSlot::Tab(tab, slot) => hero.bank.tabs.get(tab).and_then(|t| t.slots[slot]),
        };
        let silver = 1 + pick(6_000) as u32;
        let msg = match pick(20) {
            0 => Up::TradeAsk { hero: you },
            1 | 2 => Up::TradeOffer {
                slot: bag,
                cell: pick(net::TRADE_COLUMNS * net::TRADE_ROWS),
            },
            3 => Up::TradeSilver(silver),
            4 | 5 => Up::TradeAgree(world.trade_revision),
            6 if pick(8) == 0 => Up::TradeCancel,
            7 => Up::Bank(net::BankAction::Deposit(silver)),
            8 => Up::Bank(net::BankAction::Withdraw(silver)),
            9 | 10 if held.is_some() => Up::Bank(net::BankAction::Move {
                from: place,
                to,
                stack: held.unwrap(),
            }),
            11 => Up::Bank(net::BankAction::Tidy(pick(2))),
            12 => Up::Swap {
                from: net::Spot::Bag(bag),
                to: net::Spot::Bag(pick(12)),
            },
            13 => {
                let gear = net::Gear::ALL[pick(6)];
                Up::Use(match pick(3) {
                    0 => net::Spot::Bag(bag),
                    1 => net::Spot::Worn(gear),
                    _ => net::Spot::Alt(gear),
                })
            }
            14 => Up::Tidy,
            15 if pick(4) == 0 => Up::Drop {
                slot: bag,
                near: hero.cell,
            },
            16 if !world.ground.is_empty() => {
                let item = *world.ground.keys().min().unwrap();
                let (map, cell) = (world.ground[&item].map, world.ground[&item].cell);
                world.put(me, map, cell);
                Up::PickUp(item)
            }
            17 if held.is_some() => Up::Booth(net::BoothAction::Add {
                cell: pick(12),
                source: place,
                stack: held.unwrap(),
                price: silver,
            }),
            18 => match world.players[&you].booth.as_ref().map(|b| &b.items[..]) {
                Some(items) if !items.is_empty() => {
                    let entry = items[pick(items.len())];
                    Up::Booth(net::BoothAction::Buy {
                        owner: you,
                        cell: entry.cell,
                        stack: entry.stack,
                        price: entry.price,
                    })
                }
                _ => continue,
            },
            19 => Up::WearAlt(pick(2) == 0),
            _ => continue,
        };
        let mine = |world: &World| {
            let hero = world.hero(me);
            (hero.silver, hero.bag.iter().flatten().count())
        };
        let (said, had, trading) = (msg.clone(), mine(&world), {
            let trade = &world.players[&me].trade;
            trade.as_ref().is_some_and(|t| !t.offered.is_empty())
        });
        world.handle(me, msg);
        for item in world.ground.values_mut() {
            (item.expires, item.owner) = (f64::INFINITY, None);
        }
        assert_eq!(wealth(&world), before, "after {said:?}");
        let changed = mine(&world) != had;
        match said {
            Up::TradeAgree(_) if trading && changed => traded += 1,
            Up::Booth(net::BoothAction::Buy { .. }) if changed => sold += 1,
            Up::Drop { .. } if changed => dropped += 1,
            Up::Bank(net::BankAction::Move { .. }) if changed => banked += 1,
            _ => {}
        }
    }
    assert!(
        traded.min(sold).min(dropped).min(banked) > 20,
        "{traded} trades, {sold} sales, {dropped} drops, {banked} moves"
    );
}

#[test]
fn only_game_masters_teleport_and_the_banned_stay_out() {
    let Some(mut world) = new_world() else { return };
    let _gm = join_as(&mut world, 1, "Master", net::Role::GameMaster);
    let _player = join(&mut world, 2, "Walker");
    let to = start().at;
    let from = world.hero(2).cell;
    let elsewhere = (1..40)
        .map(|d| [to[0] + d, to[1]])
        .find(|&c| world.walkable(start().map, IVec2::from_array(c)) && c != from)
        .unwrap();
    world.commands(
        1,
        Command::Teleport {
            map: start().map,
            cell: elsewhere,
        },
    );
    world.commands(
        2,
        Command::Teleport {
            map: start().map,
            cell: elsewhere,
        },
    );
    assert_eq!(world.hero(1).cell, elsewhere);
    assert_eq!(world.hero(2).cell, from);

    store::set_role(&world.db.0, "Walker@example.org", net::Role::Banned).unwrap();
    let walker = world
        .db
        .0
        .query_row("SELECT account FROM hero WHERE name = 'Walker'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(world.db.role(walker).unwrap(), net::Role::Banned);
}

#[test]
fn steeds_riding_spook_warcry_and_mounted_combat() {
    use rules::skill::*;
    let Some(mut world) = new_world() else { return };
    let _gm = join_as(&mut world, 1, "Rider", net::Role::GameMaster);
    let _peer = join_as(&mut world, 2, "Rival", net::Role::GameMaster);
    let (map, at) = (start().map, IVec2::from_array(start().at));
    let mut beside = NEIGHBORS.into_iter().map(|d| at + d);
    let next = beside.find(|&c| world.walkable(map, c)).unwrap();
    let ride = |world: &mut World, id| {
        world.player(id).hero.mp = 100;
        world.casts(id, RIDING_ID, Aim::Me);
        world.status(id).mounted
    };
    let foe = |id| Aim::Role(Target::Hero(id));

    assert!(!ride(&mut world, 1), "it has no steed");
    // A Golden Steed (+12) and a Maroon Steed (+0).
    for (id, steed, vigor, mount, speed) in [
        (1, 300172, 3000, 801_0812, 1.37),
        (2, 300000, 1000, 801_0000, 1.25),
    ] {
        world.commands(id, Command::Give([steed, 1, 0]));
        world.handle(id, Up::Use(net::Spot::Bag(0)));
        world.commands(id, Command::Refill);
        assert_eq!(world.players[&id].inv().steed(), Some(steed));
        assert_eq!(world.status(id).vigor, vigor);
        assert!(ride(&mut world, id));
        let p = &world.players[&id];
        assert_eq!(p.look.mount, Some(mount));
        assert_eq!(p.effects(world.now()).mount_speed, speed);
    }

    // Only a charge spends vigor.
    for (cell, step, left) in [
        (next, Step::Run, 3000),
        (at, Step::Jump, 3000),
        (next, Step::Charge, 2998),
    ] {
        world.player(1).move_savings = MOVE_SAVINGS_MS;
        world.moves(1, cell, step);
        let rider = &world.players[&1];
        assert_eq!((rider.cell(), rider.fight.status.vigor), (cell, left));
    }
    // A winded steed doesn't charge, once the client has had time to hear so; it runs and
    // jumps as ever.
    let rider = world.player(1);
    rider.fight.spend_vigor(3000, 0.0);
    assert!(rider.fight.status.winded);
    rider.fight.winded_at = f64::NEG_INFINITY;
    for (cell, step, goes) in [
        (at, Step::Charge, false),
        (at, Step::Jump, true),
        (next, Step::Run, true),
    ] {
        world.player(1).move_savings = MOVE_SAVINGS_MS;
        world.moves(1, cell, step);
        let there = world.players[&1].cell() == cell;
        assert_eq!(there, goes, "{step:?} winded");
    }

    // Vigor comes back whatever the rider does but charge: a 90th a second, a 30th unridden.
    let now = world.now();
    for (mounted, since, vigor) in [
        (true, 500.0, 100),
        (true, 2500.0, 100 + 2 * 34),
        (false, 1000.0, 200),
    ] {
        let f = &mut world.player(1).fight;
        (f.status.mounted, f.status.vigor, f.vigor_at) = (mounted, 100, now - since);
        world.fight_tick(now);
        let st = world.status(1);
        assert_eq!(st.vigor, vigor, "{since} ms, mounted {mounted}");
        assert!(st.winded);
    }
    // Until a fifth is back.
    let f = &mut world.player(1).fight;
    (f.status.vigor, f.vigor_at) = (599, now - 1000.0);
    world.fight_tick(now);
    assert!(!world.status(1).winded);
    world.player(1).fight.status.mounted = true;

    // Only the better steed spooks the other, whose rider can't get on again for a minute.
    world.casts(2, SPOOK_ID, foe(1));
    assert!(world.status(1).mounted);
    world.casts(1, SPOOK_ID, foe(2));
    assert!(!world.status(2).mounted);
    assert_eq!(world.players[&2].look.mount, None);
    let locked = |world: &World, id| world.status(id).cooldown(RIDING_ID) - world.now();
    assert!((locked(&world, 2) - 60_000.0).abs() < 1000.0);
    assert!(!ride(&mut world, 2));

    world.player(2).fight.status.cooldowns.clear();
    assert!(ride(&mut world, 2));
    world.player(1).fight.rest();
    world.casts(1, WARCRY_ID, Aim::Me);
    assert!(!world.status(2).mounted);

    // Attacking without a Riding Crop dismounts the rider.
    let mut monsters = world.monsters.iter();
    let (&prey, m) = monsters
        .find(|(_, m)| m.map == map && m.hp > 0 && !m.kind.guard)
        .unwrap();
    world.place_player(1, map, (m.cell + IVec2::X).as_vec2());
    world.refresh(1);
    world.player(1).fight.rest();
    assert!(world.status(1).mounted);
    assert_eq!(world.players[&1].inv().crop(), None);
    world.swings(1, Target::Monster(prey));
    assert!(!world.status(1).mounted);
    assert!((locked(&world, 1) - 5_000.0).abs() < 1000.0);
    assert_eq!(world.players[&1].look.mount, None);

    // A Super Riding Crop adds 1000 vigor and lets it fight mounted.
    becomes(&mut world, 1, 10, 30);
    world.commands(1, Command::Give([203009, 1, 0]));
    world.handle(1, Up::Use(net::Spot::Bag(0)));
    let inv = world.players[&1].inv();
    assert_eq!((inv.crop(), inv.max_vigor()), (Some(203009), 4000));
    world.commands(1, Command::Refill);
    assert_eq!(world.status(1).vigor, 4000);
    world.player(1).fight.status.cooldowns.clear();
    assert!(ride(&mut world, 1));
    world.player(1).fight.rest();
    world.swings(1, Target::Monster(prey));
    assert!(world.status(1).mounted);

    // Its steed taken off, it stands.
    world.handle(1, Up::Use(net::Spot::Worn(net::Gear::Steed)));
    assert!(!world.status(1).mounted);
    assert_eq!(world.players[&1].look.mount, None);
}

#[test]
fn a_steed_comes_anywhere_for_mana_and_goes_for_nothing() {
    let Some(mut world) = new_world() else { return };
    let _rx = join_as(&mut world, 1, "Rider", net::Role::GameMaster);
    let (map, at) = (start().map, IVec2::from_array(start().at));
    world.commands(1, Command::Give([300000, 1, 0]));
    world.handle(1, Up::Use(net::Spot::Bag(0)));
    for cell in [at, at + IVec2::X * 10, at] {
        world.place_player(1, map, cell.as_vec2());
        for (mana, left, comes) in [(99, 99, false), (100, 0, true)] {
            world.player(1).hero.mp = mana;
            world.casts(1, rules::skill::RIDING_ID, Aim::Me);
            assert_eq!((world.status(1).mounted, world.hero(1).mp), (comes, left));
        }
        assert_eq!(world.players[&1].cell(), cell);
        world.handle(1, Up::Dismount);
        let st = world.status(1);
        assert!(!st.mounted && st.cooldown(rules::skill::RIDING_ID) == 0.0);
        assert_eq!(world.players[&1].look.mount, None);
    }
}

#[test]
fn vigor_stays_through_a_change_of_steed_or_crop() {
    let Some(mut world) = new_world() else { return };
    let _rx = join_as(&mut world, 1, "Rider", net::Role::GameMaster);
    becomes(&mut world, 1, 10, 30);
    // Two Golden Steeds (+12), a Maroon Steed (+0) and a Super Riding Crop.
    for id in [300172, 300172, 300000, 203009] {
        world.commands(1, Command::Give([id, 1, 0]));
    }
    let uses = |world: &mut World, spot| world.handle(1, Up::Use(spot));
    let bag = |world: &World, id| {
        let bag = &world.hero(1).bag;
        net::Spot::Bag(
            bag.iter()
                .position(|s| s.is_some_and(|s| s[0] == id))
                .unwrap(),
        )
    };
    let steed = net::Spot::Worn(net::Gear::Steed);
    let golden = bag(&world, 300172);
    uses(&mut world, golden);
    world.commands(1, Command::Refill);

    // Spent, then off and on again, and for another as good.
    world.player(1).fight.status.vigor = 1500;
    uses(&mut world, steed);
    assert_eq!(world.players[&1].inv().steed(), None);
    for _ in 0..2 {
        let golden = bag(&world, 300172);
        uses(&mut world, golden);
        assert_eq!(world.status(1).vigor, 1500);
    }
    // A crop makes room for more; a lesser steed holds less, which a better one doesn't restore.
    for (id, vigor) in [(203009, 1500), (300000, 1500), (300172, 1500)] {
        let spot = bag(&world, id);
        uses(&mut world, spot);
        assert_eq!(world.status(1).vigor, vigor);
    }
    uses(&mut world, net::Spot::Worn(net::Gear::Crop));
    for id in [300000, 300172] {
        let spot = bag(&world, id);
        uses(&mut world, spot);
        assert_eq!(world.status(1).vigor, 1000);
    }

    // A winded one is so still.
    let f = &mut world.player(1).fight;
    f.spend_vigor(1000, 0.0);
    for id in [300172, 300000] {
        let spot = bag(&world, id);
        uses(&mut world, spot);
        let st = world.status(1);
        assert!(st.vigor == 0 && st.winded);
    }
    // Nor does coming back rest it.
    world.left(1);
    let _rx = join_as(&mut world, 1, "Rider", net::Role::GameMaster);
    let st = world.status(1);
    assert!(st.vigor == 0 && st.winded);
}

#[test]
fn monster_step_converges_and_respects_leash_and_walls() {
    let mut below = random(0x9001);
    for _ in 0..150 {
        let mut map = open_map(25, 25);
        map.blocked.fill_with(|| below(4) == 0);
        let home = IVec2::new(12, 12);
        let [from, to] = [(); 2].map(|_| IVec2::new(below(25), below(25)));
        let reach = 1 + below(4);
        if !map.walkable(from) || far(home, from) > LEASH {
            continue;
        }
        let mut cell = from;
        let mut visited = HashSet::from([cell]);
        while let Some(next) = map.monster_step(cell, to, reach, (home, LEASH), &held([])) {
            assert_eq!(far(cell, next), 1);
            assert!(map.walkable(next) && far(home, next) <= LEASH);
            assert!(visited.insert(next), "it goes in circles");
            cell = next;
        }
        let near = far(from, to) <= reach || far(home, to) > LEASH + reach;
        assert!(!near || cell == from, "it had nowhere to go");
        assert!(cell == from || far(cell, to) <= reach, "it stopped halfway");
    }
}

#[test]
fn blocks_spatial_index_matches_naive_scan() {
    let mut below = random(0x9002);
    let maps = [map("twin_city"), map("market")];
    let mut blocks = Blocks::default();
    let mut truth: HashMap<u32, (MapId, IVec2)> = HashMap::new();
    for _ in 0..1500 {
        let id = below(80) as u32;
        let m = maps[below(2) as usize];
        let c = IVec2::new(below(120) - 60, below(120) - 60);
        match below(4) {
            0 => match truth.insert(id, (m, c)) {
                Some(from) => blocks.move_role(id, from, (m, c)),
                None => blocks.insert(id, m, c),
            },
            1 => {
                if let Some((m, c)) = truth.remove(&id) {
                    blocks.remove(id, m, c);
                }
            }
            _ => {
                let reach = below(40);
                let mut got: Vec<_> = blocks.near(m, c, reach).collect();
                let near = truth
                    .iter()
                    .filter(|(_, at)| at.0 == m && far(at.1, c) <= reach);
                let mut want: Vec<_> = near.map(|(&id, at)| (id, at.1)).collect();
                got.sort_by_key(|role| role.0);
                want.sort_by_key(|role| role.0);
                assert_eq!(got, want);
            }
        }
    }
    for (id, (m, c)) in truth {
        blocks.remove(id, m, c);
    }
    assert!(blocks.is_empty());
}

#[test]
fn elevation_limits_for_walk_jump_and_monsters() {
    let mut map = open_map(25, 10);
    map.altitude = vec![0; 250];
    let mut raise = |x: i32, y: i32, to| map.altitude[(y * 25 + x) as usize] = to;
    // Stairs of 20 a cell; a cliff of 26; a ridge of 201; a plateau of 200 before a peak of 201.
    (1..=5).for_each(|x| raise(x, 1, x as i16 * 20));
    (2..25).for_each(|x| raise(x, 3, 26));
    raise(4, 5, 201);
    raise(6, 7, 200);
    raise(8, 7, 201);
    map.region = rules::geo::regions(25, 10, |c| {
        Some(i32::from(map.altitude[(c.y * 25 + c.x) as usize]))
    });

    // On foot 25 up or down each cell, however many cells at once.
    for (y, from, to, walks) in [
        (1, 0, 1, true),
        (1, 0, 4, true),
        (3, 1, 2, false),
        (3, 2, 1, false),
    ] {
        assert_eq!(
            map.can_walk(false, IVec2::new(from, y), IVec2::new(to, y)),
            walks
        );
    }
    // A jump goes 16 cells far and 200 up over the highest on its way, and down from any height.
    for (y, from, to, jumps) in [
        (3, 1, 2, true),
        (7, 2, 6, true),
        (7, 2, 8, false),
        (7, 8, 2, true),
        (5, 2, 6, false),
        (0, 0, 16, true),
        (0, 0, 17, false),
    ] {
        let jumped = map.can_jump(
            false,
            IVec2::new(from, y).as_vec2(),
            IVec2::new(to, y).as_vec2(),
        );
        assert_eq!(jumped, jumps, "{from} to {to} at {y}");
    }
    // Nor does a monster step up a cliff.
    let mut cliff = open_map(10, 10);
    cliff.altitude = (0..100).map(|i| if i % 10 >= 5 { 30 } else { 0 }).collect();
    let from = IVec2::new(4, 5);
    let step = cliff.monster_step(from, IVec2::new(7, 5), 1, (from, LEASH), &held([]));
    assert_eq!(step, None);
}

fn cast_at(world: &mut World, skill: u32, aim: Aim) {
    world.casts(1, skill, aim);
}

#[test]
fn a_tornado_hurts_only_whom_it_passes() {
    const TORNADO: u32 = 1002;
    let Some((mut world, ..)) = duel(5, &[TORNADO], &[]) else {
        return;
    };
    let (me, foe) = (world.players[&1].cell(), world.players[&2].cell());
    for (to, hits) in [(foe, true), (me + (me - foe), false)] {
        whole(&mut world);
        let life = world.hero(2).hp;
        cast_at(&mut world, TORNADO, Aim::Ground(to.as_vec2().to_array()));
        land(&mut world);
        assert_eq!(world.hero(2).hp < life, hits);
    }
}

#[test]
fn fatal_strike_flashes_to_a_foe_once_in_five_seconds() {
    use rules::skill::*;
    let Some((mut world, ..)) = duel(8, &[FATAL_STRIKE], &[601, 601]) else {
        return;
    };
    let from = world.players[&1].cell();
    cast_at(&mut world, FATAL_STRIKE, Aim::Me);
    assert!(world.status(1).epic.is_some());
    let swing = |world: &mut World| {
        let map = world.hero(1).map;
        world.put(1, map, from);
        let life = world.hero(2).hp;
        world.player(1).fight.next_swing = 0.0;
        swing_at_two(world);
        world.hero(2).hp < life
    };
    assert!(swing(&mut world));
    assert!(!swing(&mut world), "it is out of plain reach");
    for (_, at) in &mut world.player(1).fight.struck {
        *at -= FATAL_STRIKE_AGAIN_MS;
    }
    assert!(swing(&mut world));
}

#[test]
fn a_step_sent_before_a_fatal_strike_was_seen_does_not_undo_it() {
    use rules::skill::*;
    let Some((mut world, ..)) = duel(8, &[FATAL_STRIKE], &[601, 601]) else {
        return;
    };
    let from = world.players[&1].cell();
    cast_at(&mut world, FATAL_STRIKE, Aim::Me);
    world.player(1).fight.next_swing = 0.0;
    swing_at_two(&mut world);
    let landed = world.players[&1].cell();
    assert_ne!(landed, from);
    world.moves(1, from, Step::Jump);
    assert_eq!(world.players[&1].cell(), landed);
    world.handle(1, Up::Flashed);
    world.moves(1, from, Step::Jump);
    assert_eq!(world.players[&1].cell(), from);
}

#[test]
fn twofold_blades_is_its_super_form_only_while_fatal_strike_lasts() {
    use rules::skill::*;
    let Some((mut world, _, two)) = duel(2, &[FATAL_STRIKE, TWOFOLD], &[601, 601]) else {
        return;
    };
    let foe = Aim::Role(Target::Hero(2));
    let casts = |world: &mut World, asked: u32| {
        world.player(1).fight.rest();
        two.forget();
        cast_at(world, asked, foe);
        two.try_iter().find_map(|m| match m {
            Down::Cast { skill, .. } => Some(skill),
            _ => None,
        })
    };
    assert_eq!(casts(&mut world, SUPER_TWOFOLD), Some(TWOFOLD));
    world.player(1).fight.rest();
    world.player(1).fight.status.cooldowns.clear();
    cast_at(&mut world, FATAL_STRIKE, Aim::Me);
    assert_eq!(casts(&mut world, TWOFOLD), Some(SUPER_TWOFOLD));
    let st = world.status(1);
    assert!(st.cooldown(TWOFOLD) > 0.0 && st.cooldown(SUPER_TWOFOLD) == 0.0);
    let end = st.ult.unwrap().until;
    world.fight_tick(end);
    world.player(1).fight.status.cooldowns.clear();
    assert_eq!(casts(&mut world, TWOFOLD), Some(TWOFOLD));
}

#[test]
fn super_cyclone_arms_a_trojan_with_epic_weapons_while_it_lasts() {
    use rules::skill::*;
    const FATAL_CROSS: u32 = 11980;
    let Some((mut world, _, two)) = duel(3, &[SUPER_CYCLONE, FATAL_CROSS], &[410, 420]) else {
        return;
    };
    let crosses = |world: &mut World| {
        world.player(1).fight.rest();
        two.forget();
        let at = world.players[&2].cell().as_vec2().to_array();
        cast_at(world, FATAL_CROSS, Aim::Ground(at));
        two.hears(|m| {
            matches!(
                m,
                Down::Cast {
                    skill: FATAL_CROSS,
                    ..
                }
            )
        })
    };
    assert!(!crosses(&mut world));
    cast_at(&mut world, SUPER_CYCLONE, Aim::Me);
    assert!(crosses(&mut world));
    let end = world.status(1).ult.unwrap().until;
    world.fight_tick(end);
    assert_eq!(world.status(1).epic, None);
    world.player(1).fight.status.cooldowns.clear();
    assert!(!crosses(&mut world));
}

#[test]
fn trojan_epic_skills_hit_once_and_advance_as_expected() {
    const FATAL_CROSS: u32 = 11980;
    const MORTAL_STRIKE: u32 = 11990;
    const TWILIGHT_DANCE: u32 = 12070;
    let Some(mut world) = new_world() else { return };
    let one = join(&mut world, 1, "Trojan");
    let two = join(&mut world, 2, "Near");
    let three = join(&mut world, 3, "Far");
    let (map, from, _) = arena(&mut world, 1);
    world.put(1, map, from);
    let p = world.player(1);
    for hand in [net::Gear::Right, net::Gear::Left] {
        p.hero.worn[hand as usize] = Some([410013, 1, 0]);
    }
    p.fight.status.epic = rules::gear::epic_family(rules::skill::SUPER_CYCLONE);
    p.hero.skills = [FATAL_CROSS, MORTAL_STRIKE, TWILIGHT_DANCE]
        .map(|s| (s, 0))
        .to_vec();
    p.refit();
    // Both whole and so far east of the trojan, who is ready again.
    let set = |world: &mut World, far: [i32; 2]| {
        world.player(1).fight.rest();
        for (id, east) in [2, 3].into_iter().zip(far) {
            world.put(id, map, from + IVec2::X * east);
            world.player(id).hero.hp = 50_000;
        }
        [&one, &two, &three].into_iter().for_each(Inbox::forget);
    };
    let hits = || [struck(&two, 2), struck(&three, 3)];
    let east = |cells: i32| Aim::Ground((from + IVec2::X * cells).as_vec2().to_array());

    // Mortal Strike spares the one swung at a second blow.
    world.rng = 0;
    let strikes = (0..40).any(|_| {
        set(&mut world, [1, 3]);
        world.swings(1, Target::Hero(2));
        let strikes = one.hears(|m| {
            matches!(
                m,
                Down::Cast {
                    skill: MORTAL_STRIKE,
                    ..
                }
            )
        });
        land(&mut world);
        strikes
    });
    assert!(strikes && hits() == [1, 1]);

    // Twilight Dance goes out in three waves, from past the one right ahead, and tosses each once.
    for (far, hit) in [([1, 7], [0, 1]), ([4, 13], [1, 1])] {
        set(&mut world, far);
        world.casts(1, TWILIGHT_DANCE, east(12));
        let now = world.now();
        for k in 1..=4 {
            world.fight_tick(now + 550.0 * f64::from(k));
        }
        assert_eq!(hits(), hit, "{far:?}");
    }
    set(&mut world, [3, 15]);
    world.casts(1, TWILIGHT_DANCE, east(12));
    let now = world.now();
    world.fight_tick(now + 550.0);
    let first = hits();
    assert!(first[0] > 0 && first[1] == 0, "{first:?}");
    world.fight_tick(now + 1100.0);
    world.fight_tick(now + 1600.0);
    assert!(hits()[1] > 0);

    // Fatal Cross goes 16 paces out and back.
    set(&mut world, [10, 20]);
    world.casts(1, FATAL_CROSS, east(20));
    land(&mut world);
    assert_eq!(hits(), [2, 0]);
}

#[test]
fn heroes_trade_blows_from_as_far_as_their_weapons_reach() {
    let Some((mut world, ..)) = duel(3, &[], &[560]) else {
        return;
    };
    let spear = world.hero(1).worn.clone();
    edit(&mut world, 2, |hero| hero.worn = spear);
    whole(&mut world);
    let hp = [1, 2].map(|id| world.hero(id).hp);
    world.swings(1, Target::Hero(2));
    world.swings(2, Target::Hero(1));
    land(&mut world);
    for (id, hp) in [1, 2].into_iter().zip(hp) {
        assert!(world.hero(id).hp < hp, "{id} was hit");
    }
}

#[test]
fn a_dash_may_start_from_anywhere_along_the_jump_under_way() {
    let Some(mut world) = new_world() else { return };
    let _one = join(&mut world, 1, "First");
    let two = join(&mut world, 2, "Second");
    let (map, from, to) = arena(&mut world, 6);
    world.put(1, map, from);
    world.put(2, map, from);
    let way = (to - from) / 6;
    let cut = |world: &mut World, cell: IVec2| {
        world.handle(1, Up::CutJump(cell.as_vec2().to_array()));
        world.players[&1].cell()
    };
    assert_eq!(cut(&mut world, from + way), from, "it isn't jumping");
    world.player(1).move_savings = MOVE_SAVINGS_MS;
    let at = to.as_vec2().to_array();
    let step = Step::Jump;
    world.handle(1, Up::Move { at, step });
    assert_eq!(world.players[&1].cell(), to);
    assert_eq!(cut(&mut world, to + way * 2), to, "past its landing");
    assert_eq!(cut(&mut world, from + way * 3), from + way * 3);
    assert_eq!(cut(&mut world, from + way), from + way * 3, "only once");
    assert!(two.hears(|m| matches!(m, Down::JumpCut { id: 1, .. })));
    // Long landed.
    world.put(1, map, from);
    world.player(1).move_savings = MOVE_SAVINGS_MS;
    world.handle(1, Up::Move { at, step });
    world.player(1).jump.as_mut().unwrap().3 = 0.0;
    assert_eq!(cut(&mut world, from + way * 3), to);
}

#[test]
fn broadcast_queue_charges_silver_persists_promotes_and_releases() {
    use net::BroadcastAct::*;
    let Some(mut world) = new_world() else { return };
    let alice = join(&mut world, 1, "Alice");
    let bob = join(&mut world, 2, "Bob");
    // Whoever has the silver may: it takes no level.
    for id in [1, 2] {
        assert_eq!(world.hero(id).level, 1);
        world.player(id).hero.silver = 100_000;
    }
    let act = |world: &mut World, id, act| {
        world.handle(id, Up::Broadcast(act));
        (world.hero(id).silver, world.broadcasts.page(0, None).2)
    };
    let send = |world: &mut World, id, body: &str| act(world, id, Send { body: body.into() });
    for i in 0..7 {
        send(&mut world, 2, &format!("Bob {i}"));
    }
    let (silver, page) = send(&mut world, 1, "Alice msg");
    assert_eq!((silver, page.len(), page[7].position), (97_500, 8, 7));
    let id = page[7].id;
    let kept = world.db.broadcasts().unwrap();
    assert_eq!((kept.len(), kept[7].body.as_str()), (8, "Alice msg"));

    // Five places up for 2,500, or to the top for 7,500; only one's own.
    let (silver, page) = act(&mut world, 1, Urgent { id });
    assert_eq!((silver, page[2].id, page[2].addition), (95_000, id, 2_500));
    let (silver, page) = act(&mut world, 1, UrgentTop { id });
    assert_eq!((silver, page[0].id, page[0].addition), (87_500, id, 10_000));
    assert_eq!(act(&mut world, 2, UrgentTop { id }).0, 75_000);

    // One goes out each minute, to everyone.
    world.tick_broadcasts(1_000.0);
    for rx in [&alice, &bob] {
        assert!(rx.hears(|m| matches!(
            m,
            Down::Said { channel: net::BROADCAST_CHAT, from, body, .. }
                if from == "Alice" && body == "Alice msg"
        )));
    }
    for (now, left) in [(59_000.0, 7), (61_000.0, 6)] {
        world.tick_broadcasts(now);
        assert_eq!(world.broadcasts.page(0, None).1, left);
    }
}

#[test]
fn broadcast_rejects_empty_too_long_and_poor() {
    let Some(mut world) = new_world() else { return };
    let rx = join(&mut world, 1, "Hero");
    let long = "x".repeat(net::BROADCAST_MAX_CHARS + 1);
    for (silver, body) in [(100_000, "   "), (100_000, &long), (9_999, "Hi")] {
        world.player(1).hero.silver = silver;
        let body = body.into();
        world.handle(1, Up::Broadcast(net::BroadcastAct::Send { body }));
        assert_eq!(world.broadcasts.page(0, None).1, 0);
        assert_eq!(world.hero(1).silver, silver);
    }
    assert!(rx.hears(|m| matches!(m, Down::Refuse(_))));
}

fn qualify(world: &mut World, n: u32) -> Vec<Inbox> {
    (1..=n)
        .map(|id| {
            let inbox = join(world, id, &format!("Fighter{id}"));
            edit(world, id, |hero| hero.level = 100);
            inbox
        })
        .collect()
}

fn result(inbox: &Inbox) -> Option<(bool, u32, i32)> {
    inbox.try_iter().find_map(|m| match m {
        Down::ArenaResult {
            won,
            points,
            change,
            ..
        } => Some((won, points, change)),
        _ => None,
    })
}

#[test]
fn an_arena_match_is_called_fought_scored_and_left() {
    use net::{ArenaAct::*, ArenaState};
    let Some(mut world) = new_world() else { return };
    let solo = net::ArenaMode::Solo;
    let inboxes = qualify(&mut world, 3);
    let homes = [1, 2].map(|id| (world.hero(id).map, world.players[&id].cell()));
    edit(&mut world, 3, |hero| hero.level = rules::arena::LEVEL - 1);
    world.handle(3, Up::Arena(SignUp(solo)));
    assert_eq!(world.arena_state(3), ArenaState::Idle);

    world.player(1).hero.hp = 7;
    let now = world.now();
    let both = |world: &mut World, act: net::ArenaAct| {
        for id in [1, 2] {
            world.handle(id, Up::Arena(act));
        }
        world.tick_arena(now);
    };
    both(&mut world, SignUp(solo));
    let state = world.arena_state(1);
    assert!(matches!(
        state,
        ArenaState::Called {
            accepted: false,
            ..
        }
    ));
    both(&mut world, Accept);
    let ground = arena::map();
    assert_eq!([1, 2].map(|id| world.hero(id).map), [ground; 2]);
    assert_eq!(world.hero(1).hp, world.players[&1].stats().max_hp);

    // Another room's hero on the same map is neither seen nor hurt.
    let cell = world.players[&1].cell();
    world.put(3, ground, cell);
    assert!(!world.players[&1].heroes.contains(&3));
    assert!(!world.pk_allows(3, 1, now + rules::arena::READY_MS));

    // Only once they're ready, whatever their mode, and it's no crime.
    world.handle(1, Up::PkMode(PkMode::Peace));
    assert!(!world.pk_allows(1, 2, now));
    let fight = now + rules::arena::READY_MS + 1.0;
    assert!(world.pk_allows(1, 2, fight));
    world.take_blow(2, Target::Hero(1), 1, fight);
    assert!(!world.players[&1].infamy(fight).crime);
    world.take_blow(2, Target::Hero(1), 1_000_000, fight);
    assert!(world.players[&2].dead());
    assert_eq!(world.hero(1).pk_points, 0);

    world.tick_arena(fight);
    assert_eq!(result(&inboxes[0]), Some((true, 1516, 16)));
    assert_eq!(result(&inboxes[1]), Some((false, 1484, -16)));
    world.tick_arena(fight + rules::arena::OVER_MS);
    for (id, (map, cell)) in [1, 2].into_iter().zip(homes) {
        let p = &world.players[&id];
        assert!(!p.dead() && p.hero.map == map && far(p.cell(), cell) <= ARRIVAL);
        assert_eq!(world.arena_state(id), ArenaState::Idle);
    }
    assert_eq!(world.hero(1).hp, 7);

    // The day's end ranks them, and all of it is kept with the honor.
    world.tick_arena(now + 86_400_000.0);
    let mut kept = world.db.arena().unwrap();
    kept.sort_by_key(|(_, _, r)| r.last_rank);
    let [(_, name, best), (_, _, next)] = &kept[..] else {
        panic!("{kept:?}")
    };
    assert_eq!((name.as_str(), best.points), ("Fighter1", 1516));
    assert_eq!(best.honor, rules::arena::honor(solo, 1516));
    assert_eq!((next.last_rank, next.today_fights), (2, 0));
}

#[test]
fn who_leaves_or_never_answers_an_arena_call_loses() {
    let Some(mut world) = new_world() else { return };
    let inboxes = qualify(&mut world, 2);
    let call = |world: &mut World| {
        for id in [1, 2] {
            world.handle(id, Up::Arena(net::ArenaAct::SignUp(net::ArenaMode::Solo)));
        }
        let now = world.now();
        world.tick_arena(now);
        world.handle(1, Up::Arena(net::ArenaAct::Accept));
        now
    };
    let now = call(&mut world);
    world.tick_arena(now + rules::arena::CALL_MS - 1.0);
    assert_eq!(result(&inboxes[0]), None);
    world.tick_arena(now + rules::arena::CALL_MS);
    assert!(result(&inboxes[0]).unwrap().0);
    assert!(!result(&inboxes[1]).unwrap().0);
    assert_eq!(world.arena_state(1), net::ArenaState::Idle);

    // Out of the game in the middle of the fight.
    let now = call(&mut world);
    world.handle(2, Up::Arena(net::ArenaAct::Accept));
    world.tick_arena(now);
    assert!(world.players[&2].bout.is_some());
    world.left(2);
    world.tick_arena(now);
    assert!(result(&inboxes[0]).unwrap().0);
    world.tick_arena(now + rules::arena::OVER_MS);
    assert!(world.players[&1].bout.is_none());
    let _back = join(&mut world, 2, "Fighter2");
    assert_ne!(world.hero(2).map, arena::map());
    assert!(!world.players[&2].dead());
}

#[test]
fn arena_teams_fight_until_one_has_nobody_standing() {
    let Some(mut world) = new_world() else { return };
    let team = net::ArenaMode::Team;
    let inboxes = qualify(&mut world, 5);
    for (leader, member) in [(1, 2), (3, 4)] {
        for id in [leader, member] {
            world.player(id).team = Some(leader);
        }
    }
    for id in [2, 5] {
        world.handle(id, Up::Arena(net::ArenaAct::SignUp(team)));
        assert_eq!(
            world.arena_state(id),
            net::ArenaState::Idle,
            "{id} leads no team"
        );
    }
    // A team that changes is no longer the one that signed up.
    world.handle(1, Up::Arena(net::ArenaAct::SignUp(team)));
    assert!(matches!(
        world.arena_state(2),
        net::ArenaState::Waiting { .. }
    ));
    world.handle(2, Up::Team(net::TeamAction::Leave));
    assert_eq!(world.arena_state(1), net::ArenaState::Idle);
    world.player(2).team = Some(1);

    for id in [1, 3] {
        world.handle(id, Up::Arena(net::ArenaAct::SignUp(team)));
    }
    let now = world.now();
    world.tick_arena(now);
    for id in [1, 3] {
        world.handle(id, Up::Arena(net::ArenaAct::Accept));
    }
    world.tick_arena(now);
    world.handle(2, Up::Team(net::TeamAction::Leave));
    assert_eq!(
        world.players[&2].team,
        Some(1),
        "a team stays as it is in a match"
    );
    let fight = now + rules::arena::READY_MS + 1.0;
    assert!(world.pk_allows(1, 4, fight) && !world.pk_allows(1, 2, fight));

    world.take_blow(3, Target::Hero(1), 1_000_000, fight);
    world.tick_arena(fight);
    assert_eq!(result(&inboxes[0]), None, "one still stands");
    world.take_blow(4, Target::Hero(2), 1_000_000, fight);
    world.tick_arena(fight);
    for (inbox, won) in inboxes.iter().zip([true, true, false, false]) {
        assert_eq!(result(inbox).unwrap().0, won);
    }
    world.tick_arena(fight + rules::arena::OVER_MS);
    assert!((1..=4).all(|id| !world.players[&id].dead() && world.players[&id].bout.is_none()));
}
