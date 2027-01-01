//! Numbers drawn with the `CountB<char>` 3D effects (`c3/effect/CountB/Count.c3`, a 64 px quad,
//! tinted by `ColorEnable`), laid out by `CImageStringEx::Show`: each char centred 64 × scale
//! right of the one before, starting at the string's x.

use std::collections::VecDeque;

use glam::Vec2;

use crate::effect::EffectDb;
use crate::gfx::{Frame, Gfx, Vertex};
use tq::Vfs;

const CHAR_PX: f32 = 64.0;

/// `CZoomNum::Add` for a blow: ±30 px off centre; `ResetZoomNunInfo` gives
/// 250 ms shrinking 1.0 → 0.3 while fading in from alpha 32, then 1200 ms rising 80 px while
/// fading out. `CZoomNum::Show` lays the string's x half its width left of the anchor.
const POP_MS: f64 = 250.0;
const RISE_MS: f64 = 1200.0;
const RISE_PX: f32 = 80.0;
const BIG: f32 = 1.0;
const SMALL: f32 = 0.3;
/// Poison comes again and again, so it doesn't pop: smaller than a blow, it fades in on the
/// body, rises a little and is gone before the next bite, a second later.
const POISON_SCALE: f32 = 0.25;
const POISON_MS: f64 = 1000.0;
const POISON_RISE: f32 = 20.0;
const SPREAD: u32 = 30;
/// The same for a critical strike (flag 4): white, grows 1.0 → 1.5 in 500 ms and stays so for
/// 100 more, rising all the while; its digits are half that size, its words 40 px before them.
const CRITICAL_MS: f64 = 600.0;
const CRITICAL_GROWS_MS: f64 = 500.0;
const CRITICAL_WORDS: f32 = 40.0;

/// How far beside its role a number starts.
pub fn aside(rng: &mut crate::Rng) -> f32 {
    rng.below(2 * SPREAD) as f32 - SPREAD as f32
}
/// `CPlayer::Show` hangs a role's numbers this far above its feet, in world pixels.
pub const ABOVE_FEET: f32 = 100.0;
/// A blow on anyone but the hero.
pub const BLOW: [f32; 3] = [1.0; 3];
/// What the hero loses.
pub const HERO_HURT: [f32; 3] = [1.0, 0.03, 0.02];
/// What a shield takes of a blow.
pub const ABSORBED: [f32; 3] = [0.1, 0.62, 1.0];
pub const HEAL: [f32; 3] = [0.25, 1.0, 0.35];
/// Marks poison, whose digits are `Venom`'s, and poison that eats the hero.
pub const POISON: [f32; 3] = [0.4, 1.0, 0.08];
pub const HERO_POISONED: [f32; 3] = [0.4, 1.0, 0.0];

pub struct ZoomNum {
    pub value: u32,
    pub start: f64,
    /// The random x offset `CZoomNum::Add` picks, in -30..30.
    pub dx: f32,
    pub color: [f32; 3],
    /// How far over its place it stands to keep clear of the others, once `lay` found it room.
    raised: Option<f32>,
    critical: bool,
}

/// `CMagicEffectMultiHit::ProcessDropBloodEffectOfTarget`: a blow shown as `hits` numbers, each
/// but the last its share ±5 % (`roll` gives 1..=20), the last what is left.
pub fn split(total: u32, hits: usize, mut roll: impl FnMut() -> u32) -> Vec<u32> {
    let hits = hits as u32;
    if hits <= 1 || total < hits {
        return vec![total];
    }
    let share = total / hits;
    let mut parts: Vec<u32> = (1..hits)
        .map(|_| (i64::from(share) + (i64::from(roll()) - 10) * i64::from(share / 20) / 10) as u32)
        .collect();
    parts.push(total - parts.iter().sum::<u32>());
    parts
}

/// How bright the one these land on flares, for as long as a blow is felt.
pub fn flare(numbers: &[ZoomNum], now: f64) -> f32 {
    let blows = numbers.iter().filter(|n| n.value > 0);
    blows.map(|n| blaze(now - n.start)).fold(0.0, f32::max)
}

/// The same `age` ms after a blow.
pub fn blaze(age: f64) -> f32 {
    const MS: f64 = 140.0;
    const MOST: f64 = 1.1;
    let left = 1.0 - age / MS;
    if age >= 0.0 && left > 0.0 {
        (left * left * MOST) as f32
    } else {
        0.0
    }
}

