//! Server-side NPCs and their dialogs.

use std::collections::{HashMap, HashSet};

use glam::IVec2;
use net::{Cell, DialogInput, DialogOption, Down, Hero, NpcDialog};
use tq::item::Item;

/// Option ID that closes the dialog without another server step (Conquer's `NoOption`).
pub const CLOSE_OPTION: u8 = 255;
/// Maximum distance in cells from which a hero can talk to an NPC.
pub const TALK_REACH: i32 = 18;

#[derive(Default)]
pub struct DialogBuilder {
    face: Option<u16>,
    text: Vec<String>,
    options: Vec<DialogOption>,
    input: Option<DialogInput>,
}

impl DialogBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn face(mut self, face: u16) -> Self {
        self.face = Some(face);
        self
    }

    pub fn text(mut self, line: impl Into<String>) -> Self {
        self.text.push(line.into());
        self
    }

    pub fn option(mut self, id: u8, text: impl Into<String>) -> Self {
        self.options.push(DialogOption { id, text: text.into() });
        self
    }

    pub fn close(self, text: impl Into<String>) -> Self {
        self.option(CLOSE_OPTION, text)
    }

    #[cfg(test)]
    pub fn input(mut self, id: u8, max_len: u16, prompt: impl Into<String>) -> Self {
        self.input = Some(DialogInput { id, max_len, prompt: prompt.into() });
        self
    }

    pub fn build(self) -> NpcDialog {
        NpcDialog { face: self.face, text: self.text, options: self.options, input: self.input }
    }
}

/// What an NPC handler asks the world to do in response to a hero talking or picking an option.
pub enum Reply {
    Show(NpcDialog),
    Close,
    Teleport { map: u32, cell: Cell, fare: u32 },
    OpenShop,
}

type Handler = Box<dyn Fn(&Hero, u8, &str) -> Reply + Send>;

pub struct Npc {
    pub id: u32,
    name: String,
    look: u32,
    dir: u8,
    pub map: u32,
    pub cell: IVec2,
    pub shop: Vec<u32>,
    handler: Handler,
}

impl Npc {
    pub fn in_reach(&self, map: u32, cell: IVec2) -> bool {
        self.map == map && cell.x.abs_diff(self.cell.x).max(cell.y.abs_diff(self.cell.y)) <= TALK_REACH as u32
    }
    pub fn new(
        id: u32,
        name: impl Into<String>,
        look: u32,
        dir: u8,
        map: u32,
        cell: IVec2,
        handler: impl Fn(&Hero, u8, &str) -> Reply + Send + 'static,
    ) -> Self {
        Self { id, name: name.into(), look, dir: dir % 8, map, cell, shop: Vec::new(), handler: Box::new(handler) }
    }

    pub fn shop(
        id: u32,
        name: impl Into<String>,
        look: u32,
        dir: u8,
        map: u32,
        cell: IVec2,
        items: Vec<u32>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            look,
            dir: dir % 8,
            map,
            cell,
            shop: items,
            handler: Box::new(|_, _, _| Reply::OpenShop),
        }
    }

    pub fn appearance(&self) -> Down {
        Down::NpcAppear {
            id: self.id,
            name: self.name.clone(),
            look: self.look,
            dir: self.dir,
            cell: self.cell.to_array(),
        }
    }

    pub fn talk(&self, hero: &Hero, option: u8, input: &str) -> Reply {
        if option == CLOSE_OPTION {
            return Reply::Close;
        }
        (self.handler)(hero, option, input)
    }
}

struct Destination {
    name: &'static str,
    map: u32,
    cell: Cell,
}

struct TeleporterSpec {
    id: u32,
    name: &'static str,
    look: u32,
    dir: u8,
    map: u32,
    cell: Cell,
    fare: u32,
    face: u16,
    text: &'static [&'static str],
    destinations: &'static [Destination],
    close: &'static str,
}

const DEFAULT_CLOSE: &str = "Sadece geçiyordum.";

