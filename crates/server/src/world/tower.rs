//! The tower: each hero climbs it alone, in its own copy of a floor's room.

use super::*;

/// How long one lies before another has it up again.
const RISES_MS: f64 = 8_000.0;

fn keeper() -> &'static data::Npc {
    let mut npcs = data::get().npcs.iter();
    let keeper = npcs.find(|n| matches!(n.job, Some(Job::Tower)));
    keeper.expect("npcs.toml has a keeper of the tower")
}

/// Whether hero `id` is in the tower, `map` being its own room there.
fn inside(id: u32, map: MapId) -> bool {
    map.copy_of() == Some(id)
}

impl World {
    /// Takes hero `id` to the first floor it hasn't won, anew if it is there already.
    pub(super) fn climb(&mut self, id: u32) {
        let now = self.now();
        let p = &self.players[&id];
        let Some(floor) = data::get().tower.get(p.hero.tower.won as usize) else {
            return;
        };
        if p.hero.level < rules::tower::FROM_LEVEL || p.hero.tower.left == 0 || p.bout.is_some() {
            return;
        }
        let room = floor.map.copy_for(id);
        self.clear_room(room);
        let start = IVec2::from_array(floor.start);
        if self.map(room).is_none() {
            return;
        }
        self.hang_gates(room, floor);
        for foe in &floor.foes {
            let kind = &data::get().monsters[&foe.monster];
            let place = Spawn::once(room, IVec2::from_array(foe.at), foe.spread, kind);
            // One of a room that is gone, if any.
            let slot = (self.spawns.iter())
                .position(|s| s.once && s.amount == 0 && s.map.copy_of().is_some())
                .unwrap_or(self.spawns.len());
            self.set_spawn(slot, place);
            for _ in 0..foe.amount {
                self.add_monster(slot, now);
            }
        }
        let cell = self.open_cell(id, room, start, 0);
        self.send_to(id, room, cell.to_array());
        if floor.no_jump {
            self.no_jump.insert(room);
            self.players[&id].tell(Down::NoJump(true));
        }
    }

    /// The gate back to the city, behind who comes in, and the one up, behind the last fight.
    fn hang_gates(&mut self, room: MapId, floor: &data::tower::Floor) {
        let start = IVec2::from_array(floor.start);
        let ahead = floor
            .foes
            .first()
            .map_or(start, |f| IVec2::from_array(f.at));
        let back = self.open_way(room, start, start - ahead, 4);
        let gate = |at: IVec2, to, land| data::Exit {
            at: at.to_array(),
            to,
            land,
        };
        let out = keeper().place;
        let up = IVec2::from_array(floor.end);
        let gates = vec![gate(up, room, floor.start), gate(back, out.map, out.at)];
        self.exits.insert(room, gates);
    }

    /// The cell farthest from `from`, up to `most` steps and best that way, with open ground round it.
    fn open_way(&mut self, room: MapId, from: IVec2, way: IVec2, most: i32) -> IVec2 {
        let way = way.as_vec2().normalize_or_zero();
        let mut seen = vec![from];
        let mut best = from;
        let mut next = 0;
        while let Some(&at) = seen.get(next) {
            next += 1;
            for d in NEIGHBORS {
                let to = at + d;
                let far = (to - from).abs().max_element();
                if far > most || seen.contains(&to) || !self.can_step(room, at, to) {
                    continue;
                }
                seen.push(to);
                let rank = |c: IVec2| {
                    let off = c - from;
                    (off.abs().max_element(), off.as_vec2().dot(way))
                };
                let open = NEIGHBORS.iter().all(|&d| self.can_step(room, to, to + d));
                if open && rank(to) > rank(best) {
                    best = to;
                }
            }
        }
        best
    }

    /// Hero `id` stands in the gate up.
    pub(super) fn gate_up(&mut self, id: u32) {
        let p = &self.players[&id];
        let room = p.hero.map;
        if self.monsters.values().any(|m| m.map == room && m.hp > 0) {
            p.refuse("tower_sealed");
        } else if p.hero.tower.left == 0 {
            p.refuse("tower_tomorrow");
        } else {
            self.climb(id);
        }
    }

