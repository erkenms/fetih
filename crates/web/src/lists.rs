//! The guide's lists, made of the game's own data: what is in `data/` is on the page.
use std::collections::{BTreeMap, HashMap};

use data::{
    Ailment, Area, Blow, Data, Gift, Item, Job, Map, MapId, Monster, NodeKind, Skill, Temper,
};
use minijinja::{Value, context};

use crate::Words;

/// The kinds of items by the guide's parts; those on one line share a page, named by the first.
pub const KINDS: [(&str, &[&[&str]]); 3] = [
    (
        "guide_weapons",
        &[
            &["blade"],
            &["sword"],
            &["ninja_weapon", "katana"],
            &["backsword"],
            &["dagger"],
            &["axe"],
            &["hammer"],
            &["club"],
            &["scepter"],
            &["hook"],
            &["whip"],
            &["prayer_beads"],
            &["rapier"],
            &["pistol"],
            &["throwing_knife"],
            &["bow"],
            &["arrow"],
            &["glaive"],
            &["halbert"],
            &["spear"],
            &["poleaxe"],
            &["long_hammer"],
            &["wand"],
            &["scythe"],
            &["shield"],
        ],
    ),
    (
        "guide_armor",
        &[
            &["coat"],
            &["trojan_armor", "trojan_coronet"],
            &["warrior_armor", "warrior_helmet", "headband"],
            &["archer_coat", "archer_hat", "plume"],
            &["ninja_vest", "ninja_hood", "ninja_veil"],
            &["monk_frock", "monk_headband"],
            &["pirate_armor", "pirate_headgear", "pirate_hood"],
            &["taoist_robe", "taoist_cap"],
            &["earring"],
            &["necklace"],
            &["taoist_bag"],
            &["ring"],
            &["heavy_ring"],
            &["bracelet"],
            &["boots"],
        ],
    ),
    (
        "guide_items",
        &[
            &["potion"],
            &["rare"],
            &["common"],
            &["trophy"],
            &["quest", "leisure"],
            &["steed", "crop"],
            &["garment"],
            &["one_handed_accessory"],
            &["two_handed_accessory"],
            &["bow_accessory"],
            &["shield_accessory"],
            &["mount_armor"],
            &["flower", "bouquet", "gift"],
        ],
    ),
];

const KEYS: [&str; 6] = ["Q", "W", "E", "R", "D", "F"];

/// The numbers of a skill's levels, each with its word.
const FIELDS: [(&str, &str); 10] = [
    ("share", "guide_damage"),
    ("power", "guide_damage"),
    ("monsters", "guide_on_monsters"),
    ("close", "guide_second"),
    ("percent", "guide_chance"),
    ("distance", "guide_distance"),
    ("range", "guide_radius"),
    ("secs", "guide_seconds"),
    ("times", "guide_times"),
    ("bonus", "guide_speed"),
];

/// What makes the lists in one language, which must be the one set in `data`.
pub struct Lists<'a> {
    data: &'static Data,
    words: &'a Words,
    /// The cities that sell an item.
    sold: HashMap<u32, Vec<&'static str>>,
    /// The monsters that leave it.
    left: HashMap<u32, Vec<&'static Monster>>,
}

impl<'a> Lists<'a> {
    pub fn new(data: &'static Data, words: &'a Words) -> Self {
        let mut sold: HashMap<u32, Vec<&str>> = HashMap::new();
        for npc in &data.npcs {
            let map = data.map(npc.place.map).name.as_str();
            for &id in goods(npc.job.as_ref()) {
                let places = sold.entry(id).or_default();
                if !places.contains(&map) {
                    places.push(map);
                }
            }
        }
        let mut left: HashMap<u32, Vec<&Monster>> = HashMap::new();
        for m in data.monsters.values().filter(|m| !m.of_tower()) {
            for drop in &m.drops {
                left.entry(drop.item).or_default().push(m);
            }
        }
        for monsters in left.values_mut() {
            monsters.sort_by_key(|m| (m.level, &m.key));
        }
        Self {
            data,
            words,
            sold,
            left,
        }
    }

