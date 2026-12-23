use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;

use crate::gfx::{Frame, GLYPH_ATLAS, Gfx};

/// Text size, the client's (`ini/Font.ini`: Arial 12).
pub const PX: f32 = 12.0;

/// Where the client's own font is: part of the system, not ours to ship.
#[cfg(windows)]
const ARIAL: &str = r"C:\Windows\Fonts\arial.ttf";
#[cfg(not(windows))]
const ARIAL: &str = "/System/Library/Fonts/Supplemental/Arial.ttf";

/// What the words on the client's buttons are painted in.
#[cfg(windows)]
const GEORGIA: &str = r"C:\Windows\Fonts\georgia.ttf";
#[cfg(not(windows))]
const GEORGIA: &str = "/System/Library/Fonts/Supplemental/Georgia.ttf";

/// A font, the name its glyphs are kept under, and what it has laid out: the same words are
/// drawn every frame.
pub struct Font(Arc<fontdue::Font>, &'static str, RefCell<Kept>);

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
    id: u16,
    /// How far it stands from the glyph before, and the next from it.
    kern: f32,
    advance: f32,
    /// Its picture's top left from there on the baseline; a space has none.
    left: f32,
    top: f32,
    size: Vec2,
    uv: [f32; 4],
}

impl Font {
    /// Arial, for text; where the system has none, Arimo, whose letters are as wide.
    pub fn text(vfs: &Vfs) -> Result<Self> {
        Self::parsed("Arial", || Ok(std::fs::read(ARIAL)?))
            .or_else(|_| Self::open(vfs, "Arimo", "fonts/Arimo.ttf"))
    }

    /// Georgia, for buttons; where the system has none, the titles' font.
    pub fn button(vfs: &Vfs) -> Result<Self> {
        Self::parsed("Georgia", || Ok(std::fs::read(GEORGIA)?)).or_else(|_| Self::title(vfs))
    }

    /// Caladea, for titles: free, and near the Cambria painted on the client's.
    pub fn title(vfs: &Vfs) -> Result<Self> {
        Self::open(vfs, "Caladea", "fonts/Caladea-Bold.ttf")
    }

    fn open(vfs: &Vfs, name: &'static str, path: &str) -> Result<Self> {
        Self::parsed(name, || {
            vfs.read(path)
                .with_context(|| format!("no {path}; run `cargo run -p pack files`"))
        })
    }

    fn parsed(name: &'static str, read: impl FnOnce() -> Result<Vec<u8>>) -> Result<Self> {
        let mut parsed = PARSED.lock().unwrap();
        if let Some(font) = parsed.get(name) {
            return Ok(Self(font.clone(), name, RefCell::default()));
        }
        let settings = fontdue::FontSettings {
            scale: 16.0,
            ..Default::default()
        };
        let font = fontdue::Font::from_bytes(read()?, settings).map_err(anyhow::Error::msg)?;
        let font = Arc::new(font);
        parsed.insert(name, font.clone());
        Ok(Self(font, name, RefCell::default()))
    }

    fn glyph(&self, c: char) -> u16 {
        self.0.lookup_glyph_index(c)
    }

    /// Gives `then` the words laid out at `px`.
    fn run<T>(&self, s: &str, px: f32, then: impl FnOnce(&mut Run) -> T) -> T {
        let mut kept = self.2.borrow_mut();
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
        for id in s.chars().map(|c| self.glyph(c)) {
            let kern = self.kern(last.replace(id), id, px);
            run.width += kern;
            let m = self.0.metrics_indexed(id, px);
            let left = m.xmin as f32;
            if m.width > 0 && m.height > 0 {
                run.ink.0 = run.ink.0.min(run.width + left);
                run.ink.1 = run.ink.1.max(run.width + left + m.width as f32);
            }
            run.glyphs.push(Glyph {
                id,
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

    fn kern(&self, left: Option<u16>, right: u16, px: f32) -> f32 {
        left.and_then(|l| self.0.horizontal_kern_indexed(l, right, px))
            .unwrap_or(0.0)
    }

    /// Lines of at most `max` wide, broken at spaces (or mid-word if a word alone exceeds `max`).
    pub fn wrap(&self, s: &str, max: f32, px: f32) -> Vec<String> {
        let key = (max.to_bits(), px.to_bits());
        if let Some(lines) = self.2.borrow().wraps.get(&key).and_then(|w| w.get(s)) {
            return lines.clone();
        }
        let lines: Vec<_> = s
            .split('\n')
            .flat_map(|line| self.wrap_line(line.trim_end_matches('\r'), max, px))
            .collect();
        let mut kept = self.2.borrow_mut();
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
        let space_adv = self.0.metrics_indexed(space_g, px).advance_width;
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
                word_w += self.kern(word_last.replace(g), g, px)
                    + self.0.metrics_indexed(g, px).advance_width;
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
                    let adv = self.0.metrics_indexed(g, px).advance_width;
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
            .0
            .horizontal_line_metrics(px)
            .map_or(px, |m| m.ascent)
            .round();
        let (lo, hi) = self.run(s, px, |run| run.ink);
        let capital = self.0.metrics_indexed(self.glyph('H'), px).height as f32;
        Vec2::new((lo + hi) / 2.0, baseline - capital / 2.0) / dpi
    }

    /// Where the figures' ink starts and ends below `draw`'s top, at `size` px.
    pub fn figures(&self, size: f32) -> (f32, f32) {
        let ascent = self
            .0
            .horizontal_line_metrics(size)
            .map_or(size, |m| m.ascent);
        let m = self.0.metrics_indexed(self.glyph('0'), size);
        let bottom = ascent - m.ymin as f32;
        (bottom - m.height as f32, bottom)
    }

    /// Writes `s` at `size` px with its top left at `pos`, rasterized for `dpi`.
    #[allow(clippy::too_many_arguments)]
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
        let px = size * dpi;
        let ascent = self.0.horizontal_line_metrics(px).map_or(px, |m| m.ascent);
        // Whole pixels: between two, a thin stem fades.
        let mut x = (pos.x * dpi).round();
        let baseline = (f.snap_point(pos).y * dpi).round() + ascent.round();
        self.run(s, px, |run| {
            let atlas = Some(gfx.glyph_atlas());
            if run.atlas != atlas {
                for g in run.glyphs.iter_mut().filter(|g| g.size.min_element() > 0.0) {
                    g.uv = gfx.glyph_uv(self.1, px, g.id, || {
                        let (m, coverage) = self.0.rasterize_indexed(g.id, px);
                        let pixels = coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                        (m.width as u32, m.height as u32, pixels)
                    });
                }
                run.atlas = atlas;
            }
            let quads = run.glyphs.iter().filter_map(|g| {
                x += g.kern;
                let at = Vec2::new(x.round() + g.left, baseline + g.top);
                x += g.advance;
                let shown = g.size.min_element() > 0.0;
                shown.then(|| (crate::gfx::corners(at / dpi, g.size / dpi), g.uv))
            });
            f.quad_list(GLYPH_ATLAS, quads, color);
        });
    }
}
