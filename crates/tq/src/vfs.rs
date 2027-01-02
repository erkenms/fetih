use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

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

    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> Option<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileExt;
            self.0.read_exact_at(buf, offset).ok()
        }
        #[cfg(not(unix))]
        {
            let mut f = self.0.lock().ok()?;
            f.seek(SeekFrom::Start(offset)).ok()?;
            f.read_exact(buf).ok()
        }
    }
}

/// Maximum open part handles kept per [`Blob::Parts`]; stays well under macOS's 256-FD limit.
const OPEN_PARTS_CAP: usize = 16;

/// One of a pack's big files: whole, as `pack` writes it, or in the parts the launcher keeps
/// (`NAME.parts`: their folder, seen from the pack, then a part's name and size a line).
enum Blob {
    Whole(SyncFile),
    /// Where each part ends in the file, its path, and a small LRU cache of open handles.
    Parts {
        parts: Vec<(u64, PathBuf)>,
        open: Mutex<Vec<(usize, Arc<SyncFile>)>>,
    },
}

impl Blob {
    fn open(dir: &Path, name: &str) -> Option<Self> {
        if let Ok(file) = File::open(dir.join(name)) {
            return Some(Self::Whole(SyncFile::new(file)));
        }
        let list = std::fs::read_to_string(dir.join(format!("{name}.parts"))).ok()?;
        let mut lines = list.lines();
        let folder = dir.join(lines.next()?);
        let mut end = 0;
        let parts = lines.map(|line| {
            let (part, size) = line.split_once(' ')?;
            end += size.parse::<u64>().ok()?;
            Some((end, folder.join(part)))
        });
        Some(Self::Parts {
            parts: parts.collect::<Option<_>>()?,
            open: Mutex::new(Vec::with_capacity(OPEN_PARTS_CAP)),
        })
    }

    fn read_exact_at(&self, mut buf: &mut [u8], mut offset: u64) -> Option<()> {
        let (parts, open) = match self {
            Self::Whole(file) => return file.read_exact_at(buf, offset),
            Self::Parts { parts, open } => (parts, open),
        };
        let mut i = parts.partition_point(|&(end, _)| end <= offset);
        while !buf.is_empty() {
            let (end, part) = parts.get(i)?;
            let start = i.checked_sub(1).map_or(0, |i| parts[i].0);
            let here = buf.len().min((end - offset) as usize);
            let (now, rest) = buf.split_at_mut(here);
            let file = {
                let mut cache = open.lock().ok()?;
                if let Some(pos) = cache.iter().position(|&(idx, _)| idx == i) {
                    let entry = cache.remove(pos);
                    let f = entry.1.clone();
                    cache.push(entry);
                    f
                } else {
                    drop(cache);
                    let f = Arc::new(SyncFile::new(File::open(part).ok()?));
                    let mut cache = open.lock().ok()?;
                    if !cache.iter().any(|&(idx, _)| idx == i) {
                        if cache.len() >= OPEN_PARTS_CAP {
                            cache.remove(0);
                        }
                        cache.push((i, f.clone()));
                    }
                    f
                }
            };
            file.read_exact_at(now, offset - start)?;
            buf = rest;
            offset = *end;
            i += 1;
        }
        Some(())
    }
}

/// A pack's file of the originals that go in as they are, and its index: a path, its offset and
/// its size a line.
pub const FILES: (&str, &str) = ("files.bin", "files.txt");

/// A pack's files of upscaled copies, each with its index: the maps', the interface's, and
/// the models'.
pub const BLOBS: [(&str, &str); 3] = [
    ("textures.bc7", "index.txt"),
    ("ui.bc7", "ui.txt"),
    ("roles.bc7", "roles.txt"),
];

/// Where each path's file is: its offset and size.
type Places = HashMap<String, (u64, usize)>;

