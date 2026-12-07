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
/// Texels of the neighbours a ground tile's copy keeps around it, so filtering at its edge
/// reads what's really next to it: clamped there, the tiles showed a line where they met.
const BORDER: u32 = 4;

/// A texture to upscale, with `margin` texels of its surroundings around it.
#[derive(Clone)]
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

    /// The upscaled copy: twice the original's size, a ground tile's with a `BORDER` of its
    /// neighbours around that.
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
    // A run can leave an image out, or the guard turn one down; each gets two more tries.
    let mut retry: Vec<Job> = Vec::new();
    let mut tries: HashMap<String, u32> = HashMap::new();
    loop {
        let first = match retry.pop() {
            Some(job) => job,
            None => match jobs.recv() {
                Ok(job) => job,
                Err(_) => return,
            },
        };
        let mut batch = vec![first];
        while batch.len() < BATCH
            && let Some(job) = retry.pop()
        {
            batch.push(job);
        }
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
        for (i, job) in batch.into_iter().enumerate() {
            let Job { path, img, margin } = &job;
            let mut saved = false;
            if status && let Ok(big) = image::open(output.join(format!("{i}.png"))) {
                let (w, h) = (img.width - 2 * margin, img.height - 2 * margin);
                // Shrunk with its border, then cut: shrinking after the cut would clamp the
                // filter at the edge, and neighbours wouldn't meet.
                let whole = image::imageops::resize(
                    &big.to_rgba8(),
                    img.width * 2,
                    img.height * 2,
                    image::imageops::FilterType::Lanczos3,
                );
                let border = if *margin > 0 { BORDER } else { 0 };
                let half = image::imageops::crop_imm(
                    &whole,
                    margin * 2 - border,
                    margin * 2 - border,
                    w * 2 + 2 * border,
                    h * 2 + 2 * border,
                )
                .to_image();
                let inner = image::imageops::crop_imm(&half, border, border, w * 2, h * 2).to_image();
                if matches(&inner, img, *margin) {
                    let to = cache_path(dir, path);
                    let tmp = to.with_extension("tmp");
                    saved = to.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok())
                        && half.save_with_format(&tmp, image::ImageFormat::Png).is_ok()
                        && std::fs::rename(&tmp, &to).is_ok();
                } else {
                    eprintln!("upscaler gave {path} another picture");
                }
            }
            let tried = tries.entry(path.clone()).or_default();
            if saved {
                let _ = finished.send(path.clone());
            } else if *tried < 2 {
                *tried += 1;
                seen.remove(path);
                retry.push(job);
                continue;
            }
            pending.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Whether the copy, shrunk back, looks like the original. Once a tile came back as another
/// tile's picture; this keeps such a copy out of the cache. A difference alone can't tell:
/// busy tiles' copies shift their colours further than some wrong pictures differ.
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
    let luma = |p: &image::Rgba<u8>| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
    let pairs: Vec<(f64, f64)> = a.pixels().zip(b.pixels()).filter(|(_, o)| o[3] >= 128).map(|(p, o)| (luma(p), luma(o))).collect();
    if pairs.is_empty() {
        return true;
    }
    let n = pairs.len() as f64;
    let diff = pairs.iter().map(|(p, o)| (p - o).abs()).sum::<f64>() / n;
    let (mp, mo) = (pairs.iter().map(|x| x.0).sum::<f64>() / n, pairs.iter().map(|x| x.1).sum::<f64>() / n);
    let cov = pairs.iter().map(|(p, o)| (p - mp) * (o - mo)).sum::<f64>();
    let vp = pairs.iter().map(|(p, _)| (p - mp).powi(2)).sum::<f64>();
    let vo = pairs.iter().map(|(_, o)| (o - mo).powi(2)).sum::<f64>();
    let corr = cov / (vp * vo).sqrt().max(1e-9);
    // Copies follow their original's light and dark at 0.96 or better; another picture
    // doesn't. A nearly flat tile has no pattern to follow, so there it's the difference.
    let flat = (vo / n).sqrt() < 4.0;
    if flat { diff < 10.0 } else { corr > 0.6 }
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
    let level = level(img, &tiles);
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
            let shift = level(sx, sy);
            for c in 0..3 {
                pixels[to + c] = (pixels[to + c] as f32 + shift[c]).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    Rgba { width: bw as u32, height: bh as u32, pixels }
}

/// Texels over which a seam's tone step is spread, each side.
const LEVEL: f32 = 48.0;

/// The tiles were painted with tone steps where they meet. Along each edge with a neighbour,
/// the smoothed difference between the two is split: this side takes half, fading in over
/// `LEVEL` texels, the neighbour's border the other half; the neighbour's own copy does the
/// same from its side, so both arrive at the middle. Detail along the edge is left alone.
/// Returns the shift for a texel at (x, y), in the tile's coordinates.
fn level(img: &Rgba, tiles: &[Option<Rgba>]) -> impl Fn(i32, i32) -> [f32; 3] {
    let (w, h) = (img.width as i32, img.height as i32);
    let px = |t: &Rgba, x: i32, y: i32| {
        let i = ((y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) * 4) as usize;
        [t.pixels[i] as f32, t.pixels[i + 1] as f32, t.pixels[i + 2] as f32]
    };
    let smooth = |d: Vec<[f32; 3]>| {
        let mut d = d;
        for _ in 0..3 {
            let prev = d.clone();
            for (i, v) in d.iter_mut().enumerate() {
                let lo = i.saturating_sub(8);
                let hi = (i + 9).min(prev.len());
                let n = (hi - lo) as f32;
                *v = [0, 1, 2].map(|c| prev[lo..hi].iter().map(|p| p[c]).sum::<f32>() / n);
            }
        }
        d
    };
    // Half the step at each edge: left, right, top, bottom, along the edge.
    let step = |n: usize, edge: &dyn Fn(i32) -> ([f32; 3], [f32; 3])| {
        tiles[n].as_ref().map(|_| {
            let len = if n == 3 || n == 5 { h } else { w };
            smooth((0..len).map(|i| {
                let (mine, theirs) = edge(i);
                [0, 1, 2].map(|c| (theirs[c] - mine[c]) / 2.0)
            }).collect())
        })
    };
    let left = step(3, &|y| (px(img, 0, y), px(tiles[3].as_ref().unwrap(), w - 1, y)));
    let right = step(5, &|y| (px(img, w - 1, y), px(tiles[5].as_ref().unwrap(), 0, y)));
    let top = step(1, &|x| (px(img, x, 0), px(tiles[1].as_ref().unwrap(), x, h - 1)));
    let bottom = step(7, &|x| (px(img, x, h - 1), px(tiles[7].as_ref().unwrap(), x, 0)));
    move |x: i32, y: i32| {
        let fade = |d: f32| (1.0 - d / LEVEL).clamp(0.0, 1.0).powi(2);
        let mut out = [0.0f32; 3];
        let mut add = |edge: &Option<Vec<[f32; 3]>>, along: i32, dist: f32, sign: f32| {
            if let Some(e) = edge {
                let v = e[along.clamp(0, e.len() as i32 - 1) as usize];
                let f = fade(dist) * sign;
                for c in 0..3 {
                    out[c] += v[c] * f;
                }
            }
        };
        // Inside the tile it moves toward the middle; past the edge, in the neighbour's
        // border, the neighbour moves toward it.
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        add(&left, y, fx.abs(), if x >= 0 { 1.0 } else { -1.0 });
        add(&right, y, (w as f32 - fx).abs(), if x < w { 1.0 } else { -1.0 });
        add(&top, x, fy.abs(), if y >= 0 { 1.0 } else { -1.0 });
        add(&bottom, x, (h as f32 - fy).abs(), if y < h { 1.0 } else { -1.0 });
        out
    }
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
