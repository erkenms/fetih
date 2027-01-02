//! Market booths: players sit at market carpets and sell items straight from their bag or bank.

use data::Job;
use glam::IVec2;
use net::{
    Arg, BOOTH_COLS, BOOTH_HAWK_LIMIT, BOOTH_ROWS, BankSlot, BoothAction, BoothEntry,
    BoothItemView, BoothView, Down, Line, MAX_BOOTH_PRICE, Stack,
};

use super::{NO_SILVER, Player, World, record, typed};
use store::log;

#[derive(Clone, Debug)]
pub(super) struct Booth {
    pub npc: u32,
    pub number: u32,
    pub hawk: String,
    pub items: Vec<BoothEntry>,
}

impl Booth {
    pub(super) fn locks(&self, slot: BankSlot) -> bool {
        self.items.iter().any(|item| item.source == slot)
    }

    pub(super) fn fits(&self, cell: usize, id: u32, skip: Option<usize>) -> bool {
        fits_entries(&self.items, cell, id, skip)
    }
}

fn fits_entries(items: &[BoothEntry], cell: usize, id: u32, skip: Option<usize>) -> bool {
    let placed = items.iter().filter(|item| Some(item.cell) != skip);
    let placed = placed.map(|item| (item.cell, item.stack[0]));
    rules::gear::fits(placed, cell, id, BOOTH_COLS, BOOTH_ROWS)
}

fn slot_get(hero: &net::Hero, slot: BankSlot) -> Option<Stack> {
    match slot {
        BankSlot::Bag(i) => *hero.bag.get(i)?,
        BankSlot::Tab(t, i) => *hero.bank.tabs.get(t)?.slots.get(i)?,
    }
}

/// Where `slot` of the bag or bank is, if it has one.
pub(super) fn slot_mut(hero: &mut net::Hero, slot: BankSlot) -> Option<&mut Option<Stack>> {
    match slot {
        BankSlot::Bag(i) => hero.bag.get_mut(i),
        BankSlot::Tab(t, i) => hero.bank.tabs.get_mut(t)?.slots.get_mut(i),
    }
}

impl Player {
    pub(super) fn booth_locks_bag(&self, slot: usize) -> bool {
        self.booth
            .as_ref()
            .is_some_and(|b| b.locks(BankSlot::Bag(slot)))
    }
}

impl World {
    fn bank_listings(&self, conn: u32) -> impl Iterator<Item = BankSlot> {
        let account = self.players[&conn].account;
        self.players
            .values()
            .filter(move |p| p.account == account)
            .filter_map(|p| p.booth.as_ref())
            .flat_map(|b| &b.items)
            .map(|e| e.source)
            .filter(|s| matches!(s, BankSlot::Tab(..)))
    }

    pub(super) fn open_bank(&self, conn: u32) {
        let p = &self.players[&conn];
        p.tell(Down::BankOpen(p.hero.bank.clone()));
        self.tell_bank_locks(conn);
    }

    /// Tells the heroes of `conn`'s account what of their warehouse is listed.
    fn tell_bank_locks(&self, conn: u32) {
        let account = self.players[&conn].account;
        let locks = self.bank_listings(conn).collect();
        let heroes = self.heroes_where(|p| p.account == account);
        self.tell_heroes(heroes, Down::BankLocks(locks));
    }

    fn locked(&self, conn: u32, slot: BankSlot) -> bool {
        match slot {
            BankSlot::Bag(i) => self.players[&conn].booth_locks_bag(i),
            BankSlot::Tab(..) => self.bank_listings(conn).any(|s| s == slot),
        }
    }

    pub(super) fn bank_action_locked(&self, conn: u32, action: &net::BankAction) -> bool {
        match *action {
            net::BankAction::Move { from, to, .. } => {
                self.locked(conn, from) || self.locked(conn, to)
            }
            net::BankAction::Tidy(tab) => self
                .bank_listings(conn)
                .any(|s| matches!(s, BankSlot::Tab(t, _) if t == tab)),
            _ => false,
        }
    }

