pub mod c3;
pub mod dbc;
pub mod map;
pub mod tex;
pub mod vfs;

pub use vfs::Vfs;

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
