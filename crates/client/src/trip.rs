//! Pathfinding's mechanics (`CHero::AutoRunCrossMap`): takes the hero to a place picked in the
//! Pathfinding menu, map by map. Unlike the original's, a blow, a spell or a fall off the way
//! doesn't end it: from wherever that leaves the hero, it goes on.

use data::{MapId, Temper};
use glam::IVec2;

use crate::Game;
use crate::ui::path::{Goal, Spot, reachable};
use crate::world::World;

/// Near enough an NPC to talk.
const TALK: i32 = 3;
/// How many of a monster's packs, the nearest as the crow flies, a way is sought to.
const PACKS: usize = 8;
/// So near a pack a way must come for it to lead there.
const BESIDE: i32 = 12;
/// Standing still this long, it's stuck; orders are at least this far apart.
const STUCK_MS: f64 = 4000.0;
const ORDER_MS: f64 = 400.0;

pub(crate) struct Trip {
    goal: Goal,
    /// Where on this map it goes: the place itself, or the portal toward it.
    leg: Option<(data::MapId, IVec2)>,
    /// The cell it was last seen on, and since when.
    seen: (IVec2, f64),
    ordered: f64,
    pub since: f64,
}

impl Game {
    pub(crate) fn set_out(&mut self, goal: Goal, now: f64) {
        let refusal = if self.hero.dead() {
            Some("path_dead")
        } else if self.ui.booth_active() {
            Some("path_vending")
        } else {
            None
        };
        if let Some(line) = refusal {
            self.ui.refuse(line);
            return;
        }
        self.leave_be();
        self.spell = None;
        self.landing_action = None;
        self.pending_jump_mark = None;
        self.pending_booth = None;
        self.hero.halt();
        self.trip = Some(Trip {
            goal,
            leg: None,
            seen: (self.hero.cell, now),
            ordered: f64::NEG_INFINITY,
            since: now,
        });
    }

    /// The player takes over.
    pub(crate) fn end_trip(&mut self) {
        if self.trip.take().is_some() {
            self.hero.halt();
        }
    }

    pub(crate) fn go_on(&mut self, now: f64) {
        let after = self.target.is_some()
            || self.foe.is_some()
            || self.pickup.is_some()
            || self.pending_booth.is_some();
        if after || self.hero.dead() || self.ui.booth_active() {
            self.trip = None;
        }
        if let Some(mut trip) = self.trip.take()
            && self.stride(&mut trip, now)
        {
            self.trip = Some(trip);
        }
        let goal = self.trip.as_ref().map(|t| &t.goal);
        self.ui.know_way(self.world.id, goal);
    }

    /// Keeps the hero on its way; false once the trip is over.
    fn stride(&mut self, trip: &mut Trip, now: f64) -> bool {
        let here = self.world.id;
        let cell = self.hero.cell;
        let held = self.status.stunned(now) || self.spell.is_some();
        if held || cell != trip.seen.0 {
            trip.seen = (cell, now);
        } else if now - trip.seen.1 > STUCK_MS {
            self.hero.halt();
            self.ui.refuse("path_stuck");
            return false;
        }
        if here == trip.goal.map && trip.goal.spot == Spot::Map {
            self.arrived(now);
            return false;
        }
        if held || self.hero.busy() || now - trip.ordered < ORDER_MS {
            return true;
        }
        let (end, way) = match trip.leg {
            Some((map, end)) if map == here && (here == trip.goal.map || cell != end) => {
                (end, None)
            }
            _ => {
                let Some(way) = leg(&self.world, cell, &trip.goal) else {
                    self.ui.refuse("path_lost");
                    return false;
                };
                let end = way.last().copied().unwrap_or(cell);
                trip.leg = Some((here, end));
                (end, Some(way))
            }
        };
        if here == trip.goal.map && (cell - end).abs().max_element() <= 1 {
            self.arrived(now);
            match trip.goal.spot {
                Spot::Npc(key) => self.talk_to(key, now),
                Spot::Ground(key) => {
                    let packs = data::get().ground(here, key).into_iter();
                    let packs = packs.map(|s| IVec2::from(s.at));
                    if let Some(pack) = packs.min_by_key(|&p| (p - cell).length_squared()) {
                        self.hero.turn_to(self.world.cell_to_world(pack));
                    }
                }
                Spot::Map => {}
            }
            return false;
        }
        trip.ordered = now;
        let way =
            way.unwrap_or_else(|| self.world.way(false, cell, &[end], 0, &watched(here)));
        // A steed gallops; on foot, jumping is the fastest.
        if self.hero.mounted {
            self.hero.run_along(self.world.ride(self.hero.pos, &way));
        } else {
            self.hero.hop_along(way);
        }
        true
    }

    fn arrived(&mut self, now: f64) {
        self.hit_fx.push((None, ARRIVED.into(), now));
    }

    fn talk_to(&mut self, key: &str, now: f64) {
        let at = data::get().npc(key).map(|n| IVec2::from(n.place.at));
        if let Some(npc) = self.online.npcs.iter_mut().find(|n| Some(n.cell) == at) {
            npc.greet(now, self.hero.pos);
            let id = npc.id;
            self.send_synced(net::Up::NpcTalk(id));
        }
    }
}

