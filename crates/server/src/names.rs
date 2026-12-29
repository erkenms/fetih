//! Names of heroes and guilds that would pass for the game's own people.

/// Nobody's name begins or ends with these.
const TEAM: [&str; 6] = [
    "admin",
    "gamemaster",
    "moderator",
    "yonetici",
    "yonetim",
    "fetihekibi",
];
/// Nobody's name is one of these.
const OFFICE: [&str; 5] = ["gm", "system", "sistem", "support", "destek"];

/// `name` as one reads it in haste: small, without spaces and marks, digits as the letters they
/// stand for.
fn plain(name: &str) -> String {
    let letter = |c| match c {
        '0' | 'ö' | 'ó' | 'ò' | 'ô' => 'o',
        '1' | 'í' | 'ì' | 'î' => 'i',
        '3' | 'é' | 'è' | 'ê' | 'ë' => 'e',
        '4' | 'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
        '5' | 'ş' => 's',
        'ü' | 'ú' | 'ù' | 'û' => 'u',
        'ç' => 'c',
        'ğ' => 'g',
        c => c,
    };
    let folded = store::fold(name);
    folded.chars().filter(|c| *c != ' ').map(letter).collect()
}

/// Whether `name` would pass for the team's, or for a keeper's in any language.
pub fn poses(name: &str) -> bool {
    let read = plain(name);
    let badge = name.strip_prefix("GM").and_then(|rest| rest.chars().next());
    badge.is_some_and(|c| !c.is_lowercase())
        || TEAM
            .iter()
            .any(|t| read.starts_with(t) || read.ends_with(t))
        || OFFICE.contains(&read.as_str())
        || (data::Lang::ALL.iter())
            .flat_map(|&lang| &data::of(lang).npcs)
            .any(|npc| plain(&npc.name) == read)
}

#[test]
fn who_passes_for_the_team_is_known() {
    for name in [
        "GM",
        "gm",
        "GMAli",
        "GM Ekibi",
        "Adm1n",
        "AdminAli",
        "Yönetim",
        "Artisan Wind",
        "RüzgarUsta",
    ] {
        assert!(poses(name), "{name}");
    }
    for name in ["Badminton", "Gmze", "Fetih", "Yavuz", "Sistemci"] {
        assert!(!poses(name), "{name}");
    }
}
