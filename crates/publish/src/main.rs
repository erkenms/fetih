//! Keeps `assets/` in the private bucket and publishes the game to the public one.
//! A bucket's endpoint and token come from `R2_ENDPOINT`, `R2_KEY_ID` and `R2_SECRET`, the key
//! that signs from `FETIH_SIGNING_KEY`; `--store DIR/` works in a folder instead.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use launcher::manifest::{hex, keys, unhex};
use publish::store::{FRESH, Store};
use publish::{inputs, release};

const USAGE: &str = "publish push [--delete] [FOLDER...]      upload what changed in assets/
publish pull [--force] [FOLDER...]       download what is missing of them
publish release [--pack DIR] [--client PLATFORM=DIR]... [--launcher PLATFORM=DIR]...
                [--args \"ARGS\"] [--level N]  publish these; the rest stays as it is
publish download FILE...                 put files for the website at the bucket's root
publish rollback VERSION                 publish an old version again
publish prune [--keep 5] [--days 14] [--delete]  name, or remove, what is no longer needed
publish key FILE                         make the key that signs
all: [--store BUCKET|DIR/]";

const PRIVATE: &str = "fetihoyun-source";
const PUBLIC: &str = "fetihoyun-download";

fn signing_key() -> Result<SigningKey> {
    let key = std::env::var("FETIH_SIGNING_KEY").context("FETIH_SIGNING_KEY isn't set")?;
    let key = SigningKey::from_bytes(&unhex(&key).context("FETIH_SIGNING_KEY")?);
    ensure!(
        keys(launcher::KEYS)?.contains(&key.verifying_key()),
        "launchers don't know this key (crates/launcher/update.pub)"
    );
    Ok(key)
}

/// Writes a new private key to `file` for its owner alone, and its public one where launchers
/// are built with it.
fn make_key(file: &Path, public: &Path) -> Result<()> {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options
        .open(file)
        .with_context(|| file.display().to_string())?;
    std::io::Write::write_all(&mut out, hex(&seed).as_bytes())?;
    let mut known = std::fs::read_to_string(public)?;
    if !known.is_empty() && !known.ends_with('\n') {
        known.push('\n');
    }
    known += &hex(SigningKey::from_bytes(&seed).verifying_key().as_bytes());
    known.push('\n');
    std::fs::write(public, known)?;
    println!(
        "private key in {}: keep a copy, it can't be made again",
        file.display()
    );
    println!("public key added to {}: commit it", public.display());
    Ok(())
}

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut value = |name: &str| -> Result<Option<String>> {
        let Some(i) = args.iter().position(|a| a == name) else {
            return Ok(None);
        };
        args.remove(i);
        ensure!(i < args.len(), "{name} needs a value");
        Ok(Some(args.remove(i)))
    };
    let store = value("--store")?;
    let pack = value("--pack")?.map(PathBuf::from);
    let start = value("--args")?;
    let level = value("--level")?.map(|l| l.parse()).transpose()?;
    let keep = value("--keep")?.map(|n| n.parse()).transpose()?;
    let days = value("--days")?.map(|n| n.parse()).transpose()?;
    let mut folders = |name: &str| -> Result<Vec<(String, PathBuf)>> {
        std::iter::from_fn(|| value(name).transpose())
            .map(|given| {
                let given = given?;
                let (platform, dir) = given.split_once('=').context(USAGE)?;
                Ok((platform.to_string(), dir.into()))
            })
            .collect()
    };
    let (client, launcher) = (folders("--client")?, folders("--launcher")?);
    let mut has = |name: &str| {
        let i = args.iter().position(|a| a == name);
        i.map(|i| args.remove(i)).is_some()
    };
    let (delete, force) = (has("--delete"), has("--force"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let open = |bucket: &str| Store::open(store.as_deref().unwrap_or(bucket));
    let Some((command, rest)) = args.split_first() else {
        bail!(USAGE)
    };
    if let Some(flag) = rest.iter().find(|a| a.starts_with("--")) {
        bail!("unknown {flag}\n{USAGE}");
    }
    let releasing = pack.is_some()
        || start.is_some()
        || level.is_some()
        || !client.is_empty()
        || !launcher.is_empty();
    ensure!(!releasing || command == "release", USAGE);
    ensure!(
        keep.is_none() && days.is_none() || command == "prune",
        USAGE
    );
    ensure!(
        !delete || matches!(command.as_str(), "push" | "prune"),
        USAGE
    );
    ensure!(!force || command == "pull", USAGE);
    match (command.as_str(), rest) {
        ("push", names) => inputs::push(&open(PRIVATE)?, &root, names, delete)?,
        ("pull", names) => inputs::pull(&open(PRIVATE)?, &root, names, force)?,
        ("release", []) => {
            let what = release::Release {
                pack,
                client,
                launcher,
                args: start.map(|a| a.split_whitespace().map(String::from).collect()),
                level: level.unwrap_or(19),
            };
            let (manifest, sent) = release::release(&open(PUBLIC)?, &signing_key()?, &what)?;
            println!(
                "version {} published, {:.1} MB uploaded",
                manifest.version,
                sent as f64 / 1e6
            );
        }
        ("download", files) if !files.is_empty() => {
            let store = open(PUBLIC)?;
            for file in files.iter().map(Path::new) {
                let name = file.file_name().and_then(|n| n.to_str()).context(USAGE)?;
                ensure!(
                    !name.eq_ignore_ascii_case("manifest"),
                    "reserved download name {name}"
                );
                store.put(name, &std::fs::read(file)?, FRESH)?;
                println!("{name}");
            }
        }
        ("rollback", [version]) => {
            let manifest = release::rollback(&open(PUBLIC)?, &signing_key()?, version.parse()?)?;
            println!("version {version} published again as {}", manifest.version);
        }
        ("prune", []) => {
            let gone = release::prune(
                &open(PUBLIC)?,
                &signing_key()?,
                keep.unwrap_or(5),
                days.unwrap_or(14),
                delete,
            )?;
            for name in &gone {
                println!("{name}");
            }
            let done = if delete {
                "removed"
            } else {
                "to remove (--delete)"
            };
            println!("{} {done}", gone.len());
        }
        ("key", [file]) => make_key(Path::new(file), &root.join("crates/launcher/update.pub"))?,
        _ => bail!(USAGE),
    }
    Ok(())
}
