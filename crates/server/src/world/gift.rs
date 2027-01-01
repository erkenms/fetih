use super::*;
use data::{Present, PresentStack};

type Ranks = Vec<(String, u64)>;

const MAX_SENDERS: usize = 500;

/// What heroes were given, most first.
pub(super) struct Board {
    pub(super) day: i64,
    total: [Ranks; 8],
    today: [Ranks; 8],
    /// Today's by receiver, then sender.
    senders: HashMap<String, Vec<(String, [u64; 4])>>,
}

/// Equal amounts sort by name.
fn add(ranks: &mut Ranks, name: &str, amount: u64) {
    let before = ranks
        .iter()
        .position(|(n, _)| n == name)
        .map_or(0, |i| ranks.remove(i).1);
    let entry = (name.to_string(), before + amount);
    let i = ranks.partition_point(|(n, a)| *a > entry.1 || (*a == entry.1 && *n < entry.0));
    ranks.insert(i, entry);
}

fn amounts(ranks: &[Ranks; 8], hero: &net::Hero) -> [u64; 4] {
    Present::to(rules::hero::Look::is_female(hero.body)).map(|p| {
        ranks[p as usize]
            .iter()
            .find(|(n, _)| *n == hero.name)
            .map_or(0, |(_, a)| *a)
    })
}

impl Board {
    pub(super) fn load(db: &Db, day: i64) -> Result<Self> {
        let mut board = Self {
            day,
            total: Default::default(),
            today: Default::default(),
            senders: HashMap::new(),
        };
        for (name, present, amount) in db.present_totals()? {
            board.total[present as usize].push((name, amount));
        }
        for ranks in &mut board.total {
            ranks.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        }
        for (to, from, present, amount) in db.presents_on(day)? {
            board.add_today(&to, &from, present, amount);
        }
        Ok(board)
    }

    fn add_today(&mut self, to: &str, from: &str, present: Present, amount: u64) {
        add(&mut self.today[present as usize], to, amount);
        let senders = self.senders.entry(to.into()).or_default();
        let i = senders
            .iter()
            .position(|(n, _)| n == from)
            .unwrap_or_else(|| {
                senders.push((from.into(), [0; 4]));
                senders.len() - 1
            });
        senders[i].1[present.index()] += amount;
    }

    pub(super) fn top(&self, present: Present) -> Ranks {
        let ranks = &self.total[present as usize];
        ranks.iter().take(net::TOP_GIFTS).cloned().collect()
    }

    /// Her best place among today's top three of any flower, or among all-time top three.
    pub(super) fn mark(&self, hero: &net::Hero) -> Option<net::FlowerMark> {
        if !rules::hero::Look::is_female(hero.body) {
            return None;
        }
        [(&self.today, true), (&self.total, false)]
            .into_iter()
            .find_map(|(ranks, today)| {
                Present::to(true)
                    .into_iter()
                    .filter_map(|flower| {
                        let top = ranks[flower as usize].iter().take(3);
                        let place = top.into_iter().position(|(n, _)| *n == hero.name)?;
                        Some((place, flower))
                    })
                    .min_by_key(|&(place, _)| place)
                    .map(|(place, flower)| net::FlowerMark {
                        flower,
                        tier: if place == 0 { 1 } else { 2 },
                        today,
                    })
            })
    }

    /// Which flowers `hero` leads (#1 today or all-time), by `Present::index`.
    pub(super) fn suits(&self, hero: &net::Hero) -> [bool; 4] {
        if !rules::hero::Look::is_female(hero.body) {
            return [false; 4];
        }
        Present::to(true).map(|flower| {
            let leads = |ranks: &[Ranks; 8]| {
                ranks[flower as usize]
                    .first()
                    .is_some_and(|(name, _)| name == &hero.name)
            };
            leads(&self.today) || leads(&self.total)
        })
    }
}

impl World {
    pub(super) fn send_gifts(&self, p: &Player) {
        let board = &self.gifts;
        p.tell(Down::Gifts(net::Gifts {
            today: amounts(&board.today, &p.hero),
            total: amounts(&board.total, &p.hero),
            // A frame holds 64 KB.
            senders: board
                .senders
                .get(&p.hero.name)
                .map(|s| s.iter().take(MAX_SENDERS).cloned().collect())
                .unwrap_or_default(),
            free: p.hero.gift_day < board.day,
            suits: board.suits(&p.hero),
            suit: p.flower_suit,
        }));
    }

    pub(super) fn gift_states(&self) -> Vec<(u32, Option<net::FlowerMark>, [bool; 4])> {
        self.players
            .iter()
            .map(|(&id, p)| (id, self.gifts.mark(&p.hero), self.gifts.suits(&p.hero)))
            .collect()
    }

