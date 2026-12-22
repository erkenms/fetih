use super::*;
use net::{
    BROADCAST_COST, BROADCAST_INTERVAL_MS, BROADCAST_MAX_CHARS, BROADCAST_PAGE_SIZE,
    BROADCAST_TOP_COST, BROADCAST_URGENT_ADVANCE, BROADCAST_URGENT_COST, BroadcastAct,
    BroadcastEntry,
};

pub(super) struct Broadcasts {
    entries: Vec<BroadcastEntry>,
    next_id: u32,
    last_sent: Option<f64>,
    last: Option<(String, String)>,
}

impl Broadcasts {
    pub(super) fn load(mut entries: Vec<BroadcastEntry>) -> Self {
        for (i, e) in entries.iter_mut().enumerate() {
            e.position = i as u32;
        }
        let next_id = entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        Self {
            entries,
            next_id,
            last_sent: None,
            last: None,
        }
    }

    pub(super) fn renumber(&mut self) {
        for (i, e) in self.entries.iter_mut().enumerate() {
            e.position = i as u32;
        }
    }

    pub(super) fn enqueue(&mut self, sender: String, body: String) -> (u32, u32) {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let pos = self.entries.len() as u32;
        self.entries.push(BroadcastEntry {
            id,
            position: pos,
            sender,
            addition: 0,
            body,
        });
        (id, pos + 1)
    }

    pub(super) fn page(
        &self,
        requested: u32,
        only_sender: Option<&str>,
    ) -> (u32, u32, Vec<BroadcastEntry>) {
        let matching: Vec<&BroadcastEntry> = self
            .entries
            .iter()
            .filter(|e| only_sender.is_none_or(|s| e.sender.eq_ignore_ascii_case(s)))
            .collect();
        let total = matching.len() as u32;
        let max_page = if matching.is_empty() {
            0
        } else {
            (matching.len() - 1) / BROADCAST_PAGE_SIZE
        } as u32;
        let page = requested.min(max_page);
        let start = page as usize * BROADCAST_PAGE_SIZE;
        let entries = matching
            .into_iter()
            .skip(start)
            .take(BROADCAST_PAGE_SIZE)
            .cloned()
            .collect();
        (page, total, entries)
    }

    pub(super) fn pop_due(&mut self, now: f64) -> Option<BroadcastEntry> {
        if self.entries.is_empty() {
            return None;
        }
        if self
            .last_sent
            .is_some_and(|t| now - t < BROADCAST_INTERVAL_MS)
        {
            return None;
        }
        let entry = self.entries.remove(0);
        self.last_sent = Some(now);
        self.last = Some((entry.sender.clone(), entry.body.clone()));
        self.renumber();
        Some(entry)
    }

    pub(super) fn check_promote(&self, id: u32, sender: &str) -> Result<usize, &'static str> {
        let Some(index) = self.entries.iter().position(|e| e.id == id) else {
            return Err("broadcast_missing");
        };
        if !self.entries[index].sender.eq_ignore_ascii_case(sender) {
            return Err("broadcast_not_owner");
        }
        if index == 0 {
            return Err("broadcast_already_first");
        }
        Ok(index)
    }

    pub(super) fn promote(&mut self, index: usize, top: bool, cost: u32) -> u32 {
        let target = if top {
            0
        } else {
            index.saturating_sub(BROADCAST_URGENT_ADVANCE)
        };
        let mut entry = self.entries.remove(index);
        entry.addition = entry.addition.saturating_add(cost);
        self.entries.insert(target, entry);
        self.renumber();
        (target + 1) as u32
    }
}

fn sanitize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_string()
}

impl World {
    pub(super) fn handle_broadcast(&mut self, conn: u32, act: BroadcastAct) {
        let Some(p) = self.players.get(&conn) else {
            return;
        };
        match act {
            BroadcastAct::QueryAll { page } => {
                let (page, total, entries) = self.broadcasts.page(page, None);
                p.tell(Down::BroadcastPage {
                    mine: false,
                    page,
                    total,
                    entries,
                });
            }
            BroadcastAct::QueryMine { page } => {
                let (page, total, entries) = self.broadcasts.page(page, Some(&p.hero.name));
                p.tell(Down::BroadcastPage {
                    mine: true,
                    page,
                    total,
                    entries,
                });
            }
            BroadcastAct::Send { body } => {
                let text = sanitize(&body);
                if text.is_empty() {
                    p.notice("broadcast_empty");
                    return;
                }
                if text.chars().count() > BROADCAST_MAX_CHARS {
                    p.notice("broadcast_too_long");
                    return;
                }
                if p.hero.silver < BROADCAST_COST {
                    p.notice(NO_SILVER);
                    return;
                }
                let sender = p.hero.name.clone();
                if !self.edit_items(conn, |hero| {
                    hero.silver -= BROADCAST_COST;
                    true
                }) {
                    return;
                }
                let (_, rank) = self.broadcasts.enqueue(sender, text);
                self.save_broadcasts();
                self.players[&conn].tell(Down::BroadcastQueued { rank });
            }
            BroadcastAct::Urgent { id } | BroadcastAct::UrgentTop { id } => {
                let top = matches!(act, BroadcastAct::UrgentTop { .. });
                let cost = if top {
                    BROADCAST_TOP_COST
                } else {
                    BROADCAST_URGENT_COST
                };
                let index = match self.broadcasts.check_promote(id, &p.hero.name) {
                    Ok(i) => i,
                    Err(key) => {
                        p.notice(key);
                        return;
                    }
                };
                if p.hero.silver < cost {
                    p.notice(NO_SILVER);
                    return;
                }
                if !self.edit_items(conn, |hero| {
                    hero.silver -= cost;
                    true
                }) {
                    return;
                }
                let rank = self.broadcasts.promote(index, top, cost);
                self.save_broadcasts();
                self.players[&conn].tell(Down::BroadcastPromoted { rank, top });
            }
        }
    }

    pub(super) fn send_last_broadcast(&self, player: &Player) {
        if let Some((from, body)) = &self.broadcasts.last {
            player.tell(Down::BroadcastLast {
                from: from.clone(),
                body: body.clone(),
            });
        }
    }

    pub(super) fn tick_broadcasts(&mut self, now: f64) {
        if self.players.is_empty() {
            return;
        }
        let Some(entry) = self.broadcasts.pop_due(now) else {
            return;
        };
        self.save_broadcasts();
        let said = Down::Said {
            channel: net::BROADCAST_CHAT,
            from: entry.sender,
            to: String::new(),
            body: entry.body,
        };
        for player in self.players.values() {
            player.tell(said.clone());
        }
    }

    fn save_broadcasts(&self) {
        if let Err(e) = self.db.replace_broadcasts(&self.broadcasts.entries) {
            eprintln!("Can't save the broadcast queue: {e:#}");
        }
    }
}
