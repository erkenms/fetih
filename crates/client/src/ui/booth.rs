use super::*;
use net::{
    BOOTH_COLS as COLS, BOOTH_HAWK_LIMIT, BOOTH_ROWS as ROWS, BankSlot, BoothAction, BoothView,
};

pub(super) const WINDOW_KEY: &str = "0-booth";
/// `CDlgMsgBox` asking to start vending, centred on the screen.
const ASK_KEY: &str = "0-boothask";
const ASK_SIZE: Vec2 = Vec2::new(290.0, 108.0);
const PAD: f32 = 26.0;
const HEADER_H: f32 = 38.0;
const FOOTER_H: f32 = 46.0;
const WINDOW_SIZE: Vec2 = Vec2::new(
    PAD * 2.0 + GRID * COLS as f32,
    HEADER_H + GRID * ROWS as f32 + FOOTER_H,
);
const PRICE_BG: [f32; 4] = [0.0, 0.0, 0.0, 0.72];

#[derive(Clone, Debug)]
enum BoothPrompt {
    /// Adding a new item from bag/bank at `cell`.
    Add {
        cell: usize,
        source: BankSlot,
        stack: Stack,
    },
    /// Changing the price of an already listed item at `cell`.
    Reprice { cell: usize, stack: Stack },
    /// Editing the overhead hawk/cry-out message.
    Hawk,
    /// Visitor confirming purchase of an item.
    Buy {
        cell: usize,
        stack: Stack,
        price: u32,
    },
}

pub(super) struct BoothUi {
    pub data: BoothView,
    pub visible: bool,
    pub price: TextInput,
    pub hawk: TextInput,
    pub drag: Option<(usize, Stack)>,
    drag_start: Option<Vec2>,
    prompt: Option<BoothPrompt>,
    grid: Vec2,
}

fn short_silver(n: u32) -> String {
    if n >= 1_000_000_000 {
        let b = n as f64 / 1_000_000_000.0;
        if b.fract() < 0.05 {
            format!("{}B", b as u32)
        } else {
            format!("{}B", data::number(format!("{b:.1}")))
        }
    } else if n >= 1_000_000 {
        let m = n as f64 / 1_000_000.0;
        if m.fract() < 0.05 {
            format!("{}M", m as u32)
        } else {
            format!("{}M", data::number(format!("{m:.1}")))
        }
    } else if n >= 10_000 {
        format!("{}K", n / 1_000)
    } else {
        data::number(n)
    }
}

