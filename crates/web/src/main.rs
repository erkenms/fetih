use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use minijinja::{Environment, context};
use rand_core::{OsRng, RngCore};
use rusqlite::{OptionalExtension, params};
use tiny_http::{Header, Method, Request, Response, Server};

use store::hash_password;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web");
type Reply = Response<std::io::Cursor<Vec<u8>>>;

fn main() -> Result<()> {
    let mut path = PathBuf::from(store::DEFAULT_DB);
    let mut addr = "127.0.0.1:8080".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .with_context(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--db" => path = value.into(),
            "--bind" => addr = value,
            _ => bail!("unknown flag {flag}\nflags: --db FILE --bind ADDR:PORT"),
        }
    }
    store::open(&path)?;

    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("{e}"))?;
    eprintln!("web http://{}", server.server_addr());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for mut request in server.incoming_requests() {
                    let response = handle(&mut request, &path).unwrap_or_else(|e| {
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

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).unwrap()
}

fn field<'a>(req: &'a Request, name: &'static str) -> &'a str {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map_or("", |h| h.value.as_str())
}

fn redirect(token: &str) -> Reply {
    let age = if token.is_empty() { 0 } else { 604800 };
    Response::from_string("")
        .with_status_code(303)
        .with_header(header("Location", "/"))
        .with_header(header(
            "Set-Cookie",
            &format!("session={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={age}"),
        ))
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

fn handle(req: &mut Request, db: &Path) -> Result<Reply> {
    let path = req.url().split('?').next().unwrap().to_owned();
    let root = Path::new(ROOT);
    let mut error = "";
    let token = field(req, "Cookie")
        .split(';')
        .find_map(|c| c.trim().strip_prefix("session="))
        .unwrap_or("")
        .to_owned();
    if req.method() == &Method::Get {
        let mime = match path.as_str() {
            "/site.css" => "text/css",
            "/clock.js" => "text/javascript",
            "/assets/cinzel-900.woff2" => "font/woff2",
            "/assets/dark.svg" | "/assets/parchment.svg" => "image/svg+xml",
            "/art/hero.jpg" => "image/jpeg",
            p if p.starts_with("/art/") && p.ends_with(".png") && !p[5..].contains('/') => {
                "image/png"
            }
            _ => "",
        };
        if !mime.is_empty() {
            return Ok(Response::from_data(std::fs::read(root.join(&path[1..]))?)
                .with_header(header("Content-Type", mime)));
        }
    } else if req.method() != &Method::Post {
        return Ok(Response::from_string("").with_status_code(405));
    }
    let c = &store::connect(db)?;
    let account: Option<(i64, String)> = c
        .query_row(
            "SELECT a.id, a.email FROM session s JOIN account a ON s.account=a.id
         WHERE token=? AND expires>unixepoch()",
            [&token],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    if req.method() == &Method::Post {
        let host = field(req, "Host");
        let origin = field(req, "Origin");
        if host.is_empty()
            || !(origin == format!("http://{host}") || origin == format!("https://{host}"))
        {
            return Ok(Response::from_string("").with_status_code(403));
        }
        let mut body = String::new();
        req.as_reader().take(4097).read_to_string(&mut body)?;
        if body.len() > 4096 {
            return Ok(Response::from_string("").with_status_code(413));
        }
        let form =
            form_urlencoded::parse(body.as_bytes()).collect::<std::collections::HashMap<_, _>>();
        let get = |key: &str| form.get(key).map_or("", |s| s.as_ref());
        let email = get("email").trim();
        let password = get("password");
        let id = match path.as_str() {
            "/cikis" => {
                c.execute("DELETE FROM session WHERE token=?", [&token])?;
                return Ok(redirect(""));
            }
            "/giris" => {
                error = "E-posta veya parola yanlış.";
                store::authenticate(c, email, password)?
            }
            "/kayit" => if !valid_email(email) {
                error = "Geçerli bir e-posta adresi gir.";
                None
            } else if password.chars().count() < 8 {
                error = "Parola en az 8 karakter olmalı.";
                None
            } else if password != get("confirm") {
                error = "Parolalar eşleşmiyor.";
                None
            } else if c.execute(
                "INSERT INTO account(email,password) VALUES (?,?) ON CONFLICT(email) DO NOTHING",
                params![email, hash_password(password)?],
            )? == 0
            {
                error = "Bu e-posta zaten kayıtlı.";
                None
            } else {
                Some(c.last_insert_rowid())
            },
            "/parola" if account.is_some() => {
                let (id, email) = account.as_ref().unwrap();
                if store::authenticate(c, email, get("current"))? != Some(*id) {
                    error = "Mevcut parola yanlış.";
                } else if password.chars().count() < 8 || password != get("confirm") {
                    error = "Parolalar aynı ve en az 8 karakter olmalı.";
                } else {
                    let tx = c.unchecked_transaction()?;
                    if tx.execute(
                        "UPDATE account SET password=? WHERE id=? AND EXISTS
                         (SELECT 1 FROM session WHERE token=? AND expires>unixepoch())",
                        params![hash_password(password)?, id, token],
                    )? == 0
                    {
                        return Ok(redirect(""));
                    }
                    tx.execute("DELETE FROM session WHERE account=?", [id])?;
                    tx.commit()?;
                    return Ok(redirect(""));
                }
                None
            }
            _ => return Ok(Response::from_string("").with_status_code(404)),
        };
        if let Some(id) = id {
            let mut bytes = [0u8; 32];
            OsRng.fill_bytes(&mut bytes);
            let new_token = bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
            c.execute(
                "DELETE FROM session WHERE expires<=unixepoch() OR token=?",
                [&token],
            )?;
            c.execute(
                "INSERT INTO session VALUES (?,?,unixepoch()+604800)",
                params![new_token, id],
            )?;
            return Ok(redirect(&new_token));
        }
    }
    render(c, &path, account.map(|a| a.1), error)
}

fn render(
    c: &rusqlite::Connection,
    path: &str,
    email: Option<String>,
    mut error: &str,
) -> Result<Reply> {
    let root = Path::new(ROOT);
    let login_error = if path == "/giris" {
        std::mem::take(&mut error)
    } else {
        ""
    };
    let path = match path {
        "/index.html" | "/giris" => "/",
        p => p,
    };
    let page = match path {
        "/" => "anasayfa",
        "/kayit" => "hesap",
        "/parola" if email.is_some() => "hesap",
        "/parolami-unuttum"
        | "/havadisler"
        | "/siralamalar"
        | "/indir"
        | "/iletisim"
        | "/oyun-kurallari"
        | "/kullanim-kosullari"
        | "/gizlilik" => &path[1..],
        _ => return Ok(Response::from_string("Sayfa bulunamadı").with_status_code(404)),
    };
    let mut ranks = Vec::new();
    if path == "/siralamalar" {
        let mut query = c.prepare("SELECT name, profession, level FROM hero WHERE role BETWEEN 1 AND 3 ORDER BY level DESC, exp DESC, name LIMIT 100")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let class = data::get()
                .profession(row.get(1)?)
                .map_or("", |p| p.name.as_str());
            ranks.push((row.get::<_, String>(0)?, class, row.get::<_, u32>(2)?));
        }
    }
    let mut env = Environment::new();
    env.add_template_owned(
        "index.html",
        std::fs::read_to_string(root.join("index.html"))?,
    )?;
    env.add_template_owned(
        "page.html",
        std::fs::read_to_string(root.join(format!("pages/{page}.html")))?,
    )?;
    let online = c
        .query_row(
            "SELECT online FROM game_status WHERE id=1 AND updated >= unixepoch()-15",
            [],
            |row| row.get::<_, usize>(0),
        )
        .optional()?;
    let html = env.get_template("page.html")?.render(context! {
        path, error, login_error, ranks, email,
        online,
        now => SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64
    })?;
    Ok(Response::from_string(html)
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"))
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'self'; frame-ancestors 'none'; form-action 'self'",
        )))
}