    /// What of its last setup hero `conn` can put up again: what lies where it did, and what may
    /// have moved, if the hero says so.
    fn restorable(&self, conn: u32, booth: &Booth) -> (Vec<BoothEntry>, Vec<BoothEntry>) {
        let hero = &self.players[&conn].hero;
        let free = |placed: &[BoothEntry], entry: &BoothEntry, slot: BankSlot| {
            slot_get(hero, slot) == Some(entry.stack)
                && placed.iter().all(|e| e.source != slot)
                && !self.locked(conn, slot)
        };
        let fits = |placed: &[BoothEntry], entry: &BoothEntry| {
            (1..=MAX_BOOTH_PRICE).contains(&entry.price)
                && fits_entries(placed, entry.cell, entry.stack[0], None)
        };
        let mut placed = booth.items.clone();
        let mut elsewhere = Vec::new();
        for entry in &hero.last_booth {
            if !free(&placed, entry, entry.source) {
                elsewhere.push(entry);
            } else if fits(&placed, entry) {
                placed.push(*entry);
            }
        }
        let still = placed.len();
        let bag = (0..hero.bag.len()).map(BankSlot::Bag);
        let tabs = hero.bank.tabs.iter().enumerate();
        let tabs = tabs.flat_map(|(t, tab)| (0..tab.slots.len()).map(move |i| BankSlot::Tab(t, i)));
        let slots: Vec<_> = bag.chain(tabs).collect();
        for entry in elsewhere {
            if fits(&placed, entry) {
                let source = slots.iter().find(|&&slot| free(&placed, entry, slot));
                placed.extend(source.map(|&source| BoothEntry { source, ..*entry }));
            }
        }
        let moved = placed.split_off(still);
        (placed.split_off(booth.items.len()), moved)
    }

    fn booth_view(&self, owner: u32, for_conn: u32) -> Option<BoothView> {
        let p = self.players.get(&owner)?;
        let booth = p.booth.as_ref()?;
        let mine = owner == for_conn;
        let items = booth.items.iter().map(|e| BoothItemView {
            cell: e.cell,
            stack: e.stack,
            price: e.price,
        });
        let locked = booth.items.iter().filter(|_| mine).map(|e| e.source);
        let can_restore = mine && {
            let (still, moved) = self.restorable(owner, booth);
            !still.is_empty() || !moved.is_empty()
        };
        Some(BoothView {
            owner,
            owner_name: p.hero.name.clone(),
            npc: booth.npc,
            number: booth.number,
            hawk: booth.hawk.clone(),
            mine,
            items: items.collect(),
            locked: locked.collect(),
            can_restore,
        })
    }

    fn show_booth(&self, owner: u32, viewer: u32) {
        if let Some(view) = self.booth_view(owner, viewer) {
            self.players[&viewer].tell(Down::BoothOpen(view));
        }
    }

    fn broadcast_booth_sign(&self, npc_id: u32, sign: Option<(u32, String)>) {
        self.tell_npc_watchers(npc_id, Down::BoothSign { npc: npc_id, sign });
    }

    fn broadcast_booth_view(&self, owner: u32) {
        self.show_booth(owner, owner);
        for viewer in self.booth_viewers(owner) {
            self.show_booth(owner, viewer);
        }
    }

    fn booth_viewers(&self, owner: u32) -> Vec<u32> {
        let mut viewers = self.heroes_where(|p| p.viewing_booth == Some(owner));
        viewers.retain(|&id| id != owner);
        viewers
    }

