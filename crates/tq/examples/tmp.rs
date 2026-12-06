fn main() {
    let vfs = tq::Vfs::open(std::path::Path::new(&std::env::args().nth(1).unwrap())).unwrap();
    for p in std::env::args().skip(2) {
        let Some(d) = vfs.read(&p) else { println!("{p} missing"); continue };
        let t = tq::tex::decode(&d).unwrap();
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..t.height { for x in 0..t.width { if t.pixels[((y * t.width + x) * 4 + 3) as usize] > 0 { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x); y1 = y1.max(y); } } }
        println!("{p}: {}x{} content {x0},{y0}..{x1},{y1}", t.width, t.height);
        let name = p.rsplit('/').next().unwrap().replace(".dds", ".png");
        image::RgbaImage::from_raw(t.width, t.height, t.pixels).unwrap().save(format!(".local/pics/{name}")).unwrap();
    }
}
