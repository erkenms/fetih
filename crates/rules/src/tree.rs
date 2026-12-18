//! The passive tree (`data/tree.toml`): what a hero took of it, what that costs and gives.
//! A hero holds its class's start and takes a node next to one it holds, a point a rank; a
//! gate (a weapon's mastery) leads on only at its last rank. It gives a rank back only if all
//! it still holds stays joined to the start.

use std::collections::{BTreeMap, VecDeque};

use data::{Gift, Item, NodeKind};
use serde::{Deserialize, Serialize};

fn tree() -> &'static data::Tree {
    &data::get().tree
}

/// The points a hero of `profession` has in all: every hero's, and its promotions'.
pub fn points(profession: u8) -> u32 {
    tree().points + data::get().promotions.points * u32::from(profession % 10)
}

fn class_of(profession: u8) -> &'static str {
    &data::get().class(profession).key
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

    /// The points a hero of `profession` has yet to spend.
    pub fn left(&self, profession: u8) -> u32 {
        points(profession).saturating_sub(self.spent())
    }

    /// Whether a hero of `class` holds `node`.
    pub fn holds(&self, class: &str, node: usize) -> bool {
        self.rank(node) > 0 || tree().nodes[node].kind == NodeKind::Start(class.into())
    }

    /// Whether it holds `node` and the way goes on past it: a gate's only at its last rank.
    pub fn passes(&self, class: &str, node: usize) -> bool {
        let n = &tree().nodes[node];
        self.holds(class, node) && (!n.gate || self.rank(node) == n.ranks)
    }

    /// Whether `node` is next to one it passes.
    pub fn reaches(&self, class: &str, node: usize) -> bool {
        tree().nodes[node]
            .links
            .iter()
            .any(|&l| self.passes(class, l))
    }

    pub fn can_raise(&self, profession: u8, node: usize) -> bool {
        let n = &tree().nodes[node];
        !matches!(n.kind, NodeKind::Start(_))
            && self.left(profession) > 0
            && self.rank(node) < n.ranks
            && (self.rank(node) > 0 || self.reaches(class_of(profession), node))
    }

    pub fn can_lower(&self, class: &str, node: usize) -> bool {
        let key = &tree().nodes[node].key;
        let mut rest = self.clone();
        match self.rank(node) {
            0 => return false,
            1 => rest.0.remove(key),
            r => rest.0.insert(key.clone(), r - 1),
        };
        rest.rooted(class) == rest
    }

    pub fn raise(&mut self, profession: u8, node: usize) -> bool {
        let ok = self.can_raise(profession, node);
        if ok {
            *self.0.entry(tree().nodes[node].key.clone()).or_default() += 1;
        }
        ok
    }

    pub fn lower(&mut self, class: &str, node: usize) -> bool {
        let ok = self.can_lower(class, node);
        if ok {
            let key = &tree().nodes[node].key;
            match self.rank(node) {
                1 => self.0.remove(key),
                _ => self.0.get_mut(key).map(|r| {
                    *r -= 1;
                    *r
                }),
            };
        }
        ok
    }

    /// The cheapest ranks to take, in order, for one more rank of `node`: the nodes on the
    /// way to it, a gate to its last rank. None if no way leads there.
    pub fn path_to(&self, class: &str, node: usize) -> Option<Vec<usize>> {
        let t = tree();
        let n = &t.nodes[node];
        if matches!(n.kind, NodeKind::Start(_)) || self.rank(node) >= n.ranks {
            return None;
        }
        if self.rank(node) > 0 || self.reaches(class, node) {
            return Some(vec![node]);
        }
        // What passing a node costs: the ranks it still needs.
        let toll = |i: usize| -> Option<u32> {
            let m = &t.nodes[i];
            if matches!(m.kind, NodeKind::Start(_)) {
                return None;
            }
            let need = if m.gate { m.ranks } else { 1 };
            Some(u32::from(need.saturating_sub(self.rank(i))))
        };
        let mut cost = vec![u32::MAX; t.nodes.len()];
        let mut from = vec![usize::MAX; t.nodes.len()];
        let mut queue = std::collections::BinaryHeap::new();
        for i in 0..t.nodes.len() {
            if self.passes(class, i) {
                cost[i] = 0;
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
        while !self.passes(class, at) {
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

    /// What of it still stands for a hero of `profession` by the tree as it is now: a node gone
    /// from the data, ranks past a node's last, and what no longer joins the start drop; all
    /// of it if it costs more than there are points.
    pub fn joined(&self, profession: u8) -> Tree {
        let kept = self.rooted(class_of(profession));
        if kept.spent() > points(profession) {
            Tree::default()
        } else {
            kept
        }
    }

    /// What of it joins `class`'s start.
    fn rooted(&self, class: &str) -> Tree {
        let t = tree();
        let start = t.start(class);
        let mut seen = vec![false; t.nodes.len()];
        seen[start] = true;
        let mut queue = VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            let n = &t.nodes[at];
            if n.gate && self.rank(at) < n.ranks {
                continue;
            }
            for &l in &n.links {
                if !seen[l] && self.rank(l) > 0 {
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

    /// What it gives of `gift` to a hero wearing `worn`.
    pub fn gift<'a>(&self, gift: Gift, worn: impl IntoIterator<Item = &'a Item>) -> i32 {
        let kinds: Vec<&str> = worn.into_iter().map(|i| i.kind_key.as_str()).collect();
        self.0
            .iter()
            .filter_map(|(key, &rank)| Some((&tree().nodes[tree().index(key)?], rank)))
            .filter(|(n, _)| {
                n.weapons.is_empty() || n.weapons.iter().any(|w| kinds.contains(&w.as_str()))
            })
            .flat_map(|(n, rank)| {
                n.give
                    .iter()
                    .filter(move |&&(g, _)| g == gift)
                    .map(move |&(_, v)| v * i32::from(rank))
            })
            .sum()
    }

    /// What it makes of the gap between a hero's blows, wearing `worn`: a share of it.
    pub fn swing_scale<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> f64 {
        100.0 / f64::from(100 + self.gift(Gift::AttackSpeed, worn).clamp(-50, 100))
    }

    /// What it makes of a hero's walking and running speed: a share of it.
    pub fn pace<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> f64 {
        f64::from(100 + self.gift(Gift::MoveSpeed, worn).clamp(-50, 100)) / 100.0
    }

    /// The cells more a hero reaches with a blow: by range if it shoots, else by reach.
    pub fn reach<'a>(&self, worn: impl IntoIterator<Item = &'a Item>, shoots: bool) -> i32 {
        let gift = if shoots { Gift::Range } else { Gift::Reach };
        self.gift(gift, worn).clamp(0, 6)
    }

    /// What it makes of how long a hero's buffs last: a share of it.
    pub fn buff_scale<'a>(&self, worn: impl IntoIterator<Item = &'a Item>) -> f64 {
        f64::from(100 + self.gift(Gift::BuffDuration, worn).clamp(-50, 200)) / 100.0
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

/// The skills a node teaches, by magic type: its own, if it is a skill.
pub fn skill_of(node: usize) -> Option<u32> {
    match tree().nodes[node].kind {
        NodeKind::Skill(kind) => Some(kind),
        _ => None,
    }
}

/// The skills no other start is nearer than `class`'s, nearest first, by magic type.
pub fn class_skills(class: &str) -> Vec<u32> {
    let t = tree();
    let hops = |from: usize| {
        let mut d = vec![usize::MAX; t.nodes.len()];
        d[from] = 0;
        let mut queue = VecDeque::from([from]);
        while let Some(at) = queue.pop_front() {
            for &l in &t.nodes[at].links {
                if d[l] == usize::MAX {
                    d[l] = d[at] + 1;
                    queue.push_back(l);
                }
            }
        }
        d
    };
    let starts: Vec<(String, Vec<usize>)> = t
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(i, n)| match &n.kind {
            NodeKind::Start(c) => Some((c.clone(), hops(i))),
            _ => None,
        })
        .collect();
    let own = &starts.iter().find(|(c, _)| c == class).expect("a class").1;
    let mut near: Vec<usize> = (0..t.nodes.len())
        .filter(|&i| starts.iter().all(|(_, d)| d[i] >= own[i]))
        .collect();
    near.sort_by_key(|&i| own[i]);
    near.into_iter().filter_map(skill_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NINJA: u8 = 50;

    fn at(key: &str) -> usize {
        tree().index(key).unwrap()
    }

    #[test]
    fn a_node_is_taken_next_to_one_held_and_given_back_from_the_edge() {
        let mut t = Tree::default();
        assert!(!t.raise(NINJA, at("poison_star")));
        assert!(t.raise(NINJA, at("twofold_blades")));
        assert!(t.raise(NINJA, at("ninja_core2")));
        assert!(t.raise(NINJA, at("poison_star")));
        assert!(t.raise(NINJA, at("poison_star")));
        assert_eq!((t.rank(at("poison_star")), t.spent()), (2, 4));
        // Giving back the way in would strand what's past it.
        assert!(!t.lower("ninja", at("ninja_core2")));
        assert!(t.lower("ninja", at("poison_star")));
        assert!(t.lower("ninja", at("poison_star")));
        assert!(t.lower("ninja", at("ninja_core2")));
        assert_eq!(t.spent(), 1);
        assert!(!Tree::default().can_raise(10, at("twofold_blades")));
    }

    #[test]
    fn skills_come_at_their_rank_and_passives_only_with_their_weapon() {
        let data = data::get();
        let mut t = Tree::default();
        for key in [
            "twofold_blades",
            "twofold_blades",
            "ninja_in1",
            "ninja_gate_e",
            "ninja_mastery_e",
        ] {
            assert!(t.raise(NINJA, at(key)), "{key}");
        }
        assert_eq!(
            t.skills().collect::<Vec<_>>(),
            [(data.skills["twofold_blades"].kind, 1)]
        );
        let katana = data.item(data.items["metal_katana"]).unwrap();
        assert_eq!(t.gift(Gift::ArmorPiercing, [katana]), 2 + 2);
        assert_eq!(t.gift(Gift::ArmorPiercing, []), 2);
    }

    #[test]
    fn speed_and_reach_follow_what_it_took_and_holds() {
        let mut t = Tree::default();
        t.0.insert("archer_r2".into(), 1);
        t.0.insert("archer_c1".into(), 2);
        let knife = data::get()
            .all_items()
            .find(|i| i.kind_key == "throwing_knife")
            .unwrap();
        assert_eq!(t.pace([]), 1.05);
        assert_eq!(t.swing_scale([]), 1.0);
        assert_eq!(t.swing_scale([knife]), 100.0 / 106.0);
        assert_eq!(t.reach([], true), 0);
    }

    #[test]
    fn a_path_takes_the_cheapest_way_and_fills_its_gates() {
        let t = Tree::default();
        let far = tree().index("ninja_mastery_e").unwrap();
        let past = tree().nodes[far]
            .links
            .iter()
            .copied()
            .find(|&l| matches!(tree().nodes[l].kind, NodeKind::Skill(_)))
            .unwrap();
        let steps = t.path_to("ninja", past).unwrap();
        let mut taken = t.clone();
        for &i in &steps {
            assert!(taken.raise(NINJA, i), "{}", tree().nodes[i].key);
        }
        assert_eq!(taken.rank(far), tree().nodes[far].ranks);
        assert_eq!(taken.rank(past), 1);
        assert_eq!(*steps.last().unwrap(), past);
        let near = tree().index("ninja_in1").unwrap();
        assert_eq!(t.path_to("ninja", near), Some(vec![near]));
        assert_eq!(t.path_to("ninja", tree().start("ninja")), None);
    }

    #[test]
    fn a_gate_leads_on_only_at_its_last_rank() {
        let mut t = Tree::default();
        for key in ["ninja_gate_e", "ninja_mastery_e"] {
            assert!(t.raise(NINJA, at(key)), "{key}");
        }
        for _ in 1..5 {
            assert!(!t.can_raise(NINJA, at("super_twofold_blade")));
            assert!(t.raise(NINJA, at("ninja_mastery_e")));
        }
        assert!(t.raise(NINJA, at("super_twofold_blade")));
        // Below its last rank the gate would strand what's past it.
        assert!(!t.lower("ninja", at("ninja_mastery_e")));
        let mut cut = t.clone();
        cut.0.insert("ninja_mastery_e".into(), 4);
        assert_eq!(cut.joined(NINJA).rank(at("super_twofold_blade")), 0);
    }

    #[test]
    fn what_no_longer_joins_the_start_drops() {
        let mut t = Tree::default();
        t.0.insert("poison_star".into(), 9);
        t.0.insert("twofold_blades".into(), 1);
        t.0.insert("gone".into(), 1);
        assert_eq!(
            t.joined(NINJA).0,
            BTreeMap::from([("twofold_blades".into(), 1)])
        );
        t.0.insert("ninja_core2".into(), 1);
        assert_eq!(t.joined(NINJA).rank(at("poison_star")), 5);
    }

    #[test]
    fn each_class_owns_its_region() {
        let kind = |k: &str| data::get().skills[k].kind;
        assert!(class_skills("ninja").contains(&kind("toxic_fog")));
        assert!(!class_skills("warrior").contains(&kind("toxic_fog")));
        assert!(class_skills("monk").contains(&kind("whirlwind_kick")));
        assert!(class_skills("archer").contains(&kind("rapid_fire")));
    }

    #[test]
    fn each_promotion_earns_points() {
        let given = data::get().promotions.points;
        let t = Tree::default();
        assert_eq!(t.left(NINJA), tree().points);
        assert_eq!(t.left(55), tree().points + 5 * given);
        assert_eq!(t.left(142), tree().points + 2 * given);
    }
}
