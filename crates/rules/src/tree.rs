//! The passive tree (`data/tree.toml`): what a hero took of it, what that costs and gives.
//! A hero holds its class's start and takes a node next to one it holds, a point a rank; a
//! class's skills are for that class alone, and Fire's and Water's for that path's taoists. A
//! gate (a weapon's mastery) leads on only at its last rank. What it took stays, until its
//! class's master makes it forget all.

use std::collections::{BTreeMap, VecDeque};

use data::{Gift, Item, NodeKind};
use serde::{Deserialize, Serialize};

fn tree() -> &'static data::Tree {
    &data::get().tree
}

/// The points a hero of `profession` and `level` has in all: its levels', and its promotions'.
pub fn points(profession: u8, level: u32) -> u32 {
    let t = tree();
    let past = level.saturating_sub(1);
    let levels = t.first + past + past / 4;
    levels + data::get().promotions.points * u32::from(profession % 10)
}

pub fn class_of(profession: u8) -> &'static str {
    &data::get().class(profession).key
}

/// Whether `node` is for a hero of `profession`.
pub fn open_to(profession: u8, node: usize) -> bool {
    let n = &tree().nodes[node];
    data::get().meets(profession, n.owner)
        && !n
            .until
            .iter()
            .any(|&until| data::get().meets(profession, until))
}

/// The ranks a hero took, by node key; never its start.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Tree(pub BTreeMap<String, u8>);

impl Tree {
    pub fn rank(&self, node: usize) -> u8 {
        self.0.get(&tree().nodes[node].key).copied().unwrap_or(0)
    }

    pub fn spent(&self) -> u32 {
        self.0.values().map(|&r| u32::from(r)).sum()
    }

    /// The points a hero of `profession` and `level` has yet to spend.
    pub fn left(&self, profession: u8, level: u32) -> u32 {
        points(profession, level).saturating_sub(self.spent())
    }

    /// Whether a hero of `profession` holds `node`.
    pub fn holds(&self, profession: u8, node: usize) -> bool {
        self.rank(node) > 0
            || matches!(&tree().nodes[node].kind, NodeKind::Start(key) if key == class_of(profession))
    }

    /// Whether it holds `node` and the way goes on past it: a gate's only at its last rank.
    pub fn passes(&self, profession: u8, node: usize) -> bool {
        let n = &tree().nodes[node];
        self.holds(profession, node) && (!n.gate || self.rank(node) == n.ranks)
    }

    /// Whether `node` is open to it and next to one it passes.
    pub fn reaches(&self, profession: u8, node: usize) -> bool {
        open_to(profession, node)
            && tree().nodes[node]
                .links
                .iter()
                .any(|&l| self.passes(profession, l))
    }

    pub fn can_raise(&self, profession: u8, level: u32, node: usize) -> bool {
        let n = &tree().nodes[node];
        !matches!(n.kind, NodeKind::Start(_))
            && self.left(profession, level) > 0
            && self.rank(node) < n.ranks
            && (self.rank(node) > 0 || self.reaches(profession, node))
    }

    pub fn raise(&mut self, profession: u8, level: u32, node: usize) -> bool {
        let ok = self.can_raise(profession, level, node);
        if ok {
            *self.0.entry(tree().nodes[node].key.clone()).or_default() += 1;
        }
        ok
    }

    /// Whether it may become `to`: more of the same, all of it joined to the start and paid for.
    pub fn grows(&self, to: &Tree, profession: u8, level: u32) -> bool {
        let keeps = |(key, rank): (&String, &u8)| to.0.get(key).is_some_and(|r| r >= rank);
        to != self
            && self.0.iter().all(keeps)
            && to.spent() <= points(profession, level)
            && to.rooted(profession) == *to
    }

