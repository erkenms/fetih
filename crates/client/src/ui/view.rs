//! Inspect a player's or guard's equipment (`CDlgViewData` 580-4168 and `CDlgNpcEquip` 0-258).

use super::*;

pub(super) const WINDOW_KEY: &str = "0-258";
pub(super) const CLOSE_KEY: &str = "258-1384";
pub(super) const BTN_KEY: &str = "580-4168";
pub(super) const INVITE_KEY: &str = "guild-invite";
const INVITE: Vec2 = Vec2::new(120.0, 22.0);

const PAGE_OFFSET: Vec2 = Vec2::new(43.0, 54.0);
pub(super) const CLOSE_AT: Vec2 = Vec2::new(239.0, 38.0);
pub(super) const WINDOW_SIZE: Vec2 = Vec2::new(262.0, 550.0);
/// `data/main/NpcEquip.dds` opaque bounds inside its 64 × 64 texture: (1, 0, 36, 33).
const BTN_SIZE: Vec2 = Vec2::new(36.0, 34.0);
const BTN_GAP: f32 = 4.0;
const HEADER_W: f32 = 130.0;
const NAME_COLOR: [f32; 4] = [1.0, 0.9, 0.55, 1.0];
const SUB_COLOR: [f32; 4] = [0.85, 0.9, 0.95, 1.0];

pub struct PeerEquipView {
    name: String,
    profession: Profession,
    level: u32,
    floor: u32,
    spouse: Option<String>,
    guild: Option<String>,
    hero: bool,
    pub look: rules::hero::Look,
    pub inv: Inventory,
    worn_pos: [[u8; 2]; net::WORN_SLOTS],
}

impl PeerEquipView {
    pub fn new(info: net::PeerEquip) -> Self {
        let inv = Inventory::from_stacks(&[], &info.worn, &[], false);
        let mut worn_pos = [[0, 0]; net::WORN_SLOTS];
        for (dst, src) in worn_pos.iter_mut().zip(&info.worn_pos) {
            *dst = *src;
        }
        Self {
            name: info.name,
            profession: Profession(info.profession),
            level: info.level,
            floor: info.floor,
            spouse: info.spouse,
            guild: info.guild,
            hero: true,
            look: rules::hero::look(&inv, info.body, info.hair),
            inv,
            worn_pos,
        }
    }

    pub fn guard(kind: &data::Monster) -> Self {
        let data = data::get();
        let mut inv = Inventory::default();
        let mut worn_pos = [[0, 0]; net::WORN_SLOTS];
        for key in [
            "gold_helmet",
            "lion_armor",
            "loyal_sword",
            "steel_shield",
            "kylin_boots",
        ] {
            let id = data.items[key];
            let slot = Gear::of(id).unwrap();
            inv.worn[slot as usize] = Some(Stack::new(id, 1));
            worn_pos[slot as usize] = rules::gear::default_gear_pos(slot, id);
        }
        Self {
            name: kind.name.clone(),
            profession: Profession(data.profession_named("warrior").unwrap().id),
            level: kind.level,
            floor: 0,
            spouse: None,
            guild: None,
            hero: false,
            look: rules::hero::Look::monster(kind.look),
            inv,
            worn_pos,
        }
    }
}

impl Ui {
    /// Over the other windows, whether open already or not.
    pub fn show_view_equip(&mut self, view: PeerEquipView) {
        self.view_equip = Some(view);
        self.raise(WINDOW_KEY);
    }

    pub fn close_view_equip(&mut self) {
        self.view_equip = None;
    }

    pub fn view_figure(&self) -> Option<Vec2> {
        self.view_equip.as_ref()?;
        Some(self.at(WINDOW_KEY)? + PAGE_OFFSET + FIGURE)
    }

    pub(super) fn view_btn_at(&self) -> Vec2 {
        let bar = self.bar_at();
        Vec2::new(
            bar.x + bar::SIZE.x - BTN_SIZE.x,
            bar.y - BTN_SIZE.y - BTN_GAP,
        )
    }

