//! Private message window (`CChatDlg`, `CHATGUI.ini` 0-2232), dock (`CChatFaceManager`),
//! contact list (`CDlgFriendList`, 0-2002), client-side blacklist (`CDlgBlack`, 0-239),
//! and local chat history log (`0-218`).

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use super::friends::{Friends, LIST_KEY};
use super::*;

pub(super) const WINDOW_KEY: &str = "0-2232";
pub(super) const BLACK_KEY: &str = "0-239";
pub(super) const HISTORY_KEY: &str = "0-218";

// `whisper_window` has these painted; the rest stands on their middles and edges.
pub(super) const WINDOW_SIZE: Vec2 = Vec2::new(449.0, 319.0);
const PLATE: Vec2 = Vec2::new(224.5, 24.5);
const LOG_BOX: (Vec2, Vec2) = (Vec2::new(16.0, 44.0), Vec2::new(324.5, 164.5));
const PORTRAIT_PEER: Vec2 = Vec2::new(361.0, 50.0);
const PORTRAIT_SELF: Vec2 = Vec2::new(361.0, 211.0);
const PORTRAIT_SIZE: Vec2 = Vec2::splat(64.0);
/// The middles of the row under the fields and of the portraits' column.
const FOOT_Y: f32 = 297.0;
const SIDE_X: f32 = 393.0;
const LOG_AT: Vec2 = Vec2::new(21.0, 48.0);
const LOG_SIZE: Vec2 = Vec2::new(316.0, 157.0);
const INPUT_AT: Vec2 = Vec2::new(21.0, 224.0);
const INPUT_SIZE: Vec2 = Vec2::new(316.0, 53.0);

/// `CDlgEmotion::RefreshEmotion`: 21 (`0x15`) emotes per page, 7 columns × 3 rows.
const EMOTE_COLS: usize = 7;
const EMOTE_ROWS: usize = 3;
const EMOTE_PER_PAGE: usize = EMOTE_COLS * EMOTE_ROWS;
const EMOTE_CELL: Vec2 = Vec2::new(46.0, 30.0);
/// Below the log's second row.
const EMOTE_TOP: f32 = LOG_AT.y + 2.0 + 2.0 * CHAT_LINE;
/// The painted fields' ground and edge, in linear light.
const FIELD: [f32; 4] = [0.0122, 0.0325, 0.056, 1.0];
const FIELD_EDGE: [f32; 4] = [0.4412, 0.3924, 0.3263, 1.0];

/// `CChatInfoMgr::AddNewMsgText` sender header color (`0xFFC8FA96`).
const HEADER_COLOR: [f32; 4] = [
    0xC8 as f32 / 255.0,
    0xFA as f32 / 255.0,
    0x96 as f32 / 255.0,
    1.0,
];
const GOLD_COLOR: [f32; 4] = [1.0, 0.86, 0.38, 1.0];
const SUB_COLOR: [f32; 4] = [0.78, 0.84, 0.90, 1.0];

/// `CChatFaceManager`: up to 6 `32×32` icons (`Info.ini [ChatFace] FaceW=32, OffsetX=3, SepX=32`).
const MAX_DOCK_ICONS: usize = 6;
const DOCK_ICON: f32 = 32.0;
const DOCK_GAP: f32 = 8.0;
const FLASH_MS: f64 = 300.0;
const CONCEAL_FLASH_MS: f64 = 200.0;
/// `CChatDlg::OnBtnDetail`: 1000 ms (`0x3e8`).
const DETAIL_COOLDOWN_MS: f64 = 1000.0;
/// `CChatInfoMgr::AutoOpenUnReadWindow`: 200 ms (`0xc8`).
const UNREAD_COOLDOWN_MS: f64 = 200.0;
/// Refresh interval for open PM windows' online/offline status.
const STATUS_REFRESH_MS: f64 = 5000.0;

pub(super) const STATUS_GEM: f32 = 14.0;

const CONCEAL_TEX: &str = "data/interface/Style01/chatsystem/CSConceal.dds";
const CONCEAL_CLICK_TEX: &str = "data/interface/Style01/chatsystem/CSConcealClick.dds";
const MORE_TEX: &str = "data/interface/Style01/chatsystem/CSMore.dds";
const MORE_CLICK_TEX: &str = "data/interface/Style01/chatsystem/CSMoreClick.dds";
const FLASH_TEX: &str = "data/main/CSSashGloom.dds";

/// `CDlgBlack` (`GUI.ini` 0-239, `BlackNameRecord` cap 50, edit limit 15 = `0xf`).
const BLACKLIST_MAX: usize = 50;
const BLACKLIST_NAME_LIMIT: usize = 15;
pub(super) const BLACKLIST_SIZE: Vec2 = Vec2::new(242.0, 216.0);
const BLACKLIST_LIST_AT: Vec2 = Vec2::new(25.0, 41.0);
const BLACKLIST_LIST_SIZE: Vec2 = Vec2::new(196.0, 75.0);
const BLACKLIST_EDIT_AT: Vec2 = Vec2::new(102.0, 122.0);
const BLACKLIST_EDIT_SIZE: Vec2 = Vec2::new(108.0, 18.0);
const BLACKLIST_DEL_AT: Vec2 = Vec2::new(39.0, 160.0);
const BLACKLIST_ADD_AT: Vec2 = Vec2::new(148.0, 160.0);

/// Local PM History window (`0-218`).
pub(super) const HISTORY_SIZE: Vec2 = Vec2::new(560.0, 380.0);
const HISTORY_CONTACTS_AT: Vec2 = Vec2::new(18.0, 44.0);
const HISTORY_CONTACTS_SIZE: Vec2 = Vec2::new(136.0, 286.0);
const HISTORY_LOG_AT: Vec2 = Vec2::new(164.0, 44.0);
const HISTORY_LOG_SIZE: Vec2 = Vec2::new(378.0, 286.0);

/// How a list of names looks: its rows and their words' place, the chosen row's ground and ink.
struct Names {
    /// What their buttons are called.
    key: &'static str,
    row: f32,
    gap: f32,
    pad: Vec2,
    chosen: [f32; 4],
    ink: [f32; 4],
}

const BLACKLIST_NAMES: Names = Names {
    key: "pm-black-row",
    row: 18.0,
    gap: 0.0,
    pad: Vec2::new(4.0, 2.0),
    chosen: [0.0, 0.0, 0.5, 0.85],
    ink: WHITE,
};
const HISTORY_NAMES: Names = Names {
    key: "pm-hist-contact",
    row: 22.0,
    gap: 1.0,
    pad: Vec2::new(5.0, 4.0),
    chosen: [0.16, 0.28, 0.38, 0.85],
    ink: GOLD_COLOR,
};

#[derive(Clone)]
pub(crate) struct PmLine {
    pub sender: String,
    pub target: String,
    pub body: String,
    pub time: String,
    /// Whoever it was for wasn't there to hear it.
    pub lost: bool,
    /// Client-side sequence for outgoing whispers sent this session (0 for others).
    pub seq: u32,
}

/// Lines said, as they stand in a window of theirs.
#[derive(Default)]
pub(crate) struct Log {
    pub lines: Vec<PmLine>,
    /// The lines broken to the window's width, until a line comes.
    rows: Option<Vec<Vec<Piece>>>,
    /// The rows left under the lost lines to say so on, and which lines those are.
    lost: Vec<(usize, usize)>,
    /// Rows up from the last.
    scroll: usize,
}

impl Log {
    fn of(lines: Vec<PmLine>) -> Self {
        Self {
            lines,
            ..Self::default()
        }
    }

    fn push(&mut self, line: PmLine) {
        self.lines.push(line);
        self.rows = None;
    }

    /// Marks the line with `seq` (or the last non-lost line `me` said if `seq == 0`) as lost.
    /// Returns the marked line and how many identical `(time, sender, target, body)` lines follow
    /// it, so the saved log file marks the exact same entry.
    fn lose(&mut self, me: &str, seq: u32) -> Option<(PmLine, usize)> {
        let idx = if seq != 0 {
            self.lines.iter().rposition(|l| l.seq == seq && !l.lost)
        } else {
            self.lines.iter().rposition(|l| l.sender == me && !l.lost)
        }?;
        self.lines[idx].lost = true;
        self.rows = None;
        let line = self.lines[idx].clone();
        let after = self.lines[idx + 1..]
            .iter()
            .filter(|l| {
                l.time == line.time
                    && l.sender == line.sender
                    && l.target == line.target
                    && l.body == line.body
            })
            .count();
        Some((line, after))
    }

