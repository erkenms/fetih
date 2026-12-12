//! What the client and the server say to each other, on one connection: each message is a
//! little-endian u16 length, then the message in postcard.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Conquer's game server port; there's no separate login server to need its 9958.
pub const PORT: u16 = 5816;

pub type Cell = [i32; 2];

pub use data::MapId;
/// An item type and how many.
pub type Stack = [u32; 2];
pub const BAG_SLOTS: usize = 40;
pub const WORN_SLOTS: usize = 9;
/// Three seconds lying down and twenty as a ghost before a hero can revive.
pub const REVIVE_MS: u32 = 23_000;
pub const MELEE_RANGE: i32 = 1;

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct SlotChange {
    pub slot: usize,
    pub before: Option<Stack>,
    pub after: Option<Stack>,
}

/// Applies a bag and equipment edit together, against the slots it was made on.
pub fn edit_items(bag: &mut [Option<Stack>], worn: &mut [Option<Stack>], changes: &[SlotChange]) -> bool {
    let mut seen = [false; BAG_SLOTS + WORN_SLOTS];
    let slot = |i: usize| if i < BAG_SLOTS { bag.get(i) } else { worn.get(i - BAG_SLOTS) };
    for change in changes {
        let Some(seen) = seen.get_mut(change.slot) else { return false };
        if slot(change.slot) != Some(&change.before) || *seen
            || change.after.is_some_and(|[id, count]| id == 0 || count == 0)
        {
            return false;
        }
        *seen = true;
    }
    for change in changes {
        if change.slot < BAG_SLOTS {
            bag[change.slot] = change.after;
        } else {
            worn[change.slot - BAG_SLOTS] = change.after;
        }
    }
    true
}

/// The keys of a role's look, as the client's `role::Look`.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Look {
    pub body: u32,
    pub armor: u32,
    pub head: u32,
    pub stance: u32,
    pub right: Option<u32>,
    pub left: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Walk,
    Run,
    Jump,
    Blink,
}

/// A hero as the server keeps it.
/// What an account may do, kept by the server. The developer panel is for game masters and
/// admins: the client shows it to them, and the server does what it asks only for them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    /// May not log in.
    Banned,
    #[default]
    Player,
    Verified,
    Moderator,
    GameMaster,
    Admin,
}

impl Role {
    pub const ALL: [Role; 6] = [Role::Banned, Role::Player, Role::Verified, Role::Moderator, Role::GameMaster, Role::Admin];

    /// The developer panel's teleports, items and the like.
    pub fn commands(self) -> bool {
        self >= Role::GameMaster
    }

    /// Its number in the database, 0 (banned) to 5 (admin).
    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn from_number(n: u8) -> Option<Self> {
        Self::ALL.get(usize::from(n)).copied()
    }

    /// As it is typed: `banned`, `player`, `verified`, `moderator`, `game_master`, `admin`.
    pub fn key(self) -> &'static str {
        ["banned", "player", "verified", "moderator", "game_master", "admin"][self as usize]
    }

    pub fn by_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.key() == key)
    }

    /// The tag after the name of someone who runs the game.
    pub fn tag(self) -> &'static str {
        if self.commands() { " [GM]" } else { "" }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Hero {
    pub name: String,
    pub role: Role,
    pub profession: u8,
    pub level: u32,
    pub exp: u64,
    pub map: MapId,
    pub cell: Cell,
    /// 0 for a new or newly revived hero: full if alive.
    pub hp: u32,
    pub mp: u32,
    pub silver: u32,
    /// Unix milliseconds, or 0 when the timer is inactive.
    pub died_at: u64,
    pub shackled_until: u64,
    pub protected_until: u64,
    /// Bag and worn slots, in the client's order; empty for a hero that has yet to play.
    pub bag: Vec<Option<Stack>>,
    pub worn: Vec<Option<Stack>>,
}

pub const TEAM_CHAT: u8 = 2;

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
        Self { recruiting: true, silver: true, items: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct TeamMember {
    pub id: u32,
    pub name: String,
    pub body: u32,
}

/// One clickable choice in an NPC dialog (`CDlgTask`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DialogOption {
    pub id: u8,
    pub text: String,
}