/// The hero's wound, or what a shield took: what a crowd deals at once is one number, which can
/// be read.
pub fn wound(numbers: &mut Vec<ZoomNum>, value: u32, dx: f32, color: [f32; 3], now: f64) {
    match numbers.iter_mut().rfind(|n| n.color == color) {
        Some(n) if value > 0 && n.value > 0 && now - n.start < POP_MS => n.value += value,
        _ => numbers.push(ZoomNum::new(value, now, dx, color)),
    }
}

/// What poison takes: one number about the middle of a body from `bottom` to `top` over its feet,
/// each bite's clear of the one a second before.
pub fn poison(
    numbers: &mut Vec<ZoomNum>,
    value: u32,
    color: [f32; 3],
    (bottom, top): (f32, f32),
    rng: &mut crate::Rng,
    now: f64,
) {
    let last = numbers.iter_mut().rfind(|n| n.is_poison());
    if let Some(n) = last.filter(|n| now - n.start < POP_MS) {
        n.value += value;
        return;
    }
    let last = numbers.iter().rfind(|n| n.is_poison()).map(|n| n.dx);
    numbers.retain(|n| !n.is_poison());
    let wide = ((top - bottom) * 0.16).clamp(8.0, 32.0);
    let mut share = || rng.below(1001) as f32 / 1000.0;
    let dx = match last {
        Some(last) => (last + wide * (1.5 + share())).rem_euclid(2.0 * wide) - wide,
        None => wide * (2.0 * share() - 1.0),
    };
    let up = wide * (share() - 0.5);
    let middle = (bottom + top - POISON_RISE) / 2.0;
    numbers.push(ZoomNum {
        raised: Some(middle + up - ABOVE_FEET),
        ..ZoomNum::new(value, now, dx, color)
    });
}

/// Where a number stands among the others: its middle and half its width, its foot, how far
/// it has risen, and when it started.
struct Place {
    x: f32,
    half: f32,
    y: f32,
    risen: f32,
    start: f64,
}

/// A number's height, which keeps a gap over its digits.
const TALL: f32 = CHAR_PX * SMALL;

/// The least room between two numbers side by side.
const BESIDE: f32 = 6.0;

impl Place {
    fn of(n: &ZoomNum, anchor: Vec2, now: f64) -> Self {
        let mut buf = [0u8; 10];
        let half = TALL * fmt_u32(n.value, &mut buf).len() as f32 / 2.0;
        Self {
            x: anchor.x + n.dx,
            half,
            y: anchor.y - n.raised.unwrap_or(0.0),
            risen: rise(now - n.start),
            start: n.start,
        }
    }

    /// The least and the most this one gets below `other`, from now until both rise.
    fn below(&self, other: &Self) -> (f32, f32) {
        let now = self.y - self.risen - (other.y - other.risen);
        let later = self.y - other.y + ((self.start - other.start) / RISE_MS) as f32 * RISE_PX;
        (now.min(later), now.max(later))
    }
}

/// How far a number has risen `age` ms after its blow.
fn rise(age: f64) -> f32 {
    ((age - POP_MS) / RISE_MS).clamp(0.0, 1.0) as f32 * RISE_PX
}

/// Gives each number that just came the nearest height at which it stays clear of those
/// already up, each group of `numbers` around its anchor.
pub fn lay(numbers: &mut [(&mut Vec<ZoomNum>, Vec2)], now: f64) {
    let (mut laid, mut new) = (Vec::new(), Vec::new());
    for (numbers, anchor) in numbers {
        for n in numbers
            .iter_mut()
            .filter(|n| n.start <= now && !n.critical && !n.is_poison())
        {
            let place = Place::of(n, *anchor, now);
            if n.raised.is_none() {
                new.push((n, place));
            } else if place.risen < RISE_PX * 0.7 {
                laid.push(place);
            }
        }
    }
    for (n, mut place) in new {
        let beside = |p: &&Place| (p.x - place.x).abs() < p.half + place.half + BESIDE;
        let near: Vec<(f32, f32)> = laid.iter().filter(beside).map(|p| place.below(p)).collect();
        let clear = |up: f32| {
            let meets = |&(least, most)| least - up < TALL - 0.01 && most - up > 0.01 - TALL;
            !near.iter().any(meets)
        };
        let raised = (near.iter())
            .flat_map(|&(least, most)| [most + TALL, least - TALL])
            .chain([0.0])
            .filter(|&up| clear(up))
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .unwrap_or(0.0);
        n.raised = Some(raised);
        place.y -= raised;
        laid.push(place);
    }
}

