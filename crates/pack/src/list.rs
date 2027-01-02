//! Every file the game can need, found from `data/`, the client's own tables and the names the
//! code says, and what each is: the client's original, upscaled, or ours.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rules::hero::{FLOWER_SUITS, HAIR, Look};
use tq::Vfs;
use tq::dbc::{self, Part};

use crate::dds;

/// The crates whose code names art.
const CODE: [&str; 4] = ["client", "rules", "data", "tq"];
/// `NpcX.ini`'s 5001 is dressed by the code instead (`role.rs`).
const ARCHER_MASTER: [u32; 4] = [133_300, 113_300, 500_429, 899_080];
/// Path of Shadow's suit and hair (`rules::hero::shadow_look`), and the decoys (`online.rs`).
const SHADOW: [u32; 2] = [899_050, 119_357];
const DECOYS: [u32; 2] = [810, 812];
const HEROES: [u32; 6] = [1, 2, 3, 4, 98, 99];

/// Pictures still named that hold the client's painted words, which the game writes itself or has
/// painted again (`effect.rs`): what their paths start with.
const WORDED: [&str; 38] = [
    "c3/effect/cool/1.dds",
    "c3/effect/other/autorun/1.dds",
    "c3/effect/other/autorun_end/1.dds",
    "c3/effect/other/forceletter/1.dds",
    "c3/effect/other/forceletter/2.dds",
    "c3/effect/other/shieldblock/3.dds",
    "c3/effect/other/shieldblock/4.dds",
    "c3/effect/skill/poisonmiss/1.dds",
    "c3/effect/upequipwin/1.dds",
    "c3/effect/altar/",
    "c3/effect/desert/",
    "c3/effect/market/",
    "c3/effect/wonderland/",
    "data/interface/flower/kissback",
    "data/interface/openhole/cancelbtn",
    "data/interface/style01/action/missionbtn",
    "data/interface/style01/arena/arenabtn",
    "data/interface/style01/equipgod/pormptbtn",
    "data/interface/style01/fitwork/fitpro1bg",
    "data/interface/style01/fitwork/fitpro2bg",
    "data/interface/style01/log/log1bg",
    "data/interface/style01/log/log2bg",
    "data/main/chatbtn",
    "data/main/chatimg",
    "data/main/closebtn.",
    "data/main/closebtnclick",
    "data/main/dialognpcequip1bg",
    "data/main/dialognpcface",
    "data/main/dialogquery_role.",
    "data/main/dialogtrade",
    "data/main/goodbtn",
    "data/main/groupbtn",
    "data/main/organisebtn",
    "data/main/pkarre",
    "data/main/querybtn",
    "data/main/relive0",
    "data/main/sellbtn",
    "data/main/skill38.",
];

/// Names in quotes, in lower case; one with `{}` in it stands for all it can be filled with.
struct Names {
    plain: HashSet<String>,
    built: HashSet<Vec<String>>,
}

impl Names {
    fn read(root: &Path) -> Result<Self> {
        let mut files = Vec::new();
        for name in CODE {
            sources(&root.join("crates").join(name).join("src"), &mut files)?;
        }
        sources(&root.join("data"), &mut files)?;
        let (mut plain, mut built) = (HashSet::new(), HashSet::new());
        for file in files {
            let toml = file.extension().is_some_and(|e| e == "toml");
            let text = std::fs::read_to_string(&file)?;
            let code = text.split("#[cfg(test)]\nmod tests").next().unwrap();
            for name in quoted(code, if toml { "#" } else { "//" }) {
                let name = name.replace("\\\\", "/").to_ascii_lowercase();
                if toml || !name.contains('{') {
                    plain.insert(name);
                    continue;
                }
                // What players or logs are told, not a name.
                if name.contains(char::is_whitespace) {
                    continue;
                }
                let mut parts = vec![String::new()];
                let mut hole = false;
                for c in name.chars() {
                    match c {
                        '{' => hole = true,
                        '}' => {
                            hole = false;
                            parts.push(String::new());
                        }
                        _ if !hole => parts.last_mut().unwrap().push(c),
                        _ => {}
                    }
                }
                if parts
                    .iter()
                    .any(|p| p.bytes().any(|b| b.is_ascii_alphabetic()))
                {
                    built.insert(parts);
                }
            }
        }
        Ok(Self { plain, built })
    }

