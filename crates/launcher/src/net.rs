//! Takes the manifest and the parts from where they are published.

use std::cell::RefCell;
use std::io::{ErrorKind, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use ed25519_dalek::VerifyingKey;

use crate::Problem;
use crate::manifest::{MAX_MANIFEST, Manifest, Part};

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
                .max_idle_connections_per_host(16)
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
            .take(MAX_MANIFEST as u64 + 1)
            .read_to_end(&mut sealed)
            .map_err(|_| Problem::Offline)?;
        if sealed.len() > MAX_MANIFEST {
            return Err(Problem::Refused);
        }
        let manifest = Manifest::open(&sealed, &self.keys).map_err(|e| {
            eprintln!("manifest: {e:#}");
            Problem::Refused
        })?;
        Ok((sealed, manifest))
    }

    /// A part's bytes, checked. A broken download goes on from where it was.
    pub fn part(&self, part: &Part, progress: &Progress) -> Result<Vec<u8>, Problem> {
        self.part_until(part, progress, &AtomicBool::new(false))
    }

    pub(crate) fn part_until(
        &self,
        part: &Part,
        progress: &Progress,
        cancel: &AtomicBool,
    ) -> Result<Vec<u8>, Problem> {
        let stopped = || {
            if progress.stop.load(Relaxed) || cancel.load(Relaxed) {
                Err(Problem::Stopped)
            } else {
                Ok(())
            }
        };
        let mut packed = Vec::with_capacity(part.2 as usize);
        let (mut tries, mut bust, mut furthest) = (0u32, 0u32, 0usize);
        let mut piece = [0u8; 64 << 10];
        loop {
            let read = stopped()
                .and_then(|()| self.read(part, bust, &mut packed, &mut piece, progress, &stopped));
            match read {
                Err(problem) => {
                    if packed.len() > furthest {
                        furthest = packed.len();
                        tries = 0;
                    }
                    tries += 1;
                    let retry =
                        tries < TRIES && !matches!(problem, Problem::Damaged | Problem::Stopped);
                    if !retry || wait(self.patience * 2u32.pow(tries - 1), &stopped).is_err() {
                        drop_packed(&mut packed, progress);
                        return Err(if retry { Problem::Stopped } else { problem });
                    }
                }
                Ok(exact) => {
                    if exact && let Some(data) = unpack(part, &packed) {
                        return Ok(data);
                    }
                    drop_packed(&mut packed, progress);
                    furthest = 0;
                    tries = 0;
                    eprintln!("{}: damaged", part.key());
                    bust += 1;
                    if bust >= 2 {
                        return Err(Problem::Damaged);
                    }
                }
            }
        }
    }

    /// Adds what is missing of the part to `packed`. Returns `false` if the server sent extra bytes.
    fn read(
        &self,
        part: &Part,
        bust: u32,
        packed: &mut Vec<u8>,
        piece: &mut [u8],
        progress: &Progress,
        stopped: &impl Fn() -> Result<(), Problem>,
    ) -> Result<bool, Problem> {
        let mut url = format!("{}/{}", self.url, part.key());
        if bust > 0 {
            // Past a cache that may hold a damaged copy.
            url += &format!("?again={bust}");
        }
        let mut request = self.agent.get(&url);
        if !packed.is_empty() {
            request = request.set("Range", &format!("bytes={}-", packed.len()));
        }
        let response = match request.call() {
            Ok(response) => response,
            // Removed since the manifest was read, or never there.
            Err(ureq::Error::Status(404 | 410, _)) => return Err(Problem::Damaged),
            Err(ureq::Error::Status(416, _)) if !packed.is_empty() => {
                drop_packed(packed, progress);
                return Err(Problem::Offline);
            }
            Err(_) => return Err(Problem::Offline),
        };
        if response.status() != 206 {
            drop_packed(packed, progress);
        }
        let want = part.2 as usize;
        let mut body = response.into_reader();
        while packed.len() < want {
            stopped()?;
            let limit = piece.len().min(want - packed.len());
            match body.read(&mut piece[..limit]) {
                Ok(n) if n > 0 => {
                    packed.extend_from_slice(&piece[..n]);
                    progress.done.fetch_add(n as u64, Relaxed);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                _ => return Err(Problem::Offline),
            }
        }
        // One extra read lets chunked responses return to the pool and catches oversized bodies.
        loop {
            match body.read(&mut piece[..1]) {
                Ok(0) => return Ok(true),
                Ok(_) => return Ok(false),
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Ok(true),
            }
        }
    }
}

fn drop_packed(packed: &mut Vec<u8>, progress: &Progress) {
    if !packed.is_empty() {
        progress.done.fetch_sub(packed.len() as u64, Relaxed);
        packed.clear();
    }
}

fn wait(time: Duration, stopped: &impl Fn() -> Result<(), Problem>) -> Result<(), Problem> {
    let end = Instant::now() + time;
    loop {
        stopped()?;
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

fn unpack(part: &Part, packed: &[u8]) -> Option<Vec<u8>> {
    thread_local! {
        static ZSTD: RefCell<Option<zstd::bulk::Decompressor<'static>>> =
            RefCell::new(zstd::bulk::Decompressor::new().ok());
    }
    let data = ZSTD
        .with(|cell| match cell.borrow_mut().as_mut() {
            Some(decompressor) => decompressor.decompress(packed, part.1 as usize),
            None => zstd::bulk::decompress(packed, part.1 as usize),
        })
        .ok()?;
    is(part, &data).then_some(data)
}

/// Whether these are the part's bytes.
pub fn is(part: &Part, data: &[u8]) -> bool {
    data.len() == part.1 as usize && blake3::hash(data).to_hex().as_str() == part.0
}
