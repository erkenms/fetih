//! Installs, updates and repairs the game from what `publish` published, and starts it.

pub mod install;
pub mod manifest;
pub mod net;
pub mod own;

use std::io::ErrorKind;

/// Why a job wasn't done.
#[derive(Debug, PartialEq)]
pub enum Problem {
    /// The site can't be reached.
    Offline,
    /// The manifest isn't ours.
    Refused,
    /// What was published is damaged, or no longer there.
    Damaged,
    /// This many bytes are missing on the disk; 0 when only the disk knows.
    DiskFull(u64),
    /// The game is running from the files to change.
    Running,
    /// Another launcher is open.
    Busy,
    /// Nothing is published for this system, or for a launcher this old.
    Unsupported,
    Stopped,
    Io(String),
}

impl From<std::io::Error> for Problem {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            ErrorKind::StorageFull | ErrorKind::QuotaExceeded => Self::DiskFull(0),
            _ => Self::Io(e.to_string()),
        }
    }
}

/// Where the game is published, and the keys it is signed with. A build for a test names its
/// own; a launcher once built listens to no other.
pub const URL: &str = match option_env!("FETIH_UPDATE_URL") {
    Some(url) => url,
    None => "https://download.fetihoyun.com",
};
/// The website, which logs what fails here.
pub const WEB: &str = match option_env!("FETIH_WEB_URL") {
    Some(url) => url,
    None => "https://fetihoyun.com",
};
pub const KEYS: &str = match option_env!("FETIH_UPDATE_KEYS") {
    Some(keys) => keys,
    None => include_str!("../update.pub"),
};
