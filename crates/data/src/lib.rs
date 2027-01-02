//! The game's own data, `data/*.toml`, built into every program that reads it, so a client and
//! the server it plays on always agree. Everything is named by our own keys; checked as it
//! loads: a name that points nowhere stops the program and says where. What a player reads is
//! apart, in `data/lang/`, once a language.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub mod files;
pub mod tower;

const FILES: [(&str, &str); 14] = [
    ("maps.toml", include_str!("../../../data/maps.toml")),
    ("items.toml", include_str!("../../../data/items.toml")),
    ("gear.toml", include_str!("../../../data/gear.toml")),
    ("monsters.toml", include_str!("../../../data/monsters.toml")),
    ("spawns.toml", include_str!("../../../data/spawns.toml")),
    ("tower.toml", include_str!("../../../data/tower.toml")),
    (
        "tower_rooms.toml",
        include_str!("../../../data/tower_rooms.toml"),
    ),
    ("shops.toml", include_str!("../../../data/shops.toml")),
    ("npcs.toml", include_str!("../../../data/npcs.toml")),
    ("skills.toml", include_str!("../../../data/skills.toml")),
    ("classes.toml", include_str!("../../../data/classes.toml")),
    (
        "subclasses.toml",
        include_str!("../../../data/subclasses.toml"),
    ),
    (
        "promotions.toml",
        include_str!("../../../data/promotions.toml"),
    ),
    ("tree.toml", include_str!("../../../data/tree.toml")),
];

macro_rules! words {
    ($($file:literal),*) => {
        [$((
            $file,
            [
                include_str!(concat!("../../../data/lang/en/", $file)),
                include_str!(concat!("../../../data/lang/tr/", $file)),
            ],
        )),*]
    };
}

/// What the game says, by file, in [`Lang::ALL`]'s order.
const WORDS: [(&str, [&str; 2]); 9] = words![
    "text.toml",
    "maps.toml",
    "items.toml",
    "monsters.toml",
    "npcs.toml",
    "skills.toml",
    "classes.toml",
    "subclasses.toml",
    "tree.toml"
];

/// A language the game speaks. English has every line; another's missing ones are said in it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Tr,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::En, Self::Tr];

    /// Its folder in `data/lang/`.
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Tr => "tr",
        }
    }

    /// What its speakers call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Tr => "Türkçe",
        }
    }

    pub fn by_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.code() == code)
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

/// The language [`get`] and all that's said from it are in.
pub fn lang() -> Lang {
    Lang::ALL[usize::from(LANG.load(Ordering::Relaxed))]
}

pub fn set_lang(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

pub const APP_NAME: &str = "Fetih Online";

/// The status a client ends with that can't use the graphics card: the launcher says so.
pub const NO_GPU: i32 = 3;
/// Set for a client by the launcher, which tells the player if it ends at once.
pub const LAUNCHED: &str = "FETIH_LAUNCHED";

/// The game's own folder: in `Application Support` on a Mac, the configuration folder
/// elsewhere.
pub fn support_dir() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return Some(PathBuf::new());
    }
    let dir = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support")
    } else if let Some(appdata) = std::env::var_os("APPDATA") {
        PathBuf::from(appdata)
    } else {
        std::env::var_os("XDG_CONFIG_HOME").map_or_else(
            || Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")),
            |d| Some(PathBuf::from(d)),
        )?
    };
    Some(dir.join(APP_NAME))
}

/// The language the player chose, kept beside the account.
pub fn saved_lang() -> Option<Lang> {
    let code = files::read(&support_dir()?.join("language"))?;
    Lang::by_code(code.trim())
}

pub fn keep_lang() {
    let Some(dir) = support_dir() else { return };
    if let Err(e) = files::write(&dir.join("language"), lang().code()) {
        eprintln!("keeping the language in {}: {e}", dir.display());
    }
}

/// A file of `data/lang/` in one language, by dotted keys.
struct Words {
    file: &'static str,
    lines: HashMap<String, String>,
}

impl Words {
    fn load(lang: Lang, file: &'static str) -> Result<Self, String> {
        let mut lines = Self::own(Lang::En, file)?;
        if lang != Lang::En {
            for (key, line) in Self::own(lang, file)? {
                if lines.insert(key.clone(), line).is_none() {
                    return Err(format!("lang/{}/{file}: no {key} in English", lang.code()));
                }
            }
        }
        Ok(Self { file, lines })
    }

    /// The lines `lang` itself has.
    fn own(lang: Lang, file: &str) -> Result<HashMap<String, String>, String> {
        fn walk(
            at: &str,
            table: toml::Table,
            lines: &mut HashMap<String, String>,
        ) -> Result<(), String> {
            for (key, value) in table {
                match value {
                    toml::Value::String(line) => {
                        lines.insert(format!("{at}{key}"), line);
                    }
                    toml::Value::Table(t) => walk(&format!("{at}{key}."), t, lines)?,
                    _ => return Err(format!("{at}{key} is no line of text")),
                }
            }
            Ok(())
        }
        let (_, texts) = WORDS
            .iter()
            .find(|(f, _)| *f == file)
            .expect("a file of words");
        let name = format!("lang/{}/{file}", lang.code());
        let table = texts[lang as usize]
            .parse()
            .map_err(|e| format!("{name}: {e}"))?;
        let mut lines = HashMap::new();
        walk("", table, &mut lines).map_err(|e| format!("{name}: {e}"))?;
        Ok(lines)
    }

    fn get(&self, key: &str) -> Result<String, String> {
        self.lines
            .get(key)
            .cloned()
            .ok_or_else(|| format!("lang/en/{}: no {key}", self.file))
    }
}

pub type Cell = [i32; 2];

/// A map, by its place in `maps.toml`, and which copy of it: 0 is the world's own, any other one
/// hero's floor of the tower. Sent and stored by its key alone.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MapId(u16, u32);

pub struct Map {
    pub key: String,
    pub name: String,
    /// The client map it's drawn with: its file's name, as in `crates/pack/maps.txt`.
    pub art: String,
    pub peaceful: bool,
    pub clouds: bool,
    pub sandstorm: Option<Sandstorm>,
    /// Heroes arrive in sunlight and blown leaves.
    pub leaves: bool,
    /// Heroes arrive through high cloud and falling feathers.
    pub feathers: bool,
    /// Heroes arrive as a dragon rushes by, very near.
    pub dragon: bool,
    /// Heroes arrive over the void, as the ground breaks up and the map's own rises.
    pub chasm: bool,
    pub music: Vec<MusicRegion>,
    pub titles: Vec<TitleRegion>,
    pub revive: Option<Place>,
    /// Where new heroes start, if not at the revive point.
    pub born: Option<Place>,
    pub exits: Vec<Exit>,
    /// The ways through a wall.
    pub gates: Vec<[Cell; 2]>,
    /// Overrides to the map file, true for blocked and false for open.
    pub cells: BTreeMap<Cell, bool>,
    pub air: Option<Air>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicRegion {
    #[serde(default)]
    pub areas: Vec<[Cell; 2]>,
    pub intro: Option<MusicTrack>,
    pub tracks: Vec<MusicTrack>,
    pub delay: u32,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MusicTrack {
    pub track: String,
    pub duration: u32,
}

/// Where a place's name shows as one comes (`region.ini` types 4 and 5).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TitleRegion {
    /// `place_` and this is its name in `text.toml`.
    pub place: String,
    /// Inclusive `[min, max]` cell rects. Empty means the whole map (type 5).
    #[serde(default)]
    pub areas: Vec<[Cell; 2]>,
}

/// Sandstorms that come and go over a map.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sandstorm {
    /// Where hardly any sand gets in: the least and greatest cells of each place.
    pub shelters: Vec<[Cell; 2]>,
}

/// Daylight, mist and pollen in a part of a map.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Air {
    /// Where it is: the least and greatest cells of each place.
    pub within: Vec<[Cell; 2]>,
    /// Where the back layers show through the ground, with thicker pollen around.
    pub glades: Vec<Glade>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glade {
    pub at: Cell,
    /// Where the sun stands on the back puzzle, in its pixels.
    pub sun: [f32; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    pub map: MapId,
    pub at: Cell,
}

#[derive(Clone, Copy, Debug)]
pub struct Exit {
    pub at: Cell,
    pub to: MapId,
    pub land: Cell,
}

#[derive(Clone)]
pub struct Monster {
    pub key: String,
    pub name: String,
    /// The client's monster model, or its `NpcType` when `npc`.
    pub look: u32,
    pub npc: bool,
    pub level: u32,
    pub life: u32,
    pub boss: bool,
    /// Stands where it was put and never hits back: a target to practise on, worth nothing.
    pub passive: bool,
    /// Hunts monsters and flashing heroes, and keeps a post: stands at it, or with a spread,
    /// patrols it.
    pub guard: bool,
    /// Carries silver, being a person.
    pub purse: bool,
    /// Hides from the one hero it is there for and runs from it, until a rope holds it for its
    /// life, in tenths of a second.
    pub thief: bool,
    /// Its `look` is a steed's.
    pub steed: bool,
    /// Strikes with lightning, each bolt sending a monster near it after the hero.
    pub messenger: bool,
    /// Whose aide it is: that king comes when enough of them have fallen.
    pub king: Option<String>,
    /// The kind that has it up again when it falls, for as long as one of that kind stands: its
    /// own for twins.
    pub raised_by: Option<String>,
    /// Cells round it within which nothing hurts another monster while it stands.
    pub ward: Option<i32>,
    /// How big it's drawn, in percent; its name and life bar sit with it.
    pub size: u32,
    pub attack: (u32, u32),
    pub defense: u32,
    /// Cells it hits from, and sees a hero ahead of it from.
    pub reach: i32,
    pub sight: i32,
    pub temper: Temper,
    /// What a kill of it gives.
    pub exp: u32,
    pub blows: Vec<Blow>,
    pub drops: Vec<ItemDrop>,
}

/// A blow shown on the ground first, that then strikes whoever stands there.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Blow {
    /// A circle is put under its target; the others start at the monster and face it.
    pub area: Area,
    /// Milliseconds it is shown before it strikes, and at least from one to the next.
    pub warn: u32,
    pub every: u32,
    /// In percent of the monster's attack.
    pub harm: u32,
    /// How often it strikes there, a second apart.
    #[serde(default = "once")]
    pub times: u32,
    pub does: Option<Ailment>,
    /// It marks this only when it falls, where it falls.
    #[serde(default)]
    pub falls: bool,
    /// It comes again and again over a whole hall while its pack stands, and goes out with it.
    pub hall: Option<Hall>,
    /// From it to another of its kind, wherever the hero is.
    #[serde(default)]
    pub kin: bool,
    /// The life it has left while it marks this, in percent: more than the first.
    #[serde(skip, default = "whole")]
    pub life: (u32, u32),
}

/// How the blows of a hall follow each other.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Hall {
    /// The first, then the next, and the last on and on, burning inward from the hall's edge.
    Rim,
    /// Each so many degrees farther round the hall's middle.
    Turn(f32),
    /// Round a point so many cells from the middle, each time another.
    Wander(f32),
}

fn whole() -> (u32, u32) {
    (0, 100)
}

