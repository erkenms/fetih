//! Where things are, for finding what's near a cell without asking everything.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

use data::MapId;
use glam::IVec2;

use super::{VIEW, far};

/// Maps and sets keyed by our own ids and cells, which no player picks: a multiplication
/// spreads them well enough, many times quicker than the standard hash.
pub type IdMap<K, V> = HashMap<K, V, BuildHasherDefault<IdHasher>>;
pub type IdSet = HashSet<u32, BuildHasherDefault<IdHasher>>;

#[derive(Default)]
pub struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u32(u32::from(b));
        }
    }

    fn write_u16(&mut self, n: u16) {
        self.write_u32(u32::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(n)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn finish(&self) -> u64 {
        // The table picks its slot by the low bits, and the high ones are mixed best.
        self.0.rotate_left(26)
    }
}

/// The cell each role of a kind stands on, by the block of its map, `VIEW` cells wide, it's in.
#[derive(Default)]
pub struct Blocks(IdMap<(MapId, IVec2), Vec<(u32, IVec2)>>);

impl Blocks {
    fn block(cell: IVec2) -> IVec2 {
        cell.div_euclid(IVec2::splat(VIEW))
    }

    pub fn insert(&mut self, id: u32, map: MapId, cell: IVec2) {
        let block = self.0.entry((map, Self::block(cell))).or_default();
        block.push((id, cell));
    }

    pub fn remove(&mut self, id: u32, map: MapId, cell: IVec2) {
        if let Some(block) = self.0.get_mut(&(map, Self::block(cell)))
            && let Some(i) = block.iter().position(|&(other, _)| other == id)
        {
            block.swap_remove(i);
        }
    }

    pub fn move_role(&mut self, id: u32, from: (MapId, IVec2), to: (MapId, IVec2)) {
        let from_key = (from.0, Self::block(from.1));
        let to_key = (to.0, Self::block(to.1));
        if from_key == to_key
            && let Some(block) = self.0.get_mut(&from_key)
            && let Some((_, at)) = block.iter_mut().find(|(other, _)| *other == id)
        {
            *at = to.1;
            return;
        }
        self.remove(id, from.0, from.1);
        self.insert(id, to.0, to.1);
    }

    /// The roles within `reach` cells of `cell`, and where each stands.
    pub fn near(
        &self,
        map: MapId,
        cell: IVec2,
        reach: i32,
    ) -> impl Iterator<Item = (u32, IVec2)> + '_ {
        let min = Self::block(cell - IVec2::splat(reach));
        let max = Self::block(cell + IVec2::splat(reach));
        (min.y..=max.y)
            .flat_map(move |y| (min.x..=max.x).map(move |x| (map, IVec2::new(x, y))))
            .filter_map(|key| self.0.get(&key))
            .flatten()
            .copied()
            .filter(move |&(_, at)| far(at, cell) <= reach)
    }

    /// The roles within `VIEW` cells of any of `others`, and some a little farther.
    pub fn near_any(&self, others: &Blocks) -> impl Iterator<Item = u32> {
        let mut areas = HashSet::<_, BuildHasherDefault<IdHasher>>::default();
        for (&(map, block), _) in others.0.iter().filter(|(_, roles)| !roles.is_empty()) {
            for y in -1..=1 {
                areas.extend((-1..=1).map(|x| (map, block + IVec2::new(x, y))));
            }
        }
        let near = self.0.iter();
        near.filter(move |(key, _)| areas.contains(key))
            .flat_map(|(_, roles)| roles.iter().map(|&(id, _)| id))
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.values().all(Vec::is_empty)
    }
}

/// The cells others hold within some reach of a cell.
pub struct Held {
    corner: IVec2,
    side: i32,
    cells: Vec<bool>,
}

impl Held {
    pub fn new(around: IVec2, reach: i32) -> Self {
        let side = 2 * reach + 1;
        Self {
            corner: around - IVec2::splat(reach),
            side,
            cells: vec![false; (side * side) as usize],
        }
    }

    fn index(&self, cell: IVec2) -> Option<usize> {
        let at = cell - self.corner;
        ((0..self.side).contains(&at.x) && (0..self.side).contains(&at.y))
            .then(|| (at.y * self.side + at.x) as usize)
    }

    pub fn insert(&mut self, cell: IVec2) {
        if let Some(i) = self.index(cell) {
            self.cells[i] = true;
        }
    }

    pub fn contains(&self, cell: IVec2) -> bool {
        self.index(cell).is_some_and(|i| self.cells[i])
    }

    /// Whether a diagonal step from `from` to `to` squeezes between two held cells.
    pub fn squeezes(&self, from: IVec2, to: IVec2) -> bool {
        let d = to - from;
        d.x != 0
            && d.y != 0
            && self.contains(from + IVec2::new(d.x, 0))
            && self.contains(from + IVec2::new(0, d.y))
    }

    /// Whether one steps from `from` to `to` without going through another.
    pub fn lets_by(&self, from: IVec2, to: IVec2) -> bool {
        !self.contains(to) && !self.squeezes(from, to)
    }
}