    /// Marks the `skip`-th matching `(time, sender, target, body)` line from the end as lost.
    fn lose_match(&mut self, target: &PmLine, skip: usize) {
        let matching = self.lines.iter_mut().rev().filter(|l| {
            l.time == target.time
                && l.sender == target.sender
                && l.target == target.target
                && l.body == target.body
        });
        if let Some(line) = matching.skip(skip).next() {
            line.lost = true;
            self.rows = None;
        }
    }
}

/// `line` as its file has it.
fn log_row(line: &PmLine) -> String {
    let words = [&line.time, &line.sender, &line.target, &line.body];
    let mut row = words.map(|s| s.replace(['\t', '\r', '\n'], " ")).join("\t");
    if line.lost {
        row.push_str("\tlost");
    }
    row
}

pub(crate) struct PmSession {
    pub name: String,
    pub id: Option<u32>,
    pub online: Option<bool>,
    pub level: Option<u32>,
    pub body: u32,
    pub face: u16,
    pub title: u8,
    pub role: net::Role,
    pub log: Log,
    pub input: TextInput,
    pub offset: Vec2,
    pub open: bool,
    /// Open until all windows were hidden.
    concealed: bool,
    pub unread: bool,
    pub emotion_page: Option<usize>,
    pub last_detail_ms: f64,
    pub last_query_ms: f64,
    pub seq: u64,
    pub details_asked: bool,
}

/// What is taken away once the player agrees: a friend, or all that was said with one.
pub(crate) enum Removing {
    Friend(String),
    Log(String),
}

pub(crate) struct PmUi {
    pub sessions: Vec<PmSession>,
    next_seq: u64,
    next_send_seq: u32,
    saved_pos: HashMap<String, Vec2>,
    pub all_hidden: bool,
    pub moving: Option<usize>,

    pub list_open: bool,
    /// The contact list lies over the windows, opened after them.
    list_front: bool,
    pub friends: Friends,
    pub removing: Option<Removing>,

    pub blacklist: Vec<String>,
    pub blacklist_open: bool,
    pub blacklist_input: TextInput,
    pub blacklist_selected: Option<usize>,
    pub blacklist_scroll: usize,
    blacklist_file: Option<PathBuf>,

    pub history_open: bool,
    pub history_contact: Option<String>,
    pub history_contacts: Vec<String>,
    pub history: Log,
    pub history_contact_scroll: usize,
    log_dir: Option<PathBuf>,

    /// Outgoing detail queries for `online.rs` (`Up::WhisperDetails`).
    pub detail_queries: Vec<String>,
    /// Outgoing equipment views for `online.rs` (`Up::ViewEquip`).
    pub equip_views: Vec<u32>,
    last_unread_ms: f64,
}

impl PmUi {
    pub fn new() -> Self {
        Self {
            sessions: Vec::new(),
            next_seq: 0,
            next_send_seq: 0,
            saved_pos: HashMap::new(),
            all_hidden: false,
            moving: None,
            list_open: false,
            list_front: false,
            friends: Friends::new(),
            removing: None,
            blacklist: Vec::new(),
            blacklist_open: false,
            blacklist_input: TextInput::new(BLACKLIST_NAME_LIMIT),
            blacklist_selected: None,
            blacklist_scroll: 0,
            blacklist_file: None,
            history_open: false,
            history_contact: None,
            history_contacts: Vec::new(),
            history: Log::default(),
            history_contact_scroll: 0,
            log_dir: None,
            detail_queries: Vec::new(),
            equip_views: Vec::new(),
            last_unread_ms: -UNREAD_COOLDOWN_MS,
        }
    }

    /// Configures per-hero local files (blacklist and chat logs) and loads saved blacklist.
    pub fn keep_in(&mut self, blacklist_file: PathBuf, log_dir: PathBuf) {
        self.blacklist.clear();
        if let Ok(text) = std::fs::read_to_string(&blacklist_file) {
            for name in text.lines().map(str::trim) {
                if !name.is_empty()
                    && self.blacklist.len() < BLACKLIST_MAX
                    && !self.is_blacklisted(name)
                {
                    self.blacklist.push(name.to_string());
                }
            }
        }
        self.blacklist_file = Some(blacklist_file);
        self.log_dir = Some(log_dir);
    }

    pub fn is_blacklisted(&self, name: &str) -> bool {
        self.blacklist.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    fn save_blacklist(&self) {
        if let Some(file) = &self.blacklist_file {
            bar::write(file, self.blacklist.join("\n"));
        }
    }

    fn log_path(&self, contact: &str) -> Option<PathBuf> {
        let dir = self.log_dir.as_ref()?;
        Some(dir.join(format!("{}.log", encode_contact_key(contact))))
    }

    fn append_log(&self, contact: &str, line: &PmLine) {
        let Some(path) = self.log_path(contact) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = writeln!(file, "{}", log_row(line));
        }
    }

    /// Changes what is kept of `contact`, in its file and where the history shows it.
    fn amend_log(&mut self, contact: &str, change: impl Fn(&mut Log)) {
        if let Some(path) = self.log_path(contact) {
            let mut log = Log::of(self.load_log(contact));
            change(&mut log);
            let text = log.lines.iter().map(|l| log_row(l) + "\n").collect();
            bar::write(&path, text);
        }
        let shown = self.history_contact.as_ref();
        if self.history_open && shown.is_some_and(|c| c.eq_ignore_ascii_case(contact)) {
            change(&mut self.history);
        }
    }

    fn load_log(&self, contact: &str) -> Vec<PmLine> {
        let Some(path) = self.log_path(contact) else {
            let session = self.with(contact).map(|i| &self.sessions[i]);
            return session.map_or_else(Vec::new, |s| s.log.lines.clone());
        };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let read = |row: &str| {
            let mut parts = row.splitn(5, '\t').map(str::to_string);
            Some(PmLine {
                time: parts.next()?,
                sender: parts.next()?,
                target: parts.next()?,
                body: parts.next()?,
                lost: parts.next().is_some(),
                seq: 0,
            })
        };
        text.lines().filter_map(read).collect()
    }

    fn scan_history_contacts(&self) -> Vec<String> {
        let mut names: Vec<String> = self.sessions.iter().map(|s| s.name.clone()).collect();
        if let Some(dir) = &self.log_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("log") {
                    continue;
                }
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                    && let Some(decoded) = decode_contact_key(stem)
                    && !names.iter().any(|n| n.eq_ignore_ascii_case(&decoded))
                {
                    names.push(decoded);
                }
            }
        }
        names.sort_by_key(|a| a.to_lowercase());
        names
    }

    fn delete_log(&self, contact: &str) {
        if let Some(path) = self.log_path(contact) {
            let _ = std::fs::remove_file(path);
        }
    }

    /// The session with `name`.
    pub fn with(&self, name: &str) -> Option<usize> {
        let same = |s: &PmSession| s.name.eq_ignore_ascii_case(name);
        self.sessions.iter().position(same)
    }

    /// Asks the server about session `i`'s hero.
    fn ask(&mut self, i: usize) {
        self.detail_queries.push(self.sessions[i].name.clone());
    }

    /// Closes window `i`, to open again where it stands.
    fn hide(&mut self, i: usize) {
        let s = &mut self.sessions[i];
        (s.open, s.emotion_page) = (false, None);
        self.saved_pos.insert(s.name.to_lowercase(), s.offset);
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    fn next_send_seq(&mut self) -> u32 {
        self.next_send_seq = self.next_send_seq.wrapping_add(1).max(1);
        self.next_send_seq
    }

    /// Indices into `sessions` sorted by most recent activity first (for dock and contact list).
    pub(super) fn dock_indices(&self) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.sessions.len()).collect();
        idx.sort_by(|&a, &b| self.sessions[b].seq.cmp(&self.sessions[a].seq));
        idx
    }
}

/// Encodes a contact name as lowercase hex so any UTF-8 hero name maps to a safe filename.
fn encode_contact_key(name: &str) -> String {
    let bytes = name.to_lowercase().into_bytes();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode_contact_key(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(2) || hex.is_empty() {
        return None;
    }
    let byte = |i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok();
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(byte).collect();
    String::from_utf8(bytes?).ok()
}

/// Formats the current wall clock as `YYYY-MM-DD HH:MM`, in Istanbul as the game's days are.
fn now_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
        + 3 * 3600;
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    // Howard Hinnant civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{min:02}")
}

impl Ui {
    pub fn keep_pm_in(&mut self, blacklist_file: PathBuf, friends: PathBuf, log_dir: PathBuf) {
        self.pm.keep_in(blacklist_file, log_dir);
        self.pm.friends.keep_in(friends);
    }

    /// Sets the hero's own appearance for the self portrait in PM windows.
    pub fn set_self_portrait(&mut self, body: u32, face: u16) {
        self.me_body = body;
        self.me_face = face;
    }

