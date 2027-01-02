//! What the log hears of heroes: `store::log` has the tables.

use std::cell::RefCell;

use store::log::{self, Activity, Entry, Play, What};

use super::*;

/// How often what heroes did is written.
pub(super) const ACTIVITY_MS: f64 = 5.0 * 60_000.0;
const SAMPLE_MS: f64 = 60_000.0;
/// A step of the world longer than this is felt.
const SLOW_MS: f64 = 250.0;
/// A player who sends nothing for longer is away.
const AWAY_MS: f64 = 60_000.0;
/// Casts further apart are of two fights.
const SAME_FIGHT_MS: f64 = 20_000.0;

thread_local! {
    /// Why things change hands now, and the other hero in it.
    static CAUSE: RefCell<(&'static str, Option<String>)> = const { RefCell::new(("", None)) };
}

pub(super) fn cause(what: &'static str, other: Option<&str>) {
    CAUSE.set((what, other.map(Into::into)));
}

/// What a hero did since it was last written.
pub(super) struct Doings {
    since: f64,
    counts: BTreeMap<&'static str, u32>,
    pub exp: u64,
    pub kills: u32,
    cast_at: f64,
    /// Of the times between casts: how many, their sum and that of their squares.
    gaps: [f64; 3],
}

impl Doings {
    pub fn new(now: f64) -> Self {
        Self {
            since: now,
            counts: BTreeMap::new(),
            exp: 0,
            kills: 0,
            cast_at: 0.0,
            gaps: [0.0; 3],
        }
    }

    pub fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    pub fn casts(&mut self, now: f64) {
        let gap = now - self.cast_at;
        if gap < SAME_FIGHT_MS {
            let [n, sum, squares] = self.gaps;
            self.gaps = [n + 1.0, sum + gap, squares + gap * gap];
        }
        self.cast_at = now;
    }
}

/// What a client asked, as the log calls it.
pub(super) fn order(msg: &Up) -> &'static str {
    match msg {
        Up::Login { .. } => "login",
        Up::Enter { .. } => "enter",
        Up::Create { .. } => "create",
        Up::SwapPlatforms(..) => "swap_platforms",
        Up::Leave { .. } => "leave",
        Up::Move { step, .. } => match step {
            net::Step::Jump => "jump",
            net::Step::Charge => "charge",
            _ => "walk",
        },
        Up::Flashed => "flashed",
        Up::Portal { .. } => "portal",
        Up::Swing { .. } => "swing",
        Up::Rope(_) => "rope",
        Up::HitKeg { .. } => "hit_keg",
        Up::CutJump(_) => "cut_jump",
        Up::Cast { .. } => "cast",
        Up::Gesture(_) => "gesture",
        Up::Say { .. } => "say",
        Up::WhisperDetails { .. } => "whisper_details",
        Up::Broadcast(_) => "broadcast",
        Up::Revive => "revive",
        Up::TradeAsk { .. } => "trade_ask",
        Up::ViewEquip { .. } => "view_equip",
        Up::TradeOffer { .. } => "trade_offer",
        Up::TradeTake { .. } => "trade_take",
        Up::TradeAgree(_) => "trade_agree",
        Up::TradeCancel => "trade_cancel",
        Up::TradeReply { .. } => "trade_reply",
        Up::Swap { .. } => "swap",
        Up::PlaceGear { .. } => "place_gear",
        Up::Use(_) => "use",
        Up::WearAlt(_) => "wear_alt",
        Up::Tidy => "tidy",
        Up::Drop { .. } => "drop",
        Up::PickUp(_) => "pick_up",
        Up::Team(_) => "team",
        Up::Arena(_) => "arena",
        Up::TradeSilver(_) => "trade_silver",
        Up::NpcTalk(_) => "npc_talk",
        Up::NpcReply { .. } => "npc_reply",
        Up::Donate(_) => "donate",
        Up::Bank(_) => "bank",
        Up::Booth(_) => "booth",
        Up::SetFace(_) => "set_face",
        Up::SetFlag(_) => "set_flag",
        Up::Gift { .. } => "gift",
        Up::Donors => "donors",
        Up::GiftRanks(_) => "gift_ranks",
        Up::FlowerSuit(_) => "flower_suit",
        Up::Bless { .. } => "bless",
        Up::Breed { .. } => "breed",
        Up::MarryReply { .. } => "marry_reply",
        Up::ShopBuy { .. } => "shop_buy",
        Up::LookBuy { .. } => "look_buy",
        Up::Wear(..) => "wear",
        Up::ShopSell { .. } => "shop_sell",
        Up::PkMode(_) => "pk_mode",
        Up::Subclass(_) => "subclass",
        Up::Tree(_) => "tree",
        Up::Dismount => "dismount",
        Up::Moderate(_) => "moderate",
        Up::Command(_) => "command",
        Up::Ping => "ping",
    }
}

pub(super) fn channel(channel: u8) -> &'static str {
    match channel {
        net::TALK_CHAT => "talk",
        net::WHISPER_CHAT => "whisper",
        net::TEAM_CHAT => "team",
        net::BROADCAST_CHAT => "broadcast",
        net::WORLD_CHAT => "world",
        net::GHOST_CHAT => "ghost",
        _ => "unknown",
    }
}

/// An item's type, plus, blessing, whether it is bound, progress, points and colour.
type Kind = (u32, u32, u32, bool, u32, u32, [u8; 3]);