    fn say(&self, name: &str) -> bool {
        self.plain.contains(name) || self.built.iter().any(|parts| self.fills(parts, name))
    }

    /// Whether `name` is `parts` with numbers, or other names, between them.
    fn fills(&self, parts: &[String], name: &str) -> bool {
        if !name.ends_with(parts[parts.len() - 1].as_str()) {
            return false;
        }
        let Some(rest) = name.strip_prefix(parts[0].as_str()) else {
            return false;
        };
        if parts.len() == 1 {
            return rest.is_empty();
        }
        (0..=rest.len()).any(|at| {
            rest.is_char_boundary(at)
                && rest[at..].starts_with(parts[1].as_str())
                && (rest[..at].bytes().all(|b| b.is_ascii_digit())
                    || rest.len() < name.len() && self.say(&rest[..at])
                    || self.plain.contains(&rest[..at]))
                && self.fills(&parts[1..], &rest[at..])
        })
    }
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            // The client's own text, which the game never reads.
            if !path.ends_with("lang") {
                sources(&path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "rs" || e == "toml") {
            out.push(path);
        }
    }
    Ok(())
}

fn quoted<'a>(text: &'a str, comment: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(step) = text[at..].find(['"', comment.as_bytes()[0] as char]) {
        at += step;
        if text[at..].starts_with(comment) {
            at += text[at..].find('\n').unwrap_or(text.len() - at);
        } else if !text[at..].starts_with('"') || text[..at].ends_with('\'') {
            at += 1;
        } else {
            let raw = text[..at].ends_with("r#");
            let from = at + 1;
            let mut end = from;
            while let Some(step) = text[end..].find('"') {
                end += step;
                let escapes = text[from..end].bytes().rev().take_while(|&b| b == b'\\');
                if (raw && text[end..].starts_with("\"#")) || (!raw && escapes.count() % 2 == 0) {
                    break;
                }
                end += 1;
            }
            out.push(&text[from..end]);
            at = end + 1;
        }
    }
    out
}

/// The files needed, by path in lower case, each with what needs it.
pub struct Need<'a> {
    vfs: &'a Vfs,
    pub files: BTreeMap<String, &'static str>,
    missing: Vec<String>,
}

impl Need<'_> {
    fn add(&mut self, what: &'static str, path: &str) -> Option<Vec<u8>> {
        let path = path.trim().replace('\\', "/").to_ascii_lowercase();
        let path = path.trim_start_matches("./").trim_start_matches('/');
        let data = self.vfs.read(path);
        match &data {
            Some(_) => {
                self.files.entry(path.into()).or_insert(what);
            }
            None if self.vfs.hd(path).is_some() => {
                self.files.entry(path.into()).or_insert(what);
            }
            None if !path.is_empty() => self.missing.push(format!("{what}\t{path}")),
            None => {}
        }
        data
    }

    fn all<'b>(&mut self, what: &'static str, paths: impl IntoIterator<Item = &'b String>) {
        for path in paths {
            if !self.files.contains_key(&path.to_ascii_lowercase()) {
                self.add(what, path);
            }
        }
    }
}

/// The client's path of a finished texture, `dds::place`'s other way.
pub fn client_path(path: &str) -> &str {
    let whole = path.strip_suffix(".dds");
    let named = |p: &&str| [".png", ".jpg", ".tga"].iter().any(|ext| p.ends_with(ext));
    whole.filter(named).unwrap_or(path)
}