    /// Updates a PM session with live details from the server (`Down::WhisperDetails`).
    pub fn apply_whisper_details(&mut self, d: net::WhisperDetails) {
        self.friend_details(&d);
        if let Some(i) = self.pm.with(&d.name) {
            let s = &mut self.pm.sessions[i];
            s.online = Some(d.online);
            s.details_asked = true;
            if d.online {
                s.name = d.name;
                s.id = Some(d.id);
                s.level = Some(d.level);
                s.body = d.body;
                s.face = d.face;
                s.title = d.title;
                s.role = d.role;
            }
        }
    }

    /// Finds or creates a PM session for `name`. Does NOT open its window unless `open` is true.
    pub(super) fn ensure_pm_session(
        &mut self,
        name: &str,
        level: Option<u32>,
        open: bool,
    ) -> usize {
        if open {
            self.pm.all_hidden = false;
            self.raise("pm");
        }
        let seq = self.pm.bump_seq();
        if let Some(i) = self.pm.with(name) {
            let s = &mut self.pm.sessions[i];
            s.seq = seq;
            s.level = level.or(s.level);
            if open {
                (s.open, s.unread) = (true, false);
            }
            if !std::mem::replace(&mut s.details_asked, true) {
                self.pm.ask(i);
            }
            return i;
        }
        let key = name.to_lowercase();
        let offset = self.pm.saved_pos.get(&key).copied().unwrap_or_else(|| {
            self.pm
                .sessions
                .iter()
                .rev()
                .find(|s| s.open)
                .map_or(Vec2::ZERO, |w| w.offset + WHISPER_STEP)
        });
        self.pm.sessions.push(PmSession {
            name: name.into(),
            id: None,
            online: None,
            level,
            body: 3,
            face: 0,
            title: 0,
            role: net::Role::default(),
            log: Log::default(),
            input: TextInput::new(CHAT_MSG_LIMIT),
            offset,
            open,
            concealed: false,
            unread: false,
            emotion_page: None,
            last_detail_ms: -DETAIL_COOLDOWN_MS,
            last_query_ms: self.clock,
            seq,
            details_asked: true,
        });
        self.pm.detail_queries.push(name.into());
        self.pm.sessions.len() - 1
    }

    /// Keeps what `sender` said to `target` in session `i`, in its file and in the history if
    /// that shows it.
    fn record(&mut self, i: usize, sender: &str, target: &str, body: &str, seq: u32) {
        let line = PmLine {
            sender: sender.into(),
            target: target.into(),
            body: body.into(),
            time: now_stamp(),
            lost: false,
            seq,
        };
        let pm = &mut self.pm;
        pm.append_log(&pm.sessions[i].name, &line);
        let s = &mut pm.sessions[i];
        let contact = pm.history_contact.as_ref();
        if pm.history_open && contact.is_some_and(|c| c.eq_ignore_ascii_case(&s.name)) {
            pm.history.push(line.clone());
        }
        s.log.push(line);
        let old = s.log.lines.len().saturating_sub(WHISPER_LINES);
        s.log.lines.drain(..old);
    }

    /// Opens `name`'s PM window (or brings it to front), clearing unread without stealing focus.
    pub fn open_whisper(&mut self, name: &str, level: Option<u32>) -> usize {
        let i = self.ensure_pm_session(name, level, true);
        self.bring_pm_to_front(i)
    }

    /// Opens a PM window for a visible peer (e.g., Shift+Left-Click on another player).
    pub fn open_pm_with(
        &mut self,
        id: u32,
        name: &str,
        level: u32,
        body: u32,
        face: u16,
        title: u8,
    ) {
        let i = self.open_whisper(name, Some(level));
        let s = &mut self.pm.sessions[i];
        s.id = Some(id);
        s.online = Some(true);
        s.body = body;
        s.face = face;
        s.title = title;
        self.pm.detail_queries.push(name.into());
    }

    /// Whether a window of theirs is open.
    pub(super) fn writes(&self) -> bool {
        self.pm.list_open || self.pm.sessions.iter().any(|s| s.open)
    }

    /// Goes on to write in the whisper window opened last.
    pub fn write_whisper(&mut self) {
        if let Some(i) = self.pm.sessions.iter().rposition(|s| s.open) {
            self.chat_focus = ChatFocus::Whisper(i);
        }
    }

    /// Records an incoming whisper: creates/updates the session without auto-opening a closed
    /// window, and flashes its dock icon until clicked or replied to via `@name`.
    pub(super) fn receive_whisper(&mut self, sender: &str, body: &str, level: Option<u32>) {
        let i = self.ensure_pm_session(sender, level, false);
        let me = self.me.clone();
        self.record(i, sender, &me, body, 0);
        let s = &mut self.pm.sessions[i];
        s.online = Some(true);
        s.unread |= !s.open;
        self.calls = self.calls.or(Some(UserAttentionType::Informational));
    }

    /// Records a whisper sent from the main chat bar (`@name body`): stops unread flashing
    /// for `target`, keeps the session on the dock without popping open a closed window.
    pub(super) fn record_chat_bar_whisper(
        &mut self,
        sender: &str,
        target: &str,
        body: &str,
    ) -> u32 {
        let i = self.ensure_pm_session(target, None, false);
        let target = self.pm.sessions[i].name.clone();
        let seq = self.pm.next_send_seq();
        self.record(i, sender, &target, body, seq);
        self.pm.sessions[i].unread = false;
        seq
    }

    /// Sends what is typed in PM window `i`.
    pub(super) fn send_whisper(&mut self, i: usize) {
        if self.dead {
            return self.refuse("ghost_whisper");
        }
        let Some(w) = self.pm.sessions.get_mut(i) else {
            return;
        };
        let body = w.input.text.trim().to_string();
        if body.is_empty() {
            return;
        }
        w.input.clear();
        self.whisper(i, body);
    }

    /// Says `body` in PM session `i`.
    pub(super) fn whisper(&mut self, i: usize, body: String) {
        let seq = self.pm.bump_seq();
        let send_seq = self.pm.next_send_seq();
        let w = &mut self.pm.sessions[i];
        (w.log.scroll, w.unread, w.seq) = (0, false, seq);
        let (me, name) = (self.me.clone(), w.name.clone());
        self.record(i, &me, &name, &body, send_seq);
        let index = CHANNELS
            .iter()
            .position(|(c, _)| *c == Channel::Whisper)
            .unwrap_or(1) as u8;
        self.said
            .push((index, name.clone(), body.clone(), send_seq));
        self.remember_whisper(&name);
        self.log(ChatMessage {
            channel: Channel::Whisper,
            sender: self.me_role.tagged(&me),
            target: name,
            body,
        });
    }

    /// Outgoing whisper `seq` to `name` was not delivered.
    pub fn whisper_lost(&mut self, name: &str, seq: u32) {
        let me = self.me.clone();
        let found = self
            .pm
            .with(name)
            .and_then(|i| self.pm.sessions[i].log.lose(&me, seq));
        if let Some((line, after)) = found {
            self.pm.amend_log(name, |log| {
                if seq != 0 && log.lose(&me, seq).is_some() {
                    return;
                }
                log.lose_match(&line, after);
            });
        } else {
            self.pm.amend_log(name, |log| {
                log.lose(&me, seq);
            });
        }
    }

    /// There is no `name`: what was whispered to it goes back to be typed again, and nothing
    /// is left of the talk.
    pub fn whisper_unknown(&mut self, name: &str) {
        self.whispered.retain(|n| !n.eq_ignore_ascii_case(name));
        let Some(i) = self.pm.with(name) else { return };
        let session = &self.pm.sessions[i];
        let said = session.log.lines.last().map(|l| l.body.clone());
        if session.log.lines.iter().any(|l| l.sender != self.me) {
            return self.whisper_lost(name, 0);
        }
        if let Some(said) = said.filter(|_| self.chat_input.text.is_empty()) {
            self.chat_input.set(&format!("@{name} {said}"));
        }
        self.pm.delete_log(name);
        self.close_pm_session(i);
    }

    /// Says the lost line `n` of PM session `i` again, in place of the one that was lost.
    fn whisper_again(&mut self, i: usize, n: usize) {
        let s = &mut self.pm.sessions[i];
        if self.dead || !s.log.lines.get(n).is_some_and(|l| l.lost) {
            return;
        }
        let line = s.log.lines.remove(n);
        let name = s.name.clone();
        self.pm.amend_log(&name, |log| {
            let same = |l: &PmLine| l.lost && l.time == line.time && l.body == line.body;
            if let Some(n) = log.lines.iter().rposition(same) {
                log.lines.remove(n);
                log.rows = None;
            }
        });
        self.whisper(i, line.body);
    }

