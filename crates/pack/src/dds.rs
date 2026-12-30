//! A finished texture: a DDS in BC7 that any viewer opens. What the game needs besides is in
//! its header's reserved words.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use image::RgbaImage;

/// Where the blocks start.
pub const HEAD: usize = 148;
const MARK: u32 = u32::from_le_bytes(*b"FETH");

#[derive(Clone, Copy)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    /// Texels of its neighbours around it.
    pub border: u32,
    /// The original's size, which the interface is laid out in.
    pub original: (u32, u32),
    /// Drawn by us, not upscaled.
    pub ours: bool,
}

/// The file of the texture at the client's `path`, which may be a PNG's.
pub fn place(game: &Path, path: &str) -> PathBuf {
    let path = path.to_ascii_lowercase();
    let ext = if path.ends_with(".dds") { "" } else { ".dds" };
    game.join(path + ext)
}

/// `None` for the client's own DDS files.
pub fn info(data: &[u8]) -> Option<Info> {
    let word = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    (data.starts_with(b"DDS ") && data.len() > HEAD && word(32)? == MARK).then_some(())?;
    Some(Info {
        height: word(12)?,
        width: word(16)?,
        border: word(36)?,
        original: (word(40)?, word(44)?),
        ours: word(48)? == 1,
    })
}

/// Every level down to 1×1, each padded out to whole 4×4 blocks with its edge texels.
pub fn write(file: &Path, img: RgbaImage, border: u32, times: u32, ours: bool) -> Result<()> {
    let (width, height) = img.dimensions();
    let levels = tq::tex::mips(&tq::tex::Rgba {
        width,
        height,
        pixels: img.into_raw(),
    });
    let original = [width, height].map(|side| (side - 2 * border) / times);
    let mut data = b"DDS ".to_vec();
    let mut words = |words: &[u32]| data.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    let size = width.div_ceil(4) * height.div_ceil(4) * 16;
    words(&[124, 0xA1007, height, width, size, 0, levels.len() as u32]);
    words(&[MARK, border, original[0], original[1], u32::from(ours)]);
    words(&[0; 6]);
    words(&[32, 4, u32::from_le_bytes(*b"DX10"), 0, 0, 0, 0, 0]);
    words(&[0x40_1008, 0, 0, 0, 0]);
    // DXGI_FORMAT_BC7_UNORM, a 2D texture.
    words(&[98, 3, 0, 1, 0]);
    for level in levels {
        let (w, h) = (
            level.width.next_multiple_of(4),
            level.height.next_multiple_of(4),
        );
        let img = RgbaImage::from_raw(level.width, level.height, level.pixels).unwrap();
        let (right, bottom) = (level.width - 1, level.height - 1);
        let padded = RgbaImage::from_fn(w, h, |x, y| *img.get_pixel(x.min(right), y.min(bottom)));
        let surface = intel_tex_2::RgbaSurface {
            data: padded.as_raw(),
            width: w,
            height: h,
            stride: w * 4,
        };
        data.extend(intel_tex_2::bc7::compress_blocks(
            &intel_tex_2::bc7::alpha_basic_settings(),
            &surface,
        ));
    }
    save(file, &data)
}

/// Puts a file in its place once whole.
pub fn save(file: &Path, data: &[u8]) -> Result<()> {
    std::fs::create_dir_all(file.parent().unwrap())?;
    let new = file.with_added_extension("tmp");
    std::fs::write(&new, data)?;
    std::fs::rename(new, file).with_context(|| file.display().to_string())
}

/// Puts a picture of ours in the game: in `art/` as it is, else as the client's texture `path`,
/// at the size that has now.
pub fn put(game: &Path, picture: &Path, path: &str) -> Result<()> {
    let img = image::open(picture).with_context(|| picture.display().to_string())?;
    let fit = |w, h| {
        if (img.width(), img.height()) == (w, h) {
            return img.clone();
        }
        img.resize_exact(w, h, image::imageops::FilterType::Lanczos3)
    };
    if path.starts_with("art/") {
        let file = game.join(path);
        let img = match image::image_dimensions(&file) {
            Ok((w, h)) => fit(w, h),
            Err(image::ImageError::IoError(e)) if e.kind() == std::io::ErrorKind::NotFound => img,
            Err(e) => return Err(e).with_context(|| file.display().to_string()),
        };
        let mut data = std::io::Cursor::new(Vec::new());
        img.write_to(&mut data, image::ImageFormat::from_path(&file)?)?;
        return save(&file, data.get_ref());
    }
    let file = place(game, path);
    let now = std::fs::read(&file).with_context(|| format!("the game has no {path}"))?;
    let (w, h, times) = match info(&now) {
        Some(i) => {
            ensure!(i.border == 0, "{path} is ground, drawn with its neighbours");
            let (w, h) = i.original;
            let times = i.width.checked_div(w).unwrap_or(0);
            ensure!(
                times > 0
                    && i.height > 0
                    && w * times == i.width
                    && h.checked_mul(times) == Some(i.height),
                "{path} has inconsistent texture dimensions"
            );
            (i.width, i.height, times)
        }
        None => {
            let now = tq::tex::decode(&now)?;
            (now.width * 4, now.height * 4, 4)
        }
    };
    write(&file, fit(w, h).to_rgba8(), 0, times, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_takes_a_textures_place_at_its_size() {
        let game = std::env::temp_dir().join(format!("fetih-put-{}", std::process::id()));
        let picture = game.join("new.png");
        std::fs::create_dir_all(&game).unwrap();
        let red = image::Rgba([200, 20, 20, 255]);
        RgbaImage::from_pixel(64, 64, red).save(&picture).unwrap();
        let file = place(&game, "Data/A.png");
        write(&file, RgbaImage::new(40, 24), 0, 4, false).unwrap();
        put(&game, &picture, "data/a.png").unwrap();
        let data = std::fs::read(&file).unwrap();
        let i = info(&data).unwrap();
        assert_eq!(
            (i.width, i.height, i.original, i.ours),
            (40, 24, (10, 6), true)
        );
        // 10×6 blocks, then 5×3, 3×2, 2×1, 1×1 and 1×1.
        assert_eq!(data.len(), HEAD + 16 * (60 + 15 + 6 + 2 + 1 + 1));
        std::fs::remove_dir_all(game).unwrap();
    }
}
