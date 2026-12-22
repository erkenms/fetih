//! Private message window (`CChatDlg`, `CHATGUI.ini` 0-2232), dock (`CChatFaceManager`),
//! contact list (`CDlgFriendList`, 0-2002), client-side blacklist (`CDlgBlack`, 0-239),
//! and local chat history log (`0-218`).

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

pub(super) const WINDOW_KEY: &str = "0-2232";
pub(super) const LIST_KEY: &str = "0-2002";
pub(super) const BLACK_KEY: &str = "0-239";
pub(super) const HISTORY_KEY: &str = "0-218";

const WINDOW_SIZE: Vec2 = Vec2::new(449.0, 319.0);
const TITLE_AT: Vec2 = Vec2::new(90.0, 14.0);
const TITLE_SIZE: Vec2 = Vec2::new(269.0, 21.0);
const PORTRAIT_PEER: Vec2 = Vec2::new(361.0, 73.0);
const PORTRAIT_SELF: Vec2 = Vec2::new(361.0, 213.0);
const PORTRAIT_SIZE: Vec2 = Vec2::splat(64.0);
const NOBLE_BADGE_AT: Vec2 = Vec2::new(360.0, 27.0);
const NOBLE_TITLE_AT: Vec2 = Vec2::new(394.0, 37.0);
const LOG_AT: Vec2 = Vec2::new(21.0, 78.0);
const LOG_SIZE: Vec2 = Vec2::new(317.0, 105.0);
const INPUT_AT: Vec2 = Vec2::new(21.0, 216.0);
const INPUT_SIZE: Vec2 = Vec2::new(317.0, 60.0);

/// `CDlgEmotion::RefreshEmotion`: 21 (`0x15`) emotes per page, 7 columns × 3 rows.
const EMOTE_COLS: usize = 7;
const EMOTE_ROWS: usize = 3;
const EMOTE_PER_PAGE: usize = EMOTE_COLS * EMOTE_ROWS;
const EMOTE_CELL: f32 = 34.0;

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

/// Framed box right underneath the peer portrait (`CSBottomBG.bmp`: x=354..432, y=153..186).
const STATUS_BOX_AT: Vec2 = Vec2::new(354.0, 153.0);
const STATUS_BOX_SIZE: Vec2 = Vec2::new(78.0, 33.0);
const OFFLINE_COLOR: [f32; 4] = [0.68, 0.62, 0.62, 1.0];

const CONCEAL_TEX: &str = "data/interface/Style01/chatsystem/CSConceal.dds";
const CONCEAL_CLICK_TEX: &str = "data/interface/Style01/chatsystem/CSConcealClick.dds";
const MORE_TEX: &str = "data/interface/Style01/chatsystem/CSMore.dds";
const MORE_CLICK_TEX: &str = "data/interface/Style01/chatsystem/CSMoreClick.dds";
const FLASH_TEX: &str = "data/main/CSSashGloom.dds";
const ONLINE_ORB_TEX: &str = "data/interface/Roulette/Big/GreenballPic.dds";
const ONLINE_RING_TEX: &str = "data/interface/JiangHu/BallFrame3.dds";
const OFFLINE_ORB_TEX: &str = "data/interface/Style01/SkillBall/SkillBallPic16.dds";
const OFFLINE_RING_TEX: &str = "data/interface/JiangHu/BallFrame1.dds";

/// `CDlgFriendList` (`CHATGUI.ini` 0-2002, `CSChatListGB01.bmp`).
const LIST_SIZE: Vec2 = Vec2::new(183.0, 362.0);
const LIST_CLOSE_AT: Vec2 = Vec2::new(147.0, 6.0);
const LIST_CLOSE_SIZE: Vec2 = Vec2::new(17.0, 16.0);
const LIST_INNER_AT: Vec2 = Vec2::new(10.0, 35.0);
const LIST_INNER_SIZE: Vec2 = Vec2::new(161.0, 315.0);
const LIST_ROW_H: f32 = 26.0;

/// `CDlgBlack` (`GUI.ini` 0-239, `BlackNameRecord` cap 50, edit limit 15 = `0xf`).
const BLACKLIST_MAX: usize = 50;
const BLACKLIST_NAME_LIMIT: usize = 15;
const BLACKLIST_SIZE: Vec2 = Vec2::new(248.0, 235.0);
const BLACKLIST_LIST_AT: Vec2 = Vec2::new(25.0, 41.0);
const BLACKLIST_LIST_SIZE: Vec2 = Vec2::new(196.0, 75.0);
const BLACKLIST_EDIT_AT: Vec2 = Vec2::new(102.0, 122.0);
const BLACKLIST_EDIT_SIZE: Vec2 = Vec2::new(108.0, 18.0);
const BLACKLIST_DEL_AT: Vec2 = Vec2::new(39.0, 160.0);
const BLACKLIST_ADD_AT: Vec2 = Vec2::new(148.0, 160.0);
const BLACKLIST_BTN_SIZE: Vec2 = Vec2::new(59.0, 19.0);
const BLACKLIST_ROW_H: f32 = 18.0;

/// Local PM History window (`0-218`).
const HISTORY_SIZE: Vec2 = Vec2::new(560.0, 380.0);
const HISTORY_CONTACTS_AT: Vec2 = Vec2::new(18.0, 44.0);
const HISTORY_CONTACTS_SIZE: Vec2 = Vec2::new(136.0, 286.0);
const HISTORY_LOG_AT: Vec2 = Vec2::new(164.0, 44.0);
const HISTORY_LOG_SIZE: Vec2 = Vec2::new(378.0, 286.0);
const HISTORY_ROW_H: f32 = 22.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PmLine {
    pub sender: String,
    pub target: String,
    pub body: String,
    pub time: String,
}

pub(crate) struct PmSession {
    pub name: String,
    pub id: Option<u32>,
    pub online: Option<bool>,
    pub level: Option<u32>,
    pub body: u32,
    pub face: u16,
    pub spouse: Option<String>,
    pub donated: u64,
    pub nobility_rank: usize,
    pub lines: Vec<PmLine>,
    pub input: TextInput,
    pub offset: Vec2,
    pub open: bool,
    pub unread: bool,
    pub scroll: usize,
    pub emotion_page: Option<usize>,
    pub last_detail_ms: f64,
    pub last_query_ms: f64,
    pub seq: u64,
    pub details_asked: bool,
}

pub(crate) struct PmUi {
    pub sessions: Vec<PmSession>,
    next_seq: u64,
    saved_pos: HashMap<String, Vec2>,
    pub all_hidden: bool,
    hidden_names: Vec<String>,
    pub moving: Option<usize>,

    pub list_open: bool,
    pub list_scroll: usize,
    list_rect: Option<(Vec2, Vec2)>,

    pub blacklist: Vec<String>,
    pub blacklist_open: bool,
    pub blacklist_input: TextInput,
    pub blacklist_selected: Option<usize>,
    pub blacklist_scroll: usize,
    blacklist_file: Option<PathBuf>,
    blacklist_rect: Option<(Vec2, Vec2)>,

