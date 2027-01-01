//! What the game keeps on the player's computer, in [`support_dir`](crate::support_dir): files,
//! or in a browser what the page stores for it.
#[cfg(not(target_arch = "wasm32"))]
mod place {
    use std::io::{Result, Write};
    use std::path::{Path, PathBuf};

    pub fn read(file: &Path) -> Option<String> {
        std::fs::read_to_string(file).ok()
    }

    /// In one go: a game cut short leaves the old file or the new one.
    pub fn write(file: &Path, text: &str) -> Result<()> {
        put(file, text, false)
    }

    /// The same, for the player's eyes only.
    pub fn write_secret(file: &Path, text: &str) -> Result<()> {
        put(file, text, true)
    }

    fn put(file: &Path, text: &str, secret: bool) -> Result<()> {
        make_folder(file)?;
        let mut name = file.as_os_str().to_owned();
        name.push(".tmp");
        let new = PathBuf::from(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if secret {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        #[cfg(not(unix))]
        let _ = secret;
        options.open(&new)?.write_all(text.as_bytes())?;
        std::fs::rename(new, file)
    }

    pub fn append(file: &Path, text: &str) -> Result<()> {
        make_folder(file)?;
        let mut options = std::fs::OpenOptions::new();
        let mut file = options.create(true).append(true).open(file)?;
        file.write_all(text.as_bytes())
    }

    fn make_folder(file: &Path) -> Result<()> {
        file.parent().map_or(Ok(()), std::fs::create_dir_all)
    }

    pub fn remove(file: &Path) {
        let _ = std::fs::remove_file(file);
    }

    pub fn list(dir: &Path) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(dir).into_iter().flatten();
        entries.flatten().map(|e| e.path()).collect()
    }
}

#[cfg(target_arch = "wasm32")]
mod place {
    use std::collections::BTreeMap;
    use std::io::Result;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    static KEPT: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());
    static CHANGED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    /// Takes a file the page has stored.
    pub fn restore(file: &str, text: String) {
        KEPT.lock().unwrap().insert(file.into(), text);
    }

    /// The files changed since the last call, for the page to store; those removed have no text.
    pub fn changed() -> Vec<(String, Option<String>)> {
        let mut files = std::mem::take(&mut *CHANGED.lock().unwrap());
        files.sort();
        files.dedup();
        let kept = KEPT.lock().unwrap();
        let text = |f: PathBuf| (f.to_string_lossy().into_owned(), kept.get(&f).cloned());
        files.into_iter().map(text).collect()
    }

    fn change(file: &Path) {
        CHANGED.lock().unwrap().push(file.into());
    }

    pub fn read(file: &Path) -> Option<String> {
        KEPT.lock().unwrap().get(file).cloned()
    }

    pub fn write(file: &Path, text: &str) -> Result<()> {
        KEPT.lock().unwrap().insert(file.into(), text.into());
        change(file);
        Ok(())
    }

    pub use write as write_secret;

    pub fn append(file: &Path, text: &str) -> Result<()> {
        let mut kept = KEPT.lock().unwrap();
        kept.entry(file.into()).or_default().push_str(text);
        change(file);
        Ok(())
    }

    pub fn remove(file: &Path) {
        KEPT.lock().unwrap().remove(file);
        change(file);
    }

    pub fn list(dir: &Path) -> Vec<PathBuf> {
        let kept = KEPT.lock().unwrap();
        let files = kept.keys().filter(|f| f.parent() == Some(dir));
        files.cloned().collect()
    }
}

pub use place::*;