const TELEPORTERS: &[TeleporterSpec] = &[
    TeleporterSpec {
        id: 10050,
        name: "Kondüktör",
        look: 28,
        dir: 0,
        map: 1002,
        cell: [435, 440],
        fare: 100,
        face: 1,
        text: &["Nereye gidiyorsun? 100 gümüş karşılığında seni ışınlayabilirim."],
        destinations: &[
            Destination { name: "Anka Kalesi", map: 1002, cell: [958, 555] },
            Destination { name: "Çöl Şehri", map: 1002, cell: [69, 473] },
            Destination { name: "Maymun Dağı", map: 1002, cell: [555, 957] },
            Destination { name: "Kuş Adası", map: 1002, cell: [232, 190] },
            Destination { name: "Maden Mağarası", map: 1002, cell: [53, 399] },
            Destination { name: "Market", map: 1036, cell: [211, 196] },
        ],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 10051,
        name: "Kondüktör",
        look: 28,
        dir: 0,
        map: 1000,
        cell: [478, 631],
        fare: 100,
        face: 1,
        text: &["Nereye gidiyorsun? 100 gümüş karşılığında seni ışınlayabilirim."],
        destinations: &[
            Destination { name: "İkiz Şehir", map: 1000, cell: [971, 666] },
            Destination { name: "Mistik Kale", map: 1000, cell: [85, 323] },
            Destination { name: "Market", map: 1036, cell: [211, 196] },
        ],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 10052,
        name: "Kondüktör",
        look: 28,
        dir: 7,
        map: 1011,
        cell: [228, 255],
        fare: 100,
        face: 1,
        text: &["Nereye gidiyorsun? 100 gümüşe seni her yere ışınlayabilirim."],
        destinations: &[
            Destination { name: "İkiz Şehir", map: 1011, cell: [11, 376] },
            Destination { name: "Market", map: 1036, cell: [211, 196] },
        ],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 10053,
        name: "Kondüktör",
        look: 28,
        dir: 6,
        map: 1020,
        cell: [566, 622],
        fare: 100,
        face: 1,
        text: &["Yalnızca 100 gümüşe seni uzak bir yere ışınlayabilirim. Lütfen gideceğin yeri seç."],
        destinations: &[
            Destination { name: "İkiz Şehir", map: 1020, cell: [381, 21] },
            Destination { name: "Market", map: 1036, cell: [211, 196] },
        ],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 10056,
        name: "Kondüktör",
        look: 28,
        dir: 0,
        map: 1015,
        cell: [789, 566],
        fare: 100,
        face: 1,
        text: &["Nereye gidiyorsun? 100 gümüşe seni her yere ışınlayabilirim."],
        destinations: &[
            Destination { name: "İkiz Şehir", map: 1015, cell: [1010, 710] },
            Destination { name: "Market", map: 1036, cell: [211, 196] },
        ],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 10021,
        name: "ArenaMuhafızı",
        look: 26,
        dir: 0,
        map: 1002,
        cell: [459, 291],
        fare: 50,
        face: 7,
        text: &[
            "Arena açık. Başkalarına meydan okumaya buyur. Giriş ücreti yalnızca 50 gümüş.",
            "Arenada OÖ yaparsan tecrübe ya da giyili item kazanmaz, kaybetmezsin; öldüğün yerde canlanırsın.",
        ],
        destinations: &[Destination { name: "Arenaya gir.", map: 1005, cell: [51, 71] }],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 43,
        name: "KaptanAli",
        look: 39,
        dir: 1,
        map: 1002,
        cell: [512, 351],
        fare: 1000,
        face: 37,
        text: &["Senin için ne yapabilirim? 1000 gümüşe seni hapse ziyarete götürebilirim."],
        destinations: &[Destination { name: "Hapsi ziyaret et.", map: 6000, cell: [29, 72] }],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 45,
        name: "MarketKontrolör",
        look: 41,
        dir: 7,
        map: 1036,
        cell: [215, 220],
        fare: 0,
        face: 156,
        text: &["Marketten çıkmak ister misin? Seni bedavaya ışınlayabilirim."],
        destinations: &[Destination { name: "Evet, sağ ol.", map: 1002, cell: [430, 380] }],
        close: "Hayır, burada kalacağım.",
    },
    TeleporterSpec {
        id: 10054,
        name: "Çöl Muhafızı",
        look: 29,
        dir: 6,
        map: 1002,
        cell: [60, 463],
        fare: 0,
        face: 7,
        text: &["Burası Çöl Şehri'nin yolu. Ne kadar iyi olsan da ileri gitmek tehlikeli."],
        destinations: &[Destination { name: "Anlıyorum.", map: 1000, cell: [971, 666] }],
        close: "Sanırım burada kalacağım.",
    },
    TeleporterSpec {
        id: 7000,
        name: "LoncaKapısıBekçisi",
        look: 113,
        dir: 1,
        map: 1038,
        cell: [354, 345],
        fare: 0,
        face: 7,
        text: &["Buradan ayrılacak mısın?"],
        destinations: &[Destination { name: "Evet.", map: 1002, cell: [430, 380] }],
        close: "Hayır. Bir dakika bekle.",
    },
    TeleporterSpec {
        id: 102091,
        name: "LoncaKondüktörü2",
        look: 146,
        dir: 7,
        map: 1000,
        cell: [492, 669],
        fare: 500,
        face: 130,
        text: &["İkiz Şehir'deki Lonca Arenası'na gitmek ister misin? 500 gümüşe seni oraya ışınlayabilirim."],
        destinations: &[Destination { name: "Lütfen beni oraya ışınla.", map: 1038, cell: [350, 339] }],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 102093,
        name: "LoncaKondüktörü1",
        look: 145,
        dir: 7,
        map: 1015,
        cell: [743, 627],
        fare: 500,
        face: 130,
        text: &["İkiz Şehir'deki Lonca Arenası'na gitmek ister misin? 500 gümüşe seni oraya ışınlayabilirim."],
        destinations: &[Destination { name: "Lütfen beni oraya ışınla.", map: 1038, cell: [350, 339] }],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 102097,
        name: "LoncaKondüktörü3",
        look: 147,
        dir: 7,
        map: 1020,
        cell: [567, 584],
        fare: 500,
        face: 130,
        text: &["İkiz Şehir'deki Lonca Arenası'na gitmek ister misin? 500 gümüşe seni oraya ışınlayabilirim."],
        destinations: &[Destination { name: "Lütfen beni oraya ışınla.", map: 1038, cell: [350, 339] }],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 102063,
        name: "LoncaKondüktörü4",
        look: 148,
        dir: 7,
        map: 2054,
        cell: [383, 454],
        fare: 500,
        face: 130,
        text: &["İkiz Şehir'deki Lonca Arenası'na gitmek ister misin? 500 gümüşe seni oraya ışınlayabilirim."],
        destinations: &[Destination { name: "Lütfen beni oraya ışınla.", map: 1038, cell: [350, 339] }],
        close: DEFAULT_CLOSE,
    },
    TeleporterSpec {
        id: 1338,
        name: "Berber",
        look: 2,
        dir: 0,
        map: 700,
        cell: [37, 49],
        fare: 0,
        face: 6,
        text: &["Ayrılmaya hazır mısın?"],
        destinations: &[Destination { name: "Evet.", map: 1036, cell: [205, 196] }],
        close: "Henüz değil!",
    },
    TeleporterSpec {
        id: 10010,
        name: "KöyünBekçisi",
        look: 19,
        dir: 0,
        map: 1010,
        cell: [88, 31],
        fare: 0,
        face: 6,
        text: &["Doğuş Köyü'nden ayrılıp İkiz Şehir'e gitmeye hazır mısın?"],
        destinations: &[Destination { name: "Evet, beni İkiz Şehir'e gönder.", map: 1002, cell: [430, 380] }],
        close: "Henüz değil!",
    },
    TeleporterSpec {
        id: 1342,
        name: "Demirci",
        look: 10,
        dir: 0,
        map: 1354,
        cell: [901, 618],
        fare: 0,
        face: 6,
        text: &["Burası Labirent'in son katı. İkiz Şehir'e dönmeye hazır mısın?"],
        destinations: &[Destination { name: "Evet, lütfen.", map: 1002, cell: [430, 378] }],
        close: "Hazır değilim!",
    },
];