    fn word(&self, key: &str) -> &'a str {
        let word = self.words.get(key);
        word.unwrap_or_else(|| panic!("lang/en/web.toml: no {key}"))
    }

    /// The list that a page of `design/` names so: `skills KEY…`, `kind KEY…`, `gear KEY…`,
    /// or `faces man` or `faces woman` and a class.
    pub fn named(&self, name: &str) -> Option<Value> {
        let mut words = name.split_whitespace();
        let list = words.next()?;
        Some(match list {
            "skills" => self.skills(words),
            "kind" => self.kind(words.next()?),
            "gear" => self.gear(words),
            "faces" => self.faces(words.next()? == "woman", words.next())?,
            _ => return None,
        })
    }

    /// Every name of an item, with its picture and place in the guide, and every name of a kind
    /// of gear in small letters, as a text writes it.
    pub fn item_names(&self) -> HashMap<String, (String, String)> {
        let mut names = HashMap::new();
        for kinds in KINDS.iter().flat_map(|(_, pages)| pages.iter()) {
            let page = format!("/guide/{}", address(kinds[0]));
            for kind in *kinds {
                for item in self.items(kind) {
                    let place = (
                        format!("/item/{}.png", item.id),
                        format!("{page}#i{}", item.id),
                    );
                    names.insert(bare(item).to_owned(), place);
                }
                if let Some(picture) = self.icon(&format!("kind/{kind}"))
                    && self.data.gear.contains_key(*kind)
                {
                    let link = match kinds.len() {
                        1 => page.clone(),
                        _ => format!("{page}#{kind}"),
                    };
                    names.insert(self.kind_name(kind).to_lowercase(), (picture, link));
                }
            }
        }
        names
    }

    /// The address of a picture for the eye to find a line by: of an item by its English
    /// name, a skill by its key, a kind's middle item, or of the game's windows.
    pub fn icon(&self, name: &str) -> Option<String> {
        let item = |i: &Item| format!("/item/{}.png", i.id);
        match name.split_once('/') {
            Some(("item", name)) => {
                let mut items = data::of(data::Lang::En).all_items();
                items.find(|i| i.name == name).map(item)
            }
            Some(("kind", kind)) => {
                let items = self.items(kind);
                items.get(items.len() / 2).copied().map(item)
            }
            Some(("skill", key)) => {
                let skill = self.data.skills.get(key)?;
                Some(format!("/skill/{}.png", skill.kind))
            }
            Some(("face", id)) => Some(format!("/portrait/{id}.png")),
            _ => Some(format!("/icon/{name}.png")),
        }
    }

    /// The avatars that only `class` has, or those open to all.
    fn faces(&self, female: bool, class: Option<&str>) -> Option<Value> {
        let tens = match class {
            Some(key) => {
                let mut all = self.data.professions();
                all.find(|p| self.data.class(p.id).key == key)?.id / 10
            }
            None => 0,
        };
        let faces: Vec<_> = rules::hero::Look::class_faces(female, tens).collect();
        Some(context! {kind => "faces", faces})
    }

    /// The items of `kind`, the lowest first, without their finer grades.
    fn items(&self, kind: &str) -> Vec<&'static Item> {
        let plain = |i: &&Item| match rules::gear::is_steed(i.id) {
            true => i.id.is_multiple_of(data::STEED_BLOCK),
            false => self.normal(i) == i.id,
        };
        let mut items: Vec<_> = (self.data.all_items())
            .filter(|i| shelf(i) == kind)
            .filter(plain)
            .collect();
        items.sort_by_key(|i| (i.level, i.mp > 0, i.price, i.tier, i.id));
        items
    }

    /// The number of the normal piece of a finer one.
    fn normal(&self, item: &Item) -> u32 {
        let normal = item.id - item.id % 10 + 3;
        let fine = (6..=9).contains(&(item.id % 10));
        let same = |i: &Item| i.kind_key == item.kind_key && i.name == item.name;
        match fine && self.data.item(normal).is_some_and(same) {
            true => normal,
            false => item.id,
        }
    }

    pub fn kind_name(&self, kind: &str) -> String {
        if kind == "coat" {
            return self.word("guide_starting").to_owned();
        }
        data::text(&format!("kind_{kind}")).to_owned()
    }

    /// The pages of kinds: the part's word, the page's address, its title, picture and blocks.
    pub fn kinds(&self) -> Vec<Page> {
        let pages = KINDS
            .iter()
            .flat_map(|(part, pages)| pages.iter().map(move |kinds| (*part, *kinds)));
        pages
            .map(|(part, kinds)| {
                let mut blocks = Vec::new();
                for kind in kinds {
                    if kinds.len() > 1 {
                        blocks.push(heading(kind, &self.kind_name(kind), None));
                    }
                    if self.data.gear.contains_key(*kind) {
                        blocks.push(self.gear([*kind].into_iter()));
                    }
                    blocks.push(self.kind(kind));
                }
                let names: Vec<_> = kinds.iter().map(|k| self.kind_name(k)).collect();
                Page {
                    part,
                    slug: address(kinds[0]),
                    title: names.join(", "),
                    picture: self.icon(&format!("kind/{}", kinds[0])),
                    blocks,
                }
            })
            .collect()
    }

    /// What kinds of gear start from at level 1.
    fn gear<'k>(&self, kinds: impl Iterator<Item = &'k str>) -> Value {
        let some = |n: u32| match n {
            0 => String::new(),
            n => data::number(n),
        };
        let mut names = Vec::new();
        let mut numbers: Vec<[String; 8]> = Vec::new();
        let mut effects = Vec::new();
        for kind in kinds {
            let gear = &self.data.gear[kind];
            let first = self.items(kind).first().copied();
            names.push(context! {
                picture => first.map(|i| format!("/item/{}.png", i.id)),
                text => self.kind_name(kind),
                link => format!("/guide/{}", address(page_of(kind))),
            });
            let strikes = gear.attack > 0 && !matches!(kind, "ring" | "heavy_ring");
            let reach = first.map(|i| match kind {
                "pistol" => rules::gear::PISTOL_RANGE as u32,
                _ => i.attack_range,
            });
            let spread = gear.spread.filter(|_| gear.attack > 0).map(data::percent);
            numbers.push([
                some(gear.attack),
                spread.unwrap_or_default(),
                some(reach.filter(|_| strikes).unwrap_or(0)),
                some(gear.defense),
                some(gear.magic_attack),
                some(gear.magic_defense),
                some(gear.dodge),
                some(gear.hp),
            ]);
            let speed = (gear.speed > 0).then(|| {
                let speed = data::percent(gear.speed);
                data::text("tip_swing").replace("%s", &speed)
            });
            let edge = gear.edge.map(rules::edge::says);
            let does: Vec<_> = speed.into_iter().chain(edge).collect();
            effects.push(does.join(" · "));
        }
        let words = [
            data::text("stat_attack"),
            self.word("guide_spread"),
            self.word("guide_reach"),
            data::text("stat_defense"),
            data::text("stat_magic_attack"),
            data::text("stat_magic_defense"),
            data::text("stat_dodge"),
            data::text("stat_hp"),
        ];
        let used: Vec<_> = (0..words.len())
            .filter(|&i| numbers.iter().any(|n| !n[i].is_empty()))
            .collect();
        let said = effects.iter().any(|e| !e.is_empty());
        let mut head = vec![self.word("guide_at_one")];
        head.extend(used.iter().map(|&i| words[i]));
        head.extend(said.then(|| self.word("guide_effect")));
        let rows = names
            .into_iter()
            .zip(&numbers)
            .zip(&effects)
            .map(|((name, numbers), effect)| {
                let numbers = used.iter().map(|&i| number(numbers[i].clone()));
                let effect = said.then(|| text(effect));
                let cells: Vec<_> = [name].into_iter().chain(numbers).chain(effect).collect();
                context! {cells}
            })
            .collect();
        table(&head, rows)
    }

    /// Every item of `kind` with its numbers; those without any as pictures alone.
    fn kind(&self, kind: &str) -> Value {
        let items = self.items(kind);
        type Stat = fn(&Item) -> [f32; 2];
        let stats: [(&str, Stat); 7] = [
            ("stat_attack", |i| [i.min_attack, i.max_attack]),
            ("stat_defense", |i| [i.defense; 2]),
            ("stat_magic_attack", |i| [i.magic_attack; 2]),
            ("stat_magic_defense", |i| [i.magic_defense; 2]),
            ("stat_dodge", |i| [i.dodge; 2]),
            ("stat_hp", |i| [i.hp as f32; 2]),
            ("stat_mp", |i| [i.mp as f32; 2]),
        ];
        let stats: Vec<_> = stats
            .into_iter()
            .filter(|(_, stat)| items.iter().any(|i| stat(i)[1] > 0.0))
            .collect();
        let plain = |i: &&Item| i.description.is_empty() && !self.left.contains_key(&i.id);
        if kind == "garment" || stats.is_empty() && items.iter().all(plain) {
            let cell = |i: &&Item| context! {id => format!("i{}", i.id), ..self.goods(i)};
            return gallery(items.iter().map(cell).collect());
        }
        let any = |has: fn(&Item) -> bool| items.iter().any(|i| has(i));
        let (levels, classes) = (any(|i| i.level > 0), any(|i| i.profession > 0));
        let venom = any(|i| rules::edge::venom(i.id).is_some());
        let about = stats.is_empty() || kind == "potion";
        let said = about && any(|i| !i.description.is_empty());
        let fine = |i: &Item| self.data.item(i.id + 6).filter(|f| self.normal(f) == i.id);

        let mut head = vec![self.word("guide_item")];
        let mut add = |shown: bool, name: &'a str| {
            if shown {
                head.push(name);
            }
        };
        add(levels, self.word("level"));
        add(classes, self.word("class"));
        for (name, _) in &stats {
            add(true, data::text(name));
        }
        add(venom, self.word("guide_venom"));
        add(said, self.word("guide_about"));
        add(true, self.word("guide_price"));
        add(true, self.word("guide_where"));
        let rows: Vec<_> = items
            .iter()
            .map(|i| {
                let mut cells = vec![context! {
                    picture => format!("/item/{}.png", i.id), text => bare(i),
                }];
                if levels {
                    cells.push(number(data::number(i.level)));
                }
                if classes {
                    let needs = self.data.profession(i.profession);
                    cells.push(text(needs.map_or("", |p| &p.name)));
                }
                for (_, stat) in &stats {
                    let shown = |i: &Item| match stat(i) {
                        [_, 0.0] => String::new(),
                        [a, b] if a == b => data::tenths(a),
                        [a, b] => format!("{}-{}", data::tenths(a), data::tenths(b)),
                    };
                    let best = fine(i)
                        .map(|f| context! {id => f.id, text => shown(f)})
                        .filter(|_| !shown(i).is_empty());
                    cells.push(context! {number => true, text => shown(i), best});
                }
                if venom {
                    let bites = rules::edge::venom(i.id).map(data::number);
                    cells.push(number(bites.unwrap_or_default()));
                }
                if said {
                    cells.push(text(&i.description));
                }
                cells.push(number(self.price(i)));
                cells.push(self.from(i));
                context! {id => format!("i{}", i.id), cells}
            })
            .collect();
        table(&head, rows)
    }

    fn price(&self, item: &Item) -> String {
        if let Some(price) = rules::looks::cost(item, false) {
            return price.shown();
        }
        match (item.price, item.honor) {
            (0, 0) => String::new(),
            (price, 0) => data::number(price),
            (price, honor) => {
                let honor = format!("{} {}", data::number(honor), self.word("guide_honor"));
                match price {
                    0 => honor,
                    _ => format!("{} · {honor}", data::number(price)),
                }
            }
        }
    }

    /// Where an item comes from: who sells it, and the monsters that leave it.
    fn from(&self, item: &Item) -> Value {
        let sold = self.sold.get(&item.id).map(|maps| maps.join(", "));
        let left = self.left.get(&item.id).map(|monsters| match &monsters[..] {
            [] => String::new(),
            [one] => one.name.clone(),
            [first, .., last] if monsters.len() > 3 => {
                let many = data::number(monsters.len());
                let line = self.word("guide_monsters_leave").replacen("%s", &many, 1);
                let levels = format!("{}-{}", first.level, last.level);
                line.replacen("%s", &levels, 1)
            }
            few => {
                let names: Vec<_> = few.iter().map(|m| m.name.as_str()).collect();
                names.join(", ")
            }
        });
        let from: Vec<_> = sold.into_iter().chain(left).collect();
        context! {text => from.join(" · "), small => true}
    }

    /// An item as a shop shows it.
    fn goods(&self, item: &Item) -> Value {
        let level = (item.level > 0).then(|| format!("{} {}", self.word("level"), item.level));
        let price = Some(self.price(item)).filter(|p| !p.is_empty());
        let under: Vec<_> = level.into_iter().chain(price).collect();
        let page = page_of(shelf(item));
        context! {
            picture => format!("/item/{}.png", item.id),
            text => bare(item),
            under => under.join(" · "),
            link => format!("/guide/{}#i{}", address(page), item.id),
        }
    }

    fn skills<'k>(&self, keys: impl Iterator<Item = &'k str>) -> Value {
        let skills: Vec<_> = keys
            .map(|key| {
                let skill = self.data.skills.get(key);
                self.skill(
                    key,
                    skill.unwrap_or_else(|| panic!("the guide: no skill {key}")),
                )
            })
            .collect();
        context! {kind => "skills", skills}
    }

    /// A skill with its numbers from its first level to its last, and then level by level.
    fn skill(&self, key: &str, skill: &Skill) -> Value {
        let (first, last) = (&skill.ranks[0], &skill.ranks[skill.ranks.len() - 1]);
        let span = |a: String, b: String| match a == b {
            true => a,
            false => format!("{a}-{b}"),
        };
        let secs = |rank: &data::Rank| data::number((rank.cooldown / 10.0).round() / 100.0);
        let wait = (first.cooldown > 0.0).then(|| {
            let wait = span(secs(first), secs(last));
            data::text("skill_wait").replace("%s", &wait)
        });
        let mana = (last.mana > 0).then(|| {
            let mana = span(data::number(first.mana), data::number(last.mana));
            data::text("skill_mana").replace("%s", &mana)
        });
        let facts: Vec<_> = wait.into_iter().chain(mana).collect();

        let named = |field: &str| skill.about.contains(&format!("{{{field}}}"));
        let mut columns: Vec<(&str, Vec<String>)> = Vec::new();
        for (field, word) in FIELDS {
            let extra = field == "monsters" && first.on_monsters.is_some();
            if named(field) || extra {
                let numbers = skill.ranks.iter().map(|r| r.says(field)).collect();
                columns.push((self.word(word), numbers));
            }
        }
        if first.cooldown > 0.0 {
            let waits = skill.ranks.iter().map(secs).collect();
            columns.push((self.word("guide_cooldown"), waits));
        }
        if last.mana > 0 {
            let mana = skill.ranks.iter().map(|r| data::number(r.mana)).collect();
            columns.push((data::text("stat_mp"), mana));
        }
        let mut head = vec![self.word("level")];
        head.extend(columns.iter().map(|(word, _)| *word));
        let rows = (0..skill.ranks.len())
            .map(|i| {
                let numbers = columns.iter().map(|(_, n)| number(n[i].clone()));
                let cells: Vec<_> = [number(data::number(i + 1))]
                    .into_iter()
                    .chain(numbers)
                    .collect();
                context! {cells}
            })
            .collect();
        context! {
            id => key,
            name => skill.name,
            picture => format!("/skill/{}.png", skill.kind),
            key => skill.key.map(|k| KEYS[k]),
            facts => facts.join(" · "),
            text => skill.about_with(|field| span(first.says(field), last.says(field))),
            levels => (!columns.is_empty()).then(|| table(&head, rows)),
        }
    }

    /// The pages of the world: its monsters, its people, its shops, and what a hero can become.
    pub fn others(&self) -> Vec<Page> {
        let page = |part, slug: &str, word, icon, blocks| Page {
            part,
            slug: slug.to_owned(),
            title: self.word(word).to_owned(),
            picture: self.icon(icon),
            blocks,
        };
        let mut pages = vec![
            page(
                "guide_game",
                "levels",
                "guide_levels",
                "round_plus",
                vec![self.levels()],
            ),
            page(
                "guide_game",
                "passives",
                "guide_passives",
                "tab_tree_on",
                self.passives(),
            ),
            page(
                "guide_world",
                "bestiary",
                "guide_monsters",
                "blacklist",
                self.monsters(),
            ),
            page(
                "guide_world",
                "people",
                "guide_people",
                "menu_status",
                self.people(),
            ),
        ];
        for (id, map) in self.maps() {
            let mut blocks = Vec::new();
            for npc in self.data.npcs.iter().filter(|n| n.place.map == id) {
                let goods = goods(npc.job.as_ref());
                if goods.is_empty() {
                    continue;
                }
                let face = npc.face.map(|f| format!("/portrait/{f}.png"));
                blocks.push(heading(&npc.key, &npc.name, face));
                let goods = goods.iter().filter_map(|&id| self.data.item(id));
                blocks.push(gallery(goods.map(|i| self.goods(i)).collect()));
            }
            if !blocks.is_empty() {
                pages.push(Page {
                    part: "guide_goods",
                    slug: format!("shops-{}", address(&map.key)),
                    title: self.word("guide_shops_of").replace("%s", &map.name),
                    picture: self.icon("silver"),
                    blocks,
                });
            }
        }
        pages
    }

    /// The maps, those of the lowest monsters first.
    fn maps(&self) -> Vec<(MapId, &'static Map)> {
        let lowest = |id: MapId| {
            let here = self.data.spawns.iter().filter(|s| s.map == id);
            let kinds = here.map(|s| &self.data.monsters[&s.monster]);
            let hunted = kinds.filter(|m| m.exp > 0);
            hunted.map(|m| m.level).min().unwrap_or(u32::MAX)
        };
        let mut maps: Vec<_> = self.data.maps().collect();
        maps.sort_by_cached_key(|&(id, _)| lowest(id));
        maps
    }

    fn levels(&self) -> Value {
        let head = [
            self.word("level"),
            self.word("guide_exp"),
            data::text("tree_points"),
        ];
        // The first rank of any class; each promotion gives its points on top.
        let rows = (1..=rules::hero::MAX_LEVEL)
            .map(|level| {
                let exp = (level < rules::hero::MAX_LEVEL)
                    .then(|| data::number(rules::hero::level_exp(level)));
                context! {cells => vec![
                    number(data::number(level)),
                    number(exp.unwrap_or_default()),
                    number(data::number(rules::tree::points(0, level))),
                ]}
            })
            .collect();
        table(&head, rows)
    }

    /// The tree's passives: the named ones one by one, the plain ones by what they give.
    fn passives(&self) -> Vec<Value> {
        let gives = |give: &[(Gift, i32)]| {
            let lines: Vec<_> = give.iter().map(|&(g, n)| g.line(n)).collect();
            lines.join(" · ")
        };
        let mut blocks = Vec::new();
        for (kind, word) in [
            (NodeKind::Keystone, "guide_keystones"),
            (NodeKind::Notable, "guide_notables"),
            (NodeKind::Mastery, "guide_masteries"),
        ] {
            let mut nodes: Vec<_> = (self.data.tree.nodes.iter())
                .filter(|n| n.kind == kind)
                .collect();
            nodes.sort_by_key(|n| &n.name);
            let rows = nodes
                .iter()
                .map(|n| {
                    let weapons: Vec<_> = n.weapons.iter().map(|k| self.kind_name(k)).collect();
                    context! {cells => vec![
                        context! {text => n.name, strong => true},
                        text(&gives(&n.give)),
                        number(data::number(n.ranks)),
                        text(&weapons.join(", ")),
                    ]}
                })
                .collect();
            blocks.push(heading(word, self.word(word), None));
            let head = ["guide_passive", "guide_gives", "guide_ranks", "guide_held"];
            blocks.push(table(&head.map(|w| self.word(w)), rows));
        }
        let mut plain: BTreeMap<String, u32> = BTreeMap::new();
        for n in &self.data.tree.nodes {
            if n.kind == NodeKind::Plain {
                *plain.entry(gives(&n.give)).or_default() += 1;
            }
        }
        let mut plain: Vec<_> = plain.into_iter().collect();
        plain.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let rows = plain
            .iter()
            .map(
                |(gives, count)| context! {cells => vec![text(gives), number(data::number(count))]},
            )
            .collect();
        blocks.push(heading("guide_plain", self.word("guide_plain"), None));
        let head = ["guide_gives", "guide_many"].map(|w| self.word(w));
        blocks.push(table(&head, rows));
        blocks
    }

    fn monsters(&self) -> Vec<Value> {
        let mut blocks = Vec::new();
        let mut seen = Vec::new();
        for (id, map) in self.maps() {
            // How many of each live there, and how soon they are back.
            let mut here: HashMap<&str, (u32, u32)> = HashMap::new();
            for spawn in self.data.spawns.iter().filter(|s| s.map == id) {
                let (count, back) = here.entry(&spawn.monster).or_default();
                *count += spawn.amount;
                *back = spawn.respawn_secs;
            }
            let of = |key: &str| &self.data.monsters[key];
            let kings: Vec<_> = (here.keys())
                .filter_map(|key| of(key).king.as_deref())
                .collect();
            for king in kings {
                here.entry(king).or_default();
            }
            let mut monsters: Vec<_> = here.into_iter().map(|(key, n)| (of(key), n)).collect();
            monsters.sort_by_key(|(m, _)| (m.guard, m.level, &m.key));
            seen.extend(monsters.iter().map(|(m, _)| &m.key));
            if !monsters.is_empty() {
                blocks.push(heading(&map.key, &map.name, None));
                let rows = monsters.iter().map(|&(m, n)| self.monster(m, n)).collect();
                blocks.push(creatures(rows, false));
            }
        }
        let mut nowhere: Vec<_> = (self.data.monsters.values())
            .filter(|m| !m.of_tower() && !seen.contains(&&m.key))
            .collect();
        nowhere.sort_by_key(|m| (m.level, &m.key));
        if !nowhere.is_empty() {
            let word = self.word("guide_nowhere");
            blocks.push(heading("nowhere", word, None));
            let rows = nowhere.iter().map(|m| self.monster(m, (0, 0))).collect();
            blocks.push(creatures(rows, false));
        }
        blocks
    }

    fn monster(&self, m: &Monster, (count, back): (u32, u32)) -> Value {
        let is = if m.passive {
            "guide_target"
        } else if m.guard {
            "guide_guard"
        } else if m.thief && !m.steed {
            "guide_thief"
        } else if m.messenger {
            "guide_messenger"
        } else if m.king.is_some() {
            "guide_aide"
        } else if m.boss {
            "guide_boss"
        } else if m.key.ends_with("_elite") {
            "guide_elite"
        } else {
            ""
        };
        let leaves: Vec<_> = m
            .drops
            .iter()
            .filter_map(|drop| {
                let item = self.data.item(drop.item)?;
                let page = page_of(shelf(item));
                Some(context! {
                    picture => format!("/item/{}.png", item.id),
                    text => match drop.numerator == drop.denominator {
                        true => data::percent(100),
                        false => format!("{}/{}", drop.numerator, data::number(drop.denominator)),
                    },
                    title => bare(item),
                    link => format!("/guide/{}#i{}", address(page), item.id),
                })
            })
            .collect();
        let blows = (!m.blows.is_empty()).then(|| {
            let head = [
                "guide_mark",
                "guide_harm",
                "guide_warning",
                "guide_every",
                "guide_times",
                "guide_does",
            ];
            let rows = m.blows.iter().map(|b| self.blow(b)).collect();
            table(&head.map(|w| self.word(w)), rows)
        });
        let temper = match m.temper {
            _ if m.guard || m.thief || m.passive => "",
            Temper::Fierce => self.word("guide_fierce"),
            Temper::Steady => self.word("guide_steady"),
            Temper::Wary => self.word("guide_wary"),
            Temper::Meek => self.word("guide_meek"),
        };
        let some = |n: u32| match n {
            0 => String::new(),
            n => data::number(n),
        };
        let back = match back {
            0 => String::new(),
            secs => self.word("guide_secs").replace("%s", &data::number(secs)),
        };
        let attack = match m.attack {
            (_, 0) => String::new(),
            (least, most) => format!("{}-{}", data::number(least), data::number(most)),
        };
        let facts = [
            (self.word("level"), data::number(m.level)),
            (self.word("guide_life"), data::number(m.life)),
            (data::text("stat_attack"), attack),
            (data::text("stat_defense"), some(m.defense)),
            (self.word("guide_temper"), temper.to_owned()),
            (self.word("guide_sight"), some(m.sight as u32)),
            (self.word("guide_reach"), some(m.reach as u32)),
            (self.word("guide_exp"), some(m.exp)),
            (self.word("guide_many"), some(count)),
            (self.word("guide_returns"), back),
        ];
        context! {
            id => m.key,
            figure => format!("monster/{}", m.key),
            name => m.name,
            under => (!is.is_empty()).then(|| self.word(is)),
            facts => facts.map(|(name, value)| context! {name, value}),
            blows,
            pictures => leaves,
        }
    }

    /// A marked blow: its ground, how long it shows, how often it comes, its harm, and the rest.
    fn blow(&self, blow: &Blow) -> Value {
        let fill = |word: &str, numbers: &[String]| {
            let line = self.word(word).to_owned();
            numbers
                .iter()
                .fold(line, |line, n| line.replacen("%s", n, 1))
        };
        let n = |n: f32| data::tenths(n);
        let area = match blow.area {
            Area::Circle { radius } => fill("guide_circle", &[n(radius as f32)]),
            Area::Ring { inner, outer } => fill("guide_ring", &[n(inner as f32), n(outer as f32)]),
            Area::Line { length, width } => fill("guide_line", &[n(length), n(width)]),
            Area::Fan { reach, half } => fill("guide_fan", &[n(reach as f32), n(half * 2.0)]),
        };
        let secs = |ms: u32| n(ms as f32 / 1000.0);
        let does = blow.does.map(|does| match does {
            Ailment::Stun(secs) => fill("guide_stuns", &[data::number(secs)]),
            Ailment::Slow(secs) => fill("guide_slows", &[data::number(secs)]),
            Ailment::Push(cells) => fill("guide_pushes", &[data::number(cells)]),
            Ailment::Pull(cells) => fill("guide_pulls", &[data::number(cells)]),
            Ailment::Poison { share, times } => fill(
                "guide_poisons",
                &[data::percent(share), data::number(times)],
            ),
        });
        let cells = vec![
            text(&area),
            number(data::percent(blow.harm)),
            number(secs(blow.warn)),
            number(secs(blow.every)),
            number(data::number(blow.times)),
            text(&does.unwrap_or_default()),
        ];
        context! {cells}
    }

    fn people(&self) -> Vec<Value> {
        let mut blocks = Vec::new();
        for (id, map) in self.maps() {
            let rows: Vec<_> = (self.data.npcs.iter())
                .filter(|n| n.place.map == id && !matches!(n.job, Some(Job::Booth(_))))
                .map(|n| {
                    let sells = matches!(n.job, Some(Job::Sells(_) | Job::Looks(_)));
                    let shop = format!("/guide/shops-{}#{}", address(&map.key), n.key);
                    let [x, y] = n.place.at;
                    let does = n.job.as_ref().map_or(String::new(), |job| self.job(job));
                    context! {
                        id => n.key,
                        figure => format!("npc/{}", n.key),
                        name => n.name,
                        face => n.face.map(|f| format!("/portrait/{f}.png")),
                        link => sells.then_some(shop),
                        lines => [does, format!("{x}, {y}")],
                    }
                })
                .collect();
            if !rows.is_empty() {
                blocks.push(heading(&map.key, &map.name, None));
                blocks.push(creatures(rows, true));
            }
        }
        blocks
    }

    fn job(&self, job: &Job) -> String {
        let word = match job {
            Job::Bank => "guide_bank",
            Job::Beautician => "guide_beautician",
            Job::Barber => "guide_barber",
            Job::Booth(_) => return String::new(),
            Job::Blesses => "guide_blesses",
            Job::Breeds => "guide_breeds",
            Job::Marriage { divorce: false } => "guide_marries",
            Job::Marriage { divorce: true } => "guide_divorces",
            Job::Sells(goods) | Job::Looks(goods) => {
                let many = data::number(goods.len());
                return self.word("guide_sells").replace("%s", &many);
            }
            Job::Promotes(class) => {
                let class = self.data.class_name(class);
                return self.word("guide_promotes").replace("%s", class);
            }
            Job::Saddles => "guide_saddles",
            Job::Horses => "guide_horses",
            Job::Jars => "guide_jars",
            Job::Tower => "guide_tower",
            Job::Forges => "guide_forges",
            Job::Forgets => "guide_forgets",
            Job::Teleports(way) => {
                let mut to: Vec<_> = (way.destinations.iter())
                    .map(|(_, place)| self.data.map(place.map).name.as_str())
                    .collect();
                to.dedup();
                let line = self.word("guide_teleports").replace("%s", &to.join(", "));
                return match way.fare {
                    0 => line,
                    fare => format!("{line} · {}", data::number(fare)),
                };
            }
        };
        self.word(word).to_owned()
    }
}