/// The ground a marked blow strikes, in cells.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Area {
    Circle {
        radius: i32,
    },
    /// Safe within `inner` of its middle.
    Ring {
        inner: i32,
        outer: i32,
    },
    Line {
        length: f32,
        width: f32,
    },
    /// `half` degrees to either side.
    Fan {
        reach: i32,
        half: f32,
    },
}

fn once() -> u32 {
    1
}

/// What a marked blow does besides its harm.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ailment {
    /// Seconds.
    Stun(u32),
    Slow(u32),
    /// Cells, from where the blow was put, or to there.
    Push(i32),
    Pull(i32),
    /// Takes `share` percent of the life left, once a second.
    Poison {
        share: u32,
        times: u32,
    },
}

/// The least a marked blow is shown: the player's connection takes some of it.
const LEAST_WARN_MS: u32 = 600;

/// How a monster takes to a hero it notices.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Temper {
    /// Quick to decide, and goes for all it sees.
    Fierce,
    #[default]
    Steady,
    /// Watches long, and goes only for who comes close.
    Wary,
    /// Goes only for who struck it.
    Meek,
}

#[derive(Clone, Copy, Debug)]
pub struct ItemDrop {
    pub item: u32,
    pub numerator: u32,
    pub denominator: u32,
}

fn drop_rate(rate: &str) -> Option<(u32, u32)> {
    let (n, d) = match rate.strip_suffix('%') {
        Some(percent) => (percent, "100"),
        None => rate.split_once('/')?,
    };
    let (n, d) = (n.parse().ok()?, d.parse().ok()?);
    (d > 0 && n <= d).then_some((n, d))
}

impl Monster {
    /// Whether its blows reach one flying.
    pub fn shoots(&self) -> bool {
        self.reach > 2
    }

    /// Whether it is one of the tower's, made from another.
    pub fn of_tower(&self) -> bool {
        self.key.starts_with(tower::KEY)
    }

    pub fn might(&self) -> Might {
        if self.boss {
            return Might::Boss(match self.life {
                0..10_000 => 0,
                10_000..20_000 => 1,
                _ => 2,
            });
        }
        let strong = self.life as f32 >= 2.0 * tower::plain(self.level).0;
        if strong && !self.guard && !self.passive {
            Might::Leader
        } else {
            Might::Common
        }
    }

    /// Bosses, guards, thieves and practice targets never get displaced or tele-landed behind.
    pub fn immovable(&self) -> bool {
        self.boss || self.guard || self.passive || self.thief
    }
}

/// How grand a monster's life bar is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Might {
    Common,
    /// An aide or an elite, in a camp or the tower.
    Leader,
    /// Of three, by its life.
    Boss(usize),
}

pub struct Spawn {
    pub monster: String,
    pub map: MapId,
    pub at: Cell,
    pub spread: i32,
    pub amount: u32,
    pub respawn_secs: u32,
    /// The way a guard stands here, as an NPC's.
    pub dir: u8,
    /// The camp it is of, and those it is parted from by walls.
    pub camp: Option<String>,
    pub walled_from: Vec<String>,
}

/// Free cells from the rim of a camp to the next: farther than a monster hears and a screen shows.
pub const CAMP_GAP: i32 = 40;

/// Some monsters of a camp: where, how far round, and the camps walls part it from.
pub struct Post<'a> {
    pub map: MapId,
    pub camp: &'a str,
    pub at: Cell,
    pub spread: i32,
    pub walled_from: &'a [String],
}

/// Whether camps stand far enough apart; the two that don't, and how far they do.
pub fn camps_apart(posts: &[Post]) -> Result<(), String> {
    let walled = |a: &Post, b: &Post| {
        let mut of_a = posts.iter().filter(|p| (p.map, p.camp) == (a.map, a.camp));
        of_a.any(|p| p.walled_from.iter().any(|c| c == b.camp))
    };
    for (i, a) in posts.iter().enumerate() {
        for b in &posts[i + 1..] {
            if a.map != b.map || a.camp == b.camp {
                continue;
            }
            let [x, y] = [0, 1].map(|k| (a.at[k] - b.at[k]).abs());
            // Neighbouring cells have none between them.
            let free = x.max(y) - a.spread - b.spread - 1;
            if free < CAMP_GAP && !walled(a, b) && !walled(b, a) {
                return Err(format!(
                    "the camps {} and {} have {} free cells between them, not {CAMP_GAP}",
                    a.camp,
                    b.camp,
                    free.max(0)
                ));
            }
        }
    }
    Ok(())
}

pub struct Npc {
    pub key: String,
    pub name: String,
    /// The client's NPC model.
    pub look: u32,
    pub place: Place,
    pub dir: u8,
    /// The client's portrait, shown when it talks.
    pub face: Option<u16>,
    /// None for one that only stands there.
    pub job: Option<Job>,
}

pub enum Job {
    Bank,
    Beautician,
    Barber,
    /// A market booth carpet with its displayed booth number.
    Booth(u32),
    /// Blesses equipment for Super Tortoise Gems.
    Blesses,
    /// Breeds steeds.
    Breeds,
    /// Performs marriage; `divorce` also grants divorce for 3 Meteors (Love Stone).
    Marriage {
        divorce: bool,
    },
    /// Item types, in the order the shop shows them.
    Sells(Vec<u32>),
    /// Sells every look that has a price, for silver.
    Looks(Vec<u32>),
    /// The class, by key, whose heroes it raises in rank.
    Promotes(String),
    /// Gives a steed for a saddle, and leads heroes to the thieves.
    Saddles,
    /// Wants its horses back, for a riding crop.
    Horses,
    /// Gives jars to fill with the souls of monsters.
    Jars,
    /// Takes heroes into the tower.
    Tower,
    /// Makes gear finer for meteors, and raises its level.
    Forges,
    /// Makes heroes forget what they learned in the tree.
    Forgets,
    Teleports(Teleporter),
}

/// The kinds of items worn for their look alone.
pub const LOOKS: [&str; 6] = [
    "garment",
    "mount_armor",
    "one_handed_accessory",
    "two_handed_accessory",
    "bow_accessory",
    "shield_accessory",
];

pub struct Teleporter {
    pub fare: u32,
    /// Only heroes with fewer PK points are taken.
    pub pk_below: Option<u32>,
    /// These are keys of `text.toml`.
    pub text: Vec<String>,
    pub destinations: Vec<(String, Place)>,
    pub leave: String,
    /// What it gives for honor.
    pub honors: Vec<u32>,
}

/// What a weapon's blows do besides hurting, in place of the most damage; `rules::edge` has the
/// numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    Sunder,
    Unward,
    Bleed,
    Sweep,
    Pierce,
    Backstab,
    Slow,
    Wound,
}

/// An item as one of its numbers has it: its grade's stats, and its text.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: u32,
    pub name: String,
    pub kind_key: String,
    /// What kind of thing it is, as the tip says it.
    pub kind: String,
    pub description: String,
    /// The profession that may use it, or a higher rank of its class; 0 for anyone.
    pub profession: u8,
    pub level: u32,
    /// Whom a garment is cut for; anyone if not said.
    pub sex: Option<Sex>,
    pub price: u32,
    /// How dear a look is, from 1 to 3; 0 if it isn't sold.
    pub tier: u32,
    /// Looks of one family differ only by their colours.
    pub family: Option<String>,
    /// What it costs in honor, where that is what one pays; it is bound then.
    pub honor: u32,
    /// How many one place in the bag holds; sold and given together.
    pub stack: u32,
    // Whole as it is sold; a plus gives fractions.
    pub min_attack: f32,
    pub max_attack: f32,
    pub defense: f32,
    pub dodge: f32,
    pub hp: u32,
    pub mp: u32,
    pub magic_attack: f32,
    pub magic_defense: f32,
    pub edge: Option<Edge>,
    /// Percent faster its hero swings.
    pub speed: u32,
    pub attack_range: u32,
    /// The hair it puts on the hero while worn.
    pub hair: Option<u32>,
    /// What a steed looks like under it: `mount.dbc`'s kind and coat.
    pub mount: Option<u32>,
    /// The city whose revive point this scroll uses.
    pub teleport: Option<MapId>,
    /// The effects it goes off with, one after another, and the sound of each, for all near.
    pub firework: Vec<(String, String)>,
    pub present: Option<PresentStack>,
    /// A steed's red, blue and green, as breeding mixes them.
    pub colour: [u8; 3],
    /// Bred only of its very own colour.
    pub rare: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sex {
    Female,
    Male,
}

/// What one hero gives another: flowers to a woman, the rest to a man.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Present {
    RedRose,
    Lily,
    Orchid,
    Tulip,
    Kiss,
    LoveLetter,
    Tea,
    Jade,
}

impl Present {
    pub const ALL: [Self; 8] = [
        Self::RedRose,
        Self::Lily,
        Self::Orchid,
        Self::Tulip,
        Self::Kiss,
        Self::LoveLetter,
        Self::Tea,
        Self::Jade,
    ];

    /// The four a woman or a man is given.
    pub fn to(woman: bool) -> [Self; 4] {
        std::array::from_fn(|i| Self::ALL[if woman { i } else { i + 4 }])
    }

    pub fn for_woman(self) -> bool {
        (self as usize) < 4
    }

    /// Its place among the four of [`Self::to`].
    pub fn index(self) -> usize {
        self as usize % 4
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::RedRose => "red_rose",
            Self::Lily => "lily",
            Self::Orchid => "orchid",
            Self::Tulip => "tulip",
            Self::Kiss => "kiss",
            Self::LoveLetter => "love_letter",
            Self::Tea => "tea",
            Self::Jade => "jade",
        }
    }

    pub fn by_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.key() == key)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PresentStack {
    pub kind: Present,
    pub count: u32,
}

/// Each coat has a block of consecutive item numbers, starting with lineage +0.
pub const STEED_BLOCK: u32 = 20;
pub const MAX_LINEAGE: u32 = 12;

/// A number the same for every grade or level, one for each, or `base` growing by `step` a
/// level.
#[derive(Deserialize)]
#[serde(untagged)]
enum Graded<T> {
    One(T),
    Each(Vec<T>),
    Grows { base: T, step: T },
}

/// What `step` makes of `base` after `levels`.
trait Grow: Copy {
    fn grow(self, step: Self, levels: usize) -> Self;
}

impl Grow for u32 {
    fn grow(self, step: Self, levels: usize) -> Self {
        self + step * levels as u32
    }
}

impl Grow for i32 {
    fn grow(self, step: Self, levels: usize) -> Self {
        self + step * levels as i32
    }
}

impl Grow for f64 {
    fn grow(self, step: Self, levels: usize) -> Self {
        self + step * levels as f64
    }
}

impl Grow for [f32; 2] {
    fn grow(self, step: Self, levels: usize) -> Self {
        [0, 1].map(|i| self[i] + step[i] * levels as f32)
    }
}

impl Grow for [u32; 2] {
    fn grow(self, step: Self, levels: usize) -> Self {
        [0, 1].map(|i| self[i] + step[i] * levels as u32)
    }
}

