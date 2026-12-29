//! Names of heroes and guilds that would pass for the game's own people.

/// Nobody's name holds these.
const TEAM: [&str; 7] = [
    "gamemaster",
    "moderator",
    "yonetici",
    "yonetim",
    "destek",
    "support",
    "fetihekibi",
];
/// Nobody's name begins or ends with these: a Badminton is free.
const ENDS: [&str; 2] = ["admin", "fetihteam"];
/// Nobody's name is one of these.
const OFFICE: [&str; 3] = ["gm", "system", "sistem"];

/// `name` as one reads it in haste: small, without spaces and marks, digits as the letters they
/// stand for.
fn plain(name: &str) -> String {
    let letter = |c| match c {
        '0' | 'ò'..='ö' | 'ø' | 'ō'..='ő' => 'o',
        '1' | 'ì'..='ï' | 'ĩ'..='ı' => 'i',
        '3' | 'è'..='ë' | 'ē'..='ě' => 'e',
        '4' | 'à'..='å' | 'ā'..='ą' => 'a',
        '5' | 'ś'..='š' => 's',
        'ù'..='ü' | 'ũ'..='ų' => 'u',
        'ç' | 'ć'..='č' => 'c',
        'ĝ'..='ģ' => 'g',
        'ñ' | 'ń'..='ň' => 'n',
        'ý' | 'ÿ' | 'ŷ' => 'y',
        'ď' | 'đ' => 'd',
        'ţ'..='ŧ' => 't',
        c => c,
    };
    let folded = store::fold(name);
    folded.chars().filter(|c| *c != ' ').map(letter).collect()
}

/// Whether `name` wears GM as the team does: GMAli, AliGM, Resmi GM, GmAli, not Gmze.
fn badge(name: &str) -> bool {
    let capital = |c: Option<char>| c.is_none_or(|c| !c.is_lowercase());
    let first = name.strip_prefix("GM").or(name.strip_prefix("Gm"));
    first
        .or(name.strip_prefix("gm"))
        .is_some_and(|rest| capital(rest.chars().next()))
        || name.ends_with("GM")
        || name.split(' ').any(|word| word.eq_ignore_ascii_case("gm"))
}

/// Whether `name` would pass for the team's, or for a keeper's in any language. A trade, as
/// Berber or Demirci, is a name like others.
pub fn poses(name: &str) -> bool {
    let read = plain(name);
    // A small L stands for an I.
    let read = [read.replace('l', "i"), read];
    badge(name)
        || read.iter().any(|read| {
            TEAM.iter().any(|t| read.contains(t))
                || ENDS
                    .iter()
                    .any(|t| read.starts_with(t) || read.ends_with(t))
                || OFFICE.contains(&read.as_str())
        })
        || (data::Lang::ALL.iter())
            .flat_map(|&lang| &data::of(lang).npcs)
            .filter(|npc| npc.job.is_some())
            .filter(|npc| npc.name.chars().filter(|c| c.is_uppercase()).count() > 1)
            .any(|npc| plain(&npc.name) == read[1])
}

#[test]
fn who_passes_for_the_team_is_known() {
    for name in [
        "GM",
        "gm",
        "GMAli",
        "AliGM",
        "Resmi GM",
        "gmAli",
        "GM Ekibi",
        "Adm1n",
        "Admln",
        "Admïn",
        "AdminAli",
        "Yönetim",
        "OyunYöneticisi",
        "Fetih Destek",
        "ArtisanWind",
        "Rüzgar Usta",
    ] {
        assert!(poses(name), "{name}");
    }
    for name in [
        "Badminton",
        "Gmze",
        "Fetih",
        "Yavuz",
        "Sistemci",
        "Berber",
        "Demirci",
        "Nightmare",
        "Zebra",
        "Ali",
    ] {
        assert!(!poses(name), "{name}");
    }
}
