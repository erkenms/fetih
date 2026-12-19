//! The two walls of forum have different lighting. Print the FitWork reliefs
//! on blank cloth sampled from each wall, inside the original wooden stands.
use crate::{Frame, Gfx, World};
use glam::Vec2;
use tq::{
    Vfs,
    tex::{Rgba, decode},
};

// Top left of the cloth in 512px puzzle tiles, from left to right.
const FLAGS: [(f32, f32, &str); 7] = [
    (350., 1525., "Martialarts"),
    (1122., 1141., "Fimage"),
    (1892., 753., "Hardgong"),
    (2658., 470., "Skdivision"),
    (3352., 815., "Poisonous"),
    (4113., 1201., "Dadivision"),
    (4696., 1499., "Fitrainer"),
];

pub fn draw(w: &World, vfs: &Vfs, gfx: &mut Gfx, f: &mut Frame) {
    let scale = w.tile_px / 512.;
    for (x, y, name) in FLAGS {
        let left = x < 2560.;
        if !gfx.has(name) {
            let tile = if left { 22 } else { 16 };
            let Some(path) = w.tiles.get(tile).and_then(Option::as_deref) else {
                continue;
            };
            let Some(print) = print(vfs, path, name, left) else {
                continue;
            };
            gfx.upload(name, &print);
        }
        let p = w.tile_origin + Vec2::new(x, y) * scale;
        let across = Vec2::new(81., if left { -40.5 } else { 40.5 }) * scale;
        let q = p + Vec2::Y * 200. * scale;
        f.quad_points(
            name,
            [p, p + across, q + across, q],
            [0., 0., 1., 1.],
            [1.; 4],
        );
    }
}

fn print(vfs: &Vfs, path: &str, name: &str, left: bool) -> Option<Rgba> {
    let tile = decode(&vfs.read(path)?).ok()?;
    let icon = decode(&vfs.read(&format!("data/interface/Style01/FitWork/{name}Pic.dds"))?).ok()?;
    let icon = image::RgbaImage::from_raw(icon.width, icon.height, icon.pixels)?;
    let icon = image::imageops::resize(&icon, 112, 160, image::imageops::FilterType::Triangle);
    let mut pixels = Vec::with_capacity(80 * 200 * 4);
    for y in 0i32..200 {
        for col in 0i32..80 {
            let (tx, ty) = if left {
                (102 + col % 12, 152 + y % 88)
            } else {
                (285 + col % 30, 340 + y % 32)
            };
            let p = ((ty as u32 * tile.height / 512 * tile.width + tx as u32 * tile.width / 512)
                * 4) as usize;
            let mut cloth: [u8; 4] = tile.pixels[p..p + 4].try_into().ok()?;
            let ix = 4 + col;
            let iy = y - 37;
            if (7..82).contains(&ix)
                && (10..117).contains(&iy)
                && (ix - 44).abs() * 10 + (iy - 63).abs() * 7 < 670
            {
                let [r, g, b, _] = icon.get_pixel_checked(ix as u32, iy as u32)?.0;
                // The brass relief is warm, the recessed enamel is blue.
                let a = ((r as f32 - b as f32 * 0.79 - 7.) / 30.).clamp(0., 1.);
                let tone = (g as f32 / 255.).powf(1.45);
                for (c, dye) in cloth[..3].iter_mut().zip([66., 28., 12.]) {
                    let print = dye * 0.5 + tone * (*c as f32 * 1.1 + dye);
                    *c = (*c as f32 * (1. - a) + print * a) as u8;
                }
            }

            pixels.extend(cloth);
        }
    }
    Some(Rgba {
        width: 80,
        height: 200,
        pixels,
    })
}
