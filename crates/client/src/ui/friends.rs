//! The contact list (`CDlgFriendList`, 0-2002): a hero's friends, kept in a file as the
//! blacklist is, then the others lately whispered with.

use super::pm::{PmUi, STATUS_GEM};
use super::*;
use std::path::PathBuf;

pub(super) const LIST_KEY: &str = "0-2002";
pub(super) const LIST_SIZE: Vec2 = Vec2::new(214.0, 388.0);
const CLOSE_AT: Vec2 = Vec2::new(LIST_SIZE.x - 29.0, 9.0);
const INNER_AT: Vec2 = Vec2::new(13.0, 34.0);
const INNER_SIZE: Vec2 = Vec2::new(188.0, 302.0);
const ROW: Vec2 = Vec2::new(184.0, 26.0);
const HEADING_H: f32 = 22.0;
const FACE: f32 = 22.0;
/// The mark at a row's right end that takes a friend out or in.
const MARK: Vec2 = Vec2::new(20.0, 22.0);
const FIELD_AT: Vec2 = Vec2::new(13.0, 346.0);
const FIELD_SIZE: Vec2 = Vec2::new(120.0, 22.0);
const ADD_AT: Vec2 = Vec2::new(139.0, 346.0);
const ADD_SIZE: Vec2 = Vec2::new(62.0, 22.0);

const MAX: usize = 50;
const NAME_LIMIT: usize = 15;
/// How often the server is asked who is on.
const ASK_MS: f64 = 10_000.0;

pub(crate) struct Friend {
    pub name: String,
    /// Not known until the server answers.
    pub online: Option<bool>,
    level: u32,
    body: u32,
    face: u16,
}

pub(crate) struct Friends {
    pub all: Vec<Friend>,
    pub input: TextInput,
    pub scroll: usize,
    pub rect: Option<(Vec2, Vec2)>,
    /// Typed, and a friend once the server says that hero is on.
    wanted: Option<String>,
    asked: f64,
    file: Option<PathBuf>,
}

enum Row {
    Heading(&'static str),
    Friend(usize),
    Talked(usize),
}

impl Friends {
    pub fn new() -> Self {
        Self {
            all: Vec::new(),
            input: TextInput::new(NAME_LIMIT),
            scroll: 0,
            rect: None,
            wanted: None,
            asked: -ASK_MS,
            file: None,
        }
    }

    pub fn keep_in(&mut self, file: PathBuf) {
        self.all = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let name = parts.next().filter(|n| !n.is_empty())?.to_string();
                let mut number = || parts.next().and_then(|n| n.parse::<u32>().ok());
                Some(Friend {
                    name,
                    online: None,
                    level: number().unwrap_or(0),
                    body: number().unwrap_or(3),
                    face: number().unwrap_or(0) as u16,
                })
            })
            .take(MAX)
            .collect();
        self.file = Some(file);
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let body: String = self
            .all
            .iter()
            .map(|f| format!("{}\t{}\t{}\t{}\n", f.name, f.level, f.body, f.face))
            .collect();
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(file, body));
        if let Err(e) = written {
            eprintln!("saving friends to {}: {e}", file.display());
        }
    }

    pub fn has(&self, name: &str) -> bool {
        self.all.iter().any(|f| f.name.eq_ignore_ascii_case(name))
    }

    /// Those on first, then by name.
    fn sort(&mut self) {
        self.all
            .sort_by_key(|f| (f.online != Some(true), f.name.to_lowercase()));
    }
}

impl PmUi {
    fn contact_rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        if !self.friends.all.is_empty() {
            rows.push(Row::Heading("pm_friends"));
            rows.extend((0..self.friends.all.len()).map(Row::Friend));
        }
        let talked: Vec<Row> = self
            .dock_indices()
            .into_iter()
            .filter(|&i| !self.friends.has(&self.sessions[i].name))
            .map(Row::Talked)
            .collect();
        if !talked.is_empty() {
            rows.push(Row::Heading("pm_recent"));
            rows.extend(talked);
        }
        rows
    }
}

impl Ui {
    /// Asks now and then who of the friends is on.
    pub(super) fn ask_friends(&mut self, now: f64) {
        if now - self.pm.friends.asked < ASK_MS {
            return;
        }
        self.pm.friends.asked = now;
        let names = self.pm.friends.all.iter().map(|f| f.name.clone());
        self.pm.detail_queries.extend(names);
    }

    pub(super) fn friend_details(&mut self, d: &net::WhisperDetails) {
        let friends = &mut self.pm.friends;
        if friends
            .wanted
            .as_ref()
            .is_some_and(|n| n.eq_ignore_ascii_case(&d.name))
        {
            friends.wanted = None;
            if d.online {
                friends.input.clear();
                self.befriend(d.name.clone(), Some(true), d.level, d.body, d.face);
            } else {
                let line = net::Line::new("whisper_offline");
                self.notice(line.with(net::Arg::Name(d.name.clone())));
            }
            return;
        }
        let Some(f) = friends
            .all
            .iter_mut()
            .find(|f| f.name.eq_ignore_ascii_case(&d.name))
        else {
            return;
        };
        let was = f.online.replace(d.online);
        if d.online {
            let new = (d.level, d.body, d.face);
            let changed = (f.level, f.body, f.face) != new;
            (f.level, f.body, f.face) = new;
            f.name.clone_from(&d.name);
            if changed {
                friends.save();
            }
        }
        if was != Some(d.online) {
            friends.sort();
        }
        if was == Some(false) && d.online {
            let line = net::Line::new("friend_online");
            self.notice(line.with(net::Arg::Name(d.name.clone())));
        }
    }