/// The game's files: a pack's alone, or for `pack` a client's, whose loose files win over its
/// `c3.wdf` and `data.wdf` packages (our copy of the originals, `tq::client_dir`, has none).
///
/// In a browser the website answers for a pack: `file/PATH` is a file, `copy/PATH` an upscaled
/// copy as [`Hd::to_bytes`] has it.
#[derive(Default)]
pub struct Vfs {
    /// The pack's folder.
    pub root: PathBuf,
    /// Loose files from the pack (`build/pack/files`), and on case-sensitive filesystems also
    /// the client folder's loose files.
    loose: HashMap<String, PathBuf>,
    /// Set on case-insensitive filesystems so client loose files are opened on demand without
    /// walking the entire folder at startup.
    client_root: Option<PathBuf>,
    packages: Vec<Package>,
    /// A pack's `FILES`, each path's offset and size.
    files: Option<(Blob, Places)>,
    /// Upscaled copies from a pack: its files of them (`BLOBS`), and which file and where in
    /// it each texture's copy is.
    blobs: Vec<Blob>,
    /// Compact sorted HD texture index backed by one flat path buffer.
    hd_paths: String,
    hd: Vec<HdEntry>,
    /// Asks the website for a file, in a browser.
    ask: Option<Ask>,
    /// The installed pack's `lock`, held so the launcher doesn't remove a version being played.
    _playing: Option<File>,
}

/// Gives the bytes at a path.
type Ask = fn(&str) -> Option<Vec<u8>>;

struct HdEntry {
    path_start: u32,
    path_len: u16,
    file: u16,
    at: u64,
    width: u32,
    height: u32,
    border: u32,
    original: (u32, u32),
}

/// An upscaled copy: BC7 blocks, every level down to 1×1, and the texels of its neighbours
/// around the picture.
pub struct Hd {
    pub width: u32,
    pub height: u32,
    pub border: u32,
    /// The original's size, which the interface is laid out in.
    pub original: (u32, u32),
    pub data: Vec<u8>,
}

struct Package {
    file: SyncFile,
    /// Sorted `(hash, offset, size)` table; binary-searched to avoid HashMap overhead.
    entries: Vec<(u32, u32, u32)>,
}

impl Vfs {
    /// A pack alone.
    pub fn pack(dir: &Path) -> Result<Self> {
        if !dir.join(FILES.1).exists() {
            bail!("no pack in {} (cargo run --release -p pack)", dir.display());
        }
        Ok(Self::default().with_pack(dir))
    }

    /// What the website has of a pack.
    pub fn web(ask: Ask) -> Self {
        Self {
            ask: Some(ask),
            ..Self::default()
        }
    }

    pub fn open(root: &Path) -> Result<Self> {
        let packages: Vec<_> = ["c3.wdf", "data.wdf"]
            .iter()
            .map(|name| root.join(name))
            .filter(|path| path.exists())
            .collect();
        if packages.is_empty() && !root.join("ini/gui.ini").exists() {
            bail!("no client files in {}", root.display());
        }
        let mut loose = HashMap::new();
        let client_root = if root.join("C3.WDF").exists() || root.join("INI/GUI.INI").exists() {
            Some(root.to_path_buf())
        } else {
            index_dir(root, root, &mut loose)?;
            None
        };
        let packages = packages
            .iter()
            .map(|path| Package::open(path))
            .collect::<Result<_>>()?;
        Ok(Self {
            loose,
            client_root,
            packages,
            ..Self::default()
        })
    }

    /// Reads the files in `dir` over the others.
    pub fn with_files(mut self, dir: &Path) -> Self {
        if dir.is_dir() {
            let _ = index_dir(dir, dir, &mut self.loose);
        }
        self
    }

    /// Takes a pack built by `pack`: `files/`, read over the others, `FILES`, and the upscaled
    /// copies, each file of them (`BLOBS`) with an index that has a line a texture: its path,
    /// then the copy's offset in the file, width, height and border, and the original's size.
    pub fn with_pack(self, dir: &Path) -> Self {
        let mut this = self.with_files(&dir.join("files"));
        this.root = dir.to_path_buf();
        if let Some(file) = Blob::open(dir, FILES.0) {
            let index = std::fs::read_to_string(dir.join(FILES.1)).unwrap_or_default();
            let files = index.lines().filter_map(|l| {
                let mut f = l.split('\t');
                let path = f.next()?.to_owned();
                Some((path, (f.next()?.parse().ok()?, f.next()?.parse().ok()?)))
            });
            this.files = Some((file, files.collect()));
        }
        this._playing = File::open(dir.join("lock")).ok();
        if let Some(lock) = &this._playing {
            let _ = lock.try_lock_shared();
        }
        this.with_copies(dir)
    }