/// What a shield took of a blow that starts at `dx`. Returns where what's left of the blow
/// starts, clear of it, if any is.
pub fn absorb(
    numbers: &mut Vec<ZoomNum>,
    absorbed: u32,
    damage: u32,
    dx: f32,
    now: f64,
) -> Option<f32> {
    const APART: f32 = 45.0;
    if absorbed == 0 {
        return Some(dx);
    }
    if damage == 0 {
        wound(numbers, absorbed, dx, ABSORBED, now);
        return None;
    }
    wound(numbers, absorbed, dx - APART, ABSORBED, now);
    Some(dx + APART)
}

impl ZoomNum {
    pub fn new(value: u32, start: f64, dx: f32, color: [f32; 3]) -> Self {
        Self {
            value,
            start,
            dx,
            color,
            raised: None,
            critical: false,
        }
    }

    pub fn critical(value: u32, start: f64) -> Self {
        Self {
            critical: true,
            ..Self::new(value, start, 0.0, BLOW)
        }
    }

    fn is_poison(&self) -> bool {
        [POISON, HERO_POISONED].contains(&self.color)
    }

    pub fn is_critical(&self) -> bool {
        self.critical
    }

    pub fn done(&self, now: f64) -> bool {
        let lasts = if self.critical {
            CRITICAL_MS
        } else {
            POP_MS + RISE_MS
        };
        now - self.start > lasts
    }

    /// Draws around `anchor`, in world pixels.
    pub fn draw(
        &self,
        effects: &mut EffectDb,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        anchor: Vec2,
        now: f64,
    ) {
        let e = now - self.start;
        if e < 0.0 {
            return;
        }
        if self.critical {
            self.draw_critical(effects, vfs, gfx, f, anchor, e);
            return;
        }
        if self.is_poison() {
            self.draw_poison(effects, vfs, gfx, f, anchor, e);
            return;
        }
        let mut buf = [0u8; 10];
        let text = fmt_u32(self.value, &mut buf);
        let len = text.len() as f32;
        let anchor = anchor - Vec2::Y * self.raised.unwrap_or(0.0);
        let x = |s: f32| (anchor.x + self.dx - CHAR_PX * s * len * 0.5).trunc();
        let [r, g, b] = self.color;
        let mut string = |at, s, color| string(effects, gfx, f, text, at, s, color);
        if e <= POP_MS {
            let t = (e / POP_MS) as f32;
            let s = BIG - (BIG - SMALL) * t;
            let alpha = 32 + (t * 223.0) as u32;
            let color = [r, g, b, alpha as f32 / 255.0];
            string(Vec2::new(x(s), anchor.y.trunc()), s, color);
            // An echo 1.3 times the size, 6.4 px up, at 30 % of the alpha.
            let s = s * 1.3;
            let color = [r, g, b, (alpha as f32 * 0.3).trunc() / 255.0];
            string(
                Vec2::new(x(s), (anchor.y - CHAR_PX * 0.1).trunc()),
                s,
                color,
            );
        } else {
            let u = ((e - POP_MS) / RISE_MS).min(1.0) as f32;
            let color = [r, g, b, ((1.0 - u) * 255.0).trunc() / 255.0];
            let y = (anchor.y - rise(e)).trunc();
            string(Vec2::new(x(SMALL), y), SMALL, color);
        }
    }

    fn draw_poison(
        &self,
        effects: &EffectDb,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        anchor: Vec2,
        e: f64,
    ) {
        if !gfx.has(Venom::KEY) {
            let Some(venom) = Venom::load(effects, vfs) else {
                return;
            };
            gfx.upload(Venom::KEY, &venom.bake());
        }
        let age = (e / POISON_MS).min(1.0) as f32;
        let mut buf = [0u8; 10];
        let text = fmt_u32(self.value, &mut buf);
        let half = CHAR_PX * POISON_SCALE * (text.len() - 1) as f32 / 2.0;
        let up = self.raised.unwrap_or(0.0) + POISON_RISE * age;
        let at = anchor + Vec2::new(self.dx - half, -up);
        let alpha = (e / POP_MS).min(1.0) as f32 * (1.0 - age * age * age);
        let on_hero = self.color == HERO_POISONED;
        let drift = (e / (POP_MS + RISE_MS)) as f32;
        Venom::string(f, text, at.trunc(), alpha, (drift, on_hero));
    }