    pub fn lower(&mut self, profession: u8, node: usize) -> bool {
        let key = &tree().nodes[node].key;
        let rank = self.rank(node);
        if rank == 0 {
            return false;
        }
        let mut rest = self.clone();
        if rank == 1 {
            rest.0.remove(key);
        } else {
            rest.0.insert(key.clone(), rank - 1);
        }
        if rest.rooted(profession) != rest {
            return false;
        }
        *self = rest;
        true
    }

    /// The cheapest ranks to take, in order, for one more rank of `node`: the nodes on the
    /// way to it, a gate to its last rank. None if no way leads there.
    pub fn path_to(&self, profession: u8, node: usize) -> Option<Vec<usize>> {
        let t = tree();
        let n = &t.nodes[node];
        if matches!(n.kind, NodeKind::Start(_))
            || self.rank(node) >= n.ranks
            || !open_to(profession, node)
        {
            return None;
        }
        if self.rank(node) > 0 || self.reaches(profession, node) {
            return Some(vec![node]);
        }
        // What passing a node costs: the ranks it still needs.
        let toll = |i: usize| -> Option<u32> {
            let m = &t.nodes[i];
            if matches!(m.kind, NodeKind::Start(_)) || !open_to(profession, i) {
                return None;
            }
            let need = if m.gate { m.ranks } else { 1 };
            Some(u32::from(need.saturating_sub(self.rank(i))))
        };
        let mut cost = vec![u32::MAX; t.nodes.len()];
        let mut from = vec![usize::MAX; t.nodes.len()];
        let mut queue = std::collections::BinaryHeap::new();
        for (i, cost) in cost.iter_mut().enumerate() {
            if self.passes(profession, i) {
                *cost = 0;
                queue.push(std::cmp::Reverse((0, i)));
            }
        }
        while let Some(std::cmp::Reverse((c, at))) = queue.pop() {
            if c > cost[at] || at == node {
                continue;
            }
            for &l in &t.nodes[at].links {
                let Some(toll) = (if l == node { Some(1) } else { toll(l) }) else {
                    continue;
                };
                if c + toll < cost[l] {
                    (cost[l], from[l]) = (c + toll, at);
                    queue.push(std::cmp::Reverse((c + toll, l)));
                }
            }
        }
        if cost[node] == u32::MAX {
            return None;
        }
        let mut way = vec![node];
        let mut at = from[node];
        while !self.passes(profession, at) {
            way.push(at);
            at = from[at];
        }
        way.reverse();
        let last = way.len() - 1;
        let steps = way
            .iter()
            .enumerate()
            .flat_map(|(k, &i)| {
                let m = &t.nodes[i];
                let need = match (k == last, m.gate) {
                    (false, true) => m.ranks - self.rank(i),
                    _ => 1,
                };
                std::iter::repeat_n(i, usize::from(need))
            })
            .collect();
        Some(steps)
    }

    /// What of it still stands for a hero of `profession` and `level` by the tree as it is now: a node gone
    /// from the data, ranks past a node's last, and what no longer joins the start drop; all
    /// of it if it costs more than there are points.
    pub fn joined(&self, profession: u8, level: u32) -> Tree {
        let kept = self.rooted(profession);
        if kept.spent() > points(profession, level) {
            Tree::default()
        } else {
            kept
        }
    }

    /// Whether a hero of `profession` still knows skill `kind` now that its tree is this and not
    /// `had`.
    pub fn keeps(&self, had: &Tree, profession: u8, kind: u32) -> bool {
        (0..tree().nodes.len())
            .find(|&i| skill_of(i) == Some(kind))
            .is_none_or(|i| open_to(profession, i) && had.rank(i) <= self.rank(i))
    }

