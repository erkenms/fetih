use anyhow::{Result, bail};

#[derive(Clone)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    if data.starts_with(b"DDS ") && data.len() >= 20 {
        let height = u32::from_le_bytes(data[12..16].try_into().ok()?);
        let width = u32::from_le_bytes(data[16..20].try_into().ok()?);
        return (width > 0 && height > 0).then_some((width, height));
    }
    let cursor = std::io::Cursor::new(data);
    let dims = image::ImageReader::new(cursor)
        .with_guessed_format()
        .ok()
        .and_then(|r| r.into_dimensions().ok())
        .or_else(|| {
            image::ImageReader::with_format(std::io::Cursor::new(data), image::ImageFormat::Tga)
                .into_dimensions()
                .ok()
        })?;
    (dims.0 > 0 && dims.1 > 0).then_some(dims)
}

pub fn decode(data: &[u8]) -> Result<Rgba> {
    if data.starts_with(b"DDS ") {
        return dds(data);
    }
    // Some `.dds` files are TGA without a header the guesser knows.
    let img = image::load_from_memory(data)
        .or_else(|_| image::load_from_memory_with_format(data, image::ImageFormat::Tga))?
        .to_rgba8();
    Ok(Rgba {
        width: img.width(),
        height: img.height(),
        pixels: img.into_raw(),
    })
}

fn dds(d: &[u8]) -> Result<Rgba> {
    if d.len() < 128 {
        bail!("short DDS");
    }
    let u = |at: usize| u32::from_le_bytes(d[at..at + 4].try_into().unwrap());
    let (height, width) = (u(12), u(16));
    let flags = u(80);
    let body = &d[128..];
    let mut out = vec![0u8; (width * height * 4) as usize];
    if flags & 4 != 0 {
        let block = match &d[84..88] {
            b"DXT1" => 8,
            b"DXT2" | b"DXT3" | b"DXT4" | b"DXT5" => 16,
            other => bail!("DDS {:?} not supported", String::from_utf8_lossy(other)),
        };
        let kind = d[87];
        let (bw, bh) = (width.div_ceil(4), height.div_ceil(4));
        if body.len() < (bw * bh * block) as usize {
            bail!("short DDS body");
        }
        for by in 0..bh {
            for bx in 0..bw {
                let b = &body[((by * bw + bx) * block) as usize..][..block as usize];
                let px = match kind {
                    b'1' => bc1(b, true),
                    b'2' | b'3' => {
                        let mut px = bc1(&b[8..], false);
                        for (i, p) in px.iter_mut().enumerate() {
                            let a = (b[i / 2] >> ((i % 2) * 4)) & 0xF;
                            p[3] = a * 17;
                        }
                        px
                    }
                    _ => {
                        let mut px = bc1(&b[8..], false);
                        let alphas = bc3_alpha(&b[..8]);
                        for (p, a) in px.iter_mut().zip(alphas) {
                            p[3] = a;
                        }
                        px
                    }
                };
                for (i, p) in px.iter().enumerate() {
                    let (x, y) = (bx * 4 + i as u32 % 4, by * 4 + i as u32 / 4);
                    if x < width && y < height {
                        let at = ((y * width + x) * 4) as usize;
                        out[at..at + 4].copy_from_slice(p);
                    }
                }
            }
        }
    } else {
        let bits = u(88);
        let masks = [u(92), u(96), u(100), u(104)];
        let has_alpha = flags & 1 != 0 && masks[3] != 0;
        let bpp = (bits / 8) as usize;
        if bpp == 0 || body.len() < (width * height) as usize * bpp {
            bail!("short DDS body");
        }
        for i in 0..(width * height) as usize {
            let mut v = 0u32;
            for k in 0..bpp {
                v |= (body[i * bpp + k] as u32) << (8 * k);
            }
            for (c, &mask) in masks.iter().enumerate() {
                out[i * 4 + c] = if c == 3 && !has_alpha {
                    255
                } else {
                    channel(v, mask)
                };
            }
        }
    }
    Ok(Rgba {
        width,
        height,
        pixels: out,
    })
}

fn channel(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max = mask >> shift;
    (((v & mask) >> shift) * 255 / max) as u8
}

fn rgb565(c: u16) -> [u8; 4] {
    let r = ((c >> 11) & 31) as u32;
    let g = ((c >> 5) & 63) as u32;
    let b = (c & 31) as u32;
    [
        (r * 255 / 31) as u8,
        (g * 255 / 63) as u8,
        (b * 255 / 31) as u8,
        255,
    ]
}

