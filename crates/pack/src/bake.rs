//! Textures redrawn bigger by an AI upscaler (`upscale.py`): maps and 3D models at twice their
//! size, the interface at four times (the model's own), as big as 4K draws them. A copy is kept
//! by what went into the model, in `build/upscale`, so a texture is only ever upscaled once,
//! and a stopped bake goes on where it was.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use image::{RgbaImage, imageops};
use tq::Vfs;
use tq::tex::Rgba;

/// Ground tiles, painted and photographic, keep their grain and gain detail with it.
const MODEL: &str = "4xNomos2_realplksr_dysample.pth";
/// Texels a ground tile borrows from each neighbour, so the model sees across the seam.
const MARGIN: u32 = 24;
/// Textures upscaled between saving copies; the model loads again for each batch, in 2 s.
const BATCH: usize = 200;
/// Texels of the neighbours a ground tile's copy keeps around it, so filtering at its edge
/// reads what's really next to it: clamped there, the tiles showed a line where they met.
const BORDER: u32 = 4;

/// A ground tile's 3×3 neighbourhood, row by row, itself in the middle: each neighbour, and
/// how much of the tone step between them this tile takes: half when the neighbour takes the
/// other half, all of it when the neighbour is used elsewhere too and can't, none when this
/// tile is the one used in several places.
pub type Grid = [Option<(String, f32)>; 9];

/// The neighbourhood each ground tile is upscaled in, from every map it's on (each a row-major
/// grid of tiles and its width). A tile used once is made to meet its neighbours; one used in
/// several places is seen beside the neighbours it has most often, and left as painted.
pub fn grids(maps: &[(&[Option<String>], u32)]) -> HashMap<String, Grid> {
    type Neighbours<'a> = (u32, [HashMap<&'a str, u32>; 9]);
    let mut sides: HashMap<&str, Neighbours<'_>> = HashMap::new();
    for &(tiles, w) in maps {
        let h = tiles.len() as i32 / w as i32;
        let w = w as i32;
        let at = |x: i32, y: i32| {
            ((0..w).contains(&x) && (0..h).contains(&y))
                .then(|| tiles[(y * w + x) as usize].as_deref())
                .flatten()
        };
        for y in 0..h {
            for x in 0..w {
                let Some(path) = at(x, y) else { continue };
                let entry = sides.entry(path).or_default();
                entry.0 += 1;
                for (i, slot) in entry.1.iter_mut().enumerate() {
                    if let Some(n) = at(x + i as i32 % 3 - 1, y + i as i32 / 3 - 1) {
                        *slot.entry(n).or_default() += 1;
                    }
                }
            }
        }
    }
    sides
        .iter()
        .map(|(path, (uses, neighbours))| {
            let grid: Grid = std::array::from_fn(|i| {
                let (n, _) = neighbours[i]
                    .iter()
                    .max_by_key(|(n, count)| (**count, *n))?;
                let share = match (*uses, sides[n].0) {
                    (1, 1) => 0.5,
                    (1, _) => 1.0,
                    _ => 0.0,
                };
                Some((n.to_string(), share))
            });
            (path.to_string(), grid)
        })
        .collect()
}

pub struct Baked {
    /// The copy: bigger than the original, with `border` texels of its neighbours around it.
    pub file: PathBuf,
    pub border: u32,
}

struct Job {
    path: String,
    margin: u32,
    times: u32,
    /// The model's input, and its copies, are kept by this name.
    name: String,
}

