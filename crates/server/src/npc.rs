//! Server-side NPCs and their dialogs.

use glam::IVec2;
use net::{Cell, DialogInput, DialogOption, Down, Hero, NpcDialog};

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

    #[allow(dead_code)]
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
}

pub type Handler = Box<dyn Fn(&Hero, u8, &str) -> Reply + Send>;

pub struct Npc {
    pub id: u32,
    pub name: String,
    pub look: u32,
    pub dir: u8,
    pub map: u32,
    pub cell: IVec2,
    handler: Handler,
}

impl Npc {
    pub fn new(
        id: u32,
        name: impl Into<String>,
        look: u32,
        dir: u8,
        map: u32,
        cell: IVec2,
        handler: impl Fn(&Hero, u8, &str) -> Reply + Send + 'static,
    ) -> Self {
        Self { id, name: name.into(), look, dir: dir % 8, map, cell, handler: Box::new(handler) }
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