fn bc1(b: &[u8], punch_through: bool) -> [[u8; 4]; 16] {
    let c0 = u16::from_le_bytes([b[0], b[1]]);
    let c1 = u16::from_le_bytes([b[2], b[3]]);
    let (p0, p1) = (rgb565(c0), rgb565(c1));
    let mix = |a: u8, b: u8, wa: u32, wb: u32| ((a as u32 * wa + b as u32 * wb) / (wa + wb)) as u8;
    let mut pal = [p0, p1, [0; 4], [0; 4]];
    if c0 > c1 || !punch_through {
        for c in 0..3 {
            pal[2][c] = mix(p0[c], p1[c], 2, 1);
            pal[3][c] = mix(p0[c], p1[c], 1, 2);
        }
        pal[2][3] = 255;
        pal[3][3] = 255;
    } else {
        for c in 0..3 {
            pal[2][c] = mix(p0[c], p1[c], 1, 1);
        }
        pal[2][3] = 255;
    }
    let bits = u32::from_le_bytes(b[4..8].try_into().unwrap());
    std::array::from_fn(|i| pal[((bits >> (2 * i)) & 3) as usize])
}

fn bc3_alpha(b: &[u8]) -> [u8; 16] {
    let (a0, a1) = (b[0] as u32, b[1] as u32);
    let mut pal = [a0, a1, 0, 0, 0, 0, 0, 255];
    if a0 > a1 {
        for i in 1..7 {
            pal[i + 1] = ((7 - i as u32) * a0 + i as u32 * a1) / 7;
        }
    } else {
        for i in 1..5 {
            pal[i + 1] = ((5 - i as u32) * a0 + i as u32 * a1) / 5;
        }
        pal[6] = 0;
    }
    let mut bits = 0u64;
    for i in 0..6 {
        bits |= (b[2 + i] as u64) << (8 * i);
    }
    std::array::from_fn(|i| pal[((bits >> (3 * i)) & 7) as usize] as u8)
}

/// Halves the image down to 1×1, full size first, averaging in linear light with premultiplied
/// alpha so transparent texels neither darken nor bleed into what's left.
pub fn mips(img: &Rgba) -> Vec<Rgba> {
    static TO_LINEAR: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
        std::array::from_fn(|v| {
            let c = v as f32 / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        })
    });
    let to_linear = &*TO_LINEAR;
    fn encode(c: f32) -> u8 {
        let c = c.clamp(0.0, 1.0);
        let s = if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5) as u8
    }
    // Only buckets crossing a rounding boundary need the power function.
    static SRGB: std::sync::LazyLock<[u8; 8193]> =
        std::sync::LazyLock::new(|| std::array::from_fn(|i| encode(i as f32 / 8192.0)));
    let table = &*SRGB;
    let to_srgb = |c: f32| {
        let i = ((c * 8192.0) as usize).min(8191);
        if table[i] == table[i + 1] {
            table[i]
        } else {
            encode(c)
        }
    };
    let mut levels = vec![img.clone()];
    let pixels = img.pixels.as_chunks::<4>().0;
    let mut linear = Vec::new();
    let (mut w, mut h) = (img.width, img.height);
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![[0.0f32; 4]; (nw * nh) as usize];
        let mut bytes = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let src = ((y * 2 + dy).min(h - 1) * w + (x * 2 + dx).min(w - 1)) as usize;
                    let p = if linear.is_empty() {
                        let [r, g, b, alpha] = pixels[src];
                        let a = alpha as f32 / 255.0;
                        [
                            to_linear[r as usize] * a,
                            to_linear[g as usize] * a,
                            to_linear[b as usize] * a,
                            a,
                        ]
                    } else {
                        linear[src]
                    };
                    for c in 0..4 {
                        sum[c] += p[c] * 0.25;
                    }
                }
                let i = (y * nw + x) as usize;
                next[i] = sum;
                let a = sum[3];
                let un = |c: f32| if a > 0.0 { to_srgb(c / a) } else { 0 };
                bytes[i * 4..i * 4 + 4].copy_from_slice(&[
                    un(sum[0]),
                    un(sum[1]),
                    un(sum[2]),
                    (a * 255.0 + 0.5) as u8,
                ]);
            }
        }
        levels.push(Rgba {
            width: nw,
            height: nh,
            pixels: bytes,
        });
        linear = next;
        (w, h) = (nw, nh);
    }
    levels
}

/// Bytes of a BC7 texture with every level down to 1×1: 16 a 4×4 block, a level's edge
/// blocks padded out.
pub(crate) fn bc7_len(width: u32, height: u32) -> usize {
    let (mut w, mut h, mut n) = (width, height, 0);
    loop {
        n += (w.div_ceil(4) * h.div_ceil(4) * 16) as usize;
        if w == 1 && h == 1 {
            return n;
        }
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
}

#[test]
fn mipmaps_average_linear_light_and_ignore_transparent_colors() {
    let levels = mips(&Rgba {
        width: 4,
        height: 1,
        pixels: vec![
            0, 0, 0, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 255, 255,
        ],
    });
    assert_eq!(levels[1].pixels, [188, 188, 188, 255, 0, 0, 255, 128]);
    assert_eq!(levels[2].pixels, [156, 156, 213, 191]);
}

#[test]
fn mipmaps_preserve_every_srgb_gray() {
    let img = Rgba {
        width: 512,
        height: 1,
        pixels: (0..=255).flat_map(|v| [v, v, v, 255].repeat(2)).collect(),
    };
    let levels = mips(&img);
    for (v, pixel) in levels[1].pixels.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(*pixel, [v as u8, v as u8, v as u8, 255]);
    }
}