impl Ui {
    pub(super) fn register_booth_controls(controls: &mut HashMap<String, Control>) {
        controls.insert(
            WINDOW_KEY.into(),
            Control {
                pos: Vec2::new(24.0, 96.0),
                size: WINDOW_SIZE,
                base: 0,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            ASK_KEY.into(),
            Control {
                pos: ((Vec2::new(1024.0, 768.0) - ASK_SIZE) / 2.0).floor(),
                size: ASK_SIZE,
                base: 5,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            "booth-price".into(),
            Control {
                pos: Vec2::new(0.0, 0.0),
                size: Vec2::new(180.0, 22.0),
                base: 0,
                ani: None,
                stacked: false,
            },
        );
        controls.insert(
            "booth-hawk-input".into(),
            Control {
                pos: Vec2::new(0.0, 0.0),
                size: Vec2::new(250.0, 22.0),
                base: 0,
                ani: None,
                stacked: false,
            },
        );
    }

    pub fn open_booth(&mut self, data: BoothView) {
        let mine = data.mine;
        if let Some(b) = &mut self.booth
            && b.data.owner == data.owner
            && b.data.npc == data.npc
        {
            b.data = data;
            b.visible = true;
            return;
        }
        let opened = mine && self.npc_opens_bag();
        if mine {
            self.close_shop();
            self.bag = true;
            self.shop_bag = self.shop_bag || opened;
        }
        self.booth = Some(BoothUi {
            data,
            visible: true,
            price: TextInput::new(10),
            hawk: TextInput::new(BOOTH_HAWK_LIMIT),
            drag: None,
            drag_start: None,
            prompt: None,
            grid: Vec2::ZERO,
        });
    }

    pub(super) fn booth_start_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32) {
        if self.booth_ask.is_some() {
            let ask = data::text("booth_start");
            self.confirm(
                gfx,
                f,
                dpi,
                ASK_KEY,
                ask,
                ["booth-start-ok", "booth-start-cancel"],
            );
        }
    }

    pub(super) fn booth_visible(&self) -> bool {
        self.booth.as_ref().is_some_and(|b| b.visible)
    }

    pub fn booth_active(&self) -> bool {
        self.booth.as_ref().is_some_and(|b| b.data.mine)
    }

    /// Re-opens the hidden window for our active booth.
    pub fn show_booth(&mut self) {
        if let Some(b) = &mut self.booth
            && b.data.mine
        {
            b.visible = true;
        }
    }

    /// Hides the window for our active booth without closing the booth itself
    /// (`CDlgMpcBooth::OnMpcboothBtnCloses`). For a visitor's booth, closes the view.
    pub(super) fn dismiss_booth_window(&mut self) {
        let mine = self.booth.as_ref().is_some_and(|b| b.data.mine);
        if mine {
            if let Some(b) = &mut self.booth {
                b.visible = false;
                b.prompt = None;
                b.drag = None;
                b.drag_start = None;
            }
            if matches!(
                self.chat_focus,
                ChatFocus::BoothPrice | ChatFocus::BoothHawk
            ) {
                self.chat_focus = ChatFocus::None;
            }
        } else {
            self.booth_acts.push(BoothAction::Close);
            self.close_booth();
        }
    }

    /// `CDlgXp::SetBooth()`: Quit Booth (`XpSkillType2`) and Open Booth (`XpSkillType3`)
    /// buttons in the same bottom-right slot as the Revive button.
    pub fn booth_buttons(&mut self, gfx: &mut Gfx, f: &mut Frame) {
        let Some(b) = &self.booth else { return };
        if !b.data.mine {
            return;
        }
        let hidden = !b.visible;
        let corner = self.screen - Vec2::new(2.0, kit::ORB_SHOWN.y - 4.0);
        let size = Vec2::splat(SPELL_CELL);
        let quit_at = corner - size;
        if let Some(path) = self.picture("xpskilltype2", 0)
            && draw_part(gfx, f, path, quit_at, size, (0.0, SPELL_CELL))
        {
            self.hot.push(("booth-quit".into(), quit_at, size, true));
        }
        if hidden {
            let open_at = quit_at - Vec2::new(SPELL_CELL + 4.0, 0.0);
            if let Some(path) = self.picture("xpskilltype3", 0)
                && draw_part(gfx, f, path, open_at, size, (0.0, SPELL_CELL))
            {
                self.hot.push(("booth-reopen".into(), open_at, size, true));
            }
        }
    }

    pub fn close_booth(&mut self) {
        if self.booth.take().is_some() && self.bank.is_none() && std::mem::take(&mut self.shop_bag)
        {
            self.bag = false;
        }
        if matches!(
            self.chat_focus,
            ChatFocus::BoothPrice | ChatFocus::BoothHawk
        ) {
            self.chat_focus = ChatFocus::None;
        }
    }

    pub(super) fn booth_locked(&self, slot: BankSlot) -> bool {
        self.booth
            .as_ref()
            .is_some_and(|b| b.data.mine && b.data.locked.contains(&slot))
    }

    pub(super) fn booth_prompt_open(&self) -> bool {
        self.booth.as_ref().is_some_and(|b| b.prompt.is_some())
    }

    pub(super) fn cancel_booth_prompt(&mut self) -> bool {
        let Some(b) = &mut self.booth else {
            return false;
        };
        if b.prompt.take().is_some() {
            if matches!(
                self.chat_focus,
                ChatFocus::BoothPrice | ChatFocus::BoothHawk
            ) {
                self.chat_focus = ChatFocus::None;
            }
            return true;
        }
        false
    }

    pub(super) fn confirm_booth_prompt(&mut self) {
        let Some(b) = &self.booth else { return };
        match &b.prompt {
            Some(BoothPrompt::Add { .. } | BoothPrompt::Reprice { .. }) => {
                self.booth_click("booth-price-ok");
            }
            Some(BoothPrompt::Hawk) => self.booth_click("booth-hawk-ok"),
            Some(BoothPrompt::Buy { .. }) => self.booth_click("booth-buy-ok"),
            None => {}
        }
    }

    pub(super) fn booth_drag(&self) -> Option<Stack> {
        Some(self.booth.as_ref()?.drag?.1)
    }

    pub(super) fn booth_item_under_mouse(&self) -> Option<(Stack, u32)> {
        let b = self.booth.as_ref()?;
        let cell: usize = self
            .hit(self.mouse)?
            .strip_prefix("booth-item ")?
            .parse()
            .ok()?;
        let entry = b.data.items.iter().find(|e| e.cell == cell)?;
        Some((entry.stack.into(), entry.price))
    }

    pub(super) fn booth_right_click(&mut self) -> bool {
        let Some(b) = &self.booth else {
            return false;
        };
        if !b.data.mine || b.prompt.is_some() {
            return false;
        }
        let Some(cell) = self
            .hit(self.mouse)
            .and_then(|k| k.strip_prefix("booth-item "))
            .and_then(|s| s.parse::<usize>().ok())
        else {
            return false;
        };
        self.booth_acts.push(BoothAction::Remove(cell));
        true
    }

    pub(super) fn booth_window(&mut self, gfx: &mut Gfx, f: &mut Frame, dpi: f32, now: f64) {
        let Some(b) = &self.booth else { return };
        if !b.visible {
            return;
        }
        let Some(at) = self.at(WINDOW_KEY) else {
            return;
        };
        let mine = b.data.mine;
        let owner_name = b.data.owner_name.clone();
        let number = b.data.number;
        let hawk = b.data.hawk.clone();
        let can_restore = b.data.can_restore;
        let drag = b.drag;
        let prompt = b.prompt.clone();
        let price_input = b.price.clone();
        let hawk_input = b.hawk.clone();
        let items = b.data.items.clone();
        let grid = at + Vec2::new(PAD, HEADER_H);
        let footer_y = HEADER_H + GRID * ROWS as f32 + 10.0;
        let size = WINDOW_SIZE;

        self.panel(gfx, f, at, size);
        self.hot.push((WINDOW_KEY.into(), at, size, false));

        let num_label = data::text("booth_number").replace("%s", &number.to_string());
        let heading = if mine {
            format!("{} {num_label}", data::text("booth"))
        } else {
            format!(
                "{} {num_label}",
                data::text("booth_title").replace("%s", &owner_name)
            )
        };
        let head_px = self.font.fit(&heading, size.x - 92.0, PX);
        self.title.draw(
            gfx,
            f,
            &heading,
            at + Vec2::new(PAD, 12.0),
            head_px,
            kit::BRASS,
            dpi,
        );

        let close_pos = at + Vec2::new(size.x - PAD - 30.0, 9.0);
        let close_sz = self.pill.draw_colored(
            gfx,
            f,
            &self.title,
            close_pos,
            30.0,
            "×",
            self.down.as_deref() == Some("booth-close"),
            kit::BRASS,
            dpi,
        );
        self.hot
            .push(("booth-close".into(), close_pos, close_sz, true));

        self.item_grid(gfx, f, grid, COLS, ROWS);
        self.hot.push((
            "booth-grid".into(),
            grid,
            Vec2::new(GRID * COLS as f32, GRID * ROWS as f32),
            false,
        ));
        self.booth.as_mut().unwrap().grid = grid;
        let hovered_key = self.hit(self.mouse).map(str::to_owned);
        for entry in &items {
            if drag.is_some_and(|(cell, _)| cell == entry.cell) {
                continue;
            }
            let stack = Stack::from(entry.stack);
            let pos = grid + cell_pos(entry.cell, COLS) * GRID;
            let sz = footprint(stack.id);
            let key = format!("booth-item {}", entry.cell);
            self.hot.push((key.clone(), pos, sz, false));
            self.grid_item(
                gfx,
                f,
                stack,
                pos,
                sz,
                prompt.is_none() && !self.dragging() && hovered_key.as_deref() == Some(&key),
            );
            let tag = short_silver(entry.price);
            let tag_px = 10.0;
            let tw = self.font.width(&tag, tag_px);
            let bar_h = 13.0;
            let bar_at = pos + Vec2::new(1.0, sz.y - bar_h - 2.0);
            let bar_w = (sz.x - 3.0).max(1.0);
            kit::fill(gfx, f, bar_at, Vec2::new(bar_w, bar_h), PRICE_BG);
            let tx = bar_at.x + ((bar_w - tw) * 0.5).round().max(1.0);
            self.font.draw(
                gfx,
                f,
                &tag,
                Vec2::new(tx, bar_at.y + 1.0),
                tag_px,
                kit::BRASS,
                dpi,
            );
        }

        if mine
            && prompt.is_none()
            && let Some(stack) =
                self.booth_drag()
                    .or_else(|| self.bank_drag())
                    .or_else(|| match self.drag {
                        Some(Spot::Bag(i)) => self.inv.bag[i],
                        _ => None,
                    })
            && hovered_key
                .as_deref()
                .is_some_and(|k| k == "booth-grid" || k.starts_with("booth-item "))
        {
            let cell = self.grid_drop(stack.id, grid, COLS, ROWS);
            let fits = self
                .booth
                .as_ref()
                .unwrap()
                .data
                .fits(cell, stack.id, drag.map(|d| d.0));
            let pos = grid + cell_pos(cell, COLS) * GRID;
            Self::drop_preview(
                gfx,
                f,
                pos,
                footprint(stack.id),
                if fits { FITS } else { BLOCKED },
            );
        }

        if mine {
            let hawk_label = data::text("booth_hawk");
            let hawk_w = Pill::width(&self.title, hawk_label).max(70.0);
            let hawk_pos = at + Vec2::new(PAD, footer_y);
            let hawk_sz = self.pill.draw_colored(
                gfx,
                f,
                &self.title,
                hawk_pos,
                hawk_w,
                hawk_label,
                self.down.as_deref() == Some("booth-hawk"),
                kit::BRASS,
                dpi,
            );
            self.hot
                .push(("booth-hawk".into(), hawk_pos, hawk_sz, true));
            if !hawk.is_empty() {
                let text_x = PAD + hawk_w + 8.0;
                let max_w = size.x - PAD - text_x - 210.0;
                if max_w > 30.0 {
                    let px = self.font.fit(&hawk, max_w, 12.0);
                    self.font.draw(
                        gfx,
                        f,
                        &hawk,
                        at + Vec2::new(text_x, footer_y + 5.0),
                        px,
                        WHITE,
                        dpi,
                    );
                }
            }
            let bank_label = data::text("booth_bank");
            let bank_w = Pill::width(&self.title, bank_label).max(66.0);
            let last_label = data::text("booth_last");
            let last_w = Pill::width(&self.title, last_label).max(90.0);
            let bank_x = size.x - PAD - bank_w;
            let last_x = bank_x - last_w - 6.0;
            let last_tint = if can_restore {
                kit::BRASS
            } else {
                [0.55, 0.55, 0.55, 0.85]
            };
            let last_pos = at + Vec2::new(last_x, footer_y);
            let last_sz = self.pill.draw_colored(
                gfx,
                f,
                &self.title,
                last_pos,
                last_w,
                last_label,
                self.down.as_deref() == Some("booth-last"),
                last_tint,
                dpi,
            );
            self.hot
                .push(("booth-last".into(), last_pos, last_sz, true));
            let bank_pos = at + Vec2::new(bank_x, footer_y);
            let bank_sz = self.pill.draw_colored(
                gfx,
                f,
                &self.title,
                bank_pos,
                bank_w,
                bank_label,
                self.down.as_deref() == Some("booth-bank"),
                kit::BRASS,
                dpi,
            );
            self.hot
                .push(("booth-bank".into(), bank_pos, bank_sz, true));
        } else if !hawk.is_empty() {
            let px = self.font.fit(&hawk, size.x - PAD * 2.0, 13.0);
            self.font.draw(
                gfx,
                f,
                &hawk,
                at + Vec2::new(PAD, footer_y + 4.0),
                px,
                WHITE,
                dpi,
            );
        }

        match prompt {
            Some(BoothPrompt::Add { stack, .. } | BoothPrompt::Reprice { stack, .. }) => {
                let box_sz = Vec2::new(290.0, 118.0);
                let box_at = (at + (size - box_sz) * 0.5).round();
                self.panel(gfx, f, box_at, box_sz);
                self.hot.push(("booth-modal".into(), box_at, box_sz, false));
                let item_name = data::get().item(stack.id).map_or("", |i| i.name.as_str());
                let header = format!("{item_name} — {}", data::text("booth_price"));
                let hpx = self.font.fit(&header, box_sz.x - 40.0, 13.0);
                self.font.draw(
                    gfx,
                    f,
                    &header,
                    box_at + Vec2::new(20.0, 14.0),
                    hpx,
                    kit::BRASS,
                    dpi,
                );
                let field_pos = box_at - at + Vec2::new(55.0, 42.0);
                self.controls.get_mut("booth-price").unwrap().pos = field_pos;
                let fp = self.at("booth-price").unwrap();
                let fs = self.size("booth-price");
                kit::fill(gfx, f, fp, fs, BLACK);
                kit::outline(gfx, f, fp, fs, kit::BRASS);
                self.draw_field(
                    gfx,
                    f,
                    "booth-price",
                    Some(&price_input.grouped()),
                    self.chat_focus == ChatFocus::BoothPrice,
                    dpi,
                    now,
                );
                self.hot.push(("booth-price".into(), fp, fs, false));
                let ok = data::text("booth_ok");
                let cancel = data::text("booth_cancel");
                let w = Pill::width(&self.title, ok)
                    .max(Pill::width(&self.title, cancel))
                    .max(70.0);
                let gap = 12.0;
                let start_x = (box_sz.x - 2.0 * w - gap) * 0.5;
                let btn_y = box_sz.y - kit::PILL.1 as f32 - 14.0;
                for (key, label) in [("booth-price-ok", ok), ("booth-price-cancel", cancel)] {
                    let pos = box_at
                        + Vec2::new(
                            start_x
                                + if key == "booth-price-ok" {
                                    0.0
                                } else {
                                    w + gap
                                },
                            btn_y,
                        );
                    let down = self.down.as_deref() == Some(key);
                    let sz = self
                        .pill
                        .draw(gfx, f, &self.title, pos, w, label, down, dpi);
                    self.hot.push((key.into(), pos, sz, true));
                }
            }
            Some(BoothPrompt::Hawk) => {
                let box_sz = Vec2::new(320.0, 118.0);
                let box_at = (at + (size - box_sz) * 0.5).round();
                self.panel(gfx, f, box_at, box_sz);
                self.hot.push(("booth-modal".into(), box_at, box_sz, false));
                self.font.draw(
                    gfx,
                    f,
                    data::text("booth_hawk"),
                    box_at + Vec2::new(20.0, 14.0),
                    13.0,
                    kit::BRASS,
                    dpi,
                );
                let field_pos = box_at - at + Vec2::new(35.0, 42.0);
                self.controls.get_mut("booth-hawk-input").unwrap().pos = field_pos;
                let fp = self.at("booth-hawk-input").unwrap();
                let fs = self.size("booth-hawk-input");
                kit::fill(gfx, f, fp, fs, BLACK);
                kit::outline(gfx, f, fp, fs, kit::BRASS);
                self.draw_field(
                    gfx,
                    f,
                    "booth-hawk-input",
                    Some(&hawk_input),
                    self.chat_focus == ChatFocus::BoothHawk,
                    dpi,
                    now,
                );
                self.hot.push(("booth-hawk-input".into(), fp, fs, false));
                let ok = data::text("booth_ok");
                let cancel = data::text("booth_cancel");
                let w = Pill::width(&self.title, ok)
                    .max(Pill::width(&self.title, cancel))
                    .max(70.0);
                let gap = 12.0;
                let start_x = (box_sz.x - 2.0 * w - gap) * 0.5;
                let btn_y = box_sz.y - kit::PILL.1 as f32 - 14.0;
                for (key, label) in [("booth-hawk-ok", ok), ("booth-hawk-cancel", cancel)] {
                    let pos = box_at
                        + Vec2::new(
                            start_x + if key == "booth-hawk-ok" { 0.0 } else { w + gap },
                            btn_y,
                        );
                    let down = self.down.as_deref() == Some(key);
                    let sz = self
                        .pill
                        .draw(gfx, f, &self.title, pos, w, label, down, dpi);
                    self.hot.push((key.into(), pos, sz, true));
                }
            }
            Some(BoothPrompt::Buy { stack, price, .. }) => {
                let item_name = data::get().item(stack.id).map_or("", |i| i.name.as_str());
                let ask = data::text("booth_buy").replace("%s", item_name);
                // Replace second %s with price.
                let ask = ask.replacen("%s", &data::number(price), 1);
                self.confirm(
                    gfx,
                    f,
                    dpi,
                    WINDOW_KEY,
                    &ask,
                    ["booth-buy-ok", "booth-buy-cancel"],
                );
            }
            None => {}
        }
    }

    pub(super) fn booth_press(&mut self, key: &str) -> bool {
        if key.starts_with("booth-start-") {
            self.down = Some(key.to_owned());
            return true;
        }
        let Some(b) = &mut self.booth else {
            return false;
        };
        if matches!(key, "booth-price" | "booth-hawk-input") {
            self.chat_focus = if key == "booth-price" {
                ChatFocus::BoothPrice
            } else {
                ChatFocus::BoothHawk
            };
            return true;
        }
        if let Some(cell) = key
            .strip_prefix("booth-item ")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if b.prompt.is_some() {
                return true;
            }
            if let Some(entry) = b.data.items.iter().find(|e| e.cell == cell) {
                let stack = Stack::from(entry.stack);
                if b.data.mine {
                    b.drag = Some((cell, stack));
                    b.drag_start = Some(self.mouse);
                } else {
                    b.prompt = Some(BoothPrompt::Buy {
                        cell,
                        stack,
                        price: entry.price,
                    });
                }
            }
            return true;
        }
        if matches!(key, "booth-grid" | "booth-modal") {
            return true;
        }
        self.down = Some(key.to_owned());
        true
    }