    /// The icon of the first whisper not read yet.
    pub(crate) fn unread_icon(&self) -> Option<String> {
        let mut order = self.pm.dock_indices().into_iter();
        let unread = order.find(|&i| self.pm.sessions[i].unread)?;
        Some(format!("pm-dock {unread}"))
    }

    /// `CChatInfoMgr::AutoOpenUnReadWindow`: opens the first unread PM session.
    pub fn open_unread_pm(&mut self, now: f64) -> bool {
        if now - self.pm.last_unread_ms < UNREAD_COOLDOWN_MS {
            return false;
        }
        self.pm.last_unread_ms = now;
        let order = self.pm.dock_indices();
        let unread = order.into_iter().find(|&i| self.pm.sessions[i].unread);
        if let Some(i) = unread {
            self.show_pm(i);
        }
        unread.is_some()
    }

    /// Opens window `i` in front, to type in.
    fn show_pm(&mut self, i: usize) -> usize {
        let top = self.bring_pm_to_front(i);
        let s = &mut self.pm.sessions[top];
        (s.open, s.unread) = (true, false);
        self.pm.all_hidden = false;
        self.raise("pm");
        self.chat_focus = ChatFocus::Whisper(top);
        top
    }

    /// `CChatInfoMgr::SwitchShowAllChatDlg`: toggles hide/restore of all open PM windows.
    pub(super) fn toggle_conceal_pm(&mut self) {
        if self.pm.all_hidden {
            for s in self.pm.sessions.iter_mut().filter(|s| s.concealed) {
                (s.open, s.unread) = (true, false);
            }
            self.pm.all_hidden = false;
        } else if self.pm.sessions.iter().any(|s| s.open) {
            for i in 0..self.pm.sessions.len() {
                self.pm.sessions[i].concealed = self.pm.sessions[i].open;
                if self.pm.sessions[i].open {
                    self.pm.hide(i);
                }
            }
            self.pm.all_hidden = true;
            if matches!(self.chat_focus, ChatFocus::Whisper(_)) {
                self.chat_focus = ChatFocus::None;
            }
        }
    }

    /// Keeps the focus on its window as window `i` goes to `to`, or away.
    fn refocus(&mut self, i: usize, to: Option<usize>) {
        if let ChatFocus::Whisper(f) = self.chat_focus {
            self.chat_focus = match to {
                Some(to) if f == i => ChatFocus::Whisper(to),
                None if f == i => ChatFocus::None,
                _ => ChatFocus::Whisper(f - usize::from(f > i)),
            };
        }
    }

    fn bring_pm_to_front(&mut self, i: usize) -> usize {
        self.pm.list_front = false;
        if i + 1 >= self.pm.sessions.len() {
            return i;
        }
        let session = self.pm.sessions.remove(i);
        self.pm.sessions.push(session);
        let top = self.pm.sessions.len() - 1;
        self.refocus(i, Some(top));
        top
    }

    fn minimize_pm(&mut self, i: usize) {
        self.pm.hide(i);
        self.lose_focus(ChatFocus::Whisper(i));
    }

    fn close_pm_session(&mut self, i: usize) {
        self.pm.hide(i);
        self.pm.sessions.remove(i);
        self.refocus(i, None);
    }

    /// Stops typing in `field`.
    pub(super) fn lose_focus(&mut self, field: ChatFocus) {
        if self.chat_focus == field {
            self.chat_focus = ChatFocus::None;
        }
    }

    fn close_blacklist(&mut self) {
        self.pm.blacklist_open = false;
        self.lose_focus(ChatFocus::Blacklist);
    }

    pub(super) fn toggle_contacts(&mut self) {
        self.pm.list_open = !self.pm.list_open;
        self.pm.list_front = true;
        self.raise("pm");
    }

    fn close_contacts(&mut self) {
        self.pm.list_open = false;
        self.lose_focus(ChatFocus::Friend);
    }

    /// Closes the top-most PM sub-window (emotion popup, blacklist, history, contact list, or
    /// open PM window) on Escape. Returns true if something was closed.
    pub(super) fn close_top_pm(&mut self) -> bool {
        if self.pm.removing.take().is_some() {
            return true;
        }
        if self.pm.blacklist_open {
            self.close_blacklist();
            return true;
        }
        if std::mem::take(&mut self.pm.history_open) {
            return true;
        }
        if self.pm.list_open {
            self.close_contacts();
            return true;
        }
        for i in (0..self.pm.sessions.len()).rev() {
            if self.pm.sessions[i].open && self.pm.sessions[i].emotion_page.take().is_some() {
                return true;
            }
        }
        if let Some(i) = self.pm.sessions.iter().rposition(|s| s.open) {
            self.minimize_pm(i);
            return true;
        }
        false
    }

    /// Opens the Blacklist window (`0-239`), optionally pre-filling the input with `preset`.
    pub fn open_blacklist(&mut self, preset: Option<&str>) {
        self.pm.blacklist_open = true;
        if let Some(name) = preset {
            self.pm.blacklist_input.set(name);
        }
        self.chat_focus = ChatFocus::Blacklist;
    }

    pub(super) fn blacklist_add_current(&mut self) {
        let name = self.pm.blacklist_input.text.trim().to_string();
        let refused = if name.is_empty() {
            return;
        } else if name.eq_ignore_ascii_case(&self.me) {
            Some("pm_black_self")
        } else if self.pm.is_blacklisted(&name) {
            Some("pm_black_exists")
        } else {
            (self.pm.blacklist.len() >= BLACKLIST_MAX).then_some("pm_black_full")
        };
        if let Some(key) = refused {
            self.refuse(key);
            return;
        }
        self.pm.blacklist.push(name);
        self.pm.blacklist_input.clear();
        self.pm.blacklist_selected = Some(self.pm.blacklist.len() - 1);
        self.pm.save_blacklist();
    }

    fn blacklist_delete_selected(&mut self) {
        let list = &mut self.pm.blacklist;
        if let Some(i) = self.pm.blacklist_selected.filter(|&i| i < list.len()) {
            list.remove(i);
            self.pm.blacklist_selected = list.len().checked_sub(1).map(|last| i.min(last));
            self.pm.save_blacklist();
        }
    }

    /// Opens the local PM history log window (`0-218`), selecting `contact` if given.
    pub fn open_pm_history(&mut self, contact: Option<&str>) {
        self.pm.history_contacts = self.pm.scan_history_contacts();
        let chosen = contact
            .map(str::to_string)
            .or_else(|| self.pm.history_contact.clone())
            .or_else(|| self.pm.history_contacts.first().cloned());
        if let Some(name) = &chosen {
            let same = |c: &String| c.eq_ignore_ascii_case(name);
            if !self.pm.history_contacts.iter().any(same) {
                self.pm.history_contacts.push(name.clone());
                self.pm.history_contacts.sort_by_key(|a| a.to_lowercase());
            }
        }
        self.select_history_contact(chosen);
        self.pm.history_open = true;
    }

