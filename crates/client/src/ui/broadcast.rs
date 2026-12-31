use super::*;
use net::{
    BROADCAST_COST, BROADCAST_MAX_CHARS, BROADCAST_PAGE_SIZE, BROADCAST_TOP_COST,
    BROADCAST_URGENT_ADVANCE, BROADCAST_URGENT_COST, BroadcastAct, BroadcastEntry,
};

pub(super) const WINDOW_KEY: &str = "0-broadcast";
pub(super) const WINDOW_SIZE: Vec2 = Vec2::new(360.0, 444.0);
const QUERY_TEX: &str = "data/main/ad_query.dds";
const QUERY_CLICK_TEX: &str = "data/main/ad_queryClick.dds";
const BANNER_BTN_SIZE: Vec2 = Vec2::new(31.0, 22.0);
/// In line with the slider's art, which starts 1 px into its picture.
const BANNER_X: f32 = 1.0;
const PAD: f32 = 26.0;
const ROW_H: f32 = 34.0;
const ROWS_TOP: f32 = 44.0;
const ROW_W: f32 = WINDOW_SIZE.x - PAD * 2.0 - 24.0;
/// The two buttons that bring one's own message forward, over its words.
const PROMOTE_X: f32 = 104.0;
const PROMOTE_W: f32 = 70.0;
const SENT_CAP: usize = 100;
/// `CDlgShowPigeon::Show` sender color (`0xFFAAFFAA`).
const SENDER_COLOR: [f32; 4] = [0xAA as f32 / 255.0, 1.0, 0xAA as f32 / 255.0, 1.0];
const ORDER_COLOR: [f32; 4] = [0.35, 0.92, 0.45, 1.0];
const ADDITION_COLOR: [f32; 4] = [1.0, 0.45, 0.35, 1.0];
/// `info.ini` `[BroadCast]`: pause before marquee scrolls and step time per char.
const STOP_MS: f64 = 5000.0;
const ROLL_MS: f64 = 150.0;
const CONFIRM_SIZE: Vec2 = Vec2::new(320.0, 152.0);
/// `CDlgShowPigeon::NewPigeonArrive` plays `ini/3DEffect.ini` `[Pigeon]` once.
const PIGEON_EFFECT: &str = "Pigeon";

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum BroadcastTab {
    #[default]
    Queue,
    MyQueue,
    Sent,
    MySent,
}

/// The tabs at the window's foot: their buttons, words and least widths.
const TABS: [(BroadcastTab, &str, &str, f32); 4] = [
    (
        BroadcastTab::Queue,
        "broadcast-tab-queue",
        "broadcast_tab_queue",
        68.0,
    ),
    (
        BroadcastTab::MyQueue,
        "broadcast-tab-my-queue",
        "broadcast_tab_my_queue",
        84.0,
    ),
    (
        BroadcastTab::Sent,
        "broadcast-tab-sent",
        "broadcast_tab_sent",
        70.0,
    ),
    (
        BroadcastTab::MySent,
        "broadcast-tab-my-sent",
        "broadcast_tab_my_sent",
        72.0,
    ),
];

impl BroadcastTab {
    fn is_queue(self) -> bool {
        matches!(self, Self::Queue | Self::MyQueue)
    }

    fn is_mine(self) -> bool {
        matches!(self, Self::MyQueue | Self::MySent)
    }
}

/// What is asked about before it is done, and the line it is about.
struct Confirm {
    act: BroadcastAct,
    question: net::Line,
    body: String,
}

pub(super) struct Received {
    sender: String,
    role: net::Role,
    body: String,
}

#[derive(Default)]
pub(super) struct BroadcastUi {
    pub open: bool,
    pub tab: BroadcastTab,
    pub page: u32,
    pub total: u32,
    pub queue: Vec<BroadcastEntry>,
    pub received: Vec<Received>,
    /// The last one's sender, words and when it came.
    pub banner: Option<(String, net::Role, String, f64)>,
    banner_animate: bool,
    confirm: Option<Confirm>,
}