    /// What of it is open to `profession` and joins its start.
    fn rooted(&self, profession: u8) -> Tree {
        let t = tree();
        let start = t.start(class_of(profession));
        let mut seen = vec![false; t.nodes.len()];
        seen[start] = true;
        let mut queue = VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            let n = &t.nodes[at];
            if n.gate && self.rank(at) < n.ranks {
                continue;
            }
            for &l in &n.links {
                if !seen[l] && self.rank(l) > 0 && open_to(profession, l) {
                    seen[l] = true;
                    queue.push_back(l);
                }
            }
        }
        Tree(
            self.0
                .iter()
                .filter_map(|(key, &rank)| {
                    let i = t.index(key).filter(|&i| seen[i] && i != start)?;
                    Some((key.clone(), rank.min(t.nodes[i].ranks)))
                })
                .collect(),
        )
    }

    /// What it gives a hero wearing `worn`.
    pub fn gifts<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> Gifts {
        let mut speed = 0;
        let mut stack = [""; crate::gear::WORN_SLOTS];
        let mut len = 0;
        let mut extra = Vec::new();
        for item in worn {
            speed = speed.max(item.speed);
            let kind = item.kind_key.as_str();
            if len < stack.len() {
                stack[len] = kind;
                len += 1;
            } else {
                extra.push(kind);
            }
        }
        let t = tree();
        let mut gifts = Gifts::default();
        for (key, &rank) in &self.0 {
            let Some(node) = t.index(key).map(|i| &t.nodes[i]) else {
                continue;
            };
            if node.weapons.is_empty()
                || node.weapons.iter().any(|w| {
                    let w = w.as_str();
                    stack[..len].contains(&w) || extra.contains(&w)
                })
            {
                for &(gift, value) in &node.give {
                    gifts[gift] += value * i32::from(rank);
                }
            }
        }
        // Nodes give tenths, a hero has whole ones.
        gifts.0 = gifts.0.map(|tenths| tenths / 10);
        gifts[Gift::AttackSpeed] += speed as i32;
        gifts
    }

    /// The skills it teaches, by magic type, at their levels.
    pub fn skills(&self) -> impl Iterator<Item = (u32, usize)> + '_ {
        self.0
            .iter()
            .filter_map(|(key, &rank)| match tree().nodes[tree().index(key)?].kind {
                NodeKind::Skill(kind) => Some((kind, usize::from(rank) - 1)),
                _ => None,
            })
    }
}

/// What a hero is given of each gift.
#[derive(Clone, Debug, PartialEq)]
pub struct Gifts([i32; Gift::COUNT]);

impl Default for Gifts {
    fn default() -> Self {
        Self([0; Gift::COUNT])
    }
}

impl std::ops::Index<Gift> for Gifts {
    type Output = i32;

    fn index(&self, gift: Gift) -> &i32 {
        &self.0[gift as usize]
    }
}

impl std::ops::IndexMut<Gift> for Gifts {
    fn index_mut(&mut self, gift: Gift) -> &mut i32 {
        &mut self.0[gift as usize]
    }
}

impl Gifts {
    /// What they make of the gap between a hero's blows: a share of it.
    pub fn swing_scale(&self) -> f64 {
        100.0 / f64::from(100 + self[Gift::AttackSpeed].clamp(-50, 100))
    }

    /// What they make of a hero's walking and running speed: a share of it.
    pub fn pace(&self) -> f64 {
        f64::from(100 + self[Gift::MoveSpeed].clamp(-50, 100)) / 100.0
    }

    /// The cells more a hero reaches with a blow or a shot.
    pub fn reach(&self) -> i32 {
        self[Gift::Range].clamp(0, 6)
    }

    /// What they make of how long a hero's buffs last: a share of it.
    pub fn buff_scale(&self) -> f64 {
        f64::from(100 + self[Gift::BuffDuration].clamp(-50, 200)) / 100.0
    }
}

/// The skills a node teaches, by magic type: its own, if it is a skill.
pub fn skill_of(node: usize) -> Option<u32> {
    match tree().nodes[node].kind {
        NodeKind::Skill(kind) => Some(kind),
        _ => None,
    }
}

