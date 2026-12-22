use super::*;
use net::{
    BROADCAST_COST, BROADCAST_MAX_CHARS, BROADCAST_PAGE_SIZE, BROADCAST_TOP_COST,
    BROADCAST_URGENT_ADVANCE, BROADCAST_URGENT_COST, BroadcastAct, BroadcastEntry,
};

pub(super) const WINDOW_KEY: &str = "0-broadcast";
const WINDOW_SIZE: Vec2 = Vec2::new(360.0, 444.0);
const QUERY_TEX: &str = "data/main/ad_query.dds";
const QUERY_CLICK_TEX: &str = "data/main/ad_queryClick.dds";
const BANNER_BTN_SIZE: Vec2 = Vec2::new(31.0, 22.0);
const PAD: f32 = 26.0;
const ROW_H: f32 = 34.0;
const ROWS_TOP: f32 = 44.0;
const ROW_W: f32 = WINDOW_SIZE.x - PAD * 2.0 - 24.0;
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BroadcastTab {
    #[default]
    Queue,
    MyQueue,
    Sent,
    MySent,
}

impl BroadcastTab {
    fn is_queue(self) -> bool {
        matches!(self, Self::Queue | Self::MyQueue)
    }

    fn is_mine(self) -> bool {
        matches!(self, Self::MyQueue | Self::MySent)
    }
}

#[derive(Clone, Debug)]
enum BroadcastConfirm {
    Send {
        body: String,
    },
    Urgent {
        id: u32,
        target_rank: u32,
        body: String,
    },
    UrgentTop {
        id: u32,
        body: String,
    },
}

#[derive(Clone, Debug)]
pub(super) struct ReceivedBroadcast {
    sender: String,
    body: String,
}

#[derive(Default)]
pub(super) struct BroadcastUi {
    pub open: bool,
    pub tab: BroadcastTab,
    pub page: u32,
    pub total: u32,
    pub queue: Vec<BroadcastEntry>,
    pub received: Vec<ReceivedBroadcast>,
    pub banner: Option<(String, String, f64)>,
    banner_animate: bool,
    confirm: Option<BroadcastConfirm>,
}

impl BroadcastUi {
    #[cfg(test)]
    pub(super) fn has_confirm(&self) -> bool {
        self.confirm.is_some()
    }
}

fn short_cost(n: u32) -> String {
    if n >= 1_000 && n.is_multiple_of(1_000) {
        format!("{}k", n / 1_000)
    } else {
        data::number(n)
    }
}

impl Ui {
    pub(super) fn register_broadcast_controls(controls: &mut HashMap<String, Control>) {
        controls.insert(
            WINDOW_KEY.into(),
            Control {
                pos: Vec2::new(100.0, 52.0),
                size: WINDOW_SIZE,
                base: 1,
                ani: None,
                stacked: false,
            },
        );
    }

    pub fn broadcast_page(
        &mut self,
        mine: bool,
        page: u32,
        total: u32,
        entries: Vec<BroadcastEntry>,
    ) {
        if self.broadcast.tab.is_queue() && self.broadcast.tab.is_mine() == mine {
            self.broadcast.page = page;
            self.broadcast.total = total;
            self.broadcast.queue = entries;
        }
    }

    pub fn broadcast_queued(&mut self, rank: u32) {
        self.notice(net::Line::new("broadcast_queued").with(net::Arg::Number(rank)));
        if self.broadcast.open && self.broadcast.tab.is_queue() {
            self.query_broadcast(self.broadcast.page);
        }
    }

    pub fn broadcast_promoted(&mut self, rank: u32, top: bool) {
        if top {
            self.notice("broadcast_promoted_top");
        } else {
            self.notice(net::Line::new("broadcast_promoted").with(net::Arg::Number(rank)));
        }
        if self.broadcast.open && self.broadcast.tab.is_queue() {
            self.query_broadcast(self.broadcast.page);
        }
    }

