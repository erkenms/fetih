//! The fire taoist's flames: what her fire leaves on an enemy, burning, leaping from the dead to
//! the next, and eaten by her great spells.

use rules::skill::{BURN_MS, FLAME_BITES, FLAME_LEAP, FLAME_SHARE, FLAMES, LIT_SHARE};

use super::*;

pub(in crate::world) struct Fire {
    by: u32,
    on: Target,
    count: u32,
    /// What the strongest spell that lit it would do at once.
    worth: u32,
    next: f64,
    left: u32,
}

impl World {
    /// Hero `by` lights `count` more flames on `on`, and all of hers there burn anew.
    pub(super) fn light(&mut self, by: u32, on: Target, count: u32, worth: u32, now: f64) {
        let own = self.fires.iter_mut().find(|f| f.by == by && f.on == on);
        if let Some(f) = own {
            f.count = (f.count + count).min(FLAMES);
            f.worth = f.worth.max(worth);
            f.left = FLAME_BITES;
        } else {
            self.fires.push(Fire {
                by,
                on,
                count: count.min(FLAMES),
                worth,
                next: now + BURN_MS,
                left: FLAME_BITES,
            });
        }
        self.tell_flames(on);
    }

    /// Takes hero `by`'s flames off `on`: what they do at once.
    pub(super) fn eat_flames(&mut self, by: u32, on: Target) -> u32 {
        let own = self.fires.iter().position(|f| f.by == by && f.on == on);
        let Some(i) = own else { return 0 };
        let f = self.fires.swap_remove(i);
        self.tell_flames(on);
        share_of(f.worth, f.count * rules::skill::EATEN_SHARE)
    }

    /// Hero `id` burns no more.
    pub(super) fn put_out(&mut self, id: u32) {
        let had = self.fires.len();
        self.fires.retain(|f| f.on != Target::Hero(id));
        if self.fires.len() < had {
            self.tell_flames(Target::Hero(id));
        }
    }

    pub(super) fn burn(&mut self, now: f64) {
        let all: Vec<_> = self.fires.iter().map(|f| (f.by, f.on)).collect();
        for (by, on) in all {
            // The others stay, so that flames that spread join them.
            let Some(i) = self.fires.iter().position(|f| f.by == by && f.on == on) else {
                continue;
            };
            let mut f = self.fires.swap_remove(i);
            if self.alive(f.on) {
                if !self.hostile(f.by, f.on, now) {
                    self.tell_flames(f.on);
                    continue;
                }
                if now >= f.next {
                    f.next += BURN_MS;
                    f.left -= 1;
                    let bite = share_of(f.worth, f.count * FLAME_SHARE).max(1);
                    match f.on {
                        Target::Hero(q) => {
                            self.hurt_hero(f.by, q, bite, false, now);
                        }
                        Target::Monster(m) => {
                            self.hurt_monster(f.by, m, bite, None, false, false);
                        }
                    }
                }
            }
            if !self.alive(f.on) {
                self.spread(f, now);
            } else if f.left == 0 {
                self.tell_flames(f.on);
            } else {
                self.fires.push(f);
            }
        }
    }

    /// The flames of one who died go to the nearest enemy.
    fn spread(&mut self, f: Fire, now: f64) {
        let Some(from) = self.target_cell(f.on).map(|c| c.as_vec2()) else {
            return;
        };
        if !self.alive(Target::Hero(f.by)) {
            return;
        }
        let near = self
            .hostiles(f.by, now)
            .filter(|&(t, ..)| t != f.on)
            .map(|(t, _, at)| (t, (at - from).abs().max_element()))
            .filter(|&(_, far)| far <= FLAME_LEAP)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((next, _)) = near {
            self.light(f.by, next, f.count, f.worth, now);
        }
    }

    fn tell_flames(&self, on: Target) {
        let most = self.fires.iter().filter(|f| f.on == on);
        let count = most.map(|f| f.count).max().unwrap_or(0);
        let told = Down::Flames { on, count };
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