    /// `CDlgViewData` (`580-4168`, `Button411`): magnifying-glass toggle button.
    pub(super) fn view_button(&mut self, pen: &mut Pen) {
        let at = self.view_btn_at();
        let active = self.picking_view || self.held(BTN_KEY);
        let path = if active {
            "data/main/NpcEquipClick.dds"
        } else {
            "data/main/NpcEquip.dds"
        };
        pen.fill(at, BTN_SIZE, kit::WELL);
        if let Some(tex) = pen.gfx.texture_size(path) {
            pen.f.quad(
                path,
                at,
                BTN_SIZE,
                [0.0, 0.0, BTN_SIZE.x / tex.x, BTN_SIZE.y / tex.y],
                WHITE,
            );
        }
        let edge = if active { RIDING } else { kit::BRASS };
        pen.outline(at, BTN_SIZE, edge);
        self.touch(BTN_KEY, at, BTN_SIZE, true);
    }

    pub(super) fn view_item_under_mouse(&self) -> Option<Stack> {
        let view = self.view_equip.as_ref()?;
        let i = self
            .hit(self.mouse)?
            .strip_prefix("view-gear ")?
            .parse::<usize>()
            .ok()?;
        let gear = DOLL.get(i)?.0;
        view.inv.worn[gear as usize]
    }

    pub(super) fn view_window(&mut self, pen: &mut Pen) {
        let Some(view) = self.view_equip.as_ref() else {
            return;
        };
        let Some(at) = self.at(WINDOW_KEY) else {
            return;
        };
        let name = view.name.clone();
        let mut class = self.profession_name(view.profession).to_string();
        if view.floor > 0 {
            class = format!("{class}, {}", super::floor_name(view.floor));
        }
        let level = view.level;
        let spouse = view.spouse.clone();
        let (guild, hero) = (view.guild.clone(), view.hero);
        let inv = view.inv;
        let worn_pos = view.worn_pos;
        let size = self.size(WINDOW_KEY);
        self.sheet_window(pen, at, data::text("page_equipment"));
        self.touch(WINDOW_KEY, at, size, false);
        self.draw_level_orb(pen, at, level);
        self.button(pen, CLOSE_KEY, "public_closesignbtn");

        let page = at + PAGE_OFFSET;
        let name_at = page + Vec2::new(1.0, 2.0);
        self.fitted(pen, &name, name_at, HEADER_W, PX, NAME_COLOR);
        let class_at = page + Vec2::new(1.0, 20.0);
        self.fitted(pen, &class, class_at, HEADER_W, PX, SUB_COLOR);
        for (i, &(gear, _)) in DOLL.iter().enumerate() {
            let item = inv.worn[gear as usize].map(|stack| {
                let kept = worn_pos[gear as usize];
                let [col, row] = rules::gear::clamp_gear_pos(gear, stack.id, kept);
                (stack, (col.into(), row.into()))
            });
            self.gear_slot(pen, i, page, "view-gear", item);
        }
        if let Some(spouse) = spouse {
            let line = format!("{}: {spouse}", data::text("role_spouse"));
            let at = page + Vec2::new(1.0, 412.0);
            self.fitted(pen, &line, at, 198.0, PX, SUB_COLOR);
        }
        let at = page + Vec2::new(1.0, 430.0);
        if let Some(guild) = guild {
            let line = format!("{}: {guild}", data::text("guild"));
            self.fitted(pen, &line, at, 198.0, PX, SUB_COLOR);
        } else if hero && self.pm.guild.is_some() {
            let word = data::text("guild_invite");
            self.word_button(pen, INVITE_KEY, (at, INVITE), word, Look::Up);
        }
    }

    /// Asks the hero looked at into the guild.
    pub(super) fn invite_viewed(&mut self) {
        if let Some(view) = &self.view_equip {
            let name = view.name.clone();
            self.guild_acts.push(net::GuildAct::Invite(name));
        }
    }
}