    pub(super) fn open_booth_npc(&mut self, conn: u32, npc_id: u32) {
        let Some(npc) = self.npcs.get(&npc_id) else {
            return;
        };
        let Some(&Job::Booth(number)) = npc.job else {
            return;
        };
        let p = &self.players[&conn];
        if p.dead() || p.trade.is_some() || !npc.in_view(p.hero.map, p.cell()) {
            return;
        }
        if let Some(booth) = &p.booth {
            if booth.npc == npc_id {
                self.show_booth(conn, conn);
            } else {
                p.refuse("booth_vending");
            }
            return;
        }
        // Right beside the flag, facing east across the carpet.
        let (map, seat) = (npc.map, npc.cell + IVec2::new(2, 0));
        if let Some(&(owner, _)) = self.booth_by_npc.get(&npc_id) {
            if self.players.contains_key(&owner) {
                self.player(conn).viewing_booth = Some(owner);
                return self.show_booth(owner, conn);
            }
            self.booth_by_npc.remove(&npc_id);
        }
        // No teleport: the client walks the hero beside the flag before opening the booth.
        if p.fight.status.flying(self.now()) || rules::geo::paces(p.cell(), seat) > 3 {
            return;
        }
        let sits = |p: &Player| p.booth.is_some() && p.hero.map == map && p.cell() == seat;
        if !self.heroes_where(sits).is_empty() {
            self.players[&conn].refuse("booth_taken");
            return;
        }
        self.clear_requests(conn, super::Ask::Trade);
        self.dismount(conn, 0.0);
        let p = self.player(conn);
        p.viewing_booth = None;
        p.gesture = rules::hero::SIT;
        p.booth = Some(Booth {
            npc: npc_id,
            number,
            hawk: String::new(),
            items: Vec::new(),
        });
        self.booth_by_npc.insert(npc_id, (conn, String::new()));
        self.tell_near(
            conn,
            Down::Gestured {
                id: conn,
                action: rules::hero::SIT,
            },
        );
        self.broadcast_booth_sign(npc_id, Some((conn, String::new())));
        self.show_booth(conn, conn);
    }

    pub(super) fn close_booth(&mut self, conn: u32) {
        let Some(booth) = self.players.get_mut(&conn).and_then(|p| p.booth.take()) else {
            return;
        };
        self.booth_by_npc.remove(&booth.npc);
        self.broadcast_booth_sign(booth.npc, None);
        self.tell_bank_locks(conn);
        let p = &self.players[&conn];
        p.tell(Down::BoothClose);
        if !self.at_counter(p, |job| matches!(job, Job::Bank)) {
            p.tell(Down::BankClose);
        }
        for viewer in self.booth_viewers(conn) {
            self.close_booth_view(viewer);
        }
    }

    pub(super) fn close_booth_view(&mut self, conn: u32) {
        if let Some(p) = self.players.get_mut(&conn)
            && p.viewing_booth.take().is_some()
        {
            p.tell(Down::BoothClose);
        }
    }

