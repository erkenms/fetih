//! `BUILD` in `lib.rs`: a number of all that the client and the server must share.

use std::fs;
use std::path::{Path, PathBuf};

fn sources(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            sources(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.push(path);
        }
    }
}

fn main() {
    let mut files = Vec::new();
    sources(Path::new("src"), &mut files);
    sources(Path::new("../rules/src"), &mut files);
    files.sort();
    println!("cargo::rerun-if-changed=src");
    println!("cargo::rerun-if-changed=../rules/src");
    let mut hash = 0x811c_9dc5u32;
    for file in files {
        for b in fs::read(&file).unwrap() {
            // Git may write other line ends on Windows.
            if b != b'\r' {
                hash = (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
            }
        }
    }
    println!("cargo::rustc-env=NET_BUILD={hash}");
}
