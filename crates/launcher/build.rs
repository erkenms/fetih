//! Builds the art `pack launcher` made into the program. Without it the launcher still builds,
//! for its tests, but `--check` refuses it.

fn main() {
    let made = concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/launcher");
    let out = std::env::var("OUT_DIR").unwrap();
    println!("cargo:rerun-if-changed={made}");
    for name in [
        "window.jpg",
        "bar.png",
        "button.png",
        "icon.png",
        "Arimo.ttf",
        "letters_serif.ttf",
    ] {
        println!("cargo:rerun-if-changed={made}/{name}");
        let bytes = std::fs::read(format!("{made}/{name}")).unwrap_or_default();
        std::fs::write(format!("{out}/{name}"), bytes).unwrap();
    }
}
