use super::*;
use net::{
    BOOTH_COLS as COLS, BOOTH_HAWK_LIMIT, BOOTH_ROWS as ROWS, BankSlot, BoothAction, BoothEntry,
    BoothView,
};

pub(super) const WINDOW_KEY: &str = "0-booth";
/// `CDlgMsgBox` asking to start vending, centred on the screen.
pub(super) const ASK_KEY: &str = "0-boothask";
pub(super) const ASK_SIZE: Vec2 = Vec2::new(290.0, 108.0);
const PAD: f32 = 26.0;
const HEADER_H: f32 = 38.0;
const FOOTER_H: f32 = 46.0;
pub(super) const WINDOW_SIZE: Vec2 = Vec2::new(
    PAD * 2.0 + GRID * COLS as f32,
    HEADER_H + GRID * ROWS as f32 + FOOTER_H,
);
/// As long as the highest price with its groups.
const PRICE_LETTERS: usize = 13;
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
    /// Visitor confirming purchase of an item, asked `low` in the window or high: away from the
    /// click on the item.
    Buy {
        cell: usize,
        stack: Stack,
        price: u32,
        low: bool,
    },
    /// Putting up the first of `moved` again.
    Moved,
    /// Packing up the hero's own stall.
    End,
}

pub(super) struct BoothUi {
    pub data: BoothView,
    pub visible: bool,
    pub price: TextInput,
    pub hawk: TextInput,
    pub drag: Option<(usize, Stack)>,
    drag_start: Option<Vec2>,
    prompt: Option<BoothPrompt>,
    /// What of the last setup lies elsewhere now, and in which warehouse tab.
    moved: Vec<(BoothEntry, Option<String>)>,
    grid: Vec2,
}

/// `n` in as few letters as a cell has room for, never more than it is.
fn short_silver(n: u32) -> String {
    let short = |unit: u32, letter| {
        let tenths = n / (unit / 10);
        match (tenths / 10, tenths % 10) {
            (whole @ ..100, tenth @ 1..) => {
                format!("{}{letter}", data::number(format!("{whole}.{tenth}")))
            }
            (whole, _) => format!("{whole}{letter}"),
        }
    };
    match n {
        1_000_000_000.. => short(1_000_000_000, "B"),
        1_000_000.. => short(1_000_000, "M"),
        10_000.. => short(1_000, "K"),
        _ => data::number(n),
    }
}

/// The silver `text` stands for: its digits, grouped or not, or as `short_silver` writes it.
fn silver_of(text: &str) -> Option<u32> {
    let text = text.trim().to_ascii_uppercase();
    let units = [('K', 1e3), ('M', 1e6), ('B', 1e9)];
    if let Some((n, unit)) = units
        .into_iter()
        .find_map(|(letter, unit)| Some((text.strip_suffix(letter)?, unit)))
    {
        let silver = n.replace(',', ".").parse::<f64>().ok()? * unit;
        return (silver <= f64::from(u32::MAX)).then_some(silver.round() as u32);
    }
    let mut groups = text.split([',', '.']);
    let first = groups.next()?;
    let whole = groups.clone().next().is_none() || first.len() <= 3;
    (whole && groups.all(|g| g.len() == 3))
        .then(|| text.replace([',', '.'], "").parse().ok())
        .flatten()
}