    pub fn broadcast_receive(&mut self, sender: &str, body: &str, now: f64) {
        if self.pm.is_blacklisted(sender) {
            return;
        }
        self.broadcast.received.insert(
            0,
            ReceivedBroadcast {
                sender: sender.to_string(),
                body: body.to_string(),
            },
        );
        self.broadcast.received.truncate(SENT_CAP);
        self.broadcast.banner = Some((sender.to_string(), body.to_string(), now));
        self.broadcast.banner_animate = true;
    }

    pub fn broadcast_last(&mut self, sender: &str, body: &str) {
        self.broadcast.received.insert(
            0,
            ReceivedBroadcast {
                sender: sender.to_string(),
                body: body.to_string(),
            },
        );
        self.broadcast.received.truncate(SENT_CAP);
        self.broadcast.banner = Some((sender.to_string(), body.to_string(), 0.0));
        self.broadcast.banner_animate = false;
    }

    pub(super) fn prompt_broadcast_send(&mut self, body: &str) -> bool {
        let trimmed = body.trim();
        if trimmed.is_empty() {
            return false;
        }
        if trimmed.chars().count() > BROADCAST_MAX_CHARS {
            self.notice("broadcast_too_long");
            return false;
        }
        self.broadcast.confirm = Some(BroadcastConfirm::Send {
            body: trimmed.to_string(),
        });
        true
    }

    pub(super) fn broadcast_open(&self) -> bool {
        self.broadcast.open
    }

    pub(super) fn close_broadcast(&mut self) {
        self.broadcast.open = false;
    }

    pub(super) fn close_broadcast_confirm(&mut self) -> bool {
        self.broadcast.confirm.take().is_some()
    }

    pub(super) fn query_broadcast(&mut self, page: u32) {
        let act = if self.broadcast.tab.is_mine() {
            BroadcastAct::QueryMine { page }
        } else {
            BroadcastAct::QueryAll { page }
        };
        self.broadcast_acts.push(act);
    }

