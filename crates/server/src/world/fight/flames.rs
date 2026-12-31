//! The fire taoist's flames: what her fire leaves on an enemy, burning, leaping from the dead to
//! the next, and eaten by her great spells.

use rules::skill::{BURN_MS, EATEN_SHARE, FLAME_BITES, FLAME_LEAP, FLAME_SHARE, LIT_SHARE};

use super::*;

/// The flames of hero `by` on one enemy.
pub(in crate::world) struct Fire {
    by: u32,
    on: Target,
    next: f64,
    /// One of each spell at most, so that no key can feed them alone.
    flames: Vec<Flame>,
}

struct Flame {
    spell: u32,
    /// What the spell would have done at once.
    worth: u32,
    left: u32,
}

impl World {
    /// Hero `by` sets `on` alight with `spell`, in place of the flame it left there before.
    pub(super) fn light(&mut self, by: u32, on: Target, spell: u32, worth: u32, now: f64) {
        if let Target::Hero(q) = on
            && now < self.players[&q].fight.clear_until
        {
            return;
        }
        let i = self.fire(by, on).unwrap_or_else(|| {
            self.fires.push(Fire {
                by,
                on,
                next: now + BURN_MS,
                flames: Vec::new(),
            });
            self.fires.len() - 1
        });
        let flames = &mut self.fires[i].flames;
        flames.retain(|f| f.spell != spell);
        flames.push(Flame {
            spell,
            worth,
            left: FLAME_BITES,
        });
        self.tell_flames(by, on);
    }

    fn fire(&self, by: u32, on: Target) -> Option<usize> {
        self.fires.iter().position(|f| f.by == by && f.on == on)
    }

    /// What hero `by`'s flames on `on` do when eaten.
    pub(super) fn eaten(&self, by: u32, on: Target) -> u32 {
        self.fire(by, on).map_or(0, |i| {
            let flames = self.fires[i].flames.iter();
            flames
                .map(|f| share_of(f.worth, f.left * EATEN_SHARE))
                .sum()
        })
    }

    pub(super) fn eat_flames(&mut self, by: u32, on: Target) {
        if let Some(i) = self.fire(by, on) {
            self.fires.swap_remove(i);
            self.tell_flames(by, on);
        }
    }

    /// Hero `id` burns no more.
    pub(super) fn put_out(&mut self, id: u32) {
        let on = Target::Hero(id);
        while let Some(i) = self.fires.iter().position(|f| f.on == on) {
            let f = self.fires.swap_remove(i);
            self.tell_flames(f.by, on);
        }
    }

    pub(super) fn burn(&mut self, now: f64) {
        let all: Vec<_> = self.fires.iter().map(|f| (f.by, f.on)).collect();
        for (by, on) in all {
            // The others stay, so that flames that spread join them.
            let Some(i) = self.fire(by, on) else {
                continue;
            };
            let mut f = self.fires.swap_remove(i);
            let count = f.flames.len();
            if self.alive(on) {
                if !self.hostile(by, on, now) {
                    f.flames.clear();
                } else if now >= f.next {
                    f.next += BURN_MS;
                    let bites = f.flames.iter().map(|f| share_of(f.worth, FLAME_SHARE));
                    let bite = bites.sum::<u32>().max(1);
                    match on {
                        Target::Hero(q) => {
                            self.hurt_hero(by, q, bite, false, false, now);
                        }
                        Target::Monster(m) if self.monsters[&m].kind.thief => {}
                        Target::Monster(m) => {
                            self.hurt_monster(by, m, bite, None, Harm::Blow, false);
                        }
                    }
                    for flame in &mut f.flames {
                        flame.left -= 1;
                    }
                }
            }
            if !self.alive(on) {
                self.spread(std::mem::take(&mut f.flames), by, on, now);
            }
            f.flames.retain(|f| f.left > 0);
            let left = f.flames.len();
            if left > 0 {
                self.fires.push(f);
            }
            if left < count {
                self.tell_flames(by, on);
            }
        }
    }

    /// The flames of one who died go to the nearest enemy.
    fn spread(&mut self, flames: Vec<Flame>, by: u32, dead: Target, now: f64) {
        let Some(from) = self.target_cell(dead).map(|c| c.as_vec2()) else {
            return;
        };
        if !self.alive(Target::Hero(by)) {
            return;
        }
        let near = self
            .hostiles(by, now)
            .filter(|&(t, ..)| t != dead)
            .map(|(t, _, at)| (t, (at - from).abs().max_element()))
            .filter(|&(_, far)| far <= FLAME_LEAP)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((next, _)) = near {
            for f in flames {
                self.light(by, next, f.spell, f.worth, now);
            }
        }
    }

    fn tell_flames(&self, by: u32, on: Target) {
        let count = self.fire(by, on).map_or(0, |i| self.fires[i].flames.len()) as u32;
        let told = Down::Flames { by, on, count };
        match on {
            Target::Hero(id) => self.tell_near(id, told),
            Target::Monster(id) => self.tell_monster_watchers(id, told),
        }
    }
}

pub(super) fn share_of(worth: u32, share: u32) -> u32 {
    (u64::from(worth) * u64::from(share) / 100) as u32
}

/// What a spell that lights a flame still does at once.
pub(super) fn lit(worth: u32) -> u32 {
    share_of(worth, LIT_SHARE)
}
