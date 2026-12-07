use anyhow::{Result, bail};

#[derive(Clone)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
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
