//! The tower: each hero climbs it alone, in its own copy of a floor's room.

use super::*;

/// How far a floor's monsters stand from the middle of their hall.
const SPREAD: i32 = 4;

/// How long one of twins lies before the other has it up again.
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
        let number = p.hero.tower.won + 1;
        let room = floor.map.copy_for(id);
        self.clear_room(room);
        let start = IVec2::from_array(floor.start);
        if self.map(room).is_none() {
            return;
        }
        self.keeper_comes(room, start);
        for (kind, amount, at) in &floor.foes {
            let kind = &data::get().monsters[kind];
            let spread = if *amount == 1 { 0 } else { SPREAD };
            let place = Spawn::once(room, IVec2::from_array(*at), spread, kind);
            // One of a room that is gone, if any.
            let slot = (self.spawns.iter())
                .position(|s| s.once && s.amount == 0 && s.map.copy_of().is_some())
                .unwrap_or(self.spawns.len());
            self.set_spawn(slot, place);
            for _ in 0..*amount {
                self.add_monster(slot, now);
            }
        }
        let cell = self.open_cell(id, room, start, 0);
        if floor.no_jump {
            self.no_jump.insert(room);
        } else {
            self.no_jump.remove(&room);
        }
        self.send_to(id, room, cell.to_array());
        let key = if floor.no_jump {
            "tower_floor_no_jump"
        } else {
            "tower_floor"
        };
        let line = net::Line::new(key).with(net::Arg::Number(number));
        self.players[&id].tell(Down::Notice(line));
    }

    /// The keeper stands behind `at` in `room`, whether or not it was there before.
    fn keeper_comes(&mut self, room: MapId, at: IVec2) {
        let Some(cell) = self.nearest_walkable(room, at - IVec2::splat(3)) else {
            return;
        };
        let here = (self.npcs.values())
            .find(|n| n.map == room)
            .map(|npc| npc.id);
        if let Some(here) = here {
            self.take_npc(here);
        }
        let id = self.npcs.keys().max().map_or(1, |id| id + 1);
        let city = self.npcs.values().find(|n| n.key == keeper().key).cloned();
        if let Some(mut npc) = city {
            (npc.id, npc.map, npc.cell) = (id, room, cell);
            self.add_npc(npc);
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
        self.rim_stage.retain(|&(m, _), _| m != room);
        self.no_jump.remove(&room);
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
        p.refit();
        p.tell(Down::Tower(p.hero.tower));
        let stronger = p.hero.tower.power() > power;
        let line = match stronger {
            true => "tower_stronger",
            false => "tower_won",
        };
        p.tell(Down::Notice(
            net::Line::new(line).with(net::Arg::Number(floor)),
        ));
        let level = data::tower::level(floor);
        let exp = data::tower::exp(level);
        if stronger {
            self.tell_near(id, Down::Rose(id));
        }
        let cell = self.players[&id].cell();
        self.keeper_comes(room, cell);
        self.refresh(id);
        self.earn(id, u64::from(exp * rules::tower::Tower::pays(floor)));
        Self::save_player(&mut self.db, self.players.get_mut(&id).unwrap());
    }

    /// Another of the twins calls the fallen one, `id`.
    pub(super) fn twin_calls(&mut self, id: u32, now: f64) {
        let m = &self.monsters[&id];
        let stands = (self.monsters.iter())
            .find(|(_, t)| m.kind.twins && t.hp > 0 && t.map == m.map && t.kind.key == m.kind.key)
            .map(|(&t, _)| t);
        if let Some(twin) = stands {
            self.duty(twin).hushed = 0.0;
            self.say(twin, "twin_calls", 100, now);
        }
    }

    /// The fallen `id` waits for its twin to have it up, and then rises where it lies.
    pub(super) fn twin_waits(&mut self, id: u32, now: f64) -> bool {
        let m = &self.monsters[&id];
        let (map, cell) = (m.map, m.cell);
        if !m.kind.twins || !self.living_kind(map, &m.kind.key) {
            return false;
        }
        if now - m.died >= RISES_MS {
            let cell = self.nearest_walkable(map, cell).unwrap_or(cell);
            let m = self.monster(id);
            (m.hp, m.home, m.fought) = (m.life, cell, None);
            self.move_monster(id, cell, Gait::Born);
            self.duty(id).hushed = 0.0;
            self.say(id, "twin_rises", 100, now);
        }
        true
    }

    /// Takes hero `id` out to the city.
    pub(super) fn leave_tower(&mut self, id: u32) {
        if !inside(id, self.players[&id].hero.map) {
            return;
        }
        let out = keeper().place;
        let cell = self.open_cell(id, out.map, IVec2::from_array(out.at), ARRIVAL);
        self.send_to(id, out.map, cell.to_array());
    }

    /// Where a hero saved on `map` comes back, if that was in the tower.
    pub(super) fn left_in_tower(map: MapId) -> Option<data::Place> {
        data::tower::is_room(map).then(|| keeper().place)
    }

    pub(super) fn show_highest(&mut self, id: u32, npc: u32) {
        let highest = self.db.highest().unwrap_or_else(|e| {
            eprintln!("loading the tower's highest: {e:#}");
            Vec::new()
        });
        self.npc_says(id, npc, npc::highest(highest));
    }

    /// A new day opens more floors.
    pub(super) fn tick_tower(&mut self, now: f64) {
        let day = npc::day(now);
        for id in self.heroes_where(|p| {
            p.hero.level >= rules::tower::FROM_LEVEL && p.hero.tower.day < day
        }) {
            let p = self.player(id);
            p.hero.tower.fill(day);
            p.dirty = true;
            p.tell(Down::Tower(p.hero.tower));
        }
    }
}