pub struct Page {
    pub part: &'static str,
    pub slug: String,
    pub title: String,
    pub picture: Option<String>,
    pub blocks: Vec<Value>,
}

/// Monsters or NPCs with their figures, two in a row if `pairs`.
fn creatures(cards: Vec<Value>, pairs: bool) -> Value {
    context! {kind => "creatures", cards, pairs}
}

/// What an NPC sells, for silver or honor.
fn goods(job: Option<&Job>) -> &[u32] {
    match job {
        Some(Job::Sells(goods) | Job::Looks(goods)) => goods,
        Some(Job::Teleports(way)) => &way.honors,
        _ => &[],
    }
}

/// An item's name; a steed's without its lineage.
fn bare(item: &Item) -> &str {
    item.name.strip_suffix(" (+0)").unwrap_or(&item.name)
}

/// The kind an item is shown with. The data's word is not enough: some that are only looks have it
/// from the armor they are named like, and a class has starting clothes of its own.
pub fn shelf(item: &Item) -> &str {
    match item.kind_key.as_str() {
        "clothes" | "cap" => "garment",
        "coat" if item.level == 0 => "garment",
        "coat" if item.profession > 0 => "pirate_armor",
        kind => kind,
    }
}

/// The kind that names the page of `kind`.
fn page_of(kind: &str) -> &'static str {
    KINDS
        .iter()
        .flat_map(|(_, pages)| pages.iter())
        .find(|kinds| kinds.contains(&kind))
        .map(|kinds| kinds[0])
        .unwrap_or_else(|| panic!("the guide has no page for items of kind {kind}"))
}

fn address(key: &str) -> String {
    key.replace('_', "-")
}

fn text(text: &str) -> Value {
    context! {text}
}

fn number(text: String) -> Value {
    context! {text, number => true}
}

fn heading(id: &str, text: &str, picture: Option<String>) -> Value {
    context! {kind => "heading", id, text, picture}
}

fn table(head: &[&str], rows: Vec<Value>) -> Value {
    context! {kind => "table", head, rows}
}

fn gallery(cells: Vec<Value>) -> Value {
    context! {kind => "gallery", cells}
}
