use anyhow::{Context, Result};
use glam::Vec2;
use tq::tex::Rgba;

use crate::gfx::{Frame, Gfx};

/// `ini/Font.ini`: the client writes in Arial 12.
pub const PX: f32 = 12.0;

/// A font, and the name its glyphs are kept under.
pub struct Font(fontdue::Font, &'static str);

impl Font {
    pub fn load() -> Result<Self> {
        Self::open("Arial", &[
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/Library/Fonts/Arial.ttf",
            "C:/Windows/Fonts/arial.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/Arial.ttf",
        ])
    }

    /// The bold serif the client's buttons are labelled in.
    pub fn serif() -> Result<Self> {
        Self::open("Times New Roman Bold", &[
            "/System/Library/Fonts/Supplemental/Times New Roman Bold.ttf",
            "/Library/Fonts/Times New Roman Bold.ttf",
            "C:/Windows/Fonts/timesbd.ttf",
            "/usr/share/fonts/truetype/msttcorefonts/Times_New_Roman_Bold.ttf",
        ])
    }

    fn open(name: &'static str, paths: &[&str]) -> Result<Self> {
        let bytes = paths.iter().find_map(|p| std::fs::read(p).ok()).with_context(|| format!("no {name} font"))?;
        let font = fontdue::Font::from_bytes(bytes, Default::default()).map_err(anyhow::Error::msg)?;
        Ok(Self(font, name))
    }

    pub fn width(&self, s: &str, px: f32) -> f32 {
        s.chars().map(|c| self.0.metrics(c, px).advance_width).sum()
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
        for c in s.chars() {
            let m = self.0.metrics(c, px);
            if m.width > 0 && m.height > 0 {
                let key = format!("glyph {} {px} {c}", self.1);
                if !gfx.has(&key) {
                    let (m, coverage) = self.0.rasterize(c, px);
                    let pixels = coverage.iter().flat_map(|&a| [255, 255, 255, a]).collect();
                    gfx.upload(&key, &Rgba { width: m.width as u32, height: m.height as u32, pixels });
                }
                let at = Vec2::new(
                    (x + m.xmin as f32).round(),
                    baseline - m.height as f32 - m.ymin as f32,
                );
                let size = Vec2::new(m.width as f32, m.height as f32);
                f.quad(&key, at / dpi, size / dpi, [0.0, 0.0, 1.0, 1.0], color);
            }
            x += m.advance_width;
        }
    }
}