/// The skills a hero of `profession` can learn, by magic type: a taoist's path's first, then the
/// nearest to the start.
pub fn class_skills(profession: u8) -> Vec<u32> {
    let t = tree();
    let start = t.start(class_of(profession));
    let mut hops = vec![usize::MAX; t.nodes.len()];
    hops[start] = 0;
    let mut queue = VecDeque::from([start]);
    while let Some(at) = queue.pop_front() {
        for &l in &t.nodes[at].links {
            if hops[l] == usize::MAX && open_to(profession, l) {
                hops[l] = hops[at] + 1;
                queue.push_back(l);
            }
        }
    }
    let mut own: Vec<usize> = (0..t.nodes.len())
        .filter(|&i| hops[i] != usize::MAX && skill_of(i).is_some())
        .collect();
    let path = |i: usize| !t.nodes[i].owner.is_multiple_of(10);
    own.sort_by_key(|&i| (!path(i), hops[i]));
    own.into_iter().filter_map(skill_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NINJA: u8 = 50;
    const TOP: u32 = 140;

    fn at(key: &str) -> usize {
        tree().index(key).unwrap()
    }

    #[test]
    fn a_node_is_taken_next_to_one_held_and_given_back_from_the_edge() {
        let mut t = Tree::default();
        assert!(!t.raise(NINJA, TOP, at("shadow_step")));
        assert!(t.raise(NINJA, TOP, at("twofold_blades")));
        assert!(t.raise(NINJA, TOP, at("shadow_step")));
        assert!(t.raise(NINJA, TOP, at("shadow_step")));
        assert_eq!((t.rank(at("shadow_step")), t.spent()), (2, 3));
        // Giving back the way in would strand what's past it.
        assert!(!t.lower(NINJA, at("twofold_blades")));
        assert!(t.lower(NINJA, at("shadow_step")));
        assert!(t.lower(NINJA, at("shadow_step")));
        assert!(t.lower(NINJA, at("twofold_blades")));
        assert_eq!(t.spent(), 0);
    }

    #[test]
    fn a_class_alone_learns_its_skills_and_a_taoist_its_paths() {
        let (fire, water, warrior) = (142, 132, 20);
        let mut t = Tree::default();
        t.0.insert("thunder".into(), 1);
        t.0.insert("pervade".into(), 1);
        t.0.insert("invisibility".into(), 1);
        let [flame, current] = ["fire_heart", "water_heart"].map(at);
        assert!(!t.can_raise(101, TOP, flame) && !t.can_raise(101, TOP, current));
        assert!(t.can_raise(fire, TOP, flame) && !t.can_raise(fire, TOP, current));
        assert!(t.can_raise(water, TOP, current) && !t.can_raise(water, TOP, flame));
        assert_eq!(t.path_to(water, at("volcano")), None);
        // What another class holds of it is not kept.
        assert_eq!(t.joined(warrior, TOP), Tree::default());
        // No skill is on the ground all share.
        for n in &tree().nodes {
            assert!(
                n.owner != 0 || !matches!(n.kind, NodeKind::Skill(_)),
                "{}",
                n.key
            );
        }
        let kind = |key: &str| data::get().skills[key].kind;
        let (of_fire, of_water) = (class_skills(145), class_skills(135));
        assert!(of_fire.contains(&kind("volcano")) && !of_fire.contains(&kind("cure")));
        assert!(of_water.contains(&kind("cure")) && !of_water.contains(&kind("volcano")));
        assert!(!class_skills(100).contains(&kind("cure")));
        // Both paths leave Pervade behind and keeps what stood past it.
        assert!(class_skills(100).contains(&kind("pervade")));
        assert!(!of_fire.contains(&kind("pervade")) && !of_water.contains(&kind("pervade")));
        t.0.insert("fire_heart".into(), 1);
        let kept = t.joined(fire, TOP);
        assert_eq!((kept.spent(), kept.rank(flame)), (2, 1));
    }

    #[test]
    fn a_ninja_can_walk_to_the_warriors_passives_and_none_can_take_it_all() {
        let t = Tree::default();
        let steps = t.path_to(NINJA, at("warrior_mastery_w")).unwrap();
        assert!(steps.len() < 40, "{}", steps.len());
        let shared = tree().nodes.iter().filter(|n| n.owner == 0);
        let whole: u32 = shared.map(|n| u32::from(n.ranks)).sum();
        assert_eq!(points(55, TOP), 200);
        assert!(whole > 4 * points(55, TOP));
    }

    #[test]
    fn skills_come_at_their_rank_and_passives_only_with_their_weapon() {
        let data = data::get();
        let mut t = Tree::default();
        t.0.insert("twofold_blades".into(), 2);
        t.0.insert("ninja_mastery_e".into(), 1);
        assert_eq!(
            t.skills().collect::<Vec<_>>(),
            [(data.skills["twofold_blades"].kind, 1)]
        );
        let katana = data.item(data.items["metal_katana"]).unwrap();
        assert_eq!(t.gifts([katana])[Gift::Breakthrough], 1);
        assert_eq!(t.gifts([])[Gift::Breakthrough], 0);
    }

    #[test]
    fn speed_and_reach_follow_what_it_took_and_holds() {
        let mut t = Tree::default();
        t.0.insert("archer_e3".into(), 1);
        t.0.insert("archer_mastery_e".into(), 2);
        let knife = data::get()
            .all_items()
            .find(|i| i.kind_key == "throwing_knife")
            .unwrap();
        assert_eq!(t.gifts([]).pace(), 1.03);
        assert_eq!(t.gifts([]).swing_scale(), 1.0);
        assert_eq!(t.gifts([knife]).swing_scale(), 100.0 / 104.0);
        assert_eq!(t.gifts([]).reach(), 0);
    }

    #[test]
    fn a_path_takes_the_cheapest_way_and_fills_its_gates() {
        let t = Tree::default();
        let gate = at("archer_ninja_wild4");
        let past = at("keystone_archer_ninja_wild");
        let steps = t.path_to(NINJA, past).unwrap();
        let mut taken = t.clone();
        for &i in &steps {
            assert!(taken.raise(NINJA, TOP, i), "{}", tree().nodes[i].key);
        }
        assert_eq!(taken.rank(gate), tree().nodes[gate].ranks);
        assert_eq!(taken.rank(past), 1);
        assert_eq!(*steps.last().unwrap(), past);
        // Below its last rank the gate would strand what's past it.
        assert!(!taken.lower(NINJA, gate));
        let mut cut = taken.clone();
        cut.0.insert("archer_ninja_wild4".into(), 2);
        assert_eq!(cut.joined(NINJA, TOP).rank(past), 0);
        let near = at("ninja_in1");
        assert_eq!(t.path_to(NINJA, near), Some(vec![near]));
        assert_eq!(t.path_to(NINJA, tree().start("ninja")), None);
    }

    #[test]
    fn what_no_longer_joins_the_start_drops() {
        let mut t = Tree::default();
        t.0.insert("toxic_fog".into(), 9);
        t.0.insert("twofold_blades".into(), 1);
        t.0.insert("gone".into(), 1);
        assert_eq!(
            t.joined(NINJA, TOP).0,
            BTreeMap::from([("twofold_blades".into(), 1)])
        );
        t.0.insert("shadow_step".into(), 1);
        assert_eq!(t.joined(NINJA, TOP).rank(at("toxic_fog")), 5);
    }

    #[test]
    fn every_level_earns_a_point_and_every_fourth_two() {
        let at = |level| points(NINJA, level);
        assert_eq!([1, 2, 40, 44, 45, 140].map(at), [12, 13, 60, 65, 67, 185]);
    }

    #[test]
    fn each_promotion_earns_points() {
        let given = data::get().promotions.points;
        let t = Tree::default();
        assert_eq!(t.left(NINJA, TOP), 185);
        assert_eq!(t.left(55, TOP), 185 + 5 * given);
        assert_eq!(t.left(142, TOP), 185 + 2 * given);
    }
}