impl Ui {
    pub fn open_booth(&mut self, data: BoothView) {
        if let Some(b) = &mut self.booth
            && b.data.owner == data.owner
            && b.data.npc == data.npc
        {
            b.data = data;
            let listed = |cell, stack: Stack, price: Option<u32>| {
                (b.data.items.iter()).any(|e| {
                    e.cell == cell
                        && Stack::from(e.stack) == stack
                        && price.is_none_or(|price| e.price == price)
                })
            };
            let stands = match b.prompt {
                Some(BoothPrompt::Buy {
                    cell, stack, price, ..
                }) => listed(cell, stack, Some(price)),
                Some(BoothPrompt::Reprice { cell, stack }) => listed(cell, stack, None),
                _ => true,
            };
            if !stands {
                if !b.data.mine {
                    self.refuse("booth_changed");
                }
                self.cancel_booth_prompt();
            }
            return;
        }
        // From one stall straight to the next, the bag stays the stall's to close.
        let opened = self.npc_opens_bag();
        self.close_shop();
        self.bag = true;
        self.shop_bag = opened;
        self.booth = Some(BoothUi {
            data,
            visible: true,
            price: TextInput::new(PRICE_LETTERS),
            hawk: TextInput::new(BOOTH_HAWK_LIMIT),
            drag: None,
            drag_start: None,
            prompt: None,
            moved: Vec::new(),
            grid: Vec2::ZERO,
        });
    }

    /// Asks of each of the `moved` whether to put it up again.
    pub fn booth_moved(&mut self, moved: Vec<(BoothEntry, Option<String>)>) {
        if let Some(b) = self
            .booth
            .as_mut()
            .filter(|b| b.visible && !moved.is_empty())
        {
            (b.moved, b.prompt) = (moved, Some(BoothPrompt::Moved));
        }
    }

