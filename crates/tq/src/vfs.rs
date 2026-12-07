use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail};

/// The client's files: loose files win over the `c3.wdf` and `data.wdf` packages.
pub struct Vfs {
    loose: HashMap<String, PathBuf>,
    packages: Vec<Package>,
    /// Upscaled copies from a pack: each texture's file, and the texels of its neighbours
    /// around it.
    hd: HashMap<String, (PathBuf, u32)>,
}

struct Package {
    file: Mutex<File>,
    entries: HashMap<u32, (u32, u32)>,
}

impl Vfs {
    pub fn open(root: &Path) -> Result<Self> {
        if !root.join("c3.wdf").exists() {
            bail!("{} is not a client folder (no c3.wdf)", root.display());
        }
        let mut loose = HashMap::new();
        index_dir(root, root, &mut loose)?;
        let packages = ["c3.wdf", "data.wdf"]
            .iter()
            .map(|name| Package::open(&root.join(name)))
            .collect::<Result<_>>()?;
        Ok(Self { loose, packages, hd: HashMap::new() })
    }

    /// Takes the upscaled copies of a pack built by `pack`, whose `index.txt` has a line a
    /// texture: its path, the copy's file in the pack, the copy's border.
    pub fn with_pack(mut self, dir: &Path) -> Self {
        let index = std::fs::read_to_string(dir.join("index.txt")).unwrap_or_default();
        self.hd = index
            .lines()
            .filter_map(|l| {
                let mut f = l.split('\t');
                let (path, file, border) = (f.next()?, f.next()?, f.next()?.parse().ok()?);
                Some((normalize(path), (dir.join(file), border)))
            })
            .collect();
        self
    }

    /// The texture's upscaled copy, encoded, and its border, if the pack has one.
    pub fn hd(&self, path: &str) -> Option<(Vec<u8>, u32)> {
        let (file, border) = self.hd.get(&normalize(path))?;
        Some((std::fs::read(file).ok()?, *border))
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let key = normalize(path);
        if let Some(p) = self.loose.get(&key) {
            return std::fs::read(p).ok();
        }
        let hash = hash(&key);
        self.packages.iter().find_map(|p| p.read(hash))
    }

    pub fn exists(&self, path: &str) -> bool {
        let key = normalize(path);
        self.loose.contains_key(&key)
            || self
                .packages
                .iter()
                .any(|p| p.entries.contains_key(&hash(&key)))
    }
}

impl Package {
    fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path).with_context(|| format!("open {}", path.display()))?;
        let mut head = [0u8; 12];
        file.read_exact(&mut head)?;
        if &head[..4] != b"PFDW" {
            bail!("{} is not a WDF package", path.display());
        }
        let count = u32::from_le_bytes(head[4..8].try_into()?) as usize;
        let index_at = u32::from_le_bytes(head[8..12].try_into()?) as u64;
        file.seek(SeekFrom::Start(index_at))?;
        let mut index = vec![0u8; count * 16];
        file.read_exact(&mut index)?;
        let entries = index
            .as_chunks::<16>().0.iter()
            .map(|e| {
                let n = |i: usize| u32::from_le_bytes(e[i..i + 4].try_into().unwrap());
                (n(0), (n(4), n(8)))
            })
            .collect();
        Ok(Self {
            file: Mutex::new(file),
            entries,
        })
    }

    fn read(&self, hash: u32) -> Option<Vec<u8>> {
        let &(offset, size) = self.entries.get(&hash)?;
        let mut file = self.file.lock().ok()?;
        file.seek(SeekFrom::Start(offset as u64)).ok()?;
        let mut buf = vec![0u8; size as usize];
        file.read_exact(&mut buf).ok()?;
        Some(buf)
    }
}

fn index_dir(root: &Path, dir: &Path, out: &mut HashMap<String, PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            index_dir(root, &path, out)?;
        } else if let Ok(rel) = path.strip_prefix(root) {
            out.insert(normalize(&rel.to_string_lossy()), path);
        }
    }
    Ok(())
}

fn normalize(path: &str) -> String {
    let p = path.trim().replace('\\', "/").to_ascii_lowercase();
    p.trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

/// TQ's WDF name hash over the lowercased, `/`-separated path.
fn hash(path: &str) -> u32 {
    let bytes = path.as_bytes();
    let mut m = [0u32; 70];
    for (i, &b) in bytes.iter().take(256).enumerate() {
        m[i / 4] |= (b as u32) << ((i % 4) * 8);
    }
    let mut n = 0;
    while n < 64 && m[n] != 0 {
        n += 1;
    }
    m[n] = 0x9BE7_4448;
    m[n + 1] = 0x66F4_2C48;
    n += 2;

    let (mut v, mut x, mut y) = (0xF4FA_8928u32, 0x37A8_470Eu32, 0x7758_B42Bu32);
    for &word in &m[..n] {
        v = v.rotate_left(1);
        let w = 0x267B_0B11 ^ v;
        x ^= word;
        y ^= word;

        let mul = (w.wrapping_add(y) | 0x0204_0801) & 0xBFEF_7FDF;
        let p = x as u64 * mul as u64;
        let (lo, hi) = (p as u32 as u64, p >> 32);
        let s = lo + hi + u64::from(hi != 0);
        let nx = (s as u32).wrapping_add((s >> 32) as u32);

        let mul = (w.wrapping_add(x) | 0x0080_4021) & 0x7DFE_FBFF;
        let p = y as u64 * mul as u64;
        let (lo, hi) = (p as u32 as u64, p >> 32);
        let d = hi + hi;
        let s = lo + (d as u32 as u64) + (d >> 32);
        let mut ny = s as u32;
        if s >> 32 != 0 {
            ny = ny.wrapping_add(2);
        }
        x = nx;
        y = ny;
    }
    x ^ y
}
