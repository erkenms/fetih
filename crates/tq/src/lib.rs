pub mod c3;
pub mod dbc;
pub mod item;
pub mod map;
pub mod tex;
pub mod vfs;

pub use vfs::Vfs;

use std::collections::HashMap;

/// An `.ini` as sections of lowercase keys; a section's name ends at its `]`.
pub fn ini(data: &[u8]) -> HashMap<String, HashMap<String, String>> {
    let text: String = data.iter().map(|&b| b as char).collect();
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut section = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix('[') {
            section = rest.split(']').next().unwrap_or_default().to_string();
        } else if let Some((k, v)) = line.split_once('=') {
            let v = v.split("//").next().unwrap_or_default().trim();
            out.entry(section.clone())
                .or_default()
                .insert(k.trim().to_ascii_lowercase(), v.to_string());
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
