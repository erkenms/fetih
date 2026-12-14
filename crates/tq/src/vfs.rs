use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
#[cfg(not(unix))]
use std::sync::Mutex;

use anyhow::{Context, Result, bail};

/// Positioned file reader: lock-free `pread` on Unix, mutex-guarded seek+read elsewhere.
#[cfg(unix)]
struct SyncFile(File);
#[cfg(not(unix))]
struct SyncFile(Mutex<File>);

impl SyncFile {
    fn new(file: File) -> Self {
        #[cfg(unix)]
        {
            Self(file)
        }
        #[cfg(not(unix))]
        {
            Self(Mutex::new(file))
        }
    }

    fn read_exact_at(&self, mut buf: &mut [u8], mut offset: u64) -> Option<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            while !buf.is_empty() {
                let n = self.0.read_at(buf, offset).ok()?;
                if n == 0 {
                    return None;
                }
                buf = &mut buf[n..];
                offset += n as u64;
            }
            Some(())
        }
        #[cfg(not(unix))]
        {
            let mut f = self.0.lock().ok()?;
            f.seek(SeekFrom::Start(offset)).ok()?;
            f.read_exact(buf).ok()
        }
    }
}

/// A pack's files of upscaled copies, each with its index: the maps', the interface's, and
/// the models'.
pub const BLOBS: [(&str, &str); 3] = [
    ("textures.bc7", "index.txt"),
    ("ui.bc7", "ui.txt"),
    ("roles.bc7", "roles.txt"),
];

/// The client's files: loose files win over the `c3.wdf` and `data.wdf` packages.
pub struct Vfs {
    loose: HashMap<String, PathBuf>,
    packages: Vec<Package>,
    /// Upscaled copies from a pack: its files of them (`BLOBS`), and which file and where in
    /// it each texture's copy is.
    blobs: Vec<SyncFile>,
    hd: HashMap<String, HdEntry>,
}

struct HdEntry {
    file: usize,
    at: u64,
    width: u32,
    height: u32,
    border: u32,
}

/// An upscaled copy: BC7 blocks, every level down to 1×1, and the texels of its neighbours
/// around the picture.
pub struct Hd {
    pub width: u32,
    pub height: u32,
    pub border: u32,
    pub data: Vec<u8>,
}

struct Package {
    file: SyncFile,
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
        Ok(Self {
            loose,
            packages,
            blobs: Vec::new(),
            hd: HashMap::new(),
        })
    }

    /// Takes a pack built by `pack`: `files/`, read over the client's own, and the upscaled
    /// copies, each file of them (`BLOBS`) with an index that has a line a texture: its path,
    /// then the copy's offset in the file, width, height and border.
    pub fn with_pack(mut self, dir: &Path) -> Self {
        let files = dir.join("files");
        if files.is_dir() {
            let _ = index_dir(&files, &files, &mut self.loose);
        }
        for (blob, index) in BLOBS {
            let Ok(f) = File::open(dir.join(blob)) else {
                continue;
            };
            let index = std::fs::read_to_string(dir.join(index)).unwrap_or_default();
            let file = self.blobs.len();
            self.blobs.push(SyncFile::new(f));
            self.hd.extend(index.lines().filter_map(|l| {
                let mut f = l.split('\t');
                let path = normalize(f.next()?);
                let mut n = || f.next()?.parse::<u64>().ok();
                let (at, width, height, border) = (n()?, n()? as u32, n()? as u32, n()? as u32);
                Some((
                    path,
                    HdEntry {
                        file,
                        at,
                        width,
                        height,
                        border,
                    },
                ))
            }));
        }
        self
    }

    /// The texture's upscaled copy, if the pack has one.
    pub fn hd(&self, path: &str) -> Option<Hd> {
        let e = self.hd.get(&normalize(path))?;
        let mut data = vec![0; crate::tex::bc7_len(e.width, e.height)];
        self.blobs[e.file].read_exact_at(&mut data, e.at)?;
        Some(Hd {
            width: e.width,
            height: e.height,
            border: e.border,
            data,
        })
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
        if self.loose.contains_key(&key) {
            return true;
        }
        let h = hash(&key);
        self.packages.iter().any(|p| p.entries.contains_key(&h))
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
            .as_chunks::<16>()
            .0
            .iter()
            .map(|e| {
                let n = |i: usize| u32::from_le_bytes(e[i..i + 4].try_into().unwrap());
                (n(0), (n(4), n(8)))
            })
            .collect();
        Ok(Self {
            file: SyncFile::new(file),
            entries,
        })
    }

    fn read(&self, hash: u32) -> Option<Vec<u8>> {
        let &(offset, size) = self.entries.get(&hash)?;
        let mut buf = vec![0u8; size as usize];
        self.file.read_exact_at(&mut buf, offset as u64)?;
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
    let mut s = path.trim().replace('\\', "/");
    s.make_ascii_lowercase();
    let trimmed = s.trim_start_matches("./").trim_start_matches('/');
    if trimmed.len() == s.len() {
        s
    } else {
        trimmed.to_string()
    }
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