    pub(super) fn booth_click(&mut self, key: &str) {
        match key {
            "booth-start-ok" => self.booth_go = self.booth_ask.take(),
            "booth-start-cancel" => self.booth_ask = None,
            _ => {}
        }
        let Some(b) = &mut self.booth else { return };
        match key {
            "booth-close" => self.dismiss_booth_window(),
            "booth-reopen" => self.show_booth(),
            "booth-quit" => {
                self.booth_acts.push(BoothAction::Close);
                self.close_booth();
            }
            "booth-bank" if b.data.mine => {
                self.booth_acts.push(BoothAction::OpenBank);
            }
            "booth-last" if b.data.mine => {
                self.booth_acts.push(BoothAction::RestoreLast);
            }
            "booth-hawk" if b.data.mine => {
                b.hawk = TextInput::new(BOOTH_HAWK_LIMIT);
                b.hawk.insert(&b.data.hawk);
                b.prompt = Some(BoothPrompt::Hawk);
                self.chat_focus = ChatFocus::BoothHawk;
            }
            "booth-hawk-ok" => {
                let text = b.hawk.text.trim().to_string();
                b.prompt = None;
                self.chat_focus = ChatFocus::None;
                self.booth_acts.push(BoothAction::Hawk(text));
            }
            "booth-hawk-cancel" | "booth-price-cancel" | "booth-buy-cancel" => {
                b.prompt = None;
                if matches!(
                    self.chat_focus,
                    ChatFocus::BoothPrice | ChatFocus::BoothHawk
                ) {
                    self.chat_focus = ChatFocus::None;
                }
            }
            "booth-price-ok" => {
                let Ok(price) = b.price.text.parse::<u32>() else {
                    self.notice("booth_price_zero");
                    return;
                };
                if price == 0 || price > net::MAX_BOOTH_PRICE {
                    self.notice("booth_price_zero");
                    return;
                }
                match b.prompt.take() {
                    Some(BoothPrompt::Add {
                        cell,
                        source,
                        stack,
                    }) => {
                        self.booth_acts.push(BoothAction::Add {
                            cell,
                            source,
                            stack: stack.into(),
                            price,
                        });
                    }
                    Some(BoothPrompt::Reprice { cell, .. }) => {
                        self.booth_acts.push(BoothAction::Reprice { cell, price });
                    }
                    _ => {}
                }
                b.price = TextInput::new(10);
                self.chat_focus = ChatFocus::None;
            }
            "booth-buy-ok" => {
                if let Some(BoothPrompt::Buy { cell, stack, price }) = b.prompt.take() {
                    self.booth_acts.push(BoothAction::Buy {
                        owner: b.data.owner,
                        cell,
                        stack: stack.into(),
                        price,
                    });
                }
            }
            _ => {}
        }
    }

