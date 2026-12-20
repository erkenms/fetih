mod characters;
use std::collections::HashMap;
use std::io::Read;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use minijinja::{Environment, context};
use net::Role;
use rusqlite::{Connection, OptionalExtension, params};
use tiny_http::{Header, Method, Request, Response, Server};

type Reply = Response<std::io::Cursor<Vec<u8>>>;

/// Account form posts one address may send a minute.
const TRIES: u32 = 10;

/// Threads answering requests; at most [`QUEUE`] of them wait on password hashes, which run
/// one at a time, so the rest keep serving pages.
const THREADS: usize = 8;
const QUEUE: usize = 4;

struct Site {
    root: PathBuf,
    db: PathBuf,
    tries: Mutex<HashMap<IpAddr, (Instant, u32)>>,
    profiles: Mutex<characters::Profiles>,
    hashing: Mutex<()>,
    queued: AtomicUsize,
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

fn main() -> Result<()> {
    let mut site = Site {
        root: concat!(env!("CARGO_MANIFEST_DIR"), "/../../web").into(),
        db: store::DEFAULT_DB.into(),
        tries: Mutex::default(),
        profiles: Mutex::default(),
        hashing: Mutex::default(),
        queued: AtomicUsize::new(0),
    };
    let mut addr = "127.0.0.1:8080".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--db" => site.db = value.into(),
            "--root" => site.root = value.into(),
            "--bind" => addr = value,
            _ => bail!("unknown flag {flag}\nflags: --db FILE --root DIR --bind ADDR:PORT"),
        }
    }
    store::open(&site.db)?;
    data::set_lang(data::Lang::Tr);

    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("{e}"))?;
    eprintln!("web http://{}", server.server_addr());
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                for mut request in server.incoming_requests() {
                    let response = site.handle(&mut request).unwrap_or_else(|e| {
                        eprintln!("web: {e:#}");
                        Response::from_string("Sunucu hatası").with_status_code(500)
                    });
                    let _ = request.respond(response);
                }
            });
        }
    });
    Ok(())
}

/// A line of `web/text.toml`. The game client gets the bare key, and says it itself.
fn say(key: &str) -> &'static str {
    static WORDS: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
        toml::from_str(include_str!("../../../web/text.toml")).expect("web/text.toml")
    });
    WORDS.get(key).expect(key)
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

/// The visitor's address. Behind a Cloudflare Tunnel (`cloudflared` on this machine) every
/// request comes from here, and Cloudflare names the visitor.
fn visitor(req: &Request) -> Option<IpAddr> {
    let peer = req.remote_addr()?.ip();
    if peer.is_loopback()
        && let Ok(ip) = field(req, "CF-Connecting-IP").parse()
    {
        return Some(ip);
    }
    Some(peer)
}