impl BroadcastUi {
    /// Those sent that the tab lists.
    fn sent(&self, me: &str) -> impl Iterator<Item = &Received> {
        let mine = self.tab.is_mine();
        (self.received.iter()).filter(move |r| !mine || r.sender.eq_ignore_ascii_case(me))
    }

    fn pages(&self, me: &str) -> u32 {
        let total = if self.tab.is_queue() {
            self.total
        } else {
            self.sent(me).count() as u32
        };
        total.div_ceil(BROADCAST_PAGE_SIZE as u32).max(1)
    }
}

fn short_cost(n: u32) -> String {
    if n >= 1_000 && n.is_multiple_of(1_000) {
        data::text("cost_thousands").replace("%s", &(n / 1_000).to_string())
    } else {
        data::number(n)
    }
}

fn question(key: &'static str, cost: u32) -> net::Line {
    net::Line::new(key).with(net::Arg::Number(cost))
}

impl Ui {
    pub fn broadcast_page(
        &mut self,
        mine: bool,
        page: u32,
        total: u32,
        entries: Vec<BroadcastEntry>,
    ) {
        let b = &mut self.broadcast;
        if b.tab.is_queue() && b.tab.is_mine() == mine {
            (b.page, b.total, b.queue) = (page, total, entries);
        }
    }

    pub fn broadcast_queued(&mut self, rank: u32) {
        self.notice(question("broadcast_queued", rank));
        if self.broadcast.open {
            self.query_broadcast();
        }
    }

    pub fn broadcast_promoted(&mut self, rank: u32, top: bool) {
        if top {
            self.notice("broadcast_promoted_top");
        } else {
            self.notice(question("broadcast_promoted", rank));
        }
        if self.broadcast.open {
            self.query_broadcast();
        }
    }

    pub fn broadcast_receive(&mut self, sender: &str, role: net::Role, body: &str, now: f64) {
        // It left the queue.
        if self.broadcast.open {
            self.query_broadcast();
        }
        if !self.pm.is_blacklisted(sender) {
            self.broadcast_last(sender, role, body);
            self.broadcast.banner = Some((sender.into(), role, body.into(), now));
            self.broadcast.banner_animate = true;
        }
    }

    pub fn broadcast_last(&mut self, sender: &str, role: net::Role, body: &str) {
        if self.pm.is_blacklisted(sender) {
            return;
        }
        let b = &mut self.broadcast;
        let received = Received {
            sender: sender.into(),
            role,
            body: body.into(),
        };
        b.received.insert(0, received);
        b.received.truncate(SENT_CAP);
        b.banner = Some((sender.into(), role, body.into(), 0.0));
        b.banner_animate = false;
    }

    pub(super) fn prompt_broadcast_send(&mut self, body: &str) -> bool {
        let body = body.trim().to_string();
        if body.is_empty() {
            return false;
        }
        if body.chars().count() > BROADCAST_MAX_CHARS {
            self.refuse("broadcast_too_long");
            return false;
        }
        self.broadcast.confirm = Some(Confirm {
            act: BroadcastAct::Send { body: body.clone() },
            question: question("broadcast_confirm_send", BROADCAST_COST),
            body,
        });
        true
    }

    pub(super) fn close_broadcast_confirm(&mut self) -> bool {
        self.broadcast.confirm.take().is_some()
    }

    /// Asks for the page shown, if the server has it.
    fn query_broadcast(&mut self) {
        let page = self.broadcast.page;
        match self.broadcast.tab {
            BroadcastTab::Queue => self.broadcast_acts.push(BroadcastAct::QueryAll { page }),
            BroadcastTab::MyQueue => self.broadcast_acts.push(BroadcastAct::QueryMine { page }),
            _ => {}
        }
    }

