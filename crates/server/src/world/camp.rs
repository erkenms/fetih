//! Camps: monsters that fight, go home and return as one.

use super::*;

/// A camp's map and its name there.
pub(super) type Key = (MapId, String);

#[derive(Default)]
pub(super) struct Camp {
    pub members: Vec<u32>,
    /// The heroes it fights: who hit it, and whom any of it went for.
    pub foes: IdSet,
}

/// How long the slowest takes to join a fight.
const JOIN_MS: u32 = 500;

impl World {
    pub(super) fn camp_of(&self, id: u32) -> Option<Key> {
        let spawn = &self.spawns[self.monsters.get(&id)?.spawn];
        Some((spawn.map, spawn.camp.clone()?))
    }

    /// The camp's middle, and how far from it all of it follow: so far past its rim.
    pub(super) fn camp_yard(&self, key: &Key) -> (IVec2, i32) {
        let homes = self.camps[key]
            .members
            .iter()
            .map(|id| self.monsters[id].home);
        let (min, max) = homes.fold((IVec2::MAX, IVec2::MIN), |(min, max), home| {
            (min.min(home), max.max(home))
        });
        let middle = (min + max) / 2;
        (middle, (max - middle).max_element() + LEASH)
    }

    /// All fight whoever fights one of them. When no foe is left near enough they turn on a hero
    /// they see, or go home and heal. The fallen return together, once the last has lain long
    /// enough and none fights.
    pub(super) fn camp_turn(&mut self, key: &Key, now: f64) {
        let Some(camp) = self.camps.get(key) else {
            return;
        };
        let (living, fallen): (Vec<u32>, Vec<u32>) =
            (camp.members.iter().copied()).partition(|id| self.monsters[id].hp > 0);
        let targets = living.iter().filter_map(|id| self.monsters[id].target);
        let mut foes: IdSet = camp.foes.iter().copied().chain(targets).collect();
        let fights = !foes.is_empty();
        let yard = self.camp_yard(key);
        foes.retain(|&hero| self.follows(hero, key.0, yard, now));
        if fights && foes.is_empty() {
            for id in &living {
                let m = &self.monsters[id];
                let near = self.player_blocks.near(key.0, m.cell, m.kind.sight);
                foes.extend(near.map(|(hero, _)| hero));
            }
            foes.retain(|&hero| self.follows(hero, key.0, yard, now));
        }
        if living.is_empty() {
            foes.clear();
        }
        self.camps.get_mut(key).unwrap().foes.clone_from(&foes);
        if !foes.is_empty() {
            for id in living {
                let m = &self.monsters[&id];
                if m.target.is_some_and(|t| foes.contains(&t)) {
                    continue;
                }
                let cell = m.cell;
                let near = |hero: &u32| (far(self.players[hero].cell(), cell), *hero);
                let foe = foes.iter().copied().min_by_key(near);
                let joins = now + f64::from(self.below(JOIN_MS));
                let m = self.monster(id);
                (m.target, m.returning) = (foe, false);
                m.next_step = m.next_step.max(joins);
            }
        } else if fights {
            for id in living {
                let m = self.monster(id);
                (m.target, m.noticed, m.fought) = (None, None, None);
                m.marks = fight::Marks::default();
                m.returning = m.cell != m.home;
                m.foes.clear();
                m.struck.clear();
                self.shrinks(id);
                let m = self.monster(id);
                if m.hp < m.life {
                    m.hp = m.life;
                    let hp = m.hp;
                    self.tell_monster_watchers(id, Down::MonsterHealed { id, hp });
                }
            }
        } else if fallen.iter().all(|id| {
            let m = &self.monsters[id];
            now - m.died >= self.spawns[m.spawn].respawn_ms
        }) {
            for id in fallen {
                self.monster_rises(id, now);
            }
        }
    }

    /// Whether monsters of `map` that keep within `leash` of `home` can go on after `hero`.
    pub(super) fn follows(
        &self,
        hero: u32,
        map: MapId,
        (home, leash): (IVec2, i32),
        now: f64,
    ) -> bool {
        self.players.get(&hero).is_some_and(|p| {
            p.hero.map == map
                && p.hurtable(now)
                && now >= p.fight.status.invisible_until
                && far(p.cell(), home) <= leash
        })
    }
}