    pub(super) fn booth_action(&mut self, conn: u32, action: BoothAction) {
        let priced = 1..=MAX_BOOTH_PRICE;
        match action {
            BoothAction::OpenBank => {
                let p = &self.players[&conn];
                if !p.dead() && p.booth.is_some() {
                    self.open_bank(conn);
                }
            }
            BoothAction::Close => {
                if self.players[&conn].booth.is_some() {
                    self.close_booth(conn);
                } else {
                    self.close_booth_view(conn);
                }
            }
            BoothAction::Hawk(text) => {
                if self.players[&conn].refuse_muted(self.now()) {
                    return;
                }
                let hawk = typed(&text, BOOTH_HAWK_LIMIT).trim().to_string();
                let Some(booth) = &mut self.player(conn).booth else {
                    return;
                };
                booth.hawk.clone_from(&hawk);
                let npc = booth.npc;
                let p = &self.players[&conn];
                p.logs(log::info("chat"))
                    .with("channel", "booth")
                    .with("text", hawk.as_str())
                    .send();
                self.booth_by_npc.insert(npc, (conn, hawk.clone()));
                self.broadcast_booth_sign(npc, Some((conn, hawk)));
                self.broadcast_booth_view(conn);
            }
            BoothAction::Add {
                cell,
                source,
                stack,
                price,
            } => {
                let p = &self.players[&conn];
                if !priced.contains(&price) || p.dead() || p.trade.is_some() {
                    return;
                }
                if p.booth.is_none() {
                    return;
                }
                if self.locked(conn, source) {
                    p.refuse("booth_locked");
                    return;
                }
                if slot_get(&p.hero, source) != Some(stack) || rules::gear::is_bound(stack) {
                    return;
                }
                self.edit_booth(conn, |booth| {
                    let fits = booth.fits(cell, stack[0], None);
                    if fits {
                        booth.items.push(BoothEntry {
                            cell,
                            source,
                            stack,
                            price,
                        });
                    }
                    fits
                });
            }
            BoothAction::Move { from, to } => self.edit_booth(conn, |booth| {
                let Some(i) = booth.items.iter().position(|e| e.cell == from) else {
                    return false;
                };
                let fits = booth.fits(to, booth.items[i].stack[0], Some(from));
                if fits {
                    booth.items[i].cell = to;
                }
                fits
            }),
            BoothAction::Reprice { cell, price } => self.edit_booth(conn, |booth| {
                let entry = booth.items.iter_mut().find(|e| e.cell == cell);
                entry
                    .filter(|_| priced.contains(&price))
                    .map(|entry| entry.price = price)
                    .is_some()
            }),
            BoothAction::Remove(cell) => self.edit_booth(conn, |booth| {
                let before = booth.items.len();
                booth.items.retain(|e| e.cell != cell);
                booth.items.len() < before
            }),
            BoothAction::RestoreLast => {
                let p = &self.players[&conn];
                let Some(booth) = p.booth.as_ref().filter(|_| !p.dead()) else {
                    return;
                };
                let (still, moved) = self.restorable(conn, booth);
                if still.is_empty() && moved.is_empty() {
                    p.refuse("booth_none_to_restore");
                    return self.broadcast_booth_view(conn);
                }
                if !still.is_empty() {
                    let count = Arg::Number(still.len() as u32);
                    p.tell(Down::Notice(Line::new("booth_restored").with(count)));
                }
                let gone = p.hero.last_booth.iter().filter(|last| {
                    let placed = booth.items.iter().chain(&still).chain(&moved);
                    placed
                        .clone()
                        .all(|e| (e.cell, e.stack) != (last.cell, last.stack))
                });
                for last in gone {
                    let line = Line::new("booth_not_restored").with(Arg::Item(last.stack[0]));
                    p.tell(Down::Notice(line));
                }
                let tab = |e: &BoothEntry| match e.source {
                    BankSlot::Tab(t, _) => Some(p.hero.bank.tabs[t].name.clone()),
                    BankSlot::Bag(_) => None,
                };
                let moved = moved.into_iter().map(|e| (e, tab(&e))).collect();
                p.tell(Down::BoothMoved(moved));
                self.edit_booth(conn, |booth| {
                    booth.items.extend(&still);
                    !still.is_empty()
                });
            }
            BoothAction::Buy {
                owner,
                cell,
                stack,
                price,
            } => self.booth_buy(conn, owner, cell, stack, price),
        }
    }

    /// Changes what hero `conn` has in its booth, if `edit` does, and shows it to all there.
    fn edit_booth(&mut self, conn: u32, edit: impl FnOnce(&mut Booth) -> bool) {
        let p = self.player(conn);
        let Some(booth) = &mut p.booth else { return };
        let before = booth.items.clone();
        if edit(booth) {
            // What of the last setup isn't back yet keeps its price, each of what's alike its own.
            let mut waits = p.hero.last_booth.clone();
            let same = |a: &BoothEntry, b: &BoothEntry| (a.source, a.stack) == (b.source, b.stack);
            waits.retain(|e| before.iter().all(|b| !same(b, e)));
            let mut last = booth.items.clone();
            for new in last.iter().filter(|e| before.iter().all(|b| !same(b, e))) {
                // It was there, or it's one that has moved, rather the one of its cell.
                let was = |e: &BoothEntry| match e.stack == new.stack {
                    true if e.source == new.source => Some(0),
                    true if slot_get(&p.hero, e.source) != Some(e.stack) => {
                        Some(1 + u32::from(e.cell != new.cell))
                    }
                    _ => None,
                };
                let old = (0..waits.len()).filter_map(|i| Some((was(&waits[i])?, i)));
                if let Some((_, i)) = old.min() {
                    waits.remove(i);
                }
            }
            last.extend(waits);
            last.truncate(BOOTH_COLS * BOOTH_ROWS);
            p.hero.last_booth = last;
            p.dirty = true;
            self.broadcast_booth_view(conn);
            self.tell_bank_locks(conn);
        }
    }

