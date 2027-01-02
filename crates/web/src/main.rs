mod admin;
mod characters;
mod files;
mod guide;
mod lists;
mod mail;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Read;
use std::net::{IpAddr, Ipv6Addr};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use data::Lang;
use minijinja::{Environment, UndefinedBehavior, context};
use net::Role;
use rusqlite::{Connection, OptionalExtension, params};
use store::log;
use tiny_http::{Header, Method, Request, Response, Server};

type Reply = Response<std::io::Cursor<Vec<u8>>>;

/// How many of something an address may do at once, and the seconds until it may do one more.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Limit(u32, u32);

const FORMS: Limit = Limit(60, 1);
const WRONG_PASSWORDS: Limit = Limit(10, 30);
const NEW_ACCOUNTS: Limit = Limit(10, 360);
const FAULTS: Limit = Limit(20, 360);

/// The limits of one /48, which one person can get whole, in those of a /64.
const WIDER: u32 = 5;

/// Threads answering requests; at most [`QUEUE`] of them wait on password hashes, which run
/// one at a time, so the rest keep serving pages.
const THREADS: usize = 8;
const QUEUE: usize = 4;

/// The name of the threads that outlive a panic.
const ANSWERING: &str = "answering";

/// Bytes of big answers held at once for visitors slow to take them; pages are always sent.
const SENDING: usize = 100 << 20;
const BIG: usize = 64 << 10;

type Words = HashMap<String, String>;

struct Site {
    root: PathBuf,
    /// By [`Lang`].
    words: [Words; 2],
    /// By [`Lang`].
    guide: [guide::Guide; 2],
    db: PathBuf,
    /// Where the game in a browser finds the server: a WebSocket's address.
    socket: String,
    /// The website's own address, for links in mails.
    url: String,
    /// Of Resend, which sends the mails.
    mail_key: String,
    files: files::Files,
    /// What each network has left of each limit, by how many times the limit it may do.
    tries: Mutex<HashMap<(Limit, IpAddr, u32), (Instant, f64)>>,
    /// Everybody by level and by tower, as last read.
    ranked: Mutex<[Option<(Instant, Arc<Vec<characters::Ranked>>)>; 2]>,
    /// The codes for games that wait for a login in the browser.
    codes: Mutex<HashMap<String, Code>>,
    hashing: Mutex<()>,
    queued: AtomicUsize,
    sending: AtomicUsize,
    /// Since the last sample: requests answered, the microseconds that took, and the longest.
    answered: [AtomicU64; 3],
}

/// A login in the browser for the installed game, which fetches it with this.
struct Code {
    account: i64,
    /// What the game showed of its secret.
    shown: String,
    until: Instant,
}

const CODE_LIFE: Duration = Duration::from_secs(60);

/// Where on the visitor's machine their game waits, and what it shows of its secret.
fn waiting_game(query: &str) -> Option<(u16, String)> {
    let query = form_urlencoded::parse(query.as_bytes()).collect::<HashMap<_, _>>();
    let port = query.get("port")?.parse().ok().filter(|p| *p >= 1024)?;
    let shown = query.get("game")?;
    let whole = shown.len() == 64 && shown.bytes().all(|b| b.is_ascii_hexdigit());
    whole.then(|| (port, shown.to_string()))
}

/// A thread's turn to hash passwords, held until dropped.
struct Turn<'a> {
    _hashing: MutexGuard<'a, ()>,
    queued: &'a AtomicUsize,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.queued.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Has the log written before the website ends.
#[cfg(unix)]
fn close_when_told() {
    use std::sync::atomic::AtomicBool;
    static STOP: AtomicBool = AtomicBool::new(false);
    extern "C" fn stop(_: libc::c_int) {
        STOP.store(true, Ordering::Relaxed);
    }
    for signal in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: the handler only stores to an atomic.
        unsafe { libc::signal(signal, stop as *const () as libc::sighandler_t) };
    }
    std::thread::spawn(|| {
        while !STOP.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
        }
        log::info("stopped").send();
        log::close();
        std::process::exit(0);
    });
}

fn main() -> Result<()> {
    let mut site = Site {
        root: concat!(env!("CARGO_MANIFEST_DIR"), "/../../web").into(),
        words: Default::default(),
        guide: Default::default(),
        db: store::DEFAULT_DB.into(),
        socket: format!("ws://127.0.0.1:{}", net::PORT),
        url: "http://127.0.0.1:8080".into(),
        mail_key: std::env::var("RESEND_KEY").unwrap_or_default(),
        files: files::Files::default(),
        tries: Mutex::default(),
        ranked: Mutex::default(),
        codes: Mutex::default(),
        hashing: Mutex::default(),
        queued: AtomicUsize::new(0),
        sending: AtomicUsize::new(0),
        answered: Default::default(),
    };
    let mut addr = "127.0.0.1:8080".to_string();
    let mut sheet = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../build/sheet"));
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--db" => site.db = value.into(),
            "--root" => site.root = value.into(),
            "--sheet" => sheet = value.into(),
            "--socket" => site.socket = value,
            "--url" => site.url = value,
            "--bind" => addr = value,
            _ => bail!(
                "unknown flag {flag}\nflags: --db FILE --root DIR --sheet DIR --socket URL --url URL --bind ADDR:PORT"
            ),
        }
    }
    store::open(&site.db)?;
    log::open(&site.db, "web");
    #[cfg(unix)]
    close_when_told();
    site.files = files::Files::open(&site.root, &sheet);
    site.words = read_words(&site.root)?;
    site.guide = read_guide(&site.root, &site.words)?;

    // `tiny_http` panics or fails for good when it runs out of files: systemd starts us again.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        hook(panic);
        if std::thread::current().name() != Some(ANSWERING) {
            std::process::exit(1);
        }
    }));
    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("{e}"))?;
    eprintln!("web http://{}", server.server_addr());
    log::info("started").send();
    let thread = || std::thread::Builder::new().name(ANSWERING.into());
    std::thread::scope(|scope| {
        // tiny_http 0.12 can leave one of the connections that a browser opens together waiting
        // until another closes. A new one that closes at once frees it.
        if let Some(addr) = server.server_addr().to_ip() {
            scope.spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    drop(std::net::TcpStream::connect(addr));
                }
            });
        }
        scope.spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(60));
                let [n, took, longest] =
                    (site.answered.each_ref()).map(|n| n.swap(0, Ordering::Relaxed) as f64);
                log::sample("web.requests", n);
                log::sample("web.answer_ms", took / n.max(1.0) / 1000.0);
                log::sample("web.answer_ms_most", longest / 1000.0);
            }
        });
        for _ in 0..THREADS {
            thread().spawn_scoped(scope, || {
                loop {
                    match server.recv() {
                        Ok(request) if slow(&request) => {
                            let _ = thread().spawn_scoped(scope, || site.answer(request));
                        }
                        Ok(request) => site.answer(request),
                        Err(e) => {
                            log::error("listening_failed", e).send();
                            log::flush();
                            std::process::exit(1);
                        }
                    }
                }
            })?;
        }
        Ok(())
    })
}

/// The website's lines in each language, of `data/lang/` beside its folder.
fn read_words(root: &Path) -> Result<[Words; 2]> {
    let read = |lang: Lang| -> Result<Words> {
        let file = root.join(format!("../data/lang/{}/web.toml", lang.code()));
        let name = || file.display().to_string();
        let words: Words = toml::from_str(&std::fs::read_to_string(&file).with_context(name)?)
            .with_context(name)?;
        if let Some((key, _)) = words.iter().find(|(_, line)| line.trim().is_empty()) {
            bail!("{}: {key} is empty", name());
        }
        Ok(words)
    };
    let words = [read(Lang::En)?, read(Lang::Tr)?];
    for (one, other, lang) in [(0, 1, "tr"), (1, 0, "en")] {
        if let Some(key) = words[one].keys().find(|k| !words[other].contains_key(*k)) {
            bail!("lang/{lang}/web.toml: no {key}");
        }
    }
    Ok(words)
}