    pub(super) fn broadcast_click(&mut self, key: &str) {
        let b = &mut self.broadcast;
        if let Some(&(tab, ..)) = TABS.iter().find(|t| t.1 == key) {
            (b.tab, b.page) = (tab, 0);
            self.query_broadcast();
            return;
        }
        match key {
            "broadcast-query" => {
                b.open = !b.open;
                if b.open {
                    self.query_broadcast();
                }
            }
            "broadcast-close" => b.open = false,
            "broadcast-prev" if b.page > 0 => {
                b.page -= 1;
                self.query_broadcast();
            }
            "broadcast-next" if b.page + 1 < b.pages(&self.me) => {
                b.page += 1;
                self.query_broadcast();
            }
            "broadcast-confirm-ok" => {
                self.broadcast_acts.extend(b.confirm.take().map(|c| c.act));
            }
            "broadcast-confirm-cancel" => b.confirm = None,
            _ => {
                let entry = |id: u32| b.queue.iter().find(|e| e.id == id);
                if let Some(e) = index(key, "broadcast-urgent ").and_then(entry) {
                    let rank = e.position.saturating_sub(BROADCAST_URGENT_ADVANCE as u32) + 1;
                    b.confirm = Some(Confirm {
                        act: BroadcastAct::Urgent { id: e.id },
                        question: question("broadcast_confirm_urgent", BROADCAST_URGENT_COST)
                            .with(net::Arg::Number(rank)),
                        body: e.body.clone(),
                    });
                } else if let Some(e) = index(key, "broadcast-top ").and_then(entry) {
                    b.confirm = Some(Confirm {
                        act: BroadcastAct::UrgentTop { id: e.id },
                        question: question("broadcast_confirm_top", BROADCAST_TOP_COST),
                        body: e.body.clone(),
                    });
                } else {
                    let name = if key == "broadcast-banner-sender" {
                        b.banner.as_ref().map(|(sender, ..)| sender)
                    } else {
                        index(key, "broadcast-contact ")
                            .and_then(|i| b.sent(&self.me).nth(i))
                            .map(|r| &r.sender)
                    };
                    let other = name.filter(|n| !n.eq_ignore_ascii_case(&self.me));
                    if let Some(name) = other.cloned() {
                        let top = self.open_whisper(&name, None);
                        self.chat_focus = ChatFocus::Whisper(top);
                    }
                }
            }
        }
    }

    /// Top-left position of the broadcast strip (`CDlgShowPigeon`, dialog `295`),
    /// above the chat slider thumb.
    pub(super) fn broadcast_banner_at(&self) -> Vec2 {
        self.chat_slider_at().map_or_else(
            || {
                Vec2::new(
                    BANNER_X,
                    (self.screen.y - kit::ORB_SHOWN.y - 120.0).max(24.0),
                )
            },
            |thumb| Vec2::new(BANNER_X, thumb.y - BANNER_BTN_SIZE.y - 10.0),
        )
    }

    pub(super) fn broadcast_tip(&self) -> Option<String> {
        (self.hit(self.mouse) == Some("broadcast-query"))
            .then(|| data::text("broadcast_query_tip").to_string())
    }