/// Upscales the textures (each with its ground grid, if it's a ground tile) that have no copy
/// yet, to `times` their size (2 or 4), and returns every copy there is, by path.
pub fn bake(
    vfs: &Vfs,
    textures: &[(String, Option<Grid>)],
    times: u32,
    tool: &Path,
    cache: &Path,
) -> Result<HashMap<String, Baked>> {
    let (input, output, done) = (cache.join("in"), cache.join("out"), cache.join("done"));
    // A copy in BC7 alone is enough, which is all a build machine without the model has; and a
    // picture refused once is so again.
    let bc7 = cache.join("bc7");
    let copy =
        |name: &str| done.join(name).exists() || bc7.join(name).with_extension("bc7").exists();
    let known = |name: &str| copy(name) || bc7.join(name).with_extension("none").exists();
    for d in [&input, &output, &done] {
        std::fs::create_dir_all(d)?;
    }
    // Maps' copies are named as before copies came in other sizes.
    let salt = if times == 2 {
        MODEL.to_string()
    } else {
        format!("{MODEL} {times}")
    };
    let mut decoded: HashMap<String, Option<Rgba>> = HashMap::new();
    let mut jobs = Vec::new();
    for (path, grid) in textures {
        let Some(img) = decode_cached(vfs, &mut decoded, path).cloned() else {
            continue;
        };
        // Below 8 texels the model has nothing to work with and pads it into a smear.
        if img.width < 8 || img.height < 8 {
            continue;
        }
        let (img, margin) = match grid {
            Some(grid) => (bordered(vfs, &mut decoded, &img, grid), MARGIN),
            None => (img, 0),
        };
        let img = bleed(&img);
        let name = format!("{:016x}.png", fnv(salt.as_bytes(), &img));
        if !known(&name) && !input.join(&name).exists() {
            RgbaImage::from_raw(img.width, img.height, img.pixels)
                .unwrap()
                .save(input.join(&name))?;
        }
        jobs.push(Job {
            path: path.clone(),
            margin,
            times,
            name,
        });
    }

    // Textures with the same pixels share a copy.
    let mut seen = std::collections::HashSet::new();
    let todo: Vec<&Job> = jobs
        .iter()
        .filter(|j| !known(&j.name) && seen.insert(&j.name))
        .collect();
    if !todo.is_empty() {
        println!("{} of {} textures to upscale", todo.len(), jobs.len());
    }
    let started = std::time::Instant::now();
    // In batches, so copies land as they're made and a stopped bake loses little; a batch's
    // copies are finished while the model works on the next.
    let mut last: &[&Job] = &[];
    for (i, batch) in todo.chunks(BATCH).enumerate() {
        let queue: String = batch.iter().map(|j| format!("{}\n", j.name)).collect();
        std::fs::write(cache.join("queue.txt"), queue)?;
        let mut model = Command::new(tool.join("venv/bin/python"))
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("upscale.py"))
            .args([
                cache.join("queue.txt"),
                input.clone(),
                output.clone(),
                tool.join("models").join(MODEL),
            ])
            .spawn()
            .with_context(|| {
                format!(
                    "{} pictures aren't upscaled, and {} has no upscaler",
                    todo.len(),
                    tool.display()
                )
            })?;
        finish_all(last, &input, &output, &done);
        if !model.wait()?.success() {
            bail!("upscale.py failed");
        }
        last = batch;
        let made = (i * BATCH).min(todo.len());
        if made > 0 {
            let left = started.elapsed().as_secs_f64() / made as f64 * (todo.len() - made) as f64;
            println!(
                "{made} of {} upscaled, about {} min left",
                todo.len(),
                (left / 60.0).round()
            );
        }
    }
    finish_all(last, &input, &output, &done);
    Ok(jobs
        .into_iter()
        .filter(|j| copy(&j.name))
        .map(|j| {
            let border = if j.margin > 0 { BORDER } else { 0 };
            (
                j.path,
                Baked {
                    file: done.join(&j.name),
                    border,
                },
            )
        })
        .collect())
}

/// Finishes the model's pictures into copies, on every core.
fn finish_all(jobs: &[&Job], input: &Path, output: &Path, done: &Path) {
    if jobs.is_empty() {
        return;
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let Some(job) =
                    jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let (Ok(img), Ok(big)) = (
                        image::open(input.join(&job.name)),
                        image::open(output.join(&job.name)),
                    ) else {
                        eprintln!("{}: no picture from the model", job.path);
                        continue;
                    };
                    let img = img.to_rgba8();
                    let img = Rgba {
                        width: img.width(),
                        height: img.height(),
                        pixels: img.into_raw(),
                    };
                    match finish(&img, job.margin, job.times, &big.to_rgb8()) {
                        Some(copy) if copy.save(done.join(&job.name)).is_ok() => {
                            let _ = std::fs::remove_file(output.join(&job.name));
                        }
                        Some(_) => eprintln!("{}: can't save its copy", job.path),
                        None => {
                            eprintln!(
                                "{} came back as another picture; it stays as it was",
                                job.path
                            );
                            let kept = done.with_file_name("bc7");
                            let _ = std::fs::create_dir_all(&kept);
                            let none = kept.join(&job.name).with_extension("none");
                            let _ = std::fs::write(none, "");
                        }
                    }
                }
            });
        }
    });
}

