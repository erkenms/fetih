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

#[derive(Default)]
struct Kept {
    count: usize,
    /// By the size's bits.
    runs: HashMap<u32, HashMap<Box<str>, Run>>,
    /// By the width's and the size's bits.
    wraps: HashMap<(u32, u32), HashMap<Box<str>, Vec<String>>>,
}

impl Kept {
    /// More than any screen has: words that change, as counts and chat do, would pile up.
    const MOST: usize = 4096;

    /// Makes room for one more.
    fn add(&mut self) {
        self.count += 1;
        if self.count > Self::MOST {
            *self = Self::default();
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

    /// Gives `then` the words laid out at `px`.
    fn run<T>(&self, s: &str, px: f32, then: impl FnOnce(&mut Run) -> T) -> T {
        let mut kept = self.kept.borrow_mut();
        let known = kept.runs.get_mut(&px.to_bits());
        if let Some(run) = known.and_then(|runs| runs.get_mut(s)) {
            return then(run);
        }
        let mut run = Run {
            glyphs: Vec::new(),
            width: 0.0,
            ink: (f32::MAX, f32::MIN),
            atlas: None,
        };
        let mut last = None;
        for letter in s.chars().map(|c| self.glyph(c)) {
            let kern = self.kern(last.replace(letter), letter, px);
            run.width += kern;
            let m = self.metrics(letter, px);
            let left = m.xmin as f32;
            if m.width > 0 && m.height > 0 {
                run.ink.0 = run.ink.0.min(run.width + left);
                run.ink.1 = run.ink.1.max(run.width + left + m.width as f32);
            }
            run.glyphs.push(Glyph {
                letter,
                kern,
                advance: m.advance_width,
                left,
                top: -(m.height as f32) - m.ymin as f32,
                size: Vec2::new(m.width as f32, m.height as f32),
                uv: [0.0; 4],
            });
            run.width += m.advance_width;
        }
        kept.add();
        let runs = kept.runs.entry(px.to_bits()).or_default();
        then(runs.entry(s.into()).or_insert(run))
    }

    pub fn width(&self, s: &str, px: f32) -> f32 {
        self.run(s, px, |run| run.width)
    }

    fn kern(&self, left: Option<Letter>, right: Letter, px: f32) -> f32 {
        let font = &self.face(right).0;
        left.filter(|l| l.other == right.other)
            .and_then(|l| font.horizontal_kern_indexed(l.id, right.id, px))
            .unwrap_or(0.0)
    }

    /// Lines of at most `max` wide, broken at spaces (or mid-word if a word alone exceeds `max`).
    pub fn wrap(&self, s: &str, max: f32, px: f32) -> Vec<String> {
        let key = (max.to_bits(), px.to_bits());
        if let Some(lines) = self.kept.borrow().wraps.get(&key).and_then(|w| w.get(s)) {
            return lines.clone();
        }
        let lines: Vec<_> = s
            .split('\n')
            .flat_map(|line| self.wrap_line(line.trim_end_matches('\r'), max, px))
            .collect();
        let mut kept = self.kept.borrow_mut();
        kept.add();
        let wraps = kept.wraps.entry(key).or_default();
        wraps.insert(s.into(), lines.clone());
        lines
    }

    /// The part of a line being typed that shows in `room`: from its start, unless the cursor
    /// is further.
    pub fn window(&self, s: &str, cursor: usize, px: f32, room: f32) -> std::ops::Range<usize> {
        let (mut from, mut to) = (0, s.len());
        while self.width(&s[from..cursor], px) > room {
            from += s[from..].chars().next().map_or(0, char::len_utf8);
        }
        while self.width(&s[from..to], px) > room {
            to -= s[..to].chars().next_back().map_or(0, char::len_utf8);
        }
        from..to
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
        let baseline = self
            .face
            .0
            .horizontal_line_metrics(px)
            .map_or(px, |m| m.ascent)
            .round();
        let (lo, hi) = self.run(s, px, |run| run.ink);
        let capital = self.metrics(self.glyph('H'), px).height as f32;
        Vec2::new((lo + hi) / 2.0, baseline - capital / 2.0) / dpi
    }

    /// Where the figures' ink starts and ends below `draw`'s top, at `size` px.
    pub fn figures(&self, size: f32) -> (f32, f32) {
        let ascent = self
            .face
            .0
            .horizontal_line_metrics(size)
            .map_or(size, |m| m.ascent);
        let m = self.metrics(self.glyph('0'), size);
        let bottom = ascent - m.ymin as f32;
        (bottom - m.height as f32, bottom)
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
        let ascent = self
            .face
            .0
            .horizontal_line_metrics(px)
            .map_or(px, |m| m.ascent);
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
                for g in run.glyphs.iter_mut().filter(|g| g.size.min_element() > 0.0) {
                    let face = self.face(g.letter);
                    g.uv = gfx.glyph_uv(face.1, px, g.letter.id, || {
                        let (m, coverage) = face.0.rasterize_indexed(g.letter.id, px);
                        let pixels = coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                        (m.width as u32, m.height as u32, pixels)
                    });
                }
                run.atlas = atlas;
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
}