impl<T: Grow + Default> Graded<T> {
    fn at(o: &Option<Self>, grade: usize) -> T {
        o.as_ref().map(|g| g.of(grade)).unwrap_or_default()
    }

    fn of(&self, grade: usize) -> T {
        match self {
            Graded::One(v) => *v,
            Graded::Each(v) => v[grade],
            Graded::Grows { base, step } => base.grow(*step, grade),
        }
    }

    fn fits(o: &Option<Self>, grades: usize) -> bool {
        !matches!(o, Some(Graded::Each(v)) if v.len() != grades)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawItem {
    #[serde(rename = "type")]
    first: u32,
    #[serde(default = "one")]
    grades: u32,
    kind: String,
    needs: Option<String>,
    #[serde(default)]
    level: u32,
    sex: Option<Sex>,
    #[serde(default)]
    price: u32,
    #[serde(default)]
    tier: u32,
    family: Option<String>,
    #[serde(default)]
    honor: u32,
    #[serde(default = "one")]
    stack: u32,
    attack: Option<Graded<[u32; 2]>>,
    defense: Option<Graded<u32>>,
    dodge: Option<Graded<u32>>,
    hp: Option<Graded<u32>>,
    mp: Option<Graded<u32>>,
    magic_attack: Option<Graded<u32>>,
    magic_defense: Option<Graded<u32>>,
    range: Option<Graded<u32>>,
    hair: Option<u32>,
    mount: Option<u32>,
    teleport: Option<String>,
    #[serde(default)]
    firework: Vec<(String, String)>,
    present: Option<PresentStack>,
    colour: Option<[u8; 3]>,
    #[serde(default)]
    rare: bool,
}

fn one() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGear {
    growth: u32,
    spread: u32,
    quality: [u32; 5],
    kinds: HashMap<String, GearKind>,
}

/// What a kind's normal item has at level 1.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
pub struct GearKind {
    pub attack: u32,
    pub defense: u32,
    pub dodge: u32,
    pub hp: u32,
    pub magic_attack: u32,
    pub magic_defense: u32,
    /// Cells away a melee blow hits; shots have their range in `items.toml`.
    pub reach: Option<u32>,
    pub edge: Option<Edge>,
    #[serde(default)]
    pub speed: u32,
    /// Percent a blow strays either side of `attack`, if not `gear.toml`'s.
    pub spread: Option<u32>,
}

impl RawGear {
    /// `base` at `level` and quality, by the last digit of the item's number.
    fn stat(&self, base: u32, level: u32, id: u32) -> u32 {
        let quality = match id % 10 {
            digit @ 6..=9 => self.quality[digit as usize - 5],
            _ => self.quality[0],
        };
        let scale = (self.growth + level.saturating_sub(1)) * quality;
        (base * scale + self.growth * 50) / (self.growth * 100)
    }
}

/// A grade's key suffix and how far its number is past the normal one.
const GRADES: [(&str, u32); 5] = [
    ("", 0),
    ("_refined", 3),
    ("_unique", 4),
    ("_elite", 5),
    ("_super", 6),
];

/// Item types by key, items by type, and what each kind of gear starts from.
type ItemTables = (
    HashMap<String, u32>,
    HashMap<u32, Item>,
    HashMap<String, GearKind>,
);

fn load_items(
    lang: Lang,
    map: impl Fn(&str, &str) -> Result<MapId, String>,
    classes: &[Class],
    text: &HashMap<String, String>,
) -> Result<ItemTables, String> {
    let raw: BTreeMap<String, RawItem> = parse("items.toml")?;
    let mut gear: RawGear = parse("gear.toml")?;
    for kind in gear.kinds.values_mut() {
        kind.spread.get_or_insert(gear.spread);
    }
    let words = Words::load(lang, "items.toml")?;
    if let Some(kind) = gear
        .kinds
        .keys()
        .find(|k| !text.contains_key(&format!("kind_{k}")))
    {
        return Err(format!("gear.toml: no item kind {kind}"));
    }
    let line = |key: String, item: &str| -> Result<String, String> {
        text.get(&key)
            .cloned()
            .ok_or_else(|| format!("items.toml: {item} has no text {key}"))
    };
    let mut keys = HashMap::new();
    let mut types = HashMap::new();
    for (key, r) in raw {
        let profession = match &r.needs {
            None => 0,
            Some(needs) => {
                classes
                    .iter()
                    .flat_map(Class::professions)
                    .find(|p| &p.key == needs)
                    .ok_or_else(|| format!("items.toml: {key} needs no profession {needs}"))?
                    .id
            }
        };
        let steed = r.kind == "steed";
        let grades = match (steed, r.grades) {
            (true, 1) if r.first / 1000 == 300 && r.first % STEED_BLOCK == 0 => {
                MAX_LINEAGE as usize + 1
            }
            (false, 1) => 1,
            (false, 5) if r.first % 10 == 3 => 5,
            _ => return Err(format!("items.toml: invalid base type or grades for {key}")),
        };
        if steed != r.colour.is_some() {
            return Err(format!(
                "items.toml: {key} should say its colour if a steed"
            ));
        }
        let stats = [
            &r.defense,
            &r.dodge,
            &r.hp,
            &r.mp,
            &r.magic_attack,
            &r.magic_defense,
        ];
        let fit = Graded::fits(&r.attack, grades)
            && Graded::fits(&r.range, grades)
            && stats.iter().all(|g| Graded::fits(g, grades));
        if !fit {
            return Err(format!(
                "items.toml: {key} has a stat for other than its {grades} grades"
            ));
        }
        let kind = line(format!("kind_{}", r.kind), &key)?;
        let formula = gear.kinds.get(&r.kind);
        let stated = r.attack.is_some() || stats.iter().any(|g| g.is_some());
        if formula.is_some() && stated {
            return Err(format!(
                "items.toml: {key} is a {}, whose stats gear.toml gives",
                r.kind
            ));
        }
        let teleport = r
            .teleport
            .as_deref()
            .map(|key| map("items.toml", key))
            .transpose()?;
        let called = words.get(&format!("{key}.name"))?;
        let description = words.get(&format!("{key}.about")).unwrap_or_default();
        // A steed has more grades than GRADES.
        #[expect(clippy::needless_range_loop)]
        for grade in 0..grades {
            let (id, grade_key, name) = if steed {
                let key = if grade == 0 {
                    key.clone()
                } else {
                    format!("{key}_plus_{grade}")
                };
                (r.first + grade as u32, key, format!("{called} (+{grade})"))
            } else {
                let (suffix, past) = GRADES[grade];
                (r.first + past, format!("{key}{suffix}"), called.clone())
            };
            let [min_attack, max_attack]: [u32; 2] = Graded::at(&r.attack, grade);
            let whole = |of: &Option<Graded<u32>>| Graded::at(of, grade) as f32;
            let mut item = Item {
                id,
                name,
                kind_key: r.kind.clone(),
                kind: kind.clone(),
                description: description.clone(),
                profession,
                level: r.level,
                sex: r.sex,
                stack: r.stack,
                price: r.price,
                tier: r.tier,
                family: r.family.clone(),
                honor: r.honor,
                min_attack: min_attack as f32,
                max_attack: max_attack as f32,
                defense: whole(&r.defense),
                dodge: whole(&r.dodge),
                hp: Graded::at(&r.hp, grade),
                mp: Graded::at(&r.mp, grade),
                magic_attack: whole(&r.magic_attack),
                magic_defense: whole(&r.magic_defense),
                edge: formula.and_then(|k| k.edge),
                speed: formula.map_or(0, |k| k.speed),
                attack_range: r.range.as_ref().map_or(1, |g| g.of(grade)),
                hair: r.hair,
                mount: r.mount,
                teleport,
                firework: r.firework.clone(),
                present: r.present,
                colour: r.colour.unwrap_or_default(),
                rare: r.rare,
            };
            if let Some(k) = formula {
                let at = |base| gear.stat(base, r.level, id);
                let attack = at(k.attack);
                let spread = k.spread.unwrap_or(gear.spread);
                item.min_attack = (attack * (100 - spread) / 100) as f32;
                item.max_attack = (attack * (100 + spread) / 100) as f32;
                item.defense = at(k.defense) as f32;
                item.dodge = at(k.dodge) as f32;
                item.hp = at(k.hp);
                item.magic_attack = at(k.magic_attack) as f32;
                item.magic_defense = at(k.magic_defense) as f32;
                item.attack_range = k.reach.unwrap_or(item.attack_range);
            }
            if types.insert(id, item).is_some() {
                return Err(format!("items.toml: two items are number {id}"));
            }
            if keys.insert(grade_key.clone(), id).is_some() {
                return Err(format!("items.toml: two items are {grade_key}"));
            }
        }
    }
    Ok((keys, types, gear.kinds))
}

/// A skill: its name, its tip and what it does at each level. Its art is still the client's,
/// by magic `kind`.
#[derive(Debug)]
pub struct Skill {
    pub kind: u32,
    pub name: String,
    /// With `{field}` where a level's number goes; see `skills.toml`.
    pub about: String,
    pub sort: u32,
    pub target: u32,
    pub weapon: u32,
    pub represent: u32,
    /// The key that casts it: 0 to 5 for Q, W, E, R, D and F; none if it works by itself.
    pub key: Option<usize>,
    /// Past this many levels it is drawn as another magic type.
    pub art_after: Option<(usize, u32)>,
    pub market: bool,
    /// For a skill that shakes the view, ms from the cast: when the view starts up, when it
    /// drops back from the top and when it's at rest.
    pub shake: Option<[f64; 3]>,
    pub ranks: Vec<Rank>,
}

/// What a skill does at one of its levels. Times are in milliseconds.
#[derive(Clone, Debug, Default)]
pub struct Rank {
    pub mana: u32,
    /// Of a spell, percent of the magic attack; from 30000 on, of the weapon's blow (30150 is 150%).
    pub power: u32,
    /// Its share of a blow on a monster, if another than on a hero.
    pub on_monsters: Option<u32>,
    pub close_share: u32,
    /// How many cells away the target may stand.
    pub distance: i32,
    /// How far from where it lands an area skill reaches.
    pub range: i32,
    pub percent: u32,
    pub step_secs: u32,
    pub times: u32,
    pub cooldown: f64,
    pub intone: f64,
    /// What flies to the target: its speed and acceleration, if anything does.
    pub trace: Option<(f32, f32)>,
    pub trace_delay: f64,
    pub target_delay: f64,
    pub wound_delay: f64,
    /// How long before its flash the target is hurt.
    pub lead: f64,
}

impl Rank {
    pub fn weapon_share(&self) -> Option<u32> {
        self.power.checked_sub(30000)
    }

    /// The number that `{field}` of an `about` stands for.
    pub fn says(&self, field: &str) -> String {
        let share = i64::from(self.weapon_share().unwrap_or(0));
        number(match field {
            "mana" => self.mana.into(),
            "power" => self.power.into(),
            "share" => share,
            "bonus" => share - 100,
            "monsters" => self.on_monsters.unwrap_or(0).into(),
            "close" => self.close_share.into(),
            "distance" => self.distance.into(),
            "range" => self.range.into(),
            "percent" => self.percent.into(),
            "secs" => self.step_secs.into(),
            "times" => self.times.into(),
            "cool" => return number(self.cooldown / 1000.0),
            _ => 0,
        })
    }
}

impl Skill {
    /// Its `about` with what `says` makes of each `{field}`.
    pub fn about_with(&self, says: impl Fn(&str) -> String) -> String {
        let mut out = String::new();
        let mut rest = self.about.as_str();
        while let Some((before, after)) = rest.split_once('{') {
            out.push_str(before);
            let (field, after) = after.split_once('}').unwrap_or((after, ""));
            out.push_str(&says(field));
            rest = after;
        }
        out + rest
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Key {
    Q,
    W,
    E,
    R,
    D,
    F,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSkill {
    #[serde(rename = "type")]
    kind: u32,
    sort: u32,
    target: u32,
    #[serde(default)]
    weapon: u32,
    #[serde(default)]
    represent: u32,
    key: Option<Key>,
    art_after: Option<(usize, u32)>,
    #[serde(default)]
    market: bool,
    shake: Option<[f64; 3]>,
    levels: usize,
    mana: Option<Graded<u32>>,
    power: Option<Graded<u32>>,
    monsters: Option<Graded<u32>>,
    close: Option<Graded<u32>>,
    distance: Option<Graded<i32>>,
    range: Option<Graded<i32>>,
    percent: Option<Graded<u32>>,
    secs: Option<Graded<u32>>,
    times: Option<Graded<u32>>,
    cooldown: Option<Graded<f64>>,
    intone: Option<Graded<f64>>,
    trace: Option<Graded<[f32; 2]>>,
    trace_delay: Option<Graded<f64>>,
    target_delay: Option<Graded<f64>>,
    wound_delay: Option<Graded<f64>>,
    lead: Option<Graded<f64>>,
}

impl RawSkill {
    fn into_skill(self, key: &str, words: &Words) -> Result<Skill, String> {
        let n = self.levels;
        let fits = [
            &self.mana,
            &self.power,
            &self.monsters,
            &self.close,
            &self.percent,
            &self.secs,
            &self.times,
        ]
        .iter()
        .all(|g| Graded::fits(g, n))
            && [&self.distance, &self.range]
                .iter()
                .all(|g| Graded::fits(g, n))
            && [
                &self.cooldown,
                &self.intone,
                &self.trace_delay,
                &self.target_delay,
                &self.wound_delay,
                &self.lead,
            ]
            .iter()
            .all(|g| Graded::fits(g, n))
            && Graded::fits(&self.trace, n);
        if n == 0 || !fits {
            return Err(format!(
                "skills.toml: {key} has a number for other than its {n} levels"
            ));
        }
        let ranks = (0..n)
            .map(|l| Rank {
                mana: Graded::at(&self.mana, l),
                power: Graded::at(&self.power, l),
                on_monsters: self.monsters.as_ref().map(|g| g.of(l)),
                close_share: Graded::at(&self.close, l),
                distance: Graded::at(&self.distance, l),
                range: Graded::at(&self.range, l),
                percent: Graded::at(&self.percent, l),
                step_secs: Graded::at(&self.secs, l),
                times: Graded::at(&self.times, l),
                cooldown: Graded::at(&self.cooldown, l),
                intone: Graded::at(&self.intone, l),
                trace: self
                    .trace
                    .as_ref()
                    .map(|g| g.of(l))
                    .filter(|&[v, a]| v != 0.0 || a != 0.0)
                    .map(|[v, a]| (v, a)),
                trace_delay: Graded::at(&self.trace_delay, l),
                target_delay: Graded::at(&self.target_delay, l),
                wound_delay: Graded::at(&self.wound_delay, l),
                lead: Graded::at(&self.lead, l),
            })
            .collect();
        Ok(Skill {
            kind: self.kind,
            name: words.get(&format!("{key}.name"))?,
            about: words.get(&format!("{key}.about"))?,
            sort: self.sort,
            target: self.target,
            weapon: self.weapon,
            represent: self.represent,
            key: self.key.map(|k| k as usize),
            art_after: self.art_after,
            market: self.market,
            shake: self.shake,
            ranks,
        })
    }
}

/// A class: its name and ranks.
#[derive(Debug)]
pub struct Class {
    pub key: String,
    pub name: String,
    professions: Vec<Profession>,
    /// The types of what its new heroes wear.
    pub starter: Vec<u32>,
}

#[derive(Deserialize)]
struct RawClass {
    starter: Vec<String>,
    #[serde(flatten)]
    professions: BTreeMap<String, u8>,
}

/// A rank of a class: the number a hero's profession is, and its name.
#[derive(Debug)]
pub struct Profession {
    pub key: String,
    pub id: u8,
    pub name: String,
}

/// What promotions ask and give; see `promotions.toml`.
pub struct Promotions {
    pub points: u32,
    /// What each rank past the first asks, in order.
    pub ranks: Vec<Promotion>,
}

#[derive(Clone, Copy)]
pub struct Promotion {
    pub level: u32,
    /// The type of the item it takes.
    pub item: Option<u32>,
}

impl Class {
    pub fn professions(&self) -> impl Iterator<Item = &Profession> {
        self.professions.iter()
    }
}

/// A subclass; see `subclasses.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subclass {
    pub key: String,
    #[serde(skip)]
    pub name: String,
    pub gift: Gift,
    /// With `{gift}` where the number goes.
    #[serde(skip)]
    pub about: String,
    /// The NPC that takes it on.
    pub master: String,
    /// Its gift at each level, from 1.
    pub gifts: Vec<u32>,
    /// The study points to join, then from each level to the next.
    pub study: Vec<u64>,
    #[serde(default)]
    pub dances: Vec<Dance>,
}

/// A bonus a subclass or a tree node gives; see `tree.toml`. `Attack` is to physical and magic
/// attack both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gift {
    MaxLife,
    LifePercent,
    MaxMana,
    ManaPercent,
    Attack,
    PhysicalAttack,
    PhysicalAttackPercent,
    MagicAttack,
    MagicAttackPercent,
    Defense,
    DefensePercent,
    MagicDefense,
    MagicDefensePercent,
    Dodge,
    Accuracy,
    CriticalStrike,
    SkillCriticalStrike,
    Immunity,
    Penetration,
    /// % of its target's defense a blow goes through; against a monster, that much more damage.
    Breakthrough,
    Detoxication,
    Block,
    LifeLeech,
    DamageReduction,
    MagicDamageReduction,
    /// % more than half again on a critical strike.
    CriticalDamage,
    /// % of a blow's damage dealt again over a few seconds (hooks, scythes).
    Bleed,
    /// % faster blows (daggers, throwing knives).
    AttackSpeed,
    /// Chance a blow stuns for a moment (clubs, hammers).
    /// Chance to strike back at a melee attacker (swords, poleaxes).
    Counter,
    /// % more damage on a foe below a third of its life (rapiers, katanas).
    Execute,
    /// % faster walking, running and charging.
    MoveSpeed,
    /// % more life a heal gives (water taoists, monks).
    HealingPower,
    /// Life and mana won back every 5 seconds.
    LifeRegen,
    ManaRegen,
    /// % of damage dealt won back as mana.
    ManaLeech,
    /// % of a melee blow's damage sent back at its striker (shields).
    Thorns,
    /// % more poison damage.
    PoisonPower,
    /// Cells more range for a blow or a shot.
    Range,
    /// % shorter skill cooldowns.
    CooldownReduction,
    /// % longer buffs cast, but XP skills.
    BuffDuration,
    /// Chance a blow slows its target for a while (whips).
    Slow,
    /// % of life, mana, defense and healing power that is attack too.
    LifeToAttack,
    ManaToMagic,
    DefenseToAttack,
    HealingToMagic,
    /// % more damage: all of it with no life left, half with half, on a foe at full life, in no
    /// team, and with `WEALTH` silver carried.
    Berserk,
    Ambush,
    LoneWolf,
    Wealth,
    /// A hit does from this much % less to half as much again more.
    Gamble,
    /// Chance a blow lands twice.
    DoubleStrike,
    /// % of a blow that those beside its target take.
    Cleave,
    /// Chance a hit sends lightning on to another foe.
    ChainLightning,
    /// % of its life that a slain foe's burst does to those near.
    SoulBurst,
    /// % of life and mana won back by a kill.
    LifeOnKill,
    ManaOnKill,
    /// % of life left by a killing blow, once in a while.
    LastBreath,
    /// % of damage that mana takes.
    ManaShield,
    /// % less damage below a third of its life.
    Cornered,
    PotionPower,
    /// % of life and mana won back every 5 seconds while sitting.
    Rest,
    /// % more likely drops.
    Fortune,
    /// Chance a blow poisons.
    Venom,
    /// % of a heal past full life that becomes a shield.
    Overflow,
}

impl Gift {
    /// How many there are.
    pub const COUNT: usize = Self::Overflow as usize + 1;

    /// Its name, as the character window says it.
    pub fn label(self) -> &'static str {
        use Gift::*;
        text(match self {
            MaxLife | LifePercent => "stat_hp",
            MaxMana | ManaPercent => "stat_mp",
            Attack | PhysicalAttack | PhysicalAttackPercent => "stat_attack",
            MagicAttack | MagicAttackPercent => "stat_magic_attack",
            Defense | DefensePercent => "stat_defense",
            MagicDefense | MagicDefensePercent => "stat_magic_defense",
            Dodge => "stat_dodge",
            Accuracy => "stat_accuracy",
            CriticalStrike => "stat_critical",
            SkillCriticalStrike => "stat_magic_critical",
            Immunity => "stat_immunity",
            Penetration => "stat_penetration",
            Breakthrough => "stat_breakthrough",
            Detoxication => "stat_detoxication",
            Block => "stat_block",
            LifeLeech => "stat_life_leech",
            DamageReduction => "stat_damage_reduction",
            MagicDamageReduction => "stat_magic_damage_reduction",
            CriticalDamage => "stat_critical_damage",
            Bleed => "stat_bleed",
            AttackSpeed => "stat_attack_speed",
            Counter => "stat_counter",
            Execute => "stat_execute",
            MoveSpeed => "stat_move_speed",
            HealingPower => "stat_healing_power",
            LifeRegen => "stat_life_regen",
            ManaRegen => "stat_mana_regen",
            ManaLeech => "stat_mana_leech",
            Thorns => "stat_thorns",
            PoisonPower => "stat_poison_power",
            Range => "stat_range",
            CooldownReduction => "stat_cooldown_reduction",
            BuffDuration => "stat_buff_duration",
            Slow => "stat_slow",
            LifeToAttack => "stat_life_to_attack",
            ManaToMagic => "stat_mana_to_magic",
            DefenseToAttack => "stat_defense_to_attack",
            HealingToMagic => "stat_healing_to_magic",
            Berserk => "stat_berserk",
            Ambush => "stat_ambush",
            LoneWolf => "stat_lone_wolf",
            Wealth => "stat_wealth",
            Gamble => "stat_gamble",
            DoubleStrike => "stat_double_strike",
            Cleave => "stat_cleave",
            ChainLightning => "stat_chain_lightning",
            SoulBurst => "stat_soul_burst",
            LifeOnKill => "stat_life_on_kill",
            ManaOnKill => "stat_mana_on_kill",
            LastBreath => "stat_last_breath",
            ManaShield => "stat_mana_shield",
            Cornered => "stat_cornered",
            PotionPower => "stat_potion_power",
            Rest => "stat_rest",
            Fortune => "stat_fortune",
            Venom => "stat_venom",
            Overflow => "stat_overflow",
        })
    }

    /// Whether it counts in percent.
    pub fn percent(self) -> bool {
        use Gift::*;
        !matches!(
            self,
            MaxLife
                | MaxMana
                | Attack
                | PhysicalAttack
                | MagicAttack
                | Defense
                | MagicDefense
                | Dodge
                | LifeRegen
                | ManaRegen
                | Range
        )
    }

    /// `+12 HP`, `-2.5% Defense`, of an amount in tenths.
    pub fn line(self, amount: i32) -> String {
        let sign = if amount < 0 { '-' } else { '+' };
        let n = tenths(amount.unsigned_abs() as f32 / 10.0);
        let n = if self.percent() { percent(n) } else { n };
        format!("{sign}{n} {}", self.label())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dance {
    pub key: String,
    #[serde(skip)]
    pub name: String,
    pub action: u32,
    pub level: u8,
}

/// A subclass's top level.
pub const SUBCLASS_TOP: u8 = 9;

impl Subclass {
    /// Its gift at `level`, from 1.
    pub fn gift_at(&self, level: u8) -> u32 {
        level
            .checked_sub(1)
            .and_then(|i| self.gifts.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }

    /// Its `about` at `level`.
    pub fn about_at(&self, level: u8) -> String {
        self.about
            .replace("{gift}", &number(self.gift_at(level)))
            .replace("{level}", &level.to_string())
    }

    /// The study points from `level` to the next, from 0 to join; none at the top.
    pub fn study_from(&self, level: u8) -> Option<u64> {
        self.study.get(usize::from(level)).copied()
    }
}

/// The passive tree; see `tree.toml`. Nodes are by their place in `nodes`.
#[derive(Debug)]
pub struct Tree {
    /// The points of level 1.
    pub first: u32,
    pub nodes: Vec<Node>,
    by_key: HashMap<String, usize>,
}

#[derive(Debug)]
pub struct Node {
    pub key: String,
    pub at: [f32; 2],
    /// The nodes it joins, both ways.
    pub links: Vec<usize>,
    pub kind: NodeKind,
    /// Its own name, its skill's or its class's; none for a plain passive.
    pub name: String,
    pub ranks: u8,
    /// A rank's bonuses, in tenths.
    pub give: Vec<(Gift, i32)>,
    /// Item kinds one of which must be held for it to give.
    pub weapons: Vec<String>,
    /// Whether its other links open only at its last rank.
    pub gate: bool,
    /// The profession it is for, as an item's (`Data::meets`): its class's first, or the first of
    /// a taoist's path. 0 is anyone's.
    pub owner: u8,
    /// The professions that have left it behind, likewise.
    pub until: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    /// A class's start, by its key.
    Start(String),
    /// A skill, by its magic type.
    Skill(u32),
    Plain,
    Notable,
    Keystone,
    /// A passive for held weapons.
    Mastery,
}

impl Tree {
    pub fn index(&self, key: &str) -> Option<usize> {
        self.by_key.get(key).copied()
    }

    /// Where a class starts.
    pub fn start(&self, class: &str) -> usize {
        self.nodes
            .iter()
            .position(|n| matches!(&n.kind, NodeKind::Start(key) if key == class))
            .expect("every class has a start")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNode {
    class: Option<String>,
    skill: Option<String>,
    #[serde(rename = "for")]
    owner: Option<String>,
    #[serde(default)]
    until: Vec<String>,
    kind: Option<String>,
    weapons: Option<Vec<String>>,
    ranks: Option<u8>,
    #[serde(default)]
    gate: bool,
    #[serde(default)]
    give: BTreeMap<Gift, f32>,
    at: [f32; 2],
    #[serde(default)]
    links: Vec<String>,
}

fn load_tree(
    lang: Lang,
    skills: &HashMap<String, Skill>,
    classes: &[Class],
    items: &HashMap<u32, Item>,
) -> Result<Tree, String> {
    #[derive(Deserialize)]
    struct RawTree {
        first: u32,
        #[serde(flatten)]
        nodes: BTreeMap<String, RawNode>,
    }
    let raw: RawTree = parse("tree.toml")?;
    let words = Words::load(lang, "tree.toml")?;
    let by_key: HashMap<String, usize> = raw
        .nodes
        .keys()
        .enumerate()
        .map(|(i, k)| (k.clone(), i))
        .collect();
    let mut nodes = Vec::new();
    let mut taught = HashMap::new();
    for (key, n) in &raw.nodes {
        let file = format!("tree.toml [{key}]");
        let what = [n.class.is_some(), n.skill.is_some(), !n.give.is_empty()];
        if what.iter().filter(|&&w| w).count() != 1 {
            return Err(format!("{file}: one of `class`, `skill` or `give`"));
        }
        let (kind, name, ranks) = if let Some(class) = &n.class {
            let class = classes
                .iter()
                .find(|c| &c.key == class)
                .ok_or_else(|| format!("{file}: no class {class}"))?;
            (NodeKind::Start(class.key.clone()), class.name.clone(), 1)
        } else if let Some(skill) = &n.skill {
            let s = skills
                .get(skill)
                .ok_or_else(|| format!("{file}: no skill {skill}"))?;
            if let Some(other) = taught.insert(skill.clone(), key.clone()) {
                return Err(format!("{file}: {other} teaches {skill} too"));
            }
            (NodeKind::Skill(s.kind), s.name.clone(), s.ranks.len() as u8)
        } else {
            let kind = match (n.kind.as_deref(), &n.weapons) {
                (None, None) => NodeKind::Plain,
                (None, Some(_)) => NodeKind::Mastery,
                (Some("notable"), None) => NodeKind::Notable,
                (Some("keystone"), None) => NodeKind::Keystone,
                _ => {
                    return Err(format!(
                        "{file}: `kind` is notable or keystone, without `weapons`"
                    ));
                }
            };
            let name = match kind {
                NodeKind::Plain => String::new(),
                _ => words.get(key)?,
            };
            (kind, name, n.ranks.unwrap_or(1))
        };
        if ranks == 0
            || (n.ranks.is_some() && matches!(kind, NodeKind::Start(_) | NodeKind::Skill(_)))
        {
            return Err(format!("{file}: `ranks` is for passives, 1 or more"));
        }
        let profession = |key: &String| {
            (classes.iter().flat_map(Class::professions))
                .find(|p| &p.key == key)
                .map(|p| p.id)
                .ok_or_else(|| format!("{file}: no profession {key}"))
        };
        let until = n.until.iter().map(profession).collect::<Result<_, _>>()?;
        let owner = match &n.owner {
            Some(owner) => profession(owner)?,
            None if n.skill.is_some() => {
                return Err(format!("{file}: whose skill is it? (`for`)"));
            }
            None => 0,
        };
        if n.gate && ranks < 2 {
            return Err(format!("{file}: a `gate` has 2 `ranks` or more"));
        }
        for w in n.weapons.iter().flatten() {
            if !items.values().any(|i| &i.kind_key == w) {
                return Err(format!("{file}: no item kind {w}"));
            }
        }
        let mut links = Vec::new();
        for l in &n.links {
            links.push(
                *by_key
                    .get(l)
                    .ok_or_else(|| format!("{file}: no node {l}"))?,
            );
        }
        nodes.push(Node {
            key: key.clone(),
            at: n.at,
            links,
            kind,
            name,
            ranks,
            give: (n.give.iter())
                .map(|(&g, &v)| (g, (v * 10.0).round() as i32))
                .collect(),
            weapons: n.weapons.clone().unwrap_or_default(),
            gate: n.gate,
            owner,
            until,
        });
    }
    for i in 0..nodes.len() {
        for j in nodes[i].links.clone() {
            if j == i {
                return Err(format!("tree.toml [{}]: links itself", nodes[i].key));
            }
            if !nodes[j].links.contains(&i) {
                nodes[j].links.push(i);
            }
        }
    }
    for class in classes {
        let starts = nodes
            .iter()
            .filter(|n| matches!(&n.kind, NodeKind::Start(key) if key == &class.key))
            .count();
        if starts != 1 {
            return Err(format!("tree.toml: {} starts {starts} times", class.key));
        }
    }
    Ok(Tree {
        first: raw.first,
        nodes,
        by_key,
    })
}

/// The numbers a skill's `about` may name.
const SKILL_FIELDS: [&str; 12] = [
    "monsters", "mana", "power", "share", "bonus", "close", "distance", "range", "percent", "secs",
    "times", "cool",
];

pub struct Data {
    maps: Vec<Map>,
    by_key: HashMap<String, MapId>,
    pub monsters: HashMap<String, Monster>,
    pub spawns: Vec<Spawn>,
    /// The first floor first.
    pub tower: Vec<tower::Floor>,
    pub npcs: Vec<Npc>,
    /// Every item key, a grade's (`_v2`, `_refined`, …) too, to its number.
    pub items: HashMap<String, u32>,
    item_types: HashMap<u32, Item>,
    /// What a kind's normal item has at level 1, as `gear.toml` says.
    pub gear: HashMap<String, GearKind>,
    pub skills: HashMap<String, Skill>,
    skill_by_kind: HashMap<u32, String>,
    classes: Vec<Class>,
    /// In the order the subclass window shows them.
    pub subclasses: Vec<Subclass>,
    pub promotions: Promotions,
    pub tree: Tree,
    text: HashMap<String, String>,
}

/// The data in the language set, read the first time it's asked for.
pub fn get() -> &'static Data {
    of(lang())
}

/// Game data for one language, independent of the process-wide selection.
pub fn of(lang: Lang) -> &'static Data {
    static DATA: [OnceLock<Data>; 2] = [OnceLock::new(), OnceLock::new()];
    DATA[lang as usize].get_or_init(|| load(lang).unwrap_or_else(|e| panic!("data/{e}")))
}

/// A line of `text.toml`; every key the code says is checked by a test.
pub fn text(key: &str) -> &'static str {
    try_text(key).unwrap_or_else(|| panic!("no {key} in data/lang/en/text.toml"))
}

/// A line of `text.toml`, for a key that comes from elsewhere (the server).
pub fn try_text(key: &str) -> Option<&'static str> {
    get().text.get(key).map(String::as_str)
}

/// A number as the language writes it, from anything that prints as one: `12,500`, `1.5`.
pub fn number(n: impl std::fmt::Display) -> String {
    number_in(lang(), n)
}

fn number_in(lang: Lang, n: impl std::fmt::Display) -> String {
    let (group, point) = match lang {
        Lang::En => (',', '.'),
        Lang::Tr => ('.', ','),
    };
    let s = n.to_string();
    let (int, frac) = s.split_once('.').unwrap_or((&s, ""));
    let (sign, digits) = int.split_at(usize::from(int.starts_with('-')));
    let mut out = sign.to_owned();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    if !frac.is_empty() {
        out.push(point);
        out.push_str(frac);
    }
    out
}

/// `n` to a tenth, if it has one.
pub fn tenths(n: f32) -> String {
    let tenths = (n * 10.0).round() as i64;
    match tenths % 10 {
        0 => number(tenths / 10),
        rest => number(format!("{}.{}", tenths / 10, rest.abs())),
    }
}

/// A percentage as the language writes it: `12.5%`, or in Turkish `%12,5`.
pub fn percent(n: impl std::fmt::Display) -> String {
    percent_in(lang(), n)
}

fn percent_in(lang: Lang, n: impl std::fmt::Display) -> String {
    let n = number_in(lang, n);
    match lang {
        Lang::En => format!("{n}%"),
        Lang::Tr => format!("%{n}"),
    }
}

impl Monster {
    /// How far from its packs a way to its ground ends: past the 24 cells a messenger sees and
    /// the 4 more it hears a jump from, or near those that let heroes be or flee.
    pub fn rim(&self) -> i32 {
        if self.thief || matches!(self.temper, Temper::Meek | Temper::Wary) {
            12
        } else {
            30
        }
    }
}

impl Data {
    /// Where a new hero starts.
    pub fn birthplace(&self) -> Place {
        let born = self.maps.iter().find_map(|m| m.born);
        born.unwrap_or_else(|| self.home())
    }

    /// Twin City's revive point: where fallback revives land, and scrolls go.
    pub fn home(&self) -> Place {
        let tc = *self
            .by_key
            .get("twin_city")
            .expect("maps.toml: no twin_city");
        self.maps[tc.0 as usize]
            .revive
            .expect("maps.toml: twin_city needs a revive point")
    }

    pub fn map(&self, id: MapId) -> &Map {
        &self.maps[id.0 as usize]
    }

    /// The item that is number `id`.
    pub fn item(&self, id: u32) -> Option<&Item> {
        self.item_types.get(&id)
    }

    pub fn all_items(&self) -> impl Iterator<Item = &Item> {
        self.item_types.values()
    }

    /// Whether a hero of `profession` may use what `needs` (an item's profession): that rank
    /// or higher of its branch (a taoist's element), or of its whole class when it needs the
    /// class's first profession.
    pub fn meets(&self, profession: u8, needs: u8) -> bool {
        if needs == 0 {
            return true;
        }
        let class = self.class(needs);
        let first = class.professions().map(|p| p.id).min() == Some(needs);
        let branch =
            profession / 10 == needs / 10 || (first && self.class(profession).key == class.key);
        branch && profession % 10 >= needs % 10
    }

    /// The skill that is the client's magic `kind`.
    pub fn skill_of(&self, kind: u32) -> Option<&Skill> {
        self.skill_by_kind.get(&kind).map(|key| &self.skills[key])
    }

    /// The class of a profession, by its tens; any other is a taoist.
    pub fn class(&self, profession: u8) -> &Class {
        let tens = |c: &&Class| c.professions().any(|p| p.id / 10 == profession / 10);
        self.classes
            .iter()
            .find(tens)
            .unwrap_or_else(|| self.classes.iter().find(|c| c.key == "taoist").unwrap())
    }

    /// The plain monsters of `map`, weakest first.
    pub fn quarry(&self, map: MapId) -> Vec<&Monster> {
        let mut kinds: Vec<&Monster> = Vec::new();
        for spawn in self.spawns.iter().filter(|s| s.map == map) {
            let m = &self.monsters[&spawn.monster];
            let plain =
                !(m.guard || m.passive || m.boss || m.thief || m.messenger || m.king.is_some());
            if plain && !kinds.iter().any(|k| k.key == m.key) {
                kinds.push(m);
            }
        }
        kinds.sort_by_key(|m| m.level);
        // An elite is a level above its kind and lives among it.
        let levels: Vec<u32> = kinds.iter().map(|m| m.level).collect();
        kinds.retain(|m| !levels.contains(&(m.level - 1)));
        kinds
    }

    /// The plain monsters of every map, the lowest first.
    pub fn hunts(&self) -> Vec<(MapId, &Monster)> {
        let mut kinds: Vec<_> = (self.maps())
            .flat_map(|(map, _)| self.quarry(map).into_iter().map(move |m| (map, m)))
            .collect();
        kinds.sort_by_key(|(_, m)| m.level);
        kinds
    }

    /// The level of the highest plain monsters.
    pub fn top_ground(&self) -> u32 {
        let kinds = self.spawns.iter().map(|s| &self.monsters[&s.monster]);
        let plain = kinds.filter(|m| !(m.guard || m.passive || m.boss));
        plain.map(|m| m.level).max().unwrap_or(0)
    }

    /// Where to go on `map` to hunt `monster`: its packs, or those of its first camp.
    pub fn ground(&self, map: MapId, monster: &str) -> Vec<&Spawn> {
        let packs = self.spawns.iter();
        let mut packs: Vec<_> = packs
            .filter(|s| s.map == map && s.monster == monster)
            .collect();
        let first = packs.first().and_then(|s| s.camp.clone());
        packs.retain(|s| first.is_none() || s.camp == first);
        packs
    }

    pub fn npc(&self, key: &str) -> Option<&Npc> {
        self.npcs.iter().find(|n| n.key == key)
    }

    /// The name of the class `key`.
    pub fn class_name(&self, key: &str) -> &str {
        self.classes
            .iter()
            .find(|c| c.key == key)
            .map_or("", |c| &c.name)
    }

    pub fn professions(&self) -> impl Iterator<Item = &Profession> {
        self.classes.iter().flat_map(Class::professions)
    }

    pub fn profession(&self, id: u8) -> Option<&Profession> {
        self.professions().find(|p| p.id == id)
    }

    /// A profession by its key or name, in any case and with or without spaces or underscores
    /// ("InternTrojan" is `intern_trojan`).
    pub fn profession_named(&self, name: &str) -> Option<&Profession> {
        let squash = |s: &str| {
            s.chars()
                .filter(|c| !matches!(c, ' ' | '_'))
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let name = squash(name);
        self.professions()
            .find(|p| squash(&p.key) == name || squash(&p.name) == name)
    }

    pub fn subclass(&self, key: &str) -> Option<&Subclass> {
        self.subclasses.iter().find(|s| s.key == key)
    }

    pub fn maps(&self) -> impl Iterator<Item = (MapId, &Map)> {
        self.maps
            .iter()
            .enumerate()
            .map(|(i, m)| (MapId(i as u16, 0), m))
    }
}

impl MapId {
    pub fn get(self) -> &'static Map {
        get().map(self)
    }

    pub fn key(self) -> &'static str {
        &self.get().key
    }

    /// Hero `id`'s own copy of it.
    pub fn copy_for(self, id: u32) -> Self {
        Self(self.0, id)
    }

    /// Whose copy it is.
    pub fn copy_of(self) -> Option<u32> {
        (self.1 != 0).then_some(self.1)
    }

    pub fn original(self) -> Self {
        Self(self.0, 0)
    }

    pub fn by_key(key: &str) -> Option<Self> {
        get().by_key.get(key).copied()
    }
}

impl fmt::Debug for MapId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl fmt::Display for MapId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

impl std::str::FromStr for MapId {
    type Err = String;

    fn from_str(key: &str) -> Result<Self, String> {
        Self::by_key(key.trim()).ok_or_else(|| format!("no map {key}"))
    }
}

impl Serialize for MapId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.key())
    }
}

