//! Draws the window, after the Windows client's patcher (`AutoPatch.exe`): 640 × 466, a
//! painting, and under it a strip with a line of text and a bar (`AutoPatch/GUI.ini`).

use anyhow::{Context, Result};
use image::{RgbaImage, imageops};

pub const SIZE: (u32, u32) = (640, 466);
/// The bar's well, and the line of text over it.
const BAR: [f32; 4] = [24.0, 437.0, 592.0, 17.0];
const LINE: f32 = 429.0;
/// The buttons, from the right (`button_large`, 92 × 30), and their words' size.
const BUTTON: [f32; 4] = [532.0, 373.0, 92.0, 30.0];
const BUTTON_PX: f32 = 15.0;
const PX: f32 = 12.0;
/// The game's name, where the patcher's paintings have it.
const NAME: (f32, f32, f32) = (620.0, 38.0, 36.0);

type Color = [u8; 3];
/// As the login panel's words, and under the pointer.
const GOLD: Color = [0xdb, 0xa9, 0x4c];
const INK: Color = [255, 245, 219];
/// A button's words (`kit::CREAM`).
const CREAM: Color = [236, 226, 196];
const WHITE: Color = [255; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Play,
    Retry,
    Repair,
    /// Opens the page a new launcher is on.
    Get,
    Language,
}

/// What the window shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub line: String,
    /// How full the bar is, 0 to 1.
    pub bar: f32,
    /// From the right.
    pub buttons: Vec<Action>,
    pub links: Vec<Action>,
}

struct Scaled {
    scale: f32,
    window: RgbaImage,
    bar: RgbaImage,
    button: RgbaImage,
    button_held: RgbaImage,
    frame: RgbaImage,
}

pub struct Art {
    window: RgbaImage,
    bar: RgbaImage,
    button: RgbaImage,
    text: fontdue::Font,
    title: fontdue::Font,
    scaled: Option<Scaled>,
}

fn word(action: Action) -> &'static str {
    match action {
        Action::Play => data::text("launcher_play"),
        Action::Retry => data::text("launcher_retry"),
        Action::Repair => data::text("launcher_repair"),
        Action::Get => data::text("launcher_get"),
        Action::Language => data::lang().name(),
    }
}

pub fn icon() -> Option<RgbaImage> {
    let icon = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
    Some(image::load_from_memory(icon).ok()?.into_rgba8())
}

impl Art {
    pub fn load() -> Result<Self> {
        let picture = |bytes: &[u8]| -> Result<RgbaImage> {
            Ok(image::load_from_memory(bytes)
                .context("built without its art (assets/game/launcher)")?
                .into_rgba8())
        };
        let font = |bytes: &[u8]| {
            fontdue::Font::from_bytes(bytes, Default::default())
                .map_err(|e| anyhow::anyhow!("built without its fonts: {e}"))
        };
        Ok(Self {
            window: picture(include_bytes!(concat!(env!("OUT_DIR"), "/window.jpg")))?,
            bar: picture(include_bytes!(concat!(env!("OUT_DIR"), "/bar.png")))?,
            button: picture(include_bytes!(concat!(env!("OUT_DIR"), "/button.png")))?,
            text: font(include_bytes!(concat!(env!("OUT_DIR"), "/Arimo.ttf")))?,
            title: font(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/letters_serif.ttf"
            )))?,
            scaled: None,
        })
    }

    /// Where each control is, in the window's own pixels.
    fn places(&self, view: &View) -> Vec<(Action, [f32; 4])> {
        let [x, y, w, h] = BUTTON;
        let buttons = view.buttons.iter().enumerate();
        let mut places: Vec<_> = buttons
            .map(|(i, &action)| (action, [x - i as f32 * (w + 8.0), y, w, h]))
            .collect();
        let mut right = BAR[0] + BAR[2] - 3.0;
        for &action in &view.links {
            let width = width(&self.text, word(action), PX);
            places.push((action, [right - width, LINE - 11.0, width, 16.0]));
            right -= width + 16.0;
        }
        places
    }

    pub fn hit(&self, view: &View, (x, y): (f32, f32)) -> Option<Action> {
        let places = self.places(view).into_iter();
        places
            .rev()
            .find(|(_, [left, top, w, h])| {
                (*left..left + w).contains(&x) && (*top..top + h).contains(&y)
            })
            .map(|(action, _)| action)
    }

    /// The window at `scale`; `over` is under the pointer, and `held` pressed.
    pub fn draw(
        &mut self,
        view: &View,
        scale: f32,
        over: Option<Action>,
        held: bool,
    ) -> &RgbaImage {
        let places = self.places(view);
        if self.scaled.as_ref().is_none_or(|s| s.scale != scale) {
            let to = |v: f32| (v * scale).round() as u32;
            let mut window = resized(&self.window, to(SIZE.0 as f32), to(SIZE.1 as f32));
            let (right, baseline, px) = NAME;
            let left = right - width(&self.title, data::APP_NAME, px);
            Pen {
                out: &mut window,
                scale,
            }
            .write(&self.title, data::APP_NAME, left, baseline, px, GOLD);
            let bar = resized(&self.bar, to(BAR[2]), to(BAR[3]));
            let button = resized(&self.button, to(BUTTON[2]), to(BUTTON[3]));
            let mut button_held = button.clone();
            for p in button_held.pixels_mut() {
                let [r, g, b, a] = p.0;
                p.0 = [tint(r), tint(g), tint(b), a];
            }
            let frame = window.clone();
            self.scaled = Some(Scaled {
                scale,
                window,
                bar,
                button,
                button_held,
                frame,
            });
        }
        let s = self.scaled.as_mut().unwrap();
        s.frame.as_mut().copy_from_slice(s.window.as_raw());
        let at = |v: f32| (v * scale).round() as i64;

        let full = (s.bar.width() as f32 * view.bar.clamp(0.0, 1.0)).round() as u32;
        if full > 0 {
            let shown = imageops::crop_imm(&s.bar, 0, 0, full, s.bar.height());
            imageops::overlay(&mut s.frame, &*shown, at(BAR[0]), at(BAR[1]));
        }

        let links = places.iter().filter(|(a, _)| view.links.contains(a));
        let room = links.map(|(_, r)| r[0]).fold(BAR[0] + BAR[2], f32::min) - BAR[0] - 12.0;
        let fit = fit_px(&self.text, &view.line, PX, room);
        let mut pen = Pen {
            out: &mut s.frame,
            scale,
        };
        pen.write(&self.text, &view.line, BAR[0] + 3.0, LINE, fit, WHITE);
        for (action, [x, y, w, h]) in places {
            let on = over == Some(action);
            if view.links.contains(&action) {
                let color = if on { INK } else { GOLD };
                pen.write(&self.text, word(action), x, LINE, PX, color);
                continue;
            }
            let pressed = on && held;
            let face = if pressed { &s.button_held } else { &s.button };
            imageops::overlay(pen.out, face, at(x), at(y));
            let word = word(action);
            let px = fit_px(&self.title, word, BUTTON_PX, w - 18.0);
            let left = x + (w - width(&self.title, word, px)) / 2.0;
            let color = if on && !held {
                INK
            } else if pressed {
                CREAM.map(tint)
            } else {
                CREAM
            };
            pen.write(&self.title, word, left, y + h / 2.0 + px * 0.33, px, color);
        }
        &s.frame
    }
}

