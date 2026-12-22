//! A bucket of R2 (or of anything else that speaks S3), or a folder that stands in for one.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use md5::{Digest, Md5};
use rusty_s3::actions::ListObjectsV2;
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};

/// How long a signed request may be used.
const SIGNED: Duration = Duration::from_secs(3600);
const TRIES: u32 = 5;

pub enum Store {
    Folder(PathBuf),
    Bucket {
        bucket: Box<Bucket>,
        credentials: Credentials,
        agent: ureq::Agent,
    },
}

/// What a store has under a name: its size, and the MD5 of its bytes in hex.
#[derive(Debug, PartialEq)]
pub struct Held {
    pub size: u64,
    pub md5: String,
}

/// Parts never change; the rest is asked for again each time.
pub const FOREVER: &str = "public, max-age=31536000, immutable";
pub const FRESH: &str = "no-cache";

pub fn md5(data: &[u8]) -> String {
    launcher::manifest::hex(&Md5::digest(data))
}

/// The files under a folder by their path in it, with `/`. Names with a dot in front are the
/// system's (`.DS_Store`).
pub fn walk(dir: &Path) -> Result<BTreeMap<String, PathBuf>> {
    fn add(dir: &Path, under: &str, out: &mut BTreeMap<String, PathBuf>) -> Result<()> {
        for entry in std::fs::read_dir(dir).with_context(|| dir.display().to_string())? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().context("a name that isn't Unicode")?;
            if name.starts_with('.') || name.ends_with(".tmp") {
                continue;
            }
            let path = entry.path();
            if path.is_dir() {
                add(&path, &format!("{under}{name}/"), out)?;
            } else {
                out.insert(format!("{under}{name}"), path);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    add(dir, "", &mut out)?;
    Ok(out)
}

#[allow(clippy::result_large_err)]
impl Store {
    /// The bucket `name` at `R2_ENDPOINT`, with the token in `R2_KEY_ID` and `R2_SECRET`; or a
    /// folder, for a name with a `/`.
    pub fn open(name: &str) -> Result<Self> {
        if name.contains('/') {
            return Ok(Self::Folder(name.into()));
        }
        let var = |key: &str| std::env::var(key).with_context(|| format!("{key} isn't set"));
        let endpoint = var("R2_ENDPOINT")?.trim().parse();
        // Neither the endpoint nor the token may come out in an error.
        let endpoint = endpoint.ok().context("R2_ENDPOINT isn't a URL")?;
        Ok(Self::Bucket {
            bucket: Box::new(Bucket::new(
                endpoint,
                UrlStyle::Path,
                name.to_string(),
                "auto",
            )?),
            credentials: Credentials::new(var("R2_KEY_ID")?.trim(), var("R2_SECRET")?.trim()),
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(20))
                .timeout_read(Duration::from_secs(120))
                .timeout_write(Duration::from_secs(120))
                .max_idle_connections_per_host(64)
                .build(),
        })
    }

    /// Sends until the answer isn't the network's or the server's fault. Signed URLs stay out
    /// of what it says.
    fn send(
        what: &str,
        request: impl Fn() -> Result<ureq::Response, ureq::Error>,
    ) -> Result<Option<ureq::Response>> {
        for tries in 1.. {
            let why = match request() {
                Ok(response) => return Ok(Some(response)),
                Err(ureq::Error::Status(404, _)) => return Ok(None),
                Err(ureq::Error::Status(status @ (429 | 500..), _)) => status.to_string(),
                Err(ureq::Error::Status(status, response)) => {
                    let said = response.into_string().unwrap_or_default();
                    let code = said
                        .split("<Code>")
                        .nth(1)
                        .and_then(|s| s.split('<').next());
                    bail!("{what}: {status} {}", code.unwrap_or_default());
                }
                Err(ureq::Error::Transport(e)) => e.kind().to_string(),
            };
            if tries == TRIES {
                bail!("{what}: {why}");
            }
            std::thread::sleep(Duration::from_millis(500 << tries));
        }
        unreachable!()
    }

    /// All there is under a prefix.
    pub fn list(&self, prefix: &str) -> Result<BTreeMap<String, Held>> {
        let mut out = BTreeMap::new();
        match self {
            Self::Folder(dir) => {
                if dir.exists() {
                    for (key, path) in walk(dir)? {
                        if key.starts_with(prefix) {
                            let data = std::fs::read(path)?;
                            let held = Held {
                                size: data.len() as u64,
                                md5: md5(&data),
                            };
                            out.insert(key, held);
                        }
                    }
                }
            }
            Self::Bucket {
                bucket,
                credentials,
                agent,
            } => {
                let mut next = None;
                loop {
                    let mut list = bucket.list_objects_v2(Some(credentials));
                    list.with_prefix(prefix);
                    // It would get names in URL encoding and leave them so.
                    list.query_mut().remove("encoding-type");
                    if let Some(token) = next {
                        list.with_continuation_token(token);
                    }
                    let url = list.sign(SIGNED);
                    let response = Self::send("list", || agent.request_url("GET", &url).call())?
                        .context("no such bucket")?;
                    let mut text = String::new();
                    response.into_reader().read_to_string(&mut text)?;
                    let page = ListObjectsV2::parse_response(&text)?;
                    for object in page.contents {
                        let held = Held {
                            size: object.size,
                            md5: object.etag.trim_matches('"').to_string(),
                        };
                        out.insert(object.key, held);
                    }
                    next = page.next_continuation_token;
                    if next.is_none() {
                        break;
                    }
                }
            }
        }
        Ok(out)
    }

    pub fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Self::Folder(dir) => match std::fs::read(dir.join(key)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                read => Ok(Some(read?)),
            },
            Self::Bucket {
                bucket,
                credentials,
                agent,
            } => {
                let url = bucket.get_object(Some(credentials), key).sign(SIGNED);
                for tries in 1.. {
                    let response = Self::send(key, || agent.request_url("GET", &url).call())?;
                    let Some(response) = response else {
                        return Ok(None);
                    };
                    let mut data = Vec::new();
                    match response.into_reader().read_to_end(&mut data) {
                        Ok(_) => return Ok(Some(data)),
                        Err(e) if tries == TRIES => bail!("{key}: {e}"),
                        Err(_) => {}
                    }
                }
                unreachable!()
            }
        }
    }

    pub fn put(&self, key: &str, data: &[u8], cache: &str) -> Result<()> {
        match self {
            Self::Folder(dir) => {
                let path = dir.join(key);
                std::fs::create_dir_all(path.parent().unwrap())?;
                let new = path.with_added_extension("tmp");
                std::fs::write(&new, data)?;
                std::fs::rename(new, path)?;
            }
            Self::Bucket {
                bucket,
                credentials,
                agent,
            } => {
                let url = bucket.put_object(Some(credentials), key).sign(SIGNED);
                Self::send(key, || {
                    agent
                        .request_url("PUT", &url)
                        .set("Cache-Control", cache)
                        .set("Content-Type", "application/octet-stream")
                        .send_bytes(data)
                })?
                .context("no such bucket")?;
            }
        }
        Ok(())
    }

    pub fn delete(&self, key: &str) -> Result<()> {
        match self {
            Self::Folder(dir) => std::fs::remove_file(dir.join(key))?,
            Self::Bucket {
                bucket,
                credentials,
                agent,
            } => {
                let url = bucket.delete_object(Some(credentials), key).sign(SIGNED);
                Self::send(key, || agent.request_url("DELETE", &url).call())?;
            }
        }
        Ok(())
    }
}

/// Does `work` for each item on `threads` threads; the first failure stops the rest.
pub fn each<T: Send>(
    items: impl Iterator<Item = Result<T>> + Send,
    threads: usize,
    work: impl Fn(T) -> Result<()> + Sync,
) -> Result<()> {
    let items = std::sync::Mutex::new(Some(items));
    std::thread::scope(|s| {
        let threads: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    loop {
                        // Dropped at a failure, which ends the others' loops.
                        let next = items.lock().unwrap().as_mut().and_then(Iterator::next);
                        let Some(item) = next else { return Ok(()) };
                        if let Err(e) = item.and_then(&work) {
                            *items.lock().unwrap() = None;
                            return Err(e);
                        }
                    }
                })
            })
            .collect();
        let done: Vec<Result<()>> = threads.into_iter().map(|t| t.join().unwrap()).collect();
        done.into_iter().collect()
    })
}