impl<'de> Deserialize<'de> for MapId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let key = String::deserialize(d)?;
        Self::by_key(&key).ok_or_else(|| D::Error::custom(format!("no map {key}")))
    }
}

// What the files say, before their names are looked up.

#[derive(Deserialize)]
struct RawMaps {
    #[serde(flatten)]
    maps: BTreeMap<String, RawMap>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMap {
    art: String,
    #[serde(default)]
    peaceful: bool,
    #[serde(default)]
    clouds: bool,
    sandstorm: Option<Sandstorm>,
    #[serde(default)]
    leaves: bool,
    #[serde(default)]
    feathers: bool,
    #[serde(default)]
    dragon: bool,
    #[serde(default)]
    gates: Vec<[Cell; 2]>,
    #[serde(default)]
    chasm: bool,
    #[serde(default)]
    music: Vec<MusicRegion>,
    #[serde(default)]
    titles: Vec<TitleRegion>,
    revive: Option<RawPlace>,
    born: Option<RawPlace>,
    #[serde(default)]
    exits: Vec<RawExit>,
    #[serde(default)]
    blocked: Vec<Cell>,
    #[serde(default)]
    open: Vec<Cell>,
    air: Option<Air>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlace {
    map: Option<String>,
    at: Cell,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawExit {
    at: Cell,
    to: String,
    land: Cell,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMonster {
    look: u32,
    #[serde(default)]
    npc: bool,
    level: u32,
    life: u32,
    #[serde(default)]
    boss: bool,
    #[serde(default)]
    passive: bool,
    #[serde(default)]
    guard: bool,
    #[serde(default)]
    purse: bool,
    #[serde(default)]
    thief: bool,
    #[serde(default)]
    steed: bool,
    #[serde(default)]
    messenger: bool,
    king: Option<String>,
    size: u32,
    attack: (u32, u32),
    #[serde(default)]
    defense: u32,
    reach: i32,
    sight: i32,
    #[serde(default)]
    temper: Temper,
    #[serde(default)]
    exp: u32,
    #[serde(default)]
    blows: Vec<Blow>,
    #[serde(default)]
    drops: BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpawn {
    monster: String,
    at: Cell,
    spread: i32,
    amount: u32,
    respawn: u32,
    #[serde(default)]
    dir: u8,
    camp: Option<String>,
    #[serde(default)]
    walled_from: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNpc {
    look: u32,
    map: String,
    at: Cell,
    dir: u8,
    sells: Option<String>,
    #[serde(default)]
    bank: bool,
    #[serde(default)]
    beautician: bool,
    #[serde(default)]
    barber: bool,
    #[serde(default)]
    matchmaker: bool,
    #[serde(default)]
    love_stone: bool,
    #[serde(default)]
    blesses: bool,
    #[serde(default)]
    breeds: bool,
    #[serde(default)]
    saddles: bool,
    #[serde(default)]
    horses: bool,
    #[serde(default)]
    jars: bool,
    #[serde(default)]
    tower: bool,
    #[serde(default)]
    forges: bool,
    #[serde(default)]
    forgets: bool,
    #[serde(default)]
    looks: bool,
    booth: Option<u32>,
    promotes: Option<String>,
    face: Option<u16>,
    #[serde(default)]
    fare: u32,
    pk_below: Option<u32>,
    #[serde(default)]
    text: Vec<String>,
    #[serde(default)]
    destinations: Vec<RawDestination>,
    leave: Option<String>,
    honors: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDestination {
    text: String,
    map: String,
    at: Cell,
}

fn parse<T: serde::de::DeserializeOwned>(name: &str) -> Result<T, String> {
    let (_, text) = FILES
        .iter()
        .find(|(file, _)| *file == name)
        .expect("a data file");
    toml::from_str(text).map_err(|e| format!("{name}: {e}"))
}

/// Whether every area runs from its least corner to its greatest.
fn in_order(areas: &[[Cell; 2]]) -> bool {
    let mut areas = areas.iter();
    areas.all(|[[x, y], [right, bottom]]| x <= right && y <= bottom)
}

impl RawMap {
    fn cells(&self, key: &str) -> Result<BTreeMap<Cell, bool>, String> {
        let mut cells = BTreeMap::new();
        for (list, blocked) in [(&self.blocked, true), (&self.open, false)] {
            for &at in list {
                if cells.insert(at, blocked).is_some() {
                    return Err(format!("maps.toml: duplicate cell {at:?} in {key}"));
                }
            }
        }
        Ok(cells)
    }
}

pub fn map_cells(text: &str) -> Result<HashMap<MapId, BTreeMap<Cell, bool>>, String> {
    let raw: RawMaps = toml::from_str(text).map_err(|e| e.to_string())?;
    raw.maps
        .into_iter()
        .map(|(key, m)| {
            let id = MapId::by_key(&key).ok_or_else(|| format!("unknown map {key}"))?;
            Ok((id, m.cells(&key)?))
        })
        .collect()
}

fn load(lang: Lang) -> Result<Data, String> {
    let mut raw: RawMaps = parse("maps.toml")?;
    for (key, art, music) in tower::maps()? {
        let map = format!(
            "art = '{art}'\ntitles = [{{ place = 'seal_tower' }}]\n\
             music = [{{ tracks = [{{ track = '{music}', duration = 83 }}], delay = 5 }}]"
        );
        let map = toml::from_str(&map).map_err(|e| format!("{key}: {e}"))?;
        raw.maps.insert(key, map);
    }
    let by_key: HashMap<String, MapId> = raw
        .maps
        .keys()
        .enumerate()
        .map(|(i, k)| (k.clone(), MapId(i as u16, 0)))
        .collect();
    let map = |file: &str, key: &str| {
        by_key
            .get(key)
            .copied()
            .ok_or_else(|| format!("{file}: no map {key}"))
    };
    let words = Words::load(lang, "maps.toml")?;
    let mut maps = Vec::new();
    for (key, m) in &raw.maps {
        let place = |p: &Option<RawPlace>| {
            let place = |p: &RawPlace| {
                Ok::<_, String>(Place {
                    map: map("maps.toml", p.map.as_deref().unwrap_or(key))?,
                    at: p.at,
                })
            };
            p.as_ref().map(place).transpose()
        };
        for (i, region) in m.music.iter().enumerate() {
            let at = format!("maps.toml: {key}.music region {}", i + 1);
            if region.areas.is_empty() && i + 1 != m.music.len() {
                return Err(format!("{at}: map-wide music must come last"));
            }
            if !in_order(&region.areas) {
                return Err(format!("{at}: reversed area corners"));
            }
            if region.tracks.is_empty() {
                return Err(format!("{at}: empty playlist"));
            }
            for song in region.intro.iter().chain(&region.tracks) {
                if song.duration == 0 || song.track.is_empty() || song.track.contains(['/', '\\']) {
                    return Err(format!("{at}: invalid track {:?}", song.track));
                }
            }
        }
        for (i, region) in m.titles.iter().enumerate() {
            let at = format!("maps.toml: {key}.titles region {}", i + 1);
            if region.place.is_empty() {
                return Err(format!("{at}: empty place"));
            }
            if !in_order(&region.areas) {
                return Err(format!("{at}: reversed area corners"));
            }
        }
        maps.push(Map {
            key: key.clone(),
            name: match key.starts_with(tower::KEY) {
                true => words.get("seal_tower")?,
                false => words.get(key)?,
            },
            art: m.art.clone(),
            peaceful: m.peaceful,
            clouds: m.clouds,
            sandstorm: m.sandstorm.clone(),
            leaves: m.leaves,
            feathers: m.feathers,
            dragon: m.dragon,
            gates: m.gates.clone(),
            chasm: m.chasm,
            music: m.music.clone(),
            titles: m.titles.clone(),
            cells: m.cells(key)?,
            air: m.air.clone(),
            revive: place(&m.revive)?,
            born: place(&m.born)?,
            exits: m
                .exits
                .iter()
                .map(|e| {
                    Ok(Exit {
                        at: e.at,
                        to: map("maps.toml", &e.to)?,
                        land: e.land,
                    })
                })
                .collect::<Result<_, String>>()?,
        });
    }
    let tc = map("maps.toml", "twin_city")?;
    if maps[tc.0 as usize].revive.is_none() {
        return Err("maps.toml: twin_city needs a revive point".into());
    }

    let raw: BTreeMap<String, RawSkill> = parse("skills.toml")?;
    let words = Words::load(lang, "skills.toml")?;
    let mut skills = HashMap::new();
    let mut skill_by_kind = HashMap::new();
    for (key, raw) in raw {
        let s = raw.into_skill(&key, &words)?;
        let mut rest = s.about.as_str();
        while let Some(open) = rest.find('{') {
            let field = rest[open + 1..].split('}').next().unwrap_or_default();
            if !SKILL_FIELDS.contains(&field) {
                return Err(format!("skills.toml: {key} names no field {field}"));
            }
            rest = &rest[open + 1..];
        }
        if let Some(other) = skill_by_kind.insert(s.kind, key.clone()) {
            return Err(format!(
                "skills.toml: {key} and {other} are both type {}",
                s.kind
            ));
        }
        skills.insert(key, s);
    }
    for (key, skill) in &skills {
        if let Some([start, drop, end]) = skill.shake
            && !(0.0 <= start && start < drop && drop < end)
        {
            return Err(format!("skills.toml: {key}'s shake times are out of order"));
        }
    }
    let raw: BTreeMap<String, RawClass> = parse("classes.toml")?;
    let words = Words::load(lang, "classes.toml")?;
    let mut classes = Vec::new();
    let mut starters = Vec::new();
    for (class, raw) in raw {
        starters.push(raw.starter);
        classes.push(Class {
            name: words.get(&format!("{class}.name"))?,
            starter: Vec::new(),
            professions: raw
                .professions
                .into_iter()
                .map(|(key, id)| {
                    let name = words.get(&format!("{class}.{key}"))?;
                    Ok(Profession { key, id, name })
                })
                .collect::<Result<_, String>>()?,
            key: class,
        });
    }
    if !classes.iter().any(|c| c.key == "taoist") {
        return Err("classes.toml: no taoist".into());
    }

    let text = Words::load(lang, "text.toml")?.lines;
    for title in maps.iter().flat_map(|m| &m.titles) {
        let key = format!("place_{}", title.place);
        if !text.contains_key(&key) {
            return Err(format!("text.toml: no {key}"));
        }
    }

    let (items, item_types, gear) = load_items(lang, map, &classes, &text)?;
    let item = |file: &str, key: &str| {
        items
            .get(key)
            .copied()
            .ok_or_else(|| format!("{file}: no item {key}"))
    };
    for (class, keys) in classes.iter_mut().zip(starters) {
        class.starter = keys
            .iter()
            .map(|key| item("classes.toml", key))
            .collect::<Result<_, _>>()?;
    }

    let raw: BTreeMap<String, RawMonster> = parse("monsters.toml")?;
    let words = Words::load(lang, "monsters.toml")?;
    let mut monsters = HashMap::new();
    for (key, m) in raw {
        let mut drops = Vec::new();
        for (name, rate) in m.drops {
            let (numerator, denominator) = drop_rate(&rate)
                .ok_or_else(|| format!("monsters.toml: {key}.drops.{name}: invalid rate {rate}"))?;
            drops.push(ItemDrop {
                item: item("monsters.toml", &name)?,
                numerator,
                denominator,
            });
        }
        if let Some(b) = (m.blows.iter()).find(|b| b.warn < LEAST_WARN_MS || b.every < b.warn) {
            return Err(format!(
                "monsters.toml: {key}: a blow shown {} ms, every {} ms: not under {LEAST_WARN_MS}, \
                 nor longer than from one to the next",
                b.warn, b.every
            ));
        }
        if m.exp == 0 && !m.passive && !m.guard && !m.thief {
            return Err(format!("monsters.toml: {key}: a kill gives no exp"));
        }
        if m.messenger && m.blows.is_empty() {
            return Err(format!("monsters.toml: {key}: a messenger without a blow"));
        }
        monsters.insert(
            key.clone(),
            Monster {
                name: words.get(&key)?,
                key,
                look: m.look,
                npc: m.npc,
                level: m.level,
                life: m.life.max(1),
                boss: m.boss,
                passive: m.passive,
                guard: m.guard,
                thief: m.thief,
                purse: m.purse,
                steed: m.steed,
                messenger: m.messenger,
                raised_by: None,
                ward: None,
                king: m.king,
                size: m.size,
                attack: m.attack,
                defense: m.defense,
                reach: m.reach,
                sight: m.sight,
                temper: m.temper,
                exp: m.exp,
                blows: m.blows,
                drops,
            },
        );
    }
    let tower = tower::load(&mut monsters, &words, map)?;
    let monster = |file: &str, key: &str| {
        monsters
            .contains_key(key)
            .then(|| key.to_string())
            .ok_or_else(|| format!("{file}: no monster {key}"))
    };
    for m in monsters.values() {
        if let Some(king) = &m.king {
            monster("monsters.toml", king)?;
        }
    }

    let raw: BTreeMap<String, Vec<RawSpawn>> = parse("spawns.toml")?;
    let mut spawns = Vec::new();
    for (m, list) in &raw {
        for s in list {
            let kind = monsters.get(&s.monster);
            if s.camp.is_some() && kind.is_some_and(|m| m.guard || m.passive) {
                return Err(format!(
                    "spawns.toml: {m}: {} is in a camp but doesn't fight",
                    s.monster
                ));
            }
            spawns.push(Spawn {
                monster: monster("spawns.toml", &s.monster)?,
                map: map("spawns.toml", m)?,
                at: s.at,
                spread: s.spread,
                amount: s.amount,
                respawn_secs: s.respawn,
                dir: s.dir,
                camp: s.camp.clone(),
                walled_from: s.walled_from.clone(),
            });
        }
    }
    let posts: Vec<Post> = (spawns.iter())
        .filter_map(|s| {
            Some(Post {
                map: s.map,
                camp: s.camp.as_deref()?,
                at: s.at,
                spread: s.spread,
                walled_from: &s.walled_from,
            })
        })
        .collect();
    camps_apart(&posts).map_err(|e| format!("spawns.toml: {e}"))?;

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RawPromotions {
        points: u32,
        ranks: Vec<RawPromotion>,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RawPromotion {
        level: u32,
        item: Option<String>,
    }
    let raw: RawPromotions = parse("promotions.toml")?;
    let promotions = Promotions {
        points: raw.points,
        ranks: raw
            .ranks
            .iter()
            .map(|r| {
                Ok(Promotion {
                    level: r.level,
                    item: r
                        .item
                        .as_ref()
                        .map(|i| item("promotions.toml", i))
                        .transpose()?,
                })
            })
            .collect::<Result<_, String>>()?,
    };

    let stocks: HashMap<String, Vec<String>> = parse("shops.toml")?;
    let raw: BTreeMap<String, RawNpc> = parse("npcs.toml")?;
    let words = Words::load(lang, "npcs.toml")?;
    let mut npcs = Vec::new();
    if let Some(free) = (stocks.values().flatten()).find(|&i| {
        let item = items.get(i).map(|id| &item_types[id]);
        item.is_some_and(|i| i.price == 0 && i.honor == 0)
    }) {
        return Err(format!("shops.toml: {free} has no price"));
    }
    let stock = |file: &str, name: &str| {
        let list = stocks
            .get(name)
            .ok_or_else(|| format!("{file}: no stock {name} in shops.toml"))?;
        let sold = list.iter().map(|i| item("shops.toml", i));
        sold.collect::<Result<Vec<_>, String>>()
    };
    for (key, n) in raw {
        let file = format!("npcs.toml [{key}]");
        if let Some(line) = (n.text.iter().chain(&n.leave))
            .chain(n.destinations.iter().map(|d| &d.text))
            .find(|&line| !text.contains_key(line))
        {
            return Err(format!("{file}: no {line} in lang/en/text.toml"));
        }
        let mut jobs = Vec::new();
        if n.blesses {
            jobs.push(Job::Blesses);
        }
        if n.breeds {
            jobs.push(Job::Breeds);
        }
        if let Some(class) = n.promotes {
            if !classes.iter().any(|c| c.key == class) {
                return Err(format!("{file}: no class {class} to promote"));
            }
            jobs.push(Job::Promotes(class));
        }
        if n.saddles {
            jobs.push(Job::Saddles);
        }
        if n.horses {
            jobs.push(Job::Horses);
        }
        if n.jars {
            jobs.push(Job::Jars);
        }
        if n.tower {
            jobs.push(Job::Tower);
        }
        if n.forges {
            jobs.push(Job::Forges);
        }
        if n.looks {
            let mut looks: Vec<_> = (item_types.values())
                .filter(|i| LOOKS.contains(&i.kind_key.as_str()) && i.tier > 0)
                .map(|i| i.id)
                .collect();
            looks.sort_unstable();
            jobs.push(Job::Looks(looks));
        }
        if n.forgets {
            jobs.push(Job::Forgets);
        }
        if n.bank {
            jobs.push(Job::Bank);
        }
        if n.beautician {
            jobs.push(Job::Beautician);
        }
        if n.barber {
            jobs.push(Job::Barber);
        }
        if n.matchmaker {
            jobs.push(Job::Marriage { divorce: false });
        }
        if n.love_stone {
            jobs.push(Job::Marriage { divorce: true });
        }
        jobs.extend(n.booth.map(Job::Booth));
        if let Some(name) = n.sells {
            if n.face.is_some() {
                return Err(format!("{file}: a shop has no `face`"));
            }
            jobs.push(Job::Sells(stock(&file, &name)?));
        }
        if !n.destinations.is_empty() {
            let to = n.destinations.into_iter().map(|d| {
                let map = map(&file, &d.map)?;
                Ok((d.text, Place { map, at: d.at }))
            });
            jobs.push(Job::Teleports(Teleporter {
                fare: n.fare,
                pk_below: n.pk_below,
                text: n.text,
                destinations: to.collect::<Result<_, String>>()?,
                leave: n
                    .leave
                    .ok_or_else(|| format!("{file}: a teleporter needs `leave`"))?,
                honors: match n.honors {
                    Some(name) => stock(&file, &name)?,
                    None => Vec::new(),
                },
            }));
        }
        if jobs.len() > 1 {
            return Err(format!("{file}: an NPC has one job"));
        }
        let name = if n.booth.is_some() {
            words.get(&key).unwrap_or_default()
        } else {
            words.get(&key)?
        };
        npcs.push(Npc {
            name,
            key,
            look: n.look,
            place: Place {
                map: map(&file, &n.map)?,
                at: n.at,
            },
            dir: n.dir % 8,
            face: n.face,
            job: jobs.pop(),
        });
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RawSubclasses {
        subclass: Vec<Subclass>,
    }
    let mut subclasses = parse::<RawSubclasses>("subclasses.toml")?.subclass;
    let words = Words::load(lang, "subclasses.toml")?;
    let top = usize::from(SUBCLASS_TOP);
    for s in &mut subclasses {
        s.name = words.get(&format!("{}.name", s.key))?;
        s.about = words.get(&format!("{}.about", s.key))?;
        for d in &mut s.dances {
            d.name = words.get(&format!("{}.{}", s.key, d.key))?;
        }
        let file = format!("subclasses.toml {}", s.key);
        if s.gifts.len() != top || s.study.len() != top {
            return Err(format!("{file}: {top} gifts, {top} study"));
        }
        if !npcs.iter().any(|n| n.key == s.master) {
            return Err(format!("{file}: no NPC {}", s.master));
        }
        if s.dances
            .iter()
            .any(|d| !(1..=SUBCLASS_TOP).contains(&d.level))
        {
            return Err(format!("{file}: a dance's level is 1 to {top}"));
        }
    }

    let tree = load_tree(lang, &skills, &classes, &item_types)?;

    Ok(Data {
        promotions,
        tree,
        maps,
        by_key,
        monsters,
        spawns,
        tower,
        npcs,
        items,
        item_types,
        gear,
        skills,
        skill_by_kind,
        classes,
        subclasses,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::{FILES, Lang, WORDS, Words, number_in, of, percent_in};

    /// Every language loads, and says nothing of things that aren't there.
    #[test]
    fn data_loads() {
        for lang in Lang::ALL {
            super::load(lang).unwrap();
        }
        for (file, _) in WORDS {
            let Some((_, things)) = FILES.iter().find(|(f, _)| *f == file) else {
                continue;
            };
            let things: toml::Table = things.parse().unwrap();
            let keys: Vec<&str> = match things.get("subclass").and_then(|s| s.as_array()) {
                Some(list) => list.iter().filter_map(|s| s["key"].as_str()).collect(),
                None => things.keys().map(String::as_str).collect(),
            };
            for line in Words::own(Lang::En, file).unwrap().keys() {
                let key = line.split('.').next().unwrap();
                assert!(keys.contains(&key), "lang/en/{file}: no such {line}");
            }
        }
        let data = of(Lang::En);
        assert!(data.maps().count() > 50);
        assert_eq!(data.home().map.key(), "twin_city");
    }

    #[test]
    fn drop_rates_preserve_fractions_and_percentages() {
        use super::drop_rate;
        assert_eq!(drop_rate("1/600"), Some((1, 600)));
        assert_eq!(drop_rate("15%"), Some((15, 100)));
        assert_eq!(drop_rate("100%"), Some((100, 100)));
        for bad in ["1/0", "0/0", "2/1", "101%", "-1%", "15", "1/2/3"] {
            assert_eq!(drop_rate(bad), None, "{bad}");
        }
    }

    #[test]
    fn numbers_read_as_the_language_writes_them() {
        let number = |n: &str| Lang::ALL.map(|lang| number_in(lang, n));
        assert_eq!(number("0"), ["0", "0"]);
        assert_eq!(number("999"), ["999", "999"]);
        assert_eq!(number("1000"), ["1,000", "1.000"]);
        assert_eq!(number("-1234567"), ["-1,234,567", "-1.234.567"]);
        assert_eq!(number("12345.678"), ["12,345.678", "12.345,678"]);
        let percent = Lang::ALL.map(|lang| percent_in(lang, 12.5));
        assert_eq!(percent, ["12.5%", "%12,5"]);
    }

    /// A translation has a blank for each of the English line's.
    #[test]
    fn translations_keep_the_blanks() {
        for (file, _) in WORDS {
            let english = Words::own(Lang::En, file).unwrap();
            for (key, line) in Words::own(Lang::Tr, file).unwrap() {
                let blanks = |s: &str| s.matches("%s").count();
                assert_eq!(
                    blanks(&line),
                    blanks(&english[&key]),
                    "lang/tr/{file}: {key}"
                );
            }
        }
    }

    fn rs_sources() -> Vec<(String, String)> {
        fn walk(dir: &std::path::Path, crate_name: &str, out: &mut Vec<(String, String)>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, crate_name, out);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && let Ok(code) = std::fs::read_to_string(&path)
                {
                    out.push((crate_name.to_string(), code));
                }
            }
        }
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut out = Vec::new();
        for dir in std::fs::read_dir(crates).unwrap().flatten() {
            let name = dir.file_name().to_string_lossy().into_owned();
            walk(&dir.path().join("src"), &name, &mut out);
        }
        out
    }

    /// Every line of text the code asks `data::text` for is there.
    #[test]
    fn every_text_the_code_says_is_there() {
        let data = of(Lang::En);
        let mut missing = Vec::new();
        for (crate_name, code) in rs_sources() {
            // Said directly, as a notice, or as the server's constant for one.
            let server = crate_name == "server";
            // The website's own lines are in `data/lang/*/web.toml`.
            if crate_name == "web" {
                continue;
            }
            let said = ["data::text(\"", "notice(\"", "Line::new(\"", ": &str = \""]
                .iter()
                .filter(|from| server || !from.starts_with(':'))
                .flat_map(|from| {
                    code.split(from)
                        .skip(1)
                        .map(|part| part.split('"').next().unwrap())
                });
            for key in said {
                if !data.text.contains_key(key) && !key.contains(['/', ' ', '.']) && !key.is_empty()
                {
                    missing.push(key.to_string());
                }
            }
        }
        assert!(
            missing.is_empty(),
            "not in data/lang/en/text.toml: {missing:?}"
        );
    }

    /// Gear grows with its level and quality, by `gear.toml`.
    #[test]
    fn gear_stats_follow_the_formula() {
        let data = of(Lang::En);
        let sword = |key: &str| &data.item_types[&data.items[key]];
        // Level 5: 27 * (100 + 4) / 100; level 45 super: 27 * (100 + 44) / 100 * 120%.
        // A sword strays 20% either side of its middle.
        assert_eq!(sword("van_sword").min_attack, 22.0);
        assert_eq!(sword("van_sword").max_attack, 33.0);
        let peace = sword("peace_sword_super");
        assert_eq!((peace.min_attack, peace.max_attack), (37.0, 56.0));
    }

    /// Every item key the code names is in `items.toml`.
    #[test]
    fn every_item_the_code_says_is_there() {
        let data = of(Lang::En);
        let mut missing = Vec::new();
        for (_, code) in rs_sources() {
            let mut named: Vec<&str> = code
                .split("items[\"")
                .skip(1)
                .map(|part| part.split('"').next().unwrap())
                .collect();
            // A key picked by a match, as world.rs does for silver on the ground.
            if let Some(at) = code.find("items[match") {
                let arms = code[at..].split("}]").next().unwrap();
                named.extend(
                    arms.split("=> \"")
                        .skip(1)
                        .map(|part| part.split('"').next().unwrap()),
                );
            }
            missing.extend(
                named
                    .into_iter()
                    .filter(|key| !data.items.contains_key(*key))
                    .map(String::from),
            );
        }
        assert!(missing.is_empty(), "not in data/items.toml: {missing:?}");
    }
}
