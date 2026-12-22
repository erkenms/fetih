//! Market booths: players sit at market carpets and sell items straight from their bag or bank.

use glam::IVec2;
use net::{
    Arg, BOOTH_COLS, BOOTH_HAWK_LIMIT, BOOTH_ROWS, BOOTH_SLOTS, BankSlot, BoothAction, BoothEntry,
    BoothItemView, BoothView, Down, Line, MAX_BOOTH_PRICE, Stack,
};
use rules::gear::footprint;

use super::{BAG_FULL, NO_SILVER, Player, World};

const BOOTH_RESTORED: &str = "booth_restored";
const BOOTH_NONE_TO_RESTORE: &str = "booth_none_to_restore";
const BOOTH_SOLD: &str = "booth_sold";
const BOOTH_BOUGHT: &str = "booth_bought";
const BOOTH_SELLER_FULL: &str = "booth_seller_full";
const BOOTH_TAKEN: &str = "booth_taken";
const BOOTH_LOCKED: &str = "booth_locked";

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
    if cell >= BOOTH_SLOTS {
        return false;
    }
    let Some(mut cells) = footprint(cell, id, BOOTH_COLS, BOOTH_ROWS) else {
        return false;
    };
    let mut occupied = [false; BOOTH_SLOTS];
    for item in items {
        if Some(item.cell) != skip {
            let Some(area) = footprint(item.cell, item.stack[0], BOOTH_COLS, BOOTH_ROWS) else {
                return false;
            };
            for c in area {
                occupied[c] = true;
            }
        }
    }
    !cells.any(|c| occupied[c])
}

fn slot_get(hero: &net::Hero, slot: BankSlot) -> Option<Stack> {
    match slot {
        BankSlot::Bag(i) => hero.bag.get(i).copied().flatten(),
        BankSlot::Tab(t, i) => hero
            .bank
            .tabs
            .get(t)
            .and_then(|tab| tab.slots.get(i).copied().flatten()),
    }
}

fn slot_clear(hero: &mut net::Hero, slot: BankSlot) {
    match slot {
        BankSlot::Bag(i) => {
            if let Some(s) = hero.bag.get_mut(i) {
                *s = None;
            }
        }
        BankSlot::Tab(t, i) => {
            if let Some(s) = hero
                .bank
                .tabs
                .get_mut(t)
                .and_then(|tab| tab.slots.get_mut(i))
            {
                *s = None;
            }
        }
    }
}

fn restorable_count(hero: &net::Hero, current: &[BoothEntry]) -> usize {
    let mut placed = current.to_vec();
    let mut count = 0;
    for entry in &hero.last_booth {
        if placed.iter().any(|e| e.source == entry.source) {
            continue;
        }
        if slot_get(hero, entry.source) != Some(entry.stack) {
            continue;
        }
        if fits_entries(&placed, entry.cell, entry.stack[0], None) {
            placed.push(*entry);
            count += 1;
        }
    }
    count
}

fn seat_cell(flag: IVec2, _dir: u8) -> IVec2 {
    // Sit right beside the ShopFlag facing east across the carpet.
    flag + IVec2::new(2, 0)
}

impl Player {
    pub(super) fn booth_locks_bag(&self, slot: usize) -> bool {
        self.booth
            .as_ref()
            .is_some_and(|b| b.locks(BankSlot::Bag(slot)))
    }

    pub(super) fn bank_action_locked(&self, action: &net::BankAction) -> bool {
        let Some(booth) = &self.booth else {
            return false;
        };
        match *action {
            net::BankAction::Move { from, to, .. } => booth.locks(from) || booth.locks(to),
            _ => false,
        }
    }

    fn booth_at_bank(&self, npcs: &std::collections::HashMap<u32, crate::npc::Npc>) -> bool {
        self.talking_npc
            .and_then(|id| npcs.get(&id))
            .is_some_and(|n| n.bank && n.in_view(self.hero.map, self.cell()))
    }
}