/// The client's files needed, of those `vfs` has.
pub fn find<'a>(vfs: &'a Vfs, client: &Path, root: &Path) -> Result<Need<'a>> {
    let names = Names::read(root)?;
    let data = data::get();
    let mut need = Need {
        vfs,
        files: BTreeMap::new(),
        missing: Vec::new(),
    };
    let read = |p: &str| vfs.read(p).with_context(|| format!("no {p}"));

    // Effects, and what the code and `data/` name outright.
    let effects = dbc::effects(&read("ini/3DEffect.dbc")?)?;
    let mut shown: HashSet<String> = effects.keys().filter(|n| names.say(n)).cloned().collect();
    let mut there = Vec::new();
    for dir in [client, &root.join("assets/game")] {
        walk(dir, dir, &mut there)?;
    }
    for (path, _) in &mut there {
        path.make_ascii_lowercase();
    }
    let there = there.iter().map(|(path, _)| client_path(path));
    for path in names.plain.iter().map(String::as_str).chain(there) {
        // Ours, and a pattern that fits every mesh.
        let elsewhere = ["art/", "fonts/", "c3/mesh/"]
            .iter()
            .any(|d| path.starts_with(d));
        if path.contains('/') && !elsewhere && names.say(path) && vfs.exists(path) {
            let what = match path.split('/').next() {
                Some("sound") => "sound",
                Some("ini" | "ani") => "table",
                _ => "interface",
            };
            need.add(what, path);
        }
    }

    // Windows' pictures: sections named outright, and those of the controls named.
    let mut sections: HashSet<String> = HashSet::new();
    for file in ["ini/GUI.ini", "ini/CHATGUI.ini"] {
        tq::ini_visit(&read(file)?, |control, key, value| {
            if key == "anisection" && names.say(control) {
                sections.insert(value.to_ascii_lowercase());
            }
        });
    }
    for file in [
        "ani/chat.ANI",
        "ani/Control1.Ani",
        "ani/Control.Ani",
        "ani/Magic.Ani",
        "ani/effect.ani",
        "ani/common.ani",
        "ani/MiniMap.Ani",
        "ani/emotionico.ani",
    ] {
        for (section, frames) in tq::map::ani(&read(file)?) {
            if sections.contains(&section) || names.say(&section) {
                need.all("interface", &frames);
            }
        }
    }

    // Items' icons, in the bag and on the ground.
    let items: HashSet<u32> = data.all_items().map(|item| item.id).collect();
    let plain: HashSet<u32> = items.iter().map(|id| id / 10 * 10).collect();
    for file in ["ani/ItemMinIcon.Ani", "ani/MapItemIcon.Ani"] {
        for (section, frames) in tq::map::ani(&read(file)?) {
            let id = section.strip_prefix("item").unwrap_or(&section).parse();
            let ours = |id: u32| {
                items.contains(&id)
                    || (30_000_000..30_000_100).contains(&id)
                    || id > 3_000_000 && items.contains(&(id - 3_000_000))
                    || file == "ani/MapItemIcon.Ani" && plain.contains(&(id / 10 * 10))
            };
            if id.is_ok_and(ours) || section.contains("default") || names.say(&section) {
                need.all("item", &frames);
            }
        }
    }
    for path in Look::all_faces().map(|f| format!("data/playerface/{f}.dds")) {
        if vfs.exists(&path) {
            need.add("face", &path);
        }
    }
    for country in rules::hero::COUNTRIES {
        need.add("interface", &crate::flag(country));
    }
    for face in data.npcs.iter().filter_map(|npc| npc.face) {
        let path = format!("art/npc_{face}.png");
        if !root.join("assets/game").join(&path).exists() {
            need.missing.push(format!("face\t{path}"));
        }
    }

    // Skills: every effect, terrain and sound of their levels.
    let latin =
        |p: &str| Ok::<String, anyhow::Error>(read(p)?.into_iter().map(char::from).collect());
    let magic = tq::ini_text(&latin("ini/MagicEffect.ini")?);
    let kinds = data
        .skills
        .values()
        .flat_map(|skill| [Some(skill.kind), skill.art_after.map(|(_, kind)| kind)])
        .flatten();
    for value in kinds
        .flat_map(|kind| (0..10).map(move |level| (kind, level)))
        .filter_map(|(kind, level)| magic.get(&format!("{kind}{level}")))
        .flat_map(HashMap::values)
        .map(|v| v.replace('\\', "/").to_ascii_lowercase())
        .chain(["ia_cir.tme".to_owned()])
    {
        if value.ends_with(".tme") {
            // `count`, then 144-byte records that start with an effect's name.
            let Some(tme) = need.add("table", &format!("ini/tme/{value}")) else {
                continue;
            };
            for record in tme.get(4..).unwrap_or_default().as_chunks::<144>().0 {
                let name = record[..128].split(|&b| b == 0).next().unwrap();
                shown.insert(String::from_utf8_lossy(name).trim().to_ascii_lowercase());
            }
        } else if value.ends_with(".wav") {
            need.add("sound", &value.replacen("soud/", "sound/", 1));
        } else {
            shown.insert(value);
        }
    }

    // Maps: their files, ground and scenery.
    let arts: HashSet<&str> = data.maps().map(|(_, map)| map.art.as_str()).collect();
    for art in arts {
        let (info, dmap) = tq::map::DMap::find(vfs, art)?;
        need.add("map", &info.file);
        let mut anis: HashMap<String, HashMap<String, Vec<String>>> = HashMap::new();
        let mut frames = |need: &mut Need, file: &str, section: &str| {
            anis.entry(file.to_ascii_lowercase())
                .or_insert_with(|| {
                    let file = need.add("map", file);
                    file.map(|d| tq::map::ani(&d)).unwrap_or_default()
                })
                .get(&section.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default()
        };
        let layers = dmap.layers.iter().flat_map(|layer| &layer.puzzles);
        for path in std::iter::once(&dmap.puzzle).chain(layers) {
            let Some(puzzle) = need.add("map", path) else {
                continue;
            };
            let puzzle = tq::map::Puzzle::parse(&puzzle)?;
            let tiles: HashSet<u16> = puzzle.tiles.iter().copied().collect();
            for tile in tiles.into_iter().filter(|&t| t != u16::MAX) {
                let tile = frames(&mut need, &puzzle.ani, &format!("puzzle{tile}"));
                need.all("map", tile.first());
            }
        }
        let scenes: HashSet<&String> = dmap.terrains.iter().map(|t| &t.scene).collect();
        for scene in scenes {
            let parts = need.add("map", scene).map(|d| tq::map::scene(&d));
            for part in parts.transpose()?.into_iter().flatten() {
                let part = frames(&mut need, &part.ani, &part.section);
                need.all("map", &part);
            }
        }
        for cover in &dmap.covers {
            let cover = frames(&mut need, &cover.ani, &cover.section);
            need.all("map", &cover);
        }
        shown.extend(dmap.effects.iter().map(|e| e.name.to_ascii_lowercase()));
    }
    let songs = data.maps().flat_map(|(_, map)| &map.music);
    for song in songs.flat_map(|region| region.intro.iter().chain(&region.tracks)) {
        need.add("sound", &format!("sound/{}.mp3", song.track));
    }

    // Who stands about: heroes, monsters, NPCs (all looks: a game master can place any).
    let figures = tq::ini(&read("ini/NpcX.ini")?);
    let npcs = tq::ini(&read("ini/npc.ini")?);
    let mut bodies: HashSet<u32> = HEROES.into();
    bodies.extend(data.monsters.values().filter(|m| !m.npc).map(|m| m.look));
    let mut worn: HashSet<u32> = items.clone();
    worn.extend(ARCHER_MASTER.iter().chain(&SHADOW));
    worn.extend(
        FLOWER_SUITS
            .into_iter()
            .flat_map(|(armor, head)| [armor, head]),
    );
    // SuperCyclone and FatalStrike use the katana's level and quality numbering.
    for &id in &items {
        if id / 1000 == 601 {
            worn.extend([614_000 + id % 1000, 616_000 + id % 1000]);
        }
    }
    let mut models: HashSet<u32> = DECOYS.into();
    let mut motions: HashSet<u64> = HashSet::new();
    let number = |s: &HashMap<String, String>, key: &str| s.get(key)?.trim().parse::<u64>().ok();
    for figure in figures.values() {
        bodies.extend(number(figure, "look").map(|n| n as u32));
        for key in ["armor", "armet", "rweapon", "lweapon"] {
            worn.extend(number(figure, key).map(|n| n as u32));
        }
        worn.extend(number(figure, "hair").map(|n| 119_000 + n as u32));
        shown.extend(figure.get("effect").map(|e| e.trim().to_ascii_lowercase()));
    }
    for npc in npcs.values() {
        models.extend(number(npc, "simpleobjid").map(|n| n as u32));
        for key in ["standbymotion", "restmotion", "blazemotion"] {
            motions.extend(number(npc, key).filter(|&n| n != 0));
        }
    }
    worn.insert(119_000 + HAIR);
    worn.extend(data.all_items().filter_map(|i| Some(119_000 + i.hair?)));
    worn.extend(Look::HAIR_COLORS.iter().flat_map(|color| {
        let styles = Look::HAIR_STYLES.iter();
        styles.map(move |style| 119_000 + color * 100 + style)
    }));
    let plain: HashSet<u32> = worn.iter().map(|id| id / 10 * 10).collect();
    let wears = |id: u32| worn.contains(&id) || plain.contains(&id);
    let sorts: HashSet<u32> = worn.iter().map(|id| id / 1000).collect();
    let numbers: HashSet<u32> = worn.iter().chain(&plain).map(|id| id % 1000).collect();

    let meshes = dbc::paths(&read("ini/3DObj.dbc")?, false)?;
    let textures = dbc::paths(&read("ini/3DTexture.dbc")?, false)?;
    let looks = items.iter().filter_map(|&id| data::get().item(id)?.mount);
    let looks = looks.flat_map(|m| (0..data::STEED_BLOCK).map(move |bred| m * 100 + bred));
    let steeds: HashSet<u32> = items
        .iter()
        .filter(|&&id| rules::gear::is_steed(id))
        .flat_map(|&id| {
            (0..data::STEED_BLOCK)
                .map(move |bred| id / data::STEED_BLOCK * data::STEED_BLOCK + bred)
        })
        .map(rules::gear::steed_mount_id)
        .chain(looks)
        .collect();
    let mut parts: Vec<Part> = Vec::new();
    for (table, body) in [("armor", true), ("armet", true), ("weapon", false)] {
        for (key, list) in dbc::parts(&read(&format!("ini/{table}.dbc"))?)? {
            let (who, id) = (key / 1_000_000, key % 1_000_000);
            let mine = if body {
                bodies.contains(&who) && (id == 0 || HEROES.contains(&who) && wears(id))
            } else {
                wears(key)
            };
            if mine {
                parts.extend(list);
            }
        }
    }
    for (key, list) in dbc::parts(&read("ini/mount.dbc")?)? {
        if steeds.contains(&key) || steeds.iter().any(|s| s / 100 * 100 == key) {
            parts.extend(list);
        }
    }

    // What flies from a bow or a hand, which are models too.
    for (file, keys) in [
        ("ini/3DFlyingObj.ini", &["simpleobjid"][..]),
        (
            "ini/3DFlyingObjEx.ini",
            &["simpleobjid0", "simpleobjid1", "simpleobjid2"],
        ),
    ] {
        for (section, fields) in tq::ini(&read(file)?) {
            let held = |id: u32| id % 1000 == 999 || wears(id) || id == 999_999;
            if !section
                .split('.')
                .filter_map(|id| id.parse().ok())
                .all(held)
            {
                continue;
            }
            for id in keys.iter().filter_map(|k| number(&fields, k)) {
                models.insert(id as u32);
                // Some have a mesh by their own number only.
                let own = format!("c3/mesh/{id}.c3");
                if vfs.exists(&own) {
                    need.add("model", &own);
                }
            }
            for key in ["effectindex", "targeteffect"] {
                shown.extend(fields.get(key).map(|e| e.trim().to_ascii_lowercase()));
            }
            if let Some(sound) = fields.get("flyingsound").filter(|s| *s != "NULL") {
                need.add("sound", &format!("sound/{sound}.wav"));
            }
        }
    }
    let simple = dbc::simple_parts(&read("ini/3DSimpleObj.dbc")?)?;
    let simple_ini = tq::ini(&read("ini/3DSimpleObj.ini")?);
    for id in &models {
        parts.extend(simple.get(id).into_iter().flatten());
        if let Some(object) = simple_ini.get(&format!("ObjIDType{id}")) {
            for i in 0..number(object, "partamount").unwrap_or(0) {
                if let Some(mesh) = number(object, &format!("part{i}")) {
                    let texture = number(object, &format!("texture{i}")).unwrap_or(mesh);
                    let (mesh, texture) = (mesh as u32, texture as u32);
                    parts.push(Part { mesh, texture });
                }
            }
        }
    }
    let texture = |id: u32| textures.get(&u64::from(id));
    need.all(
        "model",
        parts.iter().filter_map(|p| meshes.get(&u64::from(p.mesh))),
    );
    need.all("model", parts.iter().filter_map(|p| texture(p.texture)));

    // How they move. A body's motion is `look`, `stance`, `action`, 1, 3 and 4 digits wide apart
    // or, as before, 3 and 3; a rider's has its steed's kind before.
    let trans = latin("ini/BodyMotionTrans.ini")?;
    let looks = trans
        .lines()
        .skip_while(|l| !l.starts_with("*Look"))
        .skip(1);
    for line in looks.take_while(|l| !l.starts_with('*')) {
        let mut ids = line.split_whitespace().filter_map(|n| n.parse().ok());
        if let (Some(from), Some(to)) = (ids.next(), ids.next())
            && bodies.contains(&from)
        {
            bodies.insert(to);
        }
    }
    let kinds: HashSet<u64> = steeds.iter().map(|id| u64::from(id / 10_000)).collect();
    let body = |look: u64| bodies.contains(&(look as u32));
    let moves = dbc::paths(&read("ini/3dmotion.dbc")?, true)?;
    need.all(
        "motion",
        moves.iter().filter_map(|(key, path)| {
            let (seat, own) = (key / 10_000_000_000, key % 10_000_000_000);
            let mine = match seat {
                0 => body(own / 10_000_000) || body(own / 1_000_000),
                seat => kinds.iter().any(|k| k % 100 == seat) && body(own / 10_000_000),
            };
            (mine || motions.contains(key)).then_some(path)
        }),
    );
    let moves = dbc::paths(&read("ini/mountmotion.dbc")?, true)?;
    let mine = moves
        .iter()
        .filter(|(key, _)| kinds.contains(&(*key / 10_000_000 % 1000)));
    need.all("motion", mine.map(|(_, path)| path));
    let moves = dbc::paths(&read("ini/weaponmotion.dbc")?, true)?;
    need.all(
        "motion",
        moves.iter().filter_map(|(key, path)| {
            let who = (key % 10_000_000 / 10_000) as u32;
            let id = (key % 100_000_000_000_000 / 10_000_000) as u32;
            (wears(id) && (who == 999 || HEROES.contains(&who))).then_some(path)
        }),
    );

    // Their sounds, and the effects on what they wear.
    let sounds = tq::ini(&read("ini/ActionSound.ini")?);
    for (key, path) in sounds.get("").into_iter().flatten() {
        let who = key.split('.').next().and_then(|n| n.parse().ok());
        if who.is_some_and(body) && !path.eq_ignore_ascii_case("none") {
            need.add("sound", path);
        }
    }
    for file in ["", "1", "2"] {
        let table = read(&format!("ini/Action3DEffect{file}.ini"))?;
        for line in String::from_utf8_lossy(&table).lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let ids: Vec<u32> = key
                .split('.')
                .filter_map(|n| n.trim().parse().ok())
                .collect();
            let &[look, _, kind, item] = ids.as_slice() else {
                continue;
            };
            let held = match (kind, item) {
                (0, 0) => true,
                (999, item) => numbers.contains(&item),
                (kind, 999) => sorts.contains(&kind),
                (kind, item) => wears(kind * 1000 + item),
            };
            if held && (look % 1000 == 999 || bodies.contains(&look)) {
                let name = value.split('~').next().unwrap();
                shown.insert(name.trim().to_ascii_lowercase());
            }
        }
    }

    let objects = dbc::paths(&read("ini/3DEffectobj.dbc")?, false)?;
    for effect in shown.iter().filter_map(|name| effects.get(name)) {
        let parts = &effect.parts;
        let object = |p: &dbc::EffectPart| objects.get(&u64::from(p.effect));
        need.all("effect", parts.iter().filter_map(object));
        need.all("effect", parts.iter().filter_map(|p| texture(p.texture)));
    }

    need.files
        .retain(|path, _| !WORDED.iter().any(|worded| path.starts_with(worded)));
    Ok(need)
}

