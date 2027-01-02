//! What the client and the server say to each other, on one connection: each message is a
//! little-endian u16 length, then the message in postcard.

pub mod link;

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Conquer's game server port; there's no separate login server to need its 9958.
pub const PORT: u16 = 5816;

pub type Cell = [i32; 2];

pub use data::MapId;
/// An item type, how many and its blessing, with `rules::gear::BOUND` if it is bound.
pub type Stack = [u32; 3];

/// A hero as the website shows one.
#[derive(Serialize, Deserialize, PartialEq, Debug)]
pub struct Character {
    pub profession: u8,
    pub body: u32,
    pub hair: u32,
    pub level: u32,
    pub subclasses: Subclasses,
    #[serde(default)]
    pub tree: Tree,
    #[serde(default)]
    pub tower: Tower,
    pub worn: Vec<Option<Stack>>,
    pub alt: Vec<Option<Stack>>,
    pub alt_on: bool,
    #[serde(default)]
    pub outfit: Outfit,
}
pub use rules::gear::{BAG_SLOTS, WORN_SLOTS};
pub use rules::looks::{Outfit, Part, Wardrobe};
/// Three seconds lying down and twenty as a ghost before a hero can revive.
pub const REVIVE_MS: u32 = 23_000;
/// In the tower one tries again soon.
const TOWER_REVIVE_MS: u32 = 6_000;

pub fn revive_ms(map: MapId) -> u32 {
    match data::tower::is_room(map) {
        true => TOWER_REVIVE_MS,
        false => REVIVE_MS,
    }
}

pub use rules::hero::MELEE_RANGE;

pub use rules::arena::Mode as ArenaMode;
pub use rules::day::Daily;
pub use rules::gear::{Gear, Spot};
pub use rules::hero::in_name;
pub use rules::hero::{Look, Subclass, Subclasses};
pub use rules::hunt::Jar;
pub use rules::pk::{Infamy, Mode as PkMode};
use rules::status::Status;
pub use rules::tower::Tower;
pub use rules::tree::Tree;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Walk,
    Run,
    Jump,
    /// A mounted dash, twice a gallop's pace, the one step that spends vigor.
    Charge,
}

/// What an account may do, kept by the server. The developer panel is for game masters: the
/// client shows it to them, and the server does what it asks only for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    /// May not log in.
    Banned,
    /// Registered.
    #[default]
    Player,
    /// Confirmed its e-mail address.
    Verified,
    Moderator,
    GameMaster,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Banned,
        Role::Player,
        Role::Verified,
        Role::Moderator,
        Role::GameMaster,
    ];

    /// The developer panel's teleports, items and the like.
    pub fn commands(self) -> bool {
        self >= Role::GameMaster
    }

    /// Muting and kicking players.
    pub fn moderates(self) -> bool {
        self >= Role::Moderator
    }

    /// `name` with the tag of someone who runs the game.
    pub fn tagged(self, name: &str) -> String {
        format!("{name}{}", self.tag())
    }

    /// Its number in the database, 0 (banned) to 4 (game master).
    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n)).copied()
    }

    /// As it is typed: `banned`, `player`, `verified`, `moderator`, `game_master`.
    pub fn key(self) -> &'static str {
        ["banned", "player", "verified", "moderator", "game_master"][self as usize]
    }

    pub fn by_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }

    /// The tag after the name of someone who runs the game.
    pub fn tag(self) -> &'static str {
        if self.commands() { "[GM]" } else { "" }
    }
}

