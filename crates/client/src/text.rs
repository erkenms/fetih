use anyhow::{Context, Result};
use glam::Vec2;
use tq::Vfs;
use tq::tex::Rgba;

use crate::gfx::{Frame, Gfx};

/// Text size: the client writes in Arial 12 (`ini/Font.ini`); Alegreya is smaller on the same size.
pub const PX: f32 = 13.0;

/// A font, the name its glyphs are kept under, and the glyph of its tabular lining `0`: the
/// bundled fonts default to old-style figures, which read as letters (`0` as `o`).
pub struct Font(fontdue::Font, &'static str, u16);

impl Font {
    /// Alegreya, for text (SIL Open Font License), which `pack` puts in the client's files.
    pub fn text(vfs: &Vfs) -> Result<Self> {
        Self::open(vfs, "Alegreya", "fonts/Alegreya.ttf", 1728)
    }

    /// Alegreya SC, for titles and buttons.
    pub fn title(vfs: &Vfs) -> Result<Self> {
        Self::open(vfs, "Alegreya SC", "fonts/AlegreyaSC-Bold.ttf", 1183)
    }

    fn open(vfs: &Vfs, name: &'static str, path: &str, zero: u16) -> Result<Self> {
        let bytes = vfs.read(path).with_context(|| format!("no {path}; run `cargo run -p pack files`"))?;
        let font = fontdue::Font::from_bytes(bytes, Default::default()).map_err(anyhow::Error::msg)?;
        Ok(Self(font, name, zero))
    }

    fn glyph(&self, c: char) -> u16 {
        match c.to_digit(10) {
            Some(d) => self.2 + d as u16,
            None => self.0.lookup_glyph_index(c),
        }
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
        left.and_then(|l| self.0.horizontal_kern_indexed(l, right, px)).unwrap_or(0.0)
    }

    /// Lines of at most `max` wide, broken at spaces (or mid-word if a word alone exceeds `max`).
    pub fn wrap(&self, s: &str, max: f32, px: f32) -> Vec<String> {
        let mut lines = vec![String::new()];
        for word in s.split(' ') {
            let line = lines.last_mut().unwrap();
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if self.width(&next, px) <= max {
                *line = next;
                continue;
            }
            if !line.is_empty() {
                lines.push(String::new());
            }
            if self.width(word, px) <= max {
                *lines.last_mut().unwrap() = word.to_string();
            } else {
                for ch in word.chars() {
                    let line = lines.last_mut().unwrap();
                    let mut cand = line.clone();
                    cand.push(ch);
                    if self.width(&cand, px) > max && !line.is_empty() {
                        lines.push(ch.to_string());
                    } else {
                        line.push(ch);
                    }
                }
            }
        }
        lines
    }

    /// Writes `s` at `size` px with its top left at `pos`, rasterized for `dpi`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, gfx: &mut Gfx, f: &mut Frame, s: &str, pos: Vec2, size: f32, color: [f32; 4], dpi: f32) {
        let px = size * dpi;
        let ascent = self.0.horizontal_line_metrics(px).map_or(px, |m| m.ascent);
        let mut x = pos.x * dpi;
        let baseline = (pos.y * dpi + ascent).round();
        let mut last = None;
        for c in s.chars() {
            let g = self.glyph(c);
            x += self.kern(last.replace(g), g, px);
            let m = self.0.metrics_indexed(g, px);
            if m.width > 0 && m.height > 0 {
                let key = format!("glyph {} {px} {c}", self.1);
                if !gfx.has(&key) {
                    let (m, coverage) = self.0.rasterize_indexed(g, px);
                    let pixels = coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                    gfx.upload(&key, &Rgba { width: m.width as u32, height: m.height as u32, pixels });
                }
                let at = Vec2::new(
                    x + m.xmin as f32,
                    baseline - m.height as f32 - m.ymin as f32,
                );
                let size = Vec2::new(m.width as f32, m.height as f32);
                f.glyph(&key, at / dpi, size / dpi, [0.0, 0.0, 1.0, 1.0], color);
            }
            x += m.advance_width;
        }
    }
}