/// The guide in each language, of `design/` beside the website's folder.
fn read_guide(root: &Path, words: &[Words; 2]) -> Result<[guide::Guide; 2]> {
    let read = |lang| guide::Guide::read(&root.join("../design"), lang, &words[lang as usize]);
    Ok([read(Lang::En)?, read(Lang::Tr)?])
}

fn cookie_value<'a>(req: &'a Request, name: &str) -> &'a str {
    field(req, "Cookie")
        .split(';')
        .filter_map(|c| c.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
        .unwrap_or("")
}

/// The language the address itself asks for.
fn selection(req: &Request) -> Option<Lang> {
    let (_, query) = req.url().split_once('?')?;
    form_urlencoded::parse(query.as_bytes())
        .find(|(key, _)| key == "lang")
        .and_then(|(_, value)| Lang::by_code(&value))
}

fn weighted<'a>(req: &'a Request, field: &'static str) -> impl Iterator<Item = (&'a str, f32)> {
    req.headers()
        .iter()
        .filter(move |h| h.field.equiv(field))
        .flat_map(|h| h.value.as_str().split(','))
        .map(|entry| {
            let Some((name, q)) = entry.split_once(';') else {
                return (entry.trim(), 1.0);
            };
            let weight = q
                .trim()
                .strip_prefix(['q', 'Q'])
                .and_then(|s| s.strip_prefix('='))
                .and_then(|v| v.parse::<f32>().ok())
                .filter(|n| (0.0..=1.0).contains(n))
                .unwrap_or(0.0);
            (name.trim(), weight)
        })
}

fn gzip(req: &Request) -> Option<bool> {
    let (mut gzip, mut identity, mut wildcard) = (None, None, None);
    for (name, q) in weighted(req, "Accept-Encoding") {
        if name.eq_ignore_ascii_case("gzip") || name.eq_ignore_ascii_case("x-gzip") {
            gzip = Some(q);
        } else if name.eq_ignore_ascii_case("identity") {
            identity = Some(q);
        } else if name == "*" {
            wildcard = Some(q);
        }
    }
    let gzip = gzip.or(wildcard).unwrap_or(0.0);
    let identity = identity.unwrap_or(if wildcard == Some(0.0) { 0.0 } else { 1.0 });
    if gzip > 0.0 && gzip >= identity {
        Some(true)
    } else if identity > 0.0 {
        Some(false)
    } else {
        None
    }
}

fn preference(req: &Request) -> Lang {
    if let Some(lang) = Lang::by_code(cookie_value(req, "lang")) {
        return lang;
    }
    let mut best = Lang::En;
    let mut weight = 0.0;
    let mut wildcard = 0.0_f32;
    let mut listed = [false; Lang::ALL.len()];
    for (language, q) in weighted(req, "Accept-Language") {
        if language == "*" {
            wildcard = wildcard.max(q);
            continue;
        }
        let code = language.split('-').next().unwrap();
        if let Some(lang) = Lang::by_code(&code.to_ascii_lowercase()) {
            listed[lang as usize] = true;
            if q > weight {
                best = lang;
                weight = q;
            }
        }
    }
    if wildcard > weight
        && let Some(lang) = Lang::ALL.into_iter().find(|&lang| !listed[lang as usize])
    {
        return lang;
    }
    best
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).unwrap()
}

fn field<'a>(req: &'a Request, name: &'static str) -> &'a str {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map_or("", |h| h.value.as_str())
}

fn text(status: u16, body: &str) -> Reply {
    Response::from_string(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "text/plain; charset=utf-8"))
}

fn redirect(to: &str) -> Reply {
    Response::from_string("")
        .with_status_code(303)
        .with_header(header("Location", to))
}

/// With the headers every answer has. Under `no-referrer` browsers would send our own forms
/// with the origin `null`, which [`Site::post`] turns away.
fn guarded(reply: Reply) -> Reply {
    reply
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("X-Frame-Options", "DENY"))
        .with_header(header("Referrer-Policy", "same-origin"))
}

/// For the game's page and its workers, which share memory: a browser allows that only to a page
/// that lets in nothing of others.
fn isolated(reply: Reply) -> Reply {
    reply
        .with_header(header("Cross-Origin-Opener-Policy", "same-origin"))
        .with_header(header("Cross-Origin-Embedder-Policy", "require-corp"))
}

/// What the Cloudflare Tunnel (`cloudflared` on this machine) says of a request in the header
/// `name`; nothing if the request came from another machine.
fn forwarded<'a>(req: &'a Request, name: &'static str) -> &'a str {
    if req.remote_addr().is_some_and(|a| a.ip().is_loopback()) {
        field(req, name)
    } else {
        ""
    }
}

/// Whether the visitor can make a thread wait: for a body `tiny_http` hasn't read yet, which it
/// does even to throw it away, or to take a big file.
fn slow(req: &Request) -> bool {
    req.url().starts_with("/game/")
        || req.url().starts_with("/art/")
        || req.body_length().is_some_and(|n| n > 1024)
        || !field(req, "Transfer-Encoding").is_empty()
        || !field(req, "Expect").is_empty()
        || field(req, "Connection")
            .to_ascii_lowercase()
            .contains("upgrade")
}

/// The visitor's address. Behind the tunnel every request comes from here, and Cloudflare
/// names the visitor. None for a program on this machine, which has no limits.
fn visitor(req: &Request) -> Option<IpAddr> {
    let named = forwarded(req, "CF-Connecting-IP").parse().ok();
    let ip = named.or_else(|| Some(req.remote_addr()?.ip()))?;
    // Cloudflare's dashboard can take the visitor's address away, but not the ray.
    (!ip.is_loopback() || !field(req, "CF-Ray").is_empty()).then_some(ip)
}

/// The networks `ip` counts for, and how many times a limit each may do.
fn networks(ip: IpAddr) -> Vec<(IpAddr, u32)> {
    let IpAddr::V6(ip) = ip else {
        return vec![(ip, 1)];
    };
    // One home or machine has all the addresses of a /64.
    [(64, 1), (48, WIDER)]
        .map(|(bits, times)| {
            let rest = 128 - bits;
            let network = Ipv6Addr::from_bits(ip.to_bits() >> rest << rest);
            (network.into(), times)
        })
        .into()
}

/// `age` in seconds, or none to end with the browser.
fn cookie(req: &Request, name: &str, value: &str, age: Option<i64>) -> Header {
    let age = age.map_or(String::new(), |age| format!("; Max-Age={age}"));
    let secure = if forwarded(req, "X-Forwarded-Proto") == "https" {
        "; Secure"
    } else {
        ""
    };
    header(
        "Set-Cookie",
        &format!("{name}={value}; HttpOnly; SameSite=Lax; Path=/{age}{secure}"),
    )
}

fn valid_email(email: &str) -> bool {
    let Some((user, domain)) = email.split_once('@') else {
        return false;
    };
    email.len() <= 254
        && !email.chars().any(char::is_whitespace)
        && !user.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && domain.split('.').all(|part| !part.is_empty())
}

/// What a page shows past its template: the form's error or notice, and what was typed.
#[derive(Default)]
struct Shown {
    error: &'static str,
    /// The error of the login box every page has.
    login_error: &'static str,
    notice: &'static str,
    typed: String,
    /// The visitor's login, which the game's page signs in with.
    session: String,
    /// Of the link that lets the visitor set a new password.
    key: String,
}

