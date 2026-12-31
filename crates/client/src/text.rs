use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;

use crate::gfx::{Frame, GLYPH_ATLAS, Gfx};

/// Text size, the client's (`ini/Font.ini`: Arial 12).
pub const PX: f32 = 12.0;

/// What a sliding frame's letters are drawn from, smaller: names at their largest. Each size on
/// the way would fill the glyph atlas, and every word be rasterized anew.
const SLIDING_PX: f32 = 21.0;

/// Where the client's own font is: part of the system, not ours to ship.
#[cfg(windows)]
const ARIAL: &str = r"C:\Windows\Fonts\arial.ttf";
#[cfg(not(windows))]
const ARIAL: &str = "/System/Library/Fonts/Supplemental/Arial.ttf";

/// A font, one for the letters it hasn't, and what it has laid out: the same words are drawn
/// every frame.
pub struct Font {
    face: Face,
    other: Option<Face>,
    kept: RefCell<Kept>,
}

/// A font file and the name its glyphs are kept under.
#[derive(Clone)]
struct Face(Arc<fontdue::Font>, &'static str);

/// A letter in a font, or in the other.
#[derive(Clone, Copy)]
struct Letter {
    other: bool,
    id: u16,
}

/// Those parsed, for every screen: parsing Arial takes longer than loading a map's ground.
static PARSED: Mutex<BTreeMap<&str, Arc<fontdue::Font>>> = Mutex::new(BTreeMap::new());

#[derive(Clone, Copy)]
struct SizeMetrics {
    ascent: f32,
    capital_height: f32,
    zero_ymin: f32,
    zero_height: f32,
}

#[derive(Default)]
struct Kept {
    count: usize,
    /// Two-generation run cache: when `runs` fills, it rotates into `prev_runs` instead of
    /// wiping everything in one frame.
    runs: HashMap<u32, HashMap<Box<str>, Run>>,
    prev_runs: HashMap<u32, HashMap<Box<str>, Run>>,
    /// By the width's and the size's bits.
    wraps: HashMap<(u32, u32), HashMap<Box<str>, Arc<[String]>>>,
    prev_wraps: HashMap<(u32, u32), HashMap<Box<str>, Arc<[String]>>>,
    /// Cached font metrics per `px.to_bits()`.
    metrics: HashMap<u32, SizeMetrics>,
    /// Reusable scratch buffer for uncached dynamic strings (FPS, ping, coordinates).
    scratch: Vec<Glyph>,
}

impl Kept {
    /// Rotate generations instead of a sudden full-cache wipe.
    const HALF: usize = 2048;

    fn add(&mut self) {
        self.count += 1;
        if self.count > Self::HALF {
            self.prev_runs = std::mem::take(&mut self.runs);
            self.prev_wraps = std::mem::take(&mut self.wraps);
            self.count = 1;
        }
    }
}

/// Words laid out at a size.
struct Run {
    glyphs: Vec<Glyph>,
    width: f32,
    /// Where its ink starts and ends.
    ink: (f32, f32),
    /// The glyph atlas its `uv`s are of.
    atlas: Option<u32>,
}

struct Glyph {
    letter: Letter,
    /// How far it stands from the glyph before, and the next from it.
    kern: f32,
    advance: f32,
    /// Its picture's top left from there on the baseline; a space has none.
    left: f32,
    top: f32,
    size: Vec2,
    uv: [f32; 4],
}

impl Face {
    fn text(vfs: &Vfs) -> Result<Self> {
        Self::parsed("Arial", || Ok(std::fs::read(ARIAL)?))
            .or_else(|_| Self::open(vfs, "fonts/Arimo.ttf"))
    }

    fn open(vfs: &Vfs, path: &'static str) -> Result<Self> {
        Self::parsed(path, || {
            vfs.read(path)
                .with_context(|| format!("no {path}; run `cargo run --release -p pack`"))
        })
    }

    fn parsed(name: &'static str, read: impl FnOnce() -> Result<Vec<u8>>) -> Result<Self> {
        let mut parsed = PARSED.lock().unwrap();
        if let Some(font) = parsed.get(name) {
            return Ok(Self(font.clone(), name));
        }
        let settings = fontdue::FontSettings {
            scale: 16.0,
            ..Default::default()
        };
        let font = fontdue::Font::from_bytes(read()?, settings).map_err(anyhow::Error::msg)?;
        let font = Arc::new(font);
        parsed.insert(name, font.clone());
        Ok(Self(font, name))
    }
}

impl Font {
    /// Arial, for text; where the system has none, Arimo, whose letters are as wide.
    pub fn text(vfs: &Vfs) -> Result<Self> {
        Ok(Self::new(Face::text(vfs)?, None))
    }

    /// The letters on the client's buttons and windows, painted again (`pack/font.py`).
    pub fn title(vfs: &Vfs) -> Result<Self> {
        Self::painted(vfs, "art/letters_serif.ttf")
    }

    /// Those of its places' names.
    pub fn places(vfs: &Vfs) -> Result<Self> {
        Self::painted(vfs, "art/letters_places.ttf")
    }

    /// Those of the classes' names where a hero is made.
    pub fn class_names(vfs: &Vfs) -> Result<Self> {
        Self::painted(vfs, "art/letters_class_names.ttf")
    }

    fn painted(vfs: &Vfs, path: &'static str) -> Result<Self> {
        Ok(Self::new(Face::open(vfs, path)?, Some(Face::text(vfs)?)))
    }

    fn new(face: Face, other: Option<Face>) -> Self {
        let kept = RefCell::default();
        Self { face, other, kept }
    }

    fn glyph(&self, c: char) -> Letter {
        let id = self.face.0.lookup_glyph_index(c);
        let other = self.other.as_ref().filter(|_| id == 0);
        Letter {
            other: other.is_some(),
            id: other.map_or(id, |f| f.0.lookup_glyph_index(c)),
        }
    }

    fn face(&self, letter: Letter) -> &Face {
        match &self.other {
            Some(other) if letter.other => other,
            _ => &self.face,
        }
    }

    fn metrics(&self, letter: Letter, px: f32) -> fontdue::Metrics {
        self.face(letter).0.metrics_indexed(letter.id, px)
    }

    fn size_metrics(&self, px: f32) -> SizeMetrics {
        let bits = px.to_bits();
        if let Some(&m) = self.kept.borrow().metrics.get(&bits) {
            return m;
        }
        let ascent = self
            .face
            .0
            .horizontal_line_metrics(px)
            .map_or(px, |m| m.ascent);
        let capital_height = self.metrics(self.glyph('H'), px).height as f32;
        let zero = self.metrics(self.glyph('0'), px);
        let m = SizeMetrics {
            ascent,
            capital_height,
            zero_ymin: zero.ymin as f32,
            zero_height: zero.height as f32,
        };
        self.kept.borrow_mut().metrics.insert(bits, m);
        m
    }

    fn layout_into(&self, s: &str, px: f32, glyphs: &mut Vec<Glyph>) -> (f32, (f32, f32)) {
        glyphs.clear();
        let mut width = 0.0;
        let mut ink = (f32::MAX, f32::MIN);
        let mut last = None;
        for letter in s.chars().map(|c| self.glyph(c)) {
            let kern = self.kern(last.replace(letter), letter, px);
            width += kern;
            let m = self.metrics(letter, px);
            let left = m.xmin as f32;
            if m.width > 0 && m.height > 0 {
                ink.0 = ink.0.min(width + left);
                ink.1 = ink.1.max(width + left + m.width as f32);
            }
            glyphs.push(Glyph {
                letter,
                kern,
                advance: m.advance_width,
                left,
                top: -(m.height as f32) - m.ymin as f32,
                size: Vec2::new(m.width as f32, m.height as f32),
                uv: [0.0; 4],
            });
            width += m.advance_width;
        }
        (width, ink)
    }

    /// Gives `then` the words laid out at `px`.
    fn run<T>(&self, s: &str, px: f32, then: impl FnOnce(&mut Run) -> T) -> T {
        let bits = px.to_bits();
        let mut kept = self.kept.borrow_mut();
        if let Some(run) = kept.runs.get_mut(&bits).and_then(|runs| runs.get_mut(s)) {
            return then(run);
        }
        if let Some((k, run)) = kept
            .prev_runs
            .get_mut(&bits)
            .and_then(|runs| runs.remove_entry(s))
        {
            kept.add();
            let entry = kept.runs.entry(bits).or_default().entry(k).or_insert(run);
            return then(entry);
        }
        let mut glyphs = Vec::with_capacity(s.len());
        let (width, ink) = self.layout_into(s, px, &mut glyphs);
        let run = Run {
            glyphs,
            width,
            ink,
            atlas: None,
        };
        kept.add();
        let runs = kept.runs.entry(bits).or_default();
        then(runs.entry(s.into()).or_insert(run))
    }

    pub fn width(&self, s: &str, px: f32) -> f32 {
        let bits = px.to_bits();
        {
            let kept = self.kept.borrow();
            if let Some(run) = kept
                .runs
                .get(&bits)
                .and_then(|runs| runs.get(s))
                .or_else(|| kept.prev_runs.get(&bits).and_then(|runs| runs.get(s)))
            {
                return run.width;
            }
        }
        let mut width = 0.0;
        let mut last = None;
        for letter in s.chars().map(|c| self.glyph(c)) {
            width += self.kern(last.replace(letter), letter, px);
            width += self.metrics(letter, px).advance_width;
        }
        width
    }

    fn kern(&self, left: Option<Letter>, right: Letter, px: f32) -> f32 {
        let font = &self.face(right).0;
        left.filter(|l| l.other == right.other)
            .and_then(|l| font.horizontal_kern_indexed(l.id, right.id, px))
            .unwrap_or(0.0)
    }

    /// Lines of at most `max` wide, broken at spaces (or mid-word if a word alone exceeds `max`).
    pub fn wrap(&self, s: &str, max: f32, px: f32) -> Arc<[String]> {
        let key = (max.to_bits(), px.to_bits());
        {
            let mut kept = self.kept.borrow_mut();
            if let Some(lines) = kept.wraps.get(&key).and_then(|w| w.get(s)) {
                return Arc::clone(lines);
            }
            if let Some((k, lines)) = kept
                .prev_wraps
                .get_mut(&key)
                .and_then(|w| w.remove_entry(s))
            {
                let out = Arc::clone(&lines);
                kept.add();
                kept.wraps.entry(key).or_default().insert(k, lines);
                return out;
            }
        }
        let lines: Arc<[String]> = s
            .split('\n')
            .flat_map(|line| self.wrap_line(line.trim_end_matches('\r'), max, px))
            .collect();
        let mut kept = self.kept.borrow_mut();
        kept.add();
        let wraps = kept.wraps.entry(key).or_default();
        wraps.insert(s.into(), Arc::clone(&lines));
        lines
    }

    /// The part of a line being typed that shows in `room`: from its start, unless the cursor
    /// is further.
    pub fn window(&self, s: &str, cursor: usize, px: f32, room: f32) -> std::ops::Range<usize> {
        let mut offsets = Vec::with_capacity(s.len().min(64) + 1);
        let mut letters = Vec::with_capacity(s.len().min(64));
        let mut advances = Vec::with_capacity(s.len().min(64));
        let mut kerns = Vec::with_capacity(s.len().min(64));
        let mut last = None;
        let mut cursor_idx = 0;
        for (byte_idx, c) in s.char_indices() {
            if byte_idx == cursor {
                cursor_idx = letters.len();
            }
            let letter = self.glyph(c);
            let k = self.kern(last.replace(letter), letter, px);
            let adv = self.metrics(letter, px).advance_width;
            offsets.push(byte_idx);
            letters.push(letter);
            kerns.push(k);
            advances.push(adv);
        }
        if cursor >= s.len() {
            cursor_idx = letters.len();
        }
        offsets.push(s.len());

        let mut from_idx = 0;
        let mut prefix_w = 0.0f32;
        for i in 0..cursor_idx {
            if i > 0 {
                prefix_w += kerns[i];
            }
            prefix_w += advances[i];
        }
        while from_idx < cursor_idx && prefix_w > room {
            prefix_w -= advances[from_idx];
            from_idx += 1;
            if from_idx < cursor_idx {
                prefix_w -= kerns[from_idx];
            }
        }
        let mut to_idx = from_idx;
        let mut shown_w = 0.0f32;
        while to_idx < letters.len() {
            let add = advances[to_idx] + if to_idx > from_idx { kerns[to_idx] } else { 0.0 };
            if shown_w + add > room {
                break;
            }
            shown_w += add;
            to_idx += 1;
        }
        offsets[from_idx]..offsets[to_idx]
    }

    pub fn fit(&self, text: &str, width: f32, px: f32) -> f32 {
        let w = self.width(text, px);
        if w <= 0.0 {
            px
        } else {
            px * (width / w).clamp(0.0, 1.0)
        }
    }

    fn wrap_line(&self, s: &str, max: f32, px: f32) -> Vec<String> {
        let space_g = self.glyph(' ');
        let space_adv = self.metrics(space_g, px).advance_width;
        let mut lines = vec![String::new()];
        let mut line_w = 0.0f32;
        let mut line_last = None;
        for word in s.split(' ') {
            let mut word_w = 0.0f32;
            let mut first_g = None;
            let mut word_last = None;
            for ch in word.chars() {
                let g = self.glyph(ch);
                first_g.get_or_insert(g);
                word_w +=
                    self.kern(word_last.replace(g), g, px) + self.metrics(g, px).advance_width;
            }
            let line = lines.last_mut().unwrap();
            let join_w = if line.is_empty() {
                word_w
            } else {
                let k1 = self.kern(line_last, space_g, px);
                let k2 = first_g.map_or(0.0, |fg| self.kern(Some(space_g), fg, px));
                line_w + k1 + space_adv + k2 + word_w
            };
            if join_w <= max {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
                line_w = join_w;
                line_last = word_last.or_else(|| (!line.is_empty()).then_some(space_g));
                continue;
            }
            if !line.is_empty() {
                lines.push(String::new());
                line_w = 0.0;
                line_last = None;
            }
            if word_w <= max {
                *lines.last_mut().unwrap() = word.to_string();
                line_w = word_w;
                line_last = word_last;
            } else {
                for ch in word.chars() {
                    let g = self.glyph(ch);
                    let adv = self.metrics(g, px).advance_width;
                    let line = lines.last_mut().unwrap();
                    let next_w = line_w + self.kern(line_last, g, px) + adv;
                    if next_w > max && !line.is_empty() {
                        lines.push(ch.to_string());
                        line_w = adv;
                        line_last = Some(g);
                    } else {
                        line.push(ch);
                        line_w = next_w;
                        line_last = Some(g);
                    }
                }
            }
        }
        lines
    }

    /// Centre of the visible glyphs relative to draw's origin; down, that of the capitals, so
    /// that words side by side stand on one line.
    pub fn ink_center(&self, s: &str, size: f32, dpi: f32) -> Vec2 {
        let px = size * dpi;
        let sm = self.size_metrics(px);
        let baseline = sm.ascent.round();
        let (lo, hi) = self.run(s, px, |run| run.ink);
        Vec2::new((lo + hi) / 2.0, baseline - sm.capital_height / 2.0) / dpi
    }

    /// Where the figures' ink starts and ends below `draw`'s top, at `size` px.
    pub fn figures(&self, size: f32) -> (f32, f32) {
        let sm = self.size_metrics(size);
        let bottom = sm.ascent - sm.zero_ymin;
        (bottom - sm.zero_height, bottom)
    }

    fn populate_uvs(&self, gfx: &mut Gfx, glyphs: &mut [Glyph], px: f32) -> u32 {
        loop {
            let atlas = gfx.glyph_atlas();
            for g in glyphs.iter_mut().filter(|g| g.size.min_element() > 0.0) {
                let face = self.face(g.letter);
                g.uv = gfx.glyph_uv(face.1, px, g.letter.id, || {
                    let (m, coverage) = face.0.rasterize_indexed(g.letter.id, px);
                    let pixels = coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                    (m.width as u32, m.height as u32, pixels)
                });
            }
            if gfx.glyph_atlas() == atlas {
                return atlas;
            }
        }
    }

    /// Writes `s` at `size` px with its top left at `pos`, rasterized for `dpi`.
    pub fn draw(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: &str,
        pos: Vec2,
        size: f32,
        color: [f32; 4],
        dpi: f32,
    ) {
        let slides = f.sliding && size <= SLIDING_PX;
        let px = if slides { SLIDING_PX } else { size } * dpi;
        let shrunk = size * dpi / px;
        let ascent = self.size_metrics(px).ascent;
        // Whole pixels: between two, a thin stem fades.
        let whole = |v: f32| if slides { v } else { v.round() };
        let from = if slides {
            pos * dpi
        } else {
            (Vec2::new(pos.x, f.snap_point(pos).y) * dpi).round()
        };
        let mut x = 0.0;
        let baseline = whole(ascent);
        self.run(s, px, |run| {
            let atlas = Some(gfx.glyph_atlas());
            if run.atlas != atlas {
                run.atlas = Some(self.populate_uvs(gfx, &mut run.glyphs, px));
            }
            let quads = run.glyphs.iter().filter_map(|g| {
                x += g.kern;
                let at = from + Vec2::new(whole(x) + g.left, baseline + g.top) * shrunk;
                x += g.advance;
                let shown = g.size.min_element() > 0.0;
                shown.then(|| (crate::gfx::corners(at / dpi, g.size * shrunk / dpi), g.uv))
            });
            f.quad_list(GLYPH_ATLAS, quads, color);
        });
    }

    /// Draws a frequently changing string (such as live FPS/ping/coordinates) without inserting it
    /// into the persistent run cache.
    pub fn draw_uncached(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        s: &str,
        pos: Vec2,
        size: f32,
        color: [f32; 4],
        dpi: f32,
    ) {
        let slides = f.sliding && size <= SLIDING_PX;
        let px = if slides { SLIDING_PX } else { size } * dpi;
        let shrunk = size * dpi / px;
        let ascent = self.size_metrics(px).ascent;
        let whole = |v: f32| if slides { v } else { v.round() };
        let from = if slides {
            pos * dpi
        } else {
            (Vec2::new(pos.x, f.snap_point(pos).y) * dpi).round()
        };
        let mut x = 0.0;
        let baseline = whole(ascent);
        let mut kept = self.kept.borrow_mut();
        let mut glyphs = std::mem::take(&mut kept.scratch);
        drop(kept);
        self.layout_into(s, px, &mut glyphs);
        self.populate_uvs(gfx, &mut glyphs, px);
        let quads = glyphs.iter().filter_map(|g| {
            x += g.kern;
            let at = from + Vec2::new(whole(x) + g.left, baseline + g.top) * shrunk;
            x += g.advance;
            let shown = g.size.min_element() > 0.0;
            shown.then(|| (crate::gfx::corners(at / dpi, g.size * shrunk / dpi), g.uv))
        });
        f.quad_list(GLYPH_ATLAS, quads, color);
        self.kept.borrow_mut().scratch = glyphs;
    }
}