pub fn teleporters() -> Vec<Npc> {
    TELEPORTERS
        .iter()
        .map(|spec| {
            Npc::new(
                spec.id,
                spec.name,
                spec.look,
                spec.dir,
                spec.map,
                IVec2::from_array(spec.cell),
                move |hero, opt, _input| {
                    if opt == 0 {
                        let mut dlg = DialogBuilder::new().face(spec.face);
                        for &line in spec.text {
                            dlg = dlg.text(line);
                        }
                        for (i, dest) in spec.destinations.iter().enumerate() {
                            dlg = dlg.option((i + 1) as u8, dest.name);
                        }
                        return Reply::Show(dlg.close(spec.close).build());
                    }
                    let Some(dest) = usize::from(opt).checked_sub(1).and_then(|i| spec.destinations.get(i)) else {
                        return Reply::Close;
                    };
                    if hero.silver < spec.fare {
                        return Reply::Show(
                            DialogBuilder::new()
                                .face(spec.face)
                                .text(format!("Kusura bakma, {} gümüşün yok.", spec.fare))
                                .close("Anlıyorum.")
                                .build(),
                        );
                    }
                    Reply::Teleport { map: dest.map, cell: dest.cell, fare: spec.fare }
                },
            )
        })
        .collect()
}

struct ShopSpec {
    id: u32,
    name: &'static str,
    look: u32,
    dir: u8,
    map: u32,
    cell: Cell,
}