    fn befriend(&mut self, name: String, online: Option<bool>, level: u32, body: u32, face: u16) {
        let refused = if name.eq_ignore_ascii_case(&self.me) {
            Some("friend_self")
        } else if self.pm.friends.has(&name) {
            Some("friend_exists")
        } else if self.pm.friends.all.len() >= MAX {
            Some("friend_full")
        } else {
            None
        };
        if let Some(key) = refused {
            self.notice(key);
            return;
        }
        let friends = &mut self.pm.friends;
        friends.all.push(Friend {
            name,
            online,
            level,
            body,
            face,
        });
        friends.sort();
        friends.save();
    }

    /// Asks the server for the hero typed: only one who is on can be told from a wrong name.
    pub(super) fn add_typed_friend(&mut self) {
        let name = self.pm.friends.input.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        if name.eq_ignore_ascii_case(&self.me) {
            self.notice("friend_self");
        } else if self.pm.friends.has(&name) {
            self.notice("friend_exists");
        } else {
            self.pm.friends.wanted = Some(name.clone());
            self.pm.detail_queries.push(name);
        }
    }

    pub(super) fn friends_activate(&mut self, key: &str) -> bool {
        let index = |prefix: &str| key.strip_prefix(prefix)?.parse::<usize>().ok();
        if key == "2002-add" {
            self.add_typed_friend();
        } else if let Some(i) = index("friend-out ") {
            if i < self.pm.friends.all.len() {
                self.pm.friends.all.remove(i);
                self.pm.friends.save();
            }
        } else if let Some(i) = index("friend-in ") {
            if let Some(s) = self.pm.sessions.get(i) {
                let (name, level) = (s.name.clone(), s.level.unwrap_or(0));
                self.befriend(name, s.online, level, s.body, s.face);
            }
        } else if let Some(i) = index("friend ") {
            if let Some(f) = self.pm.friends.all.get(i) {
                let (name, body, face) = (f.name.clone(), f.body, f.face);
                let level = (f.level > 0).then_some(f.level);
                let top = self.open_whisper(&name, level);
                let s = &mut self.pm.sessions[top];
                (s.body, s.face) = (body, face);
                self.chat_focus = ChatFocus::Whisper(top);
            }
        } else {
            return false;
        }
        true
    }

    pub(super) fn contact_list(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        self.pm.friends.rect = None;
        if !self.pm.list_open {
            return;
        }
        let Some(home) = self.at(LIST_KEY) else {
            return;
        };
        let prev = f.set_snap_origin(home);
        let title = data::text("pm_contacts");
        self.titled_panel(gfx, f, LIST_KEY, (home, LIST_SIZE), title, false, dpi);
        self.close_button(gfx, f, "2002-2334", home + CLOSE_AT);
        let inner = home + INNER_AT;
        kit::inset(gfx, f, inner, INNER_SIZE);
        self.pm.friends.rect = Some((inner, INNER_SIZE));

        let rows = self.pm.contact_rows();
        let tall = |r: &Row| match r {
            Row::Heading(_) => HEADING_H,
            _ => ROW.y,
        };
        // The last row may stand at the bottom, no further up.
        let mut left = INNER_SIZE.y - 4.0;
        let fit = rows
            .iter()
            .rev()
            .take_while(|r| {
                left -= tall(r);
                left >= 0.0
            })
            .count();
        self.pm.friends.scroll = self.pm.friends.scroll.min(rows.len() - fit);
        let mut y = 2.0;
        for row in &rows[self.pm.friends.scroll..] {
            if y + tall(row) > INNER_SIZE.y - 2.0 {
                break;
            }
            let at = inner + Vec2::new(2.0, y);
            y += tall(row);
            self.contact_row(gfx, f, row, at, dpi, now);
        }

        let field = home + FIELD_AT;
        kit::inset(gfx, f, field, FIELD_SIZE);
        self.hot
            .push(("2002-name".into(), field, FIELD_SIZE, false));
        let input = self.pm.friends.input.clone();
        let focused = self.chat_focus == ChatFocus::Friend;
        self.draw_single_input(gfx, f, field, FIELD_SIZE, &input, focused, dpi, now);
        let place = (home + ADD_AT, ADD_SIZE);
        let word = data::text("pm_add");
        self.word_button(gfx, f, "2002-add", place, word, Look::Up, dpi);
        f.restore_snap_origin(prev);
    }