impl World {
    fn booth_view(&self, owner: u32, for_conn: u32) -> Option<BoothView> {
        let p = self.players.get(&owner)?;
        let booth = p.booth.as_ref()?;
        let mine = owner == for_conn;
        Some(BoothView {
            owner,
            owner_name: p.hero.name.clone(),
            npc: booth.npc,
            number: booth.number,
            hawk: booth.hawk.clone(),
            mine,
            items: booth
                .items
                .iter()
                .map(|e| BoothItemView {
                    cell: e.cell,
                    stack: e.stack,
                    price: e.price,
                })
                .collect(),
            locked: if mine {
                booth.items.iter().map(|e| e.source).collect()
            } else {
                Vec::new()
            },
            can_restore: mine && restorable_count(&p.hero, &booth.items) > 0,
        })
    }

    fn broadcast_booth_sign(&self, npc_id: u32, sign: Option<(u32, String)>) {
        let msg = Down::BoothSign { npc: npc_id, sign };
        for viewer in self.players.values() {
            if viewer.npcs.contains(&npc_id) {
                viewer.tell(msg.clone());
            }
        }
    }

    fn broadcast_booth_view(&self, owner: u32) {
        let viewers: Vec<u32> = std::iter::once(owner)
            .chain(
                self.players
                    .iter()
                    .filter(|&(&id, p)| id != owner && p.viewing_booth == Some(owner))
                    .map(|(&id, _)| id),
            )
            .collect();
        for viewer in viewers {
            if let Some(view) = self.booth_view(owner, viewer) {
                self.players[&viewer].tell(Down::BoothOpen(view));
            }
        }
    }

    pub(super) fn open_booth_npc(&mut self, conn: u32, npc_id: u32) {
        let Some(npc) = self.npcs.get(&npc_id).cloned() else {
            return;
        };
        let Some(number) = npc.booth else {
            return;
        };
        let p = &self.players[&conn];
        if p.dead() || p.trade.is_some() || !npc.in_reach(p.hero.map, p.cell()) {
            return;
        }
        if let Some(owner) = self.booth_by_npc.get(&npc_id).map(|(owner, _)| *owner) {
            if owner == conn {
                if let Some(view) = self.booth_view(owner, conn) {
                    self.players[&conn].tell(Down::BoothOpen(view));
                }
                return;
            }
            if self.players.contains_key(&owner) {
                self.players.get_mut(&conn).unwrap().viewing_booth = Some(owner);
                if let Some(view) = self.booth_view(owner, conn) {
                    self.players[&conn].tell(Down::BoothOpen(view));
                }
                return;
            }
            self.booth_by_npc.remove(&npc_id);
        }
        // No teleport: the client walks the hero beside the flag before opening the booth.
        let seat = seat_cell(npc.cell, npc.dir);
        if rules::geo::paces(p.cell(), seat) > 3 {
            return;
        }
        if self.players[&conn].booth.is_some() {
            self.close_booth(conn);
        }
        let occupied = self.players.iter().any(|(&id, other)| {
            id != conn && other.booth.is_some() && other.hero.map == npc.map && other.cell() == seat
        });
        if occupied {
            self.players[&conn].notice(BOOTH_TAKEN);
            return;
        }
        let now = self.now();
        let was_mounted = {
            let p = self.players.get_mut(&conn).unwrap();
            let mounted = std::mem::replace(&mut p.fight.status.mounted, false);
            if mounted {
                p.fight.status.cool(
                    rules::skill::RIDING_ID,
                    now + rules::gear::RIDING_COOLDOWN_MS,
                );
            }
            p.viewing_booth = None;
            p.gesture = rules::hero::SIT;
            p.booth = Some(Booth {
                npc: npc_id,
                number,
                hawk: String::new(),
                items: Vec::new(),
            });
            mounted
        };
        if was_mounted {
            self.refresh_look(conn);
            self.send_me(conn);
        }
        self.booth_by_npc.insert(npc_id, (conn, String::new()));
        self.tell_watchers(
            conn,
            Down::Gestured {
                id: conn,
                action: rules::hero::SIT,
            },
        );
        self.players[&conn].tell(Down::Gestured {
            id: conn,
            action: rules::hero::SIT,
        });
        self.broadcast_booth_sign(npc_id, Some((conn, String::new())));
        if let Some(view) = self.booth_view(conn, conn) {
            self.players[&conn].tell(Down::BoothOpen(view));
        }
    }