    fn booth_buy(&mut self, buyer_id: u32, owner_id: u32, cell: usize, stack: Stack, price: u32) {
        if buyer_id == owner_id {
            return;
        }
        let Some(owner) = self.players.get(&owner_id) else {
            return;
        };
        let Some(booth) = &owner.booth else {
            return;
        };
        let Some(npc) = self.npcs.get(&booth.npc) else {
            return;
        };
        let buyer = &self.players[&buyer_id];
        if buyer.dead() || buyer.trade.is_some() || !npc.in_view(buyer.hero.map, buyer.cell()) {
            return;
        }
        let sold = |e: &BoothEntry| e.cell == cell && e.stack == stack && e.price == price;
        let Some(&entry) = booth.items.iter().find(|e| sold(e)) else {
            buyer.refuse("booth_changed");
            return;
        };
        let lease = rules::gear::Stack::from(stack).lease;
        if lease.is_some_and(|lease| lease.left(self.now()) == 0) {
            buyer.refuse("booth_changed");
            return;
        }
        if slot_get(&owner.hero, entry.source) != Some(stack) {
            return;
        }
        if buyer.hero.silver < price {
            buyer.refuse(NO_SILVER);
            return;
        }
        let earned = price - (u64::from(price) * u64::from(net::BOOTH_SHARE) / 100) as u32;
        let Some(seller_silver) = owner.hero.silver.checked_add(earned) else {
            buyer.refuse("booth_seller_full");
            return;
        };
        let Some(free_cell) = buyer.inv().free_spot(stack[0]) else {
            buyer.bag_full(stack[0]);
            return;
        };
        let mut buyer_hero = buyer.hero.clone();
        let mut seller_hero = owner.hero.clone();
        let buyer_name = Arg::Name(buyer_hero.name.clone());

        buyer_hero.silver -= price;
        buyer_hero.bag[free_cell] = Some(stack);
        if let Some(slot) = slot_mut(&mut seller_hero, entry.source) {
            *slot = None;
        }
        seller_hero.silver = seller_silver;
        seller_hero
            .last_booth
            .retain(|e| (e.cell, e.source, e.stack) != (cell, entry.source, stack));

        let bank_sale = matches!(entry.source, BankSlot::Tab(..));
        let bank = bank_sale.then_some((owner.account, &seller_hero.bank));
        if !self.save_transfer(&[&buyer_hero, &seller_hero], bank) {
            return;
        }
        let names = [buyer_hero.name.clone(), seller_hero.name.clone()];
        record::cause("booth_bought", Some(&names[1]));
        self.set_items(buyer_id, buyer_hero);
        record::cause("booth_sold", Some(&names[0]));
        self.set_items(owner_id, seller_hero);

        if bank_sale {
            self.sync_bank(owner_id);
        }
        let owner = self.player(owner_id);
        if let Some(booth) = &mut owner.booth {
            booth.items.retain(|e| e.cell != cell);
        }
        let (item, price) = (Arg::Item(stack[0]), Arg::Number(price));
        let sold = Line::new("booth_sold").with(buyer_name);
        owner.tell(Down::Notice(
            sold.with(item.clone()).with(Arg::Number(earned)),
        ));
        let bought = Line::new("booth_bought").with(item).with(price);
        self.players[&buyer_id].tell(Down::Notice(bought));
        self.broadcast_booth_view(owner_id);
        self.tell_bank_locks(owner_id);
    }
}