/// Optional text input in an NPC dialog (`CDlgTask`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct DialogInput {
    pub id: u8,
    pub max_len: u16,
    pub prompt: String,
}

/// A page of an NPC conversation (`CDlgTask`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct NpcDialog {
    pub face: Option<u16>,
    pub text: Vec<String>,
    pub options: Vec<DialogOption>,
    pub input: Option<DialogInput>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub enum SkillImpact {
    Damage(u32),
    LifeShare(u32),
    DispelFly { share: u32, chance: u32 },
    Poison { share: u32, step: u32, times: u32, chance: u32 },
    PoisonStar { secs: u32, chance: u32 },
    Fatigue { secs: u32, stamina: u32 },
    Mark(u32),
    Displace { cell: Cell, motion: Displacement },
    Heal(u32),
    Buff { share: u32, secs: u32 },
    Roar,
    Cleanse { shackle: bool },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub enum Displacement {
    Drag,
    Knockback,
    Blast,
    Knockup,
}

impl Displacement {
    pub fn lift(self) -> f32 {
        match self {
            Self::Drag => 55.0,
            Self::Knockback => 12.0,
            Self::Blast => 18.0,
            Self::Knockup => 85.0,
        }
    }

    pub fn duration(self) -> u32 {
        match self {
            Self::Drag => 297,
            Self::Knockback => 220,
            Self::Blast => 300,
            Self::Knockup => 1000,
        }
    }
}

/// Client to server.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Up {
    /// The first message: plays `name`, made with `profession` if it's new, looking `look`.
    Login { name: String, password: String, profession: u8, look: Look },
    /// The hero set off for `cell`: a step, or a jump's landing.
    Move { cell: Cell, step: Step },
    /// Went through a portal.
    Portal { map: MapId, cell: Cell },
    /// The developer panel put the hero there; only a server for developers lets it.
    Teleport { map: MapId, cell: Cell },
    Look(Look),
    /// An attack or spell motion, facing `facing` degrees.
    Act { action: u32, facing: f32 },
    /// A gesture begun (sit, bow, …), or 0 for none.
    Gesture(u32),
    /// `channel` indexes the client's chat channels; `to` names a whisper's reader.
    Say { channel: u8, to: String, body: String },
    Hit { monster: u32, damage: u32, from: Option<[f32; 2]>, poison: bool, fatal: bool },
    /// Hit hero `hero` for `damage`.
    Strike { hero: u32, damage: u32 },
    /// The hero's life ran out.
    Died,
    /// The revive buttons: where the map's dead rise, or `here`.
    Revive { here: bool },
    /// Revived dead hero `hero` with a spell.
    Raise { hero: u32 },
    /// Soul Shackle on dead hero `hero`: no reviving for `secs`, if it takes.
    Shackle { hero: u32, secs: u32 },
    /// Asks hero `hero` to trade, or agrees to its asking.
    TradeAsk { hero: u32 },
    /// Puts the bag slot's stack in the trade.
    TradeOffer { slot: usize },
    TradeAgree(u64),
    TradeCancel,
    /// `power` is the hero's battle power.
    Progress { level: u32, exp: u64, hp: u32, mp: u32, power: u32 },
    Items { seq: u32, changes: Vec<SlotChange> },
    Drop { slot: usize, stack: Stack, near: Cell },
    PickUp(u32),
    SpawnItem { stack: Stack, cell: Cell },
    Team(TeamAction),
    TradeSilver(u32),
    SkillImpact { hero: u32, spell: Option<(u32, usize)>, impact: SkillImpact },
    /// Clicked NPC `id` to start talking.
    NpcTalk(u32),
    /// Chose an option (and optional text input) in the open NPC dialog.
    NpcReply { option: u8, input: String },
    /// Buy one stack of `item` from shop NPC `npc`.
    ShopBuy { npc: u32, item: u32 },
    /// Sell bag slot `slot` to shop NPC `npc`.
    ShopSell { npc: u32, slot: usize },
}