    fn with_copies(mut self, dir: &Path) -> Self {
        for (blob, index) in BLOBS {
            let Some(f) = Blob::open(dir, blob) else {
                continue;
            };
            let index = std::fs::read_to_string(dir.join(index)).unwrap_or_default();
            let file = self.blobs.len() as u16;
            self.blobs.push(f);
            for l in index.lines() {
                let mut f = l.split('\t');
                let Some(raw_path) = f.next() else { continue };
                let mut n = || f.next()?.parse::<u64>().ok();
                let (Some(at), Some(width), Some(height), Some(border), Some(w), Some(h)) =
                    (n(), n(), n(), n(), n(), n())
                else {
                    continue;
                };
                let path = normalize(raw_path);
                let path_start = self.hd_paths.len() as u32;
                self.hd_paths.push_str(&path);
                self.hd.push(HdEntry {
                    path_start,
                    path_len: path.len() as u16,
                    file,
                    at,
                    width: width as u32,
                    height: height as u32,
                    border: border as u32,
                    original: (w as u32, h as u32),
                });
            }
        }
        let paths = &self.hd_paths;
        self.hd.sort_by(|a, b| {
            let sa = &paths[a.path_start as usize..a.path_start as usize + a.path_len as usize];
            let sb = &paths[b.path_start as usize..b.path_start as usize + b.path_len as usize];
            sa.cmp(sb)
        });
        let mut write = 0;
        for read in 0..self.hd.len() {
            let keep = if read + 1 == self.hd.len() {
                true
            } else {
                let a = &self.hd[read];
                let b = &self.hd[read + 1];
                let sa = &paths[a.path_start as usize..a.path_start as usize + a.path_len as usize];
                let sb = &paths[b.path_start as usize..b.path_start as usize + b.path_len as usize];
                sa != sb
            };
            if keep {
                self.hd.swap(write, read);
                write += 1;
            }
        }
        self.hd.truncate(write);
        self.hd.shrink_to_fit();
        self.hd_paths.shrink_to_fit();
        self
    }

    fn copy(&self, key: &str) -> Option<&HdEntry> {
        let paths = &self.hd_paths;
        let i = self
            .hd
            .binary_search_by(|e| {
                let s = &paths[e.path_start as usize..e.path_start as usize + e.path_len as usize];
                s.cmp(key)
            })
            .ok()?;
        Some(&self.hd[i])
    }

    /// The texture's upscaled copy, if the pack has one.
    pub fn hd(&self, path: &str) -> Option<Hd> {
        if let Some(ask) = self.ask {
            return Hd::from_bytes(&ask(&format!("copy/{}", normalize(path)))?);
        }
        let e = self.copy(&normalize(path))?;
        let mut data = vec![0; crate::tex::bc7_len(e.width, e.height)];
        self.blobs[e.file as usize].read_exact_at(&mut data, e.at)?;
        Some(Hd {
            width: e.width,
            height: e.height,
            border: e.border,
            original: e.original,
            data,
        })
    }

    /// A picture's pixels at its original size: its copy's level that big, or its own file.
    pub fn picture(&self, path: &str) -> Option<crate::tex::Rgba> {
        if self.ask.is_some() {
            if let Some(copy) = self.hd(path) {
                return copy.shrunk();
            }
        } else if let Some(picture) = self.original(path) {
            return Some(picture);
        }
        crate::tex::decode(&self.read(path)?).ok()
    }

    /// The level of a picture's copy that is as big as the original. Only that one is read: the
    /// finer ones are most of the copy.
    fn original(&self, path: &str) -> Option<crate::tex::Rgba> {
        let e = self.copy(&normalize(path))?;
        let level = Hd::original_level(e.width, e.border, e.original);
        let finer = (0..level).map(|l| Hd::level_len(e.width, e.height, l));
        let mut data = vec![0; Hd::level_len(e.width, e.height, level)];
        let at = e.at + finer.sum::<usize>() as u64;
        self.blobs[e.file as usize].read_exact_at(&mut data, at)?;
        let size = |n: u32| (n >> level).max(1);
        let whole = unpack((size(e.width), size(e.height)), &data);
        Some(within(whole, size(e.width), e.border >> level, e.original))
    }