    pub(super) fn sync_gifts(
        &mut self,
        before: Vec<(u32, Option<net::FlowerMark>, [bool; 4])>,
        sent: &[u32],
    ) {
        for (id, old_mark, old_suits) in before {
            let (mark, suits) = {
                let hero = &self.players[&id].hero;
                (self.gifts.mark(hero), self.gifts.suits(hero))
            };
            if mark != old_mark {
                self.tell_near(id, Down::FlowerMark(id, mark));
            }
            let lost = self.players[&id]
                .flower_suit
                .is_some_and(|flower| !suits[flower.index()]);
            if lost {
                self.players.get_mut(&id).unwrap().flower_suit = None;
                self.refresh_look(id);
            }
            if (lost || suits != old_suits) && !sent.contains(&id) {
                self.send_gifts(&self.players[&id]);
            }
        }
    }

    /// Today's flowers are counted anew from midnight.
    pub(super) fn tick_gifts(&mut self, now: f64) {
        let day = crate::npc::day(now);
        if day == self.gifts.day {
            return;
        }
        let before = self.gift_states();
        self.gifts.day = day;
        self.gifts.today = Default::default();
        self.gifts.senders.clear();
        let ids: Vec<u32> = self.players.keys().copied().collect();
        self.sync_gifts(before, &ids);
        for id in ids {
            self.send_gifts(&self.players[&id]);
        }
    }

    pub(super) fn set_flower_suit(&mut self, id: u32, suit: Option<Present>) {
        let now = self.now();
        self.tick_gifts(now);
        let p = &self.players[&id];
        if let Some(flower) = suit
            && (p.dead()
                || !rules::hero::Look::is_female(p.hero.body)
                || !flower.for_woman()
                || !self.gifts.suits(&p.hero)[flower.index()])
        {
            return;
        }
        if self.players[&id].flower_suit == suit {
            return;
        }
        self.players.get_mut(&id).unwrap().flower_suit = suit;
        self.refresh_look(id);
        self.send_gifts(&self.players[&id]);
    }

    pub(super) fn give(&mut self, id: u32, to: u32, slot: Option<usize>) {
        let now = self.now();
        self.tick_gifts(now);
        let (p, Some(q)) = (&self.players[&id], self.players.get(&to)) else {
            return;
        };
        let woman = rules::hero::Look::is_female(q.hero.body);
        if p.dead()
            || woman == rules::hero::Look::is_female(p.hero.body)
            || now < q.fight.status.invisible_until
            || !p.heroes.contains(&to)
        {
            return;
        }
        let what = match slot {
            Some(slot) => {
                let held = p.hero.bag.get(slot).copied().flatten();
                let present = held.and_then(|[item, ..]| data::get().item(item)?.present);
                match present {
                    Some(what) if !p.is_offered(slot) => what,
                    _ => return,
                }
            }
            None if p.hero.level >= net::FREE_GIFT_LEVEL && p.hero.gift_day < self.gifts.day => {
                PresentStack {
                    kind: Present::to(woman)[0],
                    count: 1,
                }
            }
            None => return,
        };
        if what.kind.for_woman() != woman {
            return;
        }
        let names = [p.hero.name.clone(), q.hero.name.clone()];
        let mut hero = p.hero.clone();
        match slot {
            Some(slot) => {
                hero.bag[slot] = hero.bag[slot]
                    .filter(|s| s[1] > 1)
                    .map(|[item, n, bless]| [item, n - 1, bless]);
            }
            None => hero.gift_day = self.gifts.day,
        }
        if let Err(e) = self.db.save_present(&hero, &names[1], what, self.gifts.day) {
            self.players[&id]
                .logs(log::error("save_failed", format!("{e:#}")))
                .with("what", "present")
                .send();
            return;
        }
        self.players[&id]
            .logs(log::info("gave"))
            .other(&names[1])
            .with("present", what.kind.key())
            .with("count", what.count)
            .send();
        record::cause("gift", Some(&names[1]));
        self.set_items(id, hero);
        let before = self.gift_states();
        let amount = u64::from(what.count);
        add(&mut self.gifts.total[what.kind as usize], &names[1], amount);
        self.gifts
            .add_today(&names[1], &names[0], what.kind, amount);
        self.sync_gifts(before, &[id, to]);
        for who in [id, to] {
            self.send_gifts(&self.players[&who]);
        }
        let (p, q) = (&self.players[&id], &self.players[&to]);
        let near: HashSet<u32> = p
            .heroes
            .iter()
            .chain(&q.heroes)
            .copied()
            .chain([id, to])
            .collect();
        let gift = Down::Gift {
            from: id,
            to,
            names,
            present: what.kind,
            count: what.count,
        };
        self.tell_heroes(near, gift);
    }
}
