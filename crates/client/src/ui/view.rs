//! Inspect another player's equipment (`CDlgViewData` 580-4168 and `CDlgNpcEquip` 0-258).

use super::*;

pub(super) const WINDOW_KEY: &str = "0-258";
pub(super) const CLOSE_KEY: &str = "258-1384";
pub(super) const BTN_KEY: &str = "580-4168";

const PAGE_OFFSET: Vec2 = Vec2::new(43.0, 54.0);
const CLOSE_AT: Vec2 = Vec2::new(239.0, 38.0);
const WINDOW_SIZE: Vec2 = Vec2::new(262.0, 550.0);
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
    pub(super) fn register_view_controls(controls: &mut HashMap<String, Control>) {
        controls.insert(
            WINDOW_KEY.into(),
            Control {
                pos: Vec2::new(762.0, 65.0),
                size: WINDOW_SIZE,
                base: 6,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            CLOSE_KEY.into(),
            Control {
                pos: CLOSE_AT,
                size: Vec2::splat(13.0),
                base: 6,
                ani: None,
                stacked: false,
            },
        );
    }

    pub fn open_view_equip(&mut self, info: net::PeerEquip) {
        self.view_equip = Some(PeerEquipView::new(info));
    }

    pub fn close_view_equip(&mut self) {
        self.view_equip = None;
    }

    pub fn view_figure(&self) -> Option<Vec2> {
        self.view_equip.as_ref()?;
        Some(self.at(WINDOW_KEY)? + PAGE_OFFSET + Vec2::new(FIGURE_X, 225.0))
    }

    pub(super) fn view_btn_at(&self) -> Vec2 {
        let bar = self.bar_at();
        Vec2::new(
            bar.x + bar::SIZE.x - BTN_SIZE.x,
            bar.y - BTN_SIZE.y - BTN_GAP,
        )
    }

    /// `CDlgViewData` (`580-4168`, `Button411`): magnifying-glass toggle button.
    pub(super) fn view_button(&mut self, gfx: &mut Gfx, f: &mut Frame) {
        let at = self.view_btn_at();
        let active = self.picking_view || self.down.as_deref() == Some(BTN_KEY);
        let path = if active {
            "data/main/NpcEquipClick.dds"
        } else {
            "data/main/NpcEquip.dds"
        };
        if let Some(tex) = gfx.texture_size(path) {
            f.quad(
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

    pub(super) fn view_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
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
        if let Some(path) = self.picture("openhole_equipoutbg", 0).map(str::to_owned) {
            self.pic(gfx, f, &path, at);
        }
        self.hot.push((WINDOW_KEY.into(), at, size, false));
        self.sheet_plate
            .draw(gfx, f, &self.title, at, data::text("page_equipment"), dpi);
        self.draw_level_orb(gfx, f, at, info.level);
        self.button(gfx, f, CLOSE_KEY, "public_closesignbtn");

        let page = at + PAGE_OFFSET;
        let name_px = self.font.fit(&info.name, HEADER_W, PX);
        self.font.draw(
            gfx,
            f,
            &info.name,
            page + Vec2::new(1.0, 2.0),
            name_px,
            NAME_COLOR,
            dpi,
        );
        let class_name = self.profession_name(Profession(info.profession));
        if !class_name.is_empty() {
            let class_px = self.font.fit(class_name, HEADER_W, 12.0);
            self.font.draw(
                gfx,
                f,
                class_name,
                page + Vec2::new(1.0, 20.0),
                class_px,
                SUB_COLOR,
                dpi,
            );
        }
        let line = f.hairline();
        for (i, &(gear, [x, y, w, h])) in DOLL.iter().enumerate() {
            let (pos, slot_size) = f.snap_rect(page + Vec2::new(x, y), Vec2::new(w, h) * DOLL_GRID);
            let inner = slot_size - line;
            kit::fill(gfx, f, pos, slot_size, BLACK);
            self.item_well(gfx, f, pos, inner);
            for col in 1..w as usize {
                let x = f.snap_point(pos + Vec2::X * (col as f32 * DOLL_GRID)).x - line;
                kit::fill(
                    gfx,
                    f,
                    Vec2::new(x, pos.y),
                    Vec2::new(line, inner.y),
                    [0., 0., 0., 0.65],
                );
            }
            for row in 1..h as usize {
                let y = f.snap_point(pos + Vec2::Y * (row as f32 * DOLL_GRID)).y - line;
                kit::fill(
                    gfx,
                    f,
                    Vec2::new(pos.x, y),
                    Vec2::new(inner.x, line),
                    [0., 0., 0., 0.65],
                );
            }
            if let Some(stack) = inv.worn[gear as usize] {
                let (iw, ih) = rules::gear::size(stack.id);
                let (iw, ih) = (iw.min(w as usize), ih.min(h as usize));
                let [col, row] =
                    rules::gear::clamp_gear_pos(gear, stack.id, worn_pos[gear as usize]);
                let (item_pos, item_size) = f.snap_rect(
                    pos + Vec2::new(col as f32, row as f32) * DOLL_GRID,
                    Vec2::new(iw as f32, ih as f32) * DOLL_GRID,
                );
                let item_inner = item_size - line;
                let key = format!("view-gear {i}");
                let hovered = !self.dragging() && self.hit(self.mouse) == Some(key.as_str());
                self.hot.push((key, item_pos, item_size, false));
                self.item_well(gfx, f, item_pos, item_inner);
                self.framed_item(gfx, f, stack, item_pos, item_inner, hovered);
            } else {
                let key = engraving_key(gear);
                let uv = [0., 0., 1., 1.];
                if let Some(source) = gfx.texture_size(&key) {
                    let centre = pos + inner * 0.5;
                    let margin = if w > 1.0 { 7.0 } else { ITEM_PAD };
                    let scale = ((inner - 2.0 * margin) / source).min_element();
                    let shown = source * scale;
                    let shown = match gear {
                        Gear::Boots => shown * 0.70,
                        Gear::Head => shown * 0.85,
                        Gear::Left => shown * Vec2::new(1.0, 1.15),
                        _ => shown,
                    };
                    if gear == Gear::Right {
                        let axis = Vec2::from_angle(-0.28);
                        let half = shown * 0.59;
                        let corners = [
                            Vec2::NEG_ONE,
                            Vec2::new(1., -1.),
                            Vec2::ONE,
                            Vec2::new(-1., 1.),
                        ];
                        f.quad_points(
                            &key,
                            corners.map(|p| centre + axis.rotate(p * half)),
                            uv,
                            WHITE,
                        );
                    } else {
                        f.quad(&key, centre - shown * 0.5, shown, uv, WHITE);
                    }
                }
            }
        }
        if let Some(spouse) = &info.spouse {
            let line = format!("{}: {spouse}", data::text("role_spouse"));
            let px = self.font.fit(&line, 198.0, 12.0);
            self.font.draw(
                gfx,
                f,
                &line,
                page + Vec2::new(1.0, 412.0),
                px,
                SUB_COLOR,
                dpi,
            );
        }
    }
}
