//! Takes the manifest and the parts from where they are published.

use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use ed25519_dalek::VerifyingKey;

use crate::Problem;
use crate::manifest::{Manifest, Part};

/// How far a job is, in bytes, for the window; and whether to stop it.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub stop: AtomicBool,
}

impl Progress {
    pub fn begin(&self, total: u64) {
        self.done.store(0, Relaxed);
        self.total.store(total, Relaxed);
    }

    pub fn stopped(&self) -> Result<(), Problem> {
        if self.stop.load(Relaxed) {
            return Err(Problem::Stopped);
        }
        Ok(())
    }
}

pub struct Source {
    url: String,
    keys: Vec<VerifyingKey>,
    agent: ureq::Agent,
    /// The wait before a second try, doubled for each after it.
    pub patience: Duration,
}

const TRIES: u32 = 5;

impl Source {
    pub fn new(url: &str, keys: Vec<VerifyingKey>) -> Self {
        Self {
            url: url.trim_end_matches('/').into(),
            keys,
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(10))
                .timeout_read(Duration::from_secs(20))
                .https_only(url.starts_with("https:"))
                .build(),
            patience: Duration::from_secs(1),
        }
    }

    /// The manifest as signed, and read.
    pub fn manifest(&self) -> Result<(Vec<u8>, Manifest), Problem> {
        let mut sealed = Vec::new();
        self.agent
            .get(&format!("{}/manifest", self.url))
            .set("Cache-Control", "no-cache")
            .call()
            .map_err(|_| Problem::Offline)?
            .into_reader()
            .take(crate::manifest::MAX_MANIFEST as u64)
            .read_to_end(&mut sealed)
            .map_err(|_| Problem::Offline)?;
        let manifest = Manifest::open(&sealed, &self.keys).map_err(|e| {
            eprintln!("manifest: {e:#}");
            Problem::Refused
        })?;
        Ok((sealed, manifest))
    }

    /// A part's bytes, checked. A broken download goes on from where it was.
    pub fn part(&self, part: &Part, progress: &Progress) -> Result<Vec<u8>, Problem> {
        let mut packed = Vec::with_capacity(part.2 as usize);
        let (mut tries, mut again, mut damaged) = (0, 0, false);
        let mut furthest = 0;
        loop {
            let read = progress
                .stopped()
                .and_then(|()| self.read(part, again, &mut packed, progress));
            if let Err(problem) = read {
                if packed.len() > furthest {
                    furthest = packed.len();
                    tries = 0;
                }
                tries += 1;
                if tries == TRIES || matches!(problem, Problem::Damaged | Problem::Stopped) {
                    progress.done.fetch_sub(packed.len() as u64, Relaxed);
                    return Err(problem);
                }
                std::thread::sleep(self.patience * 2u32.pow(tries - 1));
            } else {
                if let Some(data) = unpack(part, &packed) {
                    return Ok(data);
                }
                progress.done.fetch_sub(packed.len() as u64, Relaxed);
                packed.clear();
                furthest = 0;
                tries = 0;
                eprintln!("{}: damaged", part.key());
                if std::mem::replace(&mut damaged, true) {
                    return Err(Problem::Damaged);
                }
            }
            again += 1;
        }
    }

    /// Adds what is missing of the part to `packed`.
    fn read(
        &self,
        part: &Part,
        again: u32,
        packed: &mut Vec<u8>,
        progress: &Progress,
    ) -> Result<(), Problem> {
        let mut url = format!("{}/{}", self.url, part.key());
        if again > 0 {
            // Past a cache that may hold a damaged copy.
            url += &format!("?again={again}");
        }
        let mut request = self.agent.get(&url);
        if !packed.is_empty() {
            request = request.set("Range", &format!("bytes={}-", packed.len()));
        }
        let response = request.call().map_err(|e| match e {
            // Removed since the manifest was read, or never there.
            ureq::Error::Status(404, _) => Problem::Damaged,
            _ => Problem::Offline,
        })?;
        if response.status() != 206 {
            progress.done.fetch_sub(packed.len() as u64, Relaxed);
            packed.clear();
        }
        let mut body = response
            .into_reader()
            .take(u64::from(part.2) - packed.len() as u64);
        let mut piece = [0; 32 << 10];
        while packed.len() < part.2 as usize {
            progress.stopped()?;
            match body.read(&mut piece) {
                Ok(n) if n > 0 => {
                    packed.extend_from_slice(&piece[..n]);
                    progress.done.fetch_add(n as u64, Relaxed);
                }
                _ => return Err(Problem::Offline),
            }
        }
        Ok(())
    }
}

fn unpack(part: &Part, packed: &[u8]) -> Option<Vec<u8>> {
    let data = zstd::bulk::decompress(packed, part.1 as usize).ok()?;
    is(part, &data).then_some(data)
}

/// Whether these are the part's bytes.
pub fn is(part: &Part, data: &[u8]) -> bool {
    data.len() == part.1 as usize && blake3::hash(data).to_hex().as_str() == part.0
}