/// Darker while held, as the client's.
fn tint(v: u8) -> u8 {
    v / 2 + v / 8
}

fn fit_px(font: &fontdue::Font, text: &str, max_px: f32, room: f32) -> f32 {
    let w = width(font, text, max_px);
    if w > 0.0 && room > 0.0 {
        max_px * (room / w).min(1.0)
    } else {
        max_px
    }
}

fn resized(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (w, h) = (w.max(1), h.max(1));
    if img.dimensions() == (w, h) {
        return img.clone();
    }
    imageops::resize(img, w, h, imageops::FilterType::Lanczos3)
}

fn width(font: &fontdue::Font, text: &str, px: f32) -> f32 {
    text.chars()
        .map(|c| font.metrics(c, px).advance_width)
        .sum()
}

struct Pen<'a> {
    out: &'a mut RgbaImage,
    scale: f32,
}

impl Pen<'_> {
    /// Writes with a dark edge, as over the painting and the strip's pattern plain letters
    /// are lost.
    fn write(
        &mut self,
        font: &fontdue::Font,
        text: &str,
        x: f32,
        baseline: f32,
        px: f32,
        color: Color,
    ) {
        if text.is_empty() || px <= 0.0 {
            return;
        }
        let mut cursor = x * self.scale;
        let baseline = (baseline * self.scale).round() as i32;
        let size = px * self.scale;
        let glyphs: Vec<_> = text
            .chars()
            .map(|c| {
                let (m, coverage) = font.rasterize(c, size);
                let left = cursor.round() as i32 + m.xmin;
                let top = baseline - m.ymin - m.height as i32;
                cursor += m.advance_width;
                (left, top, m.width, m.height, coverage)
            })
            .collect();
        let edge = (self.scale.round() as i32).max(1);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if (dx, dy) != (0, 0) {
                    self.stamp(&glyphs, (dx * edge, dy * edge), [10, 14, 22], 0.45);
                }
            }
        }
        self.stamp(&glyphs, (0, 0), color, 1.0);
    }

    fn stamp(
        &mut self,
        glyphs: &[(i32, i32, usize, usize, Vec<u8>)],
        shift: (i32, i32),
        color: Color,
        strength: f32,
    ) {
        let (img_w, img_h) = (self.out.width() as i32, self.out.height() as i32);
        let stride = self.out.width() as usize * 4;
        let raw = self.out.as_mut();
        let scale_a = strength / 255.0;
        for (left, top, gw, gh, coverage) in glyphs {
            if *gw == 0 || *gh == 0 {
                continue;
            }
            let (x0, y0) = (*left + shift.0, *top + shift.1);
            let gx_start = (-x0).max(0) as usize;
            let gy_start = (-y0).max(0) as usize;
            let gx_end = (img_w - x0).clamp(0, *gw as i32) as usize;
            let gy_end = (img_h - y0).clamp(0, *gh as i32) as usize;
            for gy in gy_start..gy_end {
                let row_cov = &coverage[gy * *gw..];
                let row_off = (y0 + gy as i32) as usize * stride;
                for gx in gx_start..gx_end {
                    let alpha = row_cov[gx];
                    if alpha == 0 {
                        continue;
                    }
                    let a = f32::from(alpha) * scale_a;
                    let inv = 1.0 - a;
                    let px = &mut raw[row_off + (x0 + gx as i32) as usize * 4..];
                    for (u, c) in px[..3].iter_mut().zip(color) {
                        *u = (f32::from(*u) * inv + f32::from(c) * a).round() as u8;
                    }
                }
            }
        }
    }
}