impl Shown {
    fn error(key: &'static str, typed: &str) -> Self {
        Self {
            error: key,
            typed: typed.into(),
            ..Self::default()
        }
    }
}

impl Site {
    /// Mails a link to the page `path` of `email`'s account; false if it gets none now.
    fn send_link(
        &self,
        c: &Connection,
        ip: Option<IpAddr>,
        lang: Lang,
        email: &str,
        path: &str,
    ) -> Result<bool> {
        let reset = path == "/reset-password";
        let Some(key) = store::new_link(c, email, reset)? else {
            return Ok(false);
        };
        let words = &self.words[lang as usize];
        let (subject, body) = if reset {
            (&words["mail_reset_subject"], &words["mail_reset"])
        } else {
            (&words["mail_confirm_subject"], &words["mail_confirm"])
        };
        let link = format!("{}{path}?lang={}&key={key}", self.url, lang.code());
        let data = data::of(lang);
        let captain = data.npc("twin_city_captain").context("no captain")?;
        let (city, [x, y]) = (&data.map(captain.place.map).name, captain.place.at);
        let body = body.replace("%s", &link);
        let text = format!("{body}\n{}\n{city} ({x}, {y})\n", captain.name);
        mail::send(&self.mail_key, email, subject, text);
        if let Some(account) = store::account(c, email)? {
            log::info("link_mailed")
                .account(account)
                .ip(ip)
                .with("resets", reset)
                .send();
        }
        Ok(true)
    }

    /// Counts one more against `limit` for `ip`; false, and nothing counted, if none is left.
    fn take(&self, limit: Limit, ip: Option<IpAddr>) -> bool {
        let Some(ip) = ip else { return true };
        let mut tries = self.tries.lock().unwrap();
        let now = Instant::now();
        tries.retain(|(Limit(most, wait), _, times), (at, left)| {
            let (most, times) = (f64::from(*most), f64::from(*times));
            let gained = now.duration_since(*at).as_secs_f64() * times / f64::from(*wait);
            (*at, *left) = (now, *left + gained);
            *left < most * times
        });
        let networks = networks(ip)
            .into_iter()
            .map(|(ip, times)| (limit, ip, times));
        let spent = |key| tries.get(&key).is_some_and(|(_, left)| *left < 1.0);
        if networks.clone().any(spent) {
            return false;
        }
        for key in networks {
            let full = f64::from(limit.0 * key.2);
            tries.entry(key).or_insert((now, full)).1 -= 1.0;
        }
        true
    }

    /// Gives back what [`Site::take`] counted.
    fn give_back(&self, limit: Limit, ip: Option<IpAddr>) {
        let mut tries = self.tries.lock().unwrap();
        for (ip, times) in ip.map(networks).unwrap_or_default() {
            if let Some((_, left)) = tries.get_mut(&(limit, ip, times)) {
                *left += 1.0;
            }
        }
    }

