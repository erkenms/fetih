//! Textures redrawn at twice their size by Real-ESRGAN (`realesrgan-x4plus`), kept on disk.
//! Upscaling takes about 1.5 s a tile, so it runs in the background: when a map loads, all its
//! ground tiles and objects are queued, nearest first, and whatever comes on screen without a
//! copy goes ahead of them; a copy replaces the original as soon as it's written.
//! `--upscale` fills the cache ahead of play.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use tq::Vfs;
use tq::tex::Rgba;

/// The anime models flatten the painted ground into plastic; x4plus keeps its grain.
const MODEL: &str = "realesrgan-x4plus";
/// A ground tile with its margin (304²) takes about 3.5 s on an M1, and each run loads the
/// model again: what's on screen goes in small batches so it shows up a few at a time, the
/// rest of the map in bigger ones.
const BATCH: usize = 4;
const BACKGROUND_BATCH: usize = 8;
/// Texels a ground tile borrows from each neighbour, so the model sees across the seam.
const MARGIN: u32 = 24;
/// Texels of the neighbours a ground tile's copy keeps around it, so filtering at its edge
/// reads what's really next to it: clamped there, the tiles showed a line where they met.
const BORDER: u32 = 4;

/// A ground tile's 3×3 neighbourhood, row by row, itself in the middle: each neighbour, and
/// how much of the tone step between them this tile takes: half when the neighbour takes the
/// other half, all of it when the neighbour is used elsewhere too and can't, none when this
/// tile is the one used in several places.
type Grid = [Option<(String, f32)>; 9];

/// What a map shows: its ground tiles, row by row, and its objects' frames with the tile
/// each stands on, and the tile to start from.
pub struct MapTextures {
    pub width: i32,
    pub height: i32,
    pub tiles: Vec<Option<String>>,
    pub objects: Vec<(String, (i32, i32))>,
    pub from: (i32, i32),
}

#[derive(Default)]
struct Queue {
    /// Asked for by what's on screen; the newest first.
    now: Vec<String>,
    /// The map, nearest first.
    later: VecDeque<String>,
    busy: usize,
    /// Of the batch being made, how many were on screen.
    busy_now: usize,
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
    queue: Arc<(Mutex<Queue>, Condvar)>,
    enabled: Arc<AtomicBool>,
    around: Arc<Mutex<HashMap<String, Grid>>>,
}

impl Hd {
    /// Upscales with the Real-ESRGAN build in `~/Developer/realesrgan`, if it's there.
    pub fn start(vfs: Arc<Vfs>) -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let tool = home.join("Developer/realesrgan");
        let bin = tool.join("realesrgan-ncnn-vulkan");
        if !bin.exists() {
            return None;
        }
        let (finished, done) = channel();
        let cache = Cache {
            dir: home.join("Library/Caches/fetih/hd"),
            queue: Default::default(),
            enabled: Arc::new(AtomicBool::new(true)),
            around: Default::default(),
        };
        let worker = cache.clone();
        std::thread::spawn(move || run(&bin, &tool.join("models"), &worker, &vfs, finished));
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

    /// Puts a texture on screen without a copy ahead of everything else.
    pub fn request(&self, path: &str) {
        if !self.enabled.load(Ordering::SeqCst) {
            return;
        }
        let (queue, wake) = &*self.queue;
        let mut q = queue.lock().unwrap();
        q.now.retain(|p| p != path);
        q.now.push(path.to_string());
        wake.notify_one();
    }

