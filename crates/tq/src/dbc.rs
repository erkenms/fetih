//! `ini/*.dbc`: the client's binary role tables, newer than the `.ini` files beside them.
//!
//! `RSDB`: u32 count, count × (key, u32 offset) with u32 keys, or u64 keys when the pairs
//! are 12 bytes; offsets point at NUL-ended paths from the file start.
//! `MESH`: u32 count, per record u32 key, u32 parts, per part u32 mesh, texture, mix
//! texture and 4 bytes of blend options.

use std::collections::HashMap;

use anyhow::{Result, bail};

use crate::{cstr, u32_at};

pub fn paths(data: &[u8], wide_keys: bool) -> Result<HashMap<u64, String>> {
    if !data.starts_with(b"RSDB") {
        bail!("not an RSDB table");
    }
    let count = u32_at(data, 4)? as usize;
    let pair = if wide_keys { 12 } else { 8 };
    let mut out = HashMap::with_capacity(count);
    for i in 0..count {
        let at = 8 + i * pair;
        let key = if wide_keys {
            u32_at(data, at)? as u64 | (u32_at(data, at + 4)? as u64) << 32
        } else {
            u32_at(data, at)? as u64
        };
        let off = u32_at(data, at + pair - 4)? as usize;
        out.insert(key, cstr(data.get(off..).unwrap_or_default()));
    }
    Ok(out)
}

#[derive(Clone, Copy)]
pub struct Part {
    pub mesh: u32,
    pub texture: u32,
}

pub fn parts(data: &[u8]) -> Result<HashMap<u32, Vec<Part>>> {
    if !data.starts_with(b"MESH") {
        bail!("not a MESH table");
    }
    let count = u32_at(data, 4)? as usize;
    let mut out = HashMap::with_capacity(count);
    let mut at = 8;
    for _ in 0..count {
        let key = u32_at(data, at)?;
        let n = u32_at(data, at + 4)? as usize;
        at += 8;
        let list = (0..n)
            .map(|i| {
                Ok(Part {
                    mesh: u32_at(data, at + i * 16)?,
                    texture: u32_at(data, at + i * 16 + 4)?,
                })
            })
            .collect::<Result<_>>()?;
        at += n * 16;
        out.insert(key, list);
    }
    Ok(out)
}