/// Shop NPCs in each city; IDs match `ini/Shop.dat`.
const SHOPS: &[ShopSpec] = &[
    // Twin City (1002)
    ShopSpec { id: 3, name: "Eczacı", look: 3, dir: 0, map: 1002, cell: [292, 272] },
    ShopSpec { id: 5, name: "Demirci", look: 5, dir: 0, map: 1002, cell: [296, 268] },
    ShopSpec { id: 4, name: "Zırhçı", look: 4, dir: 0, map: 1002, cell: [300, 264] },
    ShopSpec { id: 1, name: "Ambarcı", look: 1, dir: 0, map: 1002, cell: [304, 264] },
    ShopSpec { id: 423, name: "SeyyarSatıcı", look: 270, dir: 0, map: 1002, cell: [308, 268] },
    // Phoenix Castle (1011)
    ShopSpec { id: 10014, name: "Eczacı", look: 3, dir: 6, map: 1011, cell: [190, 250] },
    ShopSpec { id: 10013, name: "Demirci", look: 5, dir: 6, map: 1011, cell: [190, 246] },
    ShopSpec { id: 11, name: "Zırhçı", look: 11, dir: 6, map: 1011, cell: [203, 241] },
    ShopSpec { id: 4356, name: "Ambarcı", look: 1, dir: 6, map: 1011, cell: [168, 238] },
    // Ape City (1020)
    ShopSpec { id: 10030, name: "Eczacı", look: 3, dir: 0, map: 1020, cell: [561, 565] },
    ShopSpec { id: 10029, name: "Demirci", look: 5, dir: 0, map: 1020, cell: [552, 562] },
    ShopSpec { id: 4352, name: "Zırhçı", look: 4, dir: 0, map: 1020, cell: [557, 559] },
    ShopSpec { id: 4357, name: "Ambarcı", look: 1, dir: 0, map: 1020, cell: [531, 512] },
    // Desert City (1000)
    ShopSpec { id: 9, name: "Eczacı", look: 3, dir: 0, map: 1000, cell: [483, 628] },
    ShopSpec { id: 10, name: "Demirci", look: 989, dir: 0, map: 1000, cell: [486, 621] },
    ShopSpec { id: 10015, name: "Demirci", look: 988, dir: 0, map: 1000, cell: [486, 623] },
    ShopSpec { id: 4353, name: "Zırhçı", look: 990, dir: 0, map: 1000, cell: [493, 612] },
    ShopSpec { id: 4354, name: "Zırhçı", look: 991, dir: 0, map: 1000, cell: [494, 609] },
    ShopSpec { id: 4358, name: "Ambarcı", look: 992, dir: 7, map: 1000, cell: [467, 633] },
    ShopSpec { id: 4359, name: "Ambarcı", look: 993, dir: 7, map: 1000, cell: [467, 635] },
    // Bird Island (1015)
    ShopSpec { id: 10026, name: "Eczacı", look: 3, dir: 6, map: 1015, cell: [725, 568] },
    ShopSpec { id: 10025, name: "Demirci", look: 5, dir: 6, map: 1015, cell: [736, 565] },
    ShopSpec { id: 4355, name: "Zırhçı", look: 4, dir: 6, map: 1015, cell: [756, 562] },
    ShopSpec { id: 10023, name: "Ambarcı", look: 1, dir: 0, map: 1015, cell: [721, 541] },
    // Market (1036)
    ShopSpec { id: 141, name: "Eczacı", look: 3, dir: 2, map: 1036, cell: [198, 181] },
];

