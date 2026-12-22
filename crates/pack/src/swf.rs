//! The bitmaps in the Windows client's Flash login (`data/main/flash`), which the Mac client
//! draws natively with art of its own, but not the account panel or the server list; and the
//! login's opening, a video of two fire dragons that become the upper bar's.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use image::{Rgba, RgbaImage};

/// A movie's tags in order, those in its sprites included: each one's code and body.
fn tags(file: &Path) -> Result<Vec<(u16, Vec<u8>)>> {
    let raw = std::fs::read(file).with_context(|| format!("no {}", file.display()))?;
    let d = match &raw[..3] {
        b"FWS" => raw,
        b"CWS" => {
            let mut d = raw[..8].to_vec();
            flate2::read::ZlibDecoder::new(&raw[8..]).read_to_end(&mut d)?;
            d
        }
        _ => bail!("{} is not a Flash movie", file.display()),
    };
    // The header's frame rectangle is 5 bits of field width and four fields of it.
    let bits = 5 + 4 * usize::from(d[8] >> 3);
    let mut out = Vec::new();
    walk(&d[8 + bits.div_ceil(8) + 4..], &mut out)?;
    Ok(out)
}

fn walk(d: &[u8], out: &mut Vec<(u16, Vec<u8>)>) -> Result<()> {
    let mut p = 0;
    while p + 2 <= d.len() {
        let head = u16::from_le_bytes([d[p], d[p + 1]]);
        p += 2;
        let (tag, mut len) = (head >> 6, usize::from(head & 63));
        if len == 63 {
            len = u32::from_le_bytes(d[p..p + 4].try_into()?) as usize;
            p += 4;
        }
        let body = d.get(p..p + len).context("tag runs past the end")?;
        p += len;
        match tag {
            0 => break,
            // DefineSprite: its id and frame count, then its own tags.
            39 => walk(&body[4..], out)?,
            _ => out.push((tag, body.to_vec())),
        }
    }
    Ok(())
}

/// A movie's bitmaps by character id: lossless ones and JPEGs, with their alpha.
fn bitmaps(file: &Path) -> Result<HashMap<u16, RgbaImage>> {
    let mut out = HashMap::new();
    for (tag, body) in tags(file)? {
        let id = || u16::from_le_bytes([body[0], body[1]]);
        match tag {
            // DefineBitsJPEG2 and 3: their encoding tables and image may come as two JPEGs, the
            // first's end and the second's start between them.
            21 | 35 => {
                let (jpeg, alpha) = if tag == 35 {
                    let n = u32::from_le_bytes(body[2..6].try_into()?) as usize;
                    (&body[6..6 + n], Some(&body[6 + n..]))
                } else {
                    (&body[2..], None)
                };
                let mut jpeg = jpeg.to_vec();
                if let Some(i) = jpeg.windows(4).position(|w| w == [0xff, 0xd9, 0xff, 0xd8]) {
                    jpeg.drain(i..i + 4);
                }
                let mut img = image::load_from_memory(&jpeg)?.to_rgba8();
                if let Some(alpha) = alpha.filter(|a| !a.is_empty()) {
                    let mut a = Vec::new();
                    flate2::read::ZlibDecoder::new(alpha).read_to_end(&mut a)?;
                    for (px, &a) in img.pixels_mut().zip(&a) {
                        px.0[3] = a;
                    }
                }
                out.insert(id(), img);
            }
            // DefineBitsLossless2 in 32-bit ARGB, premultiplied.
            36 if body[2] == 5 => {
                let (w, h) = (
                    u16::from_le_bytes([body[3], body[4]]),
                    u16::from_le_bytes([body[5], body[6]]),
                );
                let mut argb = Vec::new();
                flate2::read::ZlibDecoder::new(&body[7..]).read_to_end(&mut argb)?;
                let mut img = RgbaImage::new(w.into(), h.into());
                for (px, c) in img.pixels_mut().zip(argb.as_chunks::<4>().0) {
                    let a = c[0];
                    let un = |v: u8| match a {
                        0 => 0,
                        a => (u16::from(v) * 255 / u16::from(a)).min(255) as u8,
                    };
                    *px = Rgba([un(c[1]), un(c[2]), un(c[3]), a]);
                }
                out.insert(id(), img);
            }
            _ => {}
        }
    }
    Ok(out)
}