    pub(super) fn close_booth(&mut self, conn: u32) {
        let Some(p) = self.players.get_mut(&conn) else {
            return;
        };
        let Some(booth) = p.booth.take() else {
            return;
        };
        let at_bank = p.booth_at_bank(&self.npcs);
        self.booth_by_npc.remove(&booth.npc);
        self.broadcast_booth_sign(booth.npc, None);
        self.players[&conn].tell(Down::BoothClose);
        if !at_bank {
            self.players[&conn].tell(Down::BankClose);
        }
        let viewers: Vec<u32> = self
            .players
            .iter()
            .filter(|&(&id, p)| id != conn && p.viewing_booth == Some(conn))
            .map(|(&id, _)| id)
            .collect();
        for viewer in viewers {
            self.players.get_mut(&viewer).unwrap().viewing_booth = None;
            self.players[&viewer].tell(Down::BoothClose);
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
        match action {
            BoothAction::OpenBank => {
                let p = &self.players[&conn];
                if !p.dead() && p.booth.is_some() {
                    p.tell(Down::BankOpen(p.hero.bank.clone()));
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
                let clean: String = text
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(BOOTH_HAWK_LIMIT)
                    .collect();
                let clean = clean.trim().to_string();
                let Some(npc_id) = self.players.get_mut(&conn).and_then(|p| {
                    let b = p.booth.as_mut()?;
                    b.hawk = clean.clone();
                    Some(b.npc)
                }) else {
                    return;
                };
                self.booth_by_npc.insert(npc_id, (conn, clean.clone()));
                self.broadcast_booth_sign(npc_id, Some((conn, clean)));
                self.broadcast_booth_view(conn);
            }
            BoothAction::Add {
                cell,
                source,
                stack,
                price,
            } => {
                if price == 0 || price > MAX_BOOTH_PRICE {
                    return;
                }
                let p = &self.players[&conn];
                if p.dead() || p.trade.is_some() {
                    return;
                }
                let Some(booth) = &p.booth else { return };
                if booth.locks(source) {
                    p.notice(BOOTH_LOCKED);
                    return;
                }
                if slot_get(&p.hero, source) != Some(stack) {
                    return;
                }
                if !booth.fits(cell, stack[0], None) {
                    return;
                }
                let p = self.players.get_mut(&conn).unwrap();
                let booth = p.booth.as_mut().unwrap();
                booth.items.push(BoothEntry {
                    cell,
                    source,
                    stack,
                    price,
                });
                p.hero.last_booth = booth.items.clone();
                p.dirty = true;
                self.broadcast_booth_view(conn);
            }
            BoothAction::Move { from, to } => {
                let p = self.players.get_mut(&conn).unwrap();
                let Some(booth) = p.booth.as_mut() else {
                    return;
                };
                let Some(idx) = booth.items.iter().position(|e| e.cell == from) else {
                    return;
                };
                let id = booth.items[idx].stack[0];
                if !booth.fits(to, id, Some(from)) {
                    return;
                }
                booth.items[idx].cell = to;
                p.hero.last_booth = booth.items.clone();
                p.dirty = true;
                self.broadcast_booth_view(conn);
            }
            BoothAction::Reprice { cell, price } => {
                if price == 0 || price > MAX_BOOTH_PRICE {
                    return;
                }
                let p = self.players.get_mut(&conn).unwrap();
                let Some(booth) = p.booth.as_mut() else {
                    return;
                };
                let Some(entry) = booth.items.iter_mut().find(|e| e.cell == cell) else {
                    return;
                };
                entry.price = price;
                p.hero.last_booth = booth.items.clone();
                p.dirty = true;
                self.broadcast_booth_view(conn);
            }
            BoothAction::Remove(cell) => {
                let p = self.players.get_mut(&conn).unwrap();
                let Some(booth) = p.booth.as_mut() else {
                    return;
                };
                let before = booth.items.len();
                booth.items.retain(|e| e.cell != cell);
                if booth.items.len() == before {
                    return;
                }
                p.hero.last_booth = booth.items.clone();
                p.dirty = true;
                self.broadcast_booth_view(conn);
            }
            BoothAction::RestoreLast => {
                let p = self.players.get_mut(&conn).unwrap();
                if p.dead() {
                    return;
                }
                let saved = p.hero.last_booth.clone();
                let hero = &p.hero;
                let Some(booth) = p.booth.as_mut() else {
                    return;
                };
                let mut restored = 0u32;
                for entry in saved {
                    if booth.locks(entry.source) {
                        continue;
                    }
                    if slot_get(hero, entry.source) != Some(entry.stack) {
                        continue;
                    }
                    if entry.price == 0 || entry.price > MAX_BOOTH_PRICE {
                        continue;
                    }
                    if !booth.fits(entry.cell, entry.stack[0], None) {
                        continue;
                    }
                    booth.items.push(entry);
                    restored += 1;
                }
                if restored == 0 {
                    p.tell(Down::Notice(Line::new(BOOTH_NONE_TO_RESTORE)));
                } else {
                    p.hero.last_booth = booth.items.clone();
                    p.dirty = true;
                    p.tell(Down::Notice(
                        Line::new(BOOTH_RESTORED).with(Arg::Number(restored)),
                    ));
                }
                self.broadcast_booth_view(conn);
            }
            BoothAction::Buy {
                owner,
                cell,
                stack,
                price,
            } => self.booth_buy(conn, owner, cell, stack, price),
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
        if buyer.dead()
            || buyer.trade.is_some()
            || buyer.hero.map != npc.map
            || !npc.in_view(buyer.hero.map, buyer.cell())
        {
            return;
        }
        let Some(entry) = booth
            .items
            .iter()
            .copied()
            .find(|e| e.cell == cell && e.stack == stack && e.price == price)
        else {
            return;
        };
        if slot_get(&owner.hero, entry.source) != Some(entry.stack) {
            return;
        }
        if buyer.hero.silver < entry.price {
            buyer.notice(NO_SILVER);
            return;
        }
        let Some(seller_silver) = owner.hero.silver.checked_add(entry.price) else {
            buyer.notice(BOOTH_SELLER_FULL);
            return;
        };
        let Some(free_cell) = buyer.inv().free_spot(entry.stack[0]) else {
            buyer.notice(BAG_FULL);
            return;
        };
        let mut buyer_hero = buyer.hero.clone();
        let mut seller_hero = owner.hero.clone();
        let buyer_name = buyer_hero.name.clone();
        let from_bank = matches!(entry.source, BankSlot::Tab(..));

        buyer_hero.silver -= entry.price;
        buyer_hero.bag[free_cell] = Some(entry.stack);
        slot_clear(&mut seller_hero, entry.source);
        seller_hero.silver = seller_silver;
        seller_hero.last_booth.retain(|e| {
            !(e.cell == entry.cell && e.source == entry.source && e.stack == entry.stack)
        });

        if !self.save_items(&[&buyer_hero, &seller_hero]) {
            return;
        }
        self.set_items(buyer_id, buyer_hero);
        self.set_items(owner_id, seller_hero);

        let owner = self.players.get_mut(&owner_id).unwrap();
        if let Some(booth) = owner.booth.as_mut() {
            booth.items.retain(|e| e.cell != entry.cell);
        }
        if from_bank {
            owner.tell(Down::BankUpdate(owner.hero.bank.clone()));
        }
        owner.tell(Down::Notice(
            Line::new(BOOTH_SOLD)
                .with(Arg::Name(buyer_name))
                .with(Arg::Item(entry.stack[0]))
                .with(Arg::Number(entry.price)),
        ));
        self.players[&buyer_id].tell(Down::Notice(
            Line::new(BOOTH_BOUGHT)
                .with(Arg::Item(entry.stack[0]))
                .with(Arg::Number(entry.price)),
        ));
        self.broadcast_booth_view(owner_id);
    }
}