    /// Queues a map's tiles and objects in place of the last map's. A tile used once is
    /// made to meet its neighbours; one used in several places is seen beside the neighbours
    /// it has most often, and left as painted.
    pub fn map(&self, m: &MapTextures) {
        let at = |x: i32, y: i32| {
            ((0..m.width).contains(&x) && (0..m.height).contains(&y))
                .then(|| m.tiles[(y * m.width + x) as usize].as_deref())
                .flatten()
        };
        // Each tile's places, and each side's neighbours with how often.
        let mut sides: HashMap<&str, (u32, [HashMap<&str, u32>; 9])> = HashMap::new();
        let mut nearest: HashMap<&str, i32> = HashMap::new();
        let distance = |(x, y): (i32, i32)| (x - m.from.0).abs().max((y - m.from.1).abs());
        for y in 0..m.height {
            for x in 0..m.width {
                let Some(path) = at(x, y) else { continue };
                let entry = sides.entry(path).or_default();
                entry.0 += 1;
                for i in 0..9 {
                    if let Some(n) = at(x + i as i32 % 3 - 1, y + i as i32 / 3 - 1) {
                        *entry.1[i].entry(n).or_default() += 1;
                    }
                }
                let d = nearest.entry(path).or_insert(i32::MAX);
                *d = (*d).min(distance((x, y)));
            }
        }
        let mut around = HashMap::new();
        for (path, (uses, neighbours)) in &sides {
            let grid: Grid = std::array::from_fn(|i| {
                let (n, _) = neighbours[i].iter().max_by_key(|(n, count)| (**count, *n))?;
                let share = match (*uses, sides[n].0) {
                    (1, 1) => 0.5,
                    (1, _) => 1.0,
                    _ => 0.0,
                };
                Some((n.to_string(), share))
            });
            around.insert(path.to_string(), grid);
        }
        let mut order: Vec<(i32, String)> = nearest.iter().map(|(p, d)| (*d, p.to_string())).collect();
        order.extend(m.objects.iter().map(|(path, tile)| (distance(*tile), path.clone())));
        order.sort_by_key(|(d, _)| *d);
        let mut seen = std::collections::HashSet::new();
        let later: VecDeque<String> = order
            .into_iter()
            .map(|(_, p)| p)
            .filter(|p| seen.insert(p.clone()) && !cache_path(&self.dir, p).exists())
            .collect();
        *self.around.lock().unwrap() = around;
        let (queue, wake) = &*self.queue;
        queue.lock().unwrap().later = later;
        wake.notify_one();
    }

    /// Textures queued or being upscaled.
    pub fn pending(&self) -> usize {
        let q = self.queue.0.lock().unwrap();
        q.now.len() + q.later.len() + q.busy
    }

    /// Textures on screen waiting for their copy, with whatever batch is running.
    pub fn on_screen(&self) -> usize {
        let q = self.queue.0.lock().unwrap();
        q.now.len() + q.busy_now
    }
}

fn cache_path(dir: &Path, path: &str) -> PathBuf {
    let key = path.replace('\\', "/").to_ascii_lowercase();
    dir.join(format!("{}.png", key.trim_start_matches('/')))
}

/// A texture to upscale, with `margin` texels of its surroundings around it.
struct Job {
    path: String,
    img: Rgba,
    margin: u32,
}

/// Takes up to a batch: what's on screen first, newest first, then the map in order.
fn next_batch(cache: &Cache) -> Vec<String> {
    let (queue, wake) = &*cache.queue;
    let mut q = queue.lock().unwrap();
    while q.now.is_empty() && q.later.is_empty() {
        q = wake.wait(q).unwrap();
    }
    let size = if q.now.is_empty() { BACKGROUND_BATCH } else { BATCH };
    let mut batch = Vec::new();
    let mut from_now = 0;
    while batch.len() < size {
        let (path, now) = match q.now.pop() {
            Some(path) => (path, true),
            None => match q.later.pop_front() {
                Some(path) => (path, false),
                None => break,
            },
        };
        if !batch.contains(&path) && !cache_path(&cache.dir, &path).exists() {
            batch.push(path);
            from_now += now as usize;
        }
    }
    q.busy = batch.len();
    q.busy_now = from_now;
    batch
}

