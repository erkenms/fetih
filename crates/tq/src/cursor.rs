use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use image::RgbaImage;

use crate::{Vfs, u32_at};

pub struct Frame {
    pub image: RgbaImage,
    pub hotspot: [u16; 2],
}

pub struct CursorArt {
    pub frames: Vec<Frame>,
    steps: Vec<(usize, u64)>,
    duration: u64,
}

impl CursorArt {
    pub fn load(vfs: &Vfs, path: &str) -> Result<Self> {
        let data = vfs.read(path).with_context(|| format!("missing {path}"))?;
        if !data.starts_with(b"RIFF") {
            return Ok(Self::still(cur(&data)?));
        }
        ensure!(data.get(8..12) == Some(b"ACON"), "expected RIFF ACON");
        let mut frames = Vec::new();
        let mut header = None;
        let mut rates = None;
        let mut sequence = None;
        for (id, chunk) in chunks(&data[12..])? {
            match id {
                b"anih" => header = Some(chunk),
                b"rate" => rates = Some(chunk),
                b"seq " => sequence = Some(chunk),
                b"LIST" if chunk.starts_with(b"fram") => {
                    for (id, frame) in chunks(&chunk[4..])? {
                        if id == b"icon" {
                            frames.push(cur(frame)?);
                        }
                    }
                }
                _ => {}
            }
        }

        let header = header.context("missing ANI header")?;
        let count = u32_at(header, 8)? as usize;
        let rate = u32_at(header, 28)?;
        let flags = u32_at(header, 32)?;
        ensure!(flags & 1 != 0 && count > 0, "expected ANI cursor frames");
        if flags & 2 != 0 {
            ensure!(
                sequence.is_some_and(|s| count <= s.len() / 4),
                "short ANI sequence"
            );
        } else {
            sequence = None;
            ensure!(count <= frames.len(), "missing ANI frames");
        }
        if let Some(rates) = rates {
            ensure!(count <= rates.len() / 4, "short ANI rates");
        }

        let mut duration = 0;
        let mut steps = Vec::new();
        for i in 0..count {
            let frame = sequence.map_or(Ok(i as u32), |s| u32_at(s, i * 4))? as usize;
            ensure!(frame < frames.len(), "invalid ANI frame index");
            // ANI durations are in 1/60-second jiffies.
            duration += u64::from(rates.map_or(Ok(rate), |r| u32_at(r, i * 4))?.max(1));
            steps.push((frame, duration));
        }
        Ok(Self {
            frames,
            steps,
            duration,
        })
    }

    /// One that never moves.
    pub fn still(frame: Frame) -> Self {
        Self {
            frames: vec![frame],
            steps: vec![(0, 1)],
            duration: 1,
        }
    }

    pub fn frame_at(&self, elapsed_ms: f64) -> usize {
        let tick = ((elapsed_ms * 0.06) as u64) % self.duration;
        self.steps[self.steps.partition_point(|&(_, end)| end <= tick)].0
    }
}

fn chunks(mut data: &[u8]) -> Result<Vec<(&[u8; 4], &[u8])>> {
    let mut chunks = Vec::new();
    while !data.is_empty() {
        let size = u32_at(data, 4)? as usize;
        let end = 8 + size;
        let body = data.get(8..end).context("short RIFF chunk")?;
        chunks.push((data[..4].try_into()?, body));
        data = data.get(end + size % 2..).context("missing RIFF padding")?;
    }
    Ok(chunks)
}

fn cur(data: &[u8]) -> Result<Frame> {
    ensure!(
        data.starts_with(&[0, 0, 2, 0, 1, 0]),
        "expected a single-image CUR"
    );
    let entry = data.get(10..14).context("short CUR entry")?;
    let hotspot = [
        u16::from_le_bytes([entry[0], entry[1]]),
        u16::from_le_bytes([entry[2], entry[3]]),
    ];
    // CUR shares ICO's pixel layout and transparency mask, with a hotspot in its directory.
    let decoder = image::codecs::ico::IcoDecoder::new(Cursor::new(data))?;
    let image = image::DynamicImage::from_decoder(decoder)?.into_rgba8();
    ensure!(
        u32::from(hotspot[0]) < image.width() && u32::from(hotspot[1]) < image.height(),
        "CUR hotspot outside image"
    );
    Ok(Frame { image, hotspot })
}