/// The model's 4× picture brought to `times` (2 or 4), with the original's alpha, cut down to
/// the texture and its `BORDER`. Shrunk with its margin, then cut: shrinking after the cut
/// would clamp the filter at the edge, and neighbours wouldn't meet.
fn finish(img: &Rgba, margin: u32, times: u32, big: &image::RgbImage) -> Option<RgbaImage> {
    let (w2, h2) = (img.width * times, img.height * times);
    let resized;
    let rgb_in = if big.dimensions() == (w2, h2) {
        big
    } else {
        resized = imageops::resize(big, w2, h2, imageops::FilterType::Lanczos3);
        &resized
    };
    let rgb = keep_tone(rgb_in, img, times);
    let alpha = image::GrayImage::from_raw(
        img.width,
        img.height,
        img.pixels.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
    )?;
    let alpha = imageops::resize(&alpha, w2, h2, imageops::FilterType::CatmullRom);
    let whole = RgbaImage::from_fn(w2, h2, |x, y| {
        let [r, g, b] = rgb.get_pixel(x, y).0;
        image::Rgba([r, g, b, alpha.get_pixel(x, y).0[0]])
    });
    let (w, h) = (img.width - 2 * margin, img.height - 2 * margin);
    let border = if margin > 0 { BORDER } else { 0 };
    let (m, t) = (margin * times, times);
    let copy = imageops::crop_imm(
        &whole,
        m - border,
        m - border,
        w * t + 2 * border,
        h * t + 2 * border,
    )
    .to_image();
    let inner = imageops::crop_imm(&copy, border, border, w * t, h * t).to_image();
    matches(&inner, img, margin).then_some(copy)
}

/// Texels (at 2×) over which the copy's colour is taken from the original's.
const TONE: f32 = 8.0;

/// The copy's detail on the original's colour: the model shifts tones (it lightens sand by 10
/// levels of 255), which would make a map look unlike itself, and unlike a texture without a
/// copy beside it. What's broader than `TONE` comes from the original, finer from the copy.
fn keep_tone(copy: &image::RgbImage, img: &Rgba, times: u32) -> image::RgbImage {
    let (w, h) = copy.dimensions();
    let rgb: Vec<u8> = img
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let original = image::RgbImage::from_raw(img.width, img.height, rgb).unwrap();
    let original = image::DynamicImage::ImageRgb8(imageops::resize(
        &original,
        w,
        h,
        imageops::FilterType::CatmullRom,
    ))
    .to_rgb32f();
    let copy_f = image::DynamicImage::ImageRgb8(copy.clone()).to_rgb32f();
    let tone = TONE * times as f32 / 2.0;
    let (want, have) = (
        imageops::blur(&original, tone),
        imageops::blur(&copy_f, tone),
    );
    image::RgbImage::from_fn(w, h, |x, y| {
        let (c, a, b) = (
            copy_f.get_pixel(x, y).0,
            want.get_pixel(x, y).0,
            have.get_pixel(x, y).0,
        );
        image::Rgb(
            [0, 1, 2].map(|i| ((c[i] + a[i] - b[i]) * 255.0).round().clamp(0.0, 255.0) as u8),
        )
    })
}

fn fnv(salt: &[u8], img: &Rgba) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in salt
        .iter()
        .chain(&img.width.to_le_bytes())
        .chain(&img.height.to_le_bytes())
        .chain(&img.pixels)
    {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    h
}

/// Whether the copy, shrunk back, looks like the original: a copy that came back as another
/// tile's picture stays out. A difference alone can't tell: busy tiles' copies shift their
/// colours further than some wrong pictures differ.
fn matches(copy: &RgbaImage, img: &Rgba, margin: u32) -> bool {
    let (w, h) = (img.width - 2 * margin, img.height - 2 * margin);
    let original = RgbaImage::from_raw(img.width, img.height, img.pixels.clone())
        .map(|o| imageops::crop_imm(&o, margin, margin, w, h).to_image());
    let Some(original) = original else {
        return false;
    };
    // Compared at a quarter size: a wrong picture still stands out, thin lines blurred
    // by the round trip don't.
    let (cw, ch) = ((w / 4).max(2), (h / 4).max(2));
    let coarse = |i: &RgbaImage| imageops::resize(i, cw, ch, imageops::FilterType::Triangle);
    let (a, b) = (coarse(copy), coarse(&original));
    let luma =
        |p: &image::Rgba<u8>| 0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64;
    let pairs: Vec<(f64, f64)> = a
        .pixels()
        .zip(b.pixels())
        .filter(|(_, o)| o[3] >= 128)
        .map(|(p, o)| (luma(p), luma(o)))
        .collect();
    if pairs.is_empty() {
        return true;
    }
    let n = pairs.len() as f64;
    let diff = pairs.iter().map(|(p, o)| (p - o).abs()).sum::<f64>() / n;
    let (mp, mo) = (
        pairs.iter().map(|x| x.0).sum::<f64>() / n,
        pairs.iter().map(|x| x.1).sum::<f64>() / n,
    );
    let cov = pairs.iter().map(|(p, o)| (p - mp) * (o - mo)).sum::<f64>();
    let vp = pairs.iter().map(|(p, _)| (p - mp).powi(2)).sum::<f64>();
    let vo = pairs.iter().map(|(_, o)| (o - mo).powi(2)).sum::<f64>();
    let corr = cov / (vp * vo).sqrt().max(1e-9);
    // Copies follow their original's light and dark at 0.96 or better; another picture
    // doesn't. A nearly flat tile has no pattern to follow, so there it's the difference.
    let flat = (vo / n).sqrt() < 4.0;
    if flat { diff < 10.0 } else { corr > 0.6 }
}

