//! Textures redrawn at twice their size by Real-ESRGAN (`realesrgan-x4plus`), kept on disk.
//! A texture without one is shown as it is and queued; the upscaler runs in the background
//! and the copy replaces the original once it's written.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use tq::Vfs;
use tq::tex::Rgba;

/// The anime models flatten the painted ground into plastic; x4plus keeps its grain.
const MODEL: &str = "realesrgan-x4plus";
/// A 256² tile takes about 1.5 s on an M1, over 20 s for 16 beside the running game, and
/// each run loads the model again (about 1 s): small batches show up a few at a time.
const BATCH: usize = 4;
/// Texels a ground tile borrows from each neighbour, so the model sees across the seam.
const MARGIN: u32 = 24;

/// A texture to upscale, with `margin` texels of its surroundings around it.
struct Job {
    path: String,
    img: Rgba,
    margin: u32,
}

pub struct Hd {
    pub cache: Cache,
    /// Paths whose copy has just been written.
    pub done: Receiver<String>,
}

/// Reads copies and queues misses; the loader threads each hold one.
#[derive(Clone)]
pub struct Cache {
    dir: PathBuf,
    queue: Sender<Job>,
    pending: Arc<AtomicUsize>,
    enabled: Arc<AtomicBool>,
    /// Ground tiles' 3×3 neighbourhoods, row by row, themselves in the middle.
    around: Arc<Mutex<HashMap<String, [Option<String>; 9]>>>,
}

impl Hd {
    /// Upscales with the Real-ESRGAN build in `~/Developer/realesrgan`, if it's there.
    pub fn start() -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let tool = home.join("Developer/realesrgan");
        let bin = tool.join("realesrgan-ncnn-vulkan");
        if !bin.exists() {
            return None;
        }
        let (queue, jobs) = channel();
        let (finished, done) = channel();
        let cache = Cache {
            dir: home.join("Library/Caches/fetih/hd"),
            queue,
            pending: Arc::new(AtomicUsize::new(0)),
            enabled: Arc::new(AtomicBool::new(true)),
            around: Default::default(),
        };
        let (dir, pending) = (cache.dir.clone(), cache.pending.clone());
        std::thread::spawn(move || run(&bin, &tool.join("models"), &dir, jobs, finished, pending));
        Some(Self { cache, done })
    }
}

impl Cache {
    pub fn enable(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }

    /// The upscaled copy, twice the original's size.
    pub fn load(&self, path: &str) -> Option<Rgba> {
        if !self.enabled.load(Ordering::SeqCst) {
            return None;
        }
        let img = image::open(cache_path(&self.dir, path)).ok()?.to_rgba8();
        Some(Rgba { width: img.width(), height: img.height(), pixels: img.into_raw() })
    }

    /// Tells which tiles lie around a ground tile, before it's first loaded.
    pub fn surround(&self, path: &str, grid: [Option<String>; 9]) {
        self.around.lock().unwrap().entry(path.to_string()).or_insert(grid);
    }

    pub fn request(&self, vfs: &Vfs, path: &str, img: &Rgba) {
        // Below 8 texels the model has nothing to work with and pads it into a smear.
        if img.width < 8 || img.height < 8 || !self.enabled.load(Ordering::SeqCst) {
            return;
        }
        let grid = self.around.lock().unwrap().get(path).cloned();
        let job = match grid {
            Some(grid) => Job { path: path.to_string(), img: bordered(vfs, img, &grid), margin: MARGIN },
            None => Job { path: path.to_string(), img: img.clone(), margin: 0 },
        };
        self.pending.fetch_add(1, Ordering::SeqCst);
        let _ = self.queue.send(job);
    }

    /// Textures queued or being upscaled.
    pub fn pending(&self) -> usize {
        self.pending.load(Ordering::SeqCst)
    }
}

fn cache_path(dir: &Path, path: &str) -> PathBuf {
    let key = path.replace('\\', "/").to_ascii_lowercase();
    dir.join(format!("{}.png", key.trim_start_matches('/')))
}