    /// A picture for who needs few of its texels: over the Internet, one much smaller.
    pub fn glimpse(&self, path: &str) -> Option<crate::tex::Rgba> {
        let small = self
            .ask
            .and_then(|ask| ask(&format!("small/{}", normalize(path))));
        match small {
            Some(small) => Hd::from_bytes(&small)?.shrunk(),
            None => self.picture(path),
        }
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let key = normalize(path);
        if let Some(ask) = self.ask {
            return ask(&format!("file/{key}"));
        }
        if let Some(p) = self.loose.get(key.as_ref()) {
            return std::fs::read(p).ok();
        }
        if let Some(root) = &self.client_root
            && let Ok(bytes) = std::fs::read(root.join(key.as_ref()))
        {
            return Some(bytes);
        }
        if let Some((file, index)) = &self.files
            && let Some(&(at, size)) = index.get(key.as_ref())
        {
            let mut data = vec![0; size];
            file.read_exact_at(&mut data, at)?;
            return Some(data);
        }
        let hash = hash(&key);
        self.packages.iter().find_map(|p| p.read(hash))
    }

    pub fn exists(&self, path: &str) -> bool {
        let key = normalize(path);
        if self.ask.is_some() {
            return self.hd(&key).is_some() || self.read(&key).is_some();
        }
        if self.loose.contains_key(key.as_ref()) {
            return true;
        }
        if let Some(root) = &self.client_root
            && root.join(key.as_ref()).is_file()
        {
            return true;
        }
        if self.copy(&key).is_some()
            || self
                .files
                .as_ref()
                .is_some_and(|(_, files)| files.contains_key(key.as_ref()))
        {
            return true;
        }
        let h = hash(&key);
        self.packages.iter().any(|p| p.contains(h))
    }
}

impl Hd {
    /// For a screen of two pixels to one of the original's: without the levels finer than that.
    /// Its sizes, then its blocks.
    pub fn to_bytes(&self) -> Vec<u8> {
        let (mut w, mut h, mut border, mut from) = (self.width, self.height, self.border, 0);
        while w - 2 * border >= 4 * self.original.0 && (w | h | border).is_multiple_of(2) {
            from += (w.div_ceil(4) * h.div_ceil(4) * 16) as usize;
            (w, h, border) = (w / 2, h / 2, border / 2);
        }
        let sizes = [w, h, border, self.original.0, self.original.1];
        let mut out = sizes.map(u32::to_le_bytes).concat();
        out.extend(&self.data[from..]);
        out
    }

    /// Its level of 32 texels or more a side, alone, for [`Vfs::glimpse`].
    pub fn to_small_bytes(&self) -> Option<Vec<u8>> {
        let (w, h) = self.original;
        let down = (w.min(h) / 32).max(1).ilog2();
        let level = ((self.width - 2 * self.border) / w).ilog2() + down;
        let size = |l: u32| ((self.width >> l).max(1), (self.height >> l).max(1));
        let long = |(w, h): (u32, u32)| (w.div_ceil(4) * h.div_ceil(4) * 16) as usize;
        let from: usize = (0..level).map(|l| long(size(l))).sum();
        let (across, high) = size(level);
        let sizes = [across, high, self.border >> level, w >> down, h >> down];
        let mut out = sizes.map(u32::to_le_bytes).concat();
        out.extend(self.data.get(from..from + long((across, high)))?);
        Some(out)
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (sizes, data) = bytes.split_at_checked(20)?;
        let n = |i: usize| u32::from_le_bytes(sizes.as_chunks::<4>().0[i]);
        Some(Self {
            width: n(0),
            height: n(1),
            border: n(2),
            original: (n(3), n(4)),
            data: data.to_vec(),
        })
    }

    /// A level's size and its pixels, for a processor to draw with: it would unpack a BC7 texel
    /// each time it reads one.
    pub fn unpacked(&self, level: u32) -> Option<(u32, u32, Vec<u8>)> {
        let size = |n: u32| (n >> level).max(1);
        let finer = (0..level).map(|l| Self::level_len(self.width, self.height, l));
        let (across, down) = (size(self.width), size(self.height));
        let data = self.data.get(finer.sum()..)?;
        Some((across, down, unpack((across, down), data)))
    }

    /// The level as big as the original.
    fn original_level(width: u32, border: u32, original: (u32, u32)) -> u32 {
        ((width - 2 * border) / original.0).ilog2()
    }

    /// The bytes of a level's blocks.
    fn level_len(width: u32, height: u32, level: u32) -> usize {
        let blocks = |n: u32| (n >> level).max(1).div_ceil(4) as usize;
        blocks(width) * blocks(height) * 16
    }

