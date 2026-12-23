//! Inspect another player's equipment (`CDlgViewData` 580-4168 and `CDlgNpcEquip` 0-258).

use super::*;

pub(super) const WINDOW_KEY: &str = "0-258";
pub(super) const CLOSE_KEY: &str = "258-1384";
pub(super) const BTN_KEY: &str = "580-4168";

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
    pub info: net::PeerEquip,
    pub inv: Inventory,
    pub worn_pos: [[u8; 2]; net::WORN_SLOTS],
}

impl PeerEquipView {
    pub fn new(info: net::PeerEquip) -> Self {
        let inv = Inventory::from_stacks(&[], &info.worn, &[], false);
        let mut worn_pos = [[0, 0]; net::WORN_SLOTS];
        for (dst, src) in worn_pos.iter_mut().zip(&info.worn_pos) {
            *dst = *src;
        }
        Self {
            info,
            inv,
            worn_pos,
        }
    }
}

impl Ui {
    pub fn open_view_equip(&mut self, info: net::PeerEquip) {
        self.view_equip = Some(PeerEquipView::new(info));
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
        if let Some(tex) = pen.gfx.texture_size(path) {
            pen.f.quad(
                path,
                at,
                BTN_SIZE,
                [0.0, 0.0, BTN_SIZE.x / tex.x, BTN_SIZE.y / tex.y],
                WHITE,
            );
        }
        self.hot.push((BTN_KEY.into(), at, BTN_SIZE, true));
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
        let info = view.info.clone();
        let inv = view.inv;
        let worn_pos = view.worn_pos;
        let size = self.size(WINDOW_KEY);
        self.sheet_window(pen, at, data::text("page_equipment"));
        self.hot.push((WINDOW_KEY.into(), at, size, false));
        self.draw_level_orb(pen, at, info.level);
        self.button(pen, CLOSE_KEY, "public_closesignbtn");

        let page = at + PAGE_OFFSET;
        let name_at = page + Vec2::new(1.0, 2.0);
        self.fitted(pen, &info.name, name_at, HEADER_W, PX, NAME_COLOR);
        let class = self.profession_name(Profession(info.profession));
        let class_at = page + Vec2::new(1.0, 20.0);
        self.fitted(pen, class, class_at, HEADER_W, PX, SUB_COLOR);
        for (i, &(gear, _)) in DOLL.iter().enumerate() {
            let item = inv.worn[gear as usize].map(|stack| {
                let kept = worn_pos[gear as usize];
                let [col, row] = rules::gear::clamp_gear_pos(gear, stack.id, kept);
                (stack, (col.into(), row.into()))
            });
            self.gear_slot(pen, i, page, "view-gear", item);
        }
        if let Some(spouse) = &info.spouse {
            let line = format!("{}: {spouse}", data::text("role_spouse"));
            let at = page + Vec2::new(1.0, 412.0);
            self.fitted(pen, &line, at, 198.0, PX, SUB_COLOR);
        }
    }
}