    pub(super) fn broadcast_click(&mut self, key: &str) {
        match key {
            "broadcast-query" => {
                self.broadcast.open = !self.broadcast.open;
                if self.broadcast.open && self.broadcast.tab.is_queue() {
                    self.query_broadcast(self.broadcast.page);
                }
            }
            "broadcast-close" => {
                self.broadcast.open = false;
            }
            "broadcast-tab-queue" => {
                self.broadcast.tab = BroadcastTab::Queue;
                self.broadcast.page = 0;
                self.query_broadcast(0);
            }
            "broadcast-tab-my-queue" => {
                self.broadcast.tab = BroadcastTab::MyQueue;
                self.broadcast.page = 0;
                self.query_broadcast(0);
            }
            "broadcast-tab-sent" => {
                self.broadcast.tab = BroadcastTab::Sent;
                self.broadcast.page = 0;
            }
            "broadcast-tab-my-sent" => {
                self.broadcast.tab = BroadcastTab::MySent;
                self.broadcast.page = 0;
            }
            "broadcast-prev" => {
                if self.broadcast.page > 0 {
                    let page = self.broadcast.page - 1;
                    self.broadcast.page = page;
                    if self.broadcast.tab.is_queue() {
                        self.query_broadcast(page);
                    }
                }
            }
            "broadcast-next" => {
                let total = self.current_broadcast_total();
                let max_page = if total == 0 {
                    0
                } else {
                    (total - 1) / BROADCAST_PAGE_SIZE as u32
                };
                if self.broadcast.page < max_page {
                    let page = self.broadcast.page + 1;
                    self.broadcast.page = page;
                    if self.broadcast.tab.is_queue() {
                        self.query_broadcast(page);
                    }
                }
            }
            "broadcast-confirm-ok" => {
                if let Some(confirm) = self.broadcast.confirm.take() {
                    let act = match confirm {
                        BroadcastConfirm::Send { body } => BroadcastAct::Send { body },
                        BroadcastConfirm::Urgent { id, .. } => BroadcastAct::Urgent { id },
                        BroadcastConfirm::UrgentTop { id, .. } => BroadcastAct::UrgentTop { id },
                    };
                    self.broadcast_acts.push(act);
                }
            }
            "broadcast-confirm-cancel" => {
                self.broadcast.confirm = None;
            }
            _ => {
                if let Some(id) = key
                    .strip_prefix("broadcast-urgent ")
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    if let Some(e) = self.broadcast.queue.iter().find(|e| e.id == id) {
                        let target_rank =
                            (e.position as usize).saturating_sub(BROADCAST_URGENT_ADVANCE) as u32
                                + 1;
                        self.broadcast.confirm = Some(BroadcastConfirm::Urgent {
                            id,
                            target_rank,
                            body: e.body.clone(),
                        });
                    }
                } else if let Some(id) = key
                    .strip_prefix("broadcast-top ")
                    .and_then(|s| s.parse::<u32>().ok())
                {
                    if let Some(e) = self.broadcast.queue.iter().find(|e| e.id == id) {
                        self.broadcast.confirm = Some(BroadcastConfirm::UrgentTop {
                            id,
                            body: e.body.clone(),
                        });
                    }
                } else if let Some(idx) = key
                    .strip_prefix("broadcast-contact ")
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    let name = self.filtered_received().get(idx).map(|r| r.sender.clone());
                    if let Some(name) = name {
                        self.open_whisper(&name, None);
                    }
                } else if key == "broadcast-banner-sender"
                    && let Some((sender, _, _)) = &self.broadcast.banner
                    && !sender.eq_ignore_ascii_case(&self.me)
                {
                    let name = sender.clone();
                    self.open_whisper(&name, None);
                }
            }
        }
    }

    fn filtered_received(&self) -> Vec<&ReceivedBroadcast> {
        self.broadcast
            .received
            .iter()
            .filter(|r| !self.broadcast.tab.is_mine() || r.sender.eq_ignore_ascii_case(&self.me))
            .collect()
    }

    fn current_broadcast_total(&self) -> u32 {
        if self.broadcast.tab.is_queue() {
            self.broadcast.total
        } else {
            self.filtered_received().len() as u32
        }
    }

    fn truncate_rich(&self, s: &str, max_w: f32) -> String {
        if self.rich_width(s) <= max_w {
            return s.to_string();
        }
        let ell_w = self.font.width("…", PX);
        let mut out = String::new();
        let mut w = 0.0;
        let mut buf = [0u8; 4];
        for c in s.chars() {
            let cw = self.rich_width(c.encode_utf8(&mut buf));
            if w + cw + ell_w > max_w && !out.is_empty() {
                out.push('…');
                break;
            }
            out.push(c);
            w += cw;
        }
        out
    }

    /// Top-left position of the broadcast strip (`CDlgShowPigeon`, dialog `295`),
    /// above the chat slider thumb.
    pub(super) fn broadcast_banner_at(&self) -> Vec2 {
        self.at("357-1198").map_or_else(
            || Vec2::new(8.0, (self.screen.y - kit::ORB_SHOWN.y - 120.0).max(24.0)),
            |base| {
                let thumb = base + Vec2::new(0.0, self.chat_slider);
                Vec2::new(8.0, (thumb.y - BANNER_BTN_SIZE.y - 10.0).floor())
            },
        )
    }

    pub(super) fn broadcast_tip(&self) -> Option<String> {
        (self.hit(self.mouse) == Some("broadcast-query"))
            .then(|| data::text("broadcast_query_tip").to_string())
    }

    /// Top-of-screen broadcast strip (`CDlgShowPigeon`, dialog `295`).
    pub(super) fn broadcast_banner(
        &mut self,
        gfx: &mut Gfx,
        f: &mut Frame,
        effects: &mut crate::effect::EffectDb,
        vfs: &tq::Vfs,
        dpi: f32,
        now: f64,
    ) {
        // Original `CMyShellDlg` (`0x6b171f..0x6b1751`): place `CDlgShowPigeon` at
        // `(slider.left, slider.top - slider.width)` using `CDlgGameMsgPrefix` (`357-1198`).
        let banner_at = self.broadcast_banner_at();
        let held = self.down.as_deref() == Some("broadcast-query");
        let tex = if held { QUERY_CLICK_TEX } else { QUERY_TEX };
        if let Some(ts) = gfx.texture_size(tex) {
            f.quad(
                tex,
                banner_at,
                BANNER_BTN_SIZE,
                [0.0, 0.0, BANNER_BTN_SIZE.x / ts.x, BANNER_BTN_SIZE.y / ts.y],
                WHITE,
            );
        } else {
            let color = if held { kit::BRASS } else { kit::WELL };
            kit::fill(gfx, f, banner_at, BANNER_BTN_SIZE, color);
            kit::outline(gfx, f, banner_at, BANNER_BTN_SIZE, kit::BRASS_DARK);
            let label = "BC";
            let tx = banner_at.x + ((BANNER_BTN_SIZE.x - self.font.width(label, PX)) / 2.0).floor();
            let ty = banner_at.y + ((BANNER_BTN_SIZE.y - PX) / 2.0).floor();
            self.font
                .draw(gfx, f, label, Vec2::new(tx, ty), PX, kit::CREAM, dpi);
        }
        self.hot
            .push(("broadcast-query".into(), banner_at, BANNER_BTN_SIZE, true));

        let Some((sender, body, started)) = self.broadcast.banner.clone() else {
            return;
        };
        let text_x = banner_at.x + BANNER_BTN_SIZE.x + 6.0;
        let text_y = banner_at.y + 4.0;
        let sep = ": ";
        let sender_w = self.font.width(&sender, PX);
        let sep_w = self.font.width(sep, PX);
        let max_body_w = (self.screen.x - text_x - sender_w - sep_w - 220.0).max(160.0);

        // Subtle backing strip so white text reads clearly over bright ground tiles.
        let sep_x = text_x + sender_w;
        let body_x = sep_x + sep_w;
        let shown: String = if self.rich_width(&body) <= max_body_w {
            body
        } else {
            let chars: Vec<char> = body.chars().collect();
            let elapsed = (now - started).max(0.0);
            let skip = if elapsed > STOP_MS {
                (((elapsed - STOP_MS) / ROLL_MS) as usize) % (chars.len() + 6)
            } else {
                0
            };
            let mut out = String::new();
            let mut w = 0.0;
            let mut buf = [0u8; 4];
            for &c in chars.iter().skip(skip) {
                let cw = self.rich_width(c.encode_utf8(&mut buf));
                if w + cw > max_body_w {
                    break;
                }
                out.push(c);
                w += cw;
            }
            out
        };
        // Anchor the Pigeon directly over the text line (measured +5.5px from `-1.5`).
        let animate = self.broadcast.banner_animate;
        let age = (now - started).max(0.0);
        let period = effects.period(vfs, PIGEON_EFFECT).unwrap_or(2145.0);
        let effect_at = Vec2::new(banner_at.x, banner_at.y + 4.0);
        let full_w = sender_w + sep_w + self.rich_width(&shown);
        // Reveal directly behind the Pigeon's actual rendered X position from `1.C3`.
        let visible_w = if !animate || age >= period {
            full_w
        } else if let Some(off) = effects.first_part_offset(vfs, PIGEON_EFFECT, age) {
            (effect_at.x + off.x - text_x).clamp(0.0, full_w)
        } else {
            full_w
        };

        let reveal_prefix = |s: &str, budget: f32| -> String {
            if budget <= 0.0 {
                return String::new();
            }
            let mut out = String::new();
            let mut used = 0.0;
            let mut buf = [0u8; 4];
            for c in s.chars() {
                let cw = self.rich_width(c.encode_utf8(&mut buf));
                if used + cw > budget {
                    break;
                }
                out.push(c);
                used += cw;
            }
            out
        };

        let shown_sender = if visible_w >= sender_w {
            sender.clone()
        } else {
            reveal_prefix(&sender, visible_w)
        };
        let shown_sep = if visible_w > sender_w {
            if visible_w >= sender_w + sep_w {
                sep.to_string()
            } else {
                reveal_prefix(sep, visible_w - sender_w)
            }
        } else {
            String::new()
        };
        let revealed_body = if visible_w > sender_w + sep_w {
            let body_budget = visible_w - sender_w - sep_w;
            if body_budget >= self.rich_width(&shown) {
                shown
            } else {
                reveal_prefix(&shown, body_budget)
            }
        } else {
            String::new()
        };

        if !shown_sender.is_empty() {
            // Draw sender name + ": " with 1px black shadow matching `CDlgShowPigeon::Show`.
            self.font.draw(
                gfx,
                f,
                &shown_sender,
                Vec2::new(text_x + 1.0, text_y + 1.0),
                PX,
                BLACK,
                dpi,
            );
            self.font.draw(
                gfx,
                f,
                &shown_sender,
                Vec2::new(text_x, text_y),
                PX,
                SENDER_COLOR,
                dpi,
            );
        }
        if !sender.eq_ignore_ascii_case(&self.me) {
            self.hot.push((
                "broadcast-banner-sender".into(),
                Vec2::new(text_x, text_y),
                Vec2::new(sender_w, PX + 2.0),
                true,
            ));
        }

        if !shown_sep.is_empty() {
            self.font.draw(
                gfx,
                f,
                &shown_sep,
                Vec2::new(sep_x + 1.0, text_y + 1.0),
                PX,
                BLACK,
                dpi,
            );
            self.font
                .draw(gfx, f, &shown_sep, Vec2::new(sep_x, text_y), PX, WHITE, dpi);
        }

        if !revealed_body.is_empty() {
            let pieces = self.pieces(&revealed_body, BLACK);
            self.rich(
                gfx,
                f,
                &pieces,
                Vec2::new(body_x + 1.0, text_y + 1.0),
                dpi,
                now,
            );
            // `CDlgShowPigeon::Show` passes `CGameMsg::GetChannelColor(0x7d1)` (`0xFFFFFF00` default).
            let pieces = self.pieces(&revealed_body, MSG_BODY);
            self.rich(gfx, f, &pieces, Vec2::new(body_x, text_y), dpi, now);
        }

        if animate && age < period {
            effects.draw_screen(vfs, gfx, f, PIGEON_EFFECT, effect_at, 1.0, age, false);
        }
    }

    /// Broadcast queue and history window (`CDlgPigeonQuery`, dialog `294`).
    pub(super) fn broadcast_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        if self.broadcast.open
            && let Some(at) = self.at(WINDOW_KEY)
        {
            let size = self.size(WINDOW_KEY);
            self.panel(gfx, f, at, size);
            self.hot.push((WINDOW_KEY.into(), at, size, false));

            self.title.draw(
                gfx,
                f,
                data::text("channel_broadcast"),
                at + Vec2::new(PAD, 14.0),
                PX,
                kit::BRASS,
                dpi,
            );

            let close_at = at + Vec2::new(size.x - PAD - 12.0, 14.0);
            let close_size = Vec2::splat(16.0);
            let held = self.down.as_deref() == Some("broadcast-close");
            self.pic_button(
                gfx,
                f,
                "broadcast-close",
                "public_closesignbtn",
                close_at,
                close_size,
                held,
            );

            // Rows (10 per page).
            let tab = self.broadcast.tab;
            if tab.is_queue() {
                let entries = self.broadcast.queue.clone();
                let me = self.me.clone();
                for (i, entry) in entries.iter().take(BROADCAST_PAGE_SIZE).enumerate() {
                    let row_at = at + Vec2::new(PAD, ROWS_TOP + i as f32 * ROW_H);
                    let rank = entry.position + 1;
                    let rank_s = format!("{rank}.");
                    self.font
                        .draw(gfx, f, &rank_s, row_at, PX, ORDER_COLOR, dpi);
                    let name_x = row_at.x + 24.0;
                    let mine = entry.sender.eq_ignore_ascii_case(&me);
                    let name_color = if mine { WHITE } else { SENDER_COLOR };
                    self.font.draw(
                        gfx,
                        f,
                        &entry.sender,
                        Vec2::new(name_x, row_at.y),
                        PX,
                        name_color,
                        dpi,
                    );

                    if mine && entry.position > 0 {
                        let btn_y = row_at.y - 1.0;
                        let up_label = format!(
                            "{} ({})",
                            data::text("broadcast_urgent_five"),
                            short_cost(BROADCAST_URGENT_COST)
                        );
                        let top_label = format!(
                            "{} ({})",
                            data::text("broadcast_urgent_top"),
                            short_cost(BROADCAST_TOP_COST)
                        );
                        let key5 = format!("broadcast-urgent {}", entry.id);
                        let key1 = format!("broadcast-top {}", entry.id);
                        let b5_at = Vec2::new(at.x + 132.0, btn_y);
                        let b5_sz = self.pill.draw(
                            gfx,
                            f,
                            &self.font,
                            b5_at,
                            56.0,
                            &up_label,
                            self.down.as_deref() == Some(key5.as_str()),
                            dpi,
                        );
                        self.hot.push((key5, b5_at, b5_sz, true));
                        let b1_at = Vec2::new(b5_at.x + b5_sz.x + 4.0, btn_y);
                        let b1_sz = self.pill.draw(
                            gfx,
                            f,
                            &self.font,
                            b1_at,
                            56.0,
                            &top_label,
                            self.down.as_deref() == Some(key1.as_str()),
                            dpi,
                        );
                        self.hot.push((key1, b1_at, b1_sz, true));
                    }

                    if entry.addition > 0 {
                        let add = format!("+{}", short_cost(entry.addition));
                        let ax = at.x + PAD + ROW_W - self.font.width(&add, PX);
                        self.font.draw(
                            gfx,
                            f,
                            &add,
                            Vec2::new(ax, row_at.y),
                            PX,
                            ADDITION_COLOR,
                            dpi,
                        );
                    }

                    let body_at = row_at + Vec2::new(0.0, 15.0);
                    let body = self.truncate_rich(&entry.body, ROW_W);
                    let pieces = self.pieces(&body, kit::CREAM);
                    self.rich(gfx, f, &pieces, body_at, dpi, now);
                    kit::fill(
                        gfx,
                        f,
                        row_at + Vec2::new(0.0, ROW_H - 3.0),
                        Vec2::new(ROW_W, f.hairline()),
                        [0.5, 0.5, 1.0, 0.25],
                    );
                }
            } else {
                let start = self.broadcast.page as usize * BROADCAST_PAGE_SIZE;
                let items: Vec<(usize, String, String)> = self
                    .filtered_received()
                    .into_iter()
                    .enumerate()
                    .skip(start)
                    .take(BROADCAST_PAGE_SIZE)
                    .map(|(idx, r)| (idx, r.sender.clone(), r.body.clone()))
                    .collect();
                for (row_i, (global_idx, sender, body)) in items.into_iter().enumerate() {
                    let row_at = at + Vec2::new(PAD, ROWS_TOP + row_i as f32 * ROW_H);
                    let mine = sender.eq_ignore_ascii_case(&self.me);
                    let name_color = if mine { WHITE } else { SENDER_COLOR };
                    self.font.draw(gfx, f, &sender, row_at, PX, name_color, dpi);
                    if !mine {
                        let key = format!("broadcast-contact {global_idx}");
                        let label = data::text("broadcast_contact");
                        let bw = 54.0;
                        let bat = Vec2::new(at.x + PAD + ROW_W - bw, row_at.y - 1.0);
                        let bsz = self.pill.draw(
                            gfx,
                            f,
                            &self.font,
                            bat,
                            bw,
                            label,
                            self.down.as_deref() == Some(key.as_str()),
                            dpi,
                        );
                        self.hot.push((key, bat, bsz, true));
                    }
                    let body_at = row_at + Vec2::new(0.0, 15.0);
                    let fitted = self.truncate_rich(&body, ROW_W);
                    let pieces = self.pieces(&fitted, kit::CREAM);
                    self.rich(gfx, f, &pieces, body_at, dpi, now);
                    kit::fill(
                        gfx,
                        f,
                        row_at + Vec2::new(0.0, ROW_H - 3.0),
                        Vec2::new(ROW_W, f.hairline()),
                        [0.5, 0.5, 1.0, 0.25],
                    );
                }
            }

            // Page up / down controls on the right side (matching GUI.ini 294-1531 / 294-1532).
            let arrow = Vec2::splat(20.0);
            let up_at = at + Vec2::new(size.x - PAD - 12.0, ROWS_TOP);
            let down_at = at + Vec2::new(size.x - PAD - 12.0, ROWS_TOP + 9.0 * ROW_H + 8.0);
            self.pic_button(
                gfx,
                f,
                "broadcast-prev",
                "button173",
                up_at,
                arrow,
                self.down.as_deref() == Some("broadcast-prev"),
            );
            self.pic_button(
                gfx,
                f,
                "broadcast-next",
                "button174",
                down_at,
                arrow,
                self.down.as_deref() == Some("broadcast-next"),
            );

            // Page counter.
            let total = self.current_broadcast_total();
            let pages = total.div_ceil(BROADCAST_PAGE_SIZE as u32).max(1);
            let page_text = format!("{}/{pages}", self.broadcast.page + 1);
            let px = at.x + size.x - PAD - 12.0 + (20.0 - self.font.width(&page_text, PX)) / 2.0;
            self.font.draw(
                gfx,
                f,
                &page_text,
                Vec2::new(px.floor(), ROWS_TOP + at.y + 4.5 * ROW_H),
                PX,
                kit::CREAM,
                dpi,
            );

            // Bottom tabs inside frame border.
            let tab_y = at.y + size.y - PAD - kit::PILL.1 as f32;
            let tabs = [
                (
                    "broadcast-tab-queue",
                    BroadcastTab::Queue,
                    data::text("broadcast_tab_queue"),
                    68.0,
                ),
                (
                    "broadcast-tab-my-queue",
                    BroadcastTab::MyQueue,
                    data::text("broadcast_tab_my_queue"),
                    84.0,
                ),
                (
                    "broadcast-tab-sent",
                    BroadcastTab::Sent,
                    data::text("broadcast_tab_sent"),
                    70.0,
                ),
                (
                    "broadcast-tab-my-sent",
                    BroadcastTab::MySent,
                    data::text("broadcast_tab_my_sent"),
                    72.0,
                ),
            ];
            let mut tx = at.x + PAD;
            for (key, which, label, width) in tabs {
                let held = self.down.as_deref() == Some(key);
                let active = self.broadcast.tab == which;
                let sz = self.pill.draw_colored(
                    gfx,
                    f,
                    &self.title,
                    Vec2::new(tx, tab_y),
                    width,
                    label,
                    held,
                    if active { kit::BRASS } else { kit::CREAM },
                    dpi,
                );
                if active {
                    kit::outline(gfx, f, Vec2::new(tx, tab_y), sz, kit::BRASS);
                }
                self.hot.push((key.into(), Vec2::new(tx, tab_y), sz, true));
                tx += sz.x + 4.0;
            }
        }

        // Confirmation dialog (`CDlgPigeonConfirm`, dialog `296`).
        if let Some(confirm) = self.broadcast.confirm.clone() {
            let at = ((self.screen - CONFIRM_SIZE) / 2.0).floor();
            self.panel(gfx, f, at, CONFIRM_SIZE);
            self.hot
                .push(("broadcast-modal".into(), at, CONFIRM_SIZE, false));

            let (question, body) = match &confirm {
                BroadcastConfirm::Send { body } => (
                    net::Line::new("broadcast_confirm_send")
                        .with(net::Arg::Number(BROADCAST_COST))
                        .say(),
                    body.as_str(),
                ),
                BroadcastConfirm::Urgent {
                    target_rank, body, ..
                } => (
                    net::Line::new("broadcast_confirm_urgent")
                        .with(net::Arg::Number(BROADCAST_URGENT_COST))
                        .with(net::Arg::Number(*target_rank))
                        .say(),
                    body.as_str(),
                ),
                BroadcastConfirm::UrgentTop { body, .. } => (
                    net::Line::new("broadcast_confirm_top")
                        .with(net::Arg::Number(BROADCAST_TOP_COST))
                        .say(),
                    body.as_str(),
                ),
            };

            let inner_w = CONFIRM_SIZE.x - PAD * 2.0;
            let qx = at.x + ((CONFIRM_SIZE.x - self.font.width(&question, PX)) / 2.0).max(PAD);
            self.font.draw(
                gfx,
                f,
                &question,
                Vec2::new(qx.floor(), at.y + 30.0),
                PX,
                kit::BRASS,
                dpi,
            );

            for (i, line) in self
                .wrap_rich(body, inner_w)
                .into_iter()
                .take(2)
                .enumerate()
            {
                let lx = at.x + ((CONFIRM_SIZE.x - self.rich_width(&line)) / 2.0).max(PAD);
                let pieces = self.pieces(&line, WHITE);
                self.rich(
                    gfx,
                    f,
                    &pieces,
                    Vec2::new(lx.floor(), at.y + 56.0 + i as f32 * 16.0),
                    dpi,
                    now,
                );
            }

            let btn_y = at.y + CONFIRM_SIZE.y - PAD - kit::PILL.1 as f32;
            let ok_at = Vec2::new(at.x + 56.0, btn_y);
            let cancel_at = Vec2::new(at.x + CONFIRM_SIZE.x - 56.0 - 72.0, btn_y);
            let ok_sz = self.pill.draw_colored(
                gfx,
                f,
                &self.title,
                ok_at,
                72.0,
                data::text("broadcast_yes"),
                self.down.as_deref() == Some("broadcast-confirm-ok"),
                kit::BRASS,
                dpi,
            );
            let cancel_sz = self.pill.draw_colored(
                gfx,
                f,
                &self.title,
                cancel_at,
                72.0,
                data::text("broadcast_no"),
                self.down.as_deref() == Some("broadcast-confirm-cancel"),
                kit::BRASS,
                dpi,
            );
            self.hot
                .push(("broadcast-confirm-ok".into(), ok_at, ok_sz, true));
            self.hot.push((
                "broadcast-confirm-cancel".into(),
                cancel_at,
                cancel_sz,
                true,
            ));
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
        assert!(ui.broadcast.has_confirm());
        ui.activate("broadcast-confirm-ok");
        assert!(!ui.broadcast.has_confirm());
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
        ui.broadcast_receive("Alice", "First", 100.0);
        ui.broadcast_receive("Hero", "Second", 200.0);
        assert_eq!(
            ui.broadcast
                .banner
                .as_ref()
                .map(|(s, b, _)| (s.as_str(), b.as_str())),
            Some(("Hero", "Second"))
        );
        ui.activate("broadcast-query");
        assert!(ui.broadcast.open);
        assert_eq!(ui.broadcast_acts, vec![BroadcastAct::QueryAll { page: 0 }]);
        ui.activate("broadcast-tab-my-sent");
        assert_eq!(ui.filtered_received().len(), 1);
        assert_eq!(ui.filtered_received()[0].body, "Second");
        ui.activate("broadcast-tab-my-queue");
        ui.broadcast_page(
            true,
            0,
            1,
            vec![BroadcastEntry {
                id: 7,
                position: 3,
                sender: "Hero".into(),
                addition: 0,
                body: "Wait".into(),
            }],
        );
        ui.activate("broadcast-urgent 7");
        assert!(ui.broadcast.has_confirm());
        ui.activate("broadcast-confirm-ok");
        assert_eq!(
            ui.broadcast_acts.last(),
            Some(&BroadcastAct::Urgent { id: 7 })
        );
    }
}