    /// Takes away everything in `room`, a hero's own.
    pub(super) fn clear_room(&mut self, room: MapId) {
        if room.copy_of().is_none() || self.maps.remove(&room).is_none() {
            return;
        }
        let its = self.monsters.iter().filter(|(_, m)| m.map == room);
        for id in its.map(|(&id, _)| id).collect::<Vec<u32>>() {
            self.remove_monster(id);
        }
        let its = self.npcs.values().filter(|n| n.map == room);
        for id in its.map(|n| n.id).collect::<Vec<u32>>() {
            self.take_npc(id);
        }
        for spawn in self.spawns.iter_mut().filter(|s| s.map == room) {
            spawn.amount = 0;
        }
        self.pending
            .retain(|(_, what)| !matches!(what, fight::Pending::Marked(m) if m.map == room));
        self.hall_stage.retain(|&(m, _), _| m != room);
        self.no_jump.remove(&room);
        self.exits.remove(&room);
    }

    /// A monster fell to hero `id` in its room: the last one wins the floor.
    pub(super) fn floor_thins(&mut self, id: u32) {
        let p = &self.players[&id];
        let room = p.hero.map;
        let floor = p.hero.tower.won + 1;
        if p.dead()
            || !inside(id, room)
            || p.hero.tower.left == 0
            || self.monsters.values().any(|m| m.map == room && m.hp > 0)
        {
            return;
        }
        self.no_jump.remove(&room);
        let at = self.now() as u64 / 1000;
        let p = self.player(id);
        let power = p.hero.tower.power();
        p.hero.tower.win();
        p.hero.tower_at = at;
        p.logs(log::info("floor_won")).with("floor", floor).send();
        p.refit();
        p.tell(Down::Tower(p.hero.tower));
        let stronger = p.hero.tower.power() > power;
        p.tell(Down::NoJump(false));
        if stronger {
            self.tell_near(id, Down::Rose(id));
        }
        self.refresh(id);
        let level = self.players[&id].hero.level;
        self.earn(
            id,
            rules::hunt::exp_of(level, rules::tower::Tower::pays(floor)),
        );
        Self::save_player(&mut self.db, self.players.get_mut(&id).unwrap());
    }

    /// The fallen `id` waits for another to have it up, and then rises where it lies.
    pub(super) fn waits_to_rise(&mut self, id: u32, now: f64) -> bool {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        let by = m.kind.raised_by.as_ref();
        if !by.is_some_and(|by| self.living_kind(map, by)) {
            return false;
        }
        if now - m.died >= RISES_MS {
            let cell = self.nearest_walkable(map, cell).unwrap_or(cell);
            let m = self.monster(id);
            (m.hp, m.home, m.fought) = (m.kind.life, cell, None);
            self.move_monster(id, cell, Gait::Born);
        }
        true
    }

    /// Whether one of its floor's warders keeps monster `id` from harm.
    pub(super) fn warded(&self, id: u32) -> bool {
        let m = &self.monsters[&id];
        let near = |w: &Monster| {
            w.map == m.map && w.hp > 0 && w.kind.ward.is_some_and(|r| far(w.cell, m.cell) <= r)
        };
        m.kind.ward.is_none() && m.map.copy_of().is_some() && self.monsters.values().any(near)
    }

    /// Where a hero saved on `map` comes back, if that was in the tower.
    pub(super) fn left_in_tower(map: MapId) -> Option<data::Place> {
        data::tower::is_room(map).then(|| keeper().place)
    }

    pub(super) fn show_highest(&mut self, id: u32, npc: u32) {
        let highest = self.db.highest().unwrap_or_else(|e| {
            log::error("load_failed", format!("{e:#}"))
                .with("what", "highest")
                .send();
            Vec::new()
        });
        self.npc_says(id, npc, npc::highest(highest));
    }

    /// A new day opens more floors.
    pub(super) fn tick_tower(&mut self, now: f64) {
        let day = npc::day(now);
        for id in self
            .heroes_where(|p| p.hero.level >= rules::tower::FROM_LEVEL && p.hero.tower.day < day)
        {
            let p = self.player(id);
            p.hero.tower.fill(day);
            p.dirty = true;
            p.tell(Down::Tower(p.hero.tower));
        }
    }
}
