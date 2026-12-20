//! `ini/*.dbc`: the client's binary role tables, newer than the `.ini` files beside them.
//!
//! `RSDB`: u32 count, count × (key, u32 offset) with u32 keys, or u64 keys when the pairs
//! are 12 bytes; offsets point at NUL-ended paths from the file start.
//! `MESH`: u32 count, per record u32 key, u32 parts, per part u32 mesh, texture, mix
//! texture and 4 bytes of blend options.
//! `EFFE`: u32 count, per record char[32] name, u16 amount, u32 delay, loop_time,
//! frame_interval, loop_interval, f32 offset x, y, z, u8, u8 color_enable, u16 lev,
//! then amount × (u32 effect, u32 texture, f32 scale, u8 asb, u8 adb, u16).

use std::collections::HashMap;

use anyhow::{Context, Result, bail};

use crate::{cstr, ini, u32_at};

/// Compact read-only `RSDB` string table backed by the raw `.dbc` file bytes and a sorted
/// `(key, offset)` index, avoiding hundreds of thousands of heap `String` allocations.
#[derive(Default)]
pub struct PathTable {
    data: Vec<u8>,
    entries: Vec<(u64, u32)>,
    extra: HashMap<u64, String>,
}

impl PathTable {
    pub fn parse(mut data: Vec<u8>, wide_keys: bool) -> Result<Self> {
        if !data.starts_with(b"RSDB") {
            bail!("not an RSDB table");
        }
        let count = u32_at(&data, 4)? as usize;
        let pair = if wide_keys { 12 } else { 8 };
        let table_end = 8 + count * pair;
        if data.len() < table_end {
            bail!("short RSDB table");
        }
        let mut entries = Vec::with_capacity(count);
        for i in 0..count {
            let at = 8 + i * pair;
            let key = if wide_keys {
                u32_at(&data, at)? as u64 | (u32_at(&data, at + 4)? as u64) << 32
            } else {
                u32_at(&data, at)? as u64
            };
            let off = u32_at(&data, at + pair - 4)?;
            entries.push((key, off));
        }
        // Keep only the string pool tail so the index bytes aren't duplicated in memory.
        let string_base = table_end;
        data.drain(..string_base);
        // Ensure valid UTF-8 in-place so lookups return `&str` without allocating.
        for b in &mut data {
            if *b >= 0x80 {
                *b = b'?';
            }
        }
        let base = string_base as u32;
        for (_, off) in &mut entries {
            *off = off.saturating_sub(base);
        }
        // Keep last value for duplicate keys (matching HashMap::insert) by stable-sorting
        // and retaining the last occurrence of each key.
        entries.sort_by_key(|&(k, _)| k);
        let mut write = 0;
        for read in 0..entries.len() {
            if read + 1 == entries.len() || entries[read].0 != entries[read + 1].0 {
                entries[write] = entries[read];
                write += 1;
            }
        }
        entries.truncate(write);
        entries.shrink_to_fit();
        data.shrink_to_fit();
        Ok(Self {
            data,
            entries,
            extra: HashMap::new(),
        })
    }

    pub fn get(&self, key: &u64) -> Option<&str> {
        if let Some(s) = self.extra.get(key) {
            return Some(s.as_str());
        }
        let i = self.entries.binary_search_by_key(key, |&(k, _)| k).ok()?;
        let start = self.entries[i].1 as usize;
        let tail = self.data.get(start..)?;
        let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
        std::str::from_utf8(&tail[..end]).ok()
    }

    pub fn insert(&mut self, key: u64, value: String) {
        self.extra.insert(key, value);
    }
}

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

/// `3DSimpleObj.dbc` (SIMO) uses the MESH layout without mix textures or blend flags.
pub fn simple_parts(data: &[u8]) -> Result<HashMap<u32, Vec<Part>>> {
    part_table(data, b"SIMO", 8)
}

pub fn parts(data: &[u8]) -> Result<HashMap<u32, Vec<Part>>> {
    part_table(data, b"MESH", 16)
}

fn part_table(data: &[u8], tag: &[u8; 4], stride: usize) -> Result<HashMap<u32, Vec<Part>>> {
    if !data.starts_with(tag) {
        bail!("invalid part table");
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
                    mesh: u32_at(data, at + i * stride)?,
                    texture: u32_at(data, at + i * stride + 4)?,
                })
            })
            .collect::<Result<_>>()?;
        at += n * stride;
        out.insert(key, list);
    }
    Ok(out)
}

#[derive(Clone, Copy)]
pub struct EffectPart {
    pub effect: u32,
    pub texture: u32,
    pub scale: f32,
    /// D3DBLEND source factor.
    pub asb: u8,
    /// D3DBLEND destination factor: 2 is additive, 6 is alpha blend.
    pub adb: u8,
}

pub struct EffectDef {
    pub frame_interval: u32,
    pub loop_interval: u32,
    pub offset: [f32; 3],
    pub parts: Vec<EffectPart>,
}

pub fn effects(data: &[u8]) -> Result<HashMap<String, EffectDef>> {
    if !data.starts_with(b"EFFE") {
        bail!("not an EFFE table");
    }
    let count = u32_at(data, 4)? as usize;
    let mut out = HashMap::with_capacity(count);
    let mut at = 8;
    let f32_at = |o: usize| -> Result<f32> { Ok(f32::from_bits(u32_at(data, o)?)) };
    for _ in 0..count {
        let name = cstr(data.get(at..at + 32).context("short EFFE record")?).to_ascii_lowercase();
        let amount = u16::from_le_bytes(
            data.get(at + 32..at + 34)
                .context("short EFFE record")?
                .try_into()?,
        ) as usize;
        let frame_interval = u32_at(data, at + 42)?;
        let loop_interval = u32_at(data, at + 46)?;
        let offset = [f32_at(at + 50)?, f32_at(at + 54)?, f32_at(at + 58)?];
        at += 66;
        let mut parts = Vec::with_capacity(amount);
        for _ in 0..amount {
            let b = data.get(at..at + 16).context("short EFFE part")?;
            parts.push(EffectPart {
                effect: u32_at(b, 0)?,
                texture: u32_at(b, 4)?,
                scale: f32::from_bits(u32_at(b, 8)?),
                asb: b[12],
                adb: b[13],
            });
            at += 16;
        }
        out.insert(
            name,
            EffectDef {
                frame_interval,
                loop_interval,
                offset,
                parts,
            },
        );
    }
    Ok(out)
}

pub fn effects_ini(data: &[u8]) -> HashMap<String, EffectDef> {
    let mut out = HashMap::new();
    for (name, kv) in ini(data) {
        let u = |k: &str, d: u32| kv.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let f = |k: &str, d: f32| kv.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let amount = u("amount", 0) as usize;
        let parts = (0..amount)
            .map(|i| EffectPart {
                effect: u(&format!("effectid{i}"), 0),
                texture: u(&format!("textureid{i}"), 0),
                scale: f(&format!("scale{i}"), 1.0),
                asb: u(&format!("asb{i}"), 5) as u8,
                adb: u(&format!("adb{i}"), 6) as u8,
            })
            .collect();
        out.insert(
            name.to_ascii_lowercase(),
            EffectDef {
                frame_interval: u("frameinterval", 33),
                loop_interval: u("loopinterval", 0),
                offset: [f("offsetx", 0.0), f("offsety", 0.0), f("offsetz", 0.0)],
                parts,
            },
        );
    }
    out
}
