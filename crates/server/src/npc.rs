//! Server-side NPCs and their dialogs.

use glam::IVec2;
use data::{Job, MapId};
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
    Teleport { map: MapId, cell: Cell, fare: u32 },
    OpenShop,
}

type Handler = Box<dyn Fn(&Hero, u8, &str) -> Reply + Send>;

pub struct Npc {
    pub id: u32,
    /// Its key in `data/npcs.toml`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub key: String,
    name: String,
    look: u32,
    dir: u8,
    pub map: MapId,
    pub cell: IVec2,
    pub shop: Vec<u32>,
    handler: Handler,
}

impl Npc {
    pub fn in_reach(&self, map: MapId, cell: IVec2) -> bool {
        self.map == map && cell.x.abs_diff(self.cell.x).max(cell.y.abs_diff(self.cell.y)) <= TALK_REACH as u32
    }
    pub fn new(
        id: u32,
        name: impl Into<String>,
        look: u32,
        dir: u8,
        map: MapId,
        cell: IVec2,
        handler: impl Fn(&Hero, u8, &str) -> Reply + Send + 'static,
    ) -> Self {
        Self { id, key: String::new(), name: name.into(), look, dir: dir % 8, map, cell, shop: Vec::new(), handler: Box::new(handler) }
    }

    pub fn shop(
        id: u32,
        name: impl Into<String>,
        look: u32,
        dir: u8,
        map: MapId,
        cell: IVec2,
        items: Vec<u32>,
    ) -> Self {
        Self {
            id,
            key: String::new(),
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

/// Every NPC in `data/npcs.toml`, numbered in its order.
pub fn from_data() -> Vec<Npc> {
    (1..).zip(&data::get().npcs).map(|(id, npc)| Npc { key: npc.key.clone(), ..from(id, npc) }).collect()
}

fn from(id: u32, npc: &'static data::Npc) -> Npc {
    let (map, cell) = (npc.place.map, IVec2::from_array(npc.place.at));
    let spec = match &npc.job {
        Job::Sells(items) => return Npc::shop(id, &npc.name, npc.look, npc.dir, map, cell, items.clone()),
        Job::Teleports(spec) => spec,
    };
    Npc::new(id, &npc.name, npc.look, npc.dir, map, cell, move |hero, opt, _input| {
        if opt == 0 {
            let mut dlg = DialogBuilder::new().face(spec.face);
            for line in &spec.text {
                dlg = dlg.text(line);
            }
            for (i, (name, _)) in spec.destinations.iter().enumerate() {
                dlg = dlg.option((i + 1) as u8, name);
            }
            return Reply::Show(dlg.close(&spec.leave).build());
        }
        let Some((_, to)) = usize::from(opt).checked_sub(1).and_then(|i| spec.destinations.get(i)) else {
            return Reply::Close;
        };
        if hero.silver < spec.fare {
            return Reply::Show(
                DialogBuilder::new()
                    .face(spec.face)
                    .text(data::text("fare_missing").replace("%s", &spec.fare.to_string()))
                    .close(data::text("understood"))
                    .build(),
            );
        }
        Reply::Teleport { map: to.map, cell: to.at, fare: spec.fare }
    })
}
