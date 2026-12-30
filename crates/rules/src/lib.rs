//! The game's rules: what the server plays by, and what the client shows them come to. Nothing
//! here draws or talks; it only says what follows from what.

pub mod arena;
pub mod day;
pub mod edge;
pub mod errand;
pub mod forge;
pub mod gear;
pub mod geo;
pub mod hero;
pub mod hunt;
pub mod lesson;
pub mod pk;
pub mod saddle;
pub mod skill;
pub mod status;
pub mod steed;
pub mod stroke;
pub mod tower;
pub mod tree;

#[cfg(test)]
pub(crate) struct Rng(u64);

#[cfg(test)]
impl Rng {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub(crate) fn usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }

    pub(crate) fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next_u64() % (hi - lo + 1) as u64) as i32
    }

    pub(crate) fn f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
}