    fn draw_critical(
        &self,
        effects: &mut EffectDb,
        vfs: &Vfs,
        gfx: &mut Gfx,
        f: &mut Frame,
        anchor: Vec2,
        e: f64,
    ) {
        if e > CRITICAL_MS {
            return;
        }
        let s = 1.0 + 0.5 * ((e / CRITICAL_MS) as f32);
        let s = if e > CRITICAL_GROWS_MS { 1.5 } else { s };
        effects.draw_screen(vfs, gfx, f, "forcebehit", anchor, 1.0, e, false);
        let mut buf = [0u8; 10];
        let text = fmt_u32(self.value, &mut buf);
        let half = CHAR_PX * s * 0.5 * text.len() as f32 / 2.0;
        let rise = RISE_PX * (e / CRITICAL_MS) as f32;
        let at = (anchor - Vec2::new(half, rise)).trunc();
        let words = at - Vec2::X * CRITICAL_WORDS * s;
        effects.draw_screen(vfs, gfx, f, "forceletter", words, s, e, false);
        string(effects, gfx, f, text, at, s * 0.5, [1.0; 4]);
    }
}

/// Digits made of Toxic Fog: its veins drift up through them as slowly as the life orb's shield
/// flows. One picture holds a number's whole life, a row a moment: ten digits rimmed with dark,
/// which keeps them clear of any ground, then ten rimmed with blood for the hero's own.
struct Venom {
    /// How much of a digit, and of it with its rim, lies at each place, `SIDE` across.
    digits: Vec<[Vec<f32>; 2]>,
    veins: tq::tex::Rgba,
}

impl Venom {
    const KEY: &str = "poison digits";
    const VEINS: &str = "c3/effect/skill/poisonfog02/3.dds";
    const SIDE: usize = 64;
    const FRAMES: usize = 16;
    /// The second makes a triad with the green, a violet the third.
    const RIMS: [[f32; 3]; 2] = [[2.0, 14.0, 4.0], [118.0, 0.0, 34.0]];
    const WIDTH: usize = 10 * Self::RIMS.len() * Self::SIDE;
    /// How wide a rim is, in `SIDE`ths of a digit.
    const RIM: i32 = 4;

    fn load(effects: &EffectDb, vfs: &Vfs) -> Option<Self> {
        let side = Self::SIDE as i32;
        let digit = |c| {
            let img = vfs.picture(effects.texture(digit_name(c))?)?;
            let step = (img.width as usize / Self::SIDE).max(1);
            let white = |i: usize| {
                let (x, y) = (i % Self::SIDE * step, i / Self::SIDE * step);
                let places = (0..step * step).map(|k| (x + k % step, y + k / step));
                let sum: u32 = places
                    .map(|(x, y)| (y * img.width as usize + x) * 4)
                    .map(|at| u32::from(img.pixels[at]) * u32::from(img.pixels[at + 3]))
                    .sum();
                sum as f32 / (255 * 255 * step * step) as f32
            };
            let body: Vec<f32> = (0..Self::SIDE * Self::SIDE).map(white).collect();
            let around = -Self::RIM - 1..=Self::RIM + 1;
            let disc: Vec<(i32, i32, f32)> = (around.clone())
                .flat_map(|y| around.clone().map(move |x| (x, y)))
                .map(|(x, y)| {
                    (
                        x,
                        y,
                        Self::RIM as f32 + 1.0 - ((x * x + y * y) as f32).sqrt(),
                    )
                })
                .filter(|d| d.2 > 0.0)
                .collect();
            let rimmed = |i: i32| {
                let near = disc.iter().map(|&(dx, dy, much)| {
                    let (x, y) = (i % side + dx, i / side + dy);
                    let inside = x >= 0 && y >= 0 && x < side && y < side;
                    let there = if inside {
                        body[(y * side + x) as usize]
                    } else {
                        0.0
                    };
                    there * much.min(1.0)
                });
                near.fold(0.0, f32::max)
            };
            let rimmed = (0..side * side).map(rimmed).collect();
            Some([body, rimmed])
        };
        Some(Self {
            digits: ('0'..='9').map(digit).collect::<Option<_>>()?,
            veins: vfs.picture(Self::VEINS)?,
        })
    }

