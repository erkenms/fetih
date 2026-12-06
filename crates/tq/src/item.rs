//! `ini/itemtype.dat`: each byte XORed with a 128-byte key from MSVC `rand()` seeded 0x2537,
//! then rotated right by its offset mod 8. Inside, one item per line, fields ending in `@@`,
//! `~` for a space and `` ` `` for an apostrophe; "None" is no description.

pub struct Item {
    pub id: u32,
    pub name: String,
    pub kind: String,
    pub description: String,
    pub level: u32,
    pub min_attack: u32,
    pub max_attack: u32,
    pub defense: u32,
    pub dodge: u32,
    pub hp: u32,
    pub mp: u32,
    pub magic_attack: u32,
    pub magic_defense: u32,
}

pub fn items(data: &[u8]) -> Vec<Item> {
    let mut key = [0u8; 128];
    let mut seed = 0x2537u32;
    for k in &mut key {
        seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
        *k = (seed >> 16) as u8;
    }
    let text: String = data
        .iter()
        .enumerate()
        .map(|(i, &b)| (b ^ key[i % 128]).rotate_right(i as u32 % 8) as char)
        .collect();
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
        level: n(4),
        max_attack: n(14),
        min_attack: n(15),
        defense: n(16),
        dodge: n(18),
        hp: n(19),
        mp: n(20),
        magic_attack: n(30),
        magic_defense: n(31),
    })
}