fn run(bin: &Path, models: &Path, cache: &Cache, vfs: &Vfs, finished: Sender<String>) {
    let dir = &cache.dir;
    // Each process its own: the game and `--upscale` can run at once.
    let work = dir.join(format!(".work-{}", std::process::id()));
    // A run can leave an image out, or the guard turn one down; each gets two more tries.
    let mut tries: HashMap<String, u32> = HashMap::new();
    loop {
        let batch: Vec<Job> = next_batch(cache)
            .into_iter()
            .filter(|path| tries.get(path).is_none_or(|&n| n < 3))
            .filter_map(|path| {
                let img = vfs.read(&path).and_then(|d| tq::tex::decode(&d).ok())?;
                // Below 8 texels the model has nothing to work with and pads it into a smear.
                if img.width < 8 || img.height < 8 {
                    return None;
                }
                let grid = cache.around.lock().unwrap().get(&path).cloned();
                Some(match grid {
                    Some(grid) => Job { img: bordered(vfs, &img, &grid), path, margin: MARGIN },
                    None => Job { path, img, margin: 0 },
                })
            })
            .collect();
        if batch.is_empty() {
            {
            let mut q = cache.queue.0.lock().unwrap();
            q.busy = 0;
            q.busy_now = 0;
        }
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
            // Measured on an M1: 12% faster than the defaults.
            .args(["-n", MODEL, "-s", "4", "-f", "png", "-t", "400", "-j", "2:2:2"])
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
                    let tmp = to.with_extension(format!("{}.tmp", std::process::id()));
                    saved = to.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok())
                        && half.save_with_format(&tmp, image::ImageFormat::Png).is_ok()
                        && std::fs::rename(&tmp, &to).is_ok();
                } else {
                    eprintln!("upscaler gave {path} another picture");
                }
            }
            if saved {
                let _ = finished.send(path.clone());
            } else {
                *tries.entry(path.clone()).or_default() += 1;
                cache.queue.0.lock().unwrap().now.insert(0, path.clone());
            }
        }
        {
            let mut q = cache.queue.0.lock().unwrap();
            q.busy = 0;
            q.busy_now = 0;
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
fn bordered(vfs: &Vfs, img: &Rgba, grid: &Grid) -> Rgba {
    let tiles: Vec<Option<(Rgba, f32)>> = grid
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (path, share) = n.as_ref()?;
            if i == 4 {
                return Some((img.clone(), 0.0));
            }
            let t = vfs.read(path).and_then(|d| tq::tex::decode(&d).ok())?;
            (t.width == img.width && t.height == img.height).then_some((t, *share))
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
                Some((t, _)) => (t, sx.rem_euclid(w), sy.rem_euclid(h)),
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
/// The largest tone step leveled, in levels of 255.
const STEP: f32 = 16.0;

/// The tiles were painted with tone steps where they meet. Along each edge with a neighbour,
/// the smoothed difference between the two is split: this side takes half, fading in over
/// `LEVEL` texels, the neighbour's border the other half; the neighbour's own copy does the
/// same from its side, so both arrive at the middle. A neighbour that won't move (it's made
/// to fit itself) leaves this side the whole step. Detail along the edge is left alone.
/// Returns the shift for a texel at (x, y), in the tile's coordinates.
fn level(img: &Rgba, tiles: &[Option<(Rgba, f32)>]) -> impl Fn(i32, i32) -> [f32; 3] {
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
    // The step at each edge (left, right, top, bottom) along it, and this side's share.
    let step = |n: usize, edge: &dyn Fn(&Rgba, i32) -> ([f32; 3], [f32; 3])| {
        tiles[n].as_ref().filter(|(_, share)| *share > 0.0).map(|(t, share)| {
            let len = if n == 3 || n == 5 { h } else { w };
            // A painted tone step is a few levels; more is the picture changing there.
            let d = smooth((0..len).map(|i| {
                let (mine, theirs) = edge(t, i);
                [0, 1, 2].map(|c| (theirs[c] - mine[c]).clamp(-STEP, STEP))
            }).collect());
            (d, *share)
        })
    };
    let left = step(3, &|t, y| (px(img, 0, y), px(t, w - 1, y)));
    let right = step(5, &|t, y| (px(img, w - 1, y), px(t, 0, y)));
    let top = step(1, &|t, x| (px(img, x, 0), px(t, x, h - 1)));
    let bottom = step(7, &|t, x| (px(img, x, h - 1), px(t, x, 0)));
    move |x: i32, y: i32| {
        let fade = |d: f32| (1.0 - d / LEVEL).clamp(0.0, 1.0).powi(2);
        let mut out = [0.0f32; 3];
        let mut add = |edge: &Option<(Vec<[f32; 3]>, f32)>, along: i32, dist: f32, inside: bool| {
            if let Some((e, share)) = edge {
                let v = e[along.clamp(0, e.len() as i32 - 1) as usize];
                let f = fade(dist) * if inside { *share } else { share - 1.0 };
                for c in 0..3 {
                    out[c] += v[c] * f;
                }
            }
        };
        // Inside the tile it moves toward the middle; past the edge, in the neighbour's
        // border, the neighbour moves toward it.
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        add(&left, y, fx.abs(), x >= 0);
        add(&right, y, (w as f32 - fx).abs(), x < w);
        add(&top, x, fy.abs(), y >= 0);
        add(&bottom, x, (h as f32 - fy).abs(), y < h);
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
