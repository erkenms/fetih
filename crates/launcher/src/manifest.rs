//! What is published: `manifest` at the root of the public bucket, a line with an ed25519
//! signature in hex, then the JSON it signs. Files are cut into parts named by the BLAKE3 of
//! their bytes, each kept zstd-compressed at `parts/ab/abcd…` and never changed.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

/// Raise it when an older launcher would install the manifest wrongly. Such a launcher only
/// updates itself from it, so `launcher` must keep its shape for ever.
pub const FORMAT: u32 = 1;
pub const MAX_MANIFEST: usize = 32 << 20;
/// No part is bigger than this.
pub const MAX_PART: u32 = 16 << 20;
/// Worst-case zstd frame overhead above `MAX_PART`.
const MAX_PACKED: u32 = MAX_PART + (1 << 20);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    /// Grows with each publishing, a rollback too: a launcher never takes a lower one.
    pub version: u64,
    /// When it was published, in seconds since 1970.
    pub time: u64,
    /// The launcher by platform (`platform`).
    pub launcher: BTreeMap<String, Vec<File>>,
    /// The game by platform, and what it is started with.
    #[serde(default)]
    pub client: BTreeMap<String, Vec<File>>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub pack: Vec<File>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct File {
    /// Under its folder, with `/`.
    pub path: String,
    /// The program to start, or another to be run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exec: bool,
    /// Stays in its parts, which `tq::Vfs` reads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub split: bool,
    pub parts: Vec<Part>,
}

/// A part's name, its size, and its size as downloaded.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Part(pub String, pub u32, pub u32);

impl File {
    pub fn size(&self) -> u64 {
        self.parts.iter().map(|p| u64::from(p.1)).sum()
    }
}

pub fn hash_name(name: &str, len: usize) -> bool {
    name.len() == len && name.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

impl Part {
    /// Where it is, in the bucket and in the installed game's folder.
    pub fn key(&self) -> String {
        format!("parts/{}/{}", &self.0[..2], self.0)
    }
}

/// This program's platform in a manifest.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// What Windows opens a device for in any folder, whatever comes after its dot.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap().trim_end();
    let bytes = stem.as_bytes();
    ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|d| stem.eq_ignore_ascii_case(d))
        || bytes.len() == 4
            && (bytes[..3].eq_ignore_ascii_case(b"COM") || bytes[..3].eq_ignore_ascii_case(b"LPT"))
            && bytes[3].is_ascii_digit()
}

/// Whether a name stays in the folder it is put in, on every platform.
pub fn stays_inside(path: &str) -> bool {
    path.split('/').all(|name| {
        !name.is_empty()
            && !is_device(name)
            && !name.ends_with(['.', ' '])
            && !name.contains(|c: char| c.is_control() || r#"\:*?"<>|"#.contains(c))
    })
}

impl Manifest {
    pub fn files(&self) -> impl Iterator<Item = &File> {
        let programs = self.launcher.values().chain(self.client.values());
        programs.flatten().chain(&self.pack)
    }

    /// The signed bytes to publish.
    pub fn seal(&self, key: &SigningKey) -> Vec<u8> {
        let body = serde_json::to_vec(self).unwrap();
        let mut out = hex(&key.sign(&body).to_bytes()).into_bytes();
        out.push(b'\n');
        out.extend(body);
        out
    }

    /// Reads a manifest that one of `keys` signed; nothing of another's is looked at.
    pub fn open(sealed: &[u8], keys: &[VerifyingKey]) -> Result<Self> {
        let end = sealed.iter().position(|&b| b == b'\n');
        let (signature, body) = sealed.split_at(end.context("no signature")?);
        let body = &body[1..];
        let signature: [u8; 64] = unhex(std::str::from_utf8(signature)?)?;
        let signature = Signature::from_bytes(&signature);
        ensure!(
            keys.iter()
                .any(|k| k.verify_strict(body, &signature).is_ok()),
            "wrong signature"
        );
        let mut manifest: Self = match serde_json::from_slice(body) {
            Ok(manifest) => manifest,
            // A later format's other fields may not even read.
            Err(e) => {
                #[derive(Deserialize)]
                struct Later {
                    format: u32,
                    version: u64,
                    launcher: BTreeMap<String, Vec<File>>,
                }
                match serde_json::from_slice::<Later>(body) {
                    Ok(l) if l.format > FORMAT => Self {
                        format: l.format,
                        version: l.version,
                        launcher: l.launcher,
                        ..Self::default()
                    },
                    _ => return Err(e.into()),
                }
            }
        };
        if manifest.format > FORMAT {
            manifest.client.clear();
            manifest.pack.clear();
        }
        manifest.validate()?;
        Ok(manifest)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        for file in self.files() {
            if !stays_inside(&file.path) {
                bail!("bad path {:?}", file.path);
            }
            for Part(name, size, packed) in &file.parts {
                ensure!(
                    hash_name(name, 64)
                        && *size > 0
                        && *size <= MAX_PART
                        && *packed > 0
                        && *packed <= MAX_PACKED,
                    "bad part {name:?}"
                );
            }
        }
        Ok(())
    }
}

pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0xf) as usize] as char);
    }
    out
}

