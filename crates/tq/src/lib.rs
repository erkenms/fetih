pub mod c3;
pub mod cursor;
pub mod dbc;
pub mod map;
pub mod tex;
pub mod vfs;

pub use vfs::Vfs;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// All the game and the server read, built by `pack`: `FETIH_PACK`, else `build/pack`.
pub fn pack_dir() -> PathBuf {
    std::env::var_os("FETIH_PACK").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/pack"),
        PathBuf::from,
    )
}

/// The original files `pack` builds from, which we use of the Windows client (5939): `FETIH_CLIENT`, else
/// `build/originals`, unpacked from the archive `pack originals` made.
pub fn client_dir() -> PathBuf {
    std::env::var_os("FETIH_CLIENT").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build/originals"),
        PathBuf::from,
    )
}

/// The Mac client (1383), whose `data/role` has the hero creation screens' art the Windows
/// client keeps in Flash: `FETIH_MAC_CLIENT`, else beside the originals.
pub fn mac_client_dir() -> PathBuf {
    std::env::var_os("FETIH_MAC_CLIENT").map_or_else(|| client_dir().join("mac"), PathBuf::from)
}

/// An `.ini` as sections of lowercase keys; a section's name ends at its `]`.
pub fn ini(data: &[u8]) -> HashMap<String, HashMap<String, String>> {
    ini_text(&data.iter().map(|&b| b as char).collect::<String>())
}

/// Streams `(section, lowercase_key, value)` pairs from an `.ini` byte slice without allocating
/// an intermediate `HashMap<String, HashMap<String, String>>`.
pub fn ini_visit(data: &[u8], mut f: impl FnMut(&str, &str, &str)) {
    let mut section = String::new();
    let mut line_buf = String::new();
    let mut key_buf = String::new();
    for raw in data.split(|&b| b == b'\n') {
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        let line: &str = if raw.is_ascii() {
            // SAFETY: ASCII is valid UTF-8.
            unsafe { std::str::from_utf8_unchecked(raw) }
        } else {
            line_buf.clear();
            line_buf.extend(raw.iter().map(|&b| b as char));
            &line_buf
        };
        let line = line.trim();
        if let Some(rest) = line.strip_prefix('[') {
            section.clear();
            section.push_str(rest.split(']').next().unwrap_or_default());
        } else if let Some((k, v)) = line.split_once('=') {
            let v = v.split("//").next().unwrap_or_default().trim();
            let k = k.trim();
            key_buf.clear();
            key_buf.push_str(k);
            key_buf.make_ascii_lowercase();
            f(&section, &key_buf, v);
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_text_keeps_first_key_lowercased_and_strips_comments() {
        let mut s = 0x7001u64;
        let mut next = || {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        let keys = ["KeyA", "keya", "KEYA", "Beta", "BETA", "gamma"];
        for _ in 0..200 {
            let mut doc = String::new();
            let mut expected: HashMap<String, HashMap<String, String>> = HashMap::new();
            let mut sec = String::new();
            for _ in 0..30 {
                if next() % 5 == 0 {
                    sec = format!("Sec{}", next() % 4);
                    doc.push_str(&format!("  [{sec}] // trailing\n"));
                } else {
                    let k = keys[(next() as usize) % keys.len()];
                    let val = format!("v{}", next() % 100);
                    let comment = if next() % 2 == 0 { " // ignored" } else { "" };
                    doc.push_str(&format!(" {k} = {val}{comment}\n"));
                    expected
                        .entry(sec.clone())
                        .or_default()
                        .entry(k.to_ascii_lowercase())
                        .or_insert(val);
                }
            }
            let got = ini_text(&doc);
            assert_eq!(got, expected);
            for map in got.values() {
                assert!(map.keys().all(|k| k == &k.to_ascii_lowercase()));
            }
        }
    }
}