    pub(super) fn booth_start_window(&mut self, pen: &mut Pen) {
        if self.booth_ask.is_some() {
            let ask = data::text("booth_start");
            self.confirm(pen, ASK_KEY, ask, ["booth-start-ok", "booth-start-cancel"]);
        }
        let prompt = self.booth.as_ref().and_then(|b| b.prompt.as_ref());
        if let Some(BoothPrompt::End) = prompt {
            let ask = data::text("booth_end");
            self.confirm(pen, ASK_KEY, ask, ["booth-end-ok", "booth-end-cancel"]);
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
        if let Some(b) = self.booth.as_mut().filter(|b| b.data.mine) {
            (b.visible, b.prompt) = (false, None);
            (b.drag, b.drag_start) = (None, None);
            self.leave_booth_field();
        } else {
            self.booth_acts.push(BoothAction::Close);
            self.close_booth();
        }
    }

    /// `CDlgXp::SetBooth()`: Quit Booth (`XpSkillType2`) and Open Booth (`XpSkillType3`)
    /// buttons in the same bottom-right slot as the Revive button.
    pub fn booth_buttons(&mut self, gfx: &mut Gfx, f: &mut Frame) {
        let pen = &mut Pen::new(gfx, f, f.snap);
        let Some(b) = &self.booth else { return };
        if !b.data.mine {
            return;
        }
        let hidden = !b.visible;
        let corner = self.screen - Vec2::new(2.0, kit::ORB_SHOWN.y - 4.0);
        let size = Vec2::splat(SPELL_CELL);
        let quit_at = corner - size;
        if let Some(path) = self.picture("xpskilltype2", 0)
            && draw_part(pen, path, quit_at, size, (0.0, SPELL_CELL))
        {
            self.touch("booth-quit", quit_at, size, true);
        }
        if hidden {
            let open_at = quit_at - Vec2::new(SPELL_CELL + 4.0, 0.0);
            if let Some(path) = self.picture("xpskilltype3", 0)
                && draw_part(pen, path, open_at, size, (0.0, SPELL_CELL))
            {
                self.touch("booth-reopen", open_at, size, true);
            }
        }
    }

    pub fn close_booth(&mut self) {
        if self.booth.take().is_some() {
            self.release_shop_bag();
        }
        self.leave_booth_field();
    }

    fn leave_booth_field(&mut self) {
        self.lose_focus(ChatFocus::BoothPrice);
        self.lose_focus(ChatFocus::BoothHawk);
    }

    pub(super) fn booth_locked(&self, slot: BankSlot) -> bool {
        let booth = self.booth.as_ref();
        booth.is_some_and(|b| b.data.mine && b.data.locked.contains(&slot))
            || self.bank_locks.contains(&slot)
    }

    pub(super) fn booth_prompt_open(&self) -> bool {
        self.booth.as_ref().is_some_and(|b| b.prompt.is_some())
    }

    pub(super) fn cancel_booth_prompt(&mut self) -> bool {
        let open = self.booth.as_mut().and_then(|b| b.prompt.take()).is_some();
        if open {
            self.leave_booth_field();
        }
        open
    }

    pub(super) fn confirm_booth_prompt(&mut self) {
        let Some(prompt) = self.booth.as_ref().and_then(|b| b.prompt.as_ref()) else {
            return;
        };
        self.booth_click(match prompt {
            BoothPrompt::Add { .. } | BoothPrompt::Reprice { .. } => "booth-price-ok",
            BoothPrompt::Hawk => "booth-hawk-ok",
            BoothPrompt::Buy { .. } => "booth-buy-ok",
            BoothPrompt::Moved => "booth-moved-ok",
            BoothPrompt::End => "booth-end-ok",
        });
    }

    pub(super) fn booth_drag(&self) -> Option<Stack> {
        Some(self.booth.as_ref()?.drag?.1)
    }

    pub(super) fn booth_item_under_mouse(&self) -> Option<(Stack, u32)> {
        let b = self.booth.as_ref()?;
        let cell: usize = index(self.hit(self.mouse)?, "booth-item ")?;
        let entry = b.data.items.iter().find(|e| e.cell == cell)?;
        Some((entry.stack.into(), entry.price))
    }

    pub(super) fn booth_right_click(&mut self) -> bool {
        let hit = self.hit(self.mouse);
        let cell = hit.and_then(|key| index::<usize>(key, "booth-item "));
        let mut ours = self.booth.iter().filter(|b| b.data.mine);
        let remove = ours.any(|b| b.prompt.is_none()) && cell.is_some();
        if remove {
            self.booth_acts.extend(cell.map(BoothAction::Remove));
        }
        remove
    }

    /// As much of `s` as `width` holds.
    fn clipped(&self, s: &str, width: f32, px: f32) -> String {
        if self.font.width(s, px) <= width {
            return s.into();
        }
        let mut cut = s.to_owned();
        while cut.pop().is_some() && self.font.width(&format!("{cut}…"), px) > width {}
        cut + "…"
    }

    pub(super) fn booth_window(&mut self, pen: &mut Pen) {
        let Some(b) = self.booth.as_ref().filter(|b| b.visible) else {
            return;
        };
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

        let num_label = data::text("booth_number").replace("%s", &number.to_string());
        let heading = if mine {
            format!("{} {num_label}", data::text("booth"))
        } else {
            format!(
                "{} {num_label}",
                data::text("booth_title").replace("%s", &owner_name)
            )
        };
        self.titled_panel(pen, WINDOW_KEY, (at, size), &heading, false);

        let close_at = at + Vec2::new(size.x - PAD - 16.0, 11.0);
        self.close_button(pen, "booth-close", close_at);

        self.item_grid(pen, grid, COLS, ROWS);
        let area = Vec2::new(GRID * COLS as f32, GRID * ROWS as f32);
        self.touch("booth-grid", grid, area, false);
        self.booth.as_mut().unwrap().grid = grid;
        for entry in &items {
            if drag.is_some_and(|(cell, _)| cell == entry.cell) {
                continue;
            }
            let stack = Stack::from(entry.stack);
            let pos = grid + cell_pos(entry.cell, COLS) * GRID;
            let sz = footprint(stack.id);
            self.touch(format!("booth-item {}", entry.cell), pos, sz, false);
            self.grid_item(pen, stack, pos, prompt.is_some(), false);
            let tag = short_silver(entry.price);
            let bar_h = 13.0;
            // Arrows have their count at the bottom.
            let bar_y = if rules::gear::is_arrow(stack.id) {
                1.0
            } else {
                sz.y - bar_h - 2.0
            };
            let bar_at = pos + Vec2::new(1.0, bar_y);
            let bar_w = (sz.x - 3.0).max(1.0);
            let tag_px = self.font.fit(&tag, bar_w - 2.0, 10.0);
            let tw = self.font.width(&tag, tag_px);
            pen.fill(bar_at, Vec2::new(bar_w, bar_h), PRICE_BG);
            let tx = bar_at.x + ((bar_w - tw) * 0.5).round().max(1.0);
            let tag_at = Vec2::new(tx, bar_at.y + 1.0);
            pen.text(&self.font, &tag, tag_at, tag_px, kit::BRASS);
        }

        if mine
            && prompt.is_none()
            && let Some(stack) = self
                .booth_drag()
                .or_else(|| self.bank_drag())
                .or_else(|| self.bag_drag())
            && self.over(grid, area)
        {
            let cell = self.grid_drop(stack.id, grid, COLS, ROWS);
            let booth = &self.booth.as_ref().unwrap().data;
            let fits = booth.fits(cell, stack.id, drag.map(|d| d.0));
            Self::cell_preview(pen, grid, COLS, cell, stack.id, fits);
        }

        if mine {
            let word = data::text("booth_hawk");
            let hawk_at = at + Vec2::new(PAD, footer_y);
            let button = self.pill_at(pen, "booth-hawk", hawk_at, 70.0, word);
            let text_x = PAD + button.x + 8.0;
            let max_w = size.x - PAD - text_x - 210.0;
            if max_w > 30.0 {
                let text_at = at + Vec2::new(text_x, footer_y + 5.0);
                let hawk = self.clipped(&hawk, max_w, 12.0);
                pen.text(&self.font, &hawk, text_at, 12.0, WHITE);
            }
            let bank = data::text("booth_bank");
            let last = data::text("booth_last");
            let bank_x = size.x - PAD - self.pill.width(bank).max(66.0);
            let last_w = self.pill.width(last).max(90.0);
            let last_at = at + Vec2::new(bank_x - last_w - 6.0, footer_y);
            if can_restore {
                self.pill_at(pen, "booth-last", last_at, last_w, last);
            } else {
                let last_size = self.pill.show(pen, last_at, last_w, last, Look::Off);
                self.touch("booth-last", last_at, last_size, true);
            }
            let bank_at = at + Vec2::new(bank_x, footer_y);
            self.pill_at(pen, "booth-bank", bank_at, 66.0, bank);
        } else {
            let text_at = at + Vec2::new(PAD, footer_y + 4.0);
            self.fitted(pen, &hawk, text_at, size.x - PAD * 2.0, 13.0, WHITE);
        }

        match prompt {
            Some(BoothPrompt::Add { stack, .. } | BoothPrompt::Reprice { stack, .. }) => {
                let item = data::get().item(stack.id).map_or("", |i| i.name.as_str());
                let title = format!("{item}: {}", data::text("booth_price"));
                let typed = price_input.text.bytes().all(|c| c.is_ascii_digit());
                let input = if typed {
                    price_input.grouped()
                } else {
                    price_input
                };
                let focused = self.chat_focus == ChatFocus::BoothPrice;
                let field = ("booth-price", &input, focused);
                self.booth_prompt(pen, (at, size), &title, field);
            }
            Some(BoothPrompt::Hawk) => {
                let focused = self.chat_focus == ChatFocus::BoothHawk;
                let field = ("booth-hawk-input", &hawk_input, focused);
                let title = data::text("booth_hawk");
                self.booth_prompt(pen, (at, size), title, field);
            }
            Some(BoothPrompt::Buy {
                stack, price, low, ..
            }) => {
                let ask = data::text("booth_buy")
                    .replacen("%s", &stack_name(stack), 1)
                    .replacen("%s", &data::number(price), 1);
                let share = Vec2::new(0.5, if low { 0.75 } else { 0.25 });
                let keys = ["booth-buy-ok", "booth-buy-cancel"];
                self.question(pen, at + size * share, &ask, keys);
            }
            Some(BoothPrompt::Moved) => {
                let (entry, tab) = &self.booth.as_ref().unwrap().moved[0];
                let place = match tab {
                    Some(tab) => format!("{}, {tab}", data::text("bank")),
                    None => data::text("bind_inventory").into(),
                };
                let ask = data::text("booth_moved")
                    .replacen("%s", &stack_name(entry.stack.into()), 1)
                    .replacen("%s", &data::number(entry.price), 1)
                    .replacen("%s", &place, 1);
                let keys = ["booth-moved-ok", "booth-moved-cancel"];
                self.question(pen, at + size * 0.5, &ask, keys);
            }
            Some(BoothPrompt::End) | None => {}
        }
    }

    /// A small window over the stall's middle that asks for one line.
    fn booth_prompt(
        &mut self,
        pen: &mut Pen,
        (stall, stall_size): (Vec2, Vec2),
        title: &str,
        (key, input, focused): (&str, &TextInput, bool),
    ) {
        let size = Vec2::new(self.size(key).x + 70.0, 118.0);
        let at = (stall + (stall_size - size) * 0.5).round();
        let at = self.layout_window("0-boothprompt", at, size);
        self.titled_panel(pen, "0-boothprompt", (at, size), title, false);
        self.controls.get_mut(key).unwrap().pos = at - stall + Vec2::new(35.0, 44.0);
        let (field, field_size) = (self.at(key).unwrap(), self.size(key));
        pen.inset(field, field_size);
        self.draw_field(pen, key, Some(input), focused);
        self.touch(key, field, field_size, false);
        let words = [data::text("booth_ok"), data::text("booth_cancel")];
        let w = words
            .map(|s| self.pill.width(s))
            .into_iter()
            .fold(70.0, f32::max);
        let left = (size.x - 2.0 * w - 12.0) * 0.5;
        let kind = key.trim_end_matches("-input");
        for (i, (word, does)) in words.into_iter().zip(["ok", "cancel"]).enumerate() {
            let key = format!("{kind}-{does}");
            let pos = at + Vec2::new(left + i as f32 * (w + 12.0), size.y - kit::PILL_H - 14.0);
            self.pill_at(pen, &key, pos, w, word);
        }
    }

    pub(super) fn booth_press(&mut self, key: &str) {
        if key.starts_with("booth-start-") {
            self.down = Some(key.to_owned());
            return;
        }
        let Some(b) = &mut self.booth else { return };
        match key {
            "booth-price" => self.chat_focus = ChatFocus::BoothPrice,
            "booth-hawk-input" => self.chat_focus = ChatFocus::BoothHawk,
            "booth-grid" => {}
            _ if !key.starts_with("booth-item ") => self.down = Some(key.to_owned()),
            _ => {}
        }
        if let Some(cell) = index(key, "booth-item ") {
            let listed = b.data.items.iter().find(|e| e.cell == cell);
            if let Some(entry) = listed.filter(|_| b.prompt.is_none()) {
                let stack = Stack::from(entry.stack);
                if b.data.mine {
                    b.drag = Some((cell, stack));
                    b.drag_start = Some(self.mouse);
                } else {
                    b.prompt = Some(BoothPrompt::Buy {
                        cell,
                        stack,
                        price: entry.price,
                        low: self.mouse.y < b.grid.y + GRID * ROWS as f32 / 2.0,
                    });
                }
            }
        }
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
            "booth-quit" => b.prompt = Some(BoothPrompt::End),
            "booth-end-ok" => {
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
                b.hawk = TextInput::with(BOOTH_HAWK_LIMIT, &b.data.hawk);
                b.prompt = Some(BoothPrompt::Hawk);
                self.chat_focus = ChatFocus::BoothHawk;
            }
            "booth-hawk-ok" => {
                let text = b.hawk.text.trim().to_string();
                b.prompt = None;
                self.chat_focus = ChatFocus::None;
                self.booth_acts.push(BoothAction::Hawk(text));
            }
            "booth-hawk-cancel" | "booth-price-cancel" | "booth-buy-cancel"
            | "booth-end-cancel" => {
                b.prompt = None;
                self.leave_booth_field();
            }
            "booth-price-ok" => {
                let price = silver_of(&b.price.text)
                    .filter(|price| (1..=net::MAX_BOOTH_PRICE).contains(price));
                let Some(price) = price else {
                    let most = net::Arg::Number(net::MAX_BOOTH_PRICE);
                    return self.refuse(net::Line::new("booth_price_range").with(most));
                };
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
                b.price = TextInput::new(PRICE_LETTERS);
                self.chat_focus = ChatFocus::None;
            }
            "booth-moved-ok" | "booth-moved-cancel" => {
                let (entry, _) = b.moved.remove(0);
                b.prompt = (!b.moved.is_empty()).then_some(BoothPrompt::Moved);
                if key == "booth-moved-ok" {
                    let BoothEntry {
                        cell,
                        source,
                        stack,
                        price,
                    } = entry;
                    self.booth_acts.push(BoothAction::Add {
                        cell,
                        source,
                        stack,
                        price,
                    });
                }
            }
            "booth-buy-ok" => {
                if let Some(BoothPrompt::Buy {
                    cell, stack, price, ..
                }) = b.prompt.take()
                {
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
        let Some(b) = self.booth.as_mut().filter(|b| b.data.mine) else {
            return false;
        };
        let (origin, start) = (b.grid, b.drag_start.take());
        if let Some((from, stack)) = b.drag.take() {
            if start.is_some_and(|s| s.distance(self.mouse) < 5.0) {
                let listed = b.data.items.iter().find(|e| e.cell == from);
                let price = listed.map_or(0, |e| e.price);
                let shown = if price > 0 {
                    price.to_string()
                } else {
                    String::new()
                };
                b.price = TextInput::with(PRICE_LETTERS, &shown);
                b.prompt = Some(BoothPrompt::Reprice { cell: from, stack });
                self.chat_focus = ChatFocus::BoothPrice;
                return true;
            }
            if !on_grid {
                self.booth_acts.push(BoothAction::Remove(from));
                return true;
            }
            let to = self.grid_drop(stack.id, origin, COLS, ROWS);
            let fits = (self.booth.as_ref()).is_some_and(|b| b.data.fits(to, stack.id, Some(from)));
            if to != from && fits {
                self.booth_acts.push(BoothAction::Move { from, to });
            } else if to != from {
                self.refuse("booth_no_room");
            }
            return true;
        }
        if !on_grid || b.prompt.is_some() {
            return false;
        }
        let banked = self.bank.as_mut().and_then(|bank| {
            let (i, stack) = bank.drag.take()?;
            Some((BankSlot::Tab(bank.tab, i), stack))
        });
        let (source, stack) = if let Some(banked) = banked {
            banked
        } else if let (Some(Spot::Bag(i)), Some(stack)) = (self.drag, self.bag_drag()) {
            self.drag = None;
            (BankSlot::Bag(i), stack)
        } else {
            return false;
        };
        let cell = self.grid_drop(stack.id, origin, COLS, ROWS);
        let fits = |b: &BoothUi| b.data.fits(cell, stack.id, None);
        let refused = if self.booth_locked(source) {
            Some("booth_locked")
        } else if stack.bound {
            Some("bound_sell")
        } else {
            (!self.booth.as_ref().is_some_and(fits)).then_some("booth_no_room")
        };
        if let Some(key) = refused {
            self.refuse(key);
            return true;
        }
        let b = self.booth.as_mut().unwrap();
        b.price = TextInput::new(PRICE_LETTERS);
        b.prompt = Some(BoothPrompt::Add {
            cell,
            source,
            stack,
        });
        self.chat_focus = ChatFocus::BoothPrice;
        true
    }
}
