pub mod c3;
pub mod cursor;
pub mod dbc;
pub mod item;
pub mod map;
pub mod monster;
pub mod tex;
pub mod vfs;

pub use vfs::Vfs;

use std::collections::HashMap;
use std::path::PathBuf;

/// The Windows client (5939) whose art the game draws: `FETIH_CLIENT`, else
/// `~/Developer/co-clients/win/5939`.
pub fn client_dir() -> PathBuf {
    std::env::var_os("FETIH_CLIENT").map_or_else(
        || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Developer/co-clients/win/5939"),
        PathBuf::from,
    )
}

/// An `.ini` as sections of lowercase keys; a section's name ends at its `]`.
pub fn ini(data: &[u8]) -> HashMap<String, HashMap<String, String>> {
    ini_text(&data.iter().map(|&b| b as char).collect::<String>())
}

/// [`ini`] of text already decoded.
pub fn ini_text(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix('[') {
            section = rest.split(']').next().unwrap_or_default().to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            let v = v.split("//").next().unwrap_or_default().trim();
            let map = match out.get_mut(&section) {
                Some(m) => m,
                None => out.entry(section.clone()).or_default(),
            };
            map.entry(k.trim().to_ascii_lowercase())
                .or_insert_with(|| v.to_string());
        }
    }
    out
}

/// An encrypted `ini/*.dat` (`itemtype.dat`, `monster.dat`): each byte XORed with a 128-byte
/// key from MSVC `rand()` seeded 0x2537, then rotated right by its offset mod 8.
pub fn dat(data: &[u8]) -> Vec<u8> {
    let mut key = [0u8; 128];
    let mut seed = 0x2537u32;
    for k in &mut key {
        seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        *k = (seed >> 16) as u8;
    }
    data.iter()
        .enumerate()
        .map(|(i, &b)| (b ^ key[i % 128]).rotate_right(i as u32 % 8))
        .collect()
}

pub(crate) fn cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|&b| b as char).collect()
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> anyhow::Result<u32> {
    let s = b
        .get(at..at + 4)
        .ok_or_else(|| anyhow::anyhow!("read past end at {at}"))?;
    Ok(u32::from_le_bytes(s.try_into()?))
}

pub(crate) fn i32_at(b: &[u8], at: usize) -> anyhow::Result<i32> {
    Ok(u32_at(b, at)? as i32)
}