fn decode_cached<'a>(
    vfs: &Vfs,
    cache: &'a mut HashMap<String, Option<Rgba>>,
    path: &str,
) -> Option<&'a Rgba> {
    cache
        .entry(path.to_string())
        .or_insert_with(|| vfs.read(path).and_then(|d| tq::tex::decode(&d).ok()))
        .as_ref()
}

/// The tile with `MARGIN` texels of its neighbours around it; edges without one repeat.
fn bordered(vfs: &Vfs, cache: &mut HashMap<String, Option<Rgba>>, img: &Rgba, grid: &Grid) -> Rgba {
    let tiles: Vec<Option<(Rgba, f32)>> = grid
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let (path, share) = n.as_ref()?;
            if i == 4 {
                return Some((img.clone(), 0.0));
            }
            let t = decode_cached(vfs, cache, path)?;
            (t.width == img.width && t.height == img.height).then_some((t.clone(), *share))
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
    Rgba {
        width: bw as u32,
        height: bh as u32,
        pixels,
    }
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
    fn px_at(t: &Rgba, x: i32, y: i32, w: i32, h: i32) -> [f32; 3] {
        let i = ((y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) * 4) as usize;
        [
            t.pixels[i] as f32,
            t.pixels[i + 1] as f32,
            t.pixels[i + 2] as f32,
        ]
    }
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
    type EdgeFn = fn(&Rgba, &Rgba, i32, i32, i32) -> ([f32; 3], [f32; 3]);
    // The step at each edge (left, right, top, bottom) along it, and this side's share.
    let step = |n: usize, edge: EdgeFn| {
        tiles[n]
            .as_ref()
            .filter(|(_, share)| *share > 0.0)
            .map(|(t, share)| {
                let len = if n == 3 || n == 5 { h } else { w };
                // A painted tone step is a few levels; more is the picture changing there.
                let d = smooth(
                    (0..len)
                        .map(|i| {
                            let (mine, theirs) = edge(img, t, i, w, h);
                            [0, 1, 2].map(|c| (theirs[c] - mine[c]).clamp(-STEP, STEP))
                        })
                        .collect(),
                );
                (d, *share)
            })
    };
    let left = step(3, |a, b, y, w, h| {
        (px_at(a, 0, y, w, h), px_at(b, w - 1, y, w, h))
    });
    let right = step(5, |a, b, y, w, h| {
        (px_at(a, w - 1, y, w, h), px_at(b, 0, y, w, h))
    });
    let top = step(1, |a, b, x, w, h| {
        (px_at(a, x, 0, w, h), px_at(b, x, h - 1, w, h))
    });
    let bottom = step(7, |a, b, x, w, h| {
        (px_at(a, x, h - 1, w, h), px_at(b, x, 0, w, h))
    });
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
    let mut known: Vec<bool> = px.as_chunks::<4>().0.iter().map(|p| p[3] > 0).collect();
    if known.iter().all(|&k| k) {
        return Rgba {
            width: img.width,
            height: img.height,
            pixels: px,
        };
    }
    for _ in 0..8 {
        let mut next = known.clone();
        let mut out = px.clone();
        let mut changed = false;
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) as usize;
                if known[i] {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut n = 0u32;
                for (dx, dy) in [
                    (-1, 0),
                    (1, 0),
                    (0, -1),
                    (0, 1),
                    (-1, -1),
                    (1, -1),
                    (-1, 1),
                    (1, 1),
                ] {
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
                if let Some(r) = sum[0].checked_div(n) {
                    out[i * 4] = r as u8;
                    out[i * 4 + 1] = (sum[1] / n) as u8;
                    out[i * 4 + 2] = (sum[2] / n) as u8;
                    next[i] = true;
                    changed = true;
                }
            }
        }
        px = out;
        known = next;
        if !changed {
            break;
        }
    }
    Rgba {
        width: img.width,
        height: img.height,
        pixels: px,
    }
}