    /// What `of` gives at `x`, `y`, between places.
    fn between(x: f32, y: f32, of: impl Fn(i32, i32) -> f32) -> f32 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (a, b) = (x - i, y - j);
        let (i, j) = (i as i32, j as i32);
        let row = |j| of(i, j) * (1.0 - a) + of(i + 1, j) * a;
        row(j) * (1.0 - b) + row(j + 1) * b
    }

    /// The veins at `u`, `v`, softened, for a digit is small.
    fn vein(&self, u: f32, v: f32) -> f32 {
        let (w, h) = (self.veins.width as i32, self.veins.height as i32);
        let green = |x: i32, y: i32| {
            let at = (y.rem_euclid(h) * w + x.rem_euclid(w)) * 4 + 1;
            f32::from(self.veins.pixels[at as usize]) / 255.0
        };
        let soft = [
            (-1.0, -1.0),
            (1.0, -1.0),
            (0.0, 0.0),
            (-1.0, 1.0),
            (1.0, 1.0),
        ];
        let at = |(x, y): (f32, f32)| {
            Self::between(u * w as f32 + x * 1.5, v * h as f32 + y * 1.5, green)
        };
        soft.map(at).iter().sum::<f32>() / 5.0
    }

    /// `t` goes from 0 to 1 in a number's life.
    fn pixel(&self, digit: usize, rim: [f32; 3], t: f32, u: f32, v: f32) -> [u8; 4] {
        let side = Self::SIDE as f32;
        let sway = 0.008 * (std::f32::consts::TAU * (v * 0.9 + t * 0.35)).sin();
        let mask = |of: usize| {
            Self::between((u + sway) * side, v * side, |x, y| {
                let inside = x >= 0 && y >= 0 && x < Self::SIDE as i32 && y < Self::SIDE as i32;
                let at = y * Self::SIDE as i32 + x;
                if inside {
                    self.digits[digit][of][at as usize]
                } else {
                    0.0
                }
            })
        };
        let alpha = mask(1);
        if alpha <= 0.0 {
            return [0; 4];
        }
        let body = mask(0);
        let vein = self.vein(u * 0.5 + digit as f32 * 0.37, v * 0.5 + t * 0.15);
        let mix = |a: f32, b: f32, by: f32| a + (b - a) * by;
        let (deep, bright) = ([70.0, 196.0, 40.0], [214.0, 255.0, 150.0]);
        let shade = |i: usize| mix(rim[i], mix(deep[i], bright[i], vein), body) as u8;
        [shade(0), shade(1), shade(2), (alpha * 255.0) as u8]
    }

    fn frame(&self, frame: usize) -> Vec<u8> {
        let side = Self::SIDE as f32;
        let t = frame as f32 / Self::FRAMES as f32;
        let pixels = (0..Self::WIDTH * Self::SIDE).flat_map(|i| {
            let (x, y) = (i % Self::WIDTH, i / Self::WIDTH);
            let cell = x / Self::SIDE;
            let (u, v) = ((x % Self::SIDE) as f32 + 0.5, y as f32 + 0.5);
            self.pixel(cell % 10, Self::RIMS[cell / 10], t, u / side, v / side)
        });
        pixels.collect()
    }

    /// Together, for one after another they would hold the game up.
    fn bake(&self) -> tq::tex::Rgba {
        let pixels = std::thread::scope(|s| {
            let frames = (0..Self::FRAMES).map(|n| s.spawn(move || self.frame(n)));
            let frames: Vec<_> = frames.collect();
            let done = frames.into_iter().map(|f| f.join().expect("a frame"));
            done.collect::<Vec<_>>().concat()
        });
        tq::tex::Rgba {
            width: Self::WIDTH as u32,
            height: (Self::FRAMES * Self::SIDE) as u32,
            pixels,
        }
    }

    /// Lays `text` out as `string` does, its veins at `drift` from 0 to 1.
    fn string(f: &mut Frame, text: &str, at: Vec2, alpha: f32, (drift, on_hero): (f32, bool)) {
        let size = Vec2::splat(CHAR_PX * POISON_SCALE);
        let (across, down) = (Self::WIDTH / Self::SIDE, Self::FRAMES);
        let frame = (drift * down as f32) as usize;
        let v = frame.min(down - 1) as f32 / down as f32;
        for (i, c) in text.bytes().enumerate() {
            let corner = at + Vec2::X * (i as f32 * size.x) - size / 2.0;
            let cell = usize::from(c - b'0') + if on_hero { 10 } else { 0 };
            let u = cell as f32 / across as f32;
            let uv = [u, v, u + 1.0 / across as f32, v + 1.0 / down as f32];
            f.quad(Self::KEY, corner, size, uv, [1.0, 1.0, 1.0, alpha]);
        }
    }
}