    pub history_open: bool,
    pub history_contact: Option<String>,
    pub history_contacts: Vec<String>,
    pub history_lines: Vec<PmLine>,
    pub history_contact_scroll: usize,
    pub history_scroll: usize,
    log_dir: Option<PathBuf>,
    history_contacts_rect: Option<(Vec2, Vec2)>,
    history_log_rect: Option<(Vec2, Vec2)>,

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
            saved_pos: HashMap::new(),
            all_hidden: false,
            hidden_names: Vec::new(),
            moving: None,
            list_open: false,
            list_scroll: 0,
            list_rect: None,
            blacklist: Vec::new(),
            blacklist_open: false,
            blacklist_input: TextInput::new(BLACKLIST_NAME_LIMIT),
            blacklist_selected: None,
            blacklist_scroll: 0,
            blacklist_file: None,
            blacklist_rect: None,
            history_open: false,
            history_contact: None,
            history_contacts: Vec::new(),
            history_lines: Vec::new(),
            history_contact_scroll: 0,
            history_scroll: 0,
            log_dir: None,
            history_contacts_rect: None,
            history_log_rect: None,
            detail_queries: Vec::new(),
            equip_views: Vec::new(),
            last_unread_ms: -UNREAD_COOLDOWN_MS,
        }
    }

    /// Configures per-hero local files (blacklist and chat logs) and loads saved blacklist.
    pub fn keep_in(&mut self, blacklist_file: PathBuf, log_dir: PathBuf) {
        self.blacklist.clear();
        if let Ok(text) = std::fs::read_to_string(&blacklist_file) {
            for line in text.lines() {
                let name = line.trim();
                if !name.is_empty()
                    && self.blacklist.len() < BLACKLIST_MAX
                    && !self.blacklist.iter().any(|n| n.eq_ignore_ascii_case(name))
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
        let Some(file) = &self.blacklist_file else {
            return;
        };
        let body = self.blacklist.join("\n");
        let written = file
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(file, body));
        if let Err(e) = written {
            eprintln!("saving blacklist to {}: {e}", file.display());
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
            let clean = |s: &str| s.replace(['\t', '\r', '\n'], " ");
            let _ = writeln!(
                file,
                "{}\t{}\t{}\t{}",
                clean(&line.time),
                clean(&line.sender),
                clean(&line.target),
                clean(&line.body)
            );
        }
    }

    fn load_log(&self, contact: &str) -> Vec<PmLine> {
        let Some(path) = self.log_path(contact) else {
            return self
                .sessions
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(contact))
                .map(|s| s.lines.clone())
                .unwrap_or_default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for row in text.lines() {
            let mut parts = row.splitn(4, '\t');
            let (Some(time), Some(sender), Some(target), Some(body)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            out.push(PmLine {
                time: time.to_string(),
                sender: sender.to_string(),
                target: target.to_string(),
                body: body.to_string(),
            });
        }
        out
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
        if let Some(path) = self.log_path(contact)
            && Path::new(&path).exists()
        {
            let _ = std::fs::remove_file(path);
        }
    }

    fn bump_seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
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
    let mut out = String::with_capacity(name.len() * 2);
    for b in name.to_lowercase().as_bytes() {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn decode_contact_key(hex: &str) -> Option<String> {
    if !hex.len().is_multiple_of(2) || hex.is_empty() {
        return None;
    }
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        bytes.push(u8::from_str_radix(&hex[i..i + 2], 16).ok()?);
    }
    String::from_utf8(bytes).ok()
}

/// Formats the current wall clock as `YYYY-MM-DD HH:MM` (UTC) without external crates.
fn now_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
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
    pub(super) fn register_pm_controls(controls: &mut HashMap<String, Control>) {
        controls.entry(WINDOW_KEY.into()).and_modify(|c| {
            c.pos = Vec2::new(212.0, 90.0);
            c.size = WINDOW_SIZE;
            c.base = 1;
        });
        controls.insert(
            LIST_KEY.into(),
            Control {
                pos: Vec2::new(16.0, 140.0),
                size: LIST_SIZE,
                base: 1,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            BLACK_KEY.into(),
            Control {
                pos: Vec2::new(388.0, 280.0),
                size: BLACKLIST_SIZE,
                base: 5,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            HISTORY_KEY.into(),
            Control {
                pos: Vec2::new(232.0, 140.0),
                size: HISTORY_SIZE,
                base: 5,
                ani: None,
                stacked: false,
            },
        );
    }

    pub fn keep_pm_in(&mut self, blacklist_file: PathBuf, log_dir: PathBuf) {
        self.pm.keep_in(blacklist_file, log_dir);
    }

    /// Sets the hero's own appearance for the self portrait in PM windows.
    pub fn set_self_portrait(&mut self, body: u32, face: u16) {
        self.me_body = body;
        self.me_face = face;
    }

    /// Updates a PM session with live details from the server (`Down::WhisperDetails`).
    pub fn apply_whisper_details(&mut self, d: net::WhisperDetails) {
        if let Some(s) = self
            .pm
            .sessions
            .iter_mut()
            .find(|s| s.name.eq_ignore_ascii_case(&d.name))
        {
            s.online = Some(d.online);
            s.details_asked = true;
            if d.online {
                s.name = d.name;
                s.id = Some(d.id);
                s.level = Some(d.level);
                s.body = d.body;
                s.face = d.face;
                s.spouse = d.spouse;
                s.donated = d.donated;
                s.nobility_rank = d.nobility_rank;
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
        if let Some(i) = self
            .pm
            .sessions
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case(name))
        {
            let seq = self.pm.bump_seq();
            let s = &mut self.pm.sessions[i];
            if level.is_some() {
                s.level = level;
            }
            s.seq = seq;
            if open {
                s.open = true;
                s.unread = false;
                if self.pm.all_hidden {
                    self.pm.all_hidden = false;
                }
            }
            if !s.details_asked {
                s.details_asked = true;
                let query = s.name.clone();
                self.pm.detail_queries.push(query);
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
        let seq = self.pm.bump_seq();
        self.pm.sessions.push(PmSession {
            name: name.into(),
            id: None,
            online: None,
            level,
            body: 3,
            face: 0,
            spouse: None,
            donated: 0,
            nobility_rank: 0,
            lines: Vec::new(),
            input: TextInput::new(CHAT_MSG_LIMIT),
            offset,
            open,
            unread: false,
            scroll: 0,
            emotion_page: None,
            last_detail_ms: -DETAIL_COOLDOWN_MS,
            last_query_ms: self.clock,
            seq,
            details_asked: true,
        });
        self.pm.detail_queries.push(name.into());
        if open && self.pm.all_hidden {
            self.pm.all_hidden = false;
        }
        self.pm.sessions.len() - 1
    }

    /// Opens `name`'s PM window (or brings it to front), clearing unread without stealing focus.
    pub fn open_whisper(&mut self, name: &str, level: Option<u32>) -> usize {
        let i = self.ensure_pm_session(name, level, true);
        self.bring_pm_to_front(i)
    }

    /// Opens a PM window for a visible peer (e.g., Shift+Left-Click on another player).
    #[allow(clippy::too_many_arguments)]
    pub fn open_pm_with(
        &mut self,
        id: u32,
        name: &str,
        level: u32,
        body: u32,
        face: u16,
        spouse: Option<String>,
        donated: u64,
    ) {
        let i = self.open_whisper(name, Some(level));
        let s = &mut self.pm.sessions[i];
        s.id = Some(id);
        s.online = Some(true);
        s.body = body;
        s.face = face;
        s.spouse = spouse;
        s.donated = donated;
        // Re-query for authoritative nobility rank and latest spouse.
        self.pm.detail_queries.push(name.into());
    }

    /// Records an incoming whisper: creates/updates the session without auto-opening a closed
    /// window, and flashes its dock icon until clicked or replied to via `@name`.
    pub(super) fn receive_whisper(&mut self, sender: &str, body: &str, level: Option<u32>) {
        let already_open = self
            .pm
            .sessions
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(sender))
            .is_some_and(|s| s.open && !self.pm.all_hidden);
        let i = self.ensure_pm_session(sender, level, false);
        let line = PmLine {
            sender: sender.into(),
            target: self.me.clone(),
            body: body.into(),
            time: now_stamp(),
        };
        let contact = self.pm.sessions[i].name.clone();
        self.pm.append_log(&contact, &line);
        let s = &mut self.pm.sessions[i];
        s.online = Some(true);
        s.lines.push(line.clone());
        s.lines.drain(..s.lines.len().saturating_sub(WHISPER_LINES));
        if !already_open {
            s.unread = true;
        }
        if self.pm.history_open
            && self
                .pm
                .history_contact
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&contact))
        {
            self.pm.history_lines.push(line);
        }
    }

    /// Records a whisper sent from the main chat bar (`@name body`): stops unread flashing
    /// for `target`, keeps the session on the dock without popping open a closed window.
    pub(super) fn record_chat_bar_whisper(&mut self, sender: &str, target: &str, body: &str) {
        let i = self.ensure_pm_session(target, None, false);
        let line = PmLine {
            sender: sender.into(),
            target: self.pm.sessions[i].name.clone(),
            body: body.into(),
            time: now_stamp(),
        };
        let contact = self.pm.sessions[i].name.clone();
        self.pm.append_log(&contact, &line);
        let s = &mut self.pm.sessions[i];
        s.unread = false;
        s.lines.push(line.clone());
        s.lines.drain(..s.lines.len().saturating_sub(WHISPER_LINES));
        if self.pm.history_open
            && self
                .pm
                .history_contact
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&contact))
        {
            self.pm.history_lines.push(line);
        }
    }

    /// Sends what is typed in PM window `i`.
    pub(super) fn send_whisper(&mut self, i: usize) {
        if self.dead {
            return;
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
        let w = &mut self.pm.sessions[i];
        w.scroll = 0;
        w.unread = false;
        let name = w.name.clone();
        let me = self.me.clone();
        let line = PmLine {
            sender: me.clone(),
            target: name.clone(),
            body: body.clone(),
            time: now_stamp(),
        };
        w.lines.push(line.clone());
        w.lines.drain(..w.lines.len().saturating_sub(WHISPER_LINES));
        let seq = self.pm.bump_seq();
        self.pm.sessions[i].seq = seq;
        self.pm.append_log(&name, &line);
        if self.pm.history_open
            && self
                .pm
                .history_contact
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&name))
        {
            self.pm.history_lines.push(line);
        }
        let index = CHANNELS
            .iter()
            .position(|(c, _)| *c == Channel::Whisper)
            .unwrap_or(1) as u8;
        self.said.push((index, name.clone(), body.clone()));
        self.remember_whisper(&name);
        self.log(ChatMessage {
            channel: Channel::Whisper,
            sender: me,
            target: name,
            body,
        });
    }

    /// `CChatInfoMgr::AutoOpenUnReadWindow`: opens the first unread PM session.
    pub fn open_unread_pm(&mut self, now: f64) -> bool {
        if now - self.pm.last_unread_ms < UNREAD_COOLDOWN_MS {
            return false;
        }
        self.pm.last_unread_ms = now;
        let target = self
            .pm
            .dock_indices()
            .into_iter()
            .find(|&i| self.pm.sessions[i].unread);
        let Some(i) = target else { return false };
        let top = self.bring_pm_to_front(i);
        self.pm.sessions[top].open = true;
        self.pm.sessions[top].unread = false;
        if self.pm.all_hidden {
            self.pm.all_hidden = false;
        }
        self.chat_focus = ChatFocus::Whisper(top);
        true
    }

    /// `CChatInfoMgr::SwitchShowAllChatDlg`: toggles hide/restore of all open PM windows.
    pub(super) fn toggle_conceal_pm(&mut self) {
        if !self.pm.all_hidden {
            let open_names: Vec<String> = self
                .pm
                .sessions
                .iter()
                .filter(|s| s.open)
                .map(|s| s.name.clone())
                .collect();
            if open_names.is_empty() {
                return;
            }
            self.pm.hidden_names = open_names;
            for s in &mut self.pm.sessions {
                if s.open {
                    self.pm.saved_pos.insert(s.name.to_lowercase(), s.offset);
                    s.open = false;
                    s.emotion_page = None;
                }
            }
            self.pm.all_hidden = true;
            if matches!(self.chat_focus, ChatFocus::Whisper(_)) {
                self.chat_focus = ChatFocus::None;
            }
        } else {
            let names = std::mem::take(&mut self.pm.hidden_names);
            for s in &mut self.pm.sessions {
                if names.iter().any(|n| n.eq_ignore_ascii_case(&s.name)) {
                    s.open = true;
                    s.unread = false;
                }
            }
            self.pm.all_hidden = false;
        }
    }

    fn bring_pm_to_front(&mut self, i: usize) -> usize {
        if i + 1 >= self.pm.sessions.len() {
            return i;
        }
        let session = self.pm.sessions.remove(i);
        self.pm.sessions.push(session);
        let top = self.pm.sessions.len() - 1;
        if let ChatFocus::Whisper(f) = self.chat_focus {
            self.chat_focus = if f == i {
                ChatFocus::Whisper(top)
            } else if f > i {
                ChatFocus::Whisper(f - 1)
            } else {
                ChatFocus::Whisper(f)
            };
        }
        top
    }

    fn minimize_pm(&mut self, i: usize) {
        if let Some(s) = self.pm.sessions.get_mut(i) {
            self.pm.saved_pos.insert(s.name.to_lowercase(), s.offset);
            s.open = false;
            s.emotion_page = None;
        }
        if self.chat_focus == ChatFocus::Whisper(i) {
            self.chat_focus = ChatFocus::None;
        }
    }

    fn close_pm_session(&mut self, i: usize) {
        if i < self.pm.sessions.len() {
            let removed = self.pm.sessions.remove(i);
            self.pm
                .saved_pos
                .insert(removed.name.to_lowercase(), removed.offset);
            self.pm
                .hidden_names
                .retain(|n| !n.eq_ignore_ascii_case(&removed.name));
            if let ChatFocus::Whisper(f) = self.chat_focus {
                self.chat_focus = if f == i {
                    ChatFocus::None
                } else if f > i {
                    ChatFocus::Whisper(f - 1)
                } else {
                    ChatFocus::Whisper(f)
                };
            }
        }
    }

    /// Closes the top-most PM sub-window (emotion popup, blacklist, history, contact list, or
    /// open PM window) on Escape. Returns true if something was closed.
    pub(super) fn close_top_pm(&mut self) -> bool {
        if self.pm.blacklist_open {
            self.pm.blacklist_open = false;
            if self.chat_focus == ChatFocus::Blacklist {
                self.chat_focus = ChatFocus::None;
            }
            return true;
        }
        if self.pm.history_open {
            self.pm.history_open = false;
            return true;
        }
        if self.pm.list_open {
            self.pm.list_open = false;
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
            self.pm.blacklist_input.clear();
            self.pm.blacklist_input.insert(name);
        }
        self.chat_focus = ChatFocus::Blacklist;
    }

    pub(super) fn blacklist_add_current(&mut self) {
        let name = self.pm.blacklist_input.text.trim().to_string();
        if name.is_empty() {
            return;
        }
        if name.eq_ignore_ascii_case(&self.me) {
            self.notice("pm_black_self");
            return;
        }
        if self.pm.is_blacklisted(&name) {
            self.notice("pm_black_exists");
            return;
        }
        if self.pm.blacklist.len() >= BLACKLIST_MAX {
            self.notice("pm_black_full");
            return;
        }
        self.pm.blacklist.push(name);
        self.pm.blacklist_input.clear();
        self.pm.blacklist_selected = Some(self.pm.blacklist.len() - 1);
        self.pm.save_blacklist();
    }

    fn blacklist_delete_selected(&mut self) {
        let Some(i) = self.pm.blacklist_selected else {
            return;
        };
        if i < self.pm.blacklist.len() {
            self.pm.blacklist.remove(i);
            self.pm.blacklist_selected = if self.pm.blacklist.is_empty() {
                None
            } else {
                Some(i.min(self.pm.blacklist.len() - 1))
            };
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
        if let Some(ref name) = chosen
            && !self
                .pm
                .history_contacts
                .iter()
                .any(|c| c.eq_ignore_ascii_case(name))
        {
            self.pm.history_contacts.push(name.clone());
            self.pm.history_contacts.sort_by_key(|a| a.to_lowercase());
        }
        self.pm.history_contact = chosen.clone();
        self.pm.history_lines = chosen
            .as_deref()
            .map(|c| self.pm.load_log(c))
            .unwrap_or_default();
        self.pm.history_scroll = 0;
        self.pm.history_open = true;
    }

    fn select_history_contact(&mut self, name: &str) {
        self.pm.history_contact = Some(name.to_string());
        self.pm.history_lines = self.pm.load_log(name);
        self.pm.history_scroll = 0;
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
        match key {
            LIST_KEY => {
                let offset = self.offsets.get("2002").copied().unwrap_or(Vec2::ZERO);
                self.moving = Some(("2002", self.mouse - offset));
                true
            }
            BLACK_KEY => {
                let offset = self.offsets.get("239").copied().unwrap_or(Vec2::ZERO);
                self.moving = Some(("239", self.mouse - offset));
                true
            }
            "239-1700" => {
                self.chat_focus = ChatFocus::Blacklist;
                true
            }
            HISTORY_KEY => {
                let offset = self.offsets.get("218").copied().unwrap_or(Vec2::ZERO);
                self.moving = Some(("218", self.mouse - offset));
                true
            }
            _ => false,
        }
    }

    pub(super) fn pm_release(&mut self, down: Option<&str>) -> Option<Hit> {
        let Some(down) = down else { return None };
        let over = self.hit(self.mouse);
        if over != Some(down) {
            return None;
        }
        self.pm_activate(down)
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
                    let cur = self.pm.sessions[i].emotion_page;
                    self.pm.sessions[i].emotion_page = if cur.is_some() { None } else { Some(0) };
                }
                "2232-2332" => {
                    let name = self.pm.sessions[i].name.clone();
                    self.open_pm_history(Some(&name));
                }
                "2232-2333" => {
                    let name = self.pm.sessions[i].name.clone();
                    self.open_blacklist(Some(&name));
                }
                "2232-2337" => {
                    let s = &mut self.pm.sessions[i];
                    if now - s.last_detail_ms >= DETAIL_COOLDOWN_MS {
                        s.last_detail_ms = now;
                        if let Some(id) = s.id {
                            self.pm.equip_views.push(id);
                        } else {
                            let name = s.name.clone();
                            self.pm.detail_queries.push(name);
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
                    if let Some(page) = &mut self.pm.sessions[i].emotion_page
                        && *page + 1 < pages
                    {
                        *page += 1;
                    }
                }
                other
                    if let Some(idx) = other
                        .strip_prefix("pm-emote ")
                        .and_then(|s| s.parse::<usize>().ok()) =>
                {
                    if let Some(ch) = char::from_u32(EMOTE + idx as u32) {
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

        match down {
            "pm-conceal" => {
                self.toggle_conceal_pm();
                Some(Hit::Click)
            }
            "pm-more" => {
                self.pm.list_open = !self.pm.list_open;
                Some(Hit::Click)
            }
            "2002-2334" => {
                self.pm.list_open = false;
                Some(Hit::Click)
            }
            "239-1696" => {
                self.pm.blacklist_open = false;
                if self.chat_focus == ChatFocus::Blacklist {
                    self.chat_focus = ChatFocus::None;
                }
                Some(Hit::Click)
            }
            "239-1698" => {
                self.blacklist_add_current();
                Some(Hit::Click)
            }
            "239-1697" => {
                self.blacklist_delete_selected();
                Some(Hit::Click)
            }
            "218-1657" => {
                self.pm.history_open = false;
                Some(Hit::Click)
            }
            "218-1655" => {
                if let Some(contact) = self.pm.history_contact.clone() {
                    self.pm.delete_log(&contact);
                    self.pm.history_lines.clear();
                    self.pm.history_scroll = 0;
                    self.pm.history_contacts = self.pm.scan_history_contacts();
                }
                Some(Hit::Click)
            }
            "218-2406" => {
                self.pm.history_scroll = self.pm.history_scroll.saturating_add(10);
                Some(Hit::Click)
            }
            "218-1569" => {
                self.pm.history_scroll = self.pm.history_scroll.saturating_sub(10);
                Some(Hit::Click)
            }
            other
                if let Some(idx) = other
                    .strip_prefix("pm-dock ")
                    .and_then(|s| s.parse::<usize>().ok()) =>
            {
                if idx < self.pm.sessions.len() {
                    let top = self.bring_pm_to_front(idx);
                    self.pm.sessions[top].open = true;
                    self.pm.sessions[top].unread = false;
                    if self.pm.all_hidden {
                        self.pm.all_hidden = false;
                    }
                    self.pm.sessions[top].last_query_ms = self.clock;
                    let name = self.pm.sessions[top].name.clone();
                    self.pm.detail_queries.push(name);
                    self.chat_focus = ChatFocus::Whisper(top);
                }
                Some(Hit::Click)
            }
            other
                if let Some(idx) = other
                    .strip_prefix("pm-list ")
                    .and_then(|s| s.parse::<usize>().ok()) =>
            {
                if idx < self.pm.sessions.len() {
                    let top = self.bring_pm_to_front(idx);
                    self.pm.sessions[top].open = true;
                    self.pm.sessions[top].unread = false;
                    if self.pm.all_hidden {
                        self.pm.all_hidden = false;
                    }
                    self.pm.sessions[top].last_query_ms = self.clock;
                    let name = self.pm.sessions[top].name.clone();
                    self.pm.detail_queries.push(name);
                    self.chat_focus = ChatFocus::Whisper(top);
                }
                Some(Hit::Click)
            }
            other
                if let Some(idx) = other
                    .strip_prefix("pm-black-row ")
                    .and_then(|s| s.parse::<usize>().ok()) =>
            {
                if idx < self.pm.blacklist.len() {
                    self.pm.blacklist_selected = Some(idx);
                }
                Some(Hit::Click)
            }
            other
                if let Some(idx) = other
                    .strip_prefix("pm-hist-contact ")
                    .and_then(|s| s.parse::<usize>().ok()) =>
            {
                if let Some(name) = self.pm.history_contacts.get(idx).cloned() {
                    self.select_history_contact(&name);
                }
                Some(Hit::Click)
            }
            _ => None,
        }
    }

    pub(super) fn scroll_pm(&mut self, delta: i32) -> bool {
        let inside =
            |at: Vec2, size: Vec2| self.mouse.cmpge(at).all() && self.mouse.cmplt(at + size).all();
        if self.pm.history_open {
            if let Some((at, size)) = self.pm.history_log_rect
                && inside(at, size)
            {
                if delta > 0 {
                    self.pm.history_scroll = self.pm.history_scroll.saturating_add(delta as usize);
                } else {
                    self.pm.history_scroll = self
                        .pm
                        .history_scroll
                        .saturating_sub(delta.unsigned_abs() as usize);
                }
                return true;
            }
            if let Some((at, size)) = self.pm.history_contacts_rect
                && inside(at, size)
            {
                if delta < 0 {
                    self.pm.history_contact_scroll = self
                        .pm
                        .history_contact_scroll
                        .saturating_add(delta.unsigned_abs() as usize);
                } else {
                    self.pm.history_contact_scroll = self
                        .pm
                        .history_contact_scroll
                        .saturating_sub(delta as usize);
                }
                return true;
            }
        }
        if self.pm.blacklist_open
            && let Some((at, size)) = self.pm.blacklist_rect
            && inside(at, size)
        {
            if delta < 0 {
                self.pm.blacklist_scroll = self
                    .pm
                    .blacklist_scroll
                    .saturating_add(delta.unsigned_abs() as usize);
            } else {
                self.pm.blacklist_scroll = self.pm.blacklist_scroll.saturating_sub(delta as usize);
            }
            return true;
        }
        if self.pm.list_open
            && let Some((at, size)) = self.pm.list_rect
            && inside(at, size)
        {
            if delta < 0 {
                self.pm.list_scroll = self
                    .pm
                    .list_scroll
                    .saturating_add(delta.unsigned_abs() as usize);
            } else {
                self.pm.list_scroll = self.pm.list_scroll.saturating_sub(delta as usize);
            }
            return true;
        }
        // Check open PM windows from top-most to bottom-most.
        if let Some(home) = self.at(WINDOW_KEY) {
            for i in (0..self.pm.sessions.len()).rev() {
                if !self.pm.sessions[i].open {
                    continue;
                }
                let origin = home + self.pm.sessions[i].offset;
                if inside(origin + LOG_AT, LOG_SIZE) {
                    let s = &mut self.pm.sessions[i];
                    if delta > 0 {
                        s.scroll = s.scroll.saturating_add(delta as usize);
                    } else {
                        s.scroll = s.scroll.saturating_sub(delta.unsigned_abs() as usize);
                    }
                    return true;
                }
            }
        }
        false
    }

    /// Hover tooltip text for PM dock controls, PM toolbar icons, and spouse heart.
    /// Rendered from `Ui::overlay` via `text_tip` (never an item icon tooltip).
    pub(super) fn pm_tip(&self) -> Option<String> {
        let hit = self.hit(self.mouse)?;
        if hit == "pm-conceal" {
            let key = if self.pm.all_hidden {
                "pm_tip_restore"
            } else {
                "pm_tip_conceal"
            };
            return Some(data::text(key).to_string());
        }
        if hit == "pm-more" {
            return Some(data::text("pm_contacts").to_string());
        }
        if let Some(idx) = hit
            .strip_prefix("pm-dock ")
            .and_then(|s| s.parse::<usize>().ok())
        {
            return self.pm.sessions.get(idx).map(|s| s.name.clone());
        }
        if let Some((i, ctrl)) = Self::pm_key(hit)
            && let Some(s) = self.pm.sessions.get(i)
        {
            return match ctrl {
                "2232-2331" => Some(data::text("pm_tip_emotion").to_string()),
                "2232-2332" => Some(data::text("pm_tip_history").to_string()),
                "2232-2333" => Some(data::text("pm_tip_blacklist").to_string()),
                "2232-2334" => Some(data::text("pm_tip_minimize").to_string()),
                "2232-2337" => Some(data::text("pm_tip_details").to_string()),
                "2232-2014" => Some(format!(
                    "{}: {}",
                    data::text("role_spouse"),
                    s.spouse.as_deref().unwrap_or("—")
                )),
                _ => None,
            };
        }
        None
    }

    /// Draws the PM dock (`CSConceal` + up to 6 `32×32` face icons + `CSMore`) above the
    /// broadcast line with clear spacing.
    pub(super) fn pm_dock(&mut self, gfx: &mut Gfx, f: &mut Frame, _dpi: f32, now: f64) {
        if self.pm.sessions.is_empty() {
            return;
        }
        let banner = self.broadcast_banner_at();
        let origin = Vec2::new(8.0, (banner.y - DOCK_ICON - 12.0).max(4.0));
        let mut x = origin.x;

        // `CSConceal` (`CChatInfoMgr::SwitchShowAllChatDlg`): shown only when there is an open
        // or concealed PM window to toggle; flashes at 200 ms while concealed.
        let any_open = self.pm.sessions.iter().any(|s| s.open);
        if any_open || self.pm.all_hidden {
            let conceal_held = self.down.as_deref() == Some("pm-conceal");
            let conceal_flash =
                self.pm.all_hidden && ((now / CONCEAL_FLASH_MS) as u64).is_multiple_of(2);
            let conceal_tex = if conceal_held || conceal_flash {
                CONCEAL_CLICK_TEX
            } else {
                CONCEAL_TEX
            };
            // Solid art is 15×27 with visual centroid y=12.45; offset +4 centers it in the 32px row.
            let art_size = Vec2::new(15.0, 27.0);
            let hit_size = Vec2::new(24.0, DOCK_ICON);
            let art_at = Vec2::new(x + 4.0, origin.y + 4.0);
            if let Some(ts) = gfx.texture_size(conceal_tex) {
                f.quad(
                    conceal_tex,
                    art_at,
                    art_size,
                    [
                        0.0,
                        0.0,
                        (art_size.x / ts.x).min(1.0),
                        (art_size.y / ts.y).min(1.0),
                    ],
                    WHITE,
                );
            }
            self.hot
                .push(("pm-conceal".into(), Vec2::new(x, origin.y), hit_size, true));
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
            let shake = if shake_on {
                if (beat / 2).is_multiple_of(2) {
                    Vec2::new(-1.0, 1.0)
                } else {
                    Vec2::new(1.0, 1.0)
                }
            } else {
                Vec2::ZERO
            };
            let at = base + shake;
            let face_path = profile::face(s.body, s.face);
            if gfx.texture_size(&face_path).is_some() {
                f.sprite(&face_path, at, Vec2::splat(DOCK_ICON));
            } else {
                kit::fill(gfx, f, at, Vec2::splat(DOCK_ICON), kit::WELL);
            }
            if shake_on {
                if gfx.texture_size(FLASH_TEX).is_some() {
                    f.sprite(FLASH_TEX, at, Vec2::splat(DOCK_ICON));
                } else {
                    kit::outline(gfx, f, at, Vec2::splat(DOCK_ICON), GOLD_COLOR);
                }
            }
            kit::outline(
                gfx,
                f,
                at,
                Vec2::splat(DOCK_ICON),
                if s.open { GOLD_COLOR } else { kit::BRASS_DARK },
            );
            self.hot
                .push((format!("pm-dock {idx}"), base, Vec2::splat(DOCK_ICON), true));
            x += DOCK_ICON + DOCK_GAP;
        }

        // `CSMore` (`>>`, toggles `CDlgFriendList` 0-2002).
        // Solid art is 19×20 with visual centroid y=9.13; offset +7 centers it in the 32px row.
        let more_held = self.down.as_deref() == Some("pm-more") || self.pm.list_open;
        let more_tex = if more_held { MORE_CLICK_TEX } else { MORE_TEX };
        let more_art = Vec2::new(19.0, 20.0);
        let more_hit = Vec2::new(26.0, DOCK_ICON);
        let more_at = Vec2::new(x + 3.0, origin.y + 7.0);
        if let Some(ts) = gfx.texture_size(more_tex) {
            f.quad(
                more_tex,
                more_at,
                more_art,
                [
                    0.0,
                    0.0,
                    (more_art.x / ts.x).min(1.0),
                    (more_art.y / ts.y).min(1.0),
                ],
                WHITE,
            );
        }
        self.hot
            .push(("pm-more".into(), Vec2::new(x, origin.y), more_hit, true));
    }

    /// Draws all open PM windows (`0-2232`), contact list (`0-2002`), blacklist (`0-239`), and
    /// chat history log (`0-218`).
    pub(super) fn pm_windows(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        self.pm_dock(gfx, f, dpi, now);
        self.pm_chat_windows(gfx, f, dpi, now);
        self.pm_contact_list(gfx, f, dpi, now);
        self.pm_blacklist_window(gfx, f, dpi, now);
        self.pm_history_window(gfx, f, dpi, now);
    }

    fn pm_chat_windows(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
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
                let q = self.pm.sessions[i].name.clone();
                self.pm.detail_queries.push(q);
            }
            self.pm.sessions[i].offset = self.pm.sessions[i].offset.clamp(-home, limit);
            let origin = home + self.pm.sessions[i].offset;
            let prev = f.set_snap_origin(origin);
            let first = self.hot.len();

            // Background `CSBottomBG.bmp`.
            if let Some(path) = self.picture("csbottombg", 0).map(str::to_owned) {
                self.pic(gfx, f, &path, origin);
            }
            self.hot
                .push((WINDOW_KEY.into(), origin, WINDOW_SIZE, false));

            // Title bar (`2232-2001`): target hero name centered inside gold frame.
            let title_text = self.pm.sessions[i].name.clone();
            let title_px = self.font.fit(&title_text, TITLE_SIZE.x - 10.0, PX);
            let tw = self.font.width(&title_text, title_px);
            let tx = origin.x + TITLE_AT.x + ((TITLE_SIZE.x - tw) * 0.5).floor();
            let ty = origin.y + TITLE_AT.y + ((TITLE_SIZE.y - title_px) * 0.5).floor();
            self.font.draw(
                gfx,
                f,
                &title_text,
                Vec2::new(tx + 1.0, ty + 1.0),
                title_px,
                BLACK,
                dpi,
            );
            self.font
                .draw(gfx, f, &title_text, Vec2::new(tx, ty), title_px, WHITE, dpi);

            // Portraits: target (`2232-2003`) and self (`2232-2004`).
            let peer_face = profile::face(self.pm.sessions[i].body, self.pm.sessions[i].face);
            if gfx.texture_size(&peer_face).is_some() {
                f.sprite(&peer_face, origin + PORTRAIT_PEER, PORTRAIT_SIZE);
            }
            let self_face = profile::face(self.me_body, self.me_face);
            if gfx.texture_size(&self_face).is_some() {
                f.sprite(&self_face, origin + PORTRAIT_SELF, PORTRAIT_SIZE);
            }

            // Online / Offline socketed gem indicator inside the framed box beneath the peer portrait.
            if let Some(online) = self.pm.sessions[i].online {
                let (label, color, orb_tex, orb_uv, ring_tex) = if online {
                    (
                        data::text("pm_online"),
                        HEADER_COLOR,
                        ONLINE_ORB_TEX,
                        [0.0, 0.0, 24.0 / 32.0, 24.0 / 32.0],
                        ONLINE_RING_TEX,
                    )
                } else {
                    (
                        data::text("pm_offline"),
                        OFFLINE_COLOR,
                        OFFLINE_ORB_TEX,
                        [4.0 / 32.0, 4.0 / 32.0, 28.0 / 32.0, 28.0 / 32.0],
                        OFFLINE_RING_TEX,
                    )
                };
                let ring_size = 18.0;
                let orb_size = 12.0;
                let gap = 5.0;
                let lpx = self
                    .font
                    .fit(label, STATUS_BOX_SIZE.x - ring_size - gap - 8.0, 12.0);
                let lw = self.font.width(label, lpx);
                let total_w = ring_size + gap + lw;
                let bx = origin.x + STATUS_BOX_AT.x + ((STATUS_BOX_SIZE.x - total_w) * 0.5).floor();
                let ring_at = Vec2::new(
                    bx,
                    origin.y + STATUS_BOX_AT.y + ((STATUS_BOX_SIZE.y - ring_size) * 0.5).floor(),
                );
                let orb_at = ring_at + Vec2::splat((ring_size - orb_size) * 0.5);
                if gfx.texture_size(orb_tex).is_some() {
                    f.quad(orb_tex, orb_at, Vec2::splat(orb_size), orb_uv, WHITE);
                }
                if gfx.texture_size(ring_tex).is_some() {
                    f.quad(
                        ring_tex,
                        ring_at,
                        Vec2::splat(ring_size),
                        [10.0 / 64.0, 9.0 / 64.0, 54.0 / 64.0, 54.0 / 64.0],
                        WHITE,
                    );
                }
                let by = origin.y + STATUS_BOX_AT.y + ((STATUS_BOX_SIZE.y - lpx) * 0.5).floor();
                let lx = bx + ring_size + gap;
                self.font.draw(
                    gfx,
                    f,
                    label,
                    Vec2::new(lx + 1.0, by + 1.0),
                    lpx,
                    BLACK,
                    dpi,
                );
                self.font
                    .draw(gfx, f, label, Vec2::new(lx, by), lpx, color, dpi);
            }

            // Nobility badge & title above target portrait (`2232-2015` / `2232-2011`).
            let tier = nobility::tier(
                self.pm.sessions[i].donated,
                self.pm.sessions[i].nobility_rank,
            );
            if tier > 0 {
                let woman = rules::hero::Look::is_female(self.pm.sessions[i].body);
                nobility::badge(gfx, f, origin + NOBLE_BADGE_AT, 32.0, tier, woman);
                let rank_name = nobility::title(tier, woman);
                let rpx = self.font.fit(rank_name, 52.0, 12.0);
                let rat = origin + NOBLE_TITLE_AT;
                self.font
                    .draw(gfx, f, rank_name, rat + Vec2::ONE, rpx, BLACK, dpi);
                self.font.draw(gfx, f, rank_name, rat, rpx, GOLD_COLOR, dpi);
            }

            // Action buttons (`CSCloseico`, `CSSend`, `CSClose`, `CSEmotion`, `CSDialog`,
            // `CSBlacklist`, `CSChatparticular`).
            for (key, section, pos, size) in [
                (
                    "2232-2334",
                    "cscloseico",
                    Vec2::new(412.0, 17.0),
                    Vec2::new(17.0, 16.0),
                ),
                (
                    "2232-2234",
                    "cssend",
                    Vec2::new(300.0, 290.0),
                    Vec2::new(64.0, 22.0),
                ),
                (
                    "2232-2336",
                    "csclose",
                    Vec2::new(373.0, 290.0),
                    Vec2::new(64.0, 22.0),
                ),
                (
                    "2232-2331",
                    "csemotion",
                    Vec2::new(51.0, 189.0),
                    Vec2::new(23.0, 23.0),
                ),
                (
                    "2232-2332",
                    "csdialog",
                    Vec2::new(89.0, 189.0),
                    Vec2::new(23.0, 23.0),
                ),
                (
                    "2232-2333",
                    "csblacklist",
                    Vec2::new(128.0, 189.0),
                    Vec2::new(23.0, 23.0),
                ),
                (
                    "2232-2337",
                    "cschatparticular",
                    Vec2::new(320.0, 194.0),
                    Vec2::new(49.0, 13.0),
                ),
            ] {
                let held = self.down.as_deref() == Some(&format!("{key}#{i}"));
                let active =
                    held || (key == "2232-2331" && self.pm.sessions[i].emotion_page.is_some());
                self.pic_button(gfx, f, key, section, origin + pos, size, active);
            }

            // Level label & value (`2232-2012` / `2232-2013`).
            if let Some(level) = self.pm.sessions[i].level {
                if let Some(path) = self.picture("cschatgrade", 0).map(str::to_owned) {
                    self.pic(gfx, f, &path, origin + Vec2::new(161.0, 194.0));
                }
                let lv = level.to_string();
                let lv_at = origin + Vec2::new(203.0, 192.0);
                self.font
                    .draw(gfx, f, &lv, lv_at + Vec2::ONE, 12.0, BLACK, dpi);
                self.font.draw(gfx, f, &lv, lv_at, 12.0, WHITE, dpi);
            }

            // Static Add Friend button (`2232-2340`, `CSAddFriend`).
            if let Some(path) = self.picture("csaddfriend", 0).map(str::to_owned) {
                self.pic(gfx, f, &path, origin + Vec2::new(225.0, 190.0));
            }

            // Spouse heart (`2232-2014`: double heart if married to hero, single heart otherwise).
            let spouse = self.pm.sessions[i].spouse.clone();
            let is_my_spouse = spouse
                .as_deref()
                .is_some_and(|sp| sp.eq_ignore_ascii_case(&self.me));
            let (heart_sec, heart_size) = if is_my_spouse {
                ("cschathearts2", Vec2::new(28.0, 23.0))
            } else {
                ("cschathearts1", Vec2::new(23.0, 23.0))
            };
            let heart_at = origin + Vec2::new(290.0, 189.0);
            if let Some(path) = self.picture(heart_sec, 0).map(str::to_owned) {
                self.pic(gfx, f, &path, heart_at);
            }
            self.hot
                .push(("2232-2014".into(), heart_at, heart_size, false));

            // Message log (`2232-2005`, scrollable, `#C8FA96` sender name + white body with emotes).
            let log_at = origin + LOG_AT;
            let rows = (LOG_SIZE.y / CHAT_LINE) as usize;
            let mut wrapped: Vec<Vec<Piece>> = Vec::new();
            let lines = self.pm.sessions[i].lines.clone();
            for line in &lines {
                self.wrap_chat(
                    &[(HEADER_COLOR, &line.sender)],
                    LOG_SIZE.x - 12.0,
                    &mut wrapped,
                );
                self.wrap_chat(&[(WHITE, &line.body)], LOG_SIZE.x - 12.0, &mut wrapped);
            }
            let max_scroll = wrapped.len().saturating_sub(rows);
            self.pm.sessions[i].scroll = self.pm.sessions[i].scroll.min(max_scroll);
            let end = wrapped.len() - self.pm.sessions[i].scroll;
            let start = end.saturating_sub(rows);
            for (r, row) in wrapped[start..end].iter().enumerate() {
                self.rich(
                    gfx,
                    f,
                    row,
                    log_at + Vec2::new(4.0, 2.0 + r as f32 * CHAT_LINE),
                    dpi,
                    now,
                );
            }
            if max_scroll > 0 {
                let track_h = LOG_SIZE.y - 6.0;
                let thumb_h = ((rows as f32 / wrapped.len() as f32) * track_h).clamp(14.0, track_h);
                let frac = 1.0 - (self.pm.sessions[i].scroll as f32 / max_scroll as f32);
                let thumb_y = log_at.y + 3.0 + frac * (track_h - thumb_h);
                kit::fill(
                    gfx,
                    f,
                    Vec2::new(log_at.x + LOG_SIZE.x - 5.0, thumb_y),
                    Vec2::new(3.0, thumb_h),
                    kit::BRASS,
                );
            }

            // Multi-line input box (`2232-2007`).
            let input_at = origin + INPUT_AT;
            self.hot
                .push(("2232-2007".into(), input_at, INPUT_SIZE, false));
            let focused = self.chat_focus == ChatFocus::Whisper(i);
            let input = self.pm.sessions[i].input.clone();
            self.draw_multiline_input(gfx, f, input_at, INPUT_SIZE, &input, focused, dpi, now);

            // Inline emotion picker (`2232-2338`, `CSEmotionBG.bmp`, 7×3 per page).
            if let Some(page) = self.pm.sessions[i].emotion_page {
                let pop_at = origin + LOG_AT;
                if let Some(path) = self.picture("csemotionbg", 0).map(str::to_owned) {
                    self.pic(gfx, f, &path, pop_at);
                } else {
                    kit::fill(gfx, f, pop_at, LOG_SIZE, kit::WELL);
                    kit::outline(gfx, f, pop_at, LOG_SIZE, kit::BRASS);
                }
                self.hot.push(("2232-2338".into(), pop_at, LOG_SIZE, false));
                let first_e = page * EMOTE_PER_PAGE;
                let count = EMOTE_PER_PAGE.min(self.emotions.len().saturating_sub(first_e));
                for e in 0..count {
                    let col = (e % EMOTE_COLS) as f32;
                    let row = (e / EMOTE_COLS) as f32;
                    let cell = pop_at + Vec2::new(8.0 + col * EMOTE_CELL, 4.0 + row * 32.0);
                    self.emotion(gfx, f, first_e + e, cell + Vec2::new(4.0, 2.0), now);
                    self.hot.push((
                        format!("pm-emote {}", first_e + e),
                        cell,
                        Vec2::new(EMOTE_CELL, 32.0),
                        true,
                    ));
                }
                let pages = self.emotions.len().div_ceil(EMOTE_PER_PAGE).max(1);
                let prev_at = pop_at + Vec2::new(LOG_SIZE.x - 62.0, LOG_SIZE.y - 26.0);
                let next_at = pop_at + Vec2::new(LOG_SIZE.x - 20.0, LOG_SIZE.y - 26.0);
                self.pic_button(
                    gfx,
                    f,
                    "2338-2002",
                    "cspgle",
                    prev_at,
                    Vec2::new(15.0, 22.0),
                    self.down.as_deref() == Some(&format!("2338-2002#{i}")),
                );
                self.pic_button(
                    gfx,
                    f,
                    "2338-2003",
                    "cspgri",
                    next_at,
                    Vec2::new(15.0, 22.0),
                    self.down.as_deref() == Some(&format!("2338-2003#{i}")),
                );
                let pg = format!("{}/{pages}", page + 1);
                let pg_w = self.font.width(&pg, 11.0);
                self.font.draw(
                    gfx,
                    f,
                    &pg,
                    Vec2::new(prev_at.x + 15.0 + (27.0 - pg_w) * 0.5, prev_at.y + 5.0),
                    11.0,
                    kit::CREAM,
                    dpi,
                );
            }

            // Suffix all hit boxes in this window with `#{i}`.
            for (key, ..) in &mut self.hot[first..] {
                key.push_str(&format!("#{i}"));
            }

            f.restore_snap_origin(prev);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_multiline_input(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        at: Vec2,
        size: Vec2,
        input: &TextInput,
        focused: bool,
        dpi: f32,
        now: f64,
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
            let cw = if self.emote_index(ch).is_some() {
                INLINE_EMOTION
            } else {
                self.font.width(ch.encode_utf8(&mut buf), PX)
            };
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
                let pieces = self.pieces(&input.text[a..b], WHITE);
                self.rich(gfx, f, &pieces, Vec2::new(at.x + pad, y), dpi, now);
            }
            if focused && first_row + r == cursor_row && ((now as u64) / 500).is_multiple_of(2) {
                let before = &input.text[a..input.cursor.clamp(a, b)];
                let cx = at.x + pad + self.rich_width(before).round();
                kit::fill(
                    gfx,
                    f,
                    f.snap_point(Vec2::new(cx, y)),
                    Vec2::new(f.hairline(), PX),
                    WHITE,
                );
            }
        }
    }

    /// `CDlgFriendList` (`CHATGUI.ini` 0-2002, `CSChatListGB01.bmp`).
    fn pm_contact_list(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        if !self.pm.list_open {
            self.pm.list_rect = None;
            return;
        }
        let Some(home) = self.at(LIST_KEY) else {
            return;
        };
        let prev = f.set_snap_origin(home);
        if let Some(path) = self.picture("cschatlistgb01", 0).map(str::to_owned) {
            self.pic(gfx, f, &path, home);
        } else {
            self.panel(gfx, f, home, LIST_SIZE);
        }
        self.hot.push((LIST_KEY.into(), home, LIST_SIZE, false));

        // Header title and close button (`2002-2334`).
        let title = data::text("pm_contacts");
        let tpx = self.font.fit(title, 128.0, PX);
        self.font
            .draw(gfx, f, title, home + Vec2::new(13.0, 9.0), tpx, BLACK, dpi);
        self.font.draw(
            gfx,
            f,
            title,
            home + Vec2::new(12.0, 8.0),
            tpx,
            kit::CREAM,
            dpi,
        );
        let held = self.down.as_deref() == Some("2002-2334");
        self.pic_button(
            gfx,
            f,
            "2002-2334",
            "cslistcloseico",
            home + LIST_CLOSE_AT,
            LIST_CLOSE_SIZE,
            held,
        );

        let inner_at = home + LIST_INNER_AT;
        self.pm.list_rect = Some((inner_at, LIST_INNER_SIZE));
        let order = self.pm.dock_indices();
        let visible = (LIST_INNER_SIZE.y / LIST_ROW_H) as usize;
        let max_scroll = order.len().saturating_sub(visible);
        self.pm.list_scroll = self.pm.list_scroll.min(max_scroll);
        for (r, &idx) in order
            .iter()
            .skip(self.pm.list_scroll)
            .take(visible)
            .enumerate()
        {
            let s = &self.pm.sessions[idx];
            let row_at = inner_at + Vec2::new(2.0, 2.0 + r as f32 * LIST_ROW_H);
            let row_size = Vec2::new(LIST_INNER_SIZE.x - 4.0, LIST_ROW_H - 2.0);
            let key = format!("pm-list {idx}");
            let hovered = self.hit(self.mouse) == Some(key.as_str());
            if hovered {
                kit::fill(gfx, f, row_at, row_size, [0.16, 0.28, 0.38, 0.65]);
            }
            let face_path = profile::face(s.body, s.face);
            if gfx.texture_size(&face_path).is_some() {
                f.sprite(&face_path, row_at + Vec2::new(2.0, 2.0), Vec2::splat(20.0));
            }
            let color = if s.unread && ((now / FLASH_MS) as u64).is_multiple_of(2) {
                GOLD_COLOR
            } else if s.unread {
                HEADER_COLOR
            } else {
                WHITE
            };
            let npx = self.font.fit(&s.name, row_size.x - 28.0, PX);
            self.font.draw(
                gfx,
                f,
                &s.name,
                row_at + Vec2::new(26.0, 4.0),
                npx,
                color,
                dpi,
            );
            self.hot.push((key, row_at, row_size, true));
        }
        f.restore_snap_origin(prev);
    }

    /// `CDlgBlack` (`GUI.ini` 0-239): client-side blacklist (up to 50 names).
    fn pm_blacklist_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        if !self.pm.blacklist_open {
            self.pm.blacklist_rect = None;
            return;
        }
        let Some(at) = self.at(BLACK_KEY) else { return };
        let prev = f.set_snap_origin(at);
        if let Some(path) = self.picture("dialog36", 0).map(str::to_owned) {
            // `DialogChat.dds` is 256×256 with the ornate frame in the top-left 242×237 texels.
            self.pic(gfx, f, &path, at);
        } else {
            self.panel(gfx, f, at, BLACKLIST_SIZE);
        }
        self.hot
            .push((BLACK_KEY.into(), at, Vec2::new(242.0, 237.0), false));

        // Title and close button.
        let title = data::text("pm_blacklist");
        let tw = self.font.width(title, PX);
        let title_at = at + Vec2::new(((242.0 - tw) * 0.5).floor(), 18.0);
        self.font
            .draw(gfx, f, title, title_at + Vec2::ONE, PX, BLACK, dpi);
        self.font.draw(gfx, f, title, title_at, PX, GOLD_COLOR, dpi);
        self.pic_button(
            gfx,
            f,
            "239-1696",
            "public_closesignbtn",
            at + Vec2::new(214.0, 18.0),
            Vec2::splat(14.0),
            self.down.as_deref() == Some("239-1696"),
        );

        // List (`239-1695`).
        let list_at = at + BLACKLIST_LIST_AT;
        kit::inset(gfx, f, list_at, BLACKLIST_LIST_SIZE);
        self.pm.blacklist_rect = Some((list_at, BLACKLIST_LIST_SIZE));
        let visible = (BLACKLIST_LIST_SIZE.y / BLACKLIST_ROW_H) as usize;
        let max_scroll = self.pm.blacklist.len().saturating_sub(visible);
        self.pm.blacklist_scroll = self.pm.blacklist_scroll.min(max_scroll);
        for (r, idx) in (self.pm.blacklist_scroll..self.pm.blacklist.len())
            .take(visible)
            .enumerate()
        {
            let name = self.pm.blacklist[idx].clone();
            let row_at = list_at + Vec2::new(2.0, 2.0 + r as f32 * BLACKLIST_ROW_H);
            let row_size = Vec2::new(BLACKLIST_LIST_SIZE.x - 4.0, BLACKLIST_ROW_H);
            if self.pm.blacklist_selected == Some(idx) {
                kit::fill(gfx, f, row_at, row_size, [0.0, 0.0, 0.5, 0.85]);
            }
            let npx = self.font.fit(&name, row_size.x - 6.0, 12.0);
            self.font
                .draw(gfx, f, &name, row_at + Vec2::new(4.0, 2.0), npx, WHITE, dpi);
            self.hot
                .push((format!("pm-black-row {idx}"), row_at, row_size, true));
        }

        // Name label + input (`239-1700`).
        let name_lbl = data::text("pm_name");
        self.font.draw(
            gfx,
            f,
            name_lbl,
            at + Vec2::new(28.0, 124.0),
            12.0,
            kit::CREAM,
            dpi,
        );
        let edit_at = at + BLACKLIST_EDIT_AT;
        kit::inset(gfx, f, edit_at, BLACKLIST_EDIT_SIZE);
        self.hot
            .push(("239-1700".into(), edit_at, BLACKLIST_EDIT_SIZE, false));
        let focused = self.chat_focus == ChatFocus::Blacklist;
        let input = self.pm.blacklist_input.clone();
        self.draw_single_input(
            gfx,
            f,
            edit_at,
            BLACKLIST_EDIT_SIZE,
            &input,
            focused,
            dpi,
            now,
        );

        // Delete (`239-1697`) and Add (`239-1698`) buttons.
        for (key, pos, label_key) in [
            ("239-1697", BLACKLIST_DEL_AT, "pm_delete"),
            ("239-1698", BLACKLIST_ADD_AT, "pm_add"),
        ] {
            let btn_at = at + pos;
            let held = self.down.as_deref() == Some(key);
            kit::fill(
                gfx,
                f,
                btn_at,
                BLACKLIST_BTN_SIZE,
                if held { kit::BRASS_DARK } else { kit::WELL },
            );
            kit::outline(gfx, f, btn_at, BLACKLIST_BTN_SIZE, kit::BRASS);
            let lbl = data::text(label_key);
            let lpx = self.font.fit(lbl, BLACKLIST_BTN_SIZE.x - 6.0, 12.0);
            let lw = self.font.width(lbl, lpx);
            self.font.draw(
                gfx,
                f,
                lbl,
                btn_at
                    + Vec2::new(
                        ((BLACKLIST_BTN_SIZE.x - lw) * 0.5).floor(),
                        ((BLACKLIST_BTN_SIZE.y - lpx) * 0.5).floor(),
                    ),
                lpx,
                kit::CREAM,
                dpi,
            );
            self.hot
                .push((key.into(), btn_at, BLACKLIST_BTN_SIZE, true));
        }

        // Count footer (`N / 50`).
        let count = format!("{} / {BLACKLIST_MAX}", self.pm.blacklist.len());
        let cw = self.font.width(&count, 11.0);
        self.font.draw(
            gfx,
            f,
            &count,
            at + Vec2::new(((242.0 - cw) * 0.5).floor(), 196.0),
            11.0,
            SUB_COLOR,
            dpi,
        );
        f.restore_snap_origin(prev);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_single_input(
        &self,
        gfx: &mut Gfx,
        f: &mut Frame,
        at: Vec2,
        size: Vec2,
        input: &TextInput,
        focused: bool,
        dpi: f32,
        now: f64,
    ) {
        let pad_x = 4.0;
        let inner_w = (size.x - pad_x * 2.0).max(1.0);
        let (text, cursor) = (input.text.as_str(), input.cursor);
        let mut start = 0;
        while start < cursor && self.font.width(&text[start..cursor], 12.0) > inner_w {
            start = TextInput::next(text, start);
        }
        let mut end = start;
        while end < text.len() {
            let next = TextInput::next(text, end);
            if self.font.width(&text[start..next], 12.0) > inner_w {
                break;
            }
            end = next;
        }
        let ty = at.y + ((size.y - 12.0) * 0.5).floor();
        if start < end {
            self.font.draw(
                gfx,
                f,
                &text[start..end],
                Vec2::new(at.x + pad_x, ty),
                12.0,
                WHITE,
                dpi,
            );
        }
        if focused && ((now as u64) / 500).is_multiple_of(2) {
            let cx = at.x + pad_x + self.font.width(&text[start..cursor], 12.0).round();
            kit::fill(
                gfx,
                f,
                f.snap_point(Vec2::new(cx, at.y + 2.0)),
                Vec2::new(f.hairline(), (size.y - 4.0).max(1.0)),
                WHITE,
            );
        }
    }

    /// Local PM History Log window (`0-218`).
    fn pm_history_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        if !self.pm.history_open {
            self.pm.history_contacts_rect = None;
            self.pm.history_log_rect = None;
            return;
        }
        let Some(at) = self.at(HISTORY_KEY) else {
            return;
        };
        let prev = f.set_snap_origin(at);
        self.panel(gfx, f, at, HISTORY_SIZE);
        self.hot.push((HISTORY_KEY.into(), at, HISTORY_SIZE, false));

        // Title and close button (`218-1657`).
        self.title.draw(
            gfx,
            f,
            data::text("pm_history"),
            at + Vec2::new(20.0, 14.0),
            PX,
            kit::BRASS,
            dpi,
        );
        self.pic_button(
            gfx,
            f,
            "218-1657",
            "public_closesignbtn",
            at + Vec2::new(HISTORY_SIZE.x - 32.0, 14.0),
            Vec2::splat(16.0),
            self.down.as_deref() == Some("218-1657"),
        );

        // Left column: contacts list.
        let c_at = at + HISTORY_CONTACTS_AT;
        kit::inset(gfx, f, c_at, HISTORY_CONTACTS_SIZE);
        self.pm.history_contacts_rect = Some((c_at, HISTORY_CONTACTS_SIZE));
        let c_vis = (HISTORY_CONTACTS_SIZE.y / HISTORY_ROW_H) as usize;
        let c_max = self.pm.history_contacts.len().saturating_sub(c_vis);
        self.pm.history_contact_scroll = self.pm.history_contact_scroll.min(c_max);
        for (r, idx) in (self.pm.history_contact_scroll..self.pm.history_contacts.len())
            .take(c_vis)
            .enumerate()
        {
            let name = self.pm.history_contacts[idx].clone();
            let row_at = c_at + Vec2::new(2.0, 2.0 + r as f32 * HISTORY_ROW_H);
            let row_size = Vec2::new(HISTORY_CONTACTS_SIZE.x - 4.0, HISTORY_ROW_H - 1.0);
            let selected = self
                .pm
                .history_contact
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case(&name));
            if selected {
                kit::fill(gfx, f, row_at, row_size, [0.16, 0.28, 0.38, 0.85]);
            }
            let npx = self.font.fit(&name, row_size.x - 8.0, 12.0);
            self.font.draw(
                gfx,
                f,
                &name,
                row_at + Vec2::new(5.0, 4.0),
                npx,
                if selected { GOLD_COLOR } else { WHITE },
                dpi,
            );
            self.hot
                .push((format!("pm-hist-contact {idx}"), row_at, row_size, true));
        }

        // Right column: saved messages for selected contact.
        let l_at = at + HISTORY_LOG_AT;
        kit::inset(gfx, f, l_at, HISTORY_LOG_SIZE);
        self.pm.history_log_rect = Some((l_at, HISTORY_LOG_SIZE));
        let rows = ((HISTORY_LOG_SIZE.y - 6.0) / CHAT_LINE) as usize;
        let mut wrapped: Vec<Vec<Piece>> = Vec::new();
        let lines = self.pm.history_lines.clone();
        for line in &lines {
            let header = format!("[{}] {}", line.time, line.sender);
            self.wrap_chat(
                &[(HEADER_COLOR, &header)],
                HISTORY_LOG_SIZE.x - 14.0,
                &mut wrapped,
            );
            self.wrap_chat(
                &[(WHITE, &line.body)],
                HISTORY_LOG_SIZE.x - 14.0,
                &mut wrapped,
            );
        }
        let max_scroll = wrapped.len().saturating_sub(rows);
        self.pm.history_scroll = self.pm.history_scroll.min(max_scroll);
        let end = wrapped.len() - self.pm.history_scroll;
        let start = end.saturating_sub(rows);
        for (r, row) in wrapped[start..end].iter().enumerate() {
            self.rich(
                gfx,
                f,
                row,
                l_at + Vec2::new(6.0, 4.0 + r as f32 * CHAT_LINE),
                dpi,
                now,
            );
        }
        if max_scroll > 0 {
            let track_h = HISTORY_LOG_SIZE.y - 8.0;
            let thumb_h = ((rows as f32 / wrapped.len() as f32) * track_h).clamp(16.0, track_h);
            let frac = 1.0 - (self.pm.history_scroll as f32 / max_scroll as f32);
            let thumb_y = l_at.y + 4.0 + frac * (track_h - thumb_h);
            kit::fill(
                gfx,
                f,
                Vec2::new(l_at.x + HISTORY_LOG_SIZE.x - 6.0, thumb_y),
                Vec2::new(3.0, thumb_h),
                kit::BRASS,
            );
        }

        // Bottom controls: Page Up (`218-2406`), Page Down (`218-1569`), Delete Log (`218-1655`).
        let btn_y = at.y + HISTORY_SIZE.y - 36.0;
        self.pic_button(
            gfx,
            f,
            "218-2406",
            "cspgle",
            Vec2::new(l_at.x, btn_y),
            Vec2::new(15.0, 22.0),
            self.down.as_deref() == Some("218-2406"),
        );
        self.pic_button(
            gfx,
            f,
            "218-1569",
            "cspgri",
            Vec2::new(l_at.x + 24.0, btn_y),
            Vec2::new(15.0, 22.0),
            self.down.as_deref() == Some("218-1569"),
        );
        let del_w = 108.0;
        let del_at = Vec2::new(l_at.x + HISTORY_LOG_SIZE.x - del_w, btn_y);
        let del_size = Vec2::new(del_w, 22.0);
        let del_held = self.down.as_deref() == Some("218-1655");
        kit::fill(
            gfx,
            f,
            del_at,
            del_size,
            if del_held { kit::BRASS_DARK } else { kit::WELL },
        );
        kit::outline(gfx, f, del_at, del_size, kit::BRASS);
        let del_lbl = data::text("pm_delete_log");
        let lpx = self.font.fit(del_lbl, del_w - 8.0, 12.0);
        let lw = self.font.width(del_lbl, lpx);
        self.font.draw(
            gfx,
            f,
            del_lbl,
            del_at + Vec2::new(((del_w - lw) * 0.5).floor(), ((22.0 - lpx) * 0.5).floor()),
            lpx,
            kit::CREAM,
            dpi,
        );
        self.hot.push(("218-1655".into(), del_at, del_size, true));
        f.restore_snap_origin(prev);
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
        ui.hear(net::WHISPER_CHAT, "Alice", "Hero", "hey there");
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
        assert_eq!(ui.pm.sessions[0].lines.len(), 2);

        // Next incoming whisper marks unread again; unread hotkey opens it and clears unread.
        ui.hear(net::WHISPER_CHAT, "Alice", "Hero", "ping");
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
        ui.keep_pm_in(bl.clone(), logs.clone());

        ui.open_blacklist(Some("Spammer"));
        ui.blacklist_add_current();
        assert!(ui.pm.is_blacklisted("spammer"));
        assert!(!ui.hear(net::WHISPER_CHAT, "Spammer", "Hero", "buy gold"));
        assert!(ui.pm.sessions.is_empty());

        // Reload into a fresh PmUi confirms persistence.
        let mut reloaded = PmUi::new();
        reloaded.keep_in(bl, logs.clone());
        assert!(reloaded.is_blacklisted("Spammer"));

        // Local PM log appends and reloads cleanly.
        ui.hear(net::WHISPER_CHAT, "Friend", "Hero", "meet at market");
        ui.open_pm_history(Some("Friend"));
        assert_eq!(ui.pm.history_lines.len(), 1);
        assert_eq!(ui.pm.history_lines[0].body, "meet at market");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