/// What the original shows on a hero underway and as it arrives (`3DEffect.ini`).
pub(crate) const UNDERWAY: &str = "autorun";
pub(crate) const ARRIVED: &str = "autorun_end";

/// The packs on `map` that would go for a hero passing by, and from how far.
fn watched(map: MapId) -> Vec<(IVec2, i32)> {
    let data = data::get();
    let packs = data.spawns.iter().filter(|s| s.map == map);
    packs
        .filter_map(|s| {
            let m = &data.monsters[&s.monster];
            let lets_be = m.guard || m.thief || matches!(m.temper, Temper::Meek | Temper::Wary);
            // The 4 more are how much farther a jump is heard.
            (!lets_be).then(|| (s.at.into(), m.sight + s.spread + 4))
        })
        .collect()
}

/// The way over `world`'s map from `cell` toward `goal`; none if there isn't one.
fn leg(world: &World, cell: IVec2, goal: &Goal) -> Option<Vec<IVec2>> {
    let here = world.id;
    let (goals, range): (Vec<IVec2>, i32) = if here != goal.map {
        let next = reachable(here).into_iter().find(|w| w.0 == goal.map)?.1;
        let doors = world.portals.iter().filter(|p| p.dest_map == next);
        let doors: Vec<IVec2> = doors.map(|p| p.cell).collect();
        let beside = |c: IVec2| doors.iter().any(|&d| (d - c).abs().max_element() <= 1);
        if beside(cell) {
            // Just out of a door, only stepping away and back takes the hero in (`World::portal`).
            let ring = (0..25).map(|i| cell + IVec2::new(i % 5 - 2, i / 5 - 2));
            let away = ring.filter(|&c| world.walkable(c) && !beside(c)).collect();
            (away, 0)
        } else {
            (doors, 1)
        }
    } else {
        match goal.spot {
            Spot::Npc(key) => (vec![data::get().npc(key)?.place.at.into()], TALK),
            Spot::Ground(key) => {
                let packs = data::get().ground(here, key);
                let mut packs: Vec<IVec2> = packs.iter().map(|s| s.at.into()).collect();
                packs.sort_by_key(|&p| (p - cell).length_squared());
                packs.truncate(PACKS);
                (packs, BESIDE)
            }
            Spot::Map => return None,
        }
    };
    let mut way = world.way(false, cell, &goals, range, &watched(here));
    let end = way.last().copied().unwrap_or(cell);
    let near = |c: IVec2, range| goals.iter().any(|&g| (g - c).abs().max_element() <= range);
    if !near(end, range) {
        return None;
    }
    if here == goal.map
        && let Spot::Ground(key) = goal.spot
    {
        let packs = data::get().ground(here, key);
        let rim = data::get().monsters[key].rim();
        let packs: Vec<IVec2> = packs.iter().map(|s| s.at.into()).collect();
        let seen = |c: IVec2| packs.iter().any(|&p| (p - c).abs().max_element() <= rim);
        // Who is already there and asks again walks on, up to them.
        if let Some(stop) = way.iter().position(|&c| seen(c)).filter(|&i| i > 0) {
            way.truncate(stop);
        }
    }
    Some(way)
}

#[test]
fn every_place_in_the_menu_has_a_way_from_every_door() {
    let root = tq::pack_dir();
    if !root.exists() {
        return;
    }
    let vfs = tq::Vfs::pack(&root).unwrap();
    let twin = data::MapId::by_key("twin_city").unwrap();
    let mut maps = vec![twin];
    maps.extend(reachable(twin).into_iter().map(|w| w.0));
    std::thread::scope(|s| {
        for &map in &maps {
            let (vfs, maps) = (&vfs, &maps);
            s.spawn(move || {
                let world = World::load(vfs, map).unwrap();
                let doors = maps.iter().flat_map(|m| &m.get().exits);
                for door in doors.filter(|e| e.to == map) {
                    let from = world.nearest_walkable(door.land.into());
                    for goal in crate::ui::path::places(map) {
                        let started = std::time::Instant::now();
                        let on = |from| {
                            leg(&world, from, &goal)
                                .unwrap_or_else(|| panic!("{map}: no way from {from} to {goal:?}"))
                        };
                        let mut way = on(from);
                        println!("{map} {from} {goal:?} {:?}", started.elapsed());
                        if goal.map != map {
                            let through = |way: &[IVec2]| {
                                let mut last = way.iter().rev().copied().chain([from]);
                                let to = last.next().unwrap();
                                world.portal(last.next()?, to).map(|p| p.dest_map)
                            };
                            // Stood in that door, it first steps out of it.
                            if through(&way).is_none() {
                                way.extend(on(*way.last().unwrap()));
                            }
                            let through = through(&way);
                            assert_eq!(through, Some(goal.map), "{map}: {from}");
                        }
                        // It goes through no portal but the one it's for.
                        let mut at = from;
                        for &cell in &way {
                            let portal = world.portal(at, cell);
                            assert!(
                                portal.is_none_or(|p| p.dest_map == goal.map),
                                "{map}: {goal:?}"
                            );
                            at = cell;
                        }
                    }
                }
            });
        }
    });
}