pub fn unhex<const N: usize>(text: &str) -> Result<[u8; N]> {
    let text = text.trim().as_bytes();
    ensure!(text.len() == 2 * N, "not {N} bytes in hex");
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => bail!("bad hex digit"),
    };
    let mut out = [0; N];
    for (byte, &[hi, lo]) in out.iter_mut().zip(text.as_chunks::<2>().0) {
        *byte = (nibble(hi)? << 4) | nibble(lo)?;
    }
    Ok(out)
}

/// The public keys in a file, one a line in hex: a new key goes beside the old one until every
/// launcher knows it.
pub fn keys(text: &str) -> Result<Vec<VerifyingKey>> {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| Ok(VerifyingKey::from_bytes(&unhex(l)?)?))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(path: &str) -> Manifest {
        Manifest {
            format: FORMAT,
            version: 7,
            pack: vec![File {
                path: path.into(),
                exec: false,
                split: true,
                parts: vec![Part("ab".repeat(32), 5, 4)],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn only_what_our_key_signed_opens() {
        let (ours, other) = (
            SigningKey::from_bytes(&[1; 32]),
            SigningKey::from_bytes(&[2; 32]),
        );
        let keys = [ours.verifying_key()];
        let sealed = manifest("files.bin").seal(&ours);
        assert_eq!(
            Manifest::open(&sealed, &keys).unwrap(),
            manifest("files.bin")
        );
        assert!(Manifest::open(&manifest("files.bin").seal(&other), &keys).is_err());
        for i in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[i] ^= 1;
            assert!(Manifest::open(&changed, &keys).is_err(), "byte {i}");
        }
        assert!(Manifest::open(&sealed, &[]).is_err());
    }

    #[test]
    fn a_path_out_of_the_folder_is_refused() {
        let key = SigningKey::from_bytes(&[1; 32]);
        for bad in [
            "../x", "a/../x", "/x", "a//b", "", r"a\b", "C:x", "a/..", ".", "x ", "nul:", "a/nul",
            "Con.txt", "com1.dll",
        ] {
            let sealed = manifest(bad).seal(&key);
            assert!(
                Manifest::open(&sealed, &[key.verifying_key()]).is_err(),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_later_format_still_gives_its_launcher() {
        let key = SigningKey::from_bytes(&[1; 32]);
        let body = format!(
            r#"{{"format":2,"version":9,"launcher":{{"x":[{{"path":"l","parts":[["{}",1,1]]}}]}},"pack":"new"}}"#,
            "0".repeat(64)
        );
        let sealed = [
            hex(&key.sign(body.as_bytes()).to_bytes()).as_bytes(),
            b"\n",
            body.as_bytes(),
        ]
        .concat();
        let manifest = Manifest::open(&sealed, &[key.verifying_key()]).unwrap();
        assert_eq!((manifest.format, manifest.version), (2, 9));
        assert_eq!(manifest.launcher["x"].len(), 1);
    }
}