/// Equipment families grouped by shop category so every class gets its counterparts in a shop's
/// level range (e.g. Assassin throwing knives, Trojan epic sabers, HeavyRings, Archer hats/coats).
const COUNTERPART_GROUPS: &[&[u32]] = &[
    &[410, 420, 421, 430, 440, 450, 460, 480, 481, 490, 500, 510, 511, 530, 540, 560, 561, 580, 601, 610, 611, 612, 613, 614],
    &[111, 112, 113, 114, 118, 123, 141, 142, 143, 144, 145],
    &[130, 131, 133, 134, 135, 136, 139],
    &[117, 120, 121, 150, 151, 152, 160],
];

fn complete_counterparts(mut list: Vec<u32>, normal_items: &[&Item], by_id: &HashMap<u32, &Item>) -> Vec<u32> {
    list.retain(|id| by_id.contains_key(id));
    let mut bases: HashSet<u32> = list.iter().map(|id| id / 10).collect();
    let mut additions = Vec::new();
    for &group in COUNTERPART_GROUPS {
        let mut lo = u32::MAX;
        let mut hi = 0u32;
        for id in &list {
            if group.contains(&(id / 1000)) {
                let lv = by_id[id].level;
                lo = lo.min(lv);
                hi = hi.max(lv);
            }
        }
        if lo > hi {
            continue;
        }
        for &item in normal_items {
            if (lo..=hi).contains(&item.level)
                && group.contains(&(item.id / 1000))
                && bases.insert(item.id / 10)
            {
                additions.push((item.id / 1000, item.level, item.id));
            }
        }
    }
    additions.sort_unstable();
    list.extend(additions.into_iter().map(|(_, _, id)| id));
    list
}

pub fn shops(raw: &HashMap<u32, Vec<u32>>, catalog: &[Item]) -> Vec<Npc> {
    let by_id: HashMap<u32, &Item> = catalog.iter().map(|i| (i.id, i)).collect();
    let normal_items: Vec<&Item> = catalog.iter().filter(|i| i.id % 10 == 3 && i.price > 0).collect();
    SHOPS
        .iter()
        .filter_map(|spec| {
            let items = complete_counterparts(raw.get(&spec.id)?.clone(), &normal_items, &by_id);
            (!items.is_empty()).then(|| {
                Npc::shop(spec.id, spec.name, spec.look, spec.dir, spec.map, IVec2::from_array(spec.cell), items)
            })
        })
        .collect()
}