/// The session cookie: `age` in seconds, or none to end with the browser.
fn cookie(req: &Request, token: &str, age: Option<i64>) -> Header {
    let age = age.map_or(String::new(), |age| format!("; Max-Age={age}"));
    let secure = if field(req, "X-Forwarded-Proto") == "https" {
        "; Secure"
    } else {
        ""
    };
    header(
        "Set-Cookie",
        &format!("session={token}; HttpOnly; SameSite=Lax; Path=/{age}{secure}"),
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
}

impl Shown {
    fn error(key: &str, typed: &str) -> Self {
        Self {
            error: say(key),
            typed: typed.into(),
            ..Self::default()
        }
    }
}

impl Site {
    /// False once `ip` has posted [`TRIES`] account forms within a minute.
    fn may_try(&self, ip: Option<IpAddr>) -> bool {
        let Some(ip) = ip else { return true };
        let mut tries = self.tries.lock().unwrap();
        let now = Instant::now();
        tries.retain(|_, (since, _)| now.duration_since(*since).as_secs() < 60);
        let (_, count) = tries.entry(ip).or_insert((now, 0));
        *count += 1;
        *count <= TRIES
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

    fn handle(&self, req: &mut Request) -> Result<Reply> {
        let path = req.url().split('?').next().unwrap().to_owned();
        if matches!(req.method(), Method::Get | Method::Head)
            && let Some(file) = self.file(&path)?
        {
            return Ok(file);
        }
        let c = &store::connect(&self.db)?;
        let token = field(req, "Cookie")
            .split(';')
            .find_map(|c| c.trim().strip_prefix("session="))
            .unwrap_or("")
            .to_owned();
        let account = store::session(c, &token)?;
        match req.method() {
            Method::Get | Method::Head => self.render(c, req.url(), account, Shown::default()),
            Method::Post => self.post(req, c, &path, &token, account),
            _ => Ok(text(405, "")),
        }
    }

    /// The stylesheet, script or art at `path`, if it is one.
    fn file(&self, path: &str) -> Result<Option<Reply>> {
        if path == "/portre.png" {
            return characters::portrait().map(Some);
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
            _ => return Ok(None),
        };
        if name.contains('/') || name.starts_with('.') {
            return Ok(None);
        }
        let file = if path.starts_with("/art/") {
            self.root.join("art").join(name)
        } else if matches!(name, "site.css" | "clock.js" | "profile.js") {
            self.root.join(name)
        } else {
            return Ok(None);
        };
        Ok(Some(match std::fs::read(file) {
            Ok(bytes) => Response::from_data(bytes).with_header(header("Content-Type", mime)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => text(404, ""),
            Err(e) => return Err(e.into()),
        }))
    }

    fn post(
        &self,
        req: &mut Request,
        c: &Connection,
        path: &str,
        token: &str,
        account: Option<(i64, String, Role)>,
    ) -> Result<Reply> {
        // The game client asks for its tickets and ends its remembered login without a cookie,
        // so with no origin either.
        let ticket = path == "/ticket";
        let game = ticket || path == "/forget";
        let host = field(req, "Host");
        let origin = field(req, "Origin");
        if !game
            && (host.is_empty()
                || !(origin == format!("http://{host}") || origin == format!("https://{host}")))
        {
            return Ok(text(403, ""));
        }
        let mut body = String::new();
        req.as_reader().take(4097).read_to_string(&mut body)?;
        if body.len() > 4096 {
            return Ok(text(413, ""));
        }
        let form = form_urlencoded::parse(body.as_bytes()).collect::<HashMap<_, _>>();
        let get = |key: &str| form.get(key).map_or("", |s| s.as_ref());
        let email = get("email").trim();
        let password = get("password");
        if path == "/logout" {
            store::end_session(c, token)?;
            return Ok(redirect("/").with_header(cookie(req, "", Some(0))));
        }
        // A login the game client remembers stands in for the password; guessing one is
        // hopeless, so it costs no try.
        let remembered = get("session");
        if path == "/forget" {
            store::end_session(c, remembered)?;
            return Ok(text(200, ""));
        }
        if ticket && !remembered.is_empty() {
            return Ok(match store::session(c, remembered)? {
                Some((_, _, Role::Banned)) => text(403, "banned"),
                Some((id, _, _)) => text(200, &store::new_ticket(c, id)?),
                None => text(403, "session_ended"),
            });
        }
        // The page each form is on, shown again with its error.
        let page = match path {
            "/login" | "/ticket" => "/",
            "/register" => "/kayit",
            "/password" => "/parola",
            _ => return Ok(text(404, "")),
        };
        let fail = |key| {
            let mut shown = Shown::error(key, email);
            if path == "/login" {
                shown.login_error = std::mem::take(&mut shown.error);
            }
            shown
        };
        let refused = if !self.may_try(visitor(req)) {
            Some("too_many_tries")
        } else {
            None
        };
        let turn = refused.is_none().then(|| self.turn()).flatten();
        if let Some(key) = refused.or(turn.is_none().then_some("busy")) {
            return if ticket {
                Ok(text(429, key))
            } else {
                self.render(c, page, account, fail(key))
            };
        }
        let shown = match path {
            "/login" | "/ticket" => match store::authenticate(c, email, password)? {
                // With the login to remember on the next line.
                Ok(id) if ticket => {
                    let mut reply = store::new_ticket(c, id)?;
                    if get("remember") == "on" {
                        reply += "\n";
                        reply += &store::new_session(c, id, store::REMEMBERED_LIFE)?;
                    }
                    return Ok(text(200, &reply));
                }
                Ok(id) => return self.logged_in(req, c, id, get("remember") == "on"),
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
                } else if c.execute(
                    "INSERT INTO account (email, password) VALUES (?, ?)
                     ON CONFLICT (email) DO NOTHING",
                    params![email, store::hash_password(password)?],
                )? == 0
                {
                    Shown::error("email_taken", email)
                } else {
                    return self.logged_in(req, c, c.last_insert_rowid(), false);
                }
            }
            _ => {
                let Some((id, email, _)) = &account else {
                    return Ok(redirect("/"));
                };
                if store::authenticate(c, email, get("current"))? != Ok(*id) {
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
                    Shown {
                        notice: say("password_changed"),
                        ..Shown::default()
                    }
                }
            }
        };
        self.render(c, page, account, shown)
    }

    fn logged_in(
        &self,
        req: &Request,
        c: &Connection,
        account: i64,
        remember: bool,
    ) -> Result<Reply> {
        let life = if remember {
            store::REMEMBERED_LIFE
        } else {
            store::SESSION_LIFE
        };
        let token = store::new_session(c, account, life)?;
        let age = remember.then_some(life);
        Ok(redirect("/").with_header(cookie(req, &token, age)))
    }

    fn render(
        &self,
        c: &Connection,
        path: &str,
        account: Option<(i64, String, Role)>,
        shown: Shown,
    ) -> Result<Reply> {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let mut hero = None;
        let path = if path == "/index.html" { "/" } else { path };
        let page = match path {
            "/" => "anasayfa",
            "/kayit" => "hesap",
            "/parola" if account.is_some() => "hesap",
            "/parola" => return Ok(redirect("/")),
            "/karakter" => return Ok(text(404, "Sayfa bulunamadı")),
            p if p.starts_with("/karakter/") => {
                hero = characters::profile(c, &p["/karakter/".len()..], &self.profiles)?;
                if hero.is_none() {
                    return Ok(text(404, "Karakter bulunamadı"));
                }
                "karakter"
            }
            // A page has its own address only, and its address names its file.
            p => p
                .strip_prefix('/')
                .filter(|slug| {
                    !matches!(*slug, "" | "anasayfa" | "hesap")
                        && slug.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                })
                .unwrap_or(""),
        };
        let file = self.root.join(format!("pages/{page}.html"));
        if page.is_empty() || !file.is_file() {
            return Ok(text(404, "Sayfa bulunamadı"));
        }
        let board = (path == "/siralamalar")
            .then(|| characters::rankings(c, query))
            .transpose()?;
        let mut env = Environment::new();
        env.add_template_owned(
            "index.html",
            std::fs::read_to_string(self.root.join("index.html"))?,
        )?;
        env.add_template_owned("page.html", std::fs::read_to_string(file)?)?;
        let online = c
            .query_row(
                "SELECT online FROM game_status WHERE id = 1 AND updated >= unixepoch() - 15",
                [],
                |row| row.get::<_, usize>(0),
            )
            .optional()?;
        let html = env.get_template("page.html")?.render(context! {
            path, board, hero, online,
            error => shown.error,
            login_error => shown.login_error,
            notice => shown.notice,
            typed => shown.typed,
            email => account.map(|a| a.1),
            now => SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64
        })?;
        Ok(Response::from_string(html)
            .with_header(header("Content-Type", "text/html; charset=utf-8"))
            .with_header(header("Cache-Control", "no-store"))
            .with_header(header(
                "Content-Security-Policy",
                "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; form-action 'self'",
            )))
    }
}
