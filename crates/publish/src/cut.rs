//! Cuts a file into parts where its own bytes say, so a texture changed, added or taken out
//! changes the parts it is in and no others (FastCDC).

use std::io::Read;
use std::sync::LazyLock;

use anyhow::Result;
use launcher::manifest::MAX_PART;

const MIN: usize = 1 << 20;
const NORMAL: usize = 4 << 20;
const MAX: usize = MAX_PART as usize;
/// Rarely true before `NORMAL` bytes, often after: 1 in 2^24 and 1 in 2^20 places.
const HARD: u64 = !0 << (64 - 24);
const EASY: u64 = !0 << (64 - 20);

/// A number for each byte. Another table, or other sizes above, cuts everything anew, and every
/// player downloads the whole game again.
static GEAR: LazyLock<[u64; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let hash = blake3::hash(&[i as u8]);
        u64::from_le_bytes(hash.as_bytes()[..8].try_into().unwrap())
    })
});

/// How long the part at the start of `data` is; `data` ends where the file does or is `MAX`.
fn cut(data: &[u8]) -> usize {
    let gear = &*GEAR;
    let mut hash = 0u64;
    for (i, &byte) in data.iter().enumerate().skip(MIN) {
        hash = (hash << 1).wrapping_add(gear[byte as usize]);
        let mask = if i < NORMAL { HARD } else { EASY };
        if hash & mask == 0 {
            return i + 1;
        }
    }
    data.len()
}

/// The parts of what `file` reads, in order.
pub fn parts(mut file: impl Read) -> impl Iterator<Item = Result<Vec<u8>>> {
    let mut buffer = Vec::new();
    std::iter::from_fn(move || {
        let want = (MAX - buffer.len()) as u64;
        if let Err(e) = file.by_ref().take(want).read_to_end(&mut buffer) {
            return Some(Err(e.into()));
        }
        if buffer.is_empty() {
            return None;
        }
        let rest = buffer.split_off(cut(&buffer));
        Some(Ok(std::mem::replace(&mut buffer, rest)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn cut_up(data: &[u8]) -> Vec<Vec<u8>> {
        parts(data).map(Result::unwrap).collect()
    }

    #[test]
    fn a_change_touches_few_parts() {
        let mut noise = blake3::Hasher::new().finalize_xof();
        let mut data = vec![0; 100 << 20];
        noise.fill(&mut data);
        let before = cut_up(&data);
        assert_eq!(before.concat(), data);
        assert!(before.iter().all(|p| p.len() <= MAX));
        assert!((15..40).contains(&before.len()), "{} parts", before.len());
        let known: HashSet<&Vec<u8>> = before.iter().collect();
        let new = |data: &[u8]| cut_up(data).iter().filter(|p| !known.contains(p)).count();
        // One texture changed in place, one put in, one taken out.
        let mut changed = data.clone();
        changed[50 << 20..][..90_000].fill(7);
        assert!(new(&changed) <= 2);
        let put_in = [&data[..30 << 20], &[9; 90_000], &data[30 << 20..]].concat();
        assert!(new(&put_in) <= 2);
        let taken_out = [&data[..30 << 20], &data[(30 << 20) + 90_000..]].concat();
        assert!(new(&taken_out) <= 2);
    }

    #[test]
    fn small_and_empty_files_are_one_part_and_none() {
        assert_eq!(cut_up(b"abc"), [b"abc"]);
        assert!(cut_up(b"").is_empty());
    }
}
