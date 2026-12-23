use std::collections::BTreeMap;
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

/// A font and the name its glyphs are kept under.
pub struct Font(Arc<fontdue::Font>, &'static str);

/// Those parsed, for every screen: parsing Arial takes longer than loading a map's ground.
static PARSED: Mutex<BTreeMap<&str, Arc<fontdue::Font>>> = Mutex::new(BTreeMap::new());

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

    fn glyph(&self, c: char) -> u16 {
        self.0.lookup_glyph_index(c)
    }

    pub fn width(&self, s: &str, px: f32) -> f32 {
        let mut last = None;
        s.chars()
            .map(|c| {
                let g = self.glyph(c);
                let kern = self.kern(last.replace(g), g, px);
                kern + self.0.metrics_indexed(g, px).advance_width
            })
            .sum()
    }

    fn kern(&self, left: Option<u16>, right: u16, px: f32) -> f32 {
        left.and_then(|l| self.0.horizontal_kern_indexed(l, right, px))
            .unwrap_or(0.0)
    }

    /// Lines of at most `max` wide, broken at spaces (or mid-word if a word alone exceeds `max`).
    pub fn wrap(&self, s: &str, max: f32, px: f32) -> Vec<String> {
        s.split('\n')
            .flat_map(|line| self.wrap_line(line.trim_end_matches('\r'), max, px))
            .collect()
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
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        let mut x = 0.;
        let mut last = None;
        for c in s.chars() {
            let g = self.glyph(c);
            x += self.kern(last.replace(g), g, px);
            let m = self.0.metrics_indexed(g, px);
            if m.width > 0 && m.height > 0 {
                lo = lo.min(x + m.xmin as f32);
                hi = hi.max(x + m.xmin as f32 + m.width as f32);
            }
            x += m.advance_width;
        }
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
        let mut last = None;
        for c in s.chars() {
            let g = self.glyph(c);
            x += self.kern(last.replace(g), g, px);
            let m = self.0.metrics_indexed(g, px);
            if m.width > 0 && m.height > 0 {
                let uv = gfx.glyph_uv(self.1, px, g, || {
                    let (m, coverage) = self.0.rasterize_indexed(g, px);
                    let pixels = coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                    (m.width as u32, m.height as u32, pixels)
                });
                let at = Vec2::new(
                    x.round() + m.xmin as f32,
                    baseline - m.height as f32 - m.ymin as f32,
                );
                let size = Vec2::new(m.width as f32, m.height as f32);
                f.glyph(GLYPH_ATLAS, at / dpi, size / dpi, uv, color);
            }
            x += m.advance_width;
        }
    }
}