    /// Top-of-screen broadcast strip (`CDlgShowPigeon`, dialog `295`).
    pub(super) fn broadcast_banner(
        &mut self,
        pen: &mut Pen,
        effects: &mut crate::effect::EffectDb,
        vfs: &tq::Vfs,
    ) {
        // Original `CMyShellDlg` (`0x6b171f..0x6b1751`): place `CDlgShowPigeon` at
        // `(slider.left, slider.top - slider.width)` using `CDlgGameMsgPrefix` (`357-1198`).
        let at = self.broadcast_banner_at();
        let held = self.held("broadcast-query");
        let tex = if held { QUERY_CLICK_TEX } else { QUERY_TEX };
        Self::corner(pen, tex, at, BANNER_BTN_SIZE);
        self.touch("broadcast-query", at, BANNER_BTN_SIZE, true);

        let Some((name, role, body, started)) = &self.broadcast.banner else {
            return;
        };
        let sender = &role.tagged(name);
        let text_at = at + Vec2::new(BANNER_BTN_SIZE.x + 6.0, 4.0);
        let sep = ": ";
        let sender_w = self.font.width(sender, PX);
        let sep_w = self.font.width(sep, PX);
        let max_body_w = (self.screen.x - text_at.x - sender_w - sep_w - 220.0).max(160.0);
        let age = (self.clock - started).max(0.0);
        let shown = if self.rich_width(body) <= max_body_w {
            body
        } else {
            let steps = ((age - STOP_MS).max(0.0) / ROLL_MS) as usize;
            let skip = steps % (body.chars().count() + 6);
            let from = body.char_indices().nth(skip).map_or(body.len(), |c| c.0);
            self.rich_prefix(&body[from..], max_body_w)
        };
        // The Pigeon flies over the text line and reveals what's behind it.
        let shown_w = self.rich_width(shown);
        let full_w = sender_w + sep_w + shown_w;
        let period = effects.period(vfs, PIGEON_EFFECT).unwrap_or(2145.0);
        let effect_at = at + Vec2::new(0.0, 4.0);
        let animate = self.broadcast.banner_animate && age < period;
        let visible_w = animate
            .then(|| effects.first_part_offset(vfs, PIGEON_EFFECT, age))
            .flatten()
            .map_or(full_w, |off| {
                (effect_at.x + off.x - text_at.x).clamp(0.0, full_w)
            });
        let reveal = |s: &'_ str, from: f32, width: f32| {
            if visible_w >= from + width {
                s.len()
            } else {
                self.rich_prefix(s, visible_w - from).len()
            }
        };
        // 1px black shadow, as `CDlgShowPigeon::Show`.
        let shown_name = &sender[..reveal(sender, 0.0, sender_w)];
        pen.shaded(&self.font, shown_name, text_at, 1.0, PX, SENDER_COLOR);
        let sep_at = text_at + Vec2::X * sender_w;
        let sep = &sep[..reveal(sep, sender_w, sep_w)];
        pen.shaded(&self.font, sep, sep_at, 1.0, PX, WHITE);
        let body_at = sep_at + Vec2::X * sep_w;
        let revealed = &shown[..reveal(shown, sender_w + sep_w, shown_w)];
        self.rich_line(pen, revealed, body_at + 1.0, BLACK);
        // `CGameMsg::GetChannelColor(0x7d1)` (`0xFFFFFF00` default).
        self.rich_line(pen, revealed, body_at, MSG_BODY);
        if !name.eq_ignore_ascii_case(&self.me) {
            let size = Vec2::new(sender_w, PX + 2.0);
            self.touch("broadcast-banner-sender", text_at, size, true);
        }
        if animate {
            effects.draw_screen(
                vfs,
                pen.gfx,
                pen.f,
                PIGEON_EFFECT,
                effect_at,
                1.0,
                age,
                false,
            );
        }
    }

    /// A line of the list: who sent it and what.
    fn broadcast_row(
        &self,
        pen: &mut Pen,
        at: Vec2,
        (name_x, name_w): (f32, f32),
        (sender, role): (&str, net::Role),
        body: &str,
    ) {
        let mine = sender.eq_ignore_ascii_case(&self.me);
        let name_color = if mine { WHITE } else { SENDER_COLOR };
        let name_at = at + Vec2::X * name_x;
        self.fitted(pen, &role.tagged(sender), name_at, name_w, PX, name_color);
        let body_at = at + Vec2::new(0.0, 15.0);
        if self.rich_width(body) <= ROW_W {
            self.rich_line(pen, body, body_at, kit::CREAM);
        } else {
            let start = self.rich_prefix(body, ROW_W - self.font.width("…", PX));
            self.rich_line(pen, &format!("{start}…"), body_at, kit::CREAM);
        }
        let rule = Vec2::new(ROW_W, pen.f.hairline());
        let rule_at = at + Vec2::new(0.0, ROW_H - 3.0);
        pen.fill(rule_at, rule, [0.5, 0.5, 1.0, 0.25]);
    }

    /// Broadcast queue and history window (`CDlgPigeonQuery`, dialog `294`).
    pub(super) fn broadcast_window(&mut self, pen: &mut Pen) {
        self.broadcast_list(pen);
        self.broadcast_ask(pen);
    }

    fn broadcast_list(&mut self, pen: &mut Pen) {
        let Some(at) = self.at(WINDOW_KEY).filter(|_| self.broadcast.open) else {
            return;
        };
        let size = WINDOW_SIZE;
        let title = data::text("broadcast_title");
        self.titled_panel(pen, WINDOW_KEY, (at, size), title, false);
        self.close_button(pen, "broadcast-close", at + close_pos(size.x));

        let row_at = |i: usize| at + Vec2::new(PAD, ROWS_TOP + i as f32 * ROW_H);
        if self.broadcast.tab.is_queue() {
            let queue = std::mem::take(&mut self.broadcast.queue);
            for (i, entry) in queue.iter().take(BROADCAST_PAGE_SIZE).enumerate() {
                let row = row_at(i);
                let rank = format!("{}.", entry.position + 1);
                pen.text(&self.font, &rank, row, PX, ORDER_COLOR);
                let name = (24.0, PROMOTE_X - 28.0);
                self.broadcast_row(pen, row, name, (&entry.sender, entry.role), &entry.body);
                if entry.position > 0 && entry.sender.eq_ignore_ascii_case(&self.me) {
                    let mut to = row + Vec2::new(PROMOTE_X, -3.0);
                    for (kind, word, cost) in [
                        ("urgent", "broadcast_urgent_five", BROADCAST_URGENT_COST),
                        ("top", "broadcast_urgent_top", BROADCAST_TOP_COST),
                    ] {
                        let key = format!("broadcast-{kind} {}", entry.id);
                        let label = format!("{} ({})", data::text(word), short_cost(cost));
                        let size = Vec2::new(PROMOTE_W, 18.0);
                        self.word_button(pen, &key, (to, size), &label, Look::Up);
                        to.x += PROMOTE_W + 4.0;
                    }
                }
                if entry.addition > 0 {
                    let add = format!("+{}", short_cost(entry.addition));
                    let left = ROW_W - self.font.width(&add, PX);
                    let add_at = row + Vec2::X * left;
                    pen.text(&self.font, &add, add_at, PX, ADDITION_COLOR);
                }
            }
            self.broadcast.queue = queue;
        } else {
            let start = self.broadcast.page as usize * BROADCAST_PAGE_SIZE;
            let sent = self.broadcast.sent(&self.me).enumerate().skip(start);
            let mut contacts = Vec::new();
            for (i, (n, r)) in sent.take(BROADCAST_PAGE_SIZE).enumerate() {
                let name = (0.0, ROW_W - 60.0);
                self.broadcast_row(pen, row_at(i), name, (&r.sender, r.role), &r.body);
                if !r.sender.eq_ignore_ascii_case(&self.me) {
                    contacts.push((i, n));
                }
            }
            let word = data::text("broadcast_contact");
            for (i, n) in contacts {
                let place = (
                    row_at(i) + Vec2::new(ROW_W - 54.0, -3.0),
                    Vec2::new(54.0, 18.0),
                );
                self.word_button(
                    pen,
                    &format!("broadcast-contact {n}"),
                    place,
                    word,
                    Look::Up,
                );
            }
        }

        let empty = match self.broadcast.tab.is_queue() {
            true => self.broadcast.queue.is_empty(),
            false => self.broadcast.sent(&self.me).next().is_none(),
        };
        if empty {
            let word = data::text("broadcast_none");
            let left = (ROW_W - self.font.width(word, PX)) / 2.0;
            let word_at = row_at(4) + Vec2::X * left.floor();
            pen.text(&self.font, word, word_at, PX, subclass::GREY);
        }

        // Page up / down controls on the right side (matching GUI.ini 294-1531 / 294-1532).
        let right = at + Vec2::new(size.x - PAD - 12.0, ROWS_TOP);
        for (key, section, y) in [
            ("broadcast-prev", "button173", 0.0),
            ("broadcast-next", "button174", 9.0 * ROW_H + 8.0),
        ] {
            let to = right + Vec2::Y * y;
            self.picture_icon(pen, key, section, to, Vec2::splat(20.0));
        }
        let pages = self.broadcast.pages(&self.me);
        let page = format!("{}/{pages}", self.broadcast.page + 1);
        let x = right.x + (20.0 - self.font.width(&page, PX)) / 2.0;
        let page_at = Vec2::new(x.floor(), right.y + 4.5 * ROW_H);
        pen.text(&self.font, &page, page_at, PX, kit::CREAM);

        let mut to = at + Vec2::new(PAD, size.y - PAD - kit::PILL_H);
        for (tab, key, word, width) in TABS {
            let look = if self.broadcast.tab == tab {
                Look::On
            } else {
                Look::held(self.held(key))
            };
            let button = self.pill.show(pen, to, width, data::text(word), look);
            self.touch(key, to, button, true);
            to.x += button.x + 4.0;
        }
    }

    /// Confirmation dialog (`CDlgPigeonConfirm`, dialog `296`).
    fn broadcast_ask(&mut self, pen: &mut Pen) {
        let home = ((self.screen - CONFIRM_SIZE) / 2.0).floor();
        let at = self.layout_window("0-296", home, CONFIRM_SIZE);
        let Some(Confirm { question, body, .. }) = &self.broadcast.confirm else {
            return;
        };
        self.window(pen, at, CONFIRM_SIZE);
        let middle = |width: f32| (at.x + ((CONFIRM_SIZE.x - width) / 2.0).max(PAD)).floor();
        let question = question.say();
        let ask_at = Vec2::new(middle(self.font.width(&question, PX)), at.y + 30.0);
        pen.text(&self.font, &question, ask_at, PX, kit::BRASS);
        let lines = self.wrap_rich(body, CONFIRM_SIZE.x - PAD * 2.0);
        for (i, line) in lines.iter().take(2).enumerate() {
            let y = at.y + 56.0 + i as f32 * 16.0;
            self.rich_line(
                pen,
                line,
                Vec2::new(middle(self.rich_width(line)), y),
                WHITE,
            );
        }
        self.touch("0-296", at, CONFIRM_SIZE, false);
        for (key, word, x) in [
            ("broadcast-confirm-ok", "broadcast_yes", 56.0),
            ("broadcast-confirm-cancel", "broadcast_no", 192.0),
        ] {
            let to = at + Vec2::new(x, CONFIRM_SIZE.y - PAD - kit::PILL_H);
            self.pill_at(pen, key, to, 72.0, data::text(word));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broadcast_channel_opens_confirm_and_queues_send_action() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.me = "Hero".into();
        ui.activate("174-1549");
        ui.focus_chat();
        ui.chat_text("Selling dragon ball!");
        assert!(ui.submit_chat("Hero", 0.0));
        assert!(ui.said.is_empty());
        assert!(ui.broadcast.confirm.is_some());
        ui.activate("broadcast-confirm-ok");
        assert!(ui.broadcast.confirm.is_none());
        assert_eq!(
            ui.broadcast_acts,
            vec![BroadcastAct::Send {
                body: "Selling dragon ball!".into()
            }]
        );
    }

    #[test]
    fn broadcast_tabs_and_banner_track_received_and_queue_pages() {
        let Some(mut game) = crate::test_game() else {
            return;
        };
        let ui = &mut game.ui;
        ui.me = "Hero".into();
        ui.broadcast_receive("Alice", net::Role::Player, "First", 100.0);
        ui.broadcast_receive("Hero", net::Role::Player, "Second", 200.0);
        assert_eq!(
            ui.broadcast
                .banner
                .as_ref()
                .map(|(s, _, b, _)| (s.as_str(), b.as_str())),
            Some(("Hero", "Second"))
        );
        ui.activate("broadcast-query");
        assert!(ui.broadcast.open);
        assert_eq!(ui.broadcast_acts, vec![BroadcastAct::QueryAll { page: 0 }]);
        ui.activate("broadcast-tab-my-sent");
        let sent: Vec<_> = ui.broadcast.sent(&ui.me).map(|r| r.body.as_str()).collect();
        assert_eq!(sent, ["Second"]);
        ui.activate("broadcast-tab-my-queue");
        ui.broadcast_page(
            true,
            0,
            1,
            vec![BroadcastEntry {
                id: 7,
                position: 3,
                sender: "Hero".into(),
                role: net::Role::Player,
                addition: 0,
                body: "Wait".into(),
            }],
        );
        ui.activate("broadcast-urgent 7");
        assert!(ui.broadcast.confirm.is_some());
        ui.activate("broadcast-confirm-ok");
        assert_eq!(
            ui.broadcast_acts.last(),
            Some(&BroadcastAct::Urgent { id: 7 })
        );
    }
}