/// Writes `build/assets.tsv`, a line a file of `assets/game` and of the originals it doesn't
/// use: its state, what needs it, its size and its path.
pub fn write(client: &Path, root: &Path) -> Result<()> {
    let game = root.join("assets/game");
    let vfs = Vfs::open(client)?.with_pack(&root.join("build/pack"));
    let need = find(&vfs, client, root)?;
    let mut files = Vec::new();
    walk(&game, &game, &mut files)?;
    let mut lines: Vec<(&str, &str, u64, String)> = Vec::new();
    let mut used = HashSet::new();
    let mut originals = Vec::new();
    walk(client, client, &mut originals)?;
    let by_name: HashMap<_, _> = originals
        .iter()
        .map(|(p, _)| (p.to_ascii_lowercase(), p))
        .collect();
    for (path, size) in files {
        let data = std::fs::read(game.join(&path))?;
        let path = path.to_ascii_lowercase();
        let state = match dds::info(&data) {
            Some(info) if info.ours => "ours",
            Some(_) => "upscaled",
            None if by_name
                .get(&path)
                .is_some_and(|p| std::fs::read(client.join(p)).is_ok_and(|was| was == data)) =>
            {
                "original"
            }
            None => "ours",
        };
        let path = client_path(&path).to_string();
        let what = match path.split('/').next() {
            Some("art") => "interface",
            Some("fonts") => "font",
            Some("web") => "website",
            Some("launcher" | "icon.png") => "launcher",
            _ => need.files.get(&path).copied().unwrap_or("nothing"),
        };
        lines.push((state, what, size, path.clone()));
        used.insert(path);
    }
    let unused = originals
        .into_iter()
        .filter(|(p, _)| !used.contains(&p.to_ascii_lowercase()));
    lines.extend(unused.map(|(path, size)| ("unused", "-", size, path)));
    lines.sort();

    let mut out = String::new();
    let mut sums: BTreeMap<(&str, &str), (usize, u64)> = BTreeMap::new();
    for (state, what, size, path) in &lines {
        writeln!(out, "{state}\t{what}\t{size}\t{path}")?;
        let sum = sums.entry((state, what)).or_default();
        *sum = (sum.0 + 1, sum.1 + size);
    }
    let build = root.join("build");
    std::fs::create_dir_all(&build)?;
    let file = build.join("assets.tsv");
    std::fs::write(&file, out)?;
    for ((state, what), (count, size)) in sums {
        let size = size as f64 / 1e6;
        println!("{state:9} {what:10} {count:6} files {size:8.1} MB");
    }
    for path in need.files.keys().filter(|path| !used.contains(*path)) {
        println!("{path} is needed and not in the game (pack take)");
    }
    for name in need.missing.iter().filter(|name| name.starts_with("face")) {
        println!("no {name}");
    }
    println!("{}", file.display());
    Ok(())
}

pub fn ignored(path: &Path) -> bool {
    path.ends_with(".DS_Store") || path.extension().is_some_and(|ext| ext == "tmp")
}

pub fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, u64)>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, out)?;
        } else {
            if ignored(&path) {
                continue;
            }
            let name = path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/");
            out.push((name, entry.metadata()?.len()));
        }
    }
    Ok(())
}