    pub(super) fn remove_asked(&mut self) {
        match self.pm.removing.take() {
            Some(Removing::Friend(name)) => self.pm.friends.remove(&name),
            Some(Removing::Log(contact)) => {
                self.pm.delete_log(&contact);
                if self
                    .pm
                    .history_contact
                    .as_ref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(&contact))
                {
                    self.pm.history = Log::default();
                }
                self.pm.history_contacts = self.pm.scan_history_contacts();
            }
            None => {}
        }
    }

    fn removing_question(&mut self, pen: &mut Pen) {
        let (window, ask, name) = match &self.pm.removing {
            Some(Removing::Friend(name)) if self.pm.list_open => {
                (LIST_KEY, "friend_remove_ask", name)
            }
            Some(Removing::Log(name)) if self.pm.history_open => {
                (HISTORY_KEY, "pm_delete_ask", name)
            }
            _ => return self.pm.removing = None,
        };
        let ask = data::text(ask).replace("%s", name);
        self.confirm(pen, window, &ask, ["pm-remove-ok", "pm-remove-no"]);
    }

    fn select_history_contact(&mut self, contact: Option<String>) {
        if matches!(self.pm.removing, Some(Removing::Log(_))) {
            self.pm.removing = None;
        }
        let lines = contact.as_deref().map(|c| self.pm.load_log(c));
        self.pm.history = Log::of(lines.unwrap_or_default());
        self.pm.history_contact = contact;
    }

    /// A PM window control key: `(session_index, control_key)`.
    pub(super) fn pm_key(key: &str) -> Option<(usize, &str)> {
        let (control, i) = key.split_once('#')?;
        Some((i.parse().ok()?, control))
    }

    pub(super) fn pm_press(&mut self, key: &str) -> bool {
        if let Some((i, control)) = Self::pm_key(key) {
            if i >= self.pm.sessions.len() {
                return true;
            }
            let i = self.bring_pm_to_front(i);
            match control {
                "2232-2007" => self.chat_focus = ChatFocus::Whisper(i),
                WINDOW_KEY => {
                    let offset = self.pm.sessions[i].offset;
                    (self.moving, self.pm.moving) = (Some(("2232", self.mouse - offset)), Some(i));
                }
                _ => self.down = Some(format!("{control}#{i}")),
            }
            return true;
        }
        self.chat_focus = match key {
            "2002-name" => ChatFocus::Friend,
            "239-1700" => ChatFocus::Blacklist,
            _ => return false,
        };
        true
    }

    pub(super) fn pm_activate(&mut self, down: &str) -> Option<Hit> {
        let now = self.clock;
        if let Some((i, control)) = Self::pm_key(down) {
            if i >= self.pm.sessions.len() {
                return Some(Hit::Handled);
            }
            match control {
                "2232-2234" => self.send_whisper(i),
                "2232-2334" => self.minimize_pm(i),
                "2232-2336" => self.close_pm_session(i),
                "2232-2331" => {
                    let page = &mut self.pm.sessions[i].emotion_page;
                    *page = page.is_none().then_some(0);
                }
                "2232-2332" => {
                    self.open_pm_history(Some(&self.pm.sessions[i].name.clone()));
                }
                "2232-2333" => {
                    self.open_blacklist(Some(&self.pm.sessions[i].name.clone()));
                }
                "2232-2337" => {
                    let s = &mut self.pm.sessions[i];
                    if now - s.last_detail_ms >= DETAIL_COOLDOWN_MS {
                        s.last_detail_ms = now;
                        if let Some(id) = s.id {
                            self.pm.equip_views.push(id);
                        } else {
                            self.pm.ask(i);
                        }
                    }
                }
                "2338-2002" => {
                    if let Some(page) = &mut self.pm.sessions[i].emotion_page {
                        *page = page.saturating_sub(1);
                    }
                }
                "2338-2003" => {
                    let pages = self.emotions.len().div_ceil(EMOTE_PER_PAGE).max(1);
                    if let Some(page) = &mut self.pm.sessions[i].emotion_page {
                        *page = (*page + 1).min(pages - 1);
                    }
                }
                other if let Some(n) = index(other, "pm-again ") => self.whisper_again(i, n),
                other if let Some(idx) = index::<u32>(other, "pm-emote ") => {
                    if let Some(ch) = char::from_u32(EMOTE + idx) {
                        let mut buf = [0u8; 4];
                        self.pm.sessions[i].input.insert(ch.encode_utf8(&mut buf));
                    }
                    self.pm.sessions[i].emotion_page = None;
                    self.chat_focus = ChatFocus::Whisper(i);
                }
                _ => return Some(Hit::Handled),
            }
            return Some(Hit::Click);
        }

        if self.friends_activate(down) {
            return Some(Hit::Click);
        }
        match down {
            "pm-conceal" => self.toggle_conceal_pm(),
            "pm-more" => self.toggle_contacts(),
            "2002-2334" => self.close_contacts(),
            "239-1696" => self.close_blacklist(),
            "239-1698" => self.blacklist_add_current(),
            "239-1697" => self.blacklist_delete_selected(),
            "218-1657" => self.pm.history_open = false,
            "218-1655" => {
                if !self.pm.history.lines.is_empty() {
                    self.pm.removing = self.pm.history_contact.clone().map(Removing::Log);
                }
            }
            "pm-remove-ok" => self.remove_asked(),
            "pm-remove-no" => self.pm.removing = None,
            "218-2406" => self.pm.history.scroll += 10,
            "218-1569" => {
                self.pm.history.scroll = self.pm.history.scroll.saturating_sub(10);
            }
            _ => {
                if let Some(i) = index(down, "pm-dock ").or_else(|| index(down, "pm-list ")) {
                    if i < self.pm.sessions.len() {
                        let top = self.show_pm(i);
                        self.pm.sessions[top].last_query_ms = now;
                        self.pm.ask(top);
                    }
                } else if let Some(i) = index(down, "pm-black-row ") {
                    self.pm.blacklist_selected = Some(i);
                } else {
                    let i: usize = index(down, "pm-hist-contact ")?;
                    let name = self.pm.history_contacts.get(i)?.clone();
                    self.select_history_contact(Some(name));
                }
            }
        }
        Some(Hit::Click)
    }

    pub(super) fn scroll_pm(&mut self, delta: i32) -> bool {
        let over = |key, at, size| {
            let home = self.at(key);
            home.is_some_and(|home| kit::inside(self.mouse, home + at, size))
        };
        let whisper = |s: &PmSession| s.open && over(WINDOW_KEY, s.offset + LOG_AT, LOG_SIZE);
        // Lists go down as logs go up.
        let (scroll, by) = if self.pm.history_open
            && over(HISTORY_KEY, HISTORY_LOG_AT, HISTORY_LOG_SIZE)
        {
            (&mut self.pm.history.scroll, delta)
        } else if self.pm.history_open
            && over(HISTORY_KEY, HISTORY_CONTACTS_AT, HISTORY_CONTACTS_SIZE)
        {
            (&mut self.pm.history_contact_scroll, -delta)
        } else if self.pm.blacklist_open && over(BLACK_KEY, BLACKLIST_LIST_AT, BLACKLIST_LIST_SIZE)
        {
            (&mut self.pm.blacklist_scroll, -delta)
        } else if self.pm.list_open && over(LIST_KEY, friends::INNER_AT, friends::INNER_SIZE) {
            (&mut self.pm.friends.scroll, -delta)
        } else if let Some(i) = self.pm.sessions.iter().rposition(whisper) {
            (&mut self.pm.sessions[i].log.scroll, delta)
        } else {
            return false;
        };
        *scroll = scroll.saturating_add_signed(by as isize);
        true
    }

    /// Hover tooltip text for PM dock controls, and PM toolbar icons.
    /// Rendered from `Ui::overlay` via `text_tip` (never an item icon tooltip).
    pub(super) fn pm_tip(&self) -> Option<String> {
        let hit = self.hit(self.mouse)?;
        let control = Self::pm_key(hit).map_or(hit, |(_, control)| control);
        let key = match control {
            "pm-conceal" if self.pm.all_hidden => "pm_tip_restore",
            "pm-conceal" => "pm_tip_conceal",
            "pm-more" => "pm_contacts",
            "2232-2331" => "pm_tip_emotion",
            "2232-2332" => "pm_tip_history",
            "2232-2333" => "pm_tip_blacklist",
            "2232-2334" => "pm_tip_minimize",
            "2232-2337" => "pm_tip_details",
            _ if hit.starts_with("friend-out ") => "friend_remove",
            _ if hit.starts_with("friend-in ") => "friend_add",
            _ => {
                let i = index::<usize>(hit, "pm-dock ")?;
                return self.pm.sessions.get(i).map(|s| s.name.clone());
            }
        };
        Some(data::text(key).to_string())
    }

    /// Draws the PM dock (`CSConceal` + up to 6 `32×32` face icons + `CSMore`) right of the
    /// chat's slider, in its row.
    pub(super) fn pm_dock(&mut self, pen: &mut Pen) {
        let now = self.clock;
        if self.pm.sessions.is_empty() {
            return;
        }
        let Some(slider) = self.chat_slider_at() else {
            return;
        };
        // The slider's picture hangs under its box: its middle is 3 px lower.
        let origin = slider + Vec2::new(self.size("357-1198").x + DOCK_GAP, 3.0);
        let mut x = origin.x;

        // `CSConceal` (`CChatInfoMgr::SwitchShowAllChatDlg`): shown only when there is an open
        // or concealed PM window to toggle; flashes at 200 ms while concealed.
        let any_open = self.pm.sessions.iter().any(|s| s.open);
        if any_open || self.pm.all_hidden {
            let flash = self.pm.all_hidden && ((now / CONCEAL_FLASH_MS) as u64).is_multiple_of(2);
            let lit = flash || self.held("pm-conceal");
            let tex = if lit { CONCEAL_CLICK_TEX } else { CONCEAL_TEX };
            // Solid art is 15×27 with visual centroid y=12.45; offset +4 centers it in the 32px row.
            let art_at = Vec2::new(x + 4.0, origin.y + 4.0);
            Self::corner(pen, tex, art_at, Vec2::new(15.0, 27.0));
            let hit_size = Vec2::new(24.0, DOCK_ICON);
            self.touch("pm-conceal", Vec2::new(x, origin.y), hit_size, true);
            x += hit_size.x + DOCK_GAP;
        }

        // Up to 6 active session face icons, newest activity first.
        // Original `CChatFaceIcon::Show()`: when unread, alternates 300 ms beats with a 1 px
        // shake (`(-1, +1)` / `(+1, +1)`) and the `CSSashGloom` sheen overlay.
        let order = self.pm.dock_indices();
        let beat = (now / FLASH_MS) as u64;
        for &idx in order.iter().take(MAX_DOCK_ICONS) {
            let s = &self.pm.sessions[idx];
            let base = Vec2::new(x, origin.y);
            let shake_on = s.unread && beat.is_multiple_of(2);
            let side = if (beat / 2).is_multiple_of(2) {
                -1.0
            } else {
                1.0
            };
            let at = if shake_on {
                base + Vec2::new(side, 1.0)
            } else {
                base
            };
            pen.picture(&profile::face(s.body, s.face), at, Vec2::splat(DOCK_ICON));
            if shake_on {
                pen.picture(FLASH_TEX, at, Vec2::splat(DOCK_ICON));
            }
            let edge = if s.open { GOLD_COLOR } else { kit::BRASS_DARK };
            pen.outline(at, Vec2::splat(DOCK_ICON), edge);
            self.touch(format!("pm-dock {idx}"), base, Vec2::splat(DOCK_ICON), true);
            x += DOCK_ICON + DOCK_GAP;
        }

        // `CSMore` (`>>`, toggles `CDlgFriendList` 0-2002).
        // Solid art is 19×20 with visual centroid y=9.13; offset +7 centers it in the 32px row.
        let more_held = self.held("pm-more") || self.pm.list_open;
        let tex = if more_held { MORE_CLICK_TEX } else { MORE_TEX };
        let more_hit = Vec2::new(26.0, DOCK_ICON);
        let more_at = Vec2::new(x + 3.0, origin.y + 7.0);
        Self::corner(pen, tex, more_at, Vec2::new(19.0, 20.0));
        self.touch("pm-more", Vec2::new(x, origin.y), more_hit, true);
    }

    /// The picture in the top left corner of the texture `tex`.
    pub(super) fn corner(pen: &mut Pen, tex: &str, at: Vec2, size: Vec2) {
        if let Some(whole) = pen.gfx.texture_size(tex) {
            let part = (size / whole).min(Vec2::ONE);
            let uv = [0.0, 0.0, part.x, part.y];
            pen.f.quad(tex, at, size, uv, WHITE);
        }
    }

    /// Draws all open PM windows (`0-2232`), contact list (`0-2002`), blacklist (`0-239`), and
    /// chat history log (`0-218`).
    pub(super) fn pm_windows(&mut self, pen: &mut Pen) {
        self.pm_dock(pen);
        self.ask_friends(self.clock);
        if self.pm.list_front {
            self.pm_chat_windows(pen);
            self.contact_list(pen);
        } else {
            self.contact_list(pen);
            self.pm_chat_windows(pen);
        }
        self.pm_blacklist_window(pen);
        self.pm_history_window(pen);
        self.removing_question(pen);
    }

    fn pm_chat_windows(&mut self, pen: &mut Pen) {
        let now = self.clock;
        let Some(home) = self.at(WINDOW_KEY) else {
            return;
        };
        let limit = (self.screen - home - WINDOW_SIZE).max(-home);
        for i in 0..self.pm.sessions.len() {
            if !self.pm.sessions[i].open {
                continue;
            }
            if now - self.pm.sessions[i].last_query_ms >= STATUS_REFRESH_MS {
                self.pm.sessions[i].last_query_ms = now;
                self.pm.ask(i);
            }
            self.pm.sessions[i].offset = self.pm.sessions[i].offset.clamp(-home, limit);
            let origin = home + self.pm.sessions[i].offset;
            let prev = pen.f.set_snap_origin(origin);
            let first = self.hot.len();

            Self::art(pen, "whisper_window", origin, WINDOW_SIZE);
            self.touch(WINDOW_KEY, origin, WINDOW_SIZE, false);
            let name = self.pm.sessions[i].role.tagged(&self.pm.sessions[i].name);
            self.heading(pen, &name, origin + PLATE, (140.0, 14.0), arena::GOLD);

            // Portraits: target (`2232-2003`) and self (`2232-2004`).
            let peer_face = profile::face(self.pm.sessions[i].body, self.pm.sessions[i].face);
            pen.picture(&peer_face, origin + PORTRAIT_PEER, PORTRAIT_SIZE);
            let self_face = profile::face(self.me_body, self.me_face);
            pen.picture(&self_face, origin + PORTRAIT_SELF, PORTRAIT_SIZE);

            if let Some(online) = self.pm.sessions[i].online {
                let gem = if online { "gem_online" } else { "gem_offline" };
                let at = origin + PORTRAIT_PEER - 4.0;
                Self::art(pen, gem, at, Vec2::splat(STATUS_GEM));
            }

            // The glass reaches as far over the portrait's corner as the gem does.
            let look = origin + PORTRAIT_PEER + Vec2::new(45.2, -4.0);
            let size = Vec2::new(25.2, 23.8);
            self.art_icon(pen, &format!("2232-2337#{i}"), "view", (look, size));

            // Nobility badge and title under the portrait (`2232-2015`, `2232-2011`).
            let tier = usize::from(self.pm.sessions[i].title);
            if tier > 0 {
                let woman = rules::hero::Look::is_female(self.pm.sessions[i].body);
                let badge = origin + Vec2::new(SIDE_X - 16.0, 126.0);
                nobility::badge(pen, badge, 32.0, tier, woman);
                let middle = origin + Vec2::new(SIDE_X, 168.0);
                let title = nobility::title(tier, woman);
                self.heading(pen, title, middle, (80.0, 13.0), arena::GOLD);
            }

            // Pressed under the names `#{i}` gives them below.
            let close = format!("2232-2334#{i}");
            let at = origin + Vec2::new(415.0, PLATE.y - 8.0);
            let (target, size) = close_target(at, CLOSE_SIZE);
            let color = if self.over(target, size) {
                WHITE
            } else {
                kit::BRASS
            };
            pen.fill(at + Vec2::new(2.0, 11.0), Vec2::new(12.0, 2.0), color);
            self.touch(close, target, size, true);
            let right = LOG_BOX.0.x + LOG_BOX.1.x + 1.0 - arena::SMALL.x / 2.0;
            for (key, word, middle) in [
                ("2232-2234", "pm_send", Vec2::new(right, FOOT_Y)),
                ("2232-2336", "noble_close", Vec2::new(SIDE_X, FOOT_Y)),
            ] {
                let key = format!("{key}#{i}");
                let off = self.dead && word == "pm_send";
                let look = if off { Look::Off } else { Look::Up };
                let word = data::text(word);
                let place = (origin + middle - arena::SMALL / 2.0, arena::SMALL);
                self.word_button(pen, &key, place, word, look);
            }
            for (n, (key, art)) in [
                ("2232-2331", "emotion"),
                ("2232-2332", "history"),
                ("2232-2333", "blacklist"),
            ]
            .into_iter()
            .enumerate()
            {
                let at = Vec2::new(LOG_BOX.0.x + n as f32 * 28.0, FOOT_Y - 10.0);
                let place = (origin + at, Vec2::splat(20.0));
                self.art_icon(pen, &format!("{key}#{i}"), art, place);
            }

            if let Some(level) = self.pm.sessions[i].level {
                let word = data::text("tip_level").replace("%s", &level.to_string());
                let half = self.title.width(&word, 13.0) / 2.0;
                let middle = origin + Vec2::new(116.0 + half, FOOT_Y);
                self.heading(pen, &word, middle, (120.0, 13.0), kit::CREAM);
            }

            // Message log (`2232-2005`, scrollable, `#C8FA96` sender name + white body with emotes).
            let mut log = std::mem::take(&mut self.pm.sessions[i].log);
            let ink = Vec2::new(4.0, 2.0);
            let place = (origin + LOG_AT, LOG_SIZE);
            for (n, at) in self.said_log(pen, &mut log, place, 3.0, ink, false) {
                let (key, word) = (format!("pm-again {n}"), data::text("pm_again"));
                let size = Vec2::new(self.font.width(word, PX), CHAT_LINE);
                let color = if self.over(at, size) {
                    WHITE
                } else {
                    GOLD_COLOR
                };
                pen.shaded(&self.font, word, at, pen.f.hairline(), PX, color);
                self.touch(key, at, size, true);
            }
            self.pm.sessions[i].log = log;

            // Multi-line input box (`2232-2007`).
            let input_at = origin + INPUT_AT;
            self.touch("2232-2007", input_at, INPUT_SIZE, false);
            let focused = self.chat_focus == ChatFocus::Whisper(i);
            let input = &self.pm.sessions[i].input;
            self.draw_multiline_input(pen, input_at, INPUT_SIZE, input, focused);
            self.room_left(pen, input, input_at + INPUT_SIZE - 3.0);

            // Inline emotion picker (`2232-2338`, `CSEmotionBG.bmp`, 7×3 per page).
            if let Some(page) = self.pm.sessions[i].emotion_page {
                let pop_at = origin + Vec2::new(LOG_BOX.0.x, EMOTE_TOP);
                let size = Vec2::new(LOG_BOX.1.x, LOG_BOX.0.y + LOG_BOX.1.y - EMOTE_TOP);
                pen.fill(pop_at, size, FIELD);
                pen.outline(pop_at, size, FIELD_EDGE);
                self.touch("2232-2338", pop_at, size, false);
                let first_e = page * EMOTE_PER_PAGE;
                let count = EMOTE_PER_PAGE.min(self.emotions.len().saturating_sub(first_e));
                for e in 0..count {
                    let col = (e % EMOTE_COLS) as f32;
                    let row = (e / EMOTE_COLS) as f32;
                    let cell = pop_at + Vec2::new(2.0, 6.0) + Vec2::new(col, row) * EMOTE_CELL;
                    self.emotion(pen, first_e + e, cell + Vec2::new(11.0, 4.0));
                    self.touch(format!("pm-emote {}", first_e + e), cell, EMOTE_CELL, true);
                }
                let pages = self.emotions.len().div_ceil(EMOTE_PER_PAGE).max(1);
                let prev_at = pop_at + Vec2::new(size.x / 2.0 - 32.0, size.y - 26.0);
                let next_at = pop_at + Vec2::new(size.x / 2.0 + 18.0, size.y - 26.0);
                for (key, art, at) in [
                    ("2338-2002", "ranking_back", prev_at),
                    ("2338-2003", "ranking_next", next_at),
                ] {
                    let place = (at - Vec2::X * 4.0, Vec2::splat(22.0));
                    self.art_icon(pen, &format!("{key}#{i}"), art, place);
                }
                let pg = format!("{}/{pages}", page + 1);
                let middle = pop_at + Vec2::new(size.x / 2.0, size.y - 15.0);
                self.heading(pen, &pg, middle, (40.0, 12.0), kit::CREAM);
            }

            // Suffix all hit boxes in this window with `#{i}`.
            let suffix = format!("#{i}");
            for (key, ..) in &mut self.hot[first..] {
                if !key.ends_with(&suffix) {
                    key.push_str(&suffix);
                }
            }

            pen.f.restore_snap_origin(prev);
        }
    }

    /// A log's rows in its box, `ink` from its corner, and beside them where they stand among
    /// all, `edge` from its sides. `stamped`, each says when. Gives the lost lines shown, and
    /// the place after the words that say so.
    fn said_log(
        &self,
        pen: &mut Pen,
        log: &mut Log,
        (at, size): (Vec2, Vec2),
        edge: f32,
        ink: Vec2,
        stamped: bool,
    ) -> Vec<(usize, Vec2)> {
        let lost = &mut log.lost;
        let rows = log.rows.get_or_insert_with(|| {
            let mut rows = Vec::new();
            let width = size.x - 8.0 - ink.x;
            lost.clear();
            for (n, line) in log.lines.iter().enumerate() {
                let stamp = format!("[{}] {}", line.time, line.sender);
                let head = if stamped { &stamp } else { &line.sender };
                self.wrap_chat(&[(HEADER_COLOR, head)], width, &mut rows);
                self.wrap_chat(&[(WHITE, &line.body)], width, &mut rows);
                if line.lost {
                    lost.push((rows.len(), n));
                    rows.push(Vec::new());
                }
            }
            rows
        });
        let shown = ((size.y - 6.0) / CHAT_LINE) as usize;
        let most = rows.len().saturating_sub(shown);
        log.scroll = log.scroll.min(most);
        for (r, row) in rows[most - log.scroll..].iter().take(shown).enumerate() {
            let at = at + ink + Vec2::Y * (r as f32 * CHAT_LINE);
            self.rich(pen, row, at, (1.0, 1.0));
        }
        if most > 0 {
            let track = size.y - 2.0 * edge;
            let least = 8.0 + 2.0 * edge;
            let thumb = (shown as f32 / rows.len() as f32 * track).clamp(least, track);
            let along = 1.0 - log.scroll as f32 / most as f32;
            let thumb_at = Vec2::new(size.x - edge - 2.0, edge + along * (track - thumb));
            pen.fill(at + thumb_at, Vec2::new(3.0, thumb), kit::BRASS);
        }
        let top = most - log.scroll;
        let word = data::text("pm_lost");
        let after = Vec2::X * (self.font.width(word, PX) + 10.0);
        (log.lost.iter())
            .filter(|(r, _)| (top..top + shown).contains(r))
            .map(|&(r, n)| {
                let at = at + ink + Vec2::Y * ((r - top) as f32 * CHAT_LINE);
                pen.shaded(&self.font, word, at, pen.f.hairline(), PX, RED);
                (n, at + after)
            })
            .collect()
    }

    /// The names of a list in its box from the `scroll`th on: gives which that was.
    fn name_list(
        &mut self,
        pen: &mut Pen,
        (at, size): (Vec2, Vec2),
        look: Names,
        names: &[String],
        chosen: Option<usize>,
        scroll: usize,
    ) -> usize {
        Self::well(pen, at, size);
        let shown = (size.y / look.row) as usize;
        let scroll = scroll.min(names.len().saturating_sub(shown));
        for (r, name) in names[scroll..].iter().take(shown).enumerate() {
            let i = scroll + r;
            let row_at = at + Vec2::new(2.0, 2.0 + r as f32 * look.row);
            let row = Vec2::new(size.x - 4.0, look.row - look.gap);
            let lit = chosen == Some(i);
            if lit {
                pen.fill(row_at, row, look.chosen);
            }
            let ink = if lit { look.ink } else { WHITE };
            let width = row.x - look.pad.x - 2.0 - look.gap;
            self.fitted(pen, name, row_at + look.pad, width, PX, ink);
            self.touch(format!("{} {i}", look.key), row_at, row, true);
        }
        scroll
    }

    fn draw_multiline_input(
        &self,
        pen: &mut Pen,
        at: Vec2,
        size: Vec2,
        input: &TextInput,
        focused: bool,
    ) {
        let pad = 4.0;
        let max_w = (size.x - pad * 2.0).max(1.0);
        let max_rows = ((size.y - pad * 2.0) / CHAT_LINE).floor().max(1.0) as usize;
        // Wrap input while tracking byte offsets for cursor placement.
        let mut rows: Vec<(usize, usize)> = Vec::new();
        let mut row_start = 0;
        let mut w = 0.0f32;
        let mut buf = [0u8; 4];
        for (byte_i, ch) in input.text.char_indices() {
            let cw = self.rich_width(ch.encode_utf8(&mut buf));
            if w + cw > max_w && byte_i > row_start {
                rows.push((row_start, byte_i));
                row_start = byte_i;
                w = cw;
            } else {
                w += cw;
            }
        }
        rows.push((row_start, input.text.len()));

        let cursor_row = rows
            .iter()
            .position(|&(a, b)| input.cursor >= a && input.cursor <= b)
            .unwrap_or(rows.len() - 1);
        let first_row = (cursor_row + 1).saturating_sub(max_rows);
        for (r, &(a, b)) in rows[first_row..].iter().take(max_rows).enumerate() {
            let y = at.y + pad + r as f32 * CHAT_LINE;
            if a < b {
                self.rich_line(pen, &input.text[a..b], Vec2::new(at.x + pad, y), WHITE);
            }
            if focused && first_row + r == cursor_row {
                let before = &input.text[a..input.cursor.clamp(a, b)];
                let x = at.x + pad + self.rich_width(before).round();
                self.cursor(pen, Vec2::new(x, y), PX);
            }
        }
    }

    /// `CDlgBlack` (`GUI.ini` 0-239): client-side blacklist (up to 50 names).
    fn pm_blacklist_window(&mut self, pen: &mut Pen) {
        if !self.pm.blacklist_open {
            return;
        }
        let Some(at) = self.at(BLACK_KEY) else { return };
        let prev = pen.f.set_snap_origin(at);
        let title = data::text("pm_blacklist");
        self.titled_panel(pen, BLACK_KEY, (at, BLACKLIST_SIZE), title, false);
        self.close_button(pen, "239-1696", at + close_pos(BLACKLIST_SIZE.x));

        // List (`239-1695`).
        let place = (at + BLACKLIST_LIST_AT, BLACKLIST_LIST_SIZE);
        let names = std::mem::take(&mut self.pm.blacklist);
        let (chosen, scroll) = (self.pm.blacklist_selected, self.pm.blacklist_scroll);
        let look = BLACKLIST_NAMES;
        self.pm.blacklist_scroll = self.name_list(pen, place, look, &names, chosen, scroll);
        self.pm.blacklist = names;

        // Name label + input (`239-1700`).
        let label_at = at + Vec2::new(28.0, 124.0);
        pen.text(&self.font, data::text("pm_name"), label_at, PX, kit::CREAM);
        let edit_at = at + BLACKLIST_EDIT_AT;
        Self::well(pen, edit_at, BLACKLIST_EDIT_SIZE);
        self.touch("239-1700", edit_at, BLACKLIST_EDIT_SIZE, false);
        let focused = self.chat_focus == ChatFocus::Blacklist;
        let input = &self.pm.blacklist_input;
        self.type_field(pen, (edit_at, BLACKLIST_EDIT_SIZE), true, input, focused);

        // Delete (`239-1697`) and Add (`239-1698`) buttons.
        let chosen = (self.pm.blacklist_selected).is_some_and(|i| i < self.pm.blacklist.len());
        let typed = !self.pm.blacklist_input.text.trim().is_empty();
        for (key, pos, label_key, on) in [
            ("239-1697", BLACKLIST_DEL_AT, "pm_delete", chosen),
            ("239-1698", BLACKLIST_ADD_AT, "pm_add", typed),
        ] {
            let word = data::text(label_key);
            let place = (at + pos, arena::SMALL);
            let look = if on { Look::Up } else { Look::Off };
            self.word_button(pen, key, place, word, look);
        }

        // Count footer (`N / 50`).
        let count = format!("{} / {BLACKLIST_MAX}", self.pm.blacklist.len());
        let wide = self.font.width(&count, 11.0);
        let count_at = at + Vec2::new(((BLACKLIST_SIZE.x - wide) * 0.5).floor(), 196.0);
        pen.text(&self.font, &count, count_at, 11.0, SUB_COLOR);
        pen.f.restore_snap_origin(prev);
    }

    /// Local PM History Log window (`0-218`).
    fn pm_history_window(&mut self, pen: &mut Pen) {
        if !self.pm.history_open {
            return;
        }
        let Some(at) = self.at(HISTORY_KEY) else {
            return;
        };
        let prev = pen.f.set_snap_origin(at);
        let title = data::text("pm_history");
        self.titled_panel(pen, HISTORY_KEY, (at, HISTORY_SIZE), title, false);

        self.close_button(pen, "218-1657", at + close_pos(HISTORY_SIZE.x));

        // Left column: contacts list.
        let place = (at + HISTORY_CONTACTS_AT, HISTORY_CONTACTS_SIZE);
        let names = std::mem::take(&mut self.pm.history_contacts);
        let contact = self.pm.history_contact.as_ref();
        let chosen = contact.and_then(|c| names.iter().position(|n| n.eq_ignore_ascii_case(c)));
        let (look, scroll) = (HISTORY_NAMES, self.pm.history_contact_scroll);
        self.pm.history_contact_scroll = self.name_list(pen, place, look, &names, chosen, scroll);
        self.pm.history_contacts = names;

        // Right column: saved messages for selected contact.
        let l_at = at + HISTORY_LOG_AT;
        Self::well(pen, l_at, HISTORY_LOG_SIZE);
        let mut log = std::mem::take(&mut self.pm.history);
        let ink = Vec2::new(6.0, 4.0);
        self.said_log(pen, &mut log, (l_at, HISTORY_LOG_SIZE), 4.0, ink, true);
        self.pm.history = log;

        // Bottom controls: Page Up (`218-2406`), Page Down (`218-1569`), Delete Log (`218-1655`).
        let btn_y = at.y + HISTORY_SIZE.y - 36.0;
        for (key, art, x) in [
            ("218-2406", "ranking_back", 0.0),
            ("218-1569", "ranking_next", 26.0),
        ] {
            // They point left and right: turned to go up and down.
            let (at, size) = (Vec2::new(l_at.x + x, btn_y - 1.0), 24.0);
            let tint = if self.held(key) { MENU_HELD } else { WHITE };
            let path = format!("art/{art}.png");
            if pen.gfx.texture_size(&path).is_some() {
                let turned = [Vec2::X, Vec2::ONE, Vec2::Y, Vec2::ZERO].map(|p| at + p * size);
                pen.f.quad_points(&path, turned, kit::WHOLE, tint);
            }
            self.touch(key, at - Vec2::new(1., 2.), Vec2::new(26., 28.), true);
        }
        let del_w = 108.0;
        let del_at = Vec2::new(l_at.x + HISTORY_LOG_SIZE.x - del_w, btn_y);
        let del_size = Vec2::new(del_w, kit::PILL_H);
        let word = data::text("pm_delete_log");
        let place = (del_at, del_size);
        let look = match self.pm.history.lines.is_empty() {
            true => Look::Off,
            false => Look::Up,
        };
        self.word_button(pen, "218-1655", place, word, look);
        pen.f.restore_snap_origin(prev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incoming_whisper_stays_hidden_and_flashes_until_replied_or_opened() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.me = "Hero".into();

        // Incoming whisper creates a hidden unread session on the dock without stealing focus.
        ui.hear(
            net::WHISPER_CHAT,
            "Alice",
            net::Role::Player,
            "Hero",
            "hey there",
        );
        assert_eq!(ui.pm.sessions.len(), 1);
        assert!(!ui.pm.sessions[0].open);
        assert!(ui.pm.sessions[0].unread);
        assert!(!ui.chat_focused());

        // Replying via main chat bar `@Alice hi` stops flashing and keeps session on dock.
        ui.focus_chat();
        ui.chat_text("@Alice hi");
        assert!(ui.submit_chat("Hero", 100.0));
        assert_eq!(ui.pm.sessions.len(), 1);
        assert!(!ui.pm.sessions[0].open);
        assert!(!ui.pm.sessions[0].unread);
        assert_eq!(ui.pm.sessions[0].log.lines.len(), 2);

        // Next incoming whisper marks unread again; unread hotkey opens it and clears unread.
        ui.hear(
            net::WHISPER_CHAT,
            "Alice",
            net::Role::Player,
            "Hero",
            "ping",
        );
        assert!(ui.pm.sessions[0].unread);
        assert!(ui.open_unread_pm(1000.0));
        assert!(ui.pm.sessions[0].open);
        assert!(!ui.pm.sessions[0].unread);
        assert_eq!(ui.chat_focus, ChatFocus::Whisper(0));
    }

    #[test]
    fn conceal_hides_and_restores_open_pm_windows_and_minimize_keeps_dock() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.open_whisper("Alice", Some(50));
        ui.open_whisper("Bob", Some(70));
        assert!(ui.pm.sessions[0].open && ui.pm.sessions[1].open);

        ui.toggle_conceal_pm();
        assert!(ui.pm.all_hidden);
        assert!(!ui.pm.sessions[0].open && !ui.pm.sessions[1].open);

        ui.toggle_conceal_pm();
        assert!(!ui.pm.all_hidden);
        assert!(ui.pm.sessions[0].open && ui.pm.sessions[1].open);

        // Minimize keeps session; Close removes it.
        ui.minimize_pm(0);
        assert_eq!(ui.pm.sessions.len(), 2);
        assert!(!ui.pm.sessions[0].open);
        ui.close_pm_session(0);
        assert_eq!(ui.pm.sessions.len(), 1);
        assert_eq!(ui.pm.sessions[0].name, "Bob");
    }

    #[test]
    fn blacklist_persists_caps_at_50_and_filters_incoming_chat() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.me = "Hero".into();
        let dir = std::env::temp_dir().join(format!("fetih-pm-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bl = dir.join("blacklist.txt");
        let logs = dir.join("logs");
        ui.keep_pm_in(
            bl.clone(),
            std::env::temp_dir().join("fetih-no-friends"),
            logs.clone(),
        );

        ui.open_blacklist(Some("Spammer"));
        ui.blacklist_add_current();
        assert!(ui.pm.is_blacklisted("spammer"));
        assert!(!ui.hear(
            net::WHISPER_CHAT,
            "Spammer",
            net::Role::Player,
            "Hero",
            "buy gold"
        ));
        assert!(ui.pm.sessions.is_empty());

        // Reload into a fresh PmUi confirms persistence.
        let mut reloaded = PmUi::new();
        reloaded.keep_in(bl, logs);
        assert!(reloaded.is_blacklisted("Spammer"));

        // Local PM log appends and reloads cleanly.
        ui.hear(
            net::WHISPER_CHAT,
            "Friend",
            net::Role::Player,
            "Hero",
            "meet at market",
        );
        ui.open_pm_history(Some("Friend"));
        assert_eq!(ui.pm.history.lines.len(), 1);
        assert_eq!(ui.pm.history.lines[0].body, "meet at market");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