    pub(super) fn booth_drop(&mut self) -> bool {
        let on_grid = self
            .hit(self.mouse)
            .is_some_and(|hit| hit == "booth-grid" || hit.starts_with("booth-item "));
        let (mine, origin, drag, start, prompt_open) = {
            let Some(b) = &mut self.booth else {
                return false;
            };
            if !b.data.mine {
                b.drag = None;
                b.drag_start = None;
                return false;
            }
            (
                b.data.mine,
                b.grid,
                b.drag.take(),
                b.drag_start.take(),
                b.prompt.is_some(),
            )
        };
        if !mine {
            return false;
        }
        if let Some((from, stack)) = drag {
            let moved = start.is_some_and(|s| s.distance(self.mouse) >= 5.0);
            if !moved {
                let Some(b) = &mut self.booth else {
                    return true;
                };
                let current_price = b
                    .data
                    .items
                    .iter()
                    .find(|e| e.cell == from)
                    .map_or(0, |e| e.price);
                b.price = TextInput::new(10);
                if current_price > 0 {
                    b.price.insert(&current_price.to_string());
                }
                b.prompt = Some(BoothPrompt::Reprice { cell: from, stack });
                self.chat_focus = ChatFocus::BoothPrice;
                return true;
            }
            if on_grid {
                let to = self.grid_drop(stack.id, origin, COLS, ROWS);
                let fits = self
                    .booth
                    .as_ref()
                    .is_some_and(|b| b.data.fits(to, stack.id, Some(from)));
                if to != from && fits {
                    self.booth_acts.push(BoothAction::Move { from, to });
                } else if to != from {
                    self.notice("booth_no_room");
                }
            } else {
                self.booth_acts.push(BoothAction::Remove(from));
            }
            return true;
        }
        if !on_grid || prompt_open {
            return false;
        }
        let b_drag_out = self.bank.as_ref().and_then(|bk| {
            let (i, s) = bk.drag?;
            Some((BankSlot::Tab(bk.tab, i), s))
        });
        let incoming = if let Some((source, stack)) = b_drag_out {
            if let Some(bk) = &mut self.bank {
                bk.drag = None;
            }
            if self.booth_locked(source) {
                self.notice("booth_locked");
                return true;
            }
            Some((source, stack))
        } else if let Some(Spot::Bag(i)) = self.drag
            && let Some(stack) = self.inv.bag[i]
        {
            self.drag = None;
            let source = BankSlot::Bag(i);
            if self.booth_locked(source) {
                self.notice("booth_locked");
                return true;
            }
            Some((source, stack))
        } else {
            None
        };
        let Some((source, stack)) = incoming else {
            return false;
        };
        let cell = self.grid_drop(stack.id, origin, COLS, ROWS);
        let Some(b) = &mut self.booth else {
            return true;
        };
        if !b.data.fits(cell, stack.id, None) {
            self.notice("booth_no_room");
            return true;
        }
        b.price = TextInput::new(10);
        b.prompt = Some(BoothPrompt::Add {
            cell,
            source,
            stack,
        });
        self.chat_focus = ChatFocus::BoothPrice;
        true
    }
}