/// Everything in the bag, on the body and in the bank of `hero`, `sign` times.
fn held(all: &mut BTreeMap<Kind, i64>, hero: &net::Hero, sign: i64) {
    let bank = hero.bank.tabs.iter().flat_map(|tab| &tab.slots);
    let here = hero.bag.iter().chain(&hero.worn).chain(&hero.alt);
    for &stack in here.chain(bank).flatten() {
        let s = rules::gear::Stack::from(stack);
        let kind = (
            s.id, s.plus, s.bless, s.bound, s.progress, s.points, s.colour,
        );
        *all.entry(kind).or_default() += sign * i64::from(s.amount);
    }
}

/// Writes how `after`, a hero of `account`, differs in what it has from `before`.
pub(super) fn changed(account: i64, before: &net::Hero, after: &net::Hero) {
    let write = |what: What, amount: i64| {
        if amount != 0 {
            let (cause, other) = CAUSE.with_borrow(Clone::clone);
            let hero = after.name.clone();
            Entry {
                account,
                hero,
                cause,
                other,
                what,
                amount,
            }
            .send();
        }
    };
    let (had, has) = (before.silver, after.silver);
    write(What::Silver(has.into()), i64::from(has) - i64::from(had));
    let (had, has) = (before.bank.silver, after.bank.silver);
    write(What::BankSilver(has), has as i64 - had as i64);
    let (had, has) = (before.honor_spent, after.honor_spent);
    write(What::Honor, i64::from(had) - i64::from(has));
    let mut items = BTreeMap::new();
    held(&mut items, before, -1);
    held(&mut items, after, 1);
    for ((id, plus, bless, bound, progress, points, colour), amount) in items {
        let item = What::Item {
            id,
            plus,
            bless,
            bound,
            progress,
            points,
            colour,
        };
        write(item, amount);
    }
}

impl Player {
    /// An event of this hero, where it stands.
    pub(super) fn logs(&self, event: log::Event) -> log::Event {
        event
            .account(self.account)
            .hero(&self.hero.name)
            .place(self.hero.map, self.hero.cell)
    }

    /// Its player did something.
    pub(super) fn acts(&mut self, now: f64) {
        self.active_ms += (now - self.acted_at).min(AWAY_MS);
        self.acted_at = now;
    }

    pub(super) fn write_play(&self, now: f64) {
        Play {
            began: self.joined_at as i64,
            account: self.account,
            hero: self.hero.name.clone(),
            seconds: ((now - self.joined_at) / 1000.0).round() as u32,
            active: (self.active_ms / 1000.0).round() as u32,
            level_before: self.level_before,
            level: self.hero.level,
            browser: self.browser,
            ip: self.ip,
        }
        .send();
    }

    pub(super) fn write_doings(&mut self, now: f64) {
        self.write_play(now);
        let did = std::mem::replace(&mut self.did, Doings::new(now));
        self.did.cast_at = did.cast_at;
        let [n, sum, squares] = did.gaps;
        let mean = sum / n;
        let counts = did.counts.into_iter();
        Activity {
            seconds: ((now - did.since) / 1000.0).round() as u32,
            account: self.account,
            hero: self.hero.name.clone(),
            level: self.hero.level,
            map: self.hero.map.to_string(),
            cell: self.hero.cell,
            silver: self.hero.silver,
            bank_silver: self.hero.bank.silver,
            exp: did.exp,
            kills: did.kills,
            cast_gap: (n >= 2.0).then(|| [mean, (squares / n - mean * mean).max(0.0).sqrt()]),
            counts: counts.map(|(what, n)| (what.into(), n.into())).collect(),
        }
        .send();
    }
}

/// How hard the world worked since the last sample.
#[derive(Default)]
pub(super) struct Load {
    due: f64,
    steps: u32,
    events: u32,
    busy: f64,
    longest: f64,
}

impl Load {
    /// The world took `ms` for a step, in which it heard `events`.
    pub fn step(&mut self, ms: f64, events: u32) {
        self.steps += 1;
        self.events += events;
        self.busy += ms;
        self.longest = self.longest.max(ms);
    }
}

impl World {
    pub(super) fn tick_log(&mut self, now: f64) {
        for id in self.heroes_where(|p| now >= p.did.since + ACTIVITY_MS) {
            self.player(id).write_doings(now);
        }
        if now < self.load.due {
            return;
        }
        let first = self.load.due == 0.0;
        let load = std::mem::take(&mut self.load);
        self.load.due = now + SAMPLE_MS;
        if first {
            return;
        }
        if load.longest > SLOW_MS {
            log::warn("slowed")
                .with("ms", load.longest.round())
                .with("online", self.players.len())
                .send();
        }
        log::sample("server.step_ms", load.busy / f64::from(load.steps.max(1)));
        log::sample("server.step_ms_most", load.longest);
        log::sample("server.busy_percent", load.busy / SAMPLE_MS * 100.0);
        log::sample("server.messages", load.events.into());
        let accounts: HashSet<i64> = self.players.values().map(|p| p.account).collect();
        log::sample("server.accounts", accounts.len() as f64);
        log::sample(
            "server.online",
            self.heroes_where(Player::online).len() as f64,
        );
        log::sample("server.monsters", self.monsters.len() as f64);
        log::sample("server.ground_items", self.ground.len() as f64);
        log::sample("server.booths", self.booth_by_npc.len() as f64);
        let mut maps = BTreeMap::<String, u32>::new();
        for p in self.players.values() {
            // All rooms of the tower count as the floors they copy.
            *maps.entry(p.hero.map.original().to_string()).or_default() += 1;
        }
        for (map, heroes) in maps {
            log::sample_of("server.heroes", &map, heroes.into());
        }
        crate::sample();
    }
}
