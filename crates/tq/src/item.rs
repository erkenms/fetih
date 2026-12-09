//! `ini/itemtype.dat`, once [`crate::dat`] undoes it: one item per line, fields ending in `@@`,
//! `~` for a space and `` ` `` for an apostrophe; "None" is no description.

use std::collections::HashMap;

pub struct Item {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub description: String,
    pub profession: u8,
    pub level: u32,
    pub price: u32,
    pub min_attack: u32,
    pub max_attack: u32,
    pub defense: u32,
    pub dodge: u32,
    pub hp: u32,
    pub mp: u32,
    pub magic_attack: u32,
    pub magic_defense: u32,
    pub attack_range: u32,
}

pub fn is_arrow(id: u32) -> bool {
    id / 10_000 == 105
}

pub fn is_bow(id: u32) -> bool {
    id / 1000 == 500
}

pub fn items(data: &[u8]) -> Vec<Item> {
    let text: String = crate::dat(data).into_iter().map(char::from).collect();
    text.lines().filter_map(parse).collect()
}

fn parse(line: &str) -> Option<Item> {
    let f: Vec<&str> = line.trim_end().split("@@").collect();
    let text = |i: usize| {
        let s = f.get(i).copied().unwrap_or_default();
        if s == "None" {
            String::new()
        } else {
            s.replace('~', " ").replace('`', "'")
        }
    };
    let n = |i: usize| f.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
    Some(Item {
        id: f.first()?.parse().ok()?,
        name: text(1),
        kind: text(53),
        description: text(54),
        profession: f.get(2).and_then(|s| s.parse().ok())?,
        level: n(4),
        price: n(12),
        max_attack: n(14),
        min_attack: n(15),
        defense: n(16),
        dodge: n(18),
        hp: n(19),
        mp: n(20),
        magic_attack: n(30),
        magic_defense: n(31),
        attack_range: n(32),
    })
}

/// `ini/Shop.dat`: `[ShopN]` sections with `ID`, `MoneyType` (0 = silver), `ItemAmount` and
/// `Item0..ItemN-1`. Keeps the first section for each NPC ID.
pub fn shops(data: &[u8]) -> HashMap<u32, Vec<u32>> {
    let text: String = data.iter().map(|&b| b as char).collect();
    let mut out = HashMap::new();
    let mut id: Option<u32> = None;
    let mut silver = true;
    let mut items = Vec::new();
    let flush = |out: &mut HashMap<u32, Vec<u32>>, id: &mut Option<u32>, silver: bool, items: &mut Vec<u32>| {
        if let Some(npc) = id.take() {
            if silver {
                out.entry(npc).or_insert_with(|| std::mem::take(items));
            }
        }
        items.clear();
    };
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            flush(&mut out, &mut id, silver, &mut items);
            silver = true;
        } else if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "ID" => id = v.trim().parse().ok(),
                "MoneyType" => silver = v.trim() == "0",
                k if k.starts_with("Item") && k != "ItemAmount" => {
                    if let Ok(item) = v.trim().parse() {
                        items.push(item);
                    }
                }
                _ => {}
            }
        }
    }
    flush(&mut out, &mut id, silver, &mut items);
    out
}