/// Server to client.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Down {
    Welcome { id: u32, hero: Hero, now_ms: u64 },
    Refused(String),
    /// The server put the hero here.
    Place { map: MapId, cell: Cell },
    /// From now on what's said of roles is of `map`'s.
    Entered(MapId),
    Appear { id: u32, name: String, role: Role, profession: u8, level: u32, look: Look, cell: Cell, gesture: u32, dead: bool, shackle_ms: u32 },
    Moved { id: u32, cell: Cell, step: Step },
    Looked { id: u32, look: Look },
    Acted { id: u32, action: u32, facing: f32 },
    Gestured { id: u32, action: u32 },
    Gone(u32),
    Said { channel: u8, from: String, to: String, body: String },
    MonsterAppear { id: u32, kind: String, cell: Cell, hp: u32 },
    MonsterWalk { id: u32, cell: Cell },
    /// `by` hit it for `damage`, taking `dealt` life and leaving `hp`.
    MonsterHurt { id: u32, by: u32, damage: u32, dealt: u32, hp: u32, from: Option<[f32; 2]>, poison: bool, fatal: bool },
    MonsterBorn { id: u32, cell: Cell },
    MonsterGone(u32),
    /// Monster `id` swings at hero `hero`.
    MonsterAttack { id: u32, hero: u32 },
    /// Hero `by` hit hero `id` for `damage`.
    Struck { id: u32, by: u32, damage: u32 },
    Died(u32),
    /// Hero `id` lives again.
    Revived(u32),
    /// Hero `by` shackled hero `id`, who can't revive for `secs`; 0 when it didn't take.
    Shackled { id: u32, by: u32, secs: u32 },
    /// A line of `data/text.toml`, by its key, `%s` filled with `name`.
    Notice { text: String, name: String },
    /// Hero `id` asks to trade.
    TradeAsked(u32),
    /// A trade with hero `id` begins.
    TradeOpen { id: u32, name: String, level: u32, revision: u64 },
    /// A stack went into the trade, the hero's own if `mine`.
    TradeOffered { slot: Option<usize>, stack: Stack, revision: u64 },
    TradeAgreed { mine: bool },
    TradeClosed,
    TradeDone,
    /// Another connection logged in as this hero.
    Replaced,
    GroundItem { id: u32, type_id: u32, cell: Cell },
    GroundGone(u32),
    Dropped(u32),
    PickedUp,
    Inventory { seq: u32, bag: Vec<Option<Stack>>, worn: Vec<Option<Stack>>, silver: u32 },
    TeamRoster { members: Vec<TeamMember>, rules: TeamRules },
    TeamRequest { from: u32, name: String, invite: bool },
    TeamExperience(u32),
    TeamRequestGone(u32),
    TradeSilver { mine: bool, amount: u32, revision: u64 },
    SkillImpact { id: u32, by: u32, spell: Option<(u32, usize)>, impact: SkillImpact },
    NpcAppear { id: u32, name: String, look: u32, dir: u8, cell: Cell },
    NpcGone(u32),
    NpcDialog(NpcDialog),
    NpcDialogClose,
    /// Open `CDlgNpcBuy` for shop NPC `npc` with the item type IDs it sells.
    ShopOpen { npc: u32, items: Vec<u32> },
    ShopClose,
}

pub fn send<T: Serialize>(w: &mut impl Write, msg: &T) -> io::Result<()> {
    let mut frame = postcard::to_extend(msg, vec![0u8; 2]).map_err(io::Error::other)?;
    let len = u16::try_from(frame.len() - 2).map_err(io::Error::other)?;
    frame[..2].copy_from_slice(&len.to_le_bytes());
    w.write_all(&frame)
}

pub fn recv<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    let mut len = [0; 2];
    r.read_exact(&mut len)?;
    let mut body = vec![0; u16::from_le_bytes(len) as usize];
    r.read_exact(&mut body)?;
    postcard::from_bytes(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}