pub const BANK_SIDE: usize = 10;
pub const BANK_TABS: usize = 8;
pub const TAB_PRICE: u32 = 25_000;
pub const TAB_NAME: usize = 10;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Bank {
    pub silver: u64,
    pub tabs: Vec<BankTab>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BankTab {
    pub name: String,
    pub slots: Vec<Option<Stack>>,
}

impl BankTab {
    pub fn fits(&self, cell: usize, id: u32, skip: Option<usize>) -> bool {
        use rules::gear::footprint;
        if cell >= self.slots.len() {
            return false;
        }
        let Some(mut cells) = footprint(cell, id, BANK_SIDE, BANK_SIDE) else {
            return false;
        };
        let mut occupied = [false; BANK_SIDE * BANK_SIDE];
        for (i, slot) in self.slots.iter().enumerate() {
            if Some(i) != skip
                && let Some([id, ..]) = slot
            {
                let Some(area) = footprint(i, *id, BANK_SIDE, BANK_SIDE) else {
                    return false;
                };
                for c in area {
                    occupied[c] = true;
                }
            }
        }
        !cells.any(|c| occupied[c])
    }

    /// The first place `id` fits, row by row.
    pub fn free_spot(&self, id: u32) -> Option<usize> {
        (0..self.slots.len()).find(|&cell| self.fits(cell, id, None))
    }

    /// Lays the tab out again as `Inventory::tidy` does the bag; false if that changes nothing.
    pub fn tidy(&mut self) -> bool {
        let mut stacks: Vec<Stack> = self.slots.iter().flatten().copied().collect();
        stacks.sort_by_key(|&[id, amount, bless]| rules::gear::tidy_order(id, amount, bless));
        let mut next = Self {
            name: String::new(),
            slots: vec![None; self.slots.len()],
        };
        for stack in stacks {
            let Some(cell) = next.free_spot(stack[0]) else {
                return false;
            };
            next.slots[cell] = Some(stack);
        }
        let changed = next.slots != self.slots;
        self.slots = next.slots;
        changed
    }

    pub fn new(number: usize) -> Self {
        Self {
            name: number.to_string(),
            slots: vec![None; BANK_SIDE * BANK_SIDE],
        }
    }
}

impl Default for Bank {
    fn default() -> Self {
        Self {
            silver: 0,
            tabs: vec![BankTab::new(1)],
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum BankAction {
    Deposit(u32),
    Withdraw(u32),
    Buy {
        number: usize,
    },
    Rename(usize, String),
    Tidy(usize),
    Move {
        from: BankSlot,
        to: BankSlot,
        stack: Stack,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum BankSlot {
    Bag(usize),
    Tab(usize, usize),
}

pub const BOOTH_COLS: usize = 12;
pub const BOOTH_ROWS: usize = 8;
pub const BOOTH_SLOTS: usize = BOOTH_COLS * BOOTH_ROWS;
pub const BOOTH_HAWK_LIMIT: usize = 64;
pub const MAX_BOOTH_PRICE: u32 = 2_000_000_000;
/// Percent of a booth sale that the market keeps, so that silver leaves the world.
pub const BOOTH_SHARE: u32 = 5;

/// One item listing in a player's booth, referencing its locked bag or bank slot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoothEntry {
    pub cell: usize,
    pub source: BankSlot,
    pub stack: Stack,
    pub price: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BoothItemView {
    pub cell: usize,
    pub stack: Stack,
    pub price: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct BoothView {
    pub owner: u32,
    pub owner_name: String,
    pub npc: u32,
    pub number: u32,
    pub hawk: String,
    pub mine: bool,
    pub items: Vec<BoothItemView>,
    pub locked: Vec<BankSlot>,
    pub can_restore: bool,
}

impl BoothView {
    pub fn fits(&self, cell: usize, id: u32, skip: Option<usize>) -> bool {
        use rules::gear::footprint;
        if cell >= BOOTH_SLOTS {
            return false;
        }
        let Some(mut cells) = footprint(cell, id, BOOTH_COLS, BOOTH_ROWS) else {
            return false;
        };
        let mut occupied = [false; BOOTH_SLOTS];
        for item in &self.items {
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

    pub fn at_cell(&self, cell: usize) -> Option<&BoothItemView> {
        use rules::gear::footprint;
        self.items.iter().find(|item| {
            footprint(item.cell, item.stack[0], BOOTH_COLS, BOOTH_ROWS)
                .is_some_and(|mut area| area.any(|c| c == cell))
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum BoothAction {
    Add {
        cell: usize,
        source: BankSlot,
        stack: Stack,
        price: u32,
    },
    Move {
        from: usize,
        to: usize,
    },
    Reprice {
        cell: usize,
        price: u32,
    },
    Remove(usize),
    Hawk(String),
    RestoreLast,
    OpenBank,
    Close,
    Buy {
        owner: u32,
        cell: usize,
        stack: Stack,
        price: u32,
    },
}

pub const MIN_DONATION: u32 = 5_000;
pub const TOP_DONORS: usize = 50;

/// The title, from 0 for none to 6 for a king, of who gave `total` and is `rank`th of all.
pub fn noble_title(total: u64, rank: usize) -> u8 {
    match (total, rank) {
        (2_000_001.., 1..=3) => 6,
        (2_000_001.., 4..=15) => 5,
        (2_000_001.., 16..=TOP_DONORS) => 4,
        (2_000_000.., _) => 3,
        (1_000_000.., _) => 2,
        (300_000.., _) => 1,
        _ => 0,
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Donor {
    pub name: String,
    pub total: u64,
    pub woman: bool,
}

/// The level from which a hero has a flower or a kiss to send free, once a day.
pub const FREE_GIFT_LEVEL: u32 = 50;
pub const TOP_GIFTS: usize = 100;

/// What a hero was given, by `data::Present::to`'s order.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Gifts {
    pub today: [u64; 4],
    pub total: [u64; 4],
    /// Today's, by who gave it.
    pub senders: Vec<(String, [u64; 4])>,
    /// Today's free one is still to be sent.
    pub free: bool,
    /// Which flowers this hero leads (#1 today or all-time), by `Present::index`.
    pub suits: [bool; 4],
    /// The Flower Fairy suit this hero is wearing.
    pub suit: Option<data::Present>,
}

/// Beside the name of a woman among the top three given most of a flower (today or all-time).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowerMark {
    pub flower: data::Present,
    /// 1 for the first, 2 for the next two.
    pub tier: u8,
    /// Of today's flowers, not all.
    pub today: bool,
}

/// A hero as the server keeps it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Hero {
    pub name: String,
    pub role: Role,
    /// Whether others are told that it is a game master's.
    pub shows_role: bool,
    pub profession: u8,
    /// `Look::body`.
    pub body: u32,
    /// Client `playerface` ID; 0 uses the default for `body`.
    pub face: u16,
    /// Hair style (`color * 100 + style`); 0 uses `rules::hero::HAIR`.
    pub hair: u32,
    /// Of `rules::hero::COUNTRIES`.
    pub flag: Option<String>,
    pub spouse: Option<String>,
    pub level: u32,
    pub exp: u64,
    pub map: MapId,
    pub cell: Cell,
    /// 0 for a new or newly revived hero: full if alive.
    pub hp: u32,
    pub mp: u32,
    pub silver: u32,
    pub donated: u64,
    /// The day it last sent its free flower or kiss.
    pub gift_day: i64,
    pub tower: Tower,
    /// When it won its highest floor, in Unix seconds: of two on one floor the first is higher.
    #[serde(skip)]
    pub tower_at: u64,
    /// Of the honor it earned in the arena.
    #[serde(skip)]
    pub honor_spent: u32,
    /// The map it came to the market from.
    #[serde(skip)]
    pub market_from: Option<MapId>,
    #[serde(skip)]
    pub jar: Jar,
    /// Of `rules::errand`; 0 once all are done.
    #[serde(skip)]
    pub errand: u8,
    /// One more than the horses it brought back to the trainer; 0 if it isn't after them.
    #[serde(skip)]
    pub horses: u8,
    /// Unix milliseconds, or 0 when the timer is inactive.
    pub died_at: u64,
    pub shackled_until: u64,
    pub protected_until: u64,
    pub pk_points: u32,
    pub pk_mode: PkMode,
    #[serde(skip)]
    pub bank: Bank,
    #[serde(skip)]
    pub last_booth: Vec<BoothEntry>,
    /// Bag, main and alternate sets, in the client's order; empty for a hero that has yet to play.
    pub bag: Vec<Option<Stack>>,
    pub worn: Vec<Option<Stack>>,
    pub alt: Vec<Option<Stack>>,
    pub worn_pos: Vec<[u8; 2]>,
    pub alt_pos: Vec<[u8; 2]>,
    /// Whether it wears the alternate set.
    pub alt_on: bool,
    /// Its account's, shared by all its heroes.
    pub wardrobe: Wardrobe,
    pub outfit: Outfit,
    /// The skills it knows, by magic type, at their levels; none for a hero yet to play.
    pub skills: Vec<(u32, usize)>,
    pub subclasses: Subclasses,
    pub tree: Tree,
}

/// How many days after its player asks a hero is deleted.
pub const LEAVE_DAYS: u32 = 7;

impl Hero {
    /// What others are told its role is.
    pub fn shown_role(&self) -> Role {
        shown_role(self.role, self.shows_role)
    }
}

/// What others are told a role is.
pub fn shown_role(role: Role, shows: bool) -> Role {
    if shows && role.commands() {
        role
    } else {
        Role::Player
    }
}

/// A hero as the hero select screen shows it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Brief {
    pub online: bool,
    pub name: String,
    pub profession: u8,
    pub level: u32,
    pub look: Look,
    /// Where it was left.
    pub map: MapId,
    /// In how many days it is deleted, if its player asked for that.
    pub leaves: Option<u32>,
}

/// The client's chat channels, by index.
pub const TALK_CHAT: u8 = 0;
pub const WHISPER_CHAT: u8 = 1;
pub const TEAM_CHAT: u8 = 2;
pub const BROADCAST_CHAT: u8 = 3;
pub const WORLD_CHAT: u8 = 4;
pub const GHOST_CHAT: u8 = 5;
/// `CDlgTalk`'s limit on a line.
pub const SAY_LIMIT: usize = 88;
/// Broadcast queue rules: silver costs, queue paging, length limit, and release interval.
pub const BROADCAST_COST: u32 = 2_500;
pub const BROADCAST_URGENT_COST: u32 = 2_500;
pub const BROADCAST_TOP_COST: u32 = 7_500;
pub const BROADCAST_URGENT_ADVANCE: usize = 5;
pub const BROADCAST_PAGE_SIZE: usize = 10;
pub const BROADCAST_MAX_CHARS: usize = 80;
pub const BROADCAST_INTERVAL_MS: f64 = 60_000.0;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BroadcastEntry {
    pub id: u32,
    pub position: u32,
    pub sender: String,
    /// The sender's [`Hero::shown_role`] when it was sent.
    pub role: Role,
    pub addition: u32,
    pub body: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum BroadcastAct {
    QueryAll { page: u32 },
    QueryMine { page: u32 },
    Send { body: String },
    Urgent { id: u32 },
    UrgentTop { id: u32 },
}
/// Each side's grid in a trade, of the bag's cells.
pub const TRADE_COLUMNS: usize = 6;
pub const TRADE_ROWS: usize = 6;
/// NPC dialog option id that closes the dialog.
pub const CLOSE_OPTION: u8 = 255;

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub enum TeamAction {
    Create,
    Invite(u32),
    Join(u32),
    Accept(u32),
    Decline(u32),
    Leave,
    Dismiss,
    Kick(u32),
    Toggle(TeamRule),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub enum TeamRule {
    Recruiting,
    Silver,
    Items,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct TeamRules {
    pub recruiting: bool,
    pub silver: bool,
    pub items: bool,
}

impl Default for TeamRules {
    fn default() -> Self {
        Self {
            recruiting: true,
            silver: true,
            items: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TeamMember {
    pub id: u32,
    pub name: String,
    pub body: u32,
    pub face: u16,
}

/// How a teammate is and where: `life` a percentage.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamState {
    pub id: u32,
    pub life: u8,
    pub map: MapId,
    pub cell: Cell,
}

/// A line of `data/lang/*/text.toml`, by its key, and what fills its blanks: the server speaks
/// no language, and each client says it in its own. A key no file has is said as it is.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub key: String,
    pub with: Vec<Arg>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Name(String),
    Number(u32),
    /// An item, by its type.
    Item(u32),
    /// A class and a monster, by their keys.
    Class(String),
    Monster(String),
    Npc(String),
    Map(MapId),
    Profession(u8),
    Subclass(String),
}

impl Line {
    pub fn new(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            with: Vec::new(),
        }
    }

    pub fn with(mut self, arg: Arg) -> Self {
        self.with.push(arg);
        self
    }

    /// The line in this program's language.
    pub fn say(&self) -> String {
        let line = data::try_text(&self.key).unwrap_or(&self.key);
        let mut out = String::new();
        let mut with = self.with.iter();
        for (i, part) in line.split("%s").enumerate() {
            if i > 0 {
                let word = with.next().map_or("%s".into(), Arg::say);
                if data::lang() == data::Lang::En
                    && out.ends_with(" a ")
                    && word.starts_with(|c: char| "AEIOU".contains(c.to_ascii_uppercase()))
                {
                    out.insert(out.len() - 1, 'n');
                }
                out.push_str(&word);
            }
            out.push_str(part);
        }
        out
    }
}

impl From<&str> for Line {
    fn from(key: &str) -> Self {
        Self::new(key)
    }
}

impl Arg {
    fn say(&self) -> String {
        let data = data::get();
        match self {
            Self::Name(name) => name.clone(),
            Self::Number(n) => data::number(n),
            Self::Item(id) => data.item(*id).map_or(String::new(), |i| i.name.clone()),
            Self::Class(key) => data.class_name(key).into(),
            Self::Npc(key) => data.npc(key).map_or(key, |n| &n.name).clone(),
            Self::Monster(key) => data.monsters.get(key).map_or(key, |m| &m.name).clone(),
            Self::Map(id) => id.get().name.clone(),
            Self::Profession(id) => data
                .profession(*id)
                .map_or(String::new(), |p| p.name.clone()),
            Self::Subclass(key) => data.subclass(key).map_or(key, |s| &s.name).clone(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DialogOption {
    pub id: u8,
    pub text: Line,
}

/// Optional text input in an NPC dialog (`CDlgTask`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DialogInput {
    pub id: u8,
    pub max_len: u16,
    pub prompt: Line,
}

/// Where somebody leads a hero: to an NPC or a monster's ground, by their keys.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Way {
    Npc(String),
    Ground { map: MapId, monster: String },
}

/// A page of an NPC conversation (`CDlgTask`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NpcDialog {
    pub face: Option<u16>,
    pub text: Vec<Line>,
    pub options: Vec<DialogOption>,
    pub input: Option<DialogInput>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub enum SkillImpact {
    Damage(u32),
    LifeShare(u32),
    PoisonStar(u32),
    Poison {
        share: u32,
        step: u32,
        times: u32,
        chance: u32,
    },
    Displace {
        at: Point,
        motion: Displacement,
    },
    Heal(u32),
    Buff {
        share: u32,
        secs: u32,
    },
    Cleanse,
    /// Stunned that long, or only kept from attacking.
    Hold {
        secs: u32,
        disarm: bool,
    },
    /// Made to turn on whom it is by, and to hurt others `share` percent less.
    Dare {
        share: u32,
        secs: u32,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Displacement {
    Drag,
    Knockback,
    Blast,
    Knockup,
    /// A monk's kick, that sends it into whoever stands behind.
    Hurl,
    /// Down where it stands, struck by a body, and up again.
    Fall,
    /// Down to open ground, where a flight ended over blocked cells.
    Landing,
}

impl Displacement {
    pub fn lift(self) -> f32 {
        match self {
            Self::Drag => 55.0,
            Self::Knockback => 12.0,
            Self::Blast => 18.0,
            Self::Landing => 90.0,
            Self::Hurl => 45.0,
            Self::Fall => 14.0,
            // Places humanoid targets (923, body mid ~56 px) around Monk 921's kicking feet
            // (~349 px unmounted, ~368 px mounted) instead of its upside-down head (~218-238 px).
            Self::Knockup => 300.0,
        }
    }

    pub fn duration(self) -> u32 {
        match self {
            Self::Drag => rules::skill::DRAG_SWING_MS as u32,
            Self::Knockback => 220,
            Self::Blast | Self::Hurl => 300,
            Self::Fall => 200,
            // Matches Monk action 921's airborne window (frames 4..=28: 24 * 33 ms).
            Self::Knockup => 792,
            // The jump's 20 frames.
            Self::Landing => 660,
        }
    }
}

/// A role a blow or spell is aimed at.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Target {
    Hero(u32),
    Monster(u32),
}

/// A point on the ground, in cells and between them.
pub type Point = [f32; 2];

/// What a spell is aimed at: the caster, a role, or a point.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Aim {
    Me,
    Role(Target),
    Ground(Point),
}

/// How long a player is muted when nobody says for how long.
pub const MUTE_USUAL: u32 = 10;
/// The longest a player is muted at once: a week.
pub const MUTE_MINUTES: u32 = 7 * 24 * 60;

/// What a moderator does to the player of a hero; only a game master bans.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum Moderation {
    /// Its account says nothing for so many minutes; 0 lets it speak again.
    Mute {
        name: String,
        minutes: u32,
    },
    Kick {
        name: String,
    },
    /// Its account may not log in, or may again.
    Ban {
        name: String,
        banned: bool,
    },
}

/// What a game master's panel asks of the server for its hero.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Command {
    /// Puts the hero there.
    Teleport {
        map: MapId,
        cell: Cell,
    },
    /// Drops a stack there.
    SpawnItem {
        stack: Stack,
        cell: Cell,
    },
    /// Puts a stack in the bag.
    Give(Stack),
    /// Makes the hero this; its life and mana no more than it can have. A hero of another
    /// class knows that class's first skills.
    Become {
        profession: u8,
        level: u32,
        exp: u64,
        hp: u32,
        mp: u32,
    },
    /// Fills the hero's life and mana.
    Refill,
    /// Dresses and fills the hero's bag, and teaches it these skills (magic type, level).
    Outfit {
        bag: Vec<Option<Stack>>,
        worn: Vec<Option<Stack>>,
        alt: Vec<Option<Stack>>,
        alt_on: bool,
        skills: Vec<(u32, usize)>,
    },
    /// Gives the hero these subclasses.
    Subclasses(Subclasses),
    /// Makes NPC `id` on the hero's map so, here and in `data/npcs.toml`; a new key renames it.
    PlaceNpc {
        id: u32,
        npc: NpcEdit,
        cell: Cell,
    },
    /// Puts a new NPC there, with nothing to do yet. An empty or taken key gets one made for it.
    AddNpc {
        npc: NpcEdit,
        cell: Cell,
    },
    RemoveNpc(u32),
    /// Makes spawn `id` so, or adds one to the hero's map; here and in `data/spawns.toml`.
    PlaceSpawn {
        id: Option<u32>,
        spawn: SpawnArea,
    },
    RemoveSpawn(u32),
    /// Names a camp of the hero's map so, and moves all of it by so many cells.
    ChangeCamp {
        camp: String,
        name: String,
        by: Cell,
    },
    /// Puts one monster there that doesn't come back once dead.
    SpawnMonster {
        monster: String,
        cell: Cell,
    },
    /// Makes portal `id` on the hero's map so, or adds one; here and in `data/maps.toml`.
    PlacePortal {
        id: Option<u32>,
        portal: PortalEdit,
    },
    RemovePortal(u32),
    /// Sets or clears the hero's map's spawn/revive point, here and in `data/maps.toml`.
    SetRevive(Option<(MapId, Cell)>),
    SetBlocked {
        map: MapId,
        cells: Vec<Cell>,
        blocked: bool,
    },
    Undo,
    Redo,
    /// The game master is editing the world: nothing there can hurt the hero left standing in it.
    Editing(bool),
    /// Suspend the movement time budget while tuning the GM's local stride and timing.
    SpeedPreview(bool),
    /// Whether others see that the hero is a game master's.
    ShowRole(bool),
    /// The hero's skills wait for nothing, to test them.
    NoCooldowns(bool),
    /// Puts the hero beside the one of this name.
    GoTo(String),
    /// Puts the hero of this name beside this one.
    Bring(String),
    /// Gives the hero silver.
    Silver(u32),
}

pub const MAX_STROKE: usize = 4096;

/// A portal on a map, as `data/maps.toml` has it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortalEdit {
    pub at: Cell,
    pub to: MapId,
    pub land: Cell,
}

/// An NPC as `data/npcs.toml` has it, for a game master to change.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NpcEdit {
    pub key: String,
    pub name: String,
    pub look: u32,
    pub dir: u8,
    /// Its portrait in dialogs; shops have none.
    pub face: Option<u16>,
    pub shop: bool,
}

/// Where up to `amount` of `monster` live, within `spread` cells of `at`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SpawnArea {
    pub monster: String,
    pub at: Cell,
    /// Where a guard at its post looks.
    pub dir: u8,
    pub spread: i32,
    pub amount: u32,
    pub respawn_secs: u32,
    /// The camp they are of, if any.
    pub camp: String,
}

/// What a player asks of the Arena Qualifier.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArenaAct {
    /// Asks for `Down::ArenaBoard`.
    Board(ArenaMode),
    /// Asks for a page of `Down::ArenaRanking`.
    Ranking(ArenaMode, u32),
    /// A team is signed up by its leader.
    SignUp(ArenaMode),
    Accept,
    /// Out of the queue; nothing if an opponent was found meanwhile.
    Withdraw,
    /// Out of a call or a fight, which is lost.
    Leave,
}

pub const ARENA_PAGE: usize = 10;

/// A hero as the arena ranks it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ArenaRow {
    /// 0 before its first fight.
    pub rank: u32,
    pub name: String,
    pub points: u32,
    pub profession: u8,
    pub level: u32,
    pub body: u32,
    pub face: u16,
    pub wins: u32,
    pub losses: u32,
}

/// The hero's own numbers besides its row.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArenaToday {
    pub wins: u32,
    pub fights: u32,
    /// The honor it has left, of both modes.
    pub honor: u32,
}

/// One side of a fight under way, by its leader.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ArenaSide {
    pub name: String,
    pub body: u32,
    pub face: u16,
    pub fighters: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ArenaBoard {
    pub mode: ArenaMode,
    pub me: ArenaRow,
    pub today: ArenaToday,
    /// Yesterday's first ten, as they then stood.
    pub top: Vec<ArenaRow>,
    pub fights: Vec<[ArenaSide; 2]>,
    /// How many heroes or teams are waiting for an opponent.
    pub waiting: u32,
}

/// Where a hero stands with the arena.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub enum ArenaState {
    #[default]
    Idle,
    Waiting {
        mode: ArenaMode,
        for_ms: u32,
    },
    /// An opponent is found; `leads` who answers for its side.
    Called {
        mode: ArenaMode,
        left_ms: u32,
        leads: bool,
        accepted: bool,
        /// What losing it, by giving up too, moves the hero's points by.
        loss: i32,
        rivals: Vec<ArenaRow>,
    },
    Fighting {
        mode: ArenaMode,
        /// The leaders, the hero's own side first.
        names: [String; 2],
        foes: Vec<u32>,
        loss: i32,
        ready_ms: u32,
        left_ms: u32,
    },
}

/// Client to server. It says what the player wants; the server says what came of it.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Up {
    /// The first message: logs in to the account a ticket from the website is for. The server
    /// answers `Down::Roster`, or `Down::Refused` when `build` isn't its own [`build`]. This and
    /// `Refused` stay as and where they are, so that builds of any age understand them.
    Login {
        ticket: String,
        build: u32,
    },
    /// After `Down::Roster`: plays one of the account's heroes. A `Down::Refused` to this or to
    /// `Create` leaves the connection open for another try.
    Enter {
        name: String,
        replace: bool,
    },
    /// After `Down::Roster`: makes the hero, of a class's first rank and `Look::body`, on
    /// `platform` (or the first free one), and plays it.
    Create {
        name: String,
        profession: u8,
        body: u32,
        platform: u8,
    },
    /// After `Down::Roster`: the heroes on two platforms trade places, either one perhaps
    /// empty.
    SwapPlatforms(u8, u8),
    /// After `Down::Roster`: a hero not in the world is to be deleted in `LEAVE_DAYS`, or stays
    /// after all.
    Leave {
        name: String,
        leaves: bool,
    },
    /// The hero is at `at`: a step on, or where it stopped; or its jump lands there.
    Move {
        at: Point,
        step: Step,
    },
    /// Its hero is where its own `Down::FatalStrike` put it: what it sent before was from elsewhere.
    Flashed,
    /// Went through a portal.
    Portal {
        map: MapId,
        cell: Cell,
    },
    /// A normal blow or shot at `target`, swung as `action`; `guards` if the player held Ctrl
    /// for it, which a guard needs. Its hero stands at `from`.
    Swing {
        target: Target,
        action: u32,
        from: Point,
        guards: bool,
    },
    /// Throws a rope toward a point, at a thief or a horse that is there for the hero.
    Rope(Point),
    /// A normal attack on a keg, as `Down::Placed` numbers it.
    HitKeg {
        id: u32,
        action: u32,
        from: Point,
    },
    /// Breaks off the jump under way over this point, for the dash cast next to start from there.
    CutJump(Point),
    /// Casts skill `skill` (a magic type) at `aim`, standing at `from`; `guards` as for `Swing`.
    Cast {
        skill: u32,
        aim: Aim,
        from: Point,
        guards: bool,
    },
    /// A gesture begun (sit, bow, …), or 0 for none.
    Gesture(u32),
    /// `channel` indexes the client's chat channels; `to` names a whisper's reader.
    Say {
        channel: u8,
        to: String,
        body: String,
        seq: u32,
    },
    /// Asks for an online hero's details for the private message window (`MsgName` action 26).
    WhisperDetails {
        name: String,
    },
    Broadcast(BroadcastAct),
    /// Rise at the map’s revive point.
    Revive,
    /// Asks hero `hero` to trade, or agrees to its asking.
    TradeAsk {
        hero: u32,
    },
    /// Asks to view hero `hero`'s worn equipment.
    ViewEquip {
        hero: u32,
    },
    /// Puts the bag slot's stack in the trade, its top left at `cell`.
    TradeOffer {
        slot: usize,
        cell: usize,
    },
    /// Takes what it holds back out of the trade.
    TradeTake {
        slot: usize,
    },
    TradeAgree(u64),
    TradeCancel,
    /// Answers hero `from`, who asked for a trade.
    TradeReply {
        from: u32,
        accept: bool,
    },
    /// Moves what is in one place to another, swapping.
    Swap {
        from: Spot,
        to: Spot,
    },
    /// Places an equipped item at `(col, row)` inside its slot grid.
    PlaceGear {
        spot: Spot,
        pos: [u8; 2],
    },
    /// A right click on a place: drinks a potion, wears what's bagged, bags what's worn.
    Use(Spot),
    /// Puts on the alternate set, or the main.
    WearAlt(bool),
    /// Lays the bag out again (`Inventory::tidy`).
    Tidy,
    Drop {
        slot: usize,
        near: Cell,
    },
    PickUp(u32),
    Team(TeamAction),
    Arena(ArenaAct),
    TradeSilver(u32),
    /// Clicked NPC `id` to start talking.
    NpcTalk(u32),
    /// Chose an option (and optional text input) in the open NPC dialog.
    NpcReply {
        option: u8,
        input: String,
    },
    Donate(u32),
    Bank(BankAction),
    Booth(BoothAction),
    /// Ask the beautician NPC to change the hero's avatar (`playerface` ID).
    SetFace(u16),
    /// Show the flag of one of `rules::hero::COUNTRIES`, or none.
    SetFlag(Option<String>),
    /// Give hero `to` the present in bag slot `slot`, or today's free one.
    Gift {
        to: u32,
        slot: Option<usize>,
    },
    /// Asks for `Down::Nobility` and `Down::Donors`.
    Donors,
    /// Asks for `Down::GiftRanks`.
    GiftRanks(data::Present),
    /// Puts on or takes off a Flower Fairy suit (only while #1 in that flower, today or all-time).
    FlowerSuit(Option<data::Present>),
    /// Raises the blessing of the bag slot's `stack` a step, for the gems it takes.
    Bless {
        slot: usize,
        stack: Stack,
    },
    /// Breeds the minor steed into the major one, each a bag slot and its stack; `new` gives
    /// the breed of their colours mixed. Or joins a piece of gear or a stone into another piece.
    Breed {
        major: (usize, Stack),
        minor: (usize, Stack),
        new: bool,
    },
    /// Accept or decline a marriage proposal from hero `from`.
    MarryReply {
        from: u32,
        accept: bool,
    },
    /// Buy one stack of `item` from shop NPC `npc`.
    ShopBuy {
        npc: u32,
        item: u32,
    },
    /// Buy a look from wherever the hero is, for good or `lent`.
    LookBuy {
        item: u32,
        lent: bool,
    },
    /// What of the wardrobe the hero wears there.
    Wear(Part, Option<u32>),
    /// Sell bag slot `slot` to shop NPC `npc`.
    ShopSell {
        npc: u32,
        slot: usize,
    },
    /// What the hero's attacks may hit.
    PkMode(PkMode),
    Subclass(SubclassAct),
    Tree(Tree),
    /// Gets off the steed.
    Dismount,
    Moderate(Moderation),
    /// Only game masters are heard.
    Command(Command),
    /// Times the round trip.
    Ping,
}

/// What the subclass window asks of a subclass, by its key.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum SubclassAct {
    /// Pays study points for its next level.
    Raise(String),
}

/// What the passive tree window asks of a node, by its key.
/// Only status visible to the other players.
#[derive(Serialize, Deserialize, Clone, Copy, Default, Debug, PartialEq)]
pub struct Effects {
    pub poisoned: bool,
    pub invisible: bool,
    pub flying: bool,
    pub mounted: bool,
    pub mount_speed: f32,
    pub ult: Option<u32>,
    pub stunned: bool,
    pub disarmed: bool,
    pub barrier: bool,
    pub dared: bool,
    pub debt: bool,
    /// Pray waits on it.
    pub warded: bool,
    pub shackled: bool,
    pub protected: bool,
    /// It prays for Lucky Time, or stands by one who does.
    pub prays: bool,
    pub blessed: bool,
    /// Percentages of its full life, and of its full mana.
    pub life: u8,
    pub shield: u8,
    pub mana: u8,
    pub max_life: u32,
}

impl Effects {
    pub fn at(st: &Status, now: f64) -> Self {
        use rules::skill::*;
        Self {
            poisoned: st.poison.is_some(),
            invisible: now < st.invisible_until,
            flying: st.flying(now),
            mounted: st.mounted,
            mount_speed: 0.0,
            ult: st.ult.filter(|ult| now < ult.until).map(|ult| ult.id),
            stunned: st.stunned(now),
            disarmed: now < st.disarmed_until,
            barrier: st.barrier(now).is_some(),
            dared: st.dared.is_some_and(|(.., until)| now < until),
            debt: st.buff(BLOOD_DEBT, now).is_some(),
            warded: st.buff(PRAY, now).is_some(),
            shackled: st.shackled(now),
            protected: now < st.protected_until,
            prays: st.luck.prays(),
            blessed: st.luck.near(),
            life: 0,
            shield: 0,
            mana: 0,
            max_life: 0,
        }
    }
}

#[test]
fn visible_status_follows_timers_and_cleanses() {
    let mut st = Status {
        barrier: Some((100, 500.)),
        poison: Some(rules::status::Poison {
            share: 10,
            every: 3000.,
            next: 3000.,
            left: 2,
        }),
        ..Default::default()
    };
    let visible = Effects::at(&st, 200.);
    assert!(visible.barrier);
    assert!(visible.poisoned);
    st.cleanse();
    assert_eq!(
        Effects::at(&st, 200.),
        Effects {
            barrier: true,
            ..Default::default()
        }
    );
    assert_eq!(Effects::at(&st, 500.), Effects::default());
}

/// Another hero's worn equipment, sent for `CDlgNpcEquip` (window 258).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PeerEquip {
    pub id: u32,
    pub name: String,
    pub profession: u8,
    pub level: u32,
    pub body: u32,
    pub face: u16,
    pub hair: u32,
    pub spouse: Option<String>,
    pub donated: u64,
    /// The highest floor of the tower it won.
    pub floor: u32,
    pub worn: Vec<Option<Stack>>,
    pub worn_pos: Vec<[u8; 2]>,
    pub outfit: Outfit,
}

/// Another hero's details for a private message window (`MsgName` action 26).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct WhisperDetails {
    pub id: u32,
    pub name: String,
    pub online: bool,
    /// Whether there is such a hero.
    pub known: bool,
    pub level: u32,
    pub body: u32,
    pub face: u16,
    /// A [`noble_title`].
    pub title: u8,
    /// Its [`Hero::shown_role`].
    pub role: Role,
}

/// How life is lost: at a blow, by poison's bites, or little by little to a dagger left in a wound.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Harm {
    Blow,
    Poison,
    Drain,
}

/// Server to client.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Down {
    Welcome {
        id: u32,
        hero: Box<Hero>,
        now_ms: u64,
    },
    /// Why not, by its key in `text.toml`.
    Refused(String),
    /// The account's heroes on their platforms, from the left, and how many it may have: once
    /// logged in, and whenever that changes until a hero is chosen.
    Roster {
        heroes: Vec<Option<Brief>>,
        slots: u32,
    },
    /// Answers `Up::Ping`.
    Pong,
    /// The server put the hero here; `scroll` when a teleport scroll took it, which the client
    /// shows by an arrival.
    Place {
        map: MapId,
        at: Point,
        scroll: bool,
    },
    /// From now on what's said of roles is of `map`'s.
    Entered(MapId),
    Appear {
        id: u32,
        /// A [`noble_title`].
        title: u8,
        flower_mark: Option<FlowerMark>,
        name: String,
        /// Its [`Hero::shown_role`].
        role: Role,
        profession: u8,
        level: u32,
        look: Look,
        face: u16,
        flag: Option<String>,
        spouse: Option<String>,
        at: Point,
        gesture: u32,
        dead: bool,
        effects: Effects,
        infamy: Infamy,
    },
    /// Hero `id`'s PK points or blue name changed; the hero's own too.
    Infamy {
        id: u32,
        infamy: Infamy,
    },
    Effects {
        id: u32,
        effects: Effects,
    },
    Moved {
        id: u32,
        at: Point,
        step: Step,
    },
    /// Hero `id` broke off its jump over `at`.
    JumpCut {
        id: u32,
        at: Point,
    },
    Looked {
        id: u32,
        look: Look,
    },
    /// Hero `id` swung at a foe `far` cells away, `gap` ms before it may swing again: or shot at
    /// one, with this weapon and what it shoots.
    Acted {
        id: u32,
        action: u32,
        facing: f32,
        far: f32,
        gap: f32,
        shot: Option<(Aim, [u32; 2])>,
    },
    Gestured {
        id: u32,
        action: u32,
    },
    Gone(u32),
    Said {
        channel: u8,
        from: String,
        /// Its [`Hero::shown_role`].
        role: Role,
        to: String,
        body: String,
    },
    /// Outgoing whisper `seq` to `to` was not delivered (offline or rate-limited).
    WhisperFailed {
        to: String,
        seq: u32,
    },
    WhisperDetails(WhisperDetails),
    /// Walking in from `from` on its last step, or standing when that is `cell`.
    MonsterAppear {
        id: u32,
        kind: String,
        from: Cell,
        cell: Cell,
        hp: u32,
        life: u32,
        facing: f32,
    },
    MonsterWalk {
        id: u32,
        cell: Cell,
    },
    /// It runs or leaps to `cell`, there in `ms`.
    MonsterRush {
        id: u32,
        cell: Cell,
        ms: u32,
        leap: bool,
    },
    /// It turns to face this way, in degrees.
    MonsterTurn {
        id: u32,
        facing: f32,
    },
    /// It turns only its head that way.
    MonsterLook {
        id: u32,
        facing: f32,
    },
    /// It stretches where it stands.
    MonsterRest(u32),
    /// It says a line of `key`'s in `text.toml`: the `pick`th, going round as many as a
    /// language has.
    MonsterSay {
        id: u32,
        key: String,
        pick: u32,
    },
    MonsterHealed {
        id: u32,
        hp: u32,
    },
    /// `by` hit it for `damage`, taking `dealt` life and leaving `hp`.
    MonsterHurt {
        id: u32,
        by: u32,
        damage: u32,
        dealt: u32,
        hp: u32,
        from: Option<[f32; 2]>,
        harm: Harm,
        fatal: bool,
    },
    MonsterBorn {
        id: u32,
        cell: Cell,
    },
    MonsterGone(u32),
    /// Monster `id` swings at `target`, its blow landing after `ms`.
    MonsterAttack {
        id: u32,
        target: Target,
        ms: f32,
    },
    /// Guard `id` goes for the hero, or lets it be: while it does, the hero fights it back
    /// without holding Ctrl.
    GuardChase {
        id: u32,
        on: bool,
    },
    FatalStrike {
        id: u32,
        at: Point,
        facing: f32,
    },
    /// The blow of hero `by` that follows on `target` is a critical strike.
    Critical {
        by: u32,
        target: Target,
    },
    Dodged {
        id: u32,
        facing: f32,
    },
    Blocked {
        id: u32,
    },
    /// `by` hit hero `id` for `damage`, its shield taking `absorbed` more, leaving it `hp`.
    Struck {
        id: u32,
        by: Target,
        damage: u32,
        absorbed: u32,
        hp: u32,
        harm: Harm,
    },
    Died(u32),
    /// Hero `id` lives again.
    Revived(u32),
    /// A system line for the chat log.
    Notice(Line),
    /// Why an action couldn't be done, shown over the bars.
    Refuse(Line),
    /// King `king` came to the hero's map, there.
    KingCame {
        king: String,
        cell: Cell,
    },
    /// Hero `id` asks to trade.
    TradeAsked(u32),
    /// This hero no longer asks.
    TradeAskGone(u32),
    /// Hero `info`'s worn equipment.
    PeerEquip(PeerEquip),
    /// A trade with another hero begins.
    TradeOpen {
        name: String,
        level: u32,
        revision: u64,
    },
    /// A stack went into the trade; `slot` is `Some` for the hero's own bag slot.
    TradeOffered {
        slot: Option<usize>,
        cell: usize,
        stack: Stack,
        revision: u64,
    },
    /// The stack at `cell` was taken back out.
    TradeTaken {
        mine: bool,
        cell: usize,
        revision: u64,
    },
    TradeAgreed {
        mine: bool,
    },
    TradeClosed,
    TradeDone,
    /// Another connection logged in as this hero.
    Replaced,
    GroundItem {
        id: u32,
        type_id: u32,
        plus: u32,
        cell: Cell,
    },
    GroundGone(u32),
    Dropped(u32),
    PickedUp,
    /// The account's looks, and those the hero wears.
    Wardrobe(Wardrobe, Outfit),
    Inventory {
        bag: Vec<Option<Stack>>,
        worn: Vec<Option<Stack>>,
        alt: Vec<Option<Stack>>,
        worn_pos: Vec<[u8; 2]>,
        alt_pos: Vec<[u8; 2]>,
        alt_on: bool,
        silver: u32,
    },
    TeamRoster {
        members: Vec<TeamMember>,
        rules: TeamRules,
    },
    TeamStates(Vec<TeamState>),
    TeamRequest {
        from: u32,
        name: String,
        role: Role,
        invite: bool,
    },
    TeamRequestGone(u32),
    /// Hero `from` proposed marriage.
    MarryRequest {
        from: u32,
        name: String,
        role: Role,
    },
    MarryRequestGone(u32),
    /// Hero `id`'s spouse changed.
    Spouse {
        id: u32,
        spouse: Option<String>,
    },
    TradeSilver {
        mine: bool,
        amount: u32,
        revision: u64,
    },
    /// What hero `by`'s spell did to hero `id`, to show.
    SpellEffect {
        id: u32,
        skill: u32,
        level: usize,
    },
    SkillImpact {
        id: u32,
        by: u32,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
    },
    /// What hero `by`'s spell did to monster `id`, to show.
    MonsterImpact {
        id: u32,
        by: u32,
        spell: Option<(u32, usize)>,
        impact: SkillImpact,
    },
    /// Hero `by` cast skill `skill` at `level` at `aim`.
    Cast {
        by: u32,
        skill: u32,
        level: usize,
        aim: Aim,
    },
    Miss {
        by: u32,
        skill: u32,
        level: usize,
        aim: Aim,
    },
    Flight {
        by: u32,
        skill: u32,
        level: usize,
        from: Point,
        target: Target,
        delay: f64,
        gear: Option<[u32; 2]>,
    },
    /// Hero `by`'s `skill` left something on the ground: a wall facing `toward`, a trap, a keg,
    /// or the knife `gear`.
    Placed {
        id: u32,
        by: u32,
        skill: u32,
        at: Point,
        toward: Point,
        gear: u32,
        age: u32,
        hits: u8,
    },
    KegHit {
        id: u32,
        hits: u8,
    },
    /// Monster `id`, a `kind`, shows where its `blow` of that number will strike, or has since
    /// `age` ms.
    Marked {
        id: u32,
        kind: String,
        blow: usize,
        age: u32,
        at: Point,
        toward: Point,
    },
    /// Its blow not yet struck is called off.
    Unmarked(u32),
    /// So many flames of hero `by` burn on it.
    Flames {
        by: u32,
        on: Target,
        count: u32,
    },
    /// Hero `by`'s magic dagger is in it, or out.
    Buried {
        by: u32,
        on: Target,
        stuck: bool,
    },
    /// It is gone; `spent` if it did its work.
    Unplaced {
        id: u32,
        spent: bool,
    },
    /// The hero's life, mana, level and experience.
    Vitals {
        hp: u32,
        mp: u32,
        level: u32,
        exp: u64,
    },
    /// Whether the captain has the day's jar for the account, the one the hero carries, and the
    /// errand it is at.
    Jar(bool, Jar, u8),
    /// How many more thieves the account can catch.
    Thieves(u32),
    /// The hero's wins in the arena today, alone and in a team.
    ArenaWins([u32; 2]),
    /// The honor the hero has left to spend.
    Honor(u32),
    /// The hero won a floor of the tower.
    Tower(Tower),
    /// Where the thief is, of whom only a glint is seen.
    Glint(Cell),
    /// Hero `by` throws a rope toward a point.
    Rope {
        by: u32,
        at: Point,
    },
    /// The hero's rope holds this monster, or none any more.
    Roped(Option<u32>),
    /// A hero seen reached a new level.
    Leveled {
        id: u32,
        level: u32,
    },
    /// This hero, seen or our own, rose in its class or a subclass.
    Rose(u32),
    /// The hero's XP, buffs and ailments, its times in milliseconds from now.
    Status(Box<Status>),
    /// The skills the hero knows, by magic type, at their levels.
    Skills(Vec<(u32, usize)>),
    /// What the hero holds of the passive tree.
    Tree(Tree),
    /// What the hero is now, as a game master made it.
    Profession(u8),
    /// The hero's subclasses changed.
    Subclasses(Subclasses),
    /// `name` is for one a game master named since the data was built; any other's is its
    /// key's.
    NpcAppear {
        id: u32,
        key: String,
        name: Option<String>,
        look: u32,
        dir: u8,
        cell: Cell,
    },
    NpcGone(u32),
    /// An NPC greeted a player at `toward`.
    NpcGreet {
        id: u32,
        toward: Cell,
    },
    /// An NPC casts Path of Shadow and comes out of it as `look`.
    NpcShadow {
        id: u32,
        look: u32,
    },
    NpcDialog(NpcDialog),
    NpcDialogClose,
    /// The hero asked to be led there.
    Lead(Way),
    /// Open `CDlgNpcBuy` for shop NPC `npc` with the item type IDs it sells.
    ShopOpen {
        npc: u32,
        items: Vec<u32>,
    },
    ShopClose,
    /// What the hero gave, and its place by that.
    Nobility {
        rank: usize,
        total: u64,
    },
    /// Those who gave the most.
    Donors(Vec<Donor>),
    /// Hero `0` has another [`noble_title`] now.
    Title(u32, u8),
    /// What the account of the hero itself may do changed, or another's [`Hero::shown_role`].
    Role(u32, Role),
    /// Whom the most of a present was given, ever.
    GiftRanks {
        present: data::Present,
        top: Vec<(String, u64)>,
    },
    Gifts(Gifts),
    /// Hero `from` gave hero `to` a present, to both and whoever sees either.
    Gift {
        from: u32,
        to: u32,
        /// Their names.
        names: [String; 2],
        present: data::Present,
        count: u32,
    },
    FlowerMark(u32, Option<FlowerMark>),
    BankOpen(Bank),
    BankUpdate {
        by: u32,
        bank: Bank,
    },
    /// The warehouse slots that the account's heroes list in booths.
    BankLocks(Vec<BankSlot>),
    BankClose,
    BoothOpen(BoothView),
    /// What of the last setup lies elsewhere now, and in which warehouse tab if not in the bag:
    /// put up again only if the hero says so.
    BoothMoved(Vec<(BoothEntry, Option<String>)>),
    BoothClose,
    BoothSign {
        npc: u32,
        sign: Option<(u32, String)>,
    },
    /// Open `CDlgNpcFace` to pick a new hero avatar.
    FaceOpen,
    /// Open `CDlgReduceDmg` to bless equipment.
    BlessOpen,
    /// The blessing asked for was given.
    Blessed,
    /// Open `CDlgMountAppend`: to breed steeds, or to join `gear`.
    BreedOpen {
        gear: bool,
    },
    /// The steeds asked for were bred.
    Bred,
    /// Hero `id` changed its avatar to this `playerface` ID.
    FaceChanged {
        id: u32,
        face: u16,
    },
    /// Hero `id` shows this flag now.
    FlagChanged {
        id: u32,
        flag: Option<String>,
    },
    /// The firework `item` went off at `cell`.
    Firework {
        item: u32,
        cell: Cell,
    },
    /// Hero `id` changed its hairstyle (`color * 100 + style`).
    HairChanged {
        id: u32,
        hair: u32,
    },
    /// The portals on the map entered, and again whenever a game master changes them.
    Portals(Vec<PortalEdit>),
    /// Whether the ground is too slick to jump on.
    NoJump(bool),
    /// For game masters: the NPCs, spawns, portals and spawn points of the map entered, by id;
    /// again when one changes.
    Editable {
        npcs: Vec<(u32, NpcEdit, Cell)>,
        spawns: Vec<(u32, SpawnArea)>,
        portals: Vec<(u32, PortalEdit)>,
        revive: Option<(MapId, Cell)>,
    },
    Cells {
        map: MapId,
        changes: Vec<(Cell, bool)>,
    },
    BroadcastPage {
        mine: bool,
        page: u32,
        total: u32,
        entries: Vec<BroadcastEntry>,
    },
    BroadcastQueued {
        rank: u32,
    },
    BroadcastPromoted {
        rank: u32,
        top: bool,
    },
    BroadcastLast {
        from: String,
        role: Role,
        body: String,
    },
    ArenaBoard(Box<ArenaBoard>),
    ArenaRanking {
        mode: ArenaMode,
        page: u32,
        /// How many are ranked.
        total: u32,
        rows: Vec<ArenaRow>,
    },
    ArenaState(ArenaState),
    /// The damage each side of the hero's fight dealt, its own first.
    ArenaScore([u32; 2]),
    /// The hero's fight is over: its arena points now, and by how much they changed. A drawn one
    /// is neither won nor lost.
    ArenaResult {
        won: bool,
        drawn: bool,
        points: u32,
        change: i32,
    },
    EditError(String),
}

/// The same in a client and a server that understand each other.
pub fn build() -> u32 {
    env!("NET_BUILD").parse().expect("build.rs writes a number")
}

pub fn send<T: Serialize>(w: &mut impl Write, msg: &T) -> io::Result<()> {
    let mut frame = Vec::new();
    append(&mut frame, msg)?;
    w.write_all(&frame)
}

/// Adds `msg` to `frames` as it is sent; nothing if it's too long.
pub fn append<T: Serialize>(frames: &mut Vec<u8>, msg: &T) -> io::Result<()> {
    let start = frames.len();
    frames.extend([0; 2]);
    *frames = postcard::to_extend(msg, std::mem::take(frames)).map_err(io::Error::other)?;
    match u16::try_from(frames.len() - start - 2) {
        Ok(len) => frames[start..start + 2].copy_from_slice(&len.to_le_bytes()),
        Err(e) => {
            frames.truncate(start);
            return Err(io::Error::other(e));
        }
    }
    Ok(())
}

pub fn recv<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    let mut len = [0; 2];
    r.read_exact(&mut len)?;
    let mut body = vec![0; u16::from_le_bytes(len) as usize];
    r.read_exact(&mut body)?;
    postcard::from_bytes(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod wire_tests {
    use super::*;

    #[test]
    fn donation_titles_use_totals_and_server_places() {
        for (total, expected) in [
            (30_000, 0),
            (299_999, 0),
            (300_000, 1),
            (999_999, 1),
            (1_000_000, 2),
            (1_999_999, 2),
            (2_000_000, 3),
        ] {
            assert_eq!(noble_title(total, 1), expected);
        }
        for (rank, expected) in [(1, 6), (3, 6), (4, 5), (15, 5), (16, 4), (50, 4), (51, 3)] {
            assert_eq!(noble_title(2_000_001, rank), expected);
        }
    }

    #[test]
    fn tidying_a_tab_keeps_every_item() {
        let mut tab = BankTab::new(1);
        for (cell, id) in [(3, 1000000), (17, 130009), (45, 410309), (80, 1000000)] {
            tab.slots[cell] = Some([id, 1, 0]);
        }
        let ids = |tab: &BankTab| {
            let mut ids: Vec<u32> = tab.slots.iter().flatten().map(|s| s[0]).collect();
            ids.sort_unstable();
            ids
        };
        let before = ids(&tab);
        assert!(tab.tidy());
        assert_eq!((ids(&tab), tab.slots[0]), (before, Some([130009, 1, 0])));
        assert!(!tab.tidy(), "tidy already");
    }

    #[test]
    fn messages_come_back_whole_and_in_order() {
        let sent = [
            Up::Login {
                ticket: "ışık".into(),
                build: build(),
            },
            Up::Move {
                at: [-3.5, 70_000.25],
                step: Step::Jump,
            },
            Up::Ping,
            Up::ShopSell { npc: 9, slot: 39 },
        ];
        let mut wire = Vec::new();
        for msg in &sent {
            send(&mut wire, msg).unwrap();
        }
        let mut wire = &wire[..];
        for msg in &sent {
            let got: Up = recv(&mut wire).unwrap();
            assert_eq!(format!("{got:?}"), format!("{msg:?}"));
        }
        assert!(wire.is_empty());
    }

    #[test]
    fn builds_of_any_age_understand_the_first_message_and_its_refusal() {
        let bytes = |msg: &dyn Fn(&mut Vec<u8>)| {
            let mut wire = Vec::new();
            msg(&mut wire);
            wire
        };
        let login = Up::Login {
            ticket: "ab".into(),
            build: 5,
        };
        let refused = Down::Refused("no".into());
        assert_eq!(
            bytes(&|w| send(w, &login).unwrap()),
            [5, 0, 0, 2, b'a', b'b', 5]
        );
        assert_eq!(
            bytes(&|w| send(w, &refused).unwrap()),
            [4, 0, 1, 2, b'n', b'o']
        );
    }

    #[test]
    fn a_bad_frame_is_an_error_and_a_message_too_long_is_not_sent() {
        let mut wire = Vec::new();
        let ticket = "x".repeat(100);
        send(&mut wire, &Up::Login { ticket, build: 0 }).unwrap();
        for cut in [0, 1, 2, wire.len() - 1] {
            let e = recv::<Up>(&mut &wire[..cut]).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
        }
        // No such message, and a text longer than its frame.
        for body in [&[250][..], &[0, 200]] {
            let mut wire = (body.len() as u16).to_le_bytes().to_vec();
            wire.extend_from_slice(body);
            let e = recv::<Up>(&mut &wire[..]).unwrap_err();
            assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        }

        let mut wire = Vec::new();
        let ticket = "x".repeat(usize::from(u16::MAX));
        assert!(send(&mut wire, &Up::Login { ticket, build: 0 }).is_err());
        assert!(wire.is_empty(), "half a message would garble the next");
    }
}
