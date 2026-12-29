//! The contact list (`CDlgFriendList`, 0-2002): a hero's friends, kept in a file as the
//! blacklist is, then the others lately whispered with.

use super::pm::{PmUi, Removing, STATUS_GEM};
use super::*;
use std::path::PathBuf;

pub(super) const LIST_KEY: &str = "0-2002";
pub(super) const LIST_SIZE: Vec2 = Vec2::new(214.0, 388.0);
const CLOSE_AT: Vec2 = Vec2::new(LIST_SIZE.x - 29.0, 9.0);
pub(super) const INNER_AT: Vec2 = Vec2::new(13.0, 34.0);
pub(super) const INNER_SIZE: Vec2 = Vec2::new(188.0, 302.0);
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
    /// Typed, and a friend once the server says that there is such a hero.
    wanted: Option<String>,
    asked: f64,
    file: Option<PathBuf>,
}

enum Row {
    Heading(String),
    /// A member of the hero's guild.
    Mate(usize),
    Friend(usize),
    Talked(usize),
}

impl Friends {
    pub fn new() -> Self {
        Self {
            all: Vec::new(),
            input: TextInput::new(NAME_LIMIT),
            scroll: 0,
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
        bar::write(file, body);
    }

    pub fn has(&self, name: &str) -> bool {
        self.all.iter().any(|f| f.name.eq_ignore_ascii_case(name))
    }

    pub fn remove(&mut self, name: &str) {
        self.all.retain(|f| f.name != name);
        self.save();
    }

    /// Those on first, then by name.
    fn sort(&mut self) {
        self.all
            .sort_by_key(|f| (f.online != Some(true), f.name.to_lowercase()));
    }
}

impl PmUi {
    fn contact_rows(&self, me: &str) -> Vec<Row> {
        let mut rows = Vec::new();
        if let Some(guild) = &self.guild {
            rows.push(Row::Heading(guild.name.clone()));
            let mates = (0..guild.members.len()).filter(|&i| guild.members[i].name != me);
            let mut mates: Vec<usize> = mates.collect();
            mates.sort_by_key(|&i| !guild.members[i].online);
            rows.extend(mates.into_iter().map(Row::Mate));
        }
        if !self.friends.all.is_empty() {
            rows.push(Row::Heading(data::text("pm_friends").into()));
            rows.extend((0..self.friends.all.len()).map(Row::Friend));
        }
        let talked: Vec<Row> = self
            .dock_indices()
            .into_iter()
            .filter(|&i| !self.friends.has(&self.sessions[i].name))
            .map(Row::Talked)
            .collect();
        if !talked.is_empty() {
            rows.push(Row::Heading(data::text("pm_recent").into()));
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
            if d.known {
                friends.input.clear();
                self.befriend(d.name.clone(), Some(d.online), d.level, d.body, d.face);
            } else {
                let line = net::Line::new("whisper_unknown");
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
            self.refuse(key);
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

    /// Asks the server for the hero typed.
    pub(super) fn add_typed_friend(&mut self) {
        let name = self.pm.friends.input.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        if name.eq_ignore_ascii_case(&self.me) {
            self.refuse("friend_self");
        } else if self.pm.friends.has(&name) {
            self.refuse("friend_exists");
        } else {
            self.pm.friends.wanted = Some(name.clone());
            self.pm.detail_queries.push(name);
        }
    }

    pub(super) fn friends_activate(&mut self, key: &str) -> bool {
        if key == "2002-add" {
            self.add_typed_friend();
        } else if let Some(i) = index::<usize>(key, "mate-out ") {
            let mate = self.pm.guild.as_ref().and_then(|g| g.members.get(i));
            self.pm.removing = mate.map(|m| Removing::Member(m.name.clone()));
        } else if let Some(i) = index::<usize>(key, "mate ") {
            if let Some(m) = self.pm.guild.as_ref().and_then(|g| g.members.get(i)) {
                let (name, level, body, face) = (m.name.clone(), m.level, m.body, m.face);
                let top = self.open_whisper(&name, Some(level));
                let s = &mut self.pm.sessions[top];
                (s.body, s.face) = (body, face);
                self.chat_focus = ChatFocus::Whisper(top);
            }
        } else if let Some(i) = index::<usize>(key, "friend-out ") {
            let friend = self.pm.friends.all.get(i).map(|f| f.name.clone());
            self.pm.removing = friend.map(Removing::Friend);
        } else if let Some(i) = index::<usize>(key, "friend-in ") {
            if let Some(s) = self.pm.sessions.get(i) {
                let (name, level) = (s.name.clone(), s.level.unwrap_or(0));
                self.befriend(name, s.online, level, s.body, s.face);
            }
        } else if let Some(i) = index::<usize>(key, "friend ") {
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

    pub(super) fn contact_list(&mut self, pen: &mut Pen) {
        if !self.pm.list_open {
            return;
        }
        let Some(home) = self.at(LIST_KEY) else {
            return;
        };
        let prev = pen.f.set_snap_origin(home);
        let title = data::text("pm_contacts");
        self.titled_panel(pen, LIST_KEY, (home, LIST_SIZE), title, false);
        self.close_button(pen, "2002-2334", home + CLOSE_AT);
        let inner = home + INNER_AT;
        pen.inset(inner, INNER_SIZE);

        let rows = self.pm.contact_rows(&self.me);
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
            self.contact_row(pen, row, at);
        }

        let field = home + FIELD_AT;
        pen.inset(field, FIELD_SIZE);
        self.touch("2002-name", field, FIELD_SIZE, false);
        let focused = self.chat_focus == ChatFocus::Friend;
        let input = &self.pm.friends.input;
        self.type_field(pen, (field, FIELD_SIZE), true, input, focused);
        if input.text.is_empty() && !focused {
            let at = field + Vec2::new(4.0, ((FIELD_SIZE.y - PX) / 2.0).floor());
            pen.text(&self.font, data::text("pm_name"), at, PX, subclass::GREY);
        }
        let place = (home + ADD_AT, ADD_SIZE);
        let word = data::text("pm_add");
        self.word_button(pen, "2002-add", place, word, Look::Up);
        pen.f.restore_snap_origin(prev);
    }

    fn contact_row(&mut self, pen: &mut Pen, row: &Row, at: Vec2) {
        let now = self.clock;
        let (key, mark, sign, name, online, level, face, unread) = match *row {
            Row::Heading(ref words) => {
                let at = at + Vec2::new(5.0, 5.0);
                pen.text(&self.font, words, at, PX, arena::GOLD);
                return;
            }
            Row::Mate(i) => {
                let guild = self.pm.guild.as_ref().unwrap();
                let m = &guild.members[i];
                let unread = (self.pm.with(&m.name)).is_some_and(|i| self.pm.sessions[i].unread);
                (
                    format!("mate {i}"),
                    format!("mate-out {i}"),
                    if guild.members[0].name == self.me {
                        "×"
                    } else {
                        ""
                    },
                    m.name.clone(),
                    Some(m.online),
                    m.level,
                    profile::face(m.body, m.face),
                    unread,
                )
            }
            Row::Friend(i) => {
                let p = &self.pm.friends.all[i];
                let unread = (self.pm.with(&p.name)).is_some_and(|i| self.pm.sessions[i].unread);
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
        let mark_at = at + Vec2::new(ROW.x - MARK.x, 2.0);
        let on_mark = self.over(mark_at, MARK);
        if self.over(at, ROW) {
            pen.fill(at, ROW, [0.16, 0.28, 0.38, 0.65]);
        }
        let away = online != Some(true);
        let dim = if away { 0.55 } else { 1.0 };
        if pen.gfx.has(&face) {
            let face_at = at + Vec2::new(4.0, 2.0);
            let tint = [dim, dim, dim, 1.0];
            pen.f
                .quad(&face, face_at, Vec2::splat(FACE), kit::WHOLE, tint);
        }
        if let Some(online) = online {
            let gem = if online { "gem_online" } else { "gem_offline" };
            let size = Vec2::splat(STATUS_GEM * 0.75);
            Self::art(pen, gem, at, size);
        }
        let color = if unread && ((now / 300.0) as u64).is_multiple_of(2) {
            arena::GOLD
        } else {
            [dim, dim, dim, 1.0]
        };
        let level = if level > 0 {
            level.to_string()
        } else {
            String::new()
        };
        let right = ROW.x - MARK.x - 4.0;
        let wide = self.font.width(&level, PX);
        let name_at = at + Vec2::new(32.0, 6.0);
        self.fitted(pen, &name, name_at, right - wide - 38.0, PX, color);
        let level_at = at + Vec2::new(right - wide, 6.0);
        pen.text(&self.font, &level, level_at, PX, color);
        self.touch(key, at, ROW, true);
        let color = if on_mark { WHITE } else { kit::BRASS };
        let sign_at = mark_at + Vec2::new((MARK.x - self.font.width(sign, 16.0)) / 2.0, 2.0);
        pen.text(&self.font, sign, sign_at, 16.0, color);
        if !sign.is_empty() {
            self.touch(mark, mark_at, MARK, true);
        }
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
            known: online,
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

        ui.pm.friends.input.set("alice");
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
        ui.remove_asked();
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
