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
