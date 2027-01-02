//! The panel of the game masters at `/admin`: what `fetih.db` and `log.db` say of players and of
//! the game, and what can be done to an account. Kinds, causes and measures keep the log's names.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use data::Data;
use minijinja::{Environment, HtmlEscape, Value, context};
use net::Role;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rules::gear::Stack;
use rules::hero::Look;
use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params, params_from_iter};
use store::log;

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;
/// Istanbul's clock, as the game's day.
const AHEAD: i64 = 3 * HOUR;
/// The days a page can look back.
const RANGES: [i64; 4] = [1, 7, 30, 90];
/// Rows on a page.
const PAGE: usize = 50;
/// Anyone can cause these for an account by its address alone, so their IP isn't its player's.
const STRANGERS: &str = "kind NOT IN ('login_refused', 'link_mailed', 'form_refused')";

fn now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_millis() as i64)
}

/// The date of a day since 1970.
fn date(day: i64) -> (i64, i64, i64) {
    // Of eras of 400 years that begin in March.
    let day = day + 719_468;
    let (era, day) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let from_january = if month < 10 { month + 3 } else { month - 9 };
    (
        year + era * 400 + i64::from(from_january <= 2),
        from_january,
        day - (153 * month + 2) / 5 + 1,
    )
}

/// `at`, in Unix milliseconds, on a clock in Istanbul.
fn when(at: i64) -> String {
    let at = at + AHEAD;
    let (year, month, day) = date(at.div_euclid(DAY));
    let minutes = at.rem_euclid(DAY) / 60_000;
    let (hour, minute) = (minutes / 60, minutes % 60);
    format!("{year}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

fn hours(seconds: i64) -> String {
    format!("{}:{:02}", seconds / 3600, seconds / 60 % 60)
}

/// `n` with its thousands apart.
fn number(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut all = String::from(if n < 0 { "−" } else { "" });
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            all.push('\u{202f}');
        }
        all.push(digit);
    }
    all
}

/// `n` as a graph's axis has room for it.
fn short(n: f64) -> String {
    let (n, unit) = match n.abs() {
        a if a >= 1e9 => (n / 1e9, "B"),
        a if a >= 1e6 => (n / 1e6, "M"),
        a if a >= 1e4 => (n / 1e3, "K"),
        _ => (n, ""),
    };
    let places = if n.abs() < 10.0 { 2 } else { 1 };
    let n = format!("{n:.places$}");
    let n = n.trim_end_matches('0').trim_end_matches('.');
    format!("{}{unit}", n.replace('-', "−"))
}

fn escaped(text: &str) -> String {
    HtmlEscape(text).to_string()
}

fn hero_link(name: &str) -> String {
    let name = escaped(name);
    format!("<a href=\"/admin/hero/{name}\">{name}</a>")
}

/// An event as `line` of the website says it, where `{who}`, `{other}` and the keys of its details
/// stand for what it has, and then the details that are left.
fn told(line: &str, event: Value) -> Result<Value, minijinja::Error> {
    let text = |key: &str| -> Result<_, minijinja::Error> {
        let value = event.get_attr(key)?;
        Ok((!value.is_none() && !value.is_undefined()).then(|| value.to_string()))
    };
    let account = |id: &str| format!("<a href=\"/admin/account/{0}\">#{0}</a>", escaped(id));
    let who = match (text("hero")?, text("account")?, text("ip")?) {
        (Some(hero), ..) => hero_link(&hero),
        (None, Some(id), _) => account(&id),
        (None, None, ip) => escaped(ip.as_deref().unwrap_or("–")),
    };
    let (mut rest, mut target) = (Vec::new(), None);
    let mut fields = vec![("who".to_string(), who)];
    for pair in event.get_attr("detail")?.try_iter()? {
        let (key, value) = (pair.get_item_by_index(0)?, pair.get_item_by_index(1)?);
        match (key.as_str().unwrap_or_default(), value.to_string()) {
            ("target", id) => target = Some(account(&id)),
            (key, value) if line.contains(&format!("{{{key}}}")) => {
                fields.push((key.into(), escaped(&value)));
            }
            (key, value) => rest.push(context! { key, value }),
        }
    }
    let other = text("other")?.map(|name| hero_link(&name));
    fields.push(("other".into(), other.or(target).unwrap_or("–".into())));
    // Of the line alone: what fills it may have braces too.
    let mut said = String::new();
    for (i, part) in line.split(['{', '}']).enumerate() {
        match fields.iter().find(|(key, _)| i % 2 == 1 && key == part) {
            Some((_, value)) => said += value,
            None => said += &escaped(part),
        }
    }
    Ok(context! { said => Value::from_safe_string(said), rest })
}

pub fn filters(env: &mut Environment) {
    env.add_filter("told", told);
    env.add_filter("when", when);
    env.add_filter("n", number);
    env.add_filter("hours", hours);
}

/// What the address asks for after its `?`.
struct Query(BTreeMap<String, String>);

impl Query {
    fn read(query: &str) -> Self {
        let fields = form_urlencoded::parse(query.as_bytes()).into_owned();
        Self(fields.filter(|(key, _)| key != "lang").collect())
    }

    fn get(&self, key: &str) -> &str {
        self.0.get(key).map_or("", |value| value.trim())
    }

    /// The same with `key` changed.
    fn with(&self, key: &str, value: impl ToString) -> String {
        let mut all = self.0.clone();
        all.insert(key.into(), value.to_string());
        Self(all).link()
    }

    fn link(&self) -> String {
        let given = self.0.iter().filter(|(_, value)| !value.is_empty());
        form_urlencoded::Serializer::new(String::new())
            .extend_pairs(given)
            .finish()
    }

    fn days(&self) -> i64 {
        let asked = self.get("days").parse().ok();
        asked.filter(|days| RANGES.contains(days)).unwrap_or(7)
    }

    fn since(&self) -> i64 {
        now() - self.days() * DAY
    }

    /// Which of `tabs` is open, the first if none is asked for, and the links to all.
    fn tabs<'a>(&self, tabs: &[&'a str]) -> (&'a str, Vec<Value>) {
        let asked = tabs.iter().find(|tab| **tab == self.get("tab"));
        let tab = *asked.unwrap_or(&tabs[0]);
        let links = tabs
            .iter()
            .map(|&key| context! { key, link => format!("tab={key}"), open => key == tab });
        (tab, links.collect())
    }

    /// The links to look back as far as [`RANGES`], and which one is open.
    fn ranges(&self) -> Vec<Value> {
        let days = self.days();
        let ranges = RANGES.iter();
        ranges
            .map(|&n| context! { days => n, link => self.with("days", n), open => n == days })
            .collect()
    }
}

/// The conditions of a `WHERE`, and the values they ask with.
#[derive(Default)]
struct Only(Vec<String>, Vec<Box<dyn ToSql>>);

impl Only {
    /// `sql` has one `?N`, once or more, for which `#` stands.
    fn and(&mut self, sql: &str, value: impl ToSql + 'static) {
        self.1.push(Box::new(value));
        self.0.push(sql.replace('#', &format!("?{}", self.1.len())));
    }

    fn sql(&self) -> String {
        match self.0.is_empty() {
            true => "1".into(),
            false => self.0.join(" AND "),
        }
    }
}