/// Decodes the login's opening (`loginFlash`'s only video, Sorenson H.263) into `to`, a PNG a
/// frame from `00.png`, through `ffmpeg`: its frames go in an FLV as they are.
fn opening(file: &Path, to: &Path) -> Result<()> {
    let tags = tags(file)?;
    let stream = tags
        .iter()
        .find(|(tag, _)| *tag == 60)
        .context("no video")?;
    anyhow::ensure!(stream.1[9] == 2, "the opening is not Sorenson H.263");
    let mut flv = b"FLV\x01\x01\0\0\0\x09\0\0\0\0".to_vec();
    let frames = tags.iter().filter(|(tag, _)| *tag == 61);
    for (i, (_, body)) in frames.enumerate() {
        // A key frame first, then inter frames, 33 ms apart.
        let kind = if i == 0 { 0x12 } else { 0x22 };
        let data = [&[kind][..], &body[4..]].concat();
        let ms = (i as u32 * 33).to_be_bytes();
        flv.push(9);
        flv.extend_from_slice(&(data.len() as u32).to_be_bytes()[1..]);
        flv.extend_from_slice(&[ms[1], ms[2], ms[3], ms[0], 0, 0, 0]);
        flv.extend_from_slice(&data);
        flv.extend_from_slice(&(11 + data.len() as u32).to_be_bytes());
    }
    std::fs::create_dir_all(to)?;
    let mut ffmpeg = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "flv", "-i", "pipe:0"])
        .args(["-start_number", "0"])
        .arg(to.join("%02d.png"))
        .stdin(std::process::Stdio::piped())
        .spawn()
        .context("the login's opening needs ffmpeg")?;
    ffmpeg.stdin.take().context("no stdin")?.write_all(&flv)?;
    anyhow::ensure!(
        ffmpeg.wait()?.success(),
        "ffmpeg could not decode the opening"
    );
    Ok(())
}

/// Writes the account panel, its two buttons and one server's picture into `to`, named by
/// what they are.
pub fn login_art(client: &Path, to: &Path) -> Result<()> {
    let flash = client.join("data/main/flash");
    std::fs::create_dir_all(to)?;
    let login = bitmaps(&flash.join("loginFlash.swf"))?;
    let take = |set: &HashMap<u16, RgbaImage>, id: u16| {
        set.get(&id)
            .cloned()
            .with_context(|| format!("no bitmap {id}"))
    };
    let mut panel = take(&login, 4)?;
    unlabel(&mut panel);
    unfold(&mut panel);
    panel.save(to.join("panel.png"))?;
    for (id, name) in [
        (7, "save"),
        (9, "save_over"),
        (11, "save_down"),
        (14, "clear"),
        (16, "clear_over"),
        (18, "clear_down"),
    ] {
        take(&login, id)?.save(to.join(format!("{name}.png")))?;
    }
    // `Group1/server2`: a misty mountain, the server's picture.
    take(&bitmaps(&flash.join("Group1/server2.swf"))?, 1)?.save(to.join("server.png"))?;
    opening(&flash.join("loginFlash.swf"), &to.join("opening"))
}

/// Paints the panel's English "Account:" and "Password:" over with its plate, so the labels
/// can be drawn in the player's language: each row of the label takes the plate's colour
/// just left of it.
fn unlabel(panel: &mut RgbaImage) {
    let [x0, y0, x1, y1] = LABELS;
    for y in y0..y1 {
        let plate = *panel.get_pixel(x0 - 1, y);
        for x in x0..x1 {
            panel.put_pixel(x, y, plate);
        }
    }
}

/// Fills the account field's drop-down slot (a list of saved accounts; we keep one) with the
/// end of the password field below it, so both fields are one width.
fn unfold(panel: &mut RgbaImage) {
    let [x0, x1, from, to, rows] = SLOT;
    for y in 0..rows {
        for x in x0..x1 {
            let p = *panel.get_pixel(x, from + y);
            panel.put_pixel(x, to + y, p);
        }
    }
}

/// The drop-down's columns, the password field's first inner row, the account field's, and
/// their height, measured.
const SLOT: [u32; 5] = [330, 358, 67, 37, 23];

/// Where the panel's labels are, measured on its picture: left, top, right and bottom.
const LABELS: [u32; 4] = [147, 37, 209, 87];