    fn shrunk(&self) -> Option<crate::tex::Rgba> {
        let level = Self::original_level(self.width, self.border, self.original);
        let (across, _, whole) = self.unpacked(level)?;
        Some(within(whole, across, self.border >> level, self.original))
    }
}

/// The pixels of a picture's BC7 blocks.
fn unpack((across, down): (u32, u32), data: &[u8]) -> Vec<u8> {
    let wide = across.next_multiple_of(4) as usize;
    let mut whole = vec![0; wide * down.next_multiple_of(4) as usize * 4];
    let count = (across.div_ceil(4) * down.div_ceil(4)) as usize;
    let blocks = data.as_chunks::<16>().0.iter();
    for (i, block) in blocks.take(count).enumerate() {
        let (x, y) = (i % (wide / 4) * 4, i / (wide / 4) * 4);
        bcdec_rs::bc7(block, &mut whole[(y * wide + x) * 4..], wide * 4);
    }
    let row = across as usize * 4;
    if wide != across as usize {
        for y in 1..down as usize {
            whole.copy_within(y * wide * 4..y * wide * 4 + row, y * row);
        }
    }
    whole.truncate(row * down as usize);
    whole
}

/// The picture inside its border of `edge` texels.
fn within(whole: Vec<u8>, across: u32, edge: u32, (width, height): (u32, u32)) -> crate::tex::Rgba {
    let (wide, edge) = (across as usize, edge as usize);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in edge..edge + height as usize {
        pixels.extend_from_slice(&whole[(y * wide + edge) * 4..][..width as usize * 4]);
    }
    crate::tex::Rgba {
        width,
        height,
        pixels,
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
        let mut entries: Vec<(u32, u32, u32)> = index
            .as_chunks::<16>()
            .0
            .iter()
            .map(|e| {
                let n = |i: usize| u32::from_le_bytes(e[i..i + 4].try_into().unwrap());
                (n(0), n(4), n(8))
            })
            .collect();
        entries.sort_unstable_by_key(|&(h, _, _)| h);
        Ok(Self {
            file: SyncFile::new(file),
            entries,
        })
    }

    fn find(&self, hash: u32) -> Option<(u32, u32)> {
        let i = self
            .entries
            .binary_search_by_key(&hash, |&(h, _, _)| h)
            .ok()?;
        let (_, offset, size) = self.entries[i];
        Some((offset, size))
    }

    fn contains(&self, hash: u32) -> bool {
        self.entries
            .binary_search_by_key(&hash, |&(h, _, _)| h)
            .is_ok()
    }

    fn read(&self, hash: u32) -> Option<Vec<u8>> {
        let (offset, size) = self.find(hash)?;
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
            out.insert(normalize(&rel.to_string_lossy()).into_owned(), path);
        }
    }
    Ok(())
}

fn normalize(path: &str) -> Cow<'_, str> {
    let trimmed = path.trim();
    if !trimmed.starts_with("./")
        && !trimmed.starts_with('/')
        && !trimmed
            .bytes()
            .any(|b| b == b'\\' || b.is_ascii_uppercase())
    {
        return Cow::Borrowed(trimmed);
    }
    let mut s = trimmed.replace('\\', "/");
    s.make_ascii_lowercase();
    let stripped = s.trim_start_matches("./").trim_start_matches('/');
    if stripped.len() == s.len() {
        Cow::Owned(s)
    } else {
        Cow::Owned(stripped.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_in_parts_reads_like_the_whole_one() {
        let dir = std::env::temp_dir().join(format!("fetih-parts-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        let whole: Vec<u8> = (0..100).collect();
        let mut list = "parts\n".to_string();
        for (name, range) in [("a", 0..10), ("b", 10..11), ("c", 11..100)] {
            list += &format!("{name} {}\n", range.len());
            std::fs::write(dir.join("parts").join(name), &whole[range]).unwrap();
        }
        std::fs::write(dir.join("blob.parts"), list).unwrap();
        let blob = Blob::open(&dir, "blob").unwrap();
        for from in 0..=100 {
            for to in from..=100 {
                let mut read = vec![0; to - from];
                blob.read_exact_at(&mut read, from as u64).unwrap();
                assert_eq!(read, whole[from..to]);
            }
        }
        assert!(blob.read_exact_at(&mut [0; 2], 99).is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
