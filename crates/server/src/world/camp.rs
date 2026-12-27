//! Camps: monsters that fight, go home and return as one.

use super::*;

/// A camp's map and its name there.
pub(super) type Key = (MapId, String);

#[derive(Default)]
pub(super) struct Camp {
    pub members: Vec<u32>,
    roused: bool,
}

/// How long the slowest takes to join a fight.
const JOIN_MS: u32 = 500;

impl World {
    pub(super) fn camp_of(&self, id: u32) -> Option<Key> {
        let spawn = &self.spawns[self.monsters.get(&id)?.spawn];
        Some((spawn.map, spawn.camp.clone()?))
    }

    /// All go for whom one of them does. When no hero is left that any can follow, they go home
    /// and heal; the fallen return together, once the last has lain long enough and none fights.
    pub(super) fn camp_turn(&mut self, key: &Key, now: f64) {
        let Some(camp) = self.camps.get(key) else {
            return;
        };
        let roused = camp.roused;
        let (living, fallen): (Vec<u32>, Vec<u32>) = (camp.members.iter().copied())
            .partition(|id| self.monsters[id].hp > 0);
        let mut foes: Vec<u32> = (living.iter())
            .filter_map(|id| self.monsters[id].target)
            .collect();
        let fights = roused || !foes.is_empty();
        foes.sort_unstable();
        foes.dedup();
        foes.retain(|&hero| living.iter().any(|&id| self.keeps(id, hero, now)));
        if !foes.is_empty() {
            for id in living {
                let m = &self.monsters[&id];
                if m.target.is_some_and(|t| foes.contains(&t)) {
                    continue;
                }
                let cell = m.cell;
                let near = |hero: &u32| far(self.players[hero].cell(), cell);
                let foe = foes.iter().copied().min_by_key(near);
                let joins = now + f64::from(self.below(JOIN_MS));
                let m = self.monster(id);
                (m.target, m.returning) = (foe, false);
                m.next_step = m.next_step.max(joins);
            }
            self.camps.get_mut(key).unwrap().roused = true;
        } else if fights {
            for id in living {
                let m = self.monster(id);
                (m.target, m.noticed, m.fought) = (None, None, None);
                m.marks = fight::Marks::default();
                m.returning = m.cell != m.home;
                if m.hp < m.life {
                    m.hp = m.life;
                    let hp = m.hp;
                    self.tell_monster_watchers(id, Down::MonsterHealed { id, hp });
                }
            }
            self.camps.get_mut(key).unwrap().roused = false;
        } else if fallen.iter().all(|id| {
            let m = &self.monsters[id];
            now - m.died >= self.spawns[m.spawn].respawn_ms
        }) {
            for id in fallen {
                self.monster_rises(id, now);
            }
        }
    }

    /// Whether monster `id` can go on after `hero`: neither is too far from the other, nor the
    /// hero from the monster's home.
    pub(super) fn keeps(&self, id: u32, hero: u32, now: f64) -> bool {
        let m = &self.monsters[&id];
        self.players.get(&hero).is_some_and(|p| {
            p.hero.map == m.map
                && p.hurtable(now)
                && now >= p.fight.status.invisible_until
                && far(p.cell(), m.cell) <= KEEP_SIGHT
                && far(p.cell(), m.home) <= LEASH + m.kind.reach
        })
    }
}