fn fmt_u32(mut n: u32, buf: &mut [u8; 10]) -> &str {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[i..]).unwrap()
}

/// `CImgNumCounter::Show`, made to fit the Revive button's box round `middle`: each pair fades
/// in for 200 ms, then out from 750 to 1250 ms as it grows, overlapping the following pair.
pub fn revive_countdown(effects: &EffectDb, gfx: &mut Gfx, f: &mut Frame, middle: Vec2, left: u32) {
    let seconds = left.div_ceil(1000);
    let age = seconds * 1000 - left;
    for (value, t) in [(seconds, age), (seconds + 1, age + 1000)] {
        let first = (net::REVIVE_MS - crate::hero::GHOST_MS as u32) / 1000;
        if t >= 1250 || t >= 1000 && value == first + 1 {
            continue;
        }
        let fade = t.saturating_sub(750) as f32 / 500.0;
        let alpha = (t as f32 / 200.0).min(1.0) - fade;
        let scale = 0.36 * (1.0 + fade);
        let at = middle - Vec2::X * CHAR_PX * scale / 2.0;
        let mut buf = [b'0'; 10];
        let text = if value < 10 {
            buf[8] = b'0';
            buf[9] = b'0' + value as u8;
            std::str::from_utf8(&buf[8..10]).unwrap()
        } else {
            fmt_u32(value, &mut buf)
        };
        string(effects, gfx, f, text, at, scale, [1.0, 1.0, 1.0, alpha]);
    }
}

/// The seconds to a fight, each landing at `at` and fading as the next comes.
pub fn count_in(effects: &EffectDb, gfx: &mut Gfx, f: &mut Frame, at: Vec2, left: u32) {
    let age = 1.0 - (left % 1000) as f32 / 1000.0;
    let land = 1.0 - (1.0 - (age / 0.18).min(1.0)).powi(3);
    let gone = ((age - 0.65) / 0.35).max(0.0);
    let mut buf = [0u8; 10];
    let text = fmt_u32(left.div_ceil(1000), &mut buf);
    let scale = 2.6 - 1.2 * land;
    let color = [1.0, 0.62, 0.12, land * (1.0 - gone * gone)];
    let first = at - Vec2::X * CHAR_PX * scale * (text.len() - 1) as f32 / 2.0;
    string(effects, gfx, f, text, first, scale, color);
}

/// `CKillImgString` with `CHero::Reset`'s `CountB` art: the hunted count right-aligned
/// `KILL_BOTTOM` above the bottom, its digits then `CountBZ` (斩) as `KILL_DIGIT` lays them
/// out. A new count spins the digits that change out over 100 ms while its
/// last digit flies in 60 px from the right edge; counts that arrive meanwhile wait their turn.
pub struct KillCount {
    shown: String,
    next: String,
    since: Option<f64>,
    queue: VecDeque<u32>,
    flash: Option<Flash>,
}

/// A touch smaller and tighter than `CKillImgString` (half-size digits 26 px apart, 斩 at 0.6
/// 10 px further on, 30 px in from the right), so a long count stays within the orb under it:
/// digits at `KILL_DIGIT` as far apart as a 0 is wide, the mark `KILL_GAP` past the last.
const KILL_DIGIT: f32 = 0.54;
const KILL_STEP: f32 = 28.0;
const KILL_MARK: f32 = 0.66;
const KILL_GAP: f32 = 5.0;
const KILL_RIGHT: f32 = 26.0;
/// Clear of the mana orb's crown (`y2bottomS` was 85, over the bar the orbs replaced).
const KILL_BOTTOM: f32 = crate::kit::ORB_SHOWN.y - 2.0;
const TURN_MS: f64 = 100.0;

/// Where three digits and the mark stand.
pub fn kill_box(screen: Vec2) -> (Vec2, Vec2) {
    let size = Vec2::new(KILL_RIGHT + KILL_STEP * 3.5 + KILL_GAP, KILL_STEP * 1.4);
    let bottom = screen.y - KILL_BOTTOM - KILL_STEP * 0.3;
    (Vec2::new(screen.x - size.x, bottom - size.y), size)
}