    fn contact_row(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        row: &Row,
        at: Vec2,
        dpi: f32,
        now: f64,
    ) {
        let (key, mark, sign, name, online, level, face, unread) = match *row {
            Row::Heading(key) => {
                let at = at + Vec2::new(5.0, 5.0);
                self.font
                    .draw(gfx, f, data::text(key), at, PX, arena::GOLD, dpi);
                return;
            }
            Row::Friend(i) => {
                let p = &self.pm.friends.all[i];
                let unread = self
                    .pm
                    .sessions
                    .iter()
                    .any(|s| s.unread && s.name.eq_ignore_ascii_case(&p.name));
                (
                    format!("friend {i}"),
                    format!("friend-out {i}"),
                    "×",
                    p.name.clone(),
                    p.online,
                    p.level,
                    profile::face(p.body, p.face),
                    unread,
                )
            }
            Row::Talked(i) => {
                let s = &self.pm.sessions[i];
                (
                    format!("pm-list {i}"),
                    format!("friend-in {i}"),
                    "+",
                    s.name.clone(),
                    s.online,
                    s.level.unwrap_or(0),
                    profile::face(s.body, s.face),
                    s.unread,
                )
            }
        };
        let over = self.hit(self.mouse).map(str::to_owned);
        let on_mark = over.as_deref() == Some(mark.as_str());
        if on_mark || over.as_deref() == Some(key.as_str()) {
            kit::fill(gfx, f, at, ROW, [0.16, 0.28, 0.38, 0.65]);
        }
        let away = online != Some(true);
        let dim = if away { 0.55 } else { 1.0 };
        if gfx.texture_size(&face).is_some() {
            let tint = [dim, dim, dim, 1.0];
            let size = Vec2::splat(FACE);
            f.quad(
                &face,
                at + Vec2::new(4.0, 2.0),
                size,
                [0.0, 0.0, 1.0, 1.0],
                tint,
            );
        }
        if let Some(online) = online {
            let gem = if online { "gem_online" } else { "gem_offline" };
            let size = Vec2::splat(STATUS_GEM * 0.75);
            Self::art(gfx, f, gem, at + Vec2::new(0.0, 0.0), size);
        }
        let color = if unread && ((now / 300.0) as u64).is_multiple_of(2) {
            arena::GOLD
        } else {
            [dim, dim, dim, 1.0]
        };
        let y = 6.0;
        let level = if level > 0 {
            level.to_string()
        } else {
            String::new()
        };
        let right = ROW.x - MARK.x - 4.0;
        let wide = self.font.width(&level, PX);
        let px = self.font.fit(&name, right - wide - 38.0, PX);
        self.font
            .draw(gfx, f, &name, at + Vec2::new(32.0, y), px, color, dpi);
        self.font.draw(
            gfx,
            f,
            &level,
            at + Vec2::new(right - wide, y),
            PX,
            color,
            dpi,
        );
        self.hot.push((key, at, ROW, true));
        let place = at + Vec2::new(ROW.x - MARK.x, 2.0);
        let color = if on_mark { WHITE } else { kit::BRASS };
        let sign_at = place + Vec2::new((MARK.x - self.font.width(sign, 16.0)) / 2.0, 2.0);
        self.font.draw(gfx, f, sign, sign_at, 16.0, color, dpi);
        self.hot.push((mark, place, MARK, true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_is_a_friend_once_seen_online() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.me = "Hero".into();
        let details = |name: &str, online| net::WhisperDetails {
            id: 7,
            name: name.into(),
            online,
            level: 90,
            body: 1,
            face: 201,
            donated: 0,
            nobility_rank: 0,
        };
        let said = |ui: &Ui| ui.chat_messages.last().map(|m| m.body.clone());
        ui.pm.friends.input.insert("nobody");
        ui.add_typed_friend();
        assert_eq!(ui.pm.detail_queries, ["nobody"]);
        ui.apply_whisper_details(details("nobody", false));
        assert!(ui.pm.friends.all.is_empty() && said(ui).is_some());

        ui.pm.friends.input.clear();
        ui.pm.friends.input.insert("alice");
        ui.add_typed_friend();
        ui.apply_whisper_details(details("Alice", true));
        assert_eq!(ui.pm.friends.all[0].name, "Alice");
        assert!(ui.pm.friends.input.text.is_empty());

        ui.apply_whisper_details(details("Alice", false));
        let before = ui.chat_messages.len();
        ui.apply_whisper_details(details("Alice", true));
        ui.apply_whisper_details(details("Alice", true));
        assert_eq!(ui.chat_messages.len(), before + 1);

        assert!(ui.friends_activate("friend-out 0"));
        assert!(ui.pm.friends.all.is_empty());
    }

    #[test]
    fn friends_are_kept() {
        let file = std::env::temp_dir().join(format!("fetih-friends-{}", std::process::id()));
        std::fs::write(&file, "Alice\t90\t1\t201\nBob\n\n").unwrap();
        let mut friends = Friends::new();
        friends.keep_in(file.clone());
        friends.all.remove(1);
        friends.save();
        let kept = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(kept, "Alice\t90\t1\t201\n");
    }
}