fn run(
    bin: &Path,
    models: &Path,
    dir: &Path,
    jobs: Receiver<Job>,
    finished: Sender<String>,
    pending: Arc<AtomicUsize>,
) {
    let work = dir.join(".work");
    let mut seen = HashSet::new();
    while let Ok(first) = jobs.recv() {
        let mut batch = vec![first];
        while batch.len() < BATCH
            && let Ok(job) = jobs.try_recv()
        {
            batch.push(job);
        }
        let total = batch.len();
        batch.retain(|j| seen.insert(j.path.clone()) && !cache_path(dir, &j.path).exists());
        pending.fetch_sub(total - batch.len(), Ordering::SeqCst);
        if batch.is_empty() {
            continue;
        }
        let (input, output) = (work.join("in"), work.join("out"));
        let _ = std::fs::remove_dir_all(&work);
        let ok = std::fs::create_dir_all(&input).is_ok() && std::fs::create_dir_all(&output).is_ok();
        for (i, job) in batch.iter().enumerate() {
            let img = bleed(&job.img);
            let _ = image::RgbaImage::from_raw(img.width, img.height, img.pixels)
                .map(|img| img.save(input.join(format!("{i}.png"))));
        }
        let run = Command::new(bin)
            .args(["-n", MODEL, "-s", "4", "-f", "png"])
            .arg("-m")
            .arg(models)
            .arg("-i")
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .output();
        let status = ok && run.as_ref().is_ok_and(|o| o.status.success());
        if !status {
            let why = run.map_or_else(|e| e.to_string(), |o| String::from_utf8_lossy(&o.stderr).into_owned());
            eprintln!("upscaler failed: {}", why.lines().filter(|l| !l.ends_with('%')).last().unwrap_or(""));
        }
        for (i, Job { path, img, margin }) in batch.iter().enumerate() {
            if status && let Ok(big) = image::open(output.join(format!("{i}.png"))) {
                let (w, h) = (img.width - 2 * margin, img.height - 2 * margin);
                let big = image::imageops::crop_imm(&big.to_rgba8(), margin * 4, margin * 4, w * 4, h * 4)
                    .to_image();
                let half = image::imageops::resize(&big, w * 2, h * 2, image::imageops::FilterType::Lanczos3);
                if !matches(&half, img, *margin) {
                    eprintln!("upscaler gave {path} another picture; keeping the original");
                    pending.fetch_sub(1, Ordering::SeqCst);
                    continue;
                }
                let to = cache_path(dir, path);
                let tmp = to.with_extension("tmp");
                let saved = to.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok())
                    && half.save_with_format(&tmp, image::ImageFormat::Png).is_ok()
                    && std::fs::rename(&tmp, &to).is_ok();
                if saved {
                    let _ = finished.send(path.clone());
                }
            }
            pending.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Whether the copy, shrunk back, looks like the original. Once a tile came back as another
/// tile's picture; this keeps such a copy out of the cache.
fn matches(copy: &image::RgbaImage, img: &Rgba, margin: u32) -> bool {
    let (w, h) = (img.width - 2 * margin, img.height - 2 * margin);
    let original = image::RgbaImage::from_raw(img.width, img.height, img.pixels.clone())
        .map(|o| image::imageops::crop_imm(&o, margin, margin, w, h).to_image());
    let Some(original) = original else { return false };
    // Compared at a quarter size: a wrong picture still stands out, thin lines blurred
    // by the round trip don't.
    let (cw, ch) = ((w / 4).max(2), (h / 4).max(2));
    let coarse = |i: &image::RgbaImage| image::imageops::resize(i, cw, ch, image::imageops::FilterType::Triangle);
    let (a, b) = (coarse(copy), coarse(&original));
    let (mut diff, mut n) = (0u64, 0u64);
    for (p, o) in a.pixels().zip(b.pixels()) {
        if o[3] < 128 {
            continue;
        }
        diff += (0..3).map(|c| (p[c] as i32 - o[c] as i32).unsigned_abs() as u64).sum::<u64>();
        n += 3;
    }
    n == 0 || (diff as f64 / n as f64) < 12.0
}

/// The tile with `MARGIN` texels of its neighbours around it; edges without one repeat.
fn bordered(vfs: &Vfs, img: &Rgba, grid: &[Option<String>; 9]) -> Rgba {
    let tiles: Vec<Option<Rgba>> = grid
        .iter()
        .enumerate()
        .map(|(i, path)| {
            if i == 4 {
                return Some(img.clone());
            }
            let t = vfs.read(path.as_ref()?).and_then(|d| tq::tex::decode(&d).ok())?;
            (t.width == img.width && t.height == img.height).then_some(t)
        })
        .collect();
    let (w, h, m) = (img.width as i32, img.height as i32, MARGIN as i32);
    let (bw, bh) = (w + 2 * m, h + 2 * m);
    let mut pixels = vec![0u8; (bw * bh * 4) as usize];
    for y in 0..bh {
        for x in 0..bw {
            let (sx, sy) = (x - m, y - m);
            let (cx, cy) = (sx.div_euclid(w), sy.div_euclid(h));
            let (tile, tx, ty) = match &tiles[((cy + 1) * 3 + cx + 1) as usize] {
                Some(t) => (t, sx.rem_euclid(w), sy.rem_euclid(h)),
                None => (img, sx.clamp(0, w - 1), sy.clamp(0, h - 1)),
            };
            let from = ((ty * w + tx) * 4) as usize;
            let to = ((y * bw + x) * 4) as usize;
            pixels[to..to + 4].copy_from_slice(&tile.pixels[from..from + 4]);
        }
    }
    Rgba { width: bw as u32, height: bh as u32, pixels }
}

/// Spreads the colour of visible texels into the transparent ones around them, so the model
/// doesn't pull the (usually black) colour of empty texels into the edges it redraws.
fn bleed(img: &Rgba) -> Rgba {
    let (w, h) = (img.width as i32, img.height as i32);
    let mut px = img.pixels.clone();
    let mut known: Vec<bool> = px.chunks_exact(4).map(|p| p[3] > 0).collect();
    for _ in 0..8 {
        let mut next = known.clone();
        let mut out = px.clone();
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if known[i] {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut n = 0;
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let j = (ny * w + nx) as usize;
                    if known[j] {
                        for c in 0..3 {
                            sum[c] += px[j * 4 + c] as u32;
                        }
                        n += 1;
                    }
                }
                if n > 0 {
                    for c in 0..3 {
                        out[i * 4 + c] = (sum[c] / n) as u8;
                    }
                    next[i] = true;
                }
            }
        }
        px = out;
        known = next;
    }
    Rgba { width: img.width, height: img.height, pixels: px }
}
