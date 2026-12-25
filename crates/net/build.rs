//! `BUILD` in `lib.rs`: a number of all that the client and the server must share.

use std::fs;

fn main() {
    let mut files: Vec<_> = fs::read_dir("src")
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect();
    let rules = fs::read_dir("../rules/src").unwrap();
    files.extend(rules.map(|f| f.unwrap().path()));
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