impl KillCount {
    pub fn new() -> Self {
        Self {
            shown: String::new(),
            next: String::new(),
            since: None,
            queue: VecDeque::new(),
            flash: None,
        }
    }

    /// Shows `n` at once.
    pub fn start(&mut self, n: u32) {
        *self = Self::new();
        self.shown = n.to_string();
    }

    /// True when the count starts a flash, which `CKillImgString::SetString` sounds.
    pub fn set(&mut self, n: u32, now: f64) -> bool {
        if self.since.is_some() {
            if self.queue.len() < 128 {
                self.queue.push_back(n);
            }
            return false;
        }
        self.next = n.to_string();
        self.since = Some(now);
        // 20, 50 and every hundred zoom in across the screen.
        let flash = n > 0 && (n == 20 || n == 50 || n.is_multiple_of(100));
        if flash {
            self.flash = Some(Flash {
                text: self.next.clone(),
                state: 1,
                since: now,
                alpha: 0.0,
            });
        }
        flash
    }

    /// Settles a finished turn and takes the next waiting count; true as for `set`.
    pub fn update(&mut self, now: f64) -> bool {
        match self.since {
            Some(since) if now >= since + TURN_MS => {
                self.since = None;
                self.shown = self.next.clone();
                self.queue.pop_front().is_some_and(|n| self.set(n, now))
            }
            _ => false,
        }
    }

    pub fn draw(
        &mut self,
        effects: &EffectDb,
        gfx: &mut Gfx,
        f: &mut Frame,
        screen: Vec2,
        now: f64,
    ) {
        if self.shown.is_empty() && self.since.is_none() {
            return;
        }
        let right = (screen.x - KILL_RIGHT).trunc();
        let y = (screen.y - KILL_BOTTOM - KILL_STEP).trunc();
        let x0 = (right - KILL_STEP * self.shown.len() as f32 - KILL_GAP).trunc();
        let t = self.since.map(|s| now - s);
        for (i, c) in self.shown.chars().enumerate() {
            let at = Vec2::new(x0 + KILL_STEP * i as f32, y);
            match t {
                Some(t) if self.next.chars().nth(i) != Some(c) => {
                    let angle = std::f32::consts::FRAC_PI_2 * t as f32 / 100.0;
                    let alpha = (255 - (t as u32 * 255 / 100).min(255)) as f32 / 255.0;
                    glyph(
                        effects,
                        gfx,
                        f,
                        digit_name(c),
                        at,
                        Vec2::splat(KILL_DIGIT),
                        angle,
                        [1.0, 1.0, 1.0, alpha],
                    );
                }
                _ => glyph(
                    effects,
                    gfx,
                    f,
                    digit_name(c),
                    at,
                    Vec2::splat(KILL_DIGIT),
                    0.0,
                    [1.0; 4],
                ),
            }
        }
        glyph(
            effects,
            gfx,
            f,
            "CountBZ",
            Vec2::new(right, y),
            Vec2::splat(KILL_MARK),
            0.0,
            [1.0; 4],
        );
        if let (Some(t), Some(last)) = (t, self.next.chars().last()) {
            let u = (t / TURN_MS).min(1.0) as f32;
            let alpha = (t as u32 * 136 / 100) as f32 / 255.0;
            let to = right - KILL_STEP - KILL_GAP;
            let at = Vec2::new(
                (screen.x + (to - screen.x) * u).trunc(),
                (y - 60.0 + 60.0 * u).trunc(),
            );
            glyph(
                effects,
                gfx,
                f,
                digit_name(last),
                at,
                Vec2::splat(KILL_DIGIT),
                0.0,
                [1.0, 1.0, 1.0, alpha],
            );
        }
        if let Some(flash) = &mut self.flash
            && !flash.draw(effects, gfx, f, screen, now)
        {
            self.flash = None;
        }
    }
}

/// `CZoomInImgString`: the count at the centre, 58 px a char, shrinking 3.6 → 1 while fading in
/// over 250 ms, growing to 1.2 over 500 ms, then stretching 8.8 wider and flat while it slides
/// 260 px right and fades over 100 ms.
struct Flash {
    text: String,
    state: u8,
    since: f64,
    alpha: f32,
}