    /// [`store::authenticate`], of which only wrong passwords count against `ip`.
    fn authenticate(
        &self,
        c: &Connection,
        ip: Option<IpAddr>,
        email: &str,
        password: &str,
    ) -> Result<Result<i64, &'static str>> {
        let refused = |why: &str| -> Result<()> {
            let event = log::info("login_refused").ip(ip).with("why", why);
            match store::account(c, email)? {
                Some(account) => event.account(account),
                None => event,
            }
            .send();
            Ok(())
        };
        if !self.take(WRONG_PASSWORDS, ip) {
            refused("too_many_tries")?;
            return Ok(Err("too_many_tries"));
        }
        let told = store::authenticate(c, email, password)?;
        if let Err(why) = told {
            refused(why)?;
        }
        if told != Err("wrong_password") {
            self.give_back(WRONG_PASSWORDS, ip);
        }
        Ok(told)
    }

    /// Waits for a turn to hash passwords; none if [`QUEUE`] threads already wait.
    fn turn(&self) -> Option<Turn<'_>> {
        if self.queued.fetch_add(1, Ordering::Relaxed) >= QUEUE {
            self.queued.fetch_sub(1, Ordering::Relaxed);
            return None;
        }
        Some(Turn {
            _hashing: self.hashing.lock().unwrap_or_else(|e| e.into_inner()),
            queued: &self.queued,
        })
    }

    fn answer(&self, mut request: Request) {
        let began = Instant::now();
        let reply = catch_unwind(AssertUnwindSafe(|| self.handle(&mut request)))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("panicked")))
            .unwrap_or_else(|e| {
                // Not what follows `?`, where the keys of mailed links are.
                let path = request.url().split('?').next().unwrap_or_default();
                log::error("answer_failed", format!("{e:#}"))
                    .ip(visitor(&request))
                    .with("path", path)
                    .send();
                let lang = selection(&request).unwrap_or_else(|| preference(&request));
                text(500, &self.words[lang as usize]["server_error"])
            });
        let took = began.elapsed().as_micros() as u64;
        let [answered, all, longest] = &self.answered;
        answered.fetch_add(1, Ordering::Relaxed);
        all.fetch_add(took, Ordering::Relaxed);
        longest.fetch_max(took, Ordering::Relaxed);
        let size = reply.data_length().filter(|&n| n > BIG).unwrap_or(0);
        let (reply, size) = if size > 0
            && self
                .sending
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |sent| {
                    sent.checked_add(size).filter(|&total| total <= SENDING)
                })
                .is_err()
        {
            (text(503, ""), 0)
        } else {
            (reply, size)
        };
        let _ = catch_unwind(AssertUnwindSafe(|| request.respond(guarded(reply))));
        self.sending.fetch_sub(size, Ordering::Relaxed);
    }

    fn handle(&self, req: &mut Request) -> Result<Reply> {
        let path = req.url().split('?').next().unwrap().to_owned();
        if matches!(req.method(), Method::Get | Method::Head)
            && let Some(file) = self.file(req, &path)?
        {
            return Ok(file);
        }
        // A slow body mustn't hold the database's files.
        let mut body = Vec::new();
        if req.method() == &Method::Post {
            // What went wrong in a game may be long.
            let most = if path == "/fault" { 65536 } else { 4096 };
            req.as_reader().take(most + 1).read_to_end(&mut body)?;
            if body.len() as u64 > most {
                return Ok(text(413, ""));
            }
        }
        let Ok(body) = std::str::from_utf8(&body) else {
            return Ok(text(400, ""));
        };
        let c = &store::connect(&self.db)?;
        let token = cookie_value(req, "session");
        let account = store::session(c, token)?;
        match req.method() {
            Method::Get | Method::Head => {
                let choice = selection(req);
                let lang = choice.unwrap_or_else(|| preference(req));
                let mut shown = Shown {
                    session: account.as_ref().map_or("", |_| token).into(),
                    ..Shown::default()
                };
                let (_, query) = req.url().split_once('?').unwrap_or_default();
                if let Some((_, key)) =
                    form_urlencoded::parse(query.as_bytes()).find(|(name, _)| name == "key")
                {
                    match path.as_str() {
                        "/confirm-email" if let Some(id) = store::confirm(c, &key)? => {
                            log::info("email_confirmed")
                                .account(id)
                                .ip(visitor(req))
                                .send();
                            shown.notice = "email_confirmed";
                        }
                        "/reset-password" if store::link(c, &key, true)?.is_some() => {
                            shown.key = key.into();
                        }
                        "/confirm-email" | "/reset-password" => shown.error = "old_link",
                        _ => {}
                    }
                }
                let mut reply = self.render(c, req.url(), lang, account, shown)?;
                if choice.is_some() {
                    reply.add_header(cookie(req, "lang", lang.code(), Some(365 * 86400)));
                }
                Ok(reply)
            }
            Method::Post => self.post(req, body, c, &path, token, account),
            _ => Ok(text(405, "")),
        }
    }

    /// The stylesheet, script, text or art at `path`, if it is one.
    fn file(&self, req: &Request, path: &str) -> Result<Option<Reply>> {
        if ["/portrait/", "/item/", "/skill/", "/icon/"]
            .iter()
            .any(|p| path.starts_with(p))
        {
            let picture = self.files.picture(&path[1..]);
            return Ok(Some(picture.unwrap_or_else(|| text(404, ""))));
        }
        if let Some(path) = path.strip_prefix("/game/") {
            let Some(compress) = gzip(req) else {
                return Ok(Some(
                    text(406, "").with_header(header("Vary", "Accept-Encoding")),
                ));
            };
            let file = self.files.answer(path, compress);
            return Ok(Some(file.unwrap_or_else(|| text(404, ""))));
        }
        let name = path
            .strip_prefix("/art/")
            .unwrap_or(path.trim_start_matches('/'));
        let mime = match name.rsplit_once('.').map_or("", |(_, ext)| ext) {
            "css" => "text/css",
            "js" => "text/javascript",
            "png" => "image/png",
            "jpg" => "image/jpeg",
            "ttf" => "font/ttf",
            "txt" => "text/plain; charset=utf-8",
            _ => return Ok(None),
        };
        if name.contains('/') || name.starts_with('.') {
            return Ok(None);
        }
        let file = if path.starts_with("/art/") {
            self.root.join("../assets/game/web").join(name)
        } else if matches!(
            name,
            "site.css"
                | "profile.js"
                | "figures.js"
                | "items.js"
                | "admin.js"
                | "sheet-worker.js"
                | "game-files.js"
                | "play.js"
                | "play-worker.js"
                | "play-socket.js"
                | "robots.txt"
                | "sitemap.txt"
        ) {
            self.root.join(name)
        } else {
            return Ok(None);
        };
        Ok(Some(match std::fs::read(file) {
            Ok(mut bytes) if name == "sitemap.txt" => {
                for page in self.guide[0].addresses() {
                    let url = format!("https://fetihoyun.com/guide/{page}");
                    bytes.extend_from_slice(format!("{url}\n{url}?lang=tr\n").as_bytes());
                }
                Response::from_data(bytes).with_header(header("Content-Type", mime))
            }
            Ok(mut bytes) => {
                if name.ends_with("-worker.js") {
                    // Cloudflare has browsers keep a file for hours, whatever we say: what they
                    // import needs a version in its address too.
                    let versioned = format!("/game-files.js?{}\"", self.files.version);
                    bytes = String::from_utf8(bytes)?
                        .replace("/game-files.js\"", &versioned)
                        .into_bytes();
                }
                let reply = Response::from_data(bytes).with_header(header("Content-Type", mime));
                // Safari wants it of what a worker imports too.
                if name == "game-files.js" || name.starts_with("play") {
                    isolated(reply)
                } else {
                    reply
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => text(404, ""),
            Err(e) => return Err(e.into()),
        }))
    }

    fn post(
        &self,
        req: &Request,
        body: &str,
        c: &Connection,
        path: &str,
        token: &str,
        mut account: Option<(i64, String, Role)>,
    ) -> Result<Reply> {
        // The game client asks for its tickets, ends its remembered login and tells of faults
        // without a cookie, so with no origin either.
        let ticket = path == "/ticket";
        let game = ticket || matches!(path, "/forget" | "/fault");
        let host = field(req, "Host");
        let origin = field(req, "Origin");
        let ours = !host.is_empty()
            && (origin == format!("http://{host}") || origin == format!("https://{host}"));
        if !game && !ours {
            return Ok(text(403, ""));
        }
        let ip = visitor(req);
        let did = |kind, account: i64| log::info(kind).account(account).ip(ip);
        let form = form_urlencoded::parse(body.as_bytes()).collect::<HashMap<_, _>>();
        let get = |key: &str| form.get(key).map_or("", |s| s.as_ref());
        let email = get("email").trim();
        let password = get("password");
        if path == "/logout" {
            if let Some((id, ..)) = account {
                did("logged_out", id).send();
            }
            store::end_session(c, token)?;
            return Ok(redirect("/").with_header(cookie(req, "session", "", Some(0))));
        }
        if let Some(target) = path.strip_prefix("/admin/account/") {
            let Some((by, _, Role::GameMaster)) = account else {
                return Ok(text(404, ""));
            };
            let target = target.parse().unwrap_or(0);
            let what = get("do");
            let told = if matches!(what, "/reset-password" | "/confirm-email") {
                let sql = "SELECT email FROM account WHERE id = ?";
                let email: Option<String> = c.query_row(sql, [target], |r| r.get(0)).optional()?;
                let sent = match email {
                    Some(email) => self.send_link(c, ip, preference(req), &email, what)?,
                    None => false,
                };
                log::flush();
                if sent {
                    Ok("admin_done")
                } else {
                    Err("admin_refused")
                }
            } else {
                admin::act(c, by, ip, target, what, get("minutes"), get("why"))?
            };
            let shown = match told {
                Ok(notice) => Shown {
                    notice,
                    ..Shown::default()
                },
                Err(why) => Shown::error(why, ""),
            };
            return self.render(c, path, preference(req), account, shown);
        }
        let banned = |id| {
            did("login_refused", id).with("why", "banned").send();
            text(403, "banned")
        };
        // A login the game client remembers stands in for the password; guessing one is
        // hopeless, so it costs no try.
        let remembered = get("session");
        if path == "/forget" {
            store::end_session(c, remembered)?;
            return Ok(text(200, ""));
        }
        if path == "/fault" {
            if !self.take(FAULTS, ip) {
                return Ok(text(429, ""));
            }
            // Only the game's own page has the website's login.
            let account = match remembered.is_empty() {
                true => account.filter(|_| ours),
                false => store::session(c, remembered)?,
            };
            let short = |key: &str, most| get(key).chars().take(most).collect::<String>();
            let what = short("what", 40);
            let row = match &*what {
                // Mostly the player's line or computer.
                "cant_run" | "no_gpu" | "offline" | "cant_connect" | "lost_server" => {
                    log::info("client_fault")
                }
                _ => log::warn("client_fault"),
            };
            let row = match account {
                Some((id, ..)) => row.account(id),
                None => row,
            };
            row.ip(ip)
                .with("what", what)
                .with("from", short("from", 20))
                .with("why", short("why", 4000))
                .with("build", short("build", 20))
                .with("system", short("system", 300))
                .send();
            return Ok(text(200, ""));
        }
        // The game in a browser has the website's login, and says if it outlives the browser.
        let shared = |reply: Reply, session: &str| match get("save") {
            save @ ("on" | "off") if ours => {
                let age = (save == "on").then_some(store::REMEMBERED_LIFE);
                reply.with_header(cookie(req, "session", session, age))
            }
            _ => reply,
        };
        if ticket && !remembered.is_empty() {
            return Ok(match store::session(c, remembered)? {
                Some((id, _, Role::Banned)) => banned(id),
                Some((id, _, _)) => {
                    did("ticket_given", id).with("by", "session").send();
                    shared(text(200, &store::new_ticket(c, id)?), remembered)
                }
                None => text(403, "session_ended"),
            });
        }
        if ticket && !get("code").is_empty() {
            let code = self.codes.lock().unwrap().remove(get("code"));
            let Some(code) = code.filter(|code| {
                code.until > Instant::now() && code.shown == net::link::shown(get("secret"))
            }) else {
                return Ok(text(403, "session_ended"));
            };
            let session = store::new_session(c, code.account, store::REMEMBERED_LIFE)?;
            return Ok(match store::session(c, &session)? {
                Some((_, _, Role::Banned)) | None => banned(code.account),
                Some((id, email, _)) => {
                    let ticket = store::new_ticket(c, id)?;
                    did("ticket_given", id).with("by", "browser").send();
                    text(200, &format!("{ticket}\n{session}\n{email}"))
                }
            });
        }
        let next = (get("next").strip_prefix("/game-login?"))
            .and_then(waiting_game)
            .map(|(port, shown)| format!("/game-login?port={port}&game={shown}"));
        // The page each form is on, shown again with its error.
        let page = match path {
            "/login" if let Some(next) = &next => next,
            "/login" | "/ticket" => "/",
            "/register" | "/account" | "/forgot-password" | "/reset-password"
            | "/confirm-email" => path,
            _ => return Ok(text(404, "")),
        };
        let fail = |key| {
            let mut shown = Shown::error(key, email);
            if path == "/login" {
                shown.login_error = std::mem::take(&mut shown.error);
            }
            if path == "/reset-password" {
                shown.key = get("key").into();
            }
            shown
        };
        if path == "/register" && account.is_some() {
            return Ok(redirect("/"));
        }
        let refused = if !self.take(FORMS, ip) {
            Some("too_many_tries")
        } else {
            None
        };
        let refuse = |key: &str| {
            log::info("form_refused")
                .ip(ip)
                .with("why", key)
                .with("path", path)
                .send();
        };
        let turn = refused.is_none().then(|| self.turn()).flatten();
        if let Some(key) = refused.or(turn.is_none().then_some("busy")) {
            refuse(key);
            return if ticket {
                Ok(text(429, key))
            } else {
                self.render(c, page, preference(req), account, fail(key))
            };
        }
        let shown = match path {
            "/login" | "/ticket" => match self.authenticate(c, ip, email, password)? {
                // With the login to remember on the next line.
                Ok(id) if ticket => {
                    let ticket = store::new_ticket(c, id)?;
                    did("ticket_given", id).with("by", "password").send();
                    if get("remember") != "on" {
                        return Ok(text(200, &ticket));
                    }
                    let session = store::new_session(c, id, store::REMEMBERED_LIFE)?;
                    return Ok(shared(text(200, &format!("{ticket}\n{session}")), &session));
                }
                Ok(id) => {
                    did("logged_in", id).send();
                    return self.logged_in(req, c, id, get("remember") == "on", page);
                }
                Err(why @ "too_many_tries") if ticket => return Ok(text(429, why)),
                Err(why) if ticket => return Ok(text(403, why)),
                Err(why) => fail(why),
            },
            "/register" => {
                if !valid_email(email) {
                    Shown::error("bad_email", email)
                } else if password.chars().count() < 8 {
                    Shown::error("short_password", email)
                } else if password != get("confirm") {
                    Shown::error("passwords_differ", email)
                } else if !self.take(NEW_ACCOUNTS, ip) {
                    refuse("too_many_accounts");
                    Shown::error("too_many_accounts", email)
                } else if let Some(id) = store::register(c, email, password)? {
                    // Cloudflare's guess by the address, in two letters.
                    did("registered", id)
                        .with("country", forwarded(req, "CF-IPCountry"))
                        .with("lang", preference(req).code())
                        .send();
                    self.send_link(c, ip, preference(req), email, "/confirm-email")?;
                    return self.logged_in(req, c, id, false, "/");
                } else {
                    Shown::error("email_taken", email)
                }
            }
            "/forgot-password" => {
                if valid_email(email) {
                    // Whether there is such an account only its mail tells.
                    self.send_link(c, ip, preference(req), email, "/reset-password")?;
                    Shown {
                        notice: "reset_sent",
                        ..Shown::default()
                    }
                } else {
                    Shown::error("bad_email", email)
                }
            }
            "/reset-password" => {
                if password.chars().count() < 8 {
                    fail("short_password")
                } else if password != get("confirm") {
                    fail("passwords_differ")
                } else if let Some(id) = store::reset_password(c, get("key"), password)? {
                    did("password_reset", id).send();
                    return self.logged_in(req, c, id, false, "/");
                } else {
                    Shown::error("old_link", "")
                }
            }
            "/confirm-email" => {
                let Some((id, ..)) = account else {
                    return Ok(redirect("/"));
                };
                if store::confirmed(c, id)? {
                    return Ok(redirect("/"));
                }
                if !valid_email(email) {
                    Shown::error("bad_email", email)
                } else if !store::change_email(c, id, email)? {
                    Shown::error("email_taken", email)
                } else {
                    did("email_changed", id).send();
                    account = store::session(c, token)?;
                    if self.send_link(c, ip, preference(req), email, path)? {
                        Shown {
                            notice: "link_sent",
                            ..Shown::default()
                        }
                    } else {
                        Shown::error("too_many_links", email)
                    }
                }
            }
            _ => {
                let Some((id, email, _)) = &account else {
                    return Ok(redirect("/"));
                };
                let told = self.authenticate(c, ip, email, get("current"))?;
                if told == Err("too_many_tries") {
                    Shown::error("too_many_tries", "")
                } else if told != Ok(*id) {
                    Shown::error("wrong_current_password", "")
                } else if password.chars().count() < 8 {
                    Shown::error("short_password", "")
                } else if password != get("confirm") {
                    Shown::error("passwords_differ", "")
                } else {
                    c.execute(
                        "UPDATE account SET password = ? WHERE id = ?",
                        params![store::hash_password(password)?, id],
                    )?;
                    store::end_other_sessions(c, *id, token)?;
                    did("password_changed", *id).send();
                    Shown {
                        notice: "password_changed",
                        ..Shown::default()
                    }
                }
            }
        };
        self.render(c, page, preference(req), account, shown)
    }

    fn logged_in(
        &self,
        req: &Request,
        c: &Connection,
        account: i64,
        remember: bool,
        to: &str,
    ) -> Result<Reply> {
        let life = if remember {
            store::REMEMBERED_LIFE
        } else {
            store::SESSION_LIFE
        };
        let token = store::new_session(c, account, life)?;
        let age = remember.then_some(life);
        Ok(redirect(to).with_header(cookie(req, "session", &token, age)))
    }

    /// Everybody in the rankings, read again only after a minute.
    fn ranked(&self, c: &Connection, by_tower: bool) -> Result<Arc<Vec<characters::Ranked>>> {
        const KEPT: std::time::Duration = std::time::Duration::from_secs(60);
        let mut kept = self.ranked.lock().unwrap_or_else(|e| e.into_inner());
        let kept = &mut kept[usize::from(by_tower)];
        if let Some((read, all)) = kept
            && read.elapsed() < KEPT
        {
            return Ok(all.clone());
        }
        let all = Arc::new(characters::everybody(c, by_tower)?);
        *kept = Some((Instant::now(), all.clone()));
        Ok(all)
    }

    fn render(
        &self,
        c: &Connection,
        path: &str,
        lang: Lang,
        account: Option<(i64, String, Role)>,
        shown: Shown,
    ) -> Result<Reply> {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let path = if path == "/index.html" { "/" } else { path };
        let character = path.strip_prefix("/character/");
        let mut hero = None;
        let mut guide = None;
        let mut admin = None;
        let master = matches!(&account, Some((_, _, role)) if role.commands());
        let unconfirmed = match &account {
            Some((id, ..)) => !store::confirmed(c, *id)?,
            None => false,
        };
        let told = !shown.error.is_empty() || !shown.notice.is_empty();
        let game = (path == "/game-login")
            .then(|| waiting_game(query))
            .flatten();
        let page = match path {
            "/" => "home",
            "/register" if account.is_some() => return Ok(redirect("/")),
            "/register" => "register",
            "/account" if account.is_some() => "account",
            "/account" => return Ok(redirect("/")),
            "/confirm-email" if !unconfirmed && !told => return Ok(redirect("/")),
            "/reset-password" if shown.key.is_empty() && !told => {
                return Ok(redirect("/forgot-password"));
            }
            "/game-login" if game.is_none() => return Ok(redirect("/")),
            _ if path == "/admin" || path.starts_with("/admin/") => match master {
                true => match admin::page(c, &self.db, data::of(lang), path, query)? {
                    Some((view, shown)) => {
                        admin = Some(shown);
                        &format!("admin/{view}")
                    }
                    None => "",
                },
                false => "",
            },
            _ if let Some(name) = character => {
                hero = characters::profile(c, data::of(lang), name)?;
                if hero.is_some() { "character" } else { "" }
            }
            _ if let Some(slug) = path.strip_prefix("/guide/") => {
                guide = self.guide[lang as usize].page(slug);
                if guide.is_some() { "guide" } else { "" }
            }
            p => p
                .strip_prefix('/')
                .filter(|slug| {
                    !matches!(*slug, "" | "home" | "account" | "character")
                        && slug.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                })
                .unwrap_or(""),
        };
        let mut file = self.root.join(format!("pages/{page}.html"));
        let mut status = 200;
        if page.is_empty() || page == "not-found" || !file.is_file() {
            status = 404;
            file = self.root.join("pages/not-found.html");
        }
        let query = if path == "/rankings" { query } else { "" };
        let board = matches!(path, "/" | "/rankings")
            .then(|| characters::rankings(data::of(lang), query, |tower| self.ranked(c, tower)))
            .transpose()?;
        let heroes = match &account {
            Some((id, ..)) if page == "account" => characters::of_account(c, data::of(lang), *id)?,
            _ => Vec::new(),
        };
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::SemiStrict);
        env.add_template_owned(
            "index.html",
            std::fs::read_to_string(self.root.join("index.html"))?,
        )?;
        let mut template = std::fs::read_to_string(file)?;
        if admin.is_some() {
            // What the panel's pages share, before each.
            let shared = self.root.join("pages/admin/admin.html");
            template.insert_str(0, &std::fs::read_to_string(shared)?);
            admin::filters(&mut env);
        }
        env.add_template_owned("page.html", template)?;
        let online = c
            .query_row(
                "SELECT online FROM game_status
                 WHERE id = 1 AND updated BETWEEN unixepoch() - 15 AND unixepoch()",
                [],
                |row| row.get::<_, usize>(0),
            )
            .optional()?;
        // Apart from the version, which would have players download the game's files again.
        let mut style = DefaultHasher::new();
        std::fs::read(self.root.join("site.css"))?.hash(&mut style);
        let code = game
            .as_ref()
            .zip(account.as_ref())
            .map(|((port, shown), account)| {
                let (code, account) = (store::random_token(), account.0);
                let now = Instant::now();
                let mut codes = self.codes.lock().unwrap();
                codes.retain(|_, c| c.until > now && c.account != account);
                let (shown, until) = (shown.clone(), now + CODE_LIFE);
                codes.insert(
                    code.clone(),
                    Code {
                        account,
                        shown,
                        until,
                    },
                );
                format!("http://127.0.0.1:{port}/?code={code}")
            });
        let game = game.map(|(port, shown)| format!("port={port}&game={shown}"));
        let html = env.get_template("page.html")?.render(context! {
            path, status, board, hero, heroes, online, guide, admin, master,
            guide_parts => self.guide[lang as usize].parts,
            character => character.is_some(),
            lang => lang.code(), t => self.words[lang as usize],
            languages => Lang::ALL.map(|l| (l.code(), l.name())),
            version => self.files.version, game_size => self.files.game_size, style => format!("{:016x}", style.finish()), socket => self.socket,
            error => shown.error,
            login_error => shown.login_error,
            notice => shown.notice,
            typed => shown.typed,
            session => shown.session,
            key => shown.key,
            unconfirmed,
            game, code,
            email => account.map(|a| a.1)
        })?;
        let reply = Response::from_string(html)
            .with_status_code(status)
            .with_header(header("Content-Language", lang.code()))
            .with_header(header("Content-Type", "text/html; charset=utf-8"))
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header(
                "Content-Security-Policy",
                "default-src 'self'; img-src 'self' data:; media-src blob:; frame-ancestors 'none'; form-action 'self'",
            ));
        Ok(if page == "play" {
            isolated(reply)
        } else {
            reply
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpStream;

    /// The website on a free port, with a database of its own that goes with the test.
    struct Running {
        dir: PathBuf,
        site: Site,
        server: Server,
        asked: std::cell::Cell<u8>,
    }

    struct Answer {
        status: u16,
        head: String,
        body: String,
    }

    fn say(key: &str) -> &'static str {
        &words(Lang::En)[key]
    }

    const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web");

    fn words(lang: Lang) -> &'static Words {
        static WORDS: std::sync::LazyLock<[Words; 2]> =
            std::sync::LazyLock::new(|| read_words(Path::new(ROOT)).unwrap());
        &WORDS[lang as usize]
    }

    impl Answer {
        fn cookie(&self) -> Option<&str> {
            let (_, rest) = self.head.split_once("session=")?;
            Some(&rest[..rest.find(';')?]).filter(|token| !token.is_empty())
        }
    }

    impl Running {
        fn new(test: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("fetih-web-{test}-{}", std::process::id()));
            let db = dir.join("fetih.db");
            store::open(&db).unwrap();
            Self {
                dir,
                site: Site {
                    root: ROOT.into(),
                    words: read_words(Path::new(ROOT)).unwrap(),
                    guide: read_guide(Path::new(ROOT), &read_words(Path::new(ROOT)).unwrap())
                        .unwrap(),
                    db,
                    socket: String::new(),
                    url: String::new(),
                    mail_key: String::new(),
                    files: files::Files::default(),
                    tries: Mutex::default(),
                    ranked: Mutex::default(),
                    codes: Mutex::default(),
                    hashing: Mutex::default(),
                    queued: AtomicUsize::new(0),
                    sending: AtomicUsize::new(0),
                    answered: Default::default(),
                },
                server: Server::http("127.0.0.1:0").unwrap(),
                asked: std::cell::Cell::new(0),
            }
        }

        fn db(&self) -> Connection {
            store::connect(&self.site.db).unwrap()
        }

        fn ask(&self, method: &str, path: &str, headers: &str, body: &str) -> Answer {
            let mut stream =
                TcpStream::connect(self.server.server_addr().to_ip().unwrap()).unwrap();
            write!(
                stream,
                "{method} {path} HTTP/1.1\r\nHost: fetih.test\r\nConnection: close\r\n\
                 Content-Length: {}\r\n{headers}\r\n{body}",
                body.len()
            )
            .unwrap();
            let request = self.server.recv().unwrap();
            self.site.answer(request);
            let mut all = String::new();
            stream.read_to_string(&mut all).unwrap();
            let (head, body) = all.split_once("\r\n\r\n").unwrap();
            Answer {
                status: head.split(' ').nth(1).unwrap().parse().unwrap(),
                head: head.into(),
                body: body.into(),
            }
        }

        fn get(&self, path: &str, session: &str) -> Answer {
            self.ask("GET", path, &format!("Cookie: session={session}\r\n"), "")
        }

        /// A form sent from the site's own page, each by another visitor.
        fn post(&self, path: &str, session: &str, form: &str) -> Answer {
            self.asked.set(self.asked.get() + 1);
            let headers = format!(
                "Origin: https://fetih.test\r\nCookie: session={session}\r\n\
                 CF-Connecting-IP: 192.0.2.{}\r\n",
                self.asked.get()
            );
            self.ask("POST", path, &headers, form)
        }
    }

    impl Drop for Running {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn an_account_is_made_and_signs_in_and_out() {
        let web = Running::new("account");
        for (form, why) in [
            ("email=a@b&password=password&confirm=password", "bad_email"),
            (
                "email=a@b.co&password=short&confirm=short",
                "short_password",
            ),
            (
                "email=a@b.co&password=password&confirm=passwort",
                "passwords_differ",
            ),
        ] {
            let answer = web.post("/register", "", form);
            assert!(
                answer.cookie().is_none() && answer.body.contains(say(why)),
                "{why}"
            );
        }
        let form = "email=a%40b.co&password=password&confirm=password";
        let made = web.post("/register", "", form);
        assert_eq!(made.status, 303);
        assert!(made.head.contains("HttpOnly"));
        let session = made.cookie().unwrap();
        assert!(web.get("/", session).body.contains("a@b.co"));
        assert!(!web.get("/", "guess").body.contains("a@b.co"));
        assert_eq!(web.get("/register", session).status, 303);

        let again = web.post(
            "/register",
            "",
            "email=A@B.co&password=password&confirm=password",
        );
        assert!(again.cookie().is_none() && again.body.contains(say("email_taken")));
        let wrong = web.post("/login", "", "email=a@b.co&password=passwort");
        assert!(wrong.cookie().is_none() && wrong.body.contains(say("wrong_password")));
        assert!(
            web.post("/login", "", "email=a@b.co&password=password")
                .cookie()
                .is_some()
        );

        web.post("/logout", session, "");
        assert!(!web.get("/", session).body.contains("a@b.co"));
    }

    #[test]
    fn the_session_cookie_is_secure_behind_the_tunnel() {
        let web = Running::new("cookie");
        let form = "email=a@b.co&password=password&confirm=password";
        let made = web.post("/register", "", form);
        assert!(made.head.contains("HttpOnly; SameSite=Lax"));
        assert!(!made.head.contains("; Secure"), "development has no https");

        let tunnel = "Origin: https://fetih.test\r\nX-Forwarded-Proto: https\r\n";
        for (path, form) in [
            ("/login", "email=a@b.co&password=password"),
            ("/logout", ""),
        ] {
            let answer = web.ask("POST", path, tunnel, form);
            assert_eq!(answer.status, 303, "{path}");
            assert!(answer.head.contains("; Secure"), "{path}");
        }
    }

    #[test]
    fn every_answer_has_the_guarding_headers() {
        let web = Running::new("headers");
        for path in ["/", "/site.css", "/yok", "/account"] {
            let head = web.get(path, "").head;
            for line in [
                "X-Content-Type-Options: nosniff",
                "X-Frame-Options: DENY",
                "Referrer-Policy: same-origin",
            ] {
                assert!(head.contains(line), "{path}: {line}");
            }
        }
    }

    #[test]
    fn a_new_password_ends_the_other_logins() {
        let web = Running::new("password");
        let form = "email=a@b.co&password=password&confirm=password";
        let old = web.post("/register", "", form);
        let here = web.post("/login", "", "email=a@b.co&password=password");
        let (old, here) = (old.cookie().unwrap(), here.cookie().unwrap());

        let form = "current=guess&password=yeniparola&confirm=yeniparola";
        let wrong = web.post("/account", here, form);
        assert!(wrong.body.contains(say("wrong_current_password")));
        assert!(web.get("/", old).body.contains("a@b.co"));

        let form = "current=password&password=yeniparola&confirm=yeniparola";
        assert!(
            web.post("/account", here, form)
                .body
                .contains(say("password_changed"))
        );
        assert!(!web.get("/", old).body.contains("a@b.co"));
        assert!(web.get("/", here).body.contains("a@b.co"));
        let login = |password| web.post("/login", "", &format!("email=a@b.co&password={password}"));
        assert!(login("password").cookie().is_none());
        assert!(login("yeniparola").cookie().is_some());
        // Signed out, there is no password to change.
        assert_eq!(web.post("/account", "", form).status, 303);
    }

    #[test]
    fn the_game_gets_tickets_and_keeps_a_login() {
        let web = Running::new("ticket");
        let form = "email=a@b.co&password=password&confirm=password";
        assert_eq!(web.post("/register", "", form).status, 303);
        // The game sends no origin and no cookie.
        let ask = |path: &str, form: &str| web.ask("POST", path, "", form);
        let wrong = ask("/ticket", "email=a@b.co&password=guess");
        assert_eq!((wrong.status, &*wrong.body), (403, "wrong_password"));

        let once = ask("/ticket", "email=a@b.co&password=password");
        assert_eq!((once.status, once.body.lines().count()), (200, 1));
        assert_eq!(store::redeem(&web.db(), &once.body).unwrap(), Some(1));

        let kept = ask("/ticket", "email=a@b.co&password=password&remember=on");
        let login = format!("session={}", kept.body.lines().nth(1).unwrap());
        let ticket = ask("/ticket", &login).body;
        assert_eq!(store::redeem(&web.db(), &ticket).unwrap(), Some(1));

        store::set_role(&web.db(), "a@b.co", Role::Banned).unwrap();
        let banned = ask("/ticket", &login);
        assert_eq!((banned.status, &*banned.body), (403, "banned"));
        store::set_role(&web.db(), "a@b.co", Role::Player).unwrap();
        assert_eq!(ask("/forget", &login).status, 200);
        let ended = ask("/ticket", &login);
        assert_eq!((ended.status, &*ended.body), (403, "session_ended"));
    }

    #[test]
    fn other_sites_long_forms_and_guessing_are_turned_away() {
        let web = Running::new("abuse");
        let form = "email=a@b.co&password=password&confirm=password";
        for origin in ["", "Origin: https://evil.test\r\n", "Origin: null\r\n"] {
            assert_eq!(web.ask("POST", "/register", origin, form).status, 403);
        }
        assert_eq!(web.post("/register", "", &"x".repeat(4097)).status, 413);

        let guess = |ip: &str| {
            let from = format!("CF-Connecting-IP: {ip}\r\n");
            web.ask("POST", "/ticket", &from, "email=x@b.co&password=guess")
        };
        for _ in 0..WRONG_PASSWORDS.0 {
            assert_eq!(guess("198.51.100.1").status, 403);
        }
        let stopped = guess("198.51.100.1");
        assert_eq!((stopped.status, &*stopped.body), (429, "too_many_tries"));
        assert_eq!(guess("198.51.100.2").status, 403, "others may still try");
        for i in 0..WRONG_PASSWORDS.0 {
            assert_eq!(guess(&format!("2001:db8::{i}")).status, 403);
        }
        assert_eq!(guess("2001:db8::ffff").status, 429, "the same network");
        for i in 0..WRONG_PASSWORDS.0 * (WIDER - 1) {
            assert_eq!(guess(&format!("2001:db8:0:{:x}::1", i + 1)).status, 403);
        }
        assert_eq!(guess("2001:db8:0:ffff::1").status, 429, "the wider network");
        assert_eq!(guess("2001:db8:1::1").status, 403);
    }

    #[test]
    fn only_what_is_wrong_costs_a_try_and_this_machine_has_no_limits() {
        let web = Running::new("limits");
        let form = "email=a@b.co&password=password&confirm=password";
        assert_eq!(web.post("/register", "", form).status, 303);
        let ask = |headers: &str, password: &str| {
            let form = format!("email=a@b.co&password={password}");
            web.ask("POST", "/ticket", headers, &form).status
        };
        let visitor = "CF-Connecting-IP: 198.51.100.1\r\n";
        for _ in 0..=WRONG_PASSWORDS.0 {
            assert_eq!(ask(visitor, "password"), 200);
            assert_eq!(ask("", "guess"), 403);
        }
        let unnamed = "CF-Ray: a7277ebcdbffe7e7-FRA\r\n";
        for _ in 0..WRONG_PASSWORDS.0 {
            assert_eq!(ask(unnamed, "guess"), 403);
        }
        assert_eq!(ask(unnamed, "guess"), 429, "came by the tunnel");
    }

    #[test]
    fn who_makes_a_thread_wait_gets_one_of_its_own() {
        let web = Running::new("slow");
        for (head, waits) in [
            ("GET / HTTP/1.1\r\n", false),
            ("POST /login HTTP/1.1\r\nContent-Length: 2\r\n", false),
            ("GET /game/1/file/a.bin HTTP/1.1\r\n", true),
            ("GET / HTTP/1.1\r\nContent-Length: 1025\r\n", true),
            (
                "POST /login HTTP/1.1\r\nTransfer-Encoding: chunked\r\n",
                true,
            ),
            (
                "POST /login HTTP/1.1\r\nExpect: 100-continue\r\nContent-Length: 2\r\n",
                true,
            ),
            ("POST /login HTTP/1.1\r\nConnection: Upgrade\r\n", true),
        ] {
            let mut stream = TcpStream::connect(web.server.server_addr().to_ip().unwrap()).unwrap();
            write!(stream, "{head}\r\nab").unwrap();
            let request = web.server.recv().unwrap();
            drop(stream);
            assert_eq!(slow(&request), waits, "{head}");
        }
    }

    #[test]
    fn answers_nobody_takes_dont_fill_the_memory() {
        let mut web = Running::new("sending");
        web.site.sending.store(SENDING, Ordering::Relaxed);
        assert_eq!(web.get("/", "").status, 200);
        web.site.root = web.dir.clone();
        std::fs::write(web.dir.join("site.css"), " ".repeat(BIG + 1)).unwrap();
        assert_eq!(web.get("/site.css", "").status, 503);
        web.site.sending.store(0, Ordering::Relaxed);
        assert_eq!(web.get("/site.css", "").status, 200);
        assert_eq!(web.site.sending.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn language_follows_the_visitor_across_pages_and_forms() {
        let web = Running::new("language");
        for (headers, lang) in [
            ("", "en"),
            ("Accept-Language: fr-FR, de\r\n", "en"),
            ("Accept-Language: tr-TR, en;q=0.8\r\n", "tr"),
            ("Accept-Language: tr\r\nCookie: lang=en\r\n", "en"),
        ] {
            let page = web.ask("GET", "/", headers, "");
            assert!(page.head.contains(&format!("Content-Language: {lang}")));
        }
        let browser = "Accept-Language: de, tr;q=0.3, en-GB;q=0.8\r\n";
        let first = web.ask("GET", "/register", browser, "");
        assert!(first.body.contains("Sign Up"));
        assert!(!first.head.contains("Set-Cookie"));
        let changed = web.ask("GET", "/register?lang=tr", browser, "");
        assert!(changed.head.contains("Set-Cookie: lang=tr;"));
        assert!(changed.body.contains("Kayıt Ol"));
        let saved = format!("{browser}Cookie: session=x; lang=tr\r\n");
        let forgot = web.ask("GET", "/forgot-password?lang=xx", &saved, "");
        assert!(forgot.body.contains(&words(Lang::Tr)["send_link"]));
        assert!(!forgot.head.contains("Set-Cookie"));
        let headers = "Origin: https://fetih.test\r\nCookie: lang=en\r\n";
        let invalid = web.ask("POST", "/register", headers, "email=bad");
        assert!(invalid.body.contains(&words(Lang::En)["bad_email"]));
        let ticket = web.ask("POST", "/ticket", headers, "email=bad");
        assert_eq!(ticket.body, "wrong_password");
    }

    #[test]
    fn rankings_and_profiles_use_the_language_of_each_request() {
        let web = Running::new("ranks");
        web.db()
            .execute_batch(
                "INSERT INTO account(id,email,password,role) VALUES (1,'a','',1);
             INSERT INTO hero(name,account,profession,level,exp,map,x,y,hp,mp)
             VALUES ('İpek',1,15,90,1,'',0,0,0,0);",
            )
            .unwrap();
        for (lang, rank) in [("tr", "TruvanUsta"), ("en", "TrojanMaster")] {
            let headers = format!("Cookie: lang={lang}\r\n");
            for path in ["/", "/character/%C4%B0pek", "/rankings"] {
                let page = web.ask("GET", path, &headers, "");
                assert_eq!(page.status, 200, "{path}");
                assert!(page.body.contains(rank), "{path}");
            }
            let url = format!("/rankings?search=ipek&class=trojan&lang={lang}");
            let page = web.ask("GET", &url, "", "");
            assert!(page.body.contains(rank));
            assert!(
                page.body
                    .contains("?lang=en&amp;search=ipek&amp;class=trojan&amp;page=1")
            );
            let missing = web.ask("GET", "/character/missing", &headers, "");
            assert_eq!(missing.status, 404);
            assert!(
                missing
                    .body
                    .contains(&words(Lang::by_code(lang).unwrap())["missing_character"])
            );
        }
    }

    #[test]
    fn a_wrong_language_stops_the_website() {
        let dir = std::env::temp_dir().join(format!("fetih-web-words-{}", std::process::id()));
        for (tr, fault) in [
            ("home = \"Ana Sayfa\"", None),
            ("", Some("lang/tr/web.toml: no home")),
            ("home = \"\"", Some("home is empty")),
            (
                "home = \"a\"\nmore = \"b\"",
                Some("lang/en/web.toml: no more"),
            ),
            ("home", Some("tr/web.toml")),
        ] {
            for (lang, lines) in [("en", "home = \"Home\""), ("tr", tr)] {
                let dir = dir.join("data/lang").join(lang);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join("web.toml"), lines).unwrap();
            }
            std::fs::create_dir_all(dir.join("web")).unwrap();
            let told = read_words(&dir.join("web")).err().map(|e| e.to_string());
            match fault {
                None => assert_eq!(told, None),
                Some(fault) => assert!(told.unwrap().contains(fault), "{tr}"),
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_page_opens_and_nothing_else_does() {
        let web = Running::new("pages");
        for page in std::fs::read_dir(web.site.root.join("pages")).unwrap() {
            let name = page.unwrap().file_name().into_string().unwrap();
            let path = match name.strip_suffix(".html").unwrap() {
                "home" => "/".into(),
                "account" => "/register".into(),
                // A hero's own page, tested with its data.
                "character" => continue,
                // What a wrong address shows.
                "not-found" => continue,
                slug => format!("/{slug}"),
            };
            for lang in Lang::ALL.map(Lang::code) {
                let page = web.get(&format!("{path}?lang={lang}"), "");
                assert_eq!(page.status, 200, "{path}");
                assert!(page.head.contains(&format!("Content-Language: {lang}")));
                assert!(
                    page.body.contains(&format!("<html lang=\"{lang}\">")),
                    "{path}"
                );
                assert!(page.body.contains("</html>"), "{path}");
            }
        }
        assert!(web.get("/yok", "").body.contains("</html>"));
        for path in [
            "/yok",
            "/not-found",
            "/account",
            "/character",
            "/home",
            "/pages/account.html",
            "/bulunamadi",
            "/hesap",
            "/text.toml",
            "/art/../text.toml",
            "/../Cargo.toml",
            "/pages/hesap.html",
        ] {
            assert_eq!(web.get(path, "").status, 404, "{path}");
        }
    }
}