fn all<T>(
    c: &Connection,
    sql: &str,
    values: impl rusqlite::Params,
    read: impl FnMut(&Row) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    let mut stmt = c.prepare(sql)?;
    let rows = stmt.query_map(values, read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn one(c: &Connection, sql: &str, values: impl rusqlite::Params) -> Result<i64> {
    let n: Option<i64> = c.query_row(sql, values, |r| r.get(0))?;
    Ok(n.unwrap_or(0))
}

/// A graph's picture, in the units of its `viewBox`.
const WIDE: f64 = 480.0;
const HIGH: f64 = 150.0;
const LEFT: f64 = 44.0;
const RIGHT: f64 = 6.0;
const TOP: f64 = 8.0;
const BOTTOM: f64 = 20.0;

/// The round number that a graph up to `most` goes to.
fn ceiling(most: f64) -> f64 {
    if most <= 0.0 {
        return 0.0;
    }
    let ten = 10f64.powf(most.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0];
    let step = steps.into_iter().find(|s| s * ten >= most * 0.999_999);
    step.unwrap_or(10.0) * ten
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// With a gap where nothing was measured.
    Line,
    /// A line of what stays as it was until it is measured again.
    Kept,
    /// An hour or a day each, where nothing is zero.
    Bars,
}

/// A graph of `points`, each with its name; where there is none, the line has a gap.
fn graph(name: &str, points: &[(String, Option<f64>)], shape: Shape) -> Value {
    let bars = shape == Shape::Bars;
    let values = || points.iter().filter_map(|p| p.1);
    let mut high = ceiling(values().fold(0.0, f64::max));
    // Never a negative zero.
    let low = 0.0 - ceiling(-values().fold(0.0, f64::min));
    if high == low {
        high = 1.0;
    }
    let height = HIGH - TOP - BOTTOM;
    let y = |value: f64| TOP + (high - value) / (high - low) * height;
    let step = (WIDE - LEFT - RIGHT) / points.len().max(1) as f64;
    let x = |i: usize| LEFT + (i as f64 + 0.5) * step;
    let mut path = String::new();
    let mut drawn = false;
    for (i, (_, value)) in points.iter().enumerate() {
        let Some(value) = *value else {
            drawn = false;
            continue;
        };
        let (x, top) = (x(i), y(value));
        if bars {
            let (zero, half) = (y(0.0), (step - 2.0).clamp(1.0, 24.0) / 2.0);
            if value != 0.0 {
                let round = half.min(4.0).min((zero - top).abs());
                let (left, right) = (x - half, x + half);
                let side = top + round * (zero - top).signum();
                path += &format!(
                    "M{left:.1} {zero:.1}V{side:.1}Q{left:.1} {top:.1} {:.1} {top:.1}H{:.1}Q{right:.1} {top:.1} {right:.1} {side:.1}V{zero:.1}Z",
                    left + round,
                    right - round,
                );
            }
        } else if drawn {
            path += &format!("L{x:.1} {top:.1}");
        } else {
            // One alone is a dot, by the line's round ends.
            path += &format!("M{x:.1} {top:.1}h0");
        }
        drawn = true;
    }
    let mut lines = vec![low, high];
    lines.push(if low < 0.0 && high > 0.0 {
        0.0
    } else {
        (low + high) / 2.0
    });
    let lines = lines
        .into_iter()
        .map(|value| context! { y => y(value), label => short(value), zero => value == 0.0 });
    let every = points.len().div_ceil(5).max(1);
    let names = (points.iter().enumerate())
        .skip(every / 2)
        .step_by(every)
        .map(|(i, p)| context! { x => x(i), label => p.0 });
    let said = points.iter().map(|(name, value)| {
        let value = value.map_or("–".into(), |value| match value.fract() == 0.0 {
            true => number(value as i64),
            false => short(value),
        });
        format!("{name}\t{value}")
    });
    context! {
        name, path, bars,
        lines => lines.collect::<Vec<_>>(), names => names.collect::<Vec<_>>(),
        said => said.collect::<Vec<_>>().join("\n"),
        empty => values().next().is_none(),
        left => LEFT, right => WIDE - RIGHT, top => TOP, bottom => HIGH - BOTTOM,
    }
}

/// How long each point of a graph over `days` is: a bar is an hour or a day.
fn bucket(days: i64, shape: Shape) -> i64 {
    match (days, shape) {
        (1, Shape::Bars) => HOUR,
        (_, Shape::Bars) => DAY,
        (1, _) => HOUR / 4,
        (7, _) => 2 * HOUR,
        (30, _) => 8 * HOUR,
        _ => DAY,
    }
}

/// The graph of what `sql` gives for each bucket (`?1` ahead of UTC, `?2` long) since `?3`.
fn over(
    c: &Connection,
    name: &str,
    days: i64,
    shape: Shape,
    sql: &str,
    more: &[&dyn ToSql],
) -> Result<Value> {
    let long = bucket(days, shape);
    let last = (now() + AHEAD).div_euclid(long);
    let first = last + 1 - days * DAY / long;
    let since = first * long - AHEAD;
    let values = [&AHEAD as &dyn ToSql, &long, &since];
    let values: Vec<&dyn ToSql> = values.into_iter().chain(more.iter().copied()).collect();
    let found: HashMap<i64, f64> = all(c, sql, values.as_slice(), |r| Ok((r.get(0)?, r.get(1)?)))?
        .into_iter()
        .collect();
    let mut points: Vec<_> = (first..=last)
        .map(|i| {
            let at = when(i * long - AHEAD);
            // A day needs no hour, and within one day no date.
            let name = match (long, days) {
                (DAY, _) => &at[5..10],
                (_, 1) => &at[11..],
                _ => &at[5..],
            };
            let value = found.get(&i).copied();
            (
                name.to_string(),
                value.or((shape == Shape::Bars).then_some(0.0)),
            )
        })
        .collect();
    if shape == Shape::Kept {
        let mut last = None;
        for (_, value) in &mut points {
            last = value.or(last);
            *value = last;
        }
    }
    Ok(graph(name, &points, shape))
}

/// The graph of a measure of the log: the mean of each bucket, or the most.
fn measured(c: &Connection, name: &str, days: i64) -> Result<Value> {
    let peak = name.ends_with("_most") || name == "server.online";
    let of = if peak { "max" } else { "avg" };
    let sql = format!(
        "SELECT (at + ?1) / ?2, {of}(value) FROM log.sample
         WHERE name = ?4 AND label = '' AND at >= ?3 GROUP BY 1"
    );
    over(c, name, days, Shape::Line, &sql, &[&name])
}

fn map_name<'a>(data: &'a Data, key: &'a str) -> &'a str {
    let mut maps = data.maps();
    maps.find(|(_, map)| map.key == key)
        .map_or(key, |(_, map)| &map.name)
}

fn item(data: &Data, stack: Stack) -> Value {
    let mut name = match data.item(store::item_id(stack.id)) {
        Some(item) => item.name.clone(),
        None => stack.id.to_string(),
    };
    if stack.plus > 0 {
        name += &format!(" +{}", stack.plus);
    }
    if stack.bless > 0 {
        name += &format!(" −{}%", stack.bless);
    }
    if stack.bound && !name.ends_with("(B)") {
        name += " (B)";
    }
    context! { id => stack.id, name, amount => stack.amount }
}

/// The page at `path`, its template's name and what it shows; none if there is no such page.
pub fn page(
    c: &Connection,
    db: &Path,
    data: &Data,
    path: &str,
    query: &str,
) -> Result<Option<(&'static str, Value)>> {
    let log = db.with_file_name("log.db");
    let log = log.to_str().context("the log's path isn't UTF-8")?;
    c.execute("ATTACH DATABASE ? AS log", [log])?;
    let flags = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    c.create_scalar_function("fold", 1, flags, |args| {
        Ok(args
            .get::<Option<String>>(0)?
            .map(|text| store::fold(&text)))
    })?;
    let q = &Query::read(query);
    let (view, shown) = match path.strip_prefix("/admin").unwrap_or_default() {
        "" => ("overview", overview(c, data, q)?),
        "/accounts" => ("accounts", accounts(c, q)?),
        "/chat" => ("chat", events(c, data, q, true)?),
        "/events" => ("events", events(c, data, q, false)?),
        "/ledger" => ("ledger", ledger(c, data, q)?),
        "/economy" => ("economy", economy(c, q)?),
        "/play" => ("play", play(c, q)?),
        "/health" => ("health", health(c, q)?),
        rest => {
            let found = if let Some(id) = rest.strip_prefix("/account/") {
                ("account", account(c, data, q, id.parse().unwrap_or(0))?)
            } else if let Some(name) = rest.strip_prefix("/hero/") {
                let name = percent_encoding::percent_decode_str(name).decode_utf8_lossy();
                ("hero", hero(c, data, q, &name)?)
            } else {
                return Ok(None);
            };
            let (view, Some(shown)) = found else {
                return Ok(None);
            };
            (view, shown)
        }
    };
    let ranges = matches!(view, "overview" | "economy" | "play" | "health" | "hero");
    let ranges = ranges.then(|| q.ranges());
    Ok(Some((
        view,
        context! { view, query => q.link(), ranges, ..shown },
    )))
}

/// The heroes in the world, of `account` or of all, by when they came. Their places are some
/// seconds old.
fn playing(c: &Connection, data: &Data, account: Option<i64>) -> Result<Vec<Value>> {
    all(
        c,
        "WITH came AS (SELECT hero, account, max(id) AS id, max(at) AS at FROM log.event
            WHERE kind = 'joined' AND (?1 IS NULL OR account = ?1) AND at >=
                (SELECT max(at) FROM log.event WHERE kind = 'started' AND source = 'server')
            GROUP BY hero)
         SELECT h.name, h.account, h.profession, h.level, h.map, h.x, h.y, came.at
         FROM came JOIN hero h ON h.name = came.hero
         WHERE EXISTS (SELECT 1 FROM game_status WHERE updated >= unixepoch() - 15)
            AND NOT EXISTS (SELECT 1 FROM log.event l WHERE l.hero = came.hero
                AND l.kind = 'left' AND l.at >= came.at AND l.id > came.id)
         ORDER BY came.at DESC",
        [account],
        |r| {
            Ok(context! {
                name => r.get::<_, String>(0)?, account => r.get::<_, i64>(1)?,
                profession => data.profession(r.get(2)?).map_or("", |p| &p.name),
                level => r.get::<_, u32>(3)?, map => map_name(data, &r.get::<_, String>(4)?),
                x => r.get::<_, i32>(5)?, y => r.get::<_, i32>(6)?, since => r.get::<_, i64>(7)?,
            })
        },
    )
}

fn overview(c: &Connection, data: &Data, q: &Query) -> Result<Value> {
    let (days, since) = (q.days(), q.since());
    let day = now() - DAY;
    let count = |sql| one(c, sql, []);
    let lately = |sql| one(c, sql, [day]);
    let maps = all(
        c,
        // Measured one after another, some milliseconds apart.
        "SELECT label, value FROM log.sample WHERE name = 'server.heroes'
            AND at >= (SELECT max(at) FROM log.sample WHERE name = 'server.online' AND label = '' AND at > ?)
         ORDER BY value DESC, label",
        [now() - 2 * 60_000],
        |r| {
            let key: String = r.get(0)?;
            Ok(context! { name => map_name(data, &key), heroes => r.get::<_, f64>(1)? as i64 })
        },
    )?;
    let classes = {
        let mut classes = BTreeMap::<&str, i64>::new();
        for profession in all(c, "SELECT profession FROM hero", [], |r| r.get(0))? {
            *classes.entry(&data.class(profession).name).or_default() += 1;
        }
        let mut classes: Vec<_> = classes.into_iter().collect();
        classes.sort_by_key(|(_, n)| -n);
        classes
    };
    let levels = {
        let sql = "SELECT min(level, 139) / 10, count(*) FROM hero GROUP BY 1";
        let found: HashMap<i64, f64> = all(c, sql, [], |r| Ok((r.get(0)?, r.get(1)?)))?
            .into_iter()
            .collect();
        let points: Vec<_> = (0..14)
            .map(|i| {
                (
                    (i * 10).max(1).to_string(),
                    Some(found.get(&i).copied().unwrap_or(0.0)),
                )
            })
            .collect();
        graph("levels", &points, Shape::Bars)
    };
    Ok(context! {
        accounts => count("SELECT count(*) FROM account")?,
        heroes => count("SELECT count(*) FROM hero")?,
        peak => lately("SELECT CAST(max(value) AS INTEGER) FROM log.sample
            WHERE name = 'server.online' AND label = '' AND at >= ?")?,
        played => lately("SELECT count(DISTINCT account) FROM log.play WHERE began >= ?")?,
        registered => lately("SELECT count(*) FROM log.event WHERE kind = 'registered' AND at >= ?")?,
        seconds => lately("SELECT sum(seconds) FROM log.play WHERE began >= ?")?,
        faults => lately("SELECT count(*) FROM log.event WHERE level <> 'info' AND at >= ?")?,
        graphs => [
            measured(c, "server.online", days)?,
            over(c, "played", days, Shape::Bars,
                "SELECT (began + ?1) / ?2, count(DISTINCT account) FROM log.play WHERE began >= ?3 GROUP BY 1", &[])?,
            over(c, "registered", days, Shape::Bars,
                "SELECT (at + ?1) / ?2, count(*) FROM log.event WHERE kind = 'registered' AND at >= ?3 GROUP BY 1", &[])?,
            levels,
        ],
        maps, classes, playing => playing(c, data, None)?,
        countries => all(c,
            "SELECT json_extract(detail, '$.country'), count(*) FROM log.event
             WHERE kind = 'registered' AND at >= ? GROUP BY 1 ORDER BY 2 DESC LIMIT 12",
            [since],
            |r| Ok((r.get::<_, Option<String>>(0)?, r.get::<_, i64>(1)?)))?,
        rows => read_events(c, data, &Only(vec!["level <> 'info'".into()], vec![]), 10)?,
    })
}

/// The accounts that have played or signed in from `ip`.
fn from_address(c: &Connection, ip: &str) -> Result<HashSet<i64>> {
    let sql = format!(
        "SELECT account FROM log.play WHERE ip = ?1
         UNION SELECT account FROM log.event WHERE ip = ?1 AND account IS NOT NULL AND {STRANGERS}"
    );
    Ok(all(c, &sql, [ip], |r| r.get(0))?.into_iter().collect())
}

fn accounts(c: &Connection, q: &Query) -> Result<Value> {
    let (search, role) = (q.get("q"), q.get("role"));
    let order = match q.get("by") {
        "played" => "played DESC, a.id DESC",
        _ => "a.id DESC",
    };
    let needle = store::fold(search);
    let address = match search.parse::<IpAddr>() {
        Ok(ip) => Some(from_address(c, &ip.to_canonical().to_string())?),
        Err(_) => None,
    };
    let page = q.get("page").parse::<usize>().unwrap_or(1).max(1);
    let start = (page - 1).saturating_mul(PAGE);
    let sql = format!(
        "SELECT a.id, a.email, a.role, a.muted_until, p.played,
            (SELECT group_concat(name, char(9)) FROM (SELECT name FROM hero WHERE account = a.id ORDER BY level DESC))
         FROM account a LEFT JOIN (SELECT account, max(began + seconds * 1000) AS played
            FROM log.play GROUP BY account) p ON p.account = a.id
         ORDER BY {order}"
    );
    let mut stmt = c.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let (mut go, mut named) = (None, false);
    let (mut found, mut count) = (Vec::new(), 0);
    let now = now();
    while let Some(r) = rows.next()? {
        let id: i64 = r.get(0)?;
        let email: String = r.get(1)?;
        let is = Role::from_number(r.get(2)?).unwrap_or_default();
        let muted = Some(r.get::<_, i64>(3)?).filter(|&until| until > now);
        let heroes: String = r.get::<_, Option<String>>(5)?.unwrap_or_default();
        let heroes: Vec<&str> = heroes.split('\t').filter(|name| !name.is_empty()).collect();
        let fits = match &address {
            Some(accounts) => accounts.contains(&id),
            None => {
                needle.is_empty()
                    || id.to_string() == needle
                    || store::fold(&email).contains(&needle)
                    || heroes.iter().any(|h| store::fold(h).contains(&needle))
            }
        };
        let of_role = role.is_empty() || role == is.key() || role == "muted" && muted.is_some();
        if !fits || !of_role {
            continue;
        }
        // The search of every page opens the one it finds, or the hero of that very name.
        if !named {
            go = (count == 0).then(|| format!("/admin/account/{id}"));
            if let Some(hero) = heroes.iter().find(|h| store::fold(h) == needle) {
                let name = utf8_percent_encode(hero, NON_ALPHANUMERIC);
                (go, named) = (Some(format!("/admin/hero/{name}")), true);
            }
        }
        if count >= start && found.len() < PAGE {
            let played: Option<i64> = r.get(4)?;
            found.push(context! { id, email, role => is.key(), muted, played, heroes });
        }
        count += 1;
    }
    Ok(context! {
        go => go.filter(|_| !q.get("go").is_empty()),
        search, role, by => q.get("by"), rows => found, count, page,
        pages => count.div_ceil(PAGE),
        newer => (page > 1).then(|| q.with("page", page - 1)),
        older => (count > start.saturating_add(PAGE)).then(|| q.with("page", page + 1)),
    })
}

fn account(c: &Connection, data: &Data, q: &Query, id: i64) -> Result<Option<Value>> {
    let Some((email, role, muted, confirmed, bank)) = c
        .query_row(
            "SELECT email, role, muted_until, remind_at = 0, bank FROM account WHERE id = ?",
            [id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    Role::from_number(r.get(1)?).unwrap_or_default(),
                    r.get::<_, i64>(2)?,
                    r.get::<_, bool>(3)?,
                    r.get::<_, Option<Vec<u8>>>(4)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let bank = bank.map(|bytes| store::bank(&bytes)).transpose()?;
    let stored = bank
        .iter()
        .flat_map(|bank| &bank.tabs)
        .flat_map(|tab| &tab.slots);
    let stored: Vec<_> = stored.flatten().map(|&s| item(data, s.into())).collect();
    let heroes = all(
        c,
        "SELECT name, profession, level, silver, body, face, pk_points, tower, created, leaves, map, x, y
         FROM hero WHERE account = ? ORDER BY level DESC, name",
        [id],
        |r| {
            Ok(context! {
                name => r.get::<_, String>(0)?,
                profession => data.profession(r.get(1)?).map_or("", |p| &p.name),
                level => r.get::<_, u32>(2)?, silver => r.get::<_, i64>(3)?,
                face => Look::resolved_face(r.get(4)?, r.get(5)?),
                pk_points => r.get::<_, i64>(6)?, tower => r.get::<_, u32>(7)?,
                created => r.get::<_, i64>(8)? * 1000, leaves => r.get::<_, i64>(9)? > 0,
                map => map_name(data, &r.get::<_, String>(10)?),
                x => r.get::<_, i32>(11)?, y => r.get::<_, i32>(12)?,
            })
        },
    )?;
    let registered = c
        .query_row(
            "SELECT at, json_extract(detail, '$.country'), json_extract(detail, '$.lang')
             FROM log.event WHERE account = ? AND kind = 'registered' ORDER BY at LIMIT 1",
            [id],
            |r| {
                Ok(context! {
                    at => r.get::<_, i64>(0)?,
                    country => r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    lang => r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                })
            },
        )
        .optional()?;
    let (tab, tabs) = q.tabs(&["heroes", "warehouse", "logins", "chat", "ledger", "history"]);
    let shown = match tab {
        "logins" => logins(c, id)?,
        "chat" => {
            let mut only = Only::default();
            only.and("account = #", id);
            only.0.push("kind = 'chat'".into());
            page_of(&mut only, q, |only| read_events(c, data, only, PAGE))?
        }
        "ledger" => {
            let mut only = Only::default();
            only.and("account = #", id);
            page_of(&mut only, q, |only| read_ledger(c, data, only, PAGE))?
        }
        "history" => {
            let mut only = Only::default();
            // What was done to it has the one who did it for its account.
            only.and(
                "(account = # AND kind <> 'chat' OR kind = 'moderated' AND (json_extract(detail, '$.target') = #
                    OR other IN (SELECT name FROM hero WHERE account = #)))",
                id,
            );
            page_of(&mut only, q, |only| read_events(c, data, only, PAGE))?
        }
        _ => context! {},
    };
    Ok(Some(context! {
        id, email, role => role.key(), confirmed, heroes, registered, stored, tab, tabs,
        team => role.commands(), playing => playing(c, data, Some(id))?,
        muted => Some(muted).filter(|&until| until > now()),
        bank_silver => bank.as_ref().map_or(0, |bank| bank.silver),
        logins => one(c, "SELECT count(*) FROM session WHERE account = ? AND expires > unixepoch()", [id])?,
        seconds => one(c, "SELECT sum(seconds) FROM log.play WHERE account = ?", [id])?,
        played => one(c, "SELECT max(began + seconds * 1000) FROM log.play WHERE account = ?", [id])?,
        longest_mute => net::MUTE_MINUTES, usual_mute => net::MUTE_USUAL,
        ..shown
    }))
}

/// When `id` played, and from where.
fn logins(c: &Connection, id: i64) -> Result<Value> {
    let plays = all(
        c,
        "SELECT began, hero, seconds, active, level_before, level, browser, ip FROM log.play
         WHERE account = ? ORDER BY began DESC LIMIT 20",
        [id],
        |r| {
            Ok(context! {
                began => r.get::<_, i64>(0)?, hero => r.get::<_, String>(1)?,
                seconds => r.get::<_, i64>(2)?, active => r.get::<_, i64>(3)?,
                before => r.get::<_, u32>(4)?, level => r.get::<_, u32>(5)?,
                browser => r.get::<_, bool>(6)?, ip => r.get::<_, Option<String>>(7)?,
            })
        },
    )?;
    let addresses = all(
        c,
        &format!(
            "SELECT ip, max(at) FROM (
                SELECT ip, began AS at FROM log.play WHERE account = ?1 AND ip IS NOT NULL
                UNION ALL SELECT ip, at FROM log.event WHERE account = ?1 AND ip IS NOT NULL AND {STRANGERS}
             ) GROUP BY ip ORDER BY 2 DESC LIMIT 20"
        ),
        [id],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let addresses = (addresses.into_iter())
        .map(|(ip, at)| {
            let mut others: Vec<_> = from_address(c, &ip)?.into_iter().collect();
            others.retain(|&other| other != id);
            others.sort_unstable();
            Ok(context! { ip, at, others })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(context! { plays, addresses })
}

/// The rows that `read` finds, from where the address says, and the link to the next.
fn page_of(
    only: &mut Only,
    q: &Query,
    read: impl FnOnce(&Only) -> Result<Vec<Value>>,
) -> Result<Value> {
    before(only, q);
    let rows = read(only)?;
    Ok(context! { older => older(&rows, q)?, rows })
}

fn hero(c: &Connection, data: &Data, q: &Query, name: &str) -> Result<Option<Value>> {
    let Some((name, hero)) = c
        .query_row(
            "SELECT name, account, profession, level, exp, silver, body, face, map, x, y, hp, mp,
                pk_points, tower, spouse, donated, created, leaves
             FROM hero WHERE name = ?",
            [name],
            |r| {
                let name: String = r.get(0)?;
                let shown = context! {
                    name,
                    account => r.get::<_, i64>(1)?,
                    profession => data.profession(r.get(2)?).map_or("", |p| &p.name),
                    level => r.get::<_, u32>(3)?, exp => r.get::<_, i64>(4)?,
                    silver => r.get::<_, i64>(5)?,
                    face => Look::resolved_face(r.get(6)?, r.get(7)?),
                    map => map_name(data, &r.get::<_, String>(8)?),
                    x => r.get::<_, i32>(9)?, y => r.get::<_, i32>(10)?,
                    hp => r.get::<_, i64>(11)?, mp => r.get::<_, i64>(12)?,
                    pk_points => r.get::<_, i64>(13)?, tower => r.get::<_, u32>(14)?,
                    spouse => r.get::<_, String>(15)?, donated => r.get::<_, i64>(16)?,
                    created => r.get::<_, i64>(17)? * 1000, leaves => r.get::<_, i64>(18)? > 0,
                };
                Ok((name, shown))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let (tab, tabs) = q.tabs(&["hero", "activity", "chat", "ledger", "history"]);
    let mut only = Only::default();
    let shown = match tab {
        "activity" => activity(c, q, &name)?,
        "ledger" => {
            only.and("hero = #", name.clone());
            page_of(&mut only, q, |only| read_ledger(c, data, only, PAGE))?
        }
        "chat" | "history" => {
            only.and("(hero = # OR other = #)", name.clone());
            let chat = if tab == "chat" { "=" } else { "<>" };
            only.0.push(format!("kind {chat} 'chat'"));
            page_of(&mut only, q, |only| read_events(c, data, only, PAGE))?
        }
        _ => held(c, data, &name)?,
    };
    let account = hero.get_attr("account")?.as_i64();
    let playing = playing(c, data, account)?.into_iter();
    let playing = playing.filter(|p| p.get_attr("name").is_ok_and(|n| n.as_str() == Some(&name)));
    Ok(Some(
        context! { hero, tab, tabs, playing => playing.collect::<Vec<_>>(), ..shown },
    ))
}

/// What a hero wears, carries and has learned, for the game's own windows and in words.
fn held(c: &Connection, data: &Data, name: &str) -> Result<Value> {
    let profile = crate::characters::profile(c, data, name)?.context("no such hero")?;
    let sheet = profile.get_attr("sheet")?;
    let ch: net::Character = serde_json::from_value(serde_json::to_value(&sheet)?)?;
    let mut bag: Vec<Option<net::Stack>> = vec![None; net::BAG_SLOTS];
    for (slot, stack) in all(
        c,
        "SELECT slot, type, amount, bless FROM item WHERE hero = ? AND worn = 0",
        [name],
        |r| {
            let stack = [store::item_id(r.get(1)?), r.get(2)?, r.get(3)?];
            Ok((r.get::<_, usize>(0)?, stack))
        },
    )? {
        if let Some(place) = bag.get_mut(slot) {
            *place = Some(stack);
        }
    }
    let silver = one(c, "SELECT silver FROM hero WHERE name = ?", [name])?;
    // Of two pieces for a place, the window shows the one it wears.
    let spare = ch.worn.iter().zip(&ch.alt);
    let spare = spare.filter_map(|(main, alt)| if ch.alt_on { alt.and(*main) } else { *alt });
    let spare: Vec<_> = spare.map(|stack| item(data, stack.into())).collect();
    let (mut skills, mut passives) = (Vec::new(), Vec::new());
    for (i, node) in data.tree.nodes.iter().enumerate() {
        let rank = ch.tree.rank(i);
        if rank == 0 || node.name.is_empty() {
            continue;
        }
        let shown = context! { name => node.name, rank, of => node.ranks };
        match node.kind {
            data::NodeKind::Skill(_) => skills.push(shown),
            _ => passives.push(shown),
        }
    }
    let subclasses = ch.subclasses.joined.iter();
    let subclasses = subclasses.filter_map(|s| {
        let of = data.subclass(&s.key)?;
        Some(context! { name => of.name, rank => s.level })
    });
    Ok(context! {
        sheet, carried => serde_json::to_string(&(bag, silver))?, spare, skills, passives,
        subclasses => subclasses.collect::<Vec<_>>(),
    })
}

/// What a hero did each day.
fn activity(c: &Connection, q: &Query, name: &str) -> Result<Value> {
    let days = q.days();
    let doings = all(
        c,
        &format!(
            "SELECT (at + ?1) / ?2, sum(seconds), sum(kills), sum(exp), max(level),
                sum(json_extract(counts, '$.cast')), avg(cast_gap), avg(cast_gap_dev), {REFUSED}
             FROM log.activity WHERE hero = ?3 AND at >= ?4 GROUP BY 1 ORDER BY 1 DESC"
        ),
        params![AHEAD, DAY, name, q.since()],
        |r| {
            Ok(context! {
                day => &when(r.get::<_, i64>(0)? * DAY - AHEAD)[..10],
                seconds => r.get::<_, i64>(1)?, kills => r.get::<_, i64>(2)?,
                exp => r.get::<_, i64>(3)?, level => r.get::<_, u32>(4)?,
                casts => r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                gap => r.get::<_, Option<f64>>(6)?.map(|ms| ms as i64),
                dev => r.get::<_, Option<f64>>(7)?.map(|ms| ms as i64),
                refused => r.get::<_, i64>(8)?,
            })
        },
    )?;
    let sum = |what: &str| {
        format!(
            "SELECT (at + ?1) / ?2, {what} FROM log.activity WHERE hero = ?4 AND at >= ?3 GROUP BY 1"
        )
    };
    Ok(context! {
        doings,
        graphs => [
            over(c, "silver + bank_silver", days, Shape::Kept, &sum("max(silver + bank_silver) * 1.0"), &[&name])?,
            over(c, "kills", days, Shape::Bars, &sum("sum(kills) * 1.0"), &[&name])?,
        ],
    })
}

/// How often the server refused orders in rows of `activity`.
const REFUSED: &str = "sum(CASE WHEN counts LIKE '%\"refused%' THEN
    (SELECT sum(value) FROM json_each(counts) WHERE key LIKE 'refused%') ELSE 0 END)";

/// Where a page of rows from the newest ends, as its link says it: the time and the number.
fn before(only: &mut Only, q: &Query) {
    let at = q.get("before").split_once('-');
    if let Some((at, id)) =
        at.and_then(|(at, id)| Some((at.parse::<i64>().ok()?, id.parse().ok()?)))
    {
        only.and("at <= #", at);
        let n = only.1.len();
        only.1.push(Box::<i64>::new(id));
        only.0.push(format!("(at, id) < (?{n}, ?{})", n + 1));
    }
}

fn older(rows: &[Value], q: &Query) -> Result<Option<String>> {
    let last = rows.last().filter(|_| rows.len() == PAGE);
    last.map(|row| {
        let (at, id) = (row.get_attr("at")?, row.get_attr("id")?);
        Ok(q.with("before", format!("{at}-{id}")))
    })
    .transpose()
}

/// Only what was from one day to another, in Istanbul.
fn between(only: &mut Only, q: &Query) {
    let (from, to) = (q.get("from"), q.get("to"));
    if !from.is_empty() {
        let sql = format!("at >= unixepoch(#) * 1000 - {AHEAD}");
        only.and(&sql, from.to_string());
    }
    if !to.is_empty() {
        let sql = format!("at < unixepoch(#, '+1 day') * 1000 - {AHEAD}");
        only.and(&sql, to.to_string());
    }
}

/// What could be heard with the line `id` of the chat, ten minutes before and after it: a
/// whisper's two heroes, what was said on the same map, or all of the channel.
fn around(c: &Connection, data: &Data, id: i64) -> Result<Vec<Value>> {
    let sql = "SELECT at, hero, other, map, json_extract(detail, '$.channel')
         FROM log.event WHERE id = ? AND kind = 'chat'";
    type Line = (i64, Option<String>, Option<String>, Option<String>, String);
    let line: Option<Line> = c
        .query_row(sql, [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .optional()?;
    let Some((at, hero, other, map, channel)) = line else {
        return Ok(Vec::new());
    };
    let mut only = Only::default();
    only.0.push("kind = 'chat'".into());
    only.and("at >= #", at - 10 * 60_000);
    only.and("at <= #", at + 10 * 60_000);
    match channel.as_str() {
        "whisper" => {
            only.and("# IN (hero, other)", hero);
            only.and("# IN (hero, other)", other);
            only.0.push("other IS NOT NULL".into());
        }
        "talk" | "ghost" | "booth" => {
            only.and("map = #", map);
            let heard = "json_extract(detail, '$.channel') IN ('talk', 'ghost', 'booth')";
            only.0.push(heard.into());
        }
        _ => only.and("json_extract(detail, '$.channel') = #", channel),
    }
    let mut rows = read_events(c, data, &only, 500)?;
    rows.reverse();
    Ok(rows)
}

/// The newest events that are `only` such.
fn read_events(c: &Connection, data: &Data, only: &Only, most: usize) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT id, at, source, level, kind, account, hero, other, ip, map, x, y, detail
         FROM log.event WHERE {} ORDER BY at DESC, id DESC LIMIT {most}",
        only.sql()
    );
    all(c, &sql, params_from_iter(&only.1), |r| {
        let detail: String = r.get(12)?;
        let detail: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&detail).unwrap_or_default();
        let words = |value: &serde_json::Value| match value {
            serde_json::Value::String(text) => text.clone(),
            other => other.to_string(),
        };
        let kind: String = r.get(4)?;
        // Some have a line for each thing they can be.
        let line = match kind.as_str() {
            "moderated" => {
                let was = |key: &str| detail.get(key).map(&words);
                let what = match () {
                    _ if was("mute_minutes").is_some_and(|n| n == "0") => "unmute",
                    _ if was("mute_minutes").is_some() => "mute",
                    _ if was("banned").is_some_and(|b| b == "true") => "ban",
                    _ if was("banned").is_some() => "unban",
                    _ if was("role").is_some_and(|role| role == "moderator") => "promote",
                    _ if was("role").is_some() => "demote",
                    _ if was("logged_out").is_some() => "log_out",
                    _ if was("mailed").is_some_and(|what| what == "password") => "mail_reset",
                    _ if was("mailed").is_some() => "mail_confirm",
                    _ if was("email").is_some() => "email",
                    _ => "kick",
                };
                format!("moderated_{what}")
            }
            "hero_leaves" if detail.get("leaves").is_some_and(|at| *at == 0) => "hero_stays".into(),
            "died" if detail.contains_key("monster") => "died_to".into(),
            kind => kind.to_string(),
        };
        let shown = |key: &str, v: &serde_json::Value| match (key, v.as_f64()) {
            ("seconds", Some(n)) => hours(n as i64),
            ("leaves", Some(at)) => when(at as i64 * 1000),
            ("profession", Some(id)) => data
                .profession(id as u8)
                .map_or(words(v), |p| p.name.clone()),
            ("monster", None) => match data.monsters.get(v.as_str().unwrap_or_default()) {
                Some(monster) => monster.name.clone(),
                None => words(v),
            },
            _ => words(v),
        };
        let detail: Vec<_> = detail
            .iter()
            // The line of an order says what it was.
            .filter(|(key, _)| match line.as_str() {
                "hero_stays" => *key != "leaves",
                _ if kind == "moderated" => {
                    matches!(key.as_str(), "mute_minutes" | "target" | "why")
                }
                _ => true,
            })
            .map(|(key, v)| (key.clone(), shown(key, v)))
            .collect();
        let text = detail
            .iter()
            .find(|(key, _)| key == "text")
            .map(|(_, v)| v.clone());
        let channel = detail
            .iter()
            .find(|(key, _)| key == "channel")
            .map(|(_, v)| v.clone());
        let map: Option<String> = r.get(9)?;
        Ok(context! {
            id => r.get::<_, i64>(0)?, at => r.get::<_, i64>(1)?,
            source => r.get::<_, String>(2)?, level => r.get::<_, String>(3)?,
            kind, line, account => r.get::<_, Option<i64>>(5)?,
            hero => r.get::<_, Option<String>>(6)?, other => r.get::<_, Option<String>>(7)?,
            ip => r.get::<_, Option<String>>(8)?,
            map => map.as_deref().map(|key| map_name(data, key)),
            x => r.get::<_, Option<i32>>(10)?, y => r.get::<_, Option<i32>>(11)?,
            detail, text, channel,
        })
    })
}

/// All there is in `column` of a table of the log, which has an index that begins with it.
fn kinds(c: &Connection, table: &str, column: &str) -> Result<Vec<String>> {
    let sql = format!(
        "WITH RECURSIVE k(v) AS (SELECT min({column}) FROM log.{table}
            UNION ALL SELECT (SELECT min({column}) FROM log.{table} WHERE {column} > v) FROM k WHERE v IS NOT NULL)
         SELECT v FROM k WHERE v IS NOT NULL"
    );
    all(c, &sql, [], |r| r.get(0))
}

fn events(c: &Connection, data: &Data, q: &Query, chat: bool) -> Result<Value> {
    if let (true, Ok(id)) = (chat, q.get("around").parse()) {
        return Ok(context! { around => id, rows => around(c, data, id)? });
    }
    let mut only = Only::default();
    let (kind, level, hero) = (q.get("kind"), q.get("level"), q.get("hero"));
    let (account, ip, text, channel) = (
        q.get("account"),
        q.get("ip"),
        q.get("text"),
        q.get("channel"),
    );
    match kind {
        _ if chat => only.0.push("kind = 'chat'".into()),
        "" => only.0.push("kind <> 'chat'".into()),
        kind => only.and("kind = #", kind.to_string()),
    }
    match level {
        "" => {}
        level => only.and("level = #", level.to_string()),
    }
    if !hero.is_empty() {
        only.and("(hero = # OR other = #)", hero.to_string());
    }
    if !account.is_empty() {
        only.and("account = #", account.parse::<i64>().unwrap_or(0));
    }
    if !ip.is_empty() {
        only.and("ip = #", ip.to_string());
    }
    if !channel.is_empty() {
        only.and("json_extract(detail, '$.channel') = #", channel.to_string());
    }
    if !text.is_empty() {
        let inside = if chat {
            "json_extract(detail, '$.text')"
        } else {
            "detail"
        };
        only.and(&format!("instr(fold({inside}), fold(#))"), text.to_string());
    }
    between(&mut only, q);
    before(&mut only, q);
    let rows = read_events(c, data, &only, PAGE)?;
    let kinds = match chat {
        true => Vec::new(),
        false => kinds(c, "event", "kind")?,
    };
    Ok(context! {
        kind, level, hero, account, ip, text, channel, kinds,
        from => q.get("from"), to => q.get("to"),
        older => older(&rows, q)?, rows,
    })
}

fn read_ledger(c: &Connection, data: &Data, only: &Only, most: usize) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT id, at, account, hero, cause, other, what, amount, balance, item, plus, bless, bound
         FROM log.ledger WHERE {} ORDER BY at DESC, id DESC LIMIT {most}",
        only.sql()
    );
    all(c, &sql, params_from_iter(&only.1), |r| {
        let amount: i64 = r.get(7)?;
        let id: Option<u32> = r.get(9)?;
        let of = id
            .map(|id| -> rusqlite::Result<_> {
                let stack = Stack {
                    plus: r.get(10)?,
                    bless: r.get(11)?,
                    bound: r.get(12)?,
                    ..Stack::new(id, 1)
                };
                Ok(item(data, stack))
            })
            .transpose()?;
        Ok(context! {
            id => r.get::<_, i64>(0)?, at => r.get::<_, i64>(1)?, account => r.get::<_, i64>(2)?,
            hero => r.get::<_, String>(3)?, cause => r.get::<_, String>(4)?,
            other => r.get::<_, Option<String>>(5)?, what => r.get::<_, String>(6)?,
            amount, balance => r.get::<_, Option<i64>>(8)?, item => of,
        })
    })
}

fn ledger(c: &Connection, data: &Data, q: &Query) -> Result<Value> {
    let mut only = Only::default();
    let (hero, cause, what, named) = (q.get("hero"), q.get("cause"), q.get("what"), q.get("item"));
    if !hero.is_empty() {
        only.and("hero = #", hero.to_string());
    }
    if !cause.is_empty() {
        only.and("cause = #", cause.to_string());
    }
    if !what.is_empty() {
        only.and("what = #", what.to_string());
    }
    if !named.is_empty() {
        let needle = store::fold(named);
        let items = data
            .all_items()
            .filter(|i| store::fold(&i.name).contains(&needle));
        let ids: Vec<_> = items.map(|i| i.id.to_string()).collect();
        only.0.push(format!("item IN ({})", ids.join(",")));
    }
    between(&mut only, q);
    before(&mut only, q);
    let rows = read_ledger(c, data, &only, PAGE)?;
    let causes = all(
        c,
        "SELECT DISTINCT cause FROM log.ledger WHERE at >= ? ORDER BY 1",
        [now() - 7 * DAY],
        |r| r.get::<_, String>(0),
    )?;
    Ok(context! {
        hero, cause, what, item => named, causes, from => q.get("from"), to => q.get("to"),
        older => older(&rows, q)?, rows,
    })
}

fn economy(c: &Connection, q: &Query) -> Result<Value> {
    let silver = "what IN ('silver', 'bank_silver')";
    // What only goes from hand to hand or into the bank comes to nothing.
    let causes = all(
        c,
        &format!(
            "SELECT cause, count(*), sum(max(amount, 0)), sum(min(amount, 0)), sum(amount)
             FROM log.ledger WHERE at >= ? AND {silver} GROUP BY cause ORDER BY abs(sum(amount)) DESC"
        ),
        [q.since()],
        |r| {
            Ok(context! {
                cause => r.get::<_, String>(0)?, times => r.get::<_, i64>(1)?,
                gained => r.get::<_, i64>(2)?, lost => r.get::<_, i64>(3)?, net => r.get::<_, i64>(4)?,
            })
        },
    )?;
    let mut total = 0;
    let mut richest = Vec::new();
    for (id, email, carried, bank) in all(
        c,
        "SELECT a.id, a.email, (SELECT sum(silver) FROM hero WHERE account = a.id), a.bank FROM account a",
        [],
        |r| {
            let carried: Option<i64> = r.get(2)?;
            let bank: Option<Vec<u8>> = r.get(3)?;
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                carried.unwrap_or(0),
                bank,
            ))
        },
    )? {
        let bank = bank.map(|bytes| store::bank(&bytes)).transpose()?;
        let bank = bank.map_or(0, |bank| bank.silver as i64);
        total += carried + bank;
        richest.push((carried + bank, id, email, carried, bank));
    }
    richest.sort_by_key(|r| std::cmp::Reverse(r.0));
    let richest: Vec<_> = (richest.into_iter().take(20))
        .filter(|r| r.0 > 0)
        .map(|(all, id, email, carried, bank)| context! { id, email, carried, bank, all })
        .collect();
    let each = |of: &str| {
        format!(
            "SELECT (at + ?1) / ?2, sum({of}) * 1.0 FROM log.ledger WHERE at >= ?3 AND {silver} GROUP BY 1"
        )
    };
    let days = q.days();
    Ok(context! {
        causes, richest, total,
        graphs => [
            over(c, "silver", days, Shape::Bars, &each("amount"), &[])?,
            over(c, "shop_buy", days, Shape::Bars, &each("CASE cause WHEN 'shop_buy' THEN -amount ELSE 0 END"), &[])?,
        ],
    })
}

fn play(c: &Connection, q: &Query) -> Result<Value> {
    let (days, since) = (q.days(), q.since());
    let by = q.get("by");
    // A person's casts vary.
    let order = match by {
        "kills" => "kills * 1.0 / seconds DESC",
        "exp" => "exp * 1.0 / seconds DESC",
        "even" => "uneven IS NULL, uneven",
        "refused" => "refused DESC",
        _ => "seconds DESC",
    };
    let sql = format!(
        "SELECT hero, max(account), sum(seconds) AS seconds, max(level), sum(kills) AS kills,
            sum(exp) AS exp, avg(cast_gap), avg(cast_gap_dev * 1.0 / max(cast_gap, 1)) AS uneven,
            {REFUSED} AS refused
         FROM log.activity WHERE at >= ? GROUP BY hero HAVING sum(seconds) >= 3600
         ORDER BY {order} LIMIT {PAGE}"
    );
    let rows = all(c, &sql, [since], |r| {
        let seconds: i64 = r.get(2)?;
        let an_hour = |n: i64| n * 3600 / seconds;
        Ok(context! {
            hero => r.get::<_, String>(0)?, account => r.get::<_, i64>(1)?,
            a_day => seconds / days, level => r.get::<_, u32>(3)?,
            kills => an_hour(r.get(4)?), exp => an_hour(r.get(5)?),
            gap => r.get::<_, Option<f64>>(6)?.map(|ms| ms as i64),
            uneven => r.get::<_, Option<f64>>(7)?.map(|part| (part * 100.0).round() as i64),
            refused => r.get::<_, i64>(8)?,
        })
    })?;
    let orders: Vec<_> = ["hours", "kills", "exp", "even", "refused"]
        .map(|key| {
            let open = by == key || by.is_empty() && key == "hours";
            context! { key, link => q.with("by", key), open }
        })
        .into();
    let shared = all(
        c,
        "SELECT ip, count(DISTINCT account), group_concat(DISTINCT hero), max(began) FROM log.play
         WHERE began >= ? AND ip IS NOT NULL GROUP BY ip HAVING count(DISTINCT account) > 1
         ORDER BY 2 DESC, 4 DESC LIMIT 30",
        [since],
        |r| {
            let heroes: String = r.get(2)?;
            Ok(context! {
                ip => r.get::<_, String>(0)?, accounts => r.get::<_, i64>(1)?,
                heroes => heroes.split(',').collect::<Vec<_>>(), at => r.get::<_, i64>(3)?,
            })
        },
    )?;
    Ok(context! { rows, orders, shared })
}

/// What the page of the machine's health draws.
const MEASURES: [&str; 14] = [
    "server.busy_percent",
    "server.step_ms",
    "server.step_ms_most",
    "server.messages",
    "server.connections",
    "server.connections_turned_away",
    "server.memory_mb",
    "server.monsters",
    "server.ground_items",
    "server.booths",
    "web.requests",
    "web.answer_ms",
    "web.answer_ms_most",
    "log.mb",
];

fn health(c: &Connection, q: &Query) -> Result<Value> {
    let (days, since) = (q.days(), q.since());
    let graphs: Vec<_> = (MEASURES.iter())
        .map(|name| measured(c, name, days))
        .collect::<Result<_>>()?;
    let graphs = graphs.into_iter();
    let known = graphs.filter(|g| g.get_attr("empty").is_ok_and(|empty| !empty.is_true()));
    let faults = all(
        c,
        "SELECT level, kind, source, CAST(coalesce(json_extract(detail, '$.what'), '') AS TEXT),
            substr(coalesce(json_extract(detail, '$.error'), json_extract(detail, '$.why'), ''), 1, 300) AS why,
            count(*), count(DISTINCT coalesce(account, ip)), max(at)
         FROM log.event WHERE level <> 'info' AND at >= ?1 OR kind = 'client_fault' AND at >= ?1
         GROUP BY 1, 2, 3, 4, 5 ORDER BY level = 'error' DESC, 6 DESC LIMIT 50",
        [since],
        |r| {
            Ok(context! {
                level => r.get::<_, String>(0)?, kind => r.get::<_, String>(1)?,
                source => r.get::<_, String>(2)?,
                what => r.get::<_, String>(3)?, why => r.get::<_, String>(4)?,
                times => r.get::<_, i64>(5)?, players => r.get::<_, i64>(6)?, at => r.get::<_, i64>(7)?,
            })
        },
    )?;
    Ok(context! {
        faults,
        graphs => known.collect::<Vec<_>>(),
        lost => one(c, "SELECT CAST(sum(value) AS INTEGER) FROM log.sample WHERE name = 'log.lost' AND at >= ?", [since])?,
    })
}

/// Does what `get` tells of a form's fields to the account `target` for the game master `by`, or
/// says why not: the key of a line of the website. `mail` sends an address the link to a page.
/// The game hears of it within five seconds.
pub fn act<'a>(
    c: &Connection,
    by: i64,
    ip: Option<IpAddr>,
    target: i64,
    get: impl Fn(&str) -> &'a str,
    mail: impl Fn(&str, &str) -> Result<bool>,
) -> Result<Result<&'static str, &'static str>> {
    let sql = "SELECT role, email, muted_until, remind_at = 0 FROM account WHERE id = ?";
    let found = c.query_row(sql, [target], |r| {
        let role = Role::from_number(r.get(0)?).unwrap_or_default();
        Ok((role, r.get(1)?, r.get::<_, i64>(2)?, r.get(3)?))
    });
    let Some((role, email, muted, confirmed)): Option<(_, String, _, bool)> = found.optional()?
    else {
        return Ok(Err("admin_refused"));
    };
    // As in the game: nobody does this to one of their own rank.
    if role.commands() {
        return Ok(Err("admin_team"));
    }
    let set = |to: Role| -> Result<bool> {
        let sql = "UPDATE account SET role = ? WHERE id = ? AND role = ?";
        Ok(c.execute(sql, params![to.number(), target, role.number()])? > 0)
    };
    let mute = |until: i64| -> Result<bool> {
        let sql = "UPDATE account SET muted_until = ? WHERE id = ?";
        Ok(c.execute(sql, params![until, target])? > 0)
    };
    let event = log::info("moderated")
        .account(by)
        .ip(ip)
        .with("target", target);
    let what = get("do");
    let (done, event) = match what {
        "email" => {
            let new = get("email").trim();
            if !crate::valid_email(new) {
                return Ok(Err("bad_email"));
            }
            if new == email || !store::give_email(c, target, new)? {
                return Ok(Err("email_taken"));
            }
            // The address is changed even if no link may go to it, as to a banned one's.
            mail(new, "/confirm-email")?;
            (true, event.with("email", "changed"))
        }
        "mute" => {
            let Some(minutes) = get("minutes")
                .parse()
                .ok()
                .filter(|m| (1..=net::MUTE_MINUTES).contains(m))
            else {
                return Ok(Err("admin_refused"));
            };
            let until = now() + i64::from(minutes) * 60_000;
            (mute(until)?, event.with("mute_minutes", minutes))
        }
        "unmute" if muted > now() => (mute(0)?, event.with("mute_minutes", 0)),
        "ban" if role != Role::Banned => (set(Role::Banned)?, event.with("banned", true)),
        "unban" if role == Role::Banned => (set(Role::Player)?, event.with("banned", false)),
        "promote" if !role.moderates() && role != Role::Banned => {
            let to = Role::Moderator;
            (set(to)?, event.with("role", to.key()))
        }
        "demote" if role == Role::Moderator => {
            let to = Role::Player;
            (set(to)?, event.with("role", to.key()))
        }
        "/reset-password" => (mail(&email, what)?, event.with("mailed", "password")),
        "/confirm-email" if !confirmed => {
            (mail(&email, what)?, event.with("mailed", "confirmation"))
        }
        "log_out" => {
            store::end_other_sessions(c, target, "")?;
            (true, event.with("logged_out", true))
        }
        _ => (false, event),
    };
    if !done {
        return Ok(Err("admin_refused"));
    }
    let sql = "SELECT name FROM hero WHERE account = ? ORDER BY level DESC, name LIMIT 1";
    let name: Option<String> = c.query_row(sql, [target], |r| r.get(0)).optional()?;
    let event = match name {
        Some(name) => event.other(&name),
        None => event,
    };
    let why: String = get("why").trim().chars().take(300).collect();
    match why.is_empty() {
        true => event,
        false => event.with("why", why),
    }
    .send();
    // The page that follows shows it.
    log::flush();
    Ok(Ok("admin_done"))
}