impl Flash {
    fn draw(
        &mut self,
        effects: &EffectDb,
        gfx: &mut Gfx,
        f: &mut Frame,
        screen: Vec2,
        now: f64,
    ) -> bool {
        const STEP: f32 = 58.0;
        let t = now - self.since;
        let len = self.text.len() as f32;
        let (sx, sy, slide, end) = match self.state {
            1 => {
                let u = (t / 250.0).min(1.0) as f32;
                self.alpha = (u * 255.0).trunc();
                let s = 1.0 + (1.0 - u) * 2.6;
                (s, s, 0.0, 250.0)
            }
            2 => {
                let r = (t / 500.0) as f32;
                let s = if r > 1.0 { 1.2 } else { 1.0 + 0.2 * r };
                (s, s, 0.0, 500.0)
            }
            _ => {
                let v = (t / 100.0).min(1.0) as f32;
                self.alpha = (255.0 - 255.0 * v).trunc();
                (1.2 + 8.8 * v, 1.2 - 0.9 * v, 260.0 * v, 100.0)
            }
        };
        let x = ((screen.x - STEP * sx * len) * 0.5 + STEP / 2.0 + slide).trunc();
        let y = ((screen.y - STEP * sy - 100.0) * 0.5).trunc();
        for (i, c) in self.text.chars().enumerate() {
            let at = Vec2::new(x + STEP * sx * i as f32, y);
            glyph(
                effects,
                gfx,
                f,
                digit_name(c),
                at,
                Vec2::new(sx, sy),
                0.0,
                [1.0, 1.0, 1.0, self.alpha / 255.0],
            );
        }
        if t < end {
            return true;
        }
        self.state = match self.state {
            1 => 2,
            2 => 3,
            _ => return false,
        };
        self.since = now;
        true
    }
}

fn digit_name(c: char) -> &'static str {
    const DIGITS: [&str; 10] = [
        "CountB0", "CountB1", "CountB2", "CountB3", "CountB4", "CountB5", "CountB6", "CountB7",
        "CountB8", "CountB9",
    ];
    match c {
        '0'..='9' => DIGITS[(c as u8 - b'0') as usize],
        _ => "",
    }
}

/// One `Count.c3` quad: 64 px scaled, turned in the screen plane, centred on `at`.
fn glyph(
    effects: &EffectDb,
    gfx: &mut Gfx,
    f: &mut Frame,
    name: &str,
    at: Vec2,
    scale: Vec2,
    angle: f32,
    color: [f32; 4],
) {
    let Some(path) = effects.texture(name) else {
        return;
    };
    if gfx.texture_size(path).is_none() {
        return;
    }
    let half = Vec2::splat(CHAR_PX / 2.0) * scale;
    if angle == 0.0 {
        f.quad(path, at - half, half * 2.0, [0.0, 0.0, 1.0, 1.0], color);
        return;
    }
    let (sin, cos) = angle.sin_cos();
    let turn = |v: Vec2| at + Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos);
    let corners = [
        Vec2::new(-half.x, -half.y),
        Vec2::new(half.x, -half.y),
        Vec2::new(half.x, half.y),
        Vec2::new(-half.x, half.y),
    ];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let verts = std::array::from_fn::<_, 4, _>(|i| {
        let p = turn(corners[i]);
        Vertex {
            pos: [p.x, p.y, 0.0],
            uv: uvs[i],
            color,
        }
    });
    f.effect(
        path,
        crate::gfx::Blend::Over,
        false,
        None,
        &verts,
        &[0, 1, 2, 0, 2, 3],
    );
}

fn string(
    effects: &EffectDb,
    gfx: &mut Gfx,
    f: &mut Frame,
    text: &str,
    at: Vec2,
    scale: f32,
    color: [f32; 4],
) {
    let scale = Vec2::splat(scale);
    for (i, c) in text.chars().enumerate() {
        let centre = at + Vec2::new(i as f32 * CHAR_PX * scale.x, 0.0);
        glyph(effects, gfx, f, digit_name(c), centre, scale, 0.0, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_conserves_total_and_stays_positive() {
        let mut s = 0x6001u64;
        let mut next = || {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        for _ in 0..1000 {
            let total = (next() % 1_000_000) as u32;
            let hits = 1 + (next() % 8) as usize;
            let parts = split(total, hits, || 1 + (next() % 20) as u32);
            assert_eq!(parts.iter().sum::<u32>(), total);
            if hits <= 1 || total < hits as u32 {
                assert_eq!(parts, vec![total]);
            } else {
                assert_eq!(parts.len(), hits);
                assert!(parts.iter().all(|&p| p >= 1));
            }
        }
    }
}
